//! Steps 12 and 19 to 25: what is asked about an element and how each answer
//! reads. What the JavaScript answers is `tests/features/read.feature`'s to
//! prove, on a real engine.

use super::pages::{error_of, open};
use super::*;

fn quiet() -> Value {
    json!({"on_failure": "none", "find_timeout_secs": 1})
}

fn shown() -> CdpState {
    CdpState {
        found: Found {
            text: "  Hello,\nann ",
            value: "ann",
            displayed: true,
            selected: true,
            ..Default::default()
        },
        ..Default::default()
    }
}

#[test]
fn an_element_text_is_read_through_its_handle_and_trimmed() {
    let _guard = serial();
    let (stub, handle, dir) = open(shown(), quiet());
    let r = dispatch(handle, READ_TEXT, &["#a", "out"], None, dir.path());
    assert_eq!(r["status"], "passed", "{r}");
    assert_eq!(r["vars"]["out"], "Hello,\nann", "{r}");
    let (_, params, session) = stub.calls("Runtime.callFunctionOn").remove(0);
    assert_eq!(session.as_deref(), Some("page-1-session-1"));
    assert_eq!(params["objectId"], "element-1", "{params}");
    assert_eq!(params["returnByValue"], true, "{params}");
    drop_instance(handle);
}

#[test]
fn each_element_assertion_passes_or_is_not_yet() {
    let _guard = serial();
    let hidden = CdpState::default;
    for (state, index, args, status, error) in [
        (
            shown(),
            ELEMENT_CONTAINS,
            ["a", "Hello, ann"].as_slice(),
            "passed",
            "",
        ),
        (
            shown(),
            ELEMENT_CONTAINS,
            &["a", "bob"],
            "not_yet",
            r#"element "a" does not contain "bob": its text is "Hello, ann""#,
        ),
        (shown(), ELEMENT_NOT_CONTAINS, &["a", "bob"], "passed", ""),
        (
            shown(),
            ELEMENT_NOT_CONTAINS,
            &["a", "ann"],
            "not_yet",
            r#"element "a" contains "ann": its text is "Hello, ann""#,
        ),
        (shown(), VISIBLE, &["a"], "passed", ""),
        (
            hidden(),
            VISIBLE,
            &["a"],
            "not_yet",
            r#"element "a" is not visible"#,
        ),
        (
            shown(),
            NOT_VISIBLE,
            &["a"],
            "not_yet",
            r#"element "a" is visible"#,
        ),
        (hidden(), NOT_VISIBLE, &["a"], "passed", ""),
        (shown(), FIELD_CONTAINS, &["f", "ann"], "passed", ""),
        (
            shown(),
            FIELD_CONTAINS,
            &["f", "bob"],
            "not_yet",
            r#"field "f" holds "ann", expected "bob""#,
        ),
        (shown(), CHECKED, &["f"], "passed", ""),
        (
            hidden(),
            CHECKED,
            &["f"],
            "not_yet",
            r#"field "f" is unchecked"#,
        ),
        (
            shown(),
            UNCHECKED,
            &["f"],
            "not_yet",
            r#"field "f" is checked"#,
        ),
        (hidden(), UNCHECKED, &["f"], "passed", ""),
    ] {
        let (_stub, handle, dir) = open(state, quiet());
        let r = dispatch(handle, index, args, None, dir.path());
        assert_eq!(r["status"], status, "step {index} {args:?}: {r}");
        assert_eq!(r["error"].as_str().unwrap_or(""), error, "{r}");
        drop_instance(handle);
    }
}

/// An assertion looks once; only step 12, an action, waits.
#[test]
fn a_missing_element_passes_only_should_not_be_visible() {
    let _guard = serial();
    let absent = || CdpState {
        absent: usize::MAX,
        ..shown()
    };
    for (index, args, status, error) in [
        (
            ELEMENT_CONTAINS,
            ["#a", "x"].as_slice(),
            "not_yet",
            r##"no element "#a" on the page"##,
        ),
        (
            ELEMENT_NOT_CONTAINS,
            &["#a", "x"],
            "not_yet",
            r##"no element "#a" on the page"##,
        ),
        (
            VISIBLE,
            &["#a"],
            "not_yet",
            r##"element "#a" is not visible"##,
        ),
        (NOT_VISIBLE, &["#a"], "passed", ""),
        (
            FIELD_CONTAINS,
            &["f", "x"],
            "not_yet",
            r#"no field "f" on the page"#,
        ),
        (CHECKED, &["f"], "not_yet", r#"no field "f" on the page"#),
        (UNCHECKED, &["f"], "not_yet", r#"no field "f" on the page"#),
        (
            READ_TEXT,
            &["#a", "out"],
            "fatal",
            r##"no element "#a" found within 1s"##,
        ),
    ] {
        let (stub, handle, dir) = open(absent(), quiet());
        let r = dispatch(handle, index, args, None, dir.path());
        assert_eq!(r["status"], status, "step {index}: {r}");
        assert_eq!(r["error"].as_str().unwrap_or(""), error, "{r}");
        assert!(
            stub.calls("Runtime.callFunctionOn").is_empty(),
            "step {index}"
        );
        drop_instance(handle);
    }
}

#[test]
fn a_refused_question_about_an_element_is_fatal() {
    let _guard = serial();
    let state = CdpState {
        fail: vec!["Runtime.callFunctionOn"],
        ..shown()
    };
    let (_stub, handle, dir) = open(state, quiet());
    let r = dispatch(handle, VISIBLE, &["a"], None, dir.path());
    assert_eq!(r["status"], "fatal", "{r}");
    assert!(error_of(&r).contains("Runtime.callFunctionOn"), "{r}");
    drop_instance(handle);
}
