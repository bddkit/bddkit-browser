//! The Chrome `DevTools` Protocol: one socket, one isolated browser context and
//! one page in it, per instance.

mod connection;
mod events;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tungstenite::http::HeaderValue;
use url::Url;

use crate::buffers::Buffers;
use connection::{CONNECT_TIMEOUT, Connection};

/// How long one command may take, as long as a `WebDriver` command may.
const CALL_TIMEOUT: Duration = Duration::from_mins(2);

pub struct Cdp {
    connection: Connection,
    context: String,
    /// The session of the page, which every command about it carries.
    session: String,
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

/// A page in `context`, attached and with the domains the steps read enabled.
fn attach(connection: &Connection, context: &str) -> Result<String, String> {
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
        ("Page.setLifecycleEventsEnabled", json!({"enabled": true})),
        ("Runtime.enable", json!({})),
        ("Network.enable", json!({})),
        ("DOM.enable", json!({})),
    ] {
        connection.call(method, &params, Some(&session))?;
    }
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

impl Cdp {
    /// Connects and opens a context of its own. `buffers` receives the page's
    /// console and network events from then on.
    pub fn open(
        url: &Url,
        token: Option<&str>,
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
                    &ws,
                    authorization.as_ref(),
                    Arc::clone(buffers),
                    debug,
                    CALL_TIMEOUT,
                )
                .map_err(|e| format!("{ws}: {e}"))
            })
            .map_err(|e| format!("{e} ({sent})"))?;
        let context = connection.call("Target.createBrowserContext", &json!({}), None)?;
        let context = string(&context, "browserContextId")?;
        match attach(&connection, &context) {
            Ok(session) => Ok(Self {
                connection,
                context,
                session,
            }),
            Err(e) => {
                let _ = dispose(&connection, &context);
                Err(e)
            }
        }
    }

    /// For the trace.
    pub fn describe(&self) -> String {
        format!("CDP context {} (session {})", self.context, self.session)
    }

    pub fn last_exchange(&self) -> Option<String> {
        self.connection.last_exchange()
    }

    pub fn set_debug(&self, on: bool) {
        self.connection.set_debug(on);
    }

    fn call(&self, method: &str, params: &Value) -> Result<Value, String> {
        self.connection.call(method, params, Some(&self.session))
    }

    /// Runs `script`, a function body, for its effect.
    pub fn run(&self, script: &str) -> Result<(), String> {
        let reply = self.call(
            "Runtime.evaluate",
            &json!({"expression": format!("(function(){{ {script} }})()"), "returnByValue": true}),
        )?;
        let Some(details) = reply.get("exceptionDetails") else {
            return Ok(());
        };
        // Only a thrown `Error` has a description.
        let exception = &details["exception"];
        let thrown = exception["description"]
            .as_str()
            .or_else(|| exception["value"].as_str())
            .or_else(|| details["text"].as_str())
            .unwrap_or("the script threw");
        Err(format!("Runtime.evaluate: {thrown}"))
    }

    /// Every cookie of this context, whatever its domain.
    pub fn clear_cookies(&self) -> Result<(), String> {
        self.call("Network.clearBrowserCookies", &json!({}))
            .map(drop)
    }

    /// Returns when the browser answers, which is not a promise that the page
    /// has loaded.
    pub fn navigate(&self, url: &str) -> Result<(), String> {
        let reply = self.call("Page.navigate", &json!({"url": url}))?;
        match reply["errorText"].as_str() {
            Some(error) if !error.is_empty() => Err(format!("Page.navigate: {error}")),
            _ => Ok(()),
        }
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
        let result = dispose(&self.connection, &self.context);
        self.connection.shutdown();
        result
    }
}
