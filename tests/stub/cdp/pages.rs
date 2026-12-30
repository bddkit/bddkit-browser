//! The navigation and page steps, and how the stub's page behaves: as
//! Obscura 0.2.9 does, the `load` of `about:blank` comes before the reply to
//! the command that asked for events, and the events of a navigation or a
//! reload after the reply.

use super::*;

/// A `load` lifecycle event.
fn load(frame: &str, loader: &str) -> Value {
    json!({"method": "Page.lifecycleEvent",
        "params": {"frameId": frame, "loaderId": loader, "name": "load", "timestamp": 1.0}})
}

/// What a new document causes: before its own `load`, a late one of the
/// document it replaces and one of an iframe.
fn new_document(st: &mut CdpState) -> (String, Vec<Value>) {
    let old = format!("loader-{}", st.loads);
    st.loads += 1;
    let new = format!("loader-{}", st.loads);
    let events = vec![
        json!({"method": "Page.loadEventFired", "params": {"timestamp": 1.0}}),
        load("page-1", &old),
        load("frame-2", "loader-frame"),
        load("page-1", &new),
    ];
    (new, events)
}

fn value(value: Option<&str>) -> Value {
    value.map_or_else(
        || json!({"result": {"type": "object", "subtype": "null", "value": null}}),
        |v| json!({"result": {"type": "string", "value": v}}),
    )
}

/// What a step looks an element up with, rather than a question about the page.
fn is_lookup(params: &Value) -> bool {
    let expression = params["expression"].as_str().unwrap_or("");
    expression.starts_with("((x, find) => find(x, document))(")
        || expression.starts_with("document.querySelector(")
}

/// The answer to a lookup: a handle, nothing, or the evaluator's refusal.
fn lookup(st: &mut CdpState) -> Value {
    if st.bad_xpath {
        let thrown = json!({"type": "object", "subtype": "error", "className": "SyntaxError",
            "description": "SyntaxError: unexpected end in XPath \"//a[\"\n    at <eval-remote>:1:13"});
        return json!({"result": thrown, "exceptionDetails": {"text": "Uncaught", "exception": thrown}});
    }
    if st.absent > 0 || st.bad_css {
        st.absent = st.absent.saturating_sub(1);
        return json!({"result": {"type": "object", "subtype": "null", "value": null}});
    }
    json!({"result": {"type": "object", "subtype": "node", "objectId": "element-1"}})
}

/// A function run on an element: whether it is on the page, or what was asked
/// about it as `[value]`, `null` when the element has left the page.
fn call_on(st: &CdpState, params: &Value) -> Value {
    let removed = st.stale == Some(Stale::Removed);
    let asked = params["functionDeclaration"].as_str().unwrap_or("");
    let is = |name: &str| asked.starts_with(&format!("function {name}("));
    // The option looked up inside a select.
    if asked.starts_with("function(value) {") {
        return json!({"result": {"type": "object", "subtype": "node", "objectId": "option-1"}});
    }
    let value = if asked.starts_with("function() {") {
        json!(!removed)
    } else if removed {
        Value::Null
    } else if is("aimClick") {
        json!([st.found.aim])
    } else if is("clearField") {
        json!([st.found.field])
    } else if is("focusField") {
        json!([st.found.field["textarea"] == true])
    } else if is("sendChange") {
        json!([true])
    } else if is("readText") {
        json!([st.found.text])
    } else if is("isDisplayed") {
        json!([st.found.displayed])
    } else if is("isSelected") {
        json!([st.found.selected])
    } else if is("readProperty") {
        json!([st.found.value])
    } else {
        json!([st.attribute])
    };
    json!({"result": {"type": "object", "value": value}})
}

/// The result of one command, and the events sent before and after it.
pub(super) fn answer(
    st: &mut CdpState,
    method: &str,
    params: &Value,
    targets: usize,
    contexts: &mut usize,
) -> (Value, Vec<Value>, Vec<Value>, Option<&'static str>) {
    let mut refusal = None;
    if st.stale == Some(Stale::Forgotten)
        && matches!(method, "Runtime.callFunctionOn" | "DOM.getOuterHTML")
    {
        let gone = Some("Could not find object with given id");
        return (Value::Null, Vec::new(), Vec::new(), gone);
    }
    let restoring = params["functionDeclaration"]
        .as_str()
        .is_some_and(|f| f.starts_with("function unstyle("));
    if restoring && st.found.gone_after_click {
        let gone = Some("Could not find object with given id");
        return (Value::Null, Vec::new(), Vec::new(), gone);
    }
    let mut before = Vec::new();
    let mut after = Vec::new();
    if params["expression"] == "new Promise(r => setTimeout(r, 0))" {
        let refusal = st.wait_refusals.pop_front();
        if refusal.is_none() {
            before = std::mem::take(&mut st.on_wait);
        }
        let done = json!({"result": {"type": "undefined"}});
        return (done, before, after, refusal);
    }
    let result = match method {
        "Target.createBrowserContext" => {
            *contexts += 1;
            json!({"browserContextId": format!("context-{contexts}")})
        }
        "Target.createTarget" => json!({"targetId": format!("page-{targets}")}),
        "Target.attachToTarget" => json!({"sessionId": format!("page-{targets}-session-1")}),
        "Browser.getVersion" => json!({"product": "Chrome/143.0.0.0"}),
        "Page.enable" | "Page.setLifecycleEventsEnabled" => {
            before.push(load("page-1", "loader-0"));
            json!({})
        }
        "Page.getFrameTree" => json!({"frameTree": {"frame": {
            "id": "page-1", "loaderId": format!("loader-{}", st.loads), "url": st.url}}}),
        "Page.navigate" => {
            st.url = params["url"].as_str().unwrap_or("").to_string();
            let (loader, events) = new_document(st);
            // A request, also repeated under a session nobody asked for.
            for session in [None, Some("page-1-session")] {
                let mut event = json!({"method": "Network.requestWillBeSent", "params": {
                    "requestId": "r1", "wallTime": 1.5,
                    "request": {"url": "http://app.test/", "method": "GET", "headers": {}}}});
                if let Some(session) = session {
                    event["sessionId"] = json!(session);
                }
                after.push(event);
            }
            let mut reply = json!({"frameId": "page-1", "loaderId": loader});
            if let Some(error) = st.error_text {
                reply["errorText"] = json!(error);
            } else {
                after.extend(events);
            }
            reply
        }
        "Page.reload" => {
            after = new_document(st).1;
            json!({})
        }
        "Runtime.evaluate" if is_lookup(params) => lookup(st),
        "Runtime.evaluate" => match params["expression"].as_str().unwrap_or("") {
            "location.href" => value(Some(&st.url)),
            "document.title" => value(Some(&st.title)),
            text if text.starts_with("document.body ? ") => value(st.text.as_deref()),
            text if text.starts_with("Promise.resolve((function(){") => value(st.script_result),
            _ => json!({"result": {"type": "undefined"}}),
        },
        // Obscura numbers the document's node 0.
        "DOM.getDocument" => json!({"root": {"nodeId": 0, "nodeName": "#document"}}),
        "Runtime.callFunctionOn" => call_on(st, params),
        "DOM.getOuterHTML" => json!({"outerHTML": st.html}),
        "Page.captureScreenshot" => json!({"data": PNG_1X1}),
        // Obscura answers node 0 for a selector that matches nothing.
        "DOM.querySelector" if st.bad_css => {
            refusal = Some("Failed to parse selector 'a[': ParseError");
            json!({})
        }
        "DOM.querySelector" => json!({"nodeId": 0}),
        "DOM.setFileInputFiles" if st.file_refusal.is_some() => {
            refusal = st.file_refusal;
            json!({})
        }
        _ => json!({}),
    };
    (result, before, after, refusal)
}

/// The events of the page's session, unless they name one themselves.
pub(super) fn stamp(events: Vec<Value>, session: Option<&str>) -> impl Iterator<Item = Value> {
    events.into_iter().map(move |mut event| {
        if event.get("sessionId").is_none() {
            event["sessionId"] = json!(session);
        }
        event
    })
}

/// An instance on a fresh stub, its opening calls forgotten.
pub(super) fn open(state: CdpState, extra: Value) -> (CdpStub, u64, tempfile::TempDir) {
    let stub = start_cdp(state);
    let handle = init_cdp(&stub.ws(), extra);
    stub.state.lock().expect("state").calls.clear();
    (stub, handle, artifacts())
}

fn page(url: &str) -> CdpState {
    CdpState {
        url: url.into(),
        title: "Sign in".into(),
        text: Some("  Welcome,\n\nann ".into()),
        ..Default::default()
    }
}

pub(super) fn error_of(r: &Value) -> &str {
    r["error"].as_str().expect("error")
}

#[test]
fn i_am_on_navigates_to_the_joined_url() {
    let _guard = serial();
    let (stub, handle, dir) = open(CdpState::default(), json!({}));
    let r = dispatch(handle, AM_ON, &["/login"], None, dir.path());
    assert_eq!(r["status"], "passed", "{r}");
    assert_eq!(
        stub.calls("Page.navigate")[0].1,
        json!({"url": "http://app.test/login"})
    );
    drop_instance(handle);
}

#[test]
fn a_refused_navigation_fails_with_the_url_and_the_reason_in_both_forms() {
    let _guard = serial();
    for (state, reason) in [
        (
            CdpState {
                fail: vec!["Page.navigate"],
                ..Default::default()
            },
            "stub says no",
        ),
        (
            CdpState {
                error_text: Some("net::ERR_ABORTED"),
                ..Default::default()
            },
            "net::ERR_ABORTED",
        ),
    ] {
        let (_stub, handle, dir) = open(state, json!({"on_failure": "none"}));
        let r = dispatch(handle, AM_ON, &["/login"], None, dir.path());
        assert_eq!(r["status"], "fatal", "{r}");
        assert!(error_of(&r).contains(reason), "{r}");
        assert!(error_of(&r).contains("http://app.test/login"), "{r}");
        drop_instance(handle);
    }
}

/// Obscura 0.2.9 stays on the page it was on, and the failure dump says so.
#[test]
fn a_refused_navigation_leaves_the_page_where_it_was() {
    let _guard = serial();
    let state = CdpState {
        fail: vec!["Page.navigate"],
        ..page("http://app.test/login")
    };
    let (_stub, handle, dir) = open(state, json!({"on_failure": "none"}));
    let r = dispatch(handle, AM_ON, &["/elsewhere"], None, dir.path());
    assert_eq!(r["status"], "fatal", "{r}");
    assert_eq!(
        r["diagnostics"][0]["content"],
        "http://app.test/login\nSign in"
    );
    drop_instance(handle);
}

#[test]
fn i_reload_the_page_reads_the_loader_and_then_reloads() {
    let _guard = serial();
    let (stub, handle, dir) = open(page("http://app.test/login"), json!({}));
    let r = dispatch(handle, RELOAD, &[], None, dir.path());
    assert_eq!(r["status"], "passed", "{r}");
    // The last look tells a late `load` of the old document from a redirect.
    assert_eq!(
        stub.methods(),
        ["Page.getFrameTree", "Page.reload", "Page.getFrameTree"]
    );
    drop_instance(handle);
}

#[test]
fn a_refused_reload_fails() {
    let _guard = serial();
    let state = CdpState {
        fail: vec!["Page.reload"],
        ..page("http://app.test/login")
    };
    let (_stub, handle, dir) = open(state, json!({"on_failure": "none"}));
    let r = dispatch(handle, RELOAD, &[], None, dir.path());
    assert_eq!(r["status"], "fatal", "{r}");
    assert!(error_of(&r).contains("stub says no"), "{r}");
    assert!(error_of(&r).contains("http://app.test/login"), "{r}");
    drop_instance(handle);
}

#[test]
fn the_page_assertions_pass_and_fail_as_they_do_on_webdriver() {
    let _guard = serial();
    let (_stub, handle, dir) = open(
        page("http://app.test/login?error=1"),
        json!({"on_failure": "none"}),
    );
    for (index, arg, status) in [
        (SHOULD_BE_ON, "/login?error=1", "passed"),
        (SHOULD_BE_ON, "/login", "not_yet"),
        (TITLE_SHOULD_BE, "Sign in", "passed"),
        (TITLE_SHOULD_BE, "Sign out", "not_yet"),
        (PAGE_CONTAINS, "Welcome, ann", "passed"),
        (PAGE_CONTAINS, "Goodbye", "not_yet"),
        (PAGE_NOT_CONTAINS, "Goodbye", "passed"),
        (PAGE_NOT_CONTAINS, "Welcome", "not_yet"),
    ] {
        let r = dispatch(handle, index, &[arg], None, dir.path());
        assert_eq!(r["status"], status, "step {index} {arg:?}: {r}");
    }
    drop_instance(handle);
}

#[test]
fn a_page_without_a_body_has_no_text_to_assert_on() {
    let _guard = serial();
    let (_stub, handle, dir) = open(CdpState::default(), json!({"on_failure": "none"}));
    for index in [PAGE_CONTAINS, PAGE_NOT_CONTAINS] {
        let r = dispatch(handle, index, &["x"], None, dir.path());
        assert_eq!(r["status"], "not_yet", "{r}");
        assert_eq!(error_of(&r), "the page has no body element");
    }
    drop_instance(handle);
}

#[test]
fn i_dump_the_dom_writes_the_outer_html_of_the_document() {
    let _guard = serial();
    let html = "<!DOCTYPE html><html><body>hi</body></html>";
    let state = CdpState {
        html: html.into(),
        ..Default::default()
    };
    let (stub, handle, dir) = open(state, json!({}));
    let r = dispatch(handle, DUMP_DOM, &[], None, dir.path());
    assert_eq!(r["status"], "passed", "{r}");
    let written = std::fs::read_to_string(dir.path().join("dom-1.html")).expect("dom-1.html");
    assert_eq!(written, html);
    assert_eq!(stub.calls("DOM.getOuterHTML")[0].1, json!({"nodeId": 0}));
    drop_instance(handle);
}

#[test]
fn a_dom_dump_the_browser_refuses_fails() {
    let _guard = serial();
    let state = CdpState {
        fail: vec!["DOM.getDocument"],
        ..Default::default()
    };
    let (_stub, handle, dir) = open(state, json!({"on_failure": "none"}));
    let r = dispatch(handle, DUMP_DOM, &[], None, dir.path());
    assert_eq!(r["status"], "fatal", "{r}");
    assert!(error_of(&r).contains("DOM.getDocument"), "{r}");
    drop_instance(handle);
}

#[test]
fn a_failure_dump_has_the_page_the_dom_and_the_last_cdp_exchange() {
    let _guard = serial();
    let (_stub, handle, dir) = open(
        page("http://app.test/login"),
        json!({"on_failure": "screenshot,dom,console,network"}),
    );
    let r = dispatch(handle, TITLE_SHOULD_BE, &["Home"], None, dir.path());
    let diagnostics = failure_context(handle);
    let titles: Vec<_> = diagnostics
        .iter()
        .map(|d| d["title"].as_str().expect("title"))
        .collect();
    // The network is left out of the dump of a CDP session.
    assert_eq!(
        titles,
        ["Page", "Screenshot", "DOM", "Console", "CDP"],
        "{r}"
    );
    assert_eq!(diagnostics[0]["content"], "http://app.test/login\nSign in");
    assert_eq!(diagnostics[1]["kind"], "image", "{r}");
    assert!(dir.path().join("screenshot-1.png").exists(), "{r}");
    assert!(dir.path().join("dom-1.html").exists(), "{r}");
    let last = diagnostics[4]["content"].as_str().expect("content");
    // The assertion's own exchange, not one the dump made.
    assert!(last.contains("document.title"), "{last}");
    drop_instance(handle);
}
