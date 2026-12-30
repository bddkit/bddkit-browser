//! The network on CDP: what goes to the page, and how the events of a
//! redirected request are read.

use super::pages::{error_of, open};
use super::*;
use crate::{DUMP_NETWORK, LAST_STATUS, READ_STATUS, SENT_REQUEST};

fn sent(id: &str, method: &str, url: &str) -> Value {
    json!({"method": "Network.requestWillBeSent", "params": {"requestId": id, "wallTime": 1.0,
        "request": {"method": method, "url": url, "headers": {}}}})
}

fn answered(id: &str, url: &str, status: u16) -> Value {
    json!({"method": "Network.responseReceived", "params": {"requestId": id, "timestamp": 2.0,
        "response": {"url": url, "status": status, "headers": {}}}})
}

fn failed(id: &str) -> Value {
    json!({"method": "Network.loadingFailed", "params": {"requestId": id,
        "errorText": "net::ERR_FAILED"}})
}

/// A session whose page has sent `events` by the time it is next waited on.
fn after(events: Vec<Value>) -> (CdpStub, u64, tempfile::TempDir) {
    let state = CdpState {
        on_wait: events,
        ..Default::default()
    };
    open(state, json!({"on_failure": "none"}))
}

/// `network.json` as step 27 writes it.
fn log(handle: u64, dir: &tempfile::TempDir) -> Vec<Value> {
    let r = dispatch(handle, DUMP_NETWORK, &[], None, dir.path());
    assert_eq!(r["status"], "passed", "{r}");
    let file = std::fs::read(dir.path().join("network.json")).expect("network.json");
    serde_json::from_slice(&file).expect("JSON")
}

/// Method, URL, status and where it was sent on to.
fn rows(log: &[Value]) -> Vec<(&str, &str, Option<u64>, Option<&str>)> {
    log.iter()
        .map(|e| {
            (
                e["method"].as_str().expect("method"),
                e["url"].as_str().expect("url"),
                e["status"].as_u64(),
                e["redirected_to"].as_str(),
            )
        })
        .collect()
}

#[test]
fn every_new_page_is_asked_to_report_a_request_as_it_is_sent() {
    let _guard = serial();
    let stub = start_cdp(CdpState::default());
    let handle = init_cdp(&stub.ws(), json!({}));
    assert_eq!(reset(handle)["ok"], true);
    let sent = stub.calls("Fetch.enable");
    let sessions: Vec<_> = sent.iter().map(|c| c.2.as_deref()).collect();
    assert_eq!(
        sessions,
        [Some("page-1-session-1"), Some("page-2-session-1")]
    );
    assert_eq!(
        sent[1].1,
        json!({"patterns": [{"urlPattern": "*", "resourceType": "CSPViolationReport"}]})
    );
    drop_instance(handle);
}

/// What Obscura does for a form: one request, and the response of another
/// address.
#[test]
fn a_response_of_another_address_is_a_redirect_with_an_entry_of_its_own() {
    let _guard = serial();
    let (_stub, handle, dir) = after(vec![
        sent("page-1.1", "POST", "http://app.test/login"),
        sent("page-1.2", "GET", "http://app.test/logo.png"),
        answered("page-1.1", "http://app.test/home", 200),
    ]);
    let log = log(handle, &dir);
    assert_eq!(
        rows(&log),
        [
            (
                "POST",
                "http://app.test/login",
                None,
                Some("http://app.test/home")
            ),
            ("GET", "http://app.test/home", Some(200), None),
            ("GET", "http://app.test/logo.png", None, None),
        ]
    );
    // The file of a request that was not redirected does not change.
    assert!(
        !log[2]
            .as_object()
            .expect("an entry")
            .contains_key("redirected_to"),
        "{log:?}"
    );
    drop_instance(handle);
}

/// What Obscura 0.3.0 does for `fetch`: the id comes again for each address.
#[test]
fn an_id_that_comes_again_before_an_answer_is_a_redirect() {
    let _guard = serial();
    let (_stub, handle, dir) = after(vec![
        sent("fetch-1", "POST", "http://app.test/login"),
        sent("fetch-1", "GET", "http://app.test/home"),
        answered("fetch-1", "http://app.test/home", 200),
    ]);
    assert_eq!(
        rows(&log(handle, &dir)),
        [
            (
                "POST",
                "http://app.test/login",
                None,
                Some("http://app.test/home")
            ),
            ("GET", "http://app.test/home", Some(200), None),
        ]
    );
    drop_instance(handle);
}

#[test]
fn an_id_used_again_after_a_failure_or_an_answer_is_a_new_request() {
    let _guard = serial();
    let (_stub, handle, dir) = after(vec![
        sent("page-1.1", "POST", "http://app.test/down"),
        failed("page-1.1"),
        sent("page-1.1", "GET", "http://app.test/a"),
        answered("page-1.1", "http://app.test/a", 200),
        sent("page-1.1", "GET", "http://app.test/b"),
    ]);
    let log = log(handle, &dir);
    assert_eq!(
        rows(&log),
        [
            ("POST", "http://app.test/down", None, None),
            ("GET", "http://app.test/a", Some(200), None),
            ("GET", "http://app.test/b", None, None),
        ]
    );
    assert_eq!(log[0]["completed_at"], Value::Null);
    // A failed request has no status, which is no redirect.
    let r = dispatch(handle, READ_STATUS, &["/down", "s"], None, dir.path());
    assert_eq!(
        (r["status"].as_str(), error_of(&r)),
        (
            Some("fatal"),
            "no completed request to \"/down\" in this scenario"
        )
    );
    let r = dispatch(handle, LAST_STATUS, &["/down", "200"], None, dir.path());
    assert_eq!(
        (r["status"].as_str(), error_of(&r)),
        (
            Some("not_yet"),
            "the POST request to \"/down\" has no response yet"
        )
    );
    drop_instance(handle);
}

#[test]
fn a_response_that_differs_in_the_fragment_only_is_no_redirect() {
    let _guard = serial();
    let (_stub, handle, dir) = after(vec![
        sent("page-1.1", "GET", "http://app.test/docs#part"),
        answered("page-1.1", "http://app.test/docs", 200),
    ]);
    assert_eq!(
        rows(&log(handle, &dir)),
        [("GET", "http://app.test/docs#part", Some(200), None)]
    );
    drop_instance(handle);
}

#[test]
fn the_status_of_a_redirected_request_is_not_told() {
    let _guard = serial();
    let events = vec![
        sent("page-1.1", "POST", "http://app.test/login"),
        answered("page-1.1", "http://app.test/home?from=login", 200),
        sent("page-1.2", "GET", "http://app.test/out"),
        answered("page-1.2", "http://ann:pw@sso.test/in?code=1", 200),
    ];
    let (_stub, handle, dir) = after(events);
    let reason = "the POST request to \"/login\" was redirected to \"/home\"; Obscura does not tell the status of a redirect";
    // Not `not_yet` for step 28, which does not wait.
    let r = dispatch(handle, READ_STATUS, &["/login", "s"], None, dir.path());
    assert_eq!(
        (r["status"].as_str(), error_of(&r)),
        (Some("fatal"), reason)
    );
    let r = dispatch(handle, LAST_STATUS, &["/login", "200"], None, dir.path());
    assert_eq!(
        (r["status"].as_str(), error_of(&r)),
        (Some("not_yet"), reason)
    );
    // Another origin is named in full.
    let r = dispatch(handle, LAST_STATUS, &["/out", "200"], None, dir.path());
    assert!(
        error_of(&r).contains("redirected to \"http://sso.test/in\""),
        "{r}"
    );
    // The request was sent, and the final page has its status.
    for (step, args) in [
        (SENT_REQUEST, ["POST", "/login"]),
        (LAST_STATUS, ["/home", "200"]),
    ] {
        let r = dispatch(handle, step, &args, None, dir.path());
        assert_eq!(r["status"], "passed", "{r}");
    }
    drop_instance(handle);
}
