//! The layer between the steps and the protocol that drives the browser.
//! Steps, element lookup and the instance call a `Backend` and see only the
//! types declared here; what goes over the wire is the variant's business.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};
use url::Url;

use crate::bidi::{Bidi, Refused};
use crate::buffers::Buffers;
use crate::cdp::Cdp;
use crate::reply::Diagnostic;
use crate::webdriver::{self, Driver, Session, SessionInfo};

/// Storage is cleared while the page is still on the application's origin:
/// on `about:blank` the access throws, and a scenario that never navigated
/// is on `about:blank` — hence the try/catch, so a reset is never failed by
/// a page that had nothing to clear.
const CLEAR_STORAGE: &str =
    "try { window.localStorage.clear(); window.sessionStorage.clear(); } catch (e) {}";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    Css,
    XPath,
}

/// A handle to an element of the page. The id means something only to the
/// backend that found it.
#[derive(Debug)]
pub struct Element {
    pub id: String,
}

#[derive(Debug)]
pub enum Error {
    /// The browser refused the CSS or XPath itself, so no page can match it.
    InvalidSelector(String),
    /// The page replaced or removed the element after it was found.
    Stale(String),
    Failed(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSelector(m) | Self::Stale(m) | Self::Failed(m) => write!(f, "{m}"),
        }
    }
}

impl From<webdriver::Error> for Error {
    fn from(e: webdriver::Error) -> Self {
        if e.is_invalid_selector() {
            Self::InvalidSelector(e.to_string())
        } else if e.is_stale() {
            Self::Stale(e.to_string())
        } else {
            Self::Failed(e.to_string())
        }
    }
}

pub enum Backend {
    WebDriver(Box<WebDriver>),
    Cdp(Box<Cdp>),
}

/// A `WebDriver` classic session, and BiDi for its events when the driver
/// offers it.
pub struct WebDriver {
    session: Session,
    info: SessionInfo,
    bidi: Option<Bidi>,
    /// The user context the scenario runs in, its tab the session's window.
    /// `None` when the driver has no user contexts: the reset then clears what
    /// it can reach instead.
    context: Mutex<Option<String>>,
    /// The tab of that context, the session's window.
    tab: Mutex<Option<String>>,
}

impl WebDriver {
    /// A user context of its own, its one tab made the session's window. The
    /// context is removed again when any of that fails.
    fn new_context(&self, bidi: &Bidi, window: (u32, u32)) -> Result<String, Refused> {
        let reply = bidi.call("browser.createUserContext", &json!({}))?;
        let context = named(&reply, "userContext")?;
        if let Err(e) = self.open_tab(bidi, &context, window) {
            // The first failure says more than a removal that fails after it.
            let _ = bidi.call(
                "browser.removeUserContext",
                &json!({"userContext": context}),
            );
            return Err(e);
        }
        Ok(context)
    }

    fn open_tab(&self, bidi: &Bidi, context: &str, window: (u32, u32)) -> Result<(), Refused> {
        let failed = |e: webdriver::Error| Refused {
            code: None,
            message: e.to_string(),
        };
        let reply = bidi.call(
            "browsingContext.create",
            &json!({"type": "tab", "userContext": context}),
        )?;
        // A BiDi browsing context id is the classic window handle.
        let tab = named(&reply, "context")?;
        self.session.switch_to_window(&tab).map_err(failed)?;
        *self.tab.lock().unwrap_or_else(PoisonError::into_inner) = Some(tab);
        self.session
            .place_window(window.0, window.1)
            .map_err(failed)
    }

    fn settle(&self) -> Result<(), Error> {
        let Some(bidi) = &self.bidi else {
            return Ok(());
        };
        let tab = self
            .tab
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let tab = match tab {
            Some(tab) => tab,
            // No user contexts: the session is in the window it started with.
            None => self.session.window_handle()?,
        };
        bidi.settle(&tab).map_err(Error::Failed)
    }
}

/// A string member of a BiDi reply.
fn named(reply: &Value, key: &str) -> Result<String, Refused> {
    reply[key]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| Refused {
            code: None,
            message: format!("the reply has no {key:?}"),
        })
}

/// The session's life.
impl Backend {
    /// Opens a context of its own; `buffers` fills from then on, so
    /// `connect_events` has nothing left to do.
    pub fn open_cdp(
        url: &Url,
        token: Option<&str>,
        window: (u32, u32),
        buffers: &Arc<Mutex<Buffers>>,
        debug: bool,
    ) -> Result<Self, String> {
        Cdp::open(url, token, window, buffers, debug).map(|c| Self::Cdp(Box::new(c)))
    }

    /// `debug` seeds the trace state only; every dispatch afterward follows
    /// the request through `set_debug`.
    pub fn open_webdriver(url: &Url, capabilities: &Value, debug: bool) -> Result<Self, Error> {
        let driver = Arc::new(Driver::new(url.clone(), debug));
        let (session, info) = driver.new_session(capabilities)?;
        Ok(Self::WebDriver(Box::new(WebDriver {
            session,
            info,
            bidi: None,
            context: Mutex::new(None),
            tab: Mutex::new(None),
        })))
    }

    /// Starts filling `buffers` with the page's console and network events.
    /// A session without an event channel is not an error here: the steps
    /// that need one say so, through `require_events`.
    pub fn connect_events(
        &mut self,
        buffers: &Arc<Mutex<Buffers>>,
        debug: bool,
    ) -> Result<(), String> {
        match self {
            Self::WebDriver(w) => {
                w.bidi = match &w.info.websocket_url {
                    // `tungstenite` carries no TLS in this build, so a `wss://`
                    // endpoint can never be connected — that is a known limit, not
                    // a broken session: skip BiDi rather than fail `open`.
                    Some(ws) if ws.starts_with("wss://") => {
                        if debug {
                            eprintln!(
                                "[browser] BiDi at wss:// is not supported in this version; console and network steps are unavailable"
                            );
                        }
                        None
                    }
                    Some(ws) => {
                        Some(Bidi::connect(ws, Arc::clone(buffers), debug).map_err(|e| {
                            format!(
                                "the session advertised BiDi at {ws} but it cannot be used: {e}"
                            )
                        })?)
                    }
                    None => None,
                };
                Ok(())
            }
            Self::Cdp(_) => Ok(()),
        }
    }

    /// Moves a new `WebDriver` session into a user context of its own, sized
    /// to `window`. The default context stays on `about:blank`: it cannot be
    /// removed, so nothing may run there. `false` when there are no user
    /// contexts to move into.
    pub fn isolate(&mut self, window: (u32, u32)) -> Result<bool, String> {
        let Self::WebDriver(w) = self else {
            return Ok(false);
        };
        let Some(bidi) = &w.bidi else {
            return Ok(false);
        };
        // The default window stays behind the scenario's one: the same size in
        // the same place, so that it never shows in a recording.
        w.session
            .place_window(window.0, window.1)
            .map_err(|e| format!("cannot size the window: {e}"))?;
        let context = match w.new_context(bidi, window) {
            Ok(context) => context,
            Err(e)
                if matches!(
                    e.code.as_deref(),
                    Some("unknown command" | "unsupported operation")
                ) =>
            {
                return Ok(false);
            }
            Err(e) => return Err(format!("opening a user context: {}", e.message)),
        };
        *w.context.get_mut().unwrap_or_else(PoisonError::into_inner) = Some(context);
        Ok(true)
    }

    /// Fails when nothing fills the console and network buffers.
    pub fn require_events(&self) -> Result<(), Error> {
        match self {
            Self::WebDriver(w) if w.bidi.is_none() => Err(Error::Failed(
                "the session has no usable BiDi channel (the driver returned no webSocketUrl, or advertised one at wss://, which this version cannot connect to); the console and network steps need Chrome/Edge 116+, Firefox 129+, or a Grid that passes BiDi through over ws://"
                    .to_string(),
            )),
            Self::WebDriver(_) | Self::Cdp(_) => Ok(()),
        }
    }

    /// Brings the events the page holds back into the buffers, before they are
    /// read.
    pub fn settle_events(&self) -> Result<(), Error> {
        match self {
            Self::WebDriver(w) => w.settle(),
            Self::Cdp(c) => c.settle().map_err(Error::Failed),
        }
    }

    /// `doctor --live`: what answered must say which browser it is.
    pub fn check_identity(&self) -> Result<(), String> {
        match self {
            Self::WebDriver(w) if w.info.browser_name.is_empty() => {
                Err("the session opened but reported no browserName".to_string())
            }
            Self::WebDriver(_) => Ok(()),
            Self::Cdp(c) => {
                if c.product()?.is_empty() {
                    Err("the session opened but reported no product".to_string())
                } else {
                    Ok(())
                }
            }
        }
    }

    /// For the trace: the session and the browser behind it.
    pub fn describe(&self) -> String {
        match self {
            Self::WebDriver(w) => format!(
                "session {} on {} {}",
                w.session.id, w.info.browser_name, w.info.browser_version
            ),
            Self::Cdp(c) => c.describe(),
        }
    }

    /// The id a Selenium Grid files the session's video under.
    /// A CDP session has none: nothing records it.
    pub fn session_id(&self) -> Option<&str> {
        match self {
            Self::WebDriver(w) => Some(&w.session.id),
            Self::Cdp(_) => None,
        }
    }

    pub fn set_debug(&self, on: bool) {
        match self {
            Self::WebDriver(w) => {
                w.session.driver.set_debug(on);
                if let Some(bidi) = &w.bidi {
                    bidi.set_debug(on);
                }
            }
            Self::Cdp(c) => c.set_debug(on),
        }
    }

    /// The last thing said to the browser and its answer, as a failure dump
    /// shows it: titled with the protocol's name.
    pub fn last_exchange(&self) -> Option<Diagnostic> {
        match self {
            Self::WebDriver(w) => w
                .session
                .driver
                .last_exchange()
                .map(|exchange| Diagnostic::http("WebDriver", exchange.render())),
            Self::Cdp(c) => c
                .last_exchange()
                .map(|exchange| Diagnostic::text("CDP", exchange)),
        }
    }

    pub fn close(&self) -> Result<(), Error> {
        match self {
            Self::WebDriver(w) => {
                if let Some(bidi) = &w.bidi {
                    bidi.close();
                }
                Ok(w.session.delete()?)
            }
            Self::Cdp(c) => c.close().map_err(Error::Failed),
        }
    }
}

/// The page.
impl Backend {
    /// What a scenario leaves in the browser goes with the browser context it
    /// ran in, and a new one takes its place. A `WebDriver` session without
    /// user contexts clears web storage of the current origin, its cookies and
    /// the page instead. Order matters there — see `CLEAR_STORAGE`.
    pub fn clear_browser_state(&self, window: (u32, u32)) -> Result<(), String> {
        match self {
            Self::WebDriver(w) => {
                let mut context = w.context.lock().unwrap_or_else(PoisonError::into_inner);
                if let (Some(bidi), Some(old)) = (&w.bidi, context.as_deref()) {
                    let new = w
                        .new_context(bidi, window)
                        .map_err(|e| format!("opening a user context: {}", e.message))?;
                    // Stored before the old one goes: the session is in the new
                    // one already, whatever the removal answers.
                    let old = old.to_string();
                    *context = Some(new);
                    return bidi
                        .call("browser.removeUserContext", &json!({"userContext": old}))
                        .map(drop)
                        .map_err(|e| format!("removing the user context: {}", e.message));
                }
                w.session
                    .execute(CLEAR_STORAGE, &[])
                    .map_err(|e| format!("clearing web storage: {e}"))?;
                w.session
                    .delete_all_cookies()
                    .map_err(|e| format!("deleting cookies: {e}"))?;
                w.session
                    .navigate("about:blank")
                    .map_err(|e| format!("leaving the page: {e}"))
            }
            Self::Cdp(c) => c
                .renew(window)
                .map_err(|e| format!("replacing the browser context: {e}")),
        }
    }

    pub fn navigate(&self, url: &str) -> Result<(), Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.navigate(url)?),
            Self::Cdp(c) => c.navigate(url).map_err(Error::Failed),
        }
    }

    pub fn refresh(&self) -> Result<(), Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.refresh()?),
            Self::Cdp(c) => c.reload().map_err(Error::Failed),
        }
    }

    pub fn current_url(&self) -> Result<String, Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.current_url()?),
            Self::Cdp(c) => c.current_url().map_err(Error::Failed),
        }
    }

    pub fn title(&self) -> Result<String, Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.title()?),
            Self::Cdp(c) => c.title().map_err(Error::Failed),
        }
    }

    /// The text of the body as rendered; `None` when there is no body.
    pub fn page_text(&self) -> Result<Option<String>, Error> {
        match self {
            Self::WebDriver(w) => {
                let Some(body) = w.session.find(Strategy::Css, "body")? else {
                    return Ok(None);
                };
                Ok(Some(w.session.text(&body)?))
            }
            Self::Cdp(c) => c.page_text().map_err(Error::Failed),
        }
    }

    /// The serialized document. Shadow roots and iframe contents are not in it.
    pub fn source(&self) -> Result<String, Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.source()?),
            Self::Cdp(c) => c.source().map_err(Error::Failed),
        }
    }

    /// A PNG of the viewport.
    pub fn screenshot(&self) -> Result<Vec<u8>, Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.screenshot()?),
            Self::Cdp(c) => c.screenshot().map_err(Error::Failed),
        }
    }

    pub fn set_window_size(&self, width: u32, height: u32) -> Result<(), Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.set_window_rect(width, height)?),
            Self::Cdp(_) => Err(Error::Failed("a CDP page is sized as it opens".to_string())),
        }
    }

    /// `script` is a function body; `args` reach it as `arguments`.
    pub fn execute(&self, script: &str, args: &[Value]) -> Result<Value, Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.execute(script, args)?),
            Self::Cdp(c) => c.execute(script, args).map_err(Error::Failed),
        }
    }

    /// One look over the document; `None` when nothing matches.
    pub fn find(&self, using: Strategy, value: &str) -> Result<Option<Element>, Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.find(using, value)?),
            Self::Cdp(c) => c.find(using, value, None),
        }
    }
}

/// One element.
impl Backend {
    /// The same look, from `element` down.
    pub fn find_in(
        &self,
        element: &Element,
        using: Strategy,
        value: &str,
    ) -> Result<Option<Element>, Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.find_in(element, using, value)?),
            Self::Cdp(c) => c.find(using, value, Some(element)),
        }
    }

    pub fn click(&self, element: &Element) -> Result<(), Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.click(element)?),
            Self::Cdp(c) => c.click(element),
        }
    }

    pub fn clear(&self, element: &Element) -> Result<(), Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.clear(element)?),
            Self::Cdp(c) => c.clear(element),
        }
    }

    pub fn send_keys(&self, element: &Element, text: &str) -> Result<(), Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.send_keys(element, text)?),
            Self::Cdp(c) => c.send_keys(element, text),
        }
    }

    /// Puts the file at `path` into a file input.
    pub fn attach_file(&self, element: &Element, path: &str) -> Result<(), Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.send_keys(element, path)?),
            Self::Cdp(c) => c.attach_file(element, path),
        }
    }

    /// The text as rendered.
    pub fn text(&self, element: &Element) -> Result<String, Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.text(element)?),
            Self::Cdp(c) => c.text(element),
        }
    }

    pub fn attribute(&self, element: &Element, name: &str) -> Result<Option<String>, Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.attribute(element, name)?),
            Self::Cdp(c) => c.attribute(element, name),
        }
    }

    pub fn property(&self, element: &Element, name: &str) -> Result<Value, Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.property(element, name)?),
            Self::Cdp(c) => c.property(element, name),
        }
    }

    pub fn outer_html(&self, element: &Element) -> Result<String, Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.outer_html(element)?),
            Self::Cdp(c) => c.outer_html(element),
        }
    }

    pub fn displayed(&self, element: &Element) -> Result<bool, Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.displayed(element)?),
            Self::Cdp(c) => c.displayed(element),
        }
    }

    pub fn selected(&self, element: &Element) -> Result<bool, Error> {
        match self {
            Self::WebDriver(w) => Ok(w.session.selected(element)?),
            Self::Cdp(c) => c.selected(element),
        }
    }
}
