//! The exports driven against a fake CDP endpoint. It behaves as Obscura
//! 0.2.9 does where that matters: ids are counted per connection, a reply
//! comes before the events it caused, and network events arrive a second
//! time under a session nobody asked for.

use std::time::{Duration, Instant};

use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};

use super::*;

mod click;
mod console;
mod fill;
mod find;
mod pages;
mod read;
mod script;

#[derive(Default)]
pub struct CdpState {
    /// `(connection, method, params, sessionId)`, in order.
    pub calls: Vec<(usize, String, Value, Option<String>)>,
    /// `(path, Authorization)` of every request.
    pub requests: Vec<(String, Option<String>)>,
    /// These methods answer with an error.
    pub fail: Vec<&'static str>,
    /// The connection is closed instead of answering this method.
    pub drop_on: Option<&'static str>,
    pub empty_product: bool,
    /// When set, a request without this bearer token gets 401.
    pub require_token: Option<&'static str>,
    /// What `/json/version` names instead of this stub.
    pub advertise: Option<&'static str>,
    /// The page: where it is and what it holds.
    pub url: String,
    pub title: String,
    /// The text of the body; `None` is a page without a body.
    pub text: Option<String>,
    pub html: String,
    /// The JSON the page writes of a script's result.
    pub script_result: Option<&'static str>,
    /// Events the page holds back until it is waited on.
    pub on_wait: Vec<Value>,
    /// How the next waits are refused, in order.
    pub wait_refusals: std::collections::VecDeque<&'static str>,
    /// The first lookups that find nothing.
    pub absent: usize,
    /// The evaluator refuses the expression.
    pub bad_xpath: bool,
    /// `querySelector` finds nothing and `DOM.querySelector` refuses.
    pub bad_css: bool,
    /// `setFileInputFiles` is refused with this message.
    pub file_refusal: Option<&'static str>,
    /// The found element is gone by the time it is used.
    pub stale: Option<Stale>,
    /// The attribute the found element has, if any.
    pub attribute: Option<&'static str>,
    pub found: Found,
    /// `Page.navigate` answers with this as its `errorText`.
    pub error_text: Option<&'static str>,
    /// The documents loaded so far: the page's `loaderId` is `loader-<n>`.
    pub loads: usize,
    pub connections: usize,
    /// Connections whose socket has ended.
    pub closed: usize,
    host: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stale {
    /// The handle's id means nothing any more, as after a navigation.
    Forgotten,
    /// The element is out of the page but the handle still answers.
    Removed,
}

/// What the found element shows, holds and is.
#[derive(Default)]
pub struct Found {
    pub text: &'static str,
    pub value: &'static str,
    pub displayed: bool,
    pub selected: bool,
    /// What the look before a click answers.
    pub aim: Value,
    /// What the look before typing answers.
    pub field: Value,
    /// The handle is dead when the style is to be put back.
    pub gone_after_click: bool,
}

type Cdp = Arc<Mutex<CdpState>>;

pub struct CdpStub {
    pub addr: String,
    pub state: Cdp,
    _rt: tokio::runtime::Runtime,
}

impl CdpStub {
    pub fn ws(&self) -> String {
        format!("ws://{}/devtools/browser", self.addr)
    }

    pub fn http(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn methods(&self) -> Vec<String> {
        let state = self.state.lock().expect("state");
        state.calls.iter().map(|c| c.1.clone()).collect()
    }

    pub fn calls(&self, method: &str) -> Vec<(usize, Value, Option<String>)> {
        let state = self.state.lock().expect("state");
        let of = state.calls.iter().filter(|c| c.1 == method);
        of.map(|c| (c.0, c.2.clone(), c.3.clone())).collect()
    }

    pub fn paths(&self) -> Vec<String> {
        let state = self.state.lock().expect("state");
        state.requests.iter().map(|r| r.0.clone()).collect()
    }
}

pub fn start_cdp(state: CdpState) -> CdpStub {
    let shared: Cdp = Arc::new(Mutex::new(state));
    let rt = tokio::runtime::Runtime::new().expect("runtime");
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .expect("bind");
    let addr = listener.local_addr().expect("addr").to_string();
    shared.lock().expect("state").host.clone_from(&addr);
    let app = Router::new()
        .fallback(endpoint)
        .with_state(Arc::clone(&shared));
    rt.spawn(async move { axum::serve(listener, app).await.expect("serve") });
    CdpStub {
        addr,
        state: shared,
        _rt: rt,
    }
}

async fn endpoint(
    State(state): State<Cdp>,
    uri: Uri,
    headers: HeaderMap,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    let auth = headers
        .get("authorization")
        .map(|v| v.to_str().unwrap_or("").to_string());
    let (refused, named) = {
        let mut st = state.lock().expect("state");
        st.requests.push((uri.path().to_string(), auth.clone()));
        let wanted = st.require_token.map(|t| format!("Bearer {t}"));
        let own = format!("ws://{}/devtools/browser", st.host);
        let named = st.advertise.map_or(own, str::to_string);
        (wanted.is_some() && wanted != auth, named)
    };
    if refused {
        return (StatusCode::UNAUTHORIZED, "who are you").into_response();
    }
    match (uri.path(), upgrade) {
        ("/json/version", _) => Json(json!({"webSocketDebuggerUrl": named})).into_response(),
        ("/devtools/browser", Ok(upgrade)) => {
            upgrade.on_upgrade(move |socket| connection(socket, state))
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn connection(mut socket: WebSocket, state: Cdp) {
    let number = {
        let mut st = state.lock().expect("state");
        st.connections += 1;
        st.connections
    };
    let (mut contexts, mut targets) = (0, 0);
    while let Some(Ok(message)) = socket.recv().await {
        let Message::Text(text) = message else {
            continue;
        };
        let request: Value = serde_json::from_str(&text).expect("a JSON request");
        let method = request["method"].as_str().unwrap_or("").to_string();
        let params = request["params"].clone();
        let session = request["sessionId"].as_str().map(str::to_string);
        let (fail, drop_it, empty_product) = {
            let mut st = state.lock().expect("state");
            st.calls
                .push((number, method.clone(), params.clone(), session.clone()));
            if method == "Target.createTarget" {
                targets += 1;
            }
            (
                st.fail.contains(&method.as_str()),
                st.drop_on == Some(method.as_str()),
                st.empty_product,
            )
        };
        if drop_it {
            break;
        }
        // A refused command changes nothing on the page.
        let (result, before, after, refusal) = if fail {
            (Value::Null, Vec::new(), Vec::new(), None)
        } else {
            pages::answer(
                &mut state.lock().expect("state"),
                &method,
                &params,
                targets,
                &mut contexts,
            )
        };
        let result = if method == "Browser.getVersion" && empty_product {
            json!({"product": ""})
        } else {
            result
        };
        let refusal = refusal.or(fail.then_some("stub says no"));
        let mut reply = if let Some(message) = refusal {
            json!({"id": request["id"], "error": {"code": -32000, "message": message}})
        } else {
            json!({"id": request["id"], "result": result})
        };
        if let Some(session) = &session {
            reply["sessionId"] = json!(session);
        }
        let out = pages::stamp(before, session.as_deref())
            .chain([reply])
            .chain(pages::stamp(after, session.as_deref()));
        for message in out {
            let _ = socket.send(Message::Text(message.to_string().into())).await;
        }
    }
    state.lock().expect("state").closed += 1;
}

fn cdp_config(url: &str, extra: Value) -> String {
    let mut cfg = json!({"browser": "obscura", "url": url, "base_url": "http://app.test"});
    if let (Some(base), Value::Object(over)) = (cfg.as_object_mut(), extra) {
        base.extend(over);
    }
    json!({"group": "browser", "instance": "main", "config": cfg, "options": {}}).to_string()
}

fn init_reply(url: &str, extra: Value) -> Value {
    take(bddkit_browser::bddkit_init_instance(
        c(&cdp_config(url, extra)).as_ptr(),
    ))
}

fn init_cdp(url: &str, extra: Value) -> u64 {
    let r = init_reply(url, extra);
    assert_eq!(r["ok"], true, "init failed: {r}");
    r["handle"].as_u64().expect("handle")
}

fn init_error(url: &str, extra: Value) -> String {
    let r = init_reply(url, extra);
    assert_eq!(r["ok"], false, "init passed: {r}");
    r["error"].as_str().expect("error").to_string()
}

const OPEN: [&str; 10] = [
    "Target.createBrowserContext",
    "Target.createTarget",
    "Target.attachToTarget",
    "Page.enable",
    "Page.addScriptToEvaluateOnNewDocument",
    "Page.setLifecycleEventsEnabled",
    "Runtime.enable",
    "Network.enable",
    "DOM.enable",
    "Emulation.setDeviceMetricsOverride",
];

#[test]
fn a_cdp_instance_opens_over_ws_and_never_speaks_webdriver() {
    let _guard = serial();
    let stub = start_cdp(CdpState::default());
    let handle = init_cdp(&stub.ws(), json!({}));
    assert_eq!(stub.methods(), OPEN);
    assert_eq!(stub.paths(), ["/devtools/browser"]);
    assert_eq!(
        stub.calls("Target.createTarget")[0].1,
        json!({"url": "about:blank", "browserContextId": "context-1"})
    );
    assert_eq!(
        stub.calls("Target.attachToTarget")[0].1,
        json!({"targetId": "page-1", "flatten": true})
    );
    for method in &OPEN[3..] {
        let session = stub.calls(method)[0].2.clone();
        assert_eq!(session.as_deref(), Some("page-1-session-1"), "{method}");
    }
    drop_instance(handle);
}

#[test]
fn an_http_url_is_resolved_through_json_version() {
    let _guard = serial();
    let stub = start_cdp(CdpState::default());
    let handle = init_cdp(&stub.http(), json!({}));
    assert_eq!(stub.paths(), ["/json/version", "/devtools/browser"]);
    assert_eq!(stub.methods(), OPEN);
    drop_instance(handle);
}

#[test]
fn the_token_is_a_bearer_header_on_both_requests_and_only_when_set() {
    let _guard = serial();
    for (extra, expected) in [
        (json!({"token": "tok-1"}), Some("Bearer tok-1")),
        (json!({}), None),
    ] {
        let stub = start_cdp(CdpState::default());
        let handle = init_cdp(&stub.http(), extra);
        let requests = stub.state.lock().expect("state").requests.clone();
        assert_eq!(requests.len(), 2, "{requests:?}");
        for (path, auth) in requests {
            assert_eq!(auth.as_deref(), expected, "{path}");
        }
        drop_instance(handle);
    }
}

#[test]
fn a_refused_handshake_names_the_endpoint_and_whether_a_token_was_sent() {
    let _guard = serial();
    let stub = start_cdp(CdpState {
        require_token: Some("good"),
        ..Default::default()
    });
    for url in [stub.ws(), stub.http()] {
        for (extra, sent) in [
            (json!({"token": "s3cr3t"}), "a token was sent"),
            (json!({}), "no token was sent"),
        ] {
            let error = init_error(&url, extra);
            assert!(error.contains(&stub.addr), "{error}");
            assert!(error.contains("401"), "{error}");
            assert!(error.contains(sent), "{error}");
            assert!(!error.contains("s3cr3t"), "{error}");
        }
    }
    let error = init_error(&stub.ws(), json!({"token": "bad\ntoken"}));
    assert!(error.contains("token"), "{error}");
    assert!(!error.contains("bad"), "{error}");
}

#[test]
fn a_failing_create_browser_context_fails_open_and_names_the_method() {
    let _guard = serial();
    let stub = start_cdp(CdpState {
        fail: vec!["Target.createBrowserContext"],
        ..Default::default()
    });
    let before = bddkit_browser::live_instances();
    let error = init_error(&stub.ws(), json!({}));
    assert!(error.contains("Target.createBrowserContext"), "{error}");
    assert!(error.contains("stub says no"), "{error}");
    assert_eq!(bddkit_browser::live_instances(), before);
}

#[test]
fn a_failure_after_the_context_exists_disposes_it() {
    let _guard = serial();
    let stub = start_cdp(CdpState {
        fail: vec!["Network.enable"],
        ..Default::default()
    });
    let error = init_error(&stub.ws(), json!({}));
    assert!(error.contains("Network.enable"), "{error}");
    assert_eq!(stub.calls("Target.disposeBrowserContext").len(), 1);
}

/// Ids are per connection, so two contexts are one create and one dispose on
/// each of two connections.
#[test]
fn two_instances_get_a_context_each_and_dispose_their_own() {
    let _guard = serial();
    let stub = start_cdp(CdpState::default());
    let first = init_cdp(&stub.ws(), json!({}));
    let second = init_cdp(&stub.ws(), json!({}));
    let connections = |method| {
        let calls = stub.calls(method);
        calls.iter().map(|c| c.0).collect::<Vec<_>>()
    };
    assert_eq!(connections("Target.createBrowserContext"), [1, 2]);
    assert_eq!(drop_instance(second)["ok"], true);
    assert_eq!(connections("Target.disposeBrowserContext"), [2]);
    assert_eq!(drop_instance(first)["ok"], true);
    assert_eq!(connections("Target.disposeBrowserContext"), [2, 1]);
}

#[test]
fn close_disposes_the_context_and_then_the_socket() {
    let _guard = serial();
    let stub = start_cdp(CdpState::default());
    let handle = init_cdp(&stub.ws(), json!({}));
    assert_eq!(drop_instance(handle)["ok"], true);
    let dispose = stub.calls("Target.disposeBrowserContext");
    assert_eq!(dispose.len(), 1, "{:?}", stub.methods());
    assert_eq!(dispose[0].1, json!({"browserContextId": "context-1"}));
    let deadline = Instant::now() + Duration::from_secs(2);
    while stub.state.lock().expect("state").closed == 0 {
        assert!(Instant::now() < deadline, "the socket stayed open");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn reset_opens_a_new_context_and_page_and_disposes_of_the_old_one() {
    let _guard = serial();
    let stub = start_cdp(CdpState::default());
    let handle = init_cdp(&stub.ws(), json!({}));
    stub.state.lock().expect("state").calls.clear();
    assert_eq!(reset(handle)["ok"], true);
    let mut expected = OPEN.to_vec();
    expected.push("Target.disposeBrowserContext");
    assert_eq!(stub.methods(), expected);
    assert_eq!(
        stub.calls("Target.disposeBrowserContext")[0].1,
        json!({"browserContextId": "context-1"})
    );
    let enabled = stub.calls("Page.enable")[0].2.clone();
    assert_eq!(enabled.as_deref(), Some("page-2-session-1"));
    stub.state.lock().expect("state").calls.clear();
    assert_eq!(drop_instance(handle)["ok"], true);
    assert_eq!(
        stub.calls("Target.disposeBrowserContext")[0].1,
        json!({"browserContextId": "context-2"})
    );
}

#[test]
fn a_refused_reset_names_what_was_being_done_and_the_method() {
    let _guard = serial();
    let stub = start_cdp(CdpState::default());
    let handle = init_cdp(&stub.ws(), json!({}));
    stub.state.lock().expect("state").fail = vec!["Target.createBrowserContext"];
    let r = reset(handle);
    let error = r["error"].as_str().expect("error");
    assert!(
        error.starts_with("replacing the browser context: "),
        "{error}"
    );
    assert!(error.contains("Target.createBrowserContext"), "{error}");
    assert!(stub.calls("Target.disposeBrowserContext").is_empty());
    drop_instance(handle);
}

/// Far below the two minutes a call may take.
#[test]
fn a_dropped_socket_fails_the_waiting_call_and_every_later_one_at_once() {
    let _guard = serial();
    let stub = start_cdp(CdpState::default());
    let handle = init_cdp(&stub.ws(), json!({}));
    stub.state.lock().expect("state").drop_on = Some("Target.createBrowserContext");
    let started = Instant::now();
    for _ in 0..2 {
        let r = reset(handle);
        let error = r["error"].as_str().expect("error");
        assert!(error.contains("the CDP socket is closed"), "{error}");
    }
    let r = drop_instance(handle);
    assert!(
        r["error"]
            .as_str()
            .is_some_and(|e| e.contains("the CDP socket is closed")),
        "{r}"
    );
    assert!(started.elapsed() < Duration::from_secs(5));
}

fn probe(url: &str) -> Value {
    take(bddkit_browser::bddkit_probe_config(
        c(&cdp_config(url, json!({}))).as_ptr(),
    ))
}

#[test]
fn probe_opens_reads_the_version_and_closes() {
    let _guard = serial();
    let stub = start_cdp(CdpState::default());
    let r = probe(&stub.http());
    assert_eq!(r["ok"], true, "{r}");
    let mut expected = OPEN.to_vec();
    expected.extend(["Browser.getVersion", "Target.disposeBrowserContext"]);
    assert_eq!(stub.methods(), expected);
}

#[test]
fn probe_fails_without_a_product_name_or_a_version_and_still_closes() {
    let _guard = serial();
    for (state, needle) in [
        (
            CdpState {
                empty_product: true,
                ..Default::default()
            },
            "reported no product",
        ),
        (
            CdpState {
                fail: vec!["Browser.getVersion"],
                ..Default::default()
            },
            "Browser.getVersion",
        ),
    ] {
        let stub = start_cdp(state);
        let r = probe(&stub.ws());
        assert_eq!(r["ok"], false, "{r}");
        assert!(r["error"].as_str().expect("error").contains(needle), "{r}");
        assert_eq!(stub.calls("Target.disposeBrowserContext").len(), 1);
    }
}

/// The steps that run on a CDP session; `steps::route` refuses the others.
/// `coverage` demands e2e scenarios for every one of these.
pub const ON_CDP: &[u32] = &[
    AM_ON,
    RELOAD,
    SHOULD_BE_ON,
    TITLE_SHOULD_BE,
    PAGE_CONTAINS,
    PAGE_NOT_CONTAINS,
    DUMP_DOM,
    READ_ATTR,
    DUMP_DOM_OF,
    DUMP_CONSOLE,
    NO_CONSOLE_ERRORS,
    READ_TEXT,
    ELEMENT_CONTAINS,
    ELEMENT_NOT_CONTAINS,
    VISIBLE,
    NOT_VISIBLE,
    FIELD_CONTAINS,
    CHECKED,
    UNCHECKED,
    FOLLOW,
    PRESS,
    CLICK_ON,
    CHECK,
    UNCHECK,
    FILL_IN,
    SELECT,
    ATTACH,
    SCRIPT,
    SCRIPT_DOC,
    SCREENSHOT,
    NOTE,
    NOTE_AT,
    NOTE_FOR,
    NOTE_AT_FOR,
    NOTE_HIDE,
];

/// The network steps read the buffers and never touch the page: without the
/// refusal they would judge a redirected request by its final address.
#[test]
fn an_unsupported_step_fails_fatal_and_sends_nothing() {
    let _guard = serial();
    let stub = start_cdp(CdpState::default());
    let handle = init_cdp(&stub.ws(), json!({}));
    let dir = artifacts();
    let steps = take(bddkit_browser::bddkit_list_steps());
    let count = u32::try_from(steps.as_array().expect("an array").len()).expect("fits");
    for index in (0..count).filter(|i| !ON_CDP.contains(i)) {
        let r = dispatch(handle, index, &["1", "2", "3"], Some("doc"), dir.path());
        assert_eq!(r["status"], "fatal", "step {index}: {r}");
        assert_eq!(
            r["error"],
            format!("step {index} is not supported on obscura yet"),
            "{r}"
        );
    }
    assert_eq!(stub.methods(), OPEN);
    drop_instance(handle);
}

#[test]
fn an_unreachable_endpoint_named_by_json_version_is_the_one_in_the_error() {
    let _guard = serial();
    let stub = start_cdp(CdpState {
        advertise: Some("ws://127.0.0.1:1/devtools/browser"),
        ..Default::default()
    });
    let error = init_error(&stub.http(), json!({}));
    assert!(
        error.contains("ws://127.0.0.1:1/devtools/browser"),
        "{error}"
    );
}

#[test]
fn a_probe_names_the_call_that_failed_rather_than_the_close_after_it() {
    let _guard = serial();
    let stub = start_cdp(CdpState {
        drop_on: Some("Browser.getVersion"),
        ..Default::default()
    });
    let r = probe(&stub.ws());
    let error = r["error"].as_str().expect("error");
    assert!(error.contains("Browser.getVersion"), "{error}");
}
