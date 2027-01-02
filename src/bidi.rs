//! WebDriver BiDi: the events of the session, folded into the instance's
//! `Buffers`, and the few commands `WebDriver` classic has no word for.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use url::Url;

use crate::buffers::{Buffers, ConsoleEntry, NetworkEntry};
use crate::socket::{Connection, Protocol};

const EVENTS: [&str; 3] = [
    "log.entryAdded",
    "network.beforeRequestSent",
    "network.responseCompleted",
];

fn headers(v: &Value) -> Vec<(String, String)> {
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|h| {
                    (
                        h["name"].as_str().unwrap_or("").to_string(),
                        h["value"]["value"].as_str().unwrap_or("").to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The entry of the request an event is about, not yet answered.
fn requested(params: &Value) -> NetworkEntry {
    let request = &params["request"];
    NetworkEntry {
        request_id: request["request"].as_str().unwrap_or("").to_string(),
        redirect_count: params["redirectCount"].as_u64().unwrap_or(0),
        method: request["method"].as_str().unwrap_or("").to_string(),
        url: request["url"].as_str().unwrap_or("").to_string(),
        request_headers: headers(&request["headers"]),
        started_at: params["timestamp"].as_u64().unwrap_or(0),
        status: None,
        response_headers: Vec::new(),
        completed_at: None,
        redirected_to: None,
        failed: false,
    }
}

impl Buffers {
    /// Folds one BiDi message in. Anything that is not one of the three
    /// subscribed events is ignored — command replies included.
    pub fn apply(&mut self, message: &Value) {
        let params = &message["params"];
        match message["method"].as_str() {
            Some("log.entryAdded") => self.console.push(ConsoleEntry {
                level: params["level"].as_str().unwrap_or("").to_string(),
                text: params["text"].as_str().unwrap_or("").to_string(),
                source: params["type"].as_str().unwrap_or("console").to_string(),
                timestamp: params["timestamp"].as_u64().unwrap_or(0),
            }),
            Some("network.beforeRequestSent") => self.network.push(requested(params)),
            Some("network.responseCompleted") => {
                let id = params["request"]["request"].as_str().unwrap_or("");
                // Not the newest entry with the id: the hops of a redirect
                // chain share it.
                let hop = params["redirectCount"].as_u64().unwrap_or(0);
                let found = self
                    .network
                    .iter()
                    .rposition(|e| e.request_id == id && e.redirect_count == hop);
                // Chrome now and then sends no `beforeRequestSent` for the
                // last hop of a redirect; the response carries the request too.
                let index = found.unwrap_or_else(|| {
                    self.network.push(requested(params));
                    self.network.len() - 1
                });
                let entry = &mut self.network[index];
                entry.status = params["response"]["status"]
                    .as_u64()
                    .and_then(|s| u16::try_from(s).ok());
                entry.response_headers = headers(&params["response"]["headers"]);
                entry.completed_at = params["timestamp"].as_u64();
            }
            _ => {}
        }
    }
}

/// How long a command may take; the subscribe, which opens the channel, less.
const CALL_TIMEOUT: Duration = Duration::from_secs(30);
const SUBSCRIBE_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a page may take to answer before its events are read.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(10);
const SETTLE_PAUSE: Duration = Duration::from_millis(50);

/// A command the driver did not carry out.
#[derive(Debug)]
pub struct Refused {
    /// The protocol's error code; `None` when there was no answer at all.
    pub code: Option<String>,
    pub message: String,
}

pub struct Bidi {
    connection: Connection,
}

impl Bidi {
    pub fn connect(
        ws_url: &str,
        buffers: Arc<Mutex<Buffers>>,
        debug: bool,
    ) -> Result<Self, String> {
        let url = Url::parse(ws_url).map_err(|e| format!("BiDi socket {ws_url}: {e}"))?;
        let connection = Connection::open(
            Protocol::Bidi,
            &url,
            None,
            buffers,
            debug,
            SUBSCRIBE_TIMEOUT,
        )
        .map_err(|e| format!("BiDi socket {ws_url}: {e}"))?;
        let bidi = Self { connection };
        bidi.send(
            "session.subscribe",
            &json!({"events": EVENTS}),
            SUBSCRIBE_TIMEOUT,
        )
        .map_err(|e| format!("BiDi subscribe: {}", e.message))?;
        Ok(bidi)
    }

    /// Sends one command and waits for its `result`.
    pub fn call(&self, method: &str, params: &Value) -> Result<Value, Refused> {
        self.send(method, params, CALL_TIMEOUT)
    }

    /// Waits until the events the page has caused so far are in the buffers.
    /// The socket is not ordered against the classic session, so a command can
    /// be answered before its events arrive. An evaluation goes through the
    /// page, and the driver sends its reply after the events that came first.
    pub fn settle(&self, tab: &str) -> Result<(), String> {
        let params = json!({"expression": "0", "target": {"context": tab}, "awaitPromise": false});
        let deadline = Instant::now() + SETTLE_TIMEOUT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let Err(e) = self.send("script.evaluate", &params, left) else {
                return Ok(());
            };
            match e.code.as_deref() {
                // A closed tab has nothing more to say.
                Some("no such frame") => return Ok(()),
                // No answer, or a driver that cannot be asked.
                None | Some("unknown command" | "unsupported operation") => return Err(e.message),
                // The page is navigating: wait for the one that replaces it.
                Some(_) if Instant::now() < deadline => std::thread::sleep(SETTLE_PAUSE),
                Some(_) => return Err(e.message),
            }
        }
    }

    fn send(&self, method: &str, params: &Value, deadline: Duration) -> Result<Value, Refused> {
        let mut reply = self
            .connection
            .request(method, params, None, deadline)
            .map_err(|message| Refused {
                code: None,
                message,
            })?;
        if reply["type"] == "success" {
            return Ok(reply["result"].take());
        }
        let text = reply["message"].as_str().unwrap_or("unknown error");
        Err(Refused {
            code: reply["error"].as_str().map(str::to_string),
            message: format!("{method}: {text}"),
        })
    }

    pub fn set_debug(&self, on: bool) {
        self.connection.set_debug(on);
    }

    /// Stops the reader and closes the socket. Idempotent.
    pub fn close(&self) {
        self.connection.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use serde_json::json;

    #[test]
    fn a_socket_that_never_acknowledges_the_subscribe_times_out() {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            let _ws = tungstenite::accept(stream).expect("handshake");
            // Keep the connection open without ever answering the
            // subscribe, past the client's own 5s deadline, then let it
            // close (dropping the stream would report a broken pipe
            // instead of the timeout this test wants to see).
            std::thread::sleep(Duration::from_millis(5300));
        });
        let started = Instant::now();
        let result = Bidi::connect(&format!("ws://{addr}"), Arc::default(), false);
        let Err(err) = result else {
            panic!("no ack ever arrives")
        };
        assert!(err.contains("no reply within 5s"), "{err}");
        assert!(
            started.elapsed() < Duration::from_secs(7),
            "the wait must be bounded, not unbounded: {:?}",
            started.elapsed()
        );
        handle.join().expect("server thread");
    }

    fn request_sent(id: &str, method: &str, url: &str, ts: u64) -> Value {
        json!({"type": "event", "method": "network.beforeRequestSent", "params": {
            "timestamp": ts,
            "request": {"request": id, "method": method, "url": url,
                        "headers": [{"name": "accept", "value": {"type": "string", "value": "*/*"}}]}
        }})
    }

    fn response_completed(id: &str, status: u16, ts: u64) -> Value {
        json!({"type": "event", "method": "network.responseCompleted", "params": {
            "timestamp": ts,
            "request": {"request": id},
            "response": {"status": status, "headers": [{"name": "content-type", "value": {"type": "string", "value": "application/json"}}]}
        }})
    }

    #[test]
    fn console_entries_keep_level_text_and_source() {
        let mut b = Buffers::default();
        b.apply(&json!({"type": "event", "method": "log.entryAdded", "params": {"type": "console", "level": "error", "text": "boom", "timestamp": 5}}));
        b.apply(&json!({"type": "event", "method": "log.entryAdded", "params": {"type": "javascript", "level": "error", "text": "Error: uncaught", "timestamp": 6}}));
        b.apply(&json!({"type": "event", "method": "log.entryAdded", "params": {"type": "console", "level": "info", "text": "fine", "timestamp": 7}}));
        assert_eq!(b.console.len(), 3);
        assert_eq!(b.console[1].source, "javascript");
        assert_eq!(b.errors().count(), 2);
    }

    #[test]
    fn a_response_is_joined_onto_its_request_by_id() {
        let mut b = Buffers::default();
        b.apply(&request_sent(
            "r1",
            "POST",
            "http://app.test/api/orders",
            10,
        ));
        b.apply(&request_sent("r2", "GET", "http://app.test/dashboard", 11));
        b.apply(&response_completed("r1", 201, 12));
        assert_eq!(b.network.len(), 2);
        assert_eq!(b.network[0].status, Some(201));
        assert_eq!(
            b.network[0].response_headers[0],
            ("content-type".to_string(), "application/json".to_string())
        );
        assert_eq!(b.network[1].status, None);
        assert_eq!(
            b.last_to("/api/orders").map(|e| e.method.as_str()),
            Some("POST")
        );
        assert!(b.last_to("/nope").is_none());
    }

    /// The hops of a redirect chain share one request id, and a response may
    /// arrive after the next hop's request.
    #[test]
    fn a_late_response_of_a_redirect_stays_with_its_own_hop() {
        let hop = |method: &str, n: u64, status: Option<u16>| {
            let mut event = match status {
                Some(status) => response_completed("r1", status, n),
                None => request_sent("r1", "GET", &format!("http://app.test/{method}"), n),
            };
            event["params"]["redirectCount"] = json!(n);
            event
        };
        let mut b = Buffers::default();
        for event in [
            hop("a", 0, None),
            hop("a", 0, Some(307)),
            hop("b", 1, None),
            hop("landing", 2, None),
            hop("b", 1, Some(307)),
        ] {
            b.apply(&event);
        }
        assert_eq!(b.network[1].status, Some(307));
        assert_eq!(b.network[2].status, None);
        b.apply(&hop("landing", 2, Some(200)));
        assert_eq!(b.network[2].status, Some(200));
    }

    #[test]
    fn a_response_without_its_request_event_is_still_recorded() {
        let mut b = Buffers::default();
        b.apply(&request_sent("r1", "GET", "http://app.test/b", 1));
        let mut event = response_completed("r1", 200, 2);
        event["params"]["redirectCount"] = json!(1);
        event["params"]["request"]["method"] = json!("GET");
        event["params"]["request"]["url"] = json!("http://app.test/landing");
        b.apply(&event);
        assert_eq!(b.network[0].status, None);
        assert_eq!(b.last_to("/landing").and_then(|e| e.status), Some(200));
    }

    #[test]
    fn unknown_events_and_command_replies_are_ignored() {
        let mut b = Buffers::default();
        b.apply(&json!({"id": 1, "type": "success", "result": {}}));
        b.apply(&json!({"type": "event", "method": "browsingContext.load", "params": {}}));
        assert!(b.console.is_empty() && b.network.is_empty());
        b.apply(&request_sent("r1", "GET", "http://a/b", 1));
        b.clear();
        assert!(b.network.is_empty());
    }
}
