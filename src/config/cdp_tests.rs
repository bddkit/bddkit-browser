//! `browser: obscura`, `protocol`, `token` and what CDP refuses.

use super::*;
use serde_json::json;

fn webdriver_chrome() -> Value {
    json!({"browser": "chrome", "url": "http://localhost:4444"})
}

fn obscura() -> Value {
    json!({"browser": "obscura", "url": "ws://127.0.0.1:9222/devtools/browser"})
}

/// Each body is refused and the message holds the phrase.
fn assert_refused(cases: &[(Value, &str)]) {
    for (body, needle) in cases {
        let error = InstanceConfig::parse(body).expect_err(&format!("accepted {body}"));
        assert!(error.contains(needle), "{body}: {error}");
    }
}

#[test]
fn the_protocol_follows_from_the_browser() {
    let c = InstanceConfig::parse(&obscura()).expect("obscura");
    assert_eq!(c.browser, Browser::Obscura);
    assert!(
        matches!(c.mode, Mode::Cdp { token: None, .. }),
        "{:?}",
        c.mode
    );
    for browser in ["chrome", "firefox", "edge"] {
        let mut body = webdriver_chrome();
        body["browser"] = json!(browser);
        for protocol in [Value::Null, json!("webdriver")] {
            body["protocol"] = protocol;
            let c = InstanceConfig::parse(&body).expect("webdriver");
            assert!(
                matches!(c.mode, Mode::Remote { .. }),
                "{browser}: {:?}",
                c.mode
            );
        }
    }
    let mut body = obscura();
    body["protocol"] = json!("cdp");
    InstanceConfig::parse(&body).expect("explicit cdp");
}

#[test]
fn a_pair_of_browser_and_protocol_outside_the_two_is_refused() {
    let pair = |browser: &str, protocol: &str| json!({"browser": browser, "protocol": protocol, "url": "http://h:9222"});
    assert_refused(&[
        (
            pair("obscura", "webdriver"),
            "browser obscura with protocol webdriver is not supported yet",
        ),
        (
            pair("chrome", "cdp"),
            "browser chrome with protocol cdp is not supported yet",
        ),
        (
            pair("firefox", "cdp"),
            "browser firefox with protocol cdp is not supported yet",
        ),
        (
            pair("edge", "cdp"),
            "browser edge with protocol cdp is not supported yet",
        ),
        (
            pair("chrome", "bidi"),
            "\"protocol\" must be webdriver or cdp",
        ),
    ]);
}

/// `obscura()` with one key replaced.
fn obscura_with(key: &str, value: Value) -> Value {
    let mut body = obscura();
    body[key] = value;
    body
}

#[test]
fn under_cdp_the_url_is_ws_or_http() {
    for url in [
        "ws://127.0.0.1:9222/devtools/browser",
        "http://127.0.0.1:9222",
    ] {
        let c = InstanceConfig::parse(&obscura_with("url", json!(url))).expect(url);
        let Mode::Cdp { url: parsed, .. } = &c.mode else {
            panic!("cdp")
        };
        assert!(parsed.as_str().starts_with(url), "{parsed}");
    }
    assert_refused(&[
        (
            obscura_with("url", json!("https://h:9222")),
            "no TLS in this build",
        ),
        (
            obscura_with("url", json!("wss://h:9222")),
            "no TLS in this build",
        ),
        (
            obscura_with("url", json!("ftp://h:9222")),
            "ws:// or http://",
        ),
        (obscura_with("url", json!("h:9222")), "missing host"),
    ]);
}

#[test]
fn obscura_refuses_what_means_nothing_to_it() {
    let managed = "obscura has no managed mode yet: set \"url\"";
    assert_refused(&[
        (json!({"browser": "obscura"}), managed),
        (json!({"browser": "obscura", "url": ""}), managed),
        (
            json!({"browser": "obscura", "browser_path": "/nope"}),
            managed,
        ),
        (
            obscura_with("offline", json!(true)),
            "\"offline\" is a managed-mode key",
        ),
        (
            obscura_with("capabilities", json!({})),
            "\"capabilities\" means nothing to obscura",
        ),
        (
            obscura_with("headless", json!(false)),
            "\"headless\" means nothing to obscura",
        ),
        (
            obscura_with("record", json!(true)),
            "the session video needs Selenium Grid",
        ),
    ]);
    let mut body = obscura_with("record", json!(false));
    body["video"] = json!({"from": "/videos/{session_id}.mp4"});
    let c = InstanceConfig::parse(&body).expect("record: false");
    assert!(c.record.is_none());
    body["video"] = json!({"bogus": 1});
    assert_refused(&[(body, "unknown key \"bogus\" in \"video\"")]);
}

#[test]
fn a_token_is_read_under_cdp_and_refused_under_webdriver() {
    let c = InstanceConfig::parse(&obscura_with("token", json!("s3cr3t"))).expect("token");
    assert!(
        matches!(&c.mode, Mode::Cdp { token: Some(t), .. } if t == "s3cr3t"),
        "{:?}",
        c.mode
    );
    let mut webdriver = webdriver_chrome();
    webdriver["token"] = json!("s3cr3t");
    assert_refused(&[
        (webdriver, "\"token\" is for protocol cdp only"),
        (
            obscura_with("token", json!("")),
            "\"token\" must not be empty",
        ),
        (
            obscura_with("token", json!(7)),
            "\"token\" must be a string",
        ),
    ]);
}
