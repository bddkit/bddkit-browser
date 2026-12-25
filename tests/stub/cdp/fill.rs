//! Steps 5, 6 and 9: what is said to the browser to type, select and attach,
//! and in which order. What the page makes of it is
//! `tests/features/fill.feature`'s to prove, on a real engine.

use super::pages::{error_of, open};
use super::*;

const LOOKUP: &str = "Runtime.evaluate";
const ON_ELEMENT: &str = "Runtime.callFunctionOn";
const KEY: &str = "Input.dispatchKeyEvent";
const FILES: &str = "DOM.setFileInputFiles";
const ROUND_TRIP: &str = "Runtime.evaluate";

fn quiet() -> Value {
    json!({"on_failure": "none", "find_timeout_secs": 1})
}

fn run(state: CdpState, index: u32, args: &[&str]) -> (CdpStub, Value) {
    let (stub, handle, dir) = open(state, quiet());
    let r = dispatch(handle, index, args, None, dir.path());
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

fn field(look: Value) -> CdpState {
    CdpState {
        found: Found {
            field: look,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn fill(value: &str, textarea: bool) -> (CdpStub, Value) {
    let state = field(json!({"textarea": textarea}));
    run(state, FILL_IN, &["f", value])
}

/// Each call after the look for the field, as one word: a key by its `key`
/// (`+` down, `-` up), `change`, or the round trip.
fn said(stub: &CdpStub) -> Vec<String> {
    let state = stub.state.lock().expect("state");
    state
        .calls
        .iter()
        .skip(2)
        // Sent once, before the first key.
        .filter(|(_, _, params, _)| {
            let asked = params["functionDeclaration"].as_str().unwrap_or("");
            !asked.starts_with("function focusField(")
        })
        .map(|(_, method, params, _)| match method.as_str() {
            KEY => {
                let sign = if params["type"] == "keyDown" {
                    '+'
                } else {
                    '-'
                };
                format!("{sign}{}", params["key"].as_str().expect("key"))
            }
            ON_ELEMENT => {
                let function = params["functionDeclaration"].as_str().expect("a function");
                assert!(function.starts_with("function sendChange("), "{function}");
                "change".to_string()
            }
            ROUND_TRIP => "trip".to_string(),
            other => other.to_string(),
        })
        .collect()
}

#[test]
fn every_character_is_a_key_down_with_its_text_and_a_key_up() {
    let _guard = serial();
    let (stub, r) = fill("a;é😀", false);
    assert_eq!(r["status"], "passed", "{r}");
    assert_eq!(stub.methods()[..2], [LOOKUP, ON_ELEMENT]);
    let keys: Vec<Value> = stub.calls(KEY).into_iter().map(|c| c.1).collect();
    assert_eq!(
        keys,
        [
            json!({"type": "keyDown", "key": "a", "code": "KeyA", "windowsVirtualKeyCode": 65, "text": "a"}),
            json!({"type": "keyUp", "key": "a", "code": "KeyA", "windowsVirtualKeyCode": 65}),
            json!({"type": "keyDown", "key": ";", "code": "Semicolon", "windowsVirtualKeyCode": 186, "text": ";"}),
            json!({"type": "keyUp", "key": ";", "code": "Semicolon", "windowsVirtualKeyCode": 186}),
            json!({"type": "keyDown", "key": "é", "text": "é"}),
            json!({"type": "keyUp", "key": "é"}),
            json!({"type": "keyDown", "key": "😀", "text": "😀"}),
            json!({"type": "keyUp", "key": "😀"}),
        ]
    );
    // Once, and last.
    assert_eq!(said(&stub).last().map(String::as_str), Some("change"));
    assert_eq!(said(&stub).iter().filter(|c| *c == "change").count(), 1);
}

#[test]
fn an_empty_value_is_cleared_and_changed_without_a_key() {
    let _guard = serial();
    let (stub, r) = fill("", false);
    assert_eq!(r["status"], "passed", "{r}");
    assert_eq!(said(&stub), ["change"]);
}

#[test]
fn a_line_break_in_an_input_is_an_enter_after_the_change() {
    let _guard = serial();
    let (stub, r) = fill("a\nb", false);
    assert_eq!(r["status"], "passed", "{r}");
    assert_eq!(
        said(&stub),
        [
            "+a", "-a", "change", "+Enter", "-Enter", "trip", "+b", "-b", "change"
        ]
    );
    assert_eq!(
        stub.calls(KEY)[2].1,
        json!({"type": "keyDown", "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13})
    );
}

#[test]
fn nothing_typed_after_an_enter_means_no_second_change() {
    let _guard = serial();
    // `\r\n` is one Enter.
    let (stub, r) = fill("a\r\n", false);
    assert_eq!(r["status"], "passed", "{r}");
    assert_eq!(
        said(&stub),
        ["+a", "-a", "change", "+Enter", "-Enter", "trip"]
    );
}

#[test]
fn a_line_break_in_a_textarea_is_a_new_line_and_one_change_at_the_end() {
    let _guard = serial();
    let (stub, r) = fill("a\n", true);
    assert_eq!(r["status"], "passed", "{r}");
    assert_eq!(said(&stub), ["+a", "-a", "+Enter", "-Enter", "change"]);
}

#[test]
fn a_refused_field_gets_no_key_and_no_change() {
    let _guard = serial();
    let (stub, r) = run(
        field(json!({"error": "<input>: it is disabled"})),
        FILL_IN,
        &["f", "x"],
    );
    assert_eq!(r["status"], "fatal", "{r}");
    assert_eq!(error_of(&r), "cannot fill in <input>: it is disabled");
    // What follows the two calls is the failure dump.
    assert_eq!(stub.methods()[..2], [LOOKUP, ON_ELEMENT]);
    assert!(stub.calls(KEY).is_empty());
}

#[test]
fn a_chosen_option_gets_no_mouse_event_and_one_more_round_trip() {
    let _guard = serial();
    let state = CdpState {
        found: Found {
            aim: json!({"chosen": true}),
            ..Default::default()
        },
        ..Default::default()
    };
    let (stub, r) = run(state, SELECT, &["o", "s"]);
    assert_eq!(r["status"], "passed", "{r}");
    assert_eq!(stub.methods(), [LOOKUP, ON_ELEMENT, ON_ELEMENT, ROUND_TRIP]);
}

#[test]
fn an_attached_file_is_given_by_its_absolute_path() {
    let _guard = serial();
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    let (stub, r) = run(CdpState::default(), ATTACH, &[file, "f"]);
    assert_eq!(r["status"], "passed", "{r}");
    assert_eq!(stub.methods(), [LOOKUP, ON_ELEMENT, FILES, ROUND_TRIP]);
    assert_eq!(
        stub.calls(FILES)[0].1,
        json!({"objectId": "element-1", "files": [file]})
    );
}

#[test]
fn a_file_that_is_not_there_is_refused_before_the_browser_is_asked() {
    let _guard = serial();
    let (stub, r) = run(CdpState::default(), ATTACH, &["/no/such/file", "f"]);
    assert_eq!(r["status"], "fatal", "{r}");
    assert_eq!(error_of(&r), "/no/such/file is not a file");
    // The failure dump still asks about the page.
    assert!(stub.calls(FILES).is_empty());
    assert!(stub.calls(ON_ELEMENT).is_empty());
}

#[test]
fn the_refusal_of_a_file_without_the_flag_reaches_the_error() {
    let _guard = serial();
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    let state = CdpState {
        // As Obscura 0.2.9 words it.
        file_refusal: Some(
            "DOM.setFileInputFiles is disabled. Restart with `obscura serve --allow-file-access` to enable local file uploads.",
        ),
        ..Default::default()
    };
    let (_stub, r) = run(state, ATTACH, &[file, "f"]);
    assert_eq!(r["status"], "fatal", "{r}");
    assert!(error_of(&r).contains("--allow-file-access"), "{r}");
}

#[test]
fn a_file_input_that_left_the_page_gets_no_file() {
    let _guard = serial();
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    let state = CdpState {
        stale: Some(Stale::Removed),
        ..Default::default()
    };
    let (stub, r) = run(state, ATTACH, &[file, "f"]);
    assert_eq!(r["status"], "fatal", "{r}");
    assert!(error_of(&r).contains("stale element"), "{r}");
    assert!(stub.calls(FILES).is_empty());
}
