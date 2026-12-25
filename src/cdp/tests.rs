//! What the exports cannot show: the buffers, the last exchange and deadlines
//! short enough to wait out.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tungstenite::Message;
use url::Url;

use crate::backend::{Backend, Element, Error, Strategy};
use crate::buffers::Buffers;
use crate::config::InstanceConfig;
use crate::find;
use crate::instance::Instance;
use crate::socket::{Connection, Protocol};
use crate::steps;

/// A server for one socket. `answer` gets each request and returns what to
/// send back, in order; a number is a pause of that many milliseconds and
/// `null` closes the connection.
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
                if reply.is_null() {
                    return;
                }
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
    let connection = Connection::open(
        Protocol::Cdp,
        url,
        None,
        Arc::clone(&buffers),
        false,
        deadline,
    )
    .expect("open");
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

#[test]
fn after_a_reset_only_the_new_page_fills_the_buffers() {
    let pages = std::sync::atomic::AtomicU32::new(1);
    let instance = instance(move |request| {
        let id = &request["id"];
        let reply = |result: Value, session: &str| {
            let mut out = vec![json!({"id": id, "result": result}), json!(50)];
            out.extend(page_events(session));
            Some(out)
        };
        match request["method"].as_str() {
            Some("Target.attachToTarget") => {
                let pages = pages.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Some(vec![
                    json!({"id": id, "result": {"sessionId": format!("session-{pages}")}}),
                ])
            }
            // The old page's last words.
            Some("Target.disposeBrowserContext") => reply(json!({}), "session-1"),
            Some("Runtime.evaluate") => reply(
                json!({"result": {"type": "string", "value": "t"}}),
                "session-2",
            ),
            _ => None,
        }
    });
    instance.reset().expect("reset");
    std::thread::sleep(Duration::from_millis(200));
    assert!(instance.buffers.lock().expect("buffers").console.is_empty());
    instance.backend.title().expect("title");
    std::thread::sleep(Duration::from_millis(200));
    let buffers = instance.buffers.lock().expect("buffers");
    assert!(!buffers.console.is_empty());
    assert!(!buffers.network.is_empty());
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
    let error = instance.backend.title().expect_err("thrown").to_string();
    assert!(error.contains("boom"), "{error}");
}

#[test]
fn an_endpoint_that_never_answers_the_handshake_is_reported_as_a_timeout() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!("ws://{}", listener.local_addr().expect("address"));
    let url = Url::parse(&url).expect("url");
    let started = Instant::now();
    let deadline = Duration::from_millis(200);
    let outcome = Connection::open(Protocol::Cdp, &url, None, Arc::default(), false, deadline);
    let error = outcome.map(drop).expect_err("silent");
    assert!(error.contains("no answer to the handshake"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(5));
}

fn load(frame: &str, loader: &str) -> Value {
    json!({"method": "Page.lifecycleEvent", "sessionId": "page-1-session-1",
        "params": {"frameId": frame, "loaderId": loader, "name": "load"}})
}

/// A page on `loader-1` whose navigation and reload are answered and then
/// followed by `events`; from then on the top frame is on `current`.
fn navigating(current: &'static str, events: Vec<Value>) -> Instance {
    let moved = AtomicBool::new(false);
    let mut instance = instance(move |request| {
        let result = match request["method"].as_str() {
            Some("Page.getFrameTree") => {
                let loader = if moved.load(Ordering::SeqCst) {
                    current
                } else {
                    "loader-1"
                };
                json!({"frameTree": {"frame": {
                    "id": "page-1", "loaderId": loader, "url": "http://app.test/old"}}})
            }
            Some("Page.navigate") => json!({"frameId": "page-1", "loaderId": "loader-2"}),
            Some("Page.reload") => json!({}),
            _ => return None,
        };
        let mut out = vec![json!({"id": request["id"], "result": result})];
        if request["method"] != "Page.getFrameTree" {
            moved.store(true, Ordering::SeqCst);
            out.extend(events.clone());
        }
        Some(out)
    });
    set_load_timeout(&mut instance, Duration::from_millis(300));
    instance
}

fn set_load_timeout(instance: &mut Instance, timeout: Duration) {
    let Backend::Cdp(cdp) = &mut instance.backend else {
        unreachable!("an obscura config opens a CDP backend")
    };
    cdp.load_timeout = timeout;
}

fn step(instance: &Instance, index: u32, args: &[&str]) -> Value {
    let request = json!({"args": args, "artifacts_dir": "", "debug": false});
    let reply = steps::route(instance, index, &steps::Request::parse(&request));
    serde_json::from_str(&reply).expect("a JSON reply")
}

/// The `load` of the document being replaced, of an iframe and of a
/// `loaderId`-less `Page.loadEventFired` are all not the awaited one.
fn stale_loads() -> Vec<Value> {
    vec![
        json!({"method": "Page.loadEventFired", "sessionId": "page-1-session-1", "params": {}}),
        load("page-1", "loader-1"),
        load("frame-2", "loader-9"),
    ]
}

#[test]
fn a_navigation_that_never_loads_fails_at_the_timeout_with_the_url() {
    for events in [Vec::new(), stale_loads()] {
        let instance = navigating("loader-2", events);
        let started = Instant::now();
        let r = step(&instance, 0, &["http://app.test/new"]);
        assert_eq!(r["status"], "fatal", "{r}");
        let error = r["error"].as_str().expect("error");
        assert!(error.contains("http://app.test/new"), "{error}");
        assert!(error.contains("no load event within 300ms"), "{error}");
        assert!(started.elapsed() >= Duration::from_millis(300));
    }
}

#[test]
fn a_reload_waits_for_a_new_document_of_the_top_frame() {
    for events in [Vec::new(), stale_loads()] {
        let instance = navigating("loader-2", events);
        let r = step(&instance, 1, &[]);
        assert_eq!(r["status"], "fatal", "{r}");
        let error = r["error"].as_str().expect("error");
        assert!(error.contains("http://app.test/old"), "{error}");
        assert!(error.contains("no load event within 300ms"), "{error}");
    }
}

/// Neither the document before the step nor the one the page is on now.
#[test]
fn the_load_of_an_older_document_does_not_end_the_wait() {
    for index in [0, 1] {
        let instance = navigating("loader-2", vec![load("page-1", "loader-0")]);
        let r = step(&instance, index, &["http://app.test/new"]);
        assert_eq!(r["status"], "fatal", "step {index}: {r}");
    }
}

#[test]
fn the_awaited_load_ends_the_wait() {
    for (index, args) in [(0, ["http://app.test/new"].as_slice()), (1, &[])] {
        let mut events = stale_loads();
        events.extend([json!(50), load("page-1", "loader-2")]);
        let mut instance = navigating("loader-2", events);
        set_load_timeout(&mut instance, Duration::from_secs(10));
        let r = step(&instance, index, args);
        assert_eq!(r["status"], "passed", "{r}");
    }
}

/// A page that redirects itself while it loads: Obscura fires `load` for the
/// new document only, at times on the session it attached by itself.
#[test]
fn the_load_of_a_redirect_the_page_made_ends_the_wait() {
    for index in [0, 1] {
        let mut redirected = load("page-1", "loader-3");
        redirected["sessionId"] = json!("page-1-session");
        let mut instance = navigating("loader-3", vec![redirected]);
        set_load_timeout(&mut instance, Duration::from_secs(10));
        let r = step(&instance, index, &["http://app.test/new"]);
        assert_eq!(r["status"], "passed", "step {index}: {r}");
    }
}

/// A navigation within one document has no `loaderId` and no `load`.
#[test]
fn a_navigation_within_the_document_does_not_wait() {
    let instance = instance(|_| None);
    let r = step(&instance, 0, &["http://app.test/#top"]);
    assert_eq!(r["status"], "passed", "{r}");
}

#[test]
fn a_socket_that_drops_during_the_wait_ends_it_at_once() {
    let mut instance = navigating("loader-2", vec![json!(50), Value::Null]);
    set_load_timeout(&mut instance, Duration::from_secs(10));
    let r = step(&instance, 0, &["http://app.test/new"]);
    let error = r["error"].as_str().expect("error");
    assert!(error.contains("the CDP socket is closed"), "{error}");
}

/// Above the 16 MiB a `WebSocket` frame may have by default.
#[test]
fn a_large_document_does_not_close_the_socket() {
    let instance = instance(|request| {
        let result = match request["method"].as_str() {
            Some("DOM.getDocument") => json!({"root": {"nodeId": 0}}),
            Some("DOM.getOuterHTML") => json!({"outerHTML": "x".repeat(17 << 20)}),
            _ => return None,
        };
        Some(vec![json!({"id": request["id"], "result": result})])
    });
    let html = instance.backend.source().expect("the document");
    assert_eq!(html.len(), 17 << 20);
}

/// An instance whose lookups find nothing, and which refuses every CSS
/// selector as Obscura refuses bare words.
fn refusing_css() -> Instance {
    instance(|request| {
        let id = &request["id"];
        Some(vec![match request["method"].as_str() {
            Some("Runtime.evaluate") => json!({"id": id, "result": {"result": {
                "type": "object", "subtype": "null", "value": null}}}),
            Some("DOM.getDocument") => json!({"id": id, "result": {"root": {"nodeId": 0}}}),
            Some("DOM.querySelector") => json!({"id": id, "error": {"code": -32601,
                "message": "Failed to parse selector 'Pay now!': ParseError"}}),
            _ => return None,
        }])
    })
}

/// The named lookups end in the text as a CSS selector: not being one is not
/// an error there, while a selector the tester wrote is theirs to fix. The
/// steps that use a named lookup are not open on CDP yet.
#[test]
fn a_named_lookup_forgives_a_css_refusal_and_a_selector_does_not() {
    let instance = refusing_css();
    let started = Instant::now();
    let wait = Duration::from_millis(250);
    let found = find::wait_for(&instance.backend, &find::button("Pay now!"), wait);
    assert!(matches!(found, Ok(None)), "{found:?}");
    assert!(started.elapsed() >= wait);
    let found = find::wait_for(&instance.backend, &find::selector("Pay now!"), wait);
    assert!(
        matches!(&found, Err(Error::InvalidSelector(m)) if m.contains("Failed to parse selector")),
        "{found:?}"
    );
}

#[test]
fn a_lookup_in_an_element_runs_on_its_handle() {
    let instance = instance(|request| {
        (request["method"] == "Runtime.callFunctionOn").then(|| {
            let params = &request["params"];
            assert_eq!(params["objectGroup"], "bddkit", "{params}");
            let result = match params["objectId"].as_str() {
                Some("select-1") => json!({"type": "object", "subtype": "node",
                    "objectId": params["arguments"][0]["value"]}),
                _ => json!({"type": "string", "value": "stale"}),
            };
            vec![json!({"id": request["id"], "result": {"result": result}})]
        })
    });
    let within = |id: &str| {
        let element = Element { id: id.into() };
        instance
            .backend
            .find_in(&element, Strategy::XPath, ".//option")
    };
    let found = within("select-1").expect("a reply").expect("an option");
    assert_eq!(found.id, ".//option");
    let error = within("select-2").expect_err("stale").to_string();
    assert!(error.contains("stale element"), "{error}");
}
