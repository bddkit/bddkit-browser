//! CDP events folded into the instance's `Buffers`, in the words the BiDi side
//! uses: the same levels and sources, times in milliseconds.

use std::time::Duration;

use serde_json::Value;
use url::Url;

use crate::buffers::{Buffers, ConsoleEntry, NetworkEntry};

fn text(value: &Value) -> String {
    value.as_str().unwrap_or("").to_string()
}

/// CDP times are fractional: the console's in milliseconds, the network's in
/// seconds.
fn millis(value: &Value, per_second: f64) -> u64 {
    Duration::try_from_secs_f64(value.as_f64().unwrap_or(0.0) / per_second)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

/// The URL as it was sent: without its fragment.
fn sent(url: &str) -> Option<Url> {
    let mut url = Url::parse(url).ok()?;
    url.set_fragment(None);
    Some(url)
}

fn headers(value: &Value) -> Vec<(String, String)> {
    let map = value.as_object().into_iter().flatten();
    map.map(|(name, value)| (name.clone(), text(value)))
        .collect()
}

/// One `console.*` argument: a primitive carries `value`, an object only its
/// description, `null` and `undefined` neither.
fn argument(value: &Value) -> String {
    match &value["value"] {
        Value::String(s) => s.clone(),
        Value::Null => ["description", "subtype", "type"]
            .iter()
            .find_map(|key| value[*key].as_str())
            .unwrap_or("")
            .to_string(),
        other => other.to_string(),
    }
}

/// What Obscura puts ahead of an error it caught for the page, and `listener.js`
/// ahead of a rejection: the error is the second argument.
const CAUGHT_FOR_THE_PAGE: [&str; 9] = [
    "Timer error:",
    "Interval error:",
    "Animation frame error:",
    "Posted task error:",
    "Canvas callback error:",
    "Worker error:",
    "message listener failed:",
    "Dynamic inline script error:",
    "bddkit:unhandledrejection",
];

/// Ahead of a throw in an inserted module, and of a script that did not load.
const FETCH_ERROR: &str = "Dynamic script fetch error:";

/// Whether what follows `FETCH_ERROR` says that the script did not load, which
/// Chrome does not log. Anything else is an error of the page, whose own
/// message may well contain `HTTP 404`.
fn not_loaded(error: &str) -> bool {
    let status = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    error.starts_with("Failed to fetch module ")
        || error.starts_with("error sending request for url (")
        || error.strip_prefix("HTTP ").is_some_and(status)
        || error
            .strip_prefix("Module ")
            .and_then(|rest| rest.rsplit_once(" returned HTTP "))
            .is_some_and(|(_, code)| status(code))
}

fn caught_for_the_page(first: &str) -> bool {
    CAUGHT_FOR_THE_PAGE.contains(&first)
        || (first.starts_with("Dynamic script error (") && first.ends_with("):"))
}

impl Buffers {
    /// A `console.*` call. An error of the page reaches some of these rather
    /// than `Runtime.exceptionThrown`: it gets the source `javascript`.
    fn apply_console(&mut self, params: &Value) {
        let level = match params["type"].as_str() {
            Some("error" | "assert") => "error",
            Some("warning") => "warn",
            Some("debug" | "trace") => "debug",
            _ => "info",
        };
        let args = params["args"].as_array().into_iter().flatten();
        let mut args: Vec<String> = args.map(argument).collect();
        let thrown = self.thrown.take();
        let mut source = "console";
        if level == "error" {
            match args.as_slice() {
                // A throw in a microtask is reported twice.
                [only] if thrown.as_ref() == Some(only) => return,
                [first, error] if first == FETCH_ERROR && not_loaded(error) => return,
                [first, _] if first == FETCH_ERROR || caught_for_the_page(first) => {
                    source = "javascript";
                    args.remove(0);
                }
                _ => {}
            }
        }
        self.console.push(ConsoleEntry {
            level: level.to_string(),
            text: args.join(" "),
            source: source.to_string(),
            timestamp: millis(&params["timestamp"], 1000.0),
        });
    }

    /// The most recent request with the id the event is about.
    fn request(&self, params: &Value) -> Option<usize> {
        let id = params["requestId"].as_str()?;
        self.network.iter().rposition(|e| e.request_id == id)
    }

    fn apply_request(&mut self, params: &Value) {
        let url = text(&params["request"]["url"]);
        // Obscura sends a `fetch` that is redirected again under its id.
        if let Some(i) = self.request(params) {
            let before = &mut self.network[i];
            if before.status.is_none() && !before.failed {
                before.redirected_to = Some(url.clone());
            }
        }
        self.network.push(NetworkEntry {
            request_id: text(&params["requestId"]),
            redirect_count: 0,
            method: text(&params["request"]["method"]),
            url,
            request_headers: headers(&params["request"]["headers"]),
            started_at: millis(&params["wallTime"], 1.0),
            status: None,
            response_headers: Vec::new(),
            completed_at: None,
            redirected_to: None,
            failed: false,
        });
    }

    /// A response of another address than the request's is what is left of a
    /// redirect of a navigation: the status is the final one, so it goes to an
    /// entry of the final address, right after the request's own.
    fn apply_response(&mut self, params: &Value) {
        let Some(i) = self.request(params) else {
            return;
        };
        let response = &params["response"];
        let status = response["status"]
            .as_u64()
            .and_then(|s| u16::try_from(s).ok());
        let response_headers = headers(&response["headers"]);
        // ponytail: Obscura's `timestamp` is wall time; a browser with a
        // monotonic one needs the offset from `wallTime`.
        let completed_at = Some(millis(&params["timestamp"], 1.0));
        let entry = &mut self.network[i];
        let url = text(&response["url"]);
        match (sent(&entry.url), sent(&url)) {
            (Some(asked), Some(answered)) if asked != answered => {
                entry.redirected_to = Some(url.clone());
                let last = NetworkEntry {
                    request_id: entry.request_id.clone(),
                    redirect_count: 0,
                    // Obscura does not name it, and it is wrong after a 307
                    // or 308 to a `POST`.
                    method: "GET".to_string(),
                    url,
                    request_headers: Vec::new(),
                    started_at: entry.started_at,
                    status,
                    response_headers,
                    completed_at,
                    redirected_to: None,
                    failed: false,
                };
                self.network.insert(i + 1, last);
            }
            _ => {
                entry.status = status;
                entry.response_headers = response_headers;
                entry.completed_at = completed_at;
            }
        }
    }

    /// Folds one CDP event in. Anything but the five read here is ignored.
    pub fn apply_cdp(&mut self, event: &Value) {
        let params = &event["params"];
        match event["method"].as_str() {
            Some("Runtime.consoleAPICalled") => self.apply_console(params),
            Some("Runtime.exceptionThrown") => self.apply_exception(params),
            Some("Network.requestWillBeSent") => self.apply_request(params),
            Some("Network.responseReceived") => self.apply_response(params),
            Some("Network.loadingFailed") => {
                if let Some(i) = self.request(params) {
                    self.network[i].failed = true;
                }
            }
            _ => {}
        }
    }

    fn apply_exception(&mut self, params: &Value) {
        let details = &params["exceptionDetails"];
        let thrown = details["exception"]["description"]
            .as_str()
            .or_else(|| details["text"].as_str())
            .unwrap_or("");
        // Chrome does not say it for a thrown value that is no `Error`.
        let thrown = thrown.strip_prefix("Uncaught ").unwrap_or(thrown);
        self.thrown = Some(thrown.to_string());
        self.console.push(ConsoleEntry {
            level: "error".to_string(),
            text: thrown.to_string(),
            source: "javascript".to_string(),
            timestamp: millis(&params["timestamp"], 1000.0),
        });
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn console(args: &[&str]) -> Buffers {
        let args: Vec<_> = args
            .iter()
            .map(|a| json!({"type": "string", "value": a}))
            .collect();
        let mut buffers = Buffers::default();
        buffers.apply_cdp(&json!({"method": "Runtime.consoleAPICalled",
            "params": {"type": "error", "args": args, "timestamp": 1.0}}));
        buffers
    }

    fn entry(args: &[&str]) -> Option<(String, String)> {
        let entry = console(args).console.pop()?;
        Some((entry.source, entry.text))
    }

    #[test]
    fn an_error_caught_for_the_page_is_the_pages_error() {
        for first in CAUGHT_FOR_THE_PAGE
            .into_iter()
            .chain(["Dynamic script error (http://app.test/a.js):", FETCH_ERROR])
        {
            let expected = Some(("javascript".to_string(), "boom".to_string()));
            assert_eq!(entry(&[first, "boom"]), expected, "{first}");
            // Only as the first of exactly two arguments.
            let kept = entry(&[first, "a", "b"]).expect("an entry");
            assert_eq!(kept, ("console".to_string(), format!("{first} a b")));
        }
    }

    #[test]
    fn a_script_that_did_not_load_is_no_error_of_the_page() {
        for dropped in [
            "HTTP 404",
            "Module http://app.test/a.js returned HTTP 500",
            "Failed to fetch module http://app.test/a.js: refused",
            "error sending request for url (http://app.test/a.js)",
        ] {
            assert_eq!(entry(&[FETCH_ERROR, dropped]), None, "{dropped}");
        }
        for kept in [
            "the order service said HTTP 404",
            "HTTP 404 from the order service",
            "Module http://app.test/a.js returned HTTP 500, giving up",
            "HTTP ",
        ] {
            assert!(entry(&[FETCH_ERROR, kept]).is_some(), "{kept}");
        }
    }
}
