//! CDP events folded into the instance's `Buffers`, in the words the BiDi side
//! uses: the same levels and sources, times in milliseconds.

use std::time::Duration;

use serde_json::Value;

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

impl Buffers {
    /// Folds one CDP event in. Anything but the four read here is ignored.
    pub fn apply_cdp(&mut self, event: &Value) {
        let params = &event["params"];
        match event["method"].as_str() {
            Some("Runtime.consoleAPICalled") => {
                let args = params["args"].as_array().into_iter().flatten();
                self.console.push(ConsoleEntry {
                    level: match params["type"].as_str() {
                        Some("error" | "assert") => "error",
                        Some("warning") => "warn",
                        Some("debug" | "trace") => "debug",
                        _ => "info",
                    }
                    .to_string(),
                    text: args.map(argument).collect::<Vec<_>>().join(" "),
                    source: "console".to_string(),
                    timestamp: millis(&params["timestamp"], 1000.0),
                });
            }
            Some("Runtime.exceptionThrown") => {
                let details = &params["exceptionDetails"];
                let thrown = details["exception"]["description"].as_str();
                self.console.push(ConsoleEntry {
                    level: "error".to_string(),
                    text: thrown.map_or_else(|| text(&details["text"]), str::to_string),
                    source: "javascript".to_string(),
                    timestamp: millis(&params["timestamp"], 1000.0),
                });
            }
            Some("Network.requestWillBeSent") => self.network.push(NetworkEntry {
                request_id: text(&params["requestId"]),
                method: text(&params["request"]["method"]),
                url: text(&params["request"]["url"]),
                request_headers: headers(&params["request"]["headers"]),
                started_at: millis(&params["wallTime"], 1.0),
                status: None,
                response_headers: Vec::new(),
                completed_at: None,
            }),
            Some("Network.responseReceived") => {
                let id = params["requestId"].as_str().unwrap_or("");
                if let Some(entry) = self.network.iter_mut().rev().find(|e| e.request_id == id) {
                    entry.status = params["response"]["status"]
                        .as_u64()
                        .and_then(|s| u16::try_from(s).ok());
                    entry.response_headers = headers(&params["response"]["headers"]);
                    // ponytail: Obscura's `timestamp` is wall time; a browser
                    // with a monotonic one needs the offset from `wallTime`.
                    entry.completed_at = Some(millis(&params["timestamp"], 1.0));
                }
            }
            _ => {}
        }
    }
}
