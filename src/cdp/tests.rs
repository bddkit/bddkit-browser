//! What the exports cannot show while no step runs over CDP: the buffers, the
//! last exchange and a deadline short enough to wait out.

use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tungstenite::Message;
use url::Url;

use super::connection::Connection;
use crate::buffers::Buffers;
use crate::config::InstanceConfig;
use crate::instance::Instance;

/// A server for one socket. `answer` gets each request and returns what to
/// send back, in order; a number is a pause of that many milliseconds.
fn server(answer: impl Fn(&Value) -> Vec<Value> + Send + 'static) -> Url {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let address = listener.local_addr().expect("address");
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().expect("accept");
        let mut socket = tungstenite::accept(stream).expect("handshake");
        while let Ok(message) = socket.read() {
            let Message::Text(text) = message else {
                continue;
            };
            let request: Value = serde_json::from_str(&text).expect("JSON");
            for reply in answer(&request) {
                match reply.as_u64() {
                    Some(pause) => std::thread::sleep(Duration::from_millis(pause)),
                    None => {
                        let _ = socket.send(Message::Text(reply.to_string().into()));
                    }
                }
            }
        }
    });
    Url::parse(&format!("ws://{address}")).expect("url")
}

fn connect(url: &Url, deadline: Duration) -> (Connection, Arc<Mutex<Buffers>>) {
    let buffers = Arc::default();
    let connection =
        Connection::open(url, None, Arc::clone(&buffers), false, deadline).expect("open");
    (connection, buffers)
}

/// The events as Obscura 0.2.9 sends them, cut to the keys that are read.
fn page_events(session: &str) -> Vec<Value> {
    let event = |method: &str, params: Value| json!({"method": method, "sessionId": session, "params": params});
    vec![
        event(
            "Network.requestWillBeSent",
            json!({"requestId": "fetch-1", "wallTime": 1_798_149_671.985_096,
                "timestamp": 1_798_149_671.985_096,
                "request": {"url": "http://app.test/api/orders", "method": "POST",
                    "headers": {"x-a": "1"}}}),
        ),
        event(
            "Network.responseReceived",
            json!({"requestId": "fetch-1", "timestamp": 1_798_149_672.5,
                "response": {"status": 404, "headers": {"content-type": "text/html"}}}),
        ),
        event(
            "Runtime.consoleAPICalled",
            json!({"type": "error", "timestamp": 1_798_149_671_982.116, "args": [
                {"type": "string", "value": "boom", "description": "boom"},
                {"type": "object", "className": "Object", "description": "Object"},
                {"type": "number", "value": 2, "description": "2"}]}),
        ),
        event(
            "Runtime.consoleAPICalled",
            json!({"type": "warning", "timestamp": 1.0, "args": [{"type": "string", "value": "w"}]}),
        ),
        event(
            "Runtime.consoleAPICalled",
            json!({"type": "log", "timestamp": 2.0, "args": []}),
        ),
        event(
            "Runtime.exceptionThrown",
            json!({"timestamp": 3.5, "exceptionDetails": {"text": "Uncaught",
                "exception": {"description": "Error: uncaught!\n    at <anonymous>:1:1"}}}),
        ),
        event("Page.lifecycleEvent", json!({"name": "load"})),
        event(
            "Runtime.consoleAPICalled",
            json!({"type": "trace", "timestamp": 4.0, "args": [
                {"type": "undefined"},
                {"type": "object", "subtype": "null", "value": null}]}),
        ),
    ]
}

#[test]
fn events_of_the_recorded_session_fill_the_buffers_and_no_others() {
    let url = server(|request| {
        let mut out = page_events("page-1-session-1");
        out.extend(page_events("page-1-session"));
        out.push(json!({"id": request["id"], "result": {}}));
        out
    });
    let (connection, buffers) = connect(&url, Duration::from_secs(5));
    connection.record_session("page-1-session-1");
    connection
        .call("Page.navigate", &json!({}), None)
        .expect("reply");
    let b = buffers.lock().expect("buffers");
    assert_eq!(b.network.len(), 1, "{:?}", b.network);
    let entry = b.last_to("/api/orders").expect("the request");
    assert_eq!(entry.method, "POST");
    assert_eq!(entry.status, Some(404));
    assert_eq!(
        entry.request_headers,
        [("x-a".to_string(), "1".to_string())]
    );
    assert_eq!(
        entry.response_headers,
        [("content-type".to_string(), "text/html".to_string())]
    );
    assert_eq!(entry.started_at, 1_798_149_671_985);
    assert_eq!(entry.completed_at, Some(1_798_149_672_500));
    let console: Vec<_> = b
        .console
        .iter()
        .map(|e| (e.level.as_str(), e.source.as_str(), e.text.as_str()))
        .collect();
    assert_eq!(
        console,
        [
            ("error", "console", "boom Object 2"),
            ("warn", "console", "w"),
            ("info", "console", ""),
            (
                "error",
                "javascript",
                "Error: uncaught!\n    at <anonymous>:1:1"
            ),
            ("debug", "console", "undefined null"),
        ]
    );
    assert_eq!(b.console[0].timestamp, 1_798_149_671_982);
}

#[test]
fn a_call_without_a_reply_fails_at_its_deadline_and_the_next_one_works() {
    let url = server(|request| {
        if request["method"] == "Page.navigate" {
            Vec::new()
        } else {
            vec![json!({"id": request["id"], "result": {}})]
        }
    });
    let (connection, _) = connect(&url, Duration::from_millis(200));
    let started = Instant::now();
    let error = connection
        .call("Page.navigate", &json!({}), None)
        .expect_err("no reply");
    assert!(error.contains("Page.navigate: no reply within"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(5));
    connection
        .call("Browser.getVersion", &json!({}), None)
        .expect("the socket is still good");
}

#[test]
fn the_last_exchange_holds_the_method_the_params_and_the_reply_or_the_error() {
    let url = server(|request| {
        let id = &request["id"];
        match request["method"].as_str() {
            Some("Page.navigate") => vec![json!({"id": id, "result": {"frameId": "page-1"}})],
            Some("Foo.bar") => {
                vec![json!({"id": id, "error": {"code": -32601, "message": "Unknown domain: Foo"}})]
            }
            _ => Vec::new(),
        }
    });
    let (connection, _) = connect(&url, Duration::from_millis(200));
    assert!(connection.last_exchange().is_none());
    for (method, params, needle) in [
        ("Page.navigate", json!({"url": "about:blank"}), "page-1"),
        ("Foo.bar", json!({"a": 1}), "Unknown domain: Foo"),
        ("Slow.call", json!({"b": 2}), "no reply within"),
    ] {
        let _ = connection.call(method, &params, None);
        let last = connection.last_exchange().expect("recorded");
        assert!(last.starts_with(&format!("{method}\n{params}\n")), "{last}");
        assert!(last.contains(needle), "{last}");
    }
}

/// An instance on a server that opens as Obscura does; `answer` overrides.
fn instance(answer: impl Fn(&Value) -> Option<Vec<Value>> + Send + 'static) -> Instance {
    let url = server(move |request| {
        answer(request).unwrap_or_else(|| {
            let result = match request["method"].as_str() {
                Some("Target.createBrowserContext") => json!({"browserContextId": "context-1"}),
                Some("Target.createTarget") => json!({"targetId": "page-1"}),
                Some("Target.attachToTarget") => json!({"sessionId": "page-1-session-1"}),
                _ => json!({}),
            };
            vec![json!({"id": request["id"], "result": result})]
        })
    });
    let config = json!({"browser": "obscura", "url": url.as_str()});
    let config = InstanceConfig::parse(&config).expect("config");
    Instance::open(config, false).expect("open")
}

/// A reply comes before the events its command caused.
#[test]
fn reset_leaves_nothing_of_the_old_page_in_the_buffers() {
    let instance = instance(|request| {
        (request["method"] == "Page.navigate").then(|| {
            let mut out = vec![json!({"id": request["id"], "result": {}}), json!(50)];
            out.extend(page_events("page-1-session-1"));
            out
        })
    });
    instance.reset().expect("reset");
    std::thread::sleep(Duration::from_millis(200));
    let buffers = instance.buffers.lock().expect("buffers");
    assert!(buffers.console.is_empty(), "{:?}", buffers.console);
    assert!(buffers.network.is_empty(), "{:?}", buffers.network);
}

#[test]
fn a_script_that_throws_something_other_than_an_error_fails() {
    let instance = instance(|request| {
        (request["method"] == "Runtime.evaluate").then(|| {
            vec![json!({"id": request["id"], "result": {
                "result": {"type": "string", "value": "boom"},
                "exceptionDetails": {"text": "Uncaught",
                    "exception": {"type": "string", "value": "boom"}}}})]
        })
    });
    let error = instance.reset().expect_err("thrown");
    assert!(error.contains("clearing web storage"), "{error}");
    assert!(error.contains("boom"), "{error}");
}

#[test]
fn an_endpoint_that_never_answers_the_handshake_is_reported_as_a_timeout() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!("ws://{}", listener.local_addr().expect("address"));
    let url = Url::parse(&url).expect("url");
    let started = Instant::now();
    let deadline = Duration::from_millis(200);
    let outcome = Connection::open(&url, None, Arc::default(), false, deadline);
    let error = outcome.map(drop).expect_err("silent");
    assert!(error.contains("no answer to the handshake"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(5));
}
