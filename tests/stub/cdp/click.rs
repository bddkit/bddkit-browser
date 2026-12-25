//! Steps 2, 3, 4, 7 and 8: what is said to the browser for a click and in
//! which order. Where the point is and what covers it is
//! `tests/features/click.feature`'s to prove, on a real engine.

use super::pages::{error_of, open};
use super::*;

const LOOKUP: &str = "Runtime.evaluate";
const ON_ELEMENT: &str = "Runtime.callFunctionOn";
const MOUSE: &str = "Input.dispatchMouseEvent";
const ROUND_TRIP: &str = "Runtime.evaluate";

fn quiet() -> Value {
    json!({"on_failure": "none", "find_timeout_secs": 1})
}

fn aimed(aim: Value) -> CdpState {
    CdpState {
        found: Found {
            aim,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn click(state: CdpState) -> (CdpStub, Value) {
    let (stub, handle, dir) = open(state, quiet());
    let r = dispatch(handle, CLICK_ON, &["a"], None, dir.path());
    drop_instance(handle);
    let methods = stub.methods();
    // Dropping the instance is not the step's.
    stub.state
        .lock()
        .expect("state")
        .calls
        .truncate(methods.len() - 1);
    (stub, r)
}

#[test]
fn a_click_is_three_mouse_events_at_the_point_and_one_more_round_trip() {
    let _guard = serial();
    let (stub, r) = click(aimed(json!({"x": 10.5, "y": 20.0})));
    assert_eq!(r["status"], "passed", "{r}");
    assert_eq!(
        stub.methods(),
        [LOOKUP, ON_ELEMENT, MOUSE, MOUSE, MOUSE, ROUND_TRIP]
    );
    for ((_, params, session), kind) in
        stub.calls(MOUSE)
            .into_iter()
            .zip(["mouseMoved", "mousePressed", "mouseReleased"])
    {
        assert_eq!(session.as_deref(), Some("page-1-session-1"));
        // A move with a button down is a drag to the page.
        let button = if kind == "mouseMoved" { "none" } else { "left" };
        assert_eq!(
            params,
            json!({"type": kind, "x": 10.5, "y": 20.0, "button": button, "clickCount": 1})
        );
    }
}

#[test]
fn the_style_given_for_a_click_is_put_back_after_it() {
    let _guard = serial();
    let restore = json!([null, "display: inline-block !important;", "", ""]);
    let (stub, r) = click(aimed(json!({"x": 1, "y": 2, "restore": restore})));
    assert_eq!(r["status"], "passed", "{r}");
    assert_eq!(
        stub.methods(),
        [
            LOOKUP, ON_ELEMENT, MOUSE, MOUSE, MOUSE, ON_ELEMENT, ROUND_TRIP
        ]
    );
    let (_, params, _) = stub.calls(ON_ELEMENT).remove(1);
    let restore = params["functionDeclaration"].as_str().expect("a function");
    assert!(restore.starts_with("function unstyle("), "{restore}");
    assert_eq!(params["objectId"], "element-1", "{params}");
    assert_eq!(
        params["arguments"],
        json!([
            {"value": null},
            {"value": "display: inline-block !important;"},
            {"value": ""},
            {"value": ""}
        ])
    );
}

#[test]
fn a_failed_check_sends_no_mouse_event_and_puts_the_style_back() {
    let _guard = serial();
    let aim = json!({"error": "<a> is covered by <div>", "restore": ["color: red", "x", "", ""]});
    let (stub, r) = click(aimed(aim));
    assert_eq!(r["status"], "fatal", "{r}");
    assert_eq!(error_of(&r), "cannot click <a> is covered by <div>");
    assert_eq!(stub.methods()[..3], [LOOKUP, ON_ELEMENT, ON_ELEMENT]);
    assert!(stub.calls(MOUSE).is_empty());
}

#[test]
fn a_disabled_element_passes_without_a_mouse_event() {
    let _guard = serial();
    let (stub, r) = click(aimed(json!({"disabled": true})));
    assert_eq!(r["status"], "passed", "{r}");
    assert_eq!(stub.methods(), [LOOKUP, ON_ELEMENT]);
}

/// The click opened another page, and the handle went with the old one.
#[test]
fn a_style_that_cannot_be_put_back_on_a_page_that_is_gone_is_no_error() {
    let _guard = serial();
    let mut state = aimed(json!({"x": 1, "y": 2, "restore": [null, "x", "", ""]}));
    state.found.gone_after_click = true;
    let (stub, r) = click(state);
    assert_eq!(r["status"], "passed", "{r}");
    assert_eq!(stub.methods().last().map(String::as_str), Some(ROUND_TRIP));
}

#[test]
fn a_refused_mouse_event_is_fatal_and_the_style_still_goes_back() {
    let _guard = serial();
    let state = CdpState {
        fail: vec![MOUSE],
        ..aimed(json!({"x": 1, "y": 2, "restore": [null, "x", "", ""]}))
    };
    let (stub, r) = click(state);
    assert_eq!(r["status"], "fatal", "{r}");
    assert!(error_of(&r).contains(MOUSE), "{r}");
    assert_eq!(stub.methods()[..4], [LOOKUP, ON_ELEMENT, MOUSE, ON_ELEMENT]);
    assert_eq!(stub.calls(MOUSE).len(), 1);
}

#[test]
fn a_checkbox_that_is_already_right_gets_no_click() {
    let _guard = serial();
    for (selected, index) in [(true, CHECK), (false, UNCHECK)] {
        let mut state = aimed(json!({"x": 1, "y": 2}));
        state.found.selected = selected;
        let (stub, handle, dir) = open(state, quiet());
        let r = dispatch(handle, index, &["f"], None, dir.path());
        assert_eq!(r["status"], "passed", "step {index}: {r}");
        assert_eq!(stub.methods(), [LOOKUP, ON_ELEMENT], "step {index}");
        drop_instance(handle);
    }
}
