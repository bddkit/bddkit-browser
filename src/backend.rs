//! The layer between the steps and the protocol that drives the browser.
//! Steps, element lookup and the instance call a `Backend` and see only the
//! types declared here; what goes over the wire is the variant's business.

use std::fmt;
use std::sync::{Arc, Mutex};

use serde_json::Value;
use url::Url;

use crate::bidi::Bidi;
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
    Failed(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSelector(m) | Self::Failed(m) => write!(f, "{m}"),
        }
    }
}

impl From<webdriver::Error> for Error {
    fn from(e: webdriver::Error) -> Self {
        if e.is_invalid_selector() {
            Self::InvalidSelector(e.to_string())
        } else {
            Self::Failed(e.to_string())
        }
    }
}

pub enum Backend {
    WebDriver(Box<WebDriver>),
    Cdp(Box<Cdp>),
}

/// What an operation a CDP session cannot do yet is told.
const NOT_READY: &str = "not supported on obscura yet";

/// A `WebDriver` classic session, and BiDi for its events when the driver
/// offers it.
pub struct WebDriver {
    session: Session,
    info: SessionInfo,
    bidi: Option<Bidi>,
}

/// The session's life.
impl Backend {
    /// Opens a context of its own; `buffers` fills from then on, so
    /// `connect_events` has nothing left to do.
    pub fn open_cdp(
        url: &Url,
        token: Option<&str>,
        buffers: &Arc<Mutex<Buffers>>,
        debug: bool,
    ) -> Result<Self, String> {
        Cdp::open(url, token, buffers, debug).map(|c| Self::Cdp(Box::new(c)))
    }

    fn webdriver(&self) -> Result<&WebDriver, Error> {
        match self {
            Self::WebDriver(w) => Ok(w),
            Self::Cdp(_) => Err(Error::Failed(NOT_READY.to_string())),
        }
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

    /// Fails when nothing fills the console and network buffers.
    pub fn require_events(&self) -> Result<(), Error> {
        match self {
            Self::WebDriver(w) if w.bidi.is_none() => Err(Error::Failed(
                "the session has no usable BiDi channel (the driver returned no webSocketUrl, or advertised one at wss://, which this version cannot connect to); the console and network steps need Chrome/Edge 116+, Firefox 129+, or a Grid that passes BiDi through over ws://"
                    .to_string(),
            )),
            Self::WebDriver(_) => Ok(()),
            // The buffers fill, but nothing shows them yet.
            Self::Cdp(_) => Err(Error::Failed(NOT_READY.to_string())),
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

    pub fn is_cdp(&self) -> bool {
        matches!(self, Self::Cdp(_))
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
    /// What a scenario leaves in the browser: web storage of the current
    /// origin, cookies, the page. Order matters — see `CLEAR_STORAGE`.
    pub fn clear_browser_state(&self) -> Result<(), String> {
        match self {
            Self::WebDriver(w) => {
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
            Self::Cdp(c) => {
                c.release_elements()
                    .map_err(|e| format!("releasing element handles: {e}"))?;
                c.run(CLEAR_STORAGE)
                    .map_err(|e| format!("clearing web storage: {e}"))?;
                c.clear_cookies()
                    .map_err(|e| format!("deleting cookies: {e}"))?;
                c.send_to("about:blank")
                    .map_err(|e| format!("leaving the page: {e}"))?;
                // A reply comes before the events its command caused: one
                // more round trip, and they are in before the buffers clear.
                c.run("").map_err(|e| format!("leaving the page: {e}"))
            }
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
        Ok(self.webdriver()?.session.screenshot()?)
    }

    pub fn set_window_size(&self, width: u32, height: u32) -> Result<(), Error> {
        Ok(self.webdriver()?.session.set_window_rect(width, height)?)
    }

    /// `script` is a function body; `args` reach it as `arguments`.
    pub fn execute(&self, script: &str, args: &[Value]) -> Result<Value, Error> {
        Ok(self.webdriver()?.session.execute(script, args)?)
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
