//! The Chrome `DevTools` Protocol: one socket, one isolated browser context and
//! one page in it, per instance.

mod click;
mod elements;
mod events;
mod fill;
#[cfg(test)]
mod tests;

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine;
use serde_json::{Value, json};
use tungstenite::http::HeaderValue;
use url::Url;

use crate::buffers::Buffers;
use crate::socket::{CONNECT_TIMEOUT, Connection, Load, Protocol};

/// How long one command may take, as long as a `WebDriver` command may.
const CALL_TIMEOUT: Duration = Duration::from_mins(2);

/// What a script's result goes through: the page writes it as JSON itself,
/// because `returnByValue` answers `"[object Object]"` for a circular object,
/// without an error. A part of the page is refused, or Obscura would write its
/// internals; it is told by its shape, since a frame has a `Node` of its own.
/// A list of nodes is written as the array `WebDriver` makes of it.
const TO_JSON: &str = "value => JSON.stringify(value, (key, v) => {
  if (v && (v.window === v || (typeof v.nodeType === 'number' && typeof v.nodeName === 'string'))) {
    throw 'the script returned an element, a document or a window: return its text or an attribute instead';
  }
  return v instanceof NodeList || v instanceof HTMLCollection ? Array.from(v) : v;
})";

/// Goes to every new page, ahead of the page's own scripts.
const LISTENER: &str = include_str!("listener.js");

/// One turn of the page's event loop.
const TURN: &str = "new Promise(r => setTimeout(r, 0))";

/// One scenario's browser context and the page in it.
struct Page {
    context: String,
    /// The session of the page, which every command about it carries.
    session: String,
}

pub struct Cdp {
    connection: Connection,
    page: Mutex<Page>,
    /// How long a navigation may take, its `load` included. Obscura gives up
    /// on a resource that hangs after 30s and only then fires `load`.
    load_timeout: Duration,
}

/// The `ws://` endpoint behind `url`: itself, or what `/json/version` names.
fn endpoint(url: &Url, authorization: Option<&HeaderValue>) -> Result<Url, String> {
    if url.scheme() != "http" {
        return Ok(url.clone());
    }
    // A CDP endpoint behind a path prefix keeps it: `join` would drop a last
    // segment that has no `/` after it.
    let mut version = url.clone();
    version.set_path(&format!(
        "{}/json/version",
        url.path().trim_end_matches('/')
    ));
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(CONNECT_TIMEOUT))
        .build()
        .new_agent();
    let mut request = agent.get(version.as_str());
    if let Some(value) = authorization {
        request = request.header("Authorization", value);
    }
    let mut response = request.call().map_err(|e| format!("{version}: {e}"))?;
    let status = response.status().as_u16();
    let body = response.body_mut().read_to_string().unwrap_or_default();
    if status != 200 {
        let body: String = body.chars().take(200).collect();
        return Err(format!("{version}: HTTP {status}: {body}"));
    }
    let body: Value =
        serde_json::from_str(&body).map_err(|e| format!("{version}: not JSON: {e}"))?;
    let named = string(&body, "webSocketDebuggerUrl").map_err(|e| format!("{version}: {e}"))?;
    Url::parse(&named).map_err(|e| format!("{version}: webSocketDebuggerUrl {named:?}: {e}"))
}

fn string(value: &Value, key: &str) -> Result<String, String> {
    value[key]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| format!("the reply has no {key:?}"))
}

/// A page in `context`, attached, with the domains the steps read enabled and a
/// viewport of the size of `window`: a new context does not inherit the one
/// before. Under `WebDriver`, `window` is the size of the outer window.
fn attach(
    connection: &Connection,
    context: &str,
    (width, height): (u32, u32),
) -> Result<String, String> {
    let target = connection.call(
        "Target.createTarget",
        &json!({"url": "about:blank", "browserContextId": context}),
        None,
    )?;
    let attached = connection.call(
        "Target.attachToTarget",
        &json!({"targetId": string(&target, "targetId")?, "flatten": true}),
        None,
    )?;
    let session = string(&attached, "sessionId")?;
    connection.record_session(&session);
    for (method, params) in [
        ("Page.enable", json!({})),
        (
            "Page.addScriptToEvaluateOnNewDocument",
            json!({"source": LISTENER}),
        ),
        ("Page.setLifecycleEventsEnabled", json!({"enabled": true})),
        ("Runtime.enable", json!({})),
        ("Network.enable", json!({})),
        // With `Network` alone Obscura reports a request once it is answered,
        // and a redirected one under its final address. It makes no request of
        // this type, so nothing is paused and nothing has to be answered, but
        // every request is now reported as it is sent. If it ever matches the
        // type in the other place too, those events stop without an error:
        // the request that is never answered, in `tests/e2e`, guards this.
        (
            "Fetch.enable",
            json!({"patterns": [{"urlPattern": "*", "resourceType": "CSPViolationReport"}]}),
        ),
        ("DOM.enable", json!({})),
    ] {
        connection.call(method, &params, Some(&session))?;
    }
    connection.call(
        "Emulation.setDeviceMetricsOverride",
        &json!({"width": width, "height": height, "deviceScaleFactor": 1, "mobile": false}),
        Some(&session),
    )?;
    Ok(session)
}

fn dispose(connection: &Connection, context: &str) -> Result<(), String> {
    connection
        .call(
            "Target.disposeBrowserContext",
            &json!({"browserContextId": context}),
            None,
        )
        .map(drop)
}

/// A context of its own with a page in it.
fn new_page(connection: &Connection, window: (u32, u32)) -> Result<Page, String> {
    let context = connection.call("Target.createBrowserContext", &json!({}), None)?;
    let context = string(&context, "browserContextId")?;
    match attach(connection, &context, window) {
        Ok(session) => Ok(Page { context, session }),
        Err(e) => {
            let _ = dispose(connection, &context);
            Err(e)
        }
    }
}

impl Cdp {
    /// Connects and opens a context of its own. `buffers` receives the page's
    /// console and network events from then on.
    pub fn open(
        url: &Url,
        token: Option<&str>,
        window: (u32, u32),
        buffers: &Arc<Mutex<Buffers>>,
        debug: bool,
    ) -> Result<Self, String> {
        // The error of a value that is no header must not repeat it.
        let authorization = token
            .map(|t| HeaderValue::from_str(&format!("Bearer {t}")))
            .transpose()
            .map_err(|_| "\"token\" cannot be sent in an HTTP header".to_string())?;
        let sent = if token.is_some() {
            "a token was sent"
        } else {
            "no token was sent"
        };
        let connection = endpoint(url, authorization.as_ref())
            .and_then(|ws| {
                // Named here: `/json/version` may point somewhere else than
                // the URL the caller reports.
                Connection::open(
                    Protocol::Cdp,
                    &ws,
                    authorization.as_ref(),
                    Arc::clone(buffers),
                    debug,
                    CALL_TIMEOUT,
                )
                .map_err(|e| format!("{ws}: {e}"))
            })
            .map_err(|e| format!("{e} ({sent})"))?;
        let page = new_page(&connection, window)?;
        Ok(Self {
            connection,
            page: Mutex::new(page),
            load_timeout: CALL_TIMEOUT,
        })
    }

    fn page(&self) -> MutexGuard<'_, Page> {
        self.page.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A new context and page in place of the old ones, which are disposed of
    /// with everything their pages stored and every page they opened.
    pub fn renew(&self, window: (u32, u32)) -> Result<(), String> {
        let new = new_page(&self.connection, window)?;
        let old = std::mem::replace(&mut *self.page(), new);
        dispose(&self.connection, &old.context)
    }

    /// For the trace.
    pub fn describe(&self) -> String {
        let page = self.page();
        format!("CDP context {} (session {})", page.context, page.session)
    }

    pub fn last_exchange(&self) -> Option<String> {
        self.connection.last_exchange()
    }

    pub fn set_debug(&self, on: bool) {
        self.connection.set_debug(on);
    }

    fn call(&self, method: &str, params: &Value) -> Result<Value, String> {
        let session = self.page().session.clone();
        self.connection.call(method, params, Some(&session))
    }

    /// The value of a JavaScript expression; `null` when it has none.
    fn evaluate(&self, expression: &str) -> Result<Value, String> {
        self.run(&json!({"expression": expression, "returnByValue": true}))
    }

    /// `Runtime.evaluate`; what the page threw is the error, without the stack.
    fn run(&self, params: &Value) -> Result<Value, String> {
        let mut reply = self.call("Runtime.evaluate", params)?;
        let Some(details) = reply.get("exceptionDetails") else {
            return Ok(reply["result"]["value"].take());
        };
        // Only a thrown `Error` has a description.
        let exception = &details["exception"];
        let thrown = exception["description"]
            .as_str()
            .or_else(|| exception["value"].as_str())
            .or_else(|| details["text"].as_str())
            .unwrap_or("the script threw");
        let message = thrown.split("\n    at ").next().unwrap_or(thrown);
        Err(format!("Runtime.evaluate: {message}"))
    }

    /// Runs `script` as the body of a function, `this` being `window` and
    /// `args` its `arguments`; a promise is awaited.
    pub fn execute(&self, script: &str, args: &[Value]) -> Result<Value, String> {
        // The script comes first: a failure dump cuts a long command short.
        // It is inside nothing that binds a name, so no name of ours hides a
        // global of the page.
        let expression = format!(
            "Promise.resolve((function(){{ {script}\n}}).apply(window, {})).then({TO_JSON})",
            json!(args)
        );
        let params = json!({"expression": expression, "returnByValue": true, "awaitPromise": true});
        match self.run(&params)? {
            // `undefined`, a function or a symbol: JSON has no text for it.
            Value::String(text) => serde_json::from_str(&text)
                .map_err(|e| format!("the result of the script is not JSON: {e}")),
            _ => Ok(Value::Null),
        }
    }

    /// A PNG of the viewport. A build of Obscura without rendering refuses it.
    pub fn screenshot(&self) -> Result<Vec<u8>, String> {
        let reply = self.call("Page.captureScreenshot", &json!({"format": "png"}))?;
        let data = string(&reply, "data").map_err(|e| format!("Page.captureScreenshot: {e}"))?;
        base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|e| format!("Page.captureScreenshot: the screenshot is not base64: {e}"))
    }

    /// Obscura holds events back while the page waits on a timer, and one turn
    /// of its event loop lets them out. A page that never gives one, with a
    /// fake `setTimeout`, is no error; one that was left meanwhile is waited
    /// for once more.
    pub fn settle(&self) -> Result<(), String> {
        let params = json!({"expression": TURN, "awaitPromise": true, "timeout": 1000});
        let mut outcome = self.run(&params);
        if matches!(&outcome, Err(e) if e.contains("Execution context was destroyed")) {
            outcome = self.run(&params);
        }
        match outcome {
            Err(e) if !e.contains("promise did not settle within") => Err(e),
            _ => Ok(()),
        }
    }

    /// Asks the page for nothing: the events an earlier command caused are in
    /// once this one is answered.
    pub fn round_trip(&self) -> Result<(), String> {
        self.evaluate("(function(){})()").map(drop)
    }

    fn evaluate_text(&self, expression: &str) -> Result<String, String> {
        match self.evaluate(expression)? {
            Value::String(text) => Ok(text),
            other => Err(format!("Runtime.evaluate: {expression} is {other}")),
        }
    }

    pub fn current_url(&self) -> Result<String, String> {
        self.evaluate_text("location.href")
    }

    pub fn title(&self) -> Result<String, String> {
        self.evaluate_text("document.title")
    }

    /// The serialized document, doctype included.
    pub fn source(&self) -> Result<String, String> {
        let document = self.call("DOM.getDocument", &json!({"depth": 0}))?;
        // Obscura numbers this node 0.
        let node = &document["root"]["nodeId"];
        let reply = self.call("DOM.getOuterHTML", &json!({"nodeId": node}))?;
        string(&reply, "outerHTML").map_err(|e| format!("DOM.getOuterHTML: {e}"))
    }

    /// The top frame as `Page.getFrameTree` has it: id, `loaderId`, URL.
    fn top_frame(&self) -> Result<Value, String> {
        let mut tree = self.call("Page.getFrameTree", &json!({}))?;
        Ok(tree["frameTree"]["frame"].take())
    }

    /// Waits, until `load_timeout` after `started`, for the `load` of the
    /// document `frame` is on. `returned` is the `loaderId` the command named;
    /// another one counts when it is not `before` and the frame is on it now,
    /// which is where a page that redirected itself ends up: only that
    /// document fires `load`. `Page.loadEventFired` is not enough: it does not
    /// say which document it is about, and a late one of an old page would do.
    fn wait_load(
        &self,
        loads: &Receiver<Load>,
        started: Instant,
        frame: &str,
        returned: Option<&str>,
        before: Option<&str>,
    ) -> Result<(), String> {
        loop {
            let left = self.load_timeout.saturating_sub(started.elapsed());
            match loads.recv_timeout(left) {
                Ok(load) if load.frame != frame || before == Some(&load.loader) => {}
                Ok(load) => {
                    if returned == Some(&load.loader)
                        || self.top_frame()?["loaderId"] == load.loader.as_str()
                    {
                        return Ok(());
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    return Err(format!("no load event within {:?}", self.load_timeout));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(self.connection.closed_reason());
                }
            }
        }
    }

    /// `Page.reload`, then the `load` of the top frame's next document.
    pub fn reload(&self) -> Result<(), String> {
        let frame = self.top_frame()?;
        let url = string(&frame, "url").map_err(|e| format!("Page.getFrameTree: {e}"))?;
        let failed = |e: String| format!("cannot reload {url}: {e}");
        let id = string(&frame, "id").map_err(failed)?;
        let before = string(&frame, "loaderId").map_err(failed)?;
        let loads = self.connection.watch_loads();
        let started = Instant::now();
        self.call("Page.reload", &json!({})).map_err(failed)?;
        self.wait_load(&loads, started, &id, None, Some(&before))
            .map_err(failed)
    }

    /// `Page.navigate`, its refusal in either form an error. Returns when the
    /// browser answers, which is not a promise that the page has loaded.
    fn send_to(&self, url: &str) -> Result<Value, String> {
        let reply = self.call("Page.navigate", &json!({"url": url}))?;
        match reply["errorText"].as_str() {
            Some(error) if !error.is_empty() => Err(format!("Page.navigate: {error}")),
            _ => Ok(reply),
        }
    }

    /// Returns once the new page has loaded, as a `WebDriver` navigation does.
    pub fn navigate(&self, url: &str) -> Result<(), String> {
        let failed = |e: String| format!("cannot open {url}: {e}");
        let loads = self.connection.watch_loads();
        let started = Instant::now();
        let reply = self.send_to(url).map_err(failed)?;
        // A navigation within one document has no `loaderId` and loads nothing.
        let Some(loader) = reply["loaderId"].as_str() else {
            return Ok(());
        };
        let frame = string(&reply, "frameId").map_err(failed)?;
        self.wait_load(&loads, started, &frame, Some(loader), None)
            .map_err(failed)
    }

    /// Who answers: `Chrome/<version>` for Obscura too.
    pub fn product(&self) -> Result<String, String> {
        let reply = self
            .connection
            .call("Browser.getVersion", &json!({}), None)?;
        Ok(reply["product"].as_str().unwrap_or("").to_string())
    }

    /// Disposes the context, then closes the socket. `Instance::close` calls
    /// it once.
    pub fn close(&self) -> Result<(), String> {
        let context = self.page().context.clone();
        let result = dispose(&self.connection, &context);
        self.connection.shutdown();
        result
    }
}
