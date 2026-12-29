//! Scripts, screenshots and the size of the window. What the page does with a
//! script is tested on real engines, in `tests/e2e`.

use super::pages::{error_of, open};
use super::*;

#[test]
fn every_new_page_gets_the_size_of_the_window() {
    let _guard = serial();
    let stub = start_cdp(CdpState::default());
    let handle = init_cdp(&stub.ws(), json!({"window": "1100x650"}));
    assert_eq!(reset(handle)["ok"], true);
    let size = json!({"width": 1100, "height": 650, "deviceScaleFactor": 1, "mobile": false});
    let sent: Vec<_> = stub
        .calls("Emulation.setDeviceMetricsOverride")
        .into_iter()
        .map(|(_, params, session)| (params, session.expect("a session")))
        .collect();
    assert_eq!(
        sent,
        [
            (size.clone(), "page-1-session-1".to_string()),
            (size, "page-2-session-1".to_string()),
        ]
    );
    drop_instance(handle);
}

#[test]
fn a_script_is_awaited_and_its_json_becomes_the_variable() {
    let _guard = serial();
    for (json_text, stored) in [
        (Some(r#""plain""#), "plain"),
        (Some(r#"{"a":[1,false]}"#), r#"{"a":[1,false]}"#),
        (Some("null"), ""),
        // `undefined`, a function or a symbol: the page writes nothing.
        (None, ""),
    ] {
        let state = CdpState {
            script_result: json_text,
            ..Default::default()
        };
        let (stub, handle, dir) = open(state, json!({}));
        let r = dispatch(handle, SCRIPT, &["return window.x"], None, dir.path());
        assert_eq!(r["status"], "passed", "{r}");
        assert_eq!(r["vars"]["script_result"], stored, "{r}");
        let sent = stub.calls("Runtime.evaluate")[0].1.clone();
        assert_eq!(sent["awaitPromise"], true, "{sent}");
        let expression = sent["expression"].as_str().expect("an expression");
        // The script is early in the command, which a dump cuts short.
        assert!(
            expression.starts_with("Promise.resolve((function(){ return window.x\n}).apply("),
            "{expression}"
        );
        drop_instance(handle);
    }
}

#[test]
fn a_screenshot_is_written_as_the_browser_sent_it() {
    let _guard = serial();
    let (stub, handle, dir) = open(CdpState::default(), json!({}));
    let r = dispatch(handle, SCREENSHOT, &[], None, dir.path());
    assert_eq!(r["status"], "passed", "{r}");
    let png = std::fs::read(dir.path().join("screenshot-1.png")).expect("the file");
    assert!(png.starts_with(b"\x89PNG"));
    assert_eq!(
        stub.calls("Page.captureScreenshot")[0].1,
        json!({"format": "png"})
    );
    drop_instance(handle);
}

/// An Obscura built without rendering refuses it.
#[test]
fn a_refused_screenshot_fails_its_step_and_is_one_line_of_another_failure() {
    let _guard = serial();
    let state = CdpState {
        fail: vec!["Page.captureScreenshot"],
        url: "http://app.test/".into(),
        ..Default::default()
    };
    let (_stub, handle, dir) = open(state, json!({"on_failure": "screenshot"}));
    let r = dispatch(handle, SCREENSHOT, &[], None, dir.path());
    assert_eq!(r["status"], "fatal", "{r}");
    assert!(error_of(&r).contains("stub says no"), "{r}");

    let r = dispatch(handle, SHOULD_BE_ON, &["/elsewhere"], None, dir.path());
    let kept = take(bddkit_browser::bddkit_failure_context(handle));
    assert!(error_of(&r).contains("/elsewhere"), "{r}");
    let dumps = [r["diagnostics"].clone(), kept["diagnostics"].clone()];
    let screenshot = dumps
        .iter()
        .filter_map(Value::as_array)
        .flatten()
        .find(|d| d["title"] == "Screenshot")
        .unwrap_or_else(|| panic!("no word on the screenshot: {dumps:?}"));
    let content = screenshot["content"].as_str().expect("text");
    assert!(content.starts_with("not taken: "), "{content}");
    assert!(!content.contains('\n'), "{content}");
    drop_instance(handle);
}
