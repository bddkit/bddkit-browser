//! Steps 13 and 33, and a stale handle for any step: what is said to the browser about an element, and how its
//! refusals read. The stub runs no JavaScript, so which element an expression
//! finds is `tests/features/lookup.feature`'s to prove, on a real engine.

use super::pages::{error_of, open};
use super::*;

const NOPE: &str = r##"no element "#nope" found within 1s"##;

fn quiet() -> Value {
    json!({"on_failure": "none", "find_timeout_secs": 1})
}

fn read_attribute(state: CdpState, selector: &str) -> (CdpStub, Value) {
    let (stub, handle, dir) = open(state, quiet());
    let args = ["href", selector, "out"];
    let r = dispatch(handle, READ_ATTR, &args, None, dir.path());
    drop_instance(handle);
    (stub, r)
}

fn linked() -> CdpState {
    CdpState {
        attribute: Some("/x"),
        ..Default::default()
    }
}

#[test]
fn an_attribute_is_read_through_the_handle_of_the_lookup() {
    let _guard = serial();
    for (selector, lookup) in [
        ("xpath=//a", "((x, find) => find(x, document))(\"//a\", "),
        ("a.first", "document.querySelector(\"a.first\")"),
    ] {
        let (stub, r) = read_attribute(linked(), selector);
        assert_eq!(r["status"], "passed", "{r}");
        assert_eq!(r["vars"]["out"], "/x", "{r}");
        let (_, params, session) = stub.calls("Runtime.evaluate").remove(0);
        assert_eq!(session.as_deref(), Some("page-1-session-1"));
        let expression = params["expression"].as_str().expect("an expression");
        assert!(expression.starts_with(lookup), "{expression}");
        assert!(!expression.contains("document.evaluate"), "{expression}");
        // Without the group a reset releases nothing.
        assert_eq!(params["objectGroup"], "bddkit", "{params}");
        let (_, params, session) = stub.calls("Runtime.callFunctionOn").remove(0);
        assert_eq!(session.as_deref(), Some("page-1-session-1"));
        assert_eq!(params["objectId"], "element-1", "{params}");
        assert_eq!(params["arguments"], json!([{"value": "href"}]));
    }
}

#[test]
fn the_dom_of_an_element_is_asked_for_by_its_handle() {
    let _guard = serial();
    let state = CdpState {
        html: "<a>x</a>".into(),
        ..Default::default()
    };
    let (stub, handle, dir) = open(state, quiet());
    let r = dispatch(handle, DUMP_DOM_OF, &["a"], None, dir.path());
    assert_eq!(r["status"], "passed", "{r}");
    let written = std::fs::read_to_string(dir.path().join("dom-1.html")).expect("dom-1.html");
    assert_eq!(written, "<a>x</a>");
    assert_eq!(
        stub.calls("DOM.getOuterHTML")[0].1,
        json!({"objectId": "element-1"})
    );
    drop_instance(handle);
}

#[test]
fn a_selector_the_browser_refuses_is_fatal_at_once() {
    let _guard = serial();
    let xpath = CdpState {
        bad_xpath: true,
        ..Default::default()
    };
    let css = CdpState {
        bad_css: true,
        ..Default::default()
    };
    for (state, selector, needle) in [
        (xpath, "xpath=//a[", "SyntaxError: unexpected end"),
        (css, "a[", "Failed to parse selector"),
    ] {
        let started = Instant::now();
        let (_stub, r) = read_attribute(state, selector);
        assert_eq!(r["status"], "fatal", "{r}");
        assert!(error_of(&r).contains(needle), "{r}");
        // One line: the script's stack says nothing to a tester.
        assert!(!error_of(&r).contains('\n'), "{r}");
        assert!(started.elapsed() < Duration::from_secs(1), "waited: {r}");
    }
}

#[test]
fn an_element_that_appears_on_a_later_poll_is_found() {
    let _guard = serial();
    let state = CdpState {
        absent: 2,
        ..linked()
    };
    let (stub, r) = read_attribute(state, "a");
    assert_eq!(r["status"], "passed", "{r}");
    assert_eq!(stub.calls("Runtime.evaluate").len(), 3);
}

#[test]
fn an_element_that_never_appears_fails_after_the_wait() {
    let _guard = serial();
    let state = CdpState {
        absent: usize::MAX,
        ..Default::default()
    };
    let (_stub, r) = read_attribute(state, "#nope");
    assert_eq!(r["status"], "fatal", "{r}");
    assert_eq!(error_of(&r), NOPE);
}

/// A navigation forgets the handle; an element removed from the page keeps it.
#[test]
fn a_stale_element_names_what_was_being_done() {
    let _guard = serial();
    for stale in [Stale::Forgotten, Stale::Removed] {
        for (index, args, doing) in [
            (
                READ_ATTR,
                ["href", "a", "out"].as_slice(),
                "reading the attribute \"href\"",
            ),
            (DUMP_DOM_OF, &["a"], "reading the DOM of the element"),
            (READ_TEXT, &["a", "out"], "reading the text"),
            (VISIBLE, &["a"], "checking that the element is visible"),
            (
                FIELD_CONTAINS,
                &["a", "x"],
                "reading the property \"value\"",
            ),
            (CHECKED, &["a"], "checking that the element is selected"),
        ] {
            let state = CdpState {
                stale: Some(stale),
                ..linked()
            };
            let (stub, handle, dir) = open(state, quiet());
            let r = dispatch(handle, index, args, None, dir.path());
            let status = if [VISIBLE, FIELD_CONTAINS, CHECKED].contains(&index) {
                "not_yet"
            } else {
                "fatal"
            };
            assert_eq!(r["status"], status, "{stale:?}: {r}");
            assert_eq!(
                error_of(&r),
                format!("{doing}: stale element: it is no longer on the page"),
                "{stale:?}"
            );
            assert!(stub.calls("DOM.getOuterHTML").is_empty(), "{stale:?}");
            drop_instance(handle);
        }
    }
}

#[test]
fn a_missing_attribute_fails() {
    let _guard = serial();
    let (_stub, r) = read_attribute(CdpState::default(), "a");
    assert_eq!(r["status"], "fatal", "{r}");
    assert_eq!(error_of(&r), "the element has no attribute \"href\"");
}
