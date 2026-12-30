//! The console on CDP: what goes to the page, the wait before the buffer is
//! read, and the failure dump.

use super::pages::{error_of, open};
use super::*;
use crate::{DUMP_CONSOLE, NO_CONSOLE_ERRORS};

const DESTROYED: &str = "Execution context was destroyed";

fn logged(kind: &str, text: &str) -> Value {
    json!({"method": "Runtime.consoleAPICalled", "params": {"type": kind,
        "args": [{"type": "string", "value": text}], "timestamp": 1.0}})
}

fn thrown(description: &str) -> Value {
    json!({"method": "Runtime.exceptionThrown", "params": {"timestamp": 1.0, "exceptionDetails":
        {"text": "Uncaught", "exception": {"type": "object", "description": description}}}})
}

/// The evaluations that were the wait.
fn waits(stub: &CdpStub) -> usize {
    let calls = stub.calls("Runtime.evaluate");
    let of = calls
        .iter()
        .filter(|c| c.1["expression"] == "new Promise(r => setTimeout(r, 0))");
    of.count()
}

#[test]
fn every_new_page_gets_the_listener() {
    let _guard = serial();
    let stub = start_cdp(CdpState::default());
    let handle = init_cdp(&stub.ws(), json!({}));
    assert_eq!(reset(handle)["ok"], true);
    let sent = stub.calls("Page.addScriptToEvaluateOnNewDocument");
    let sessions: Vec<_> = sent.iter().map(|c| c.2.as_deref()).collect();
    assert_eq!(
        sessions,
        [Some("page-1-session-1"), Some("page-2-session-1")]
    );
    let source = sent[0].1["source"].as_str().expect("a source");
    for part in [
        "onunhandledrejection = null",
        "addEventListener('unhandledrejection'",
        "bddkit:unhandledrejection",
    ] {
        assert!(source.contains(part), "{source}");
    }
    drop_instance(handle);
}

#[test]
fn the_console_is_read_after_the_page_has_had_a_turn() {
    let _guard = serial();
    let state = CdpState {
        on_wait: vec![logged("error", "held back")],
        ..Default::default()
    };
    let (stub, handle, dir) = open(state, json!({"on_failure": "none"}));
    let r = dispatch(handle, NO_CONSOLE_ERRORS, &[], None, dir.path());
    assert_eq!(
        error_of(&r),
        "1 error(s) in the browser console:\n[console] held back"
    );
    let wait = stub.calls("Runtime.evaluate")[0].1.clone();
    assert_eq!(wait["awaitPromise"], true, "{wait}");
    assert_eq!(wait["timeout"], 1000, "{wait}");
    drop_instance(handle);
}

#[test]
fn the_dumped_console_is_read_after_the_wait_too() {
    let _guard = serial();
    let state = CdpState {
        on_wait: vec![logged("log", "held back")],
        ..Default::default()
    };
    let (_stub, handle, dir) = open(state, json!({}));
    let r = dispatch(handle, DUMP_CONSOLE, &[], None, dir.path());
    assert_eq!(r["status"], "passed", "{r}");
    let written = std::fs::read_to_string(dir.path().join("console.json")).expect("console.json");
    assert!(written.contains("held back"), "{written}");
    drop_instance(handle);
}

/// A throw in a microtask is reported twice, a page's own second line is not
/// part of that.
#[test]
fn one_failure_reported_twice_is_one_entry() {
    let _guard = serial();
    let state = CdpState {
        on_wait: vec![
            thrown("Uncaught bare"),
            logged("error", "bare"),
            logged("error", "bare"),
            thrown("Error: boom\n    at x"),
            logged("error", "Error: boom\n    at x"),
        ],
        ..Default::default()
    };
    let (_stub, handle, dir) = open(state, json!({"on_failure": "none"}));
    let r = dispatch(handle, NO_CONSOLE_ERRORS, &[], None, dir.path());
    assert_eq!(
        error_of(&r),
        "3 error(s) in the browser console:\n[javascript] bare\n[console] bare\n[javascript] Error: boom\n    at x"
    );
    drop_instance(handle);
}

#[test]
fn a_page_that_never_answers_or_has_left_does_not_fail_the_step() {
    let _guard = serial();
    for (refusal, expected) in [
        ("Runtime.evaluate promise did not settle within 1000ms", 1),
        // Waited for once more.
        (DESTROYED, 2),
    ] {
        let state = CdpState {
            wait_refusals: [refusal].into(),
            ..Default::default()
        };
        let (stub, handle, dir) = open(state, json!({}));
        let r = dispatch(handle, NO_CONSOLE_ERRORS, &[], None, dir.path());
        assert_eq!(r["status"], "passed", "{refusal}: {r}");
        assert_eq!(waits(&stub), expected, "{refusal}");
        drop_instance(handle);
    }
}

#[test]
fn any_other_refusal_of_the_wait_fails_the_step_and_the_dump_still_has_the_console() {
    let _guard = serial();
    let state = CdpState {
        wait_refusals: [DESTROYED, DESTROYED, "no such session"].into(),
        ..Default::default()
    };
    let (stub, handle, dir) = open(state, json!({"on_failure": "console"}));
    let r = dispatch(handle, NO_CONSOLE_ERRORS, &[], None, dir.path());
    assert!(error_of(&r).contains(DESTROYED), "{r}");
    // Twice for the step, once for the dump.
    assert_eq!(waits(&stub), 3);
    let dump = r["diagnostics"].to_string();
    assert!(dump.contains("may be incomplete: "), "{dump}");
    assert!(dump.contains("no such session"), "{dump}");
    assert!(dump.contains("\"Console\""), "{dump}");
    drop_instance(handle);
}

#[test]
fn a_closed_socket_fails_the_console_step() {
    let _guard = serial();
    let (stub, handle, dir) = open(CdpState::default(), json!({}));
    stub.state.lock().expect("state").drop_on = Some("Runtime.evaluate");
    let r = dispatch(handle, NO_CONSOLE_ERRORS, &[], None, dir.path());
    assert!(error_of(&r).contains("the CDP socket is closed"), "{r}");
    drop_instance(handle);
}

#[test]
fn the_failure_dump_has_the_console_and_the_network() {
    let _guard = serial();
    let state = CdpState {
        on_wait: vec![logged("error", "boom")],
        ..Default::default()
    };
    let (_stub, handle, dir) = open(state, json!({"on_failure": "console,network"}));
    let r = dispatch(handle, NO_CONSOLE_ERRORS, &[], None, dir.path());
    let dump = r["diagnostics"].to_string();
    assert!(
        dump.contains("\"Console\"") && dump.contains("boom"),
        "{dump}"
    );
    assert!(dump.contains("\"Network\""), "{dump}");
    drop_instance(handle);
}
