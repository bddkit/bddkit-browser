//! On-page notes: the script the plugin runs and the record it hands back.

use super::*;

fn note_script(stub: &Stub) -> String {
    calls(stub)
        .into_iter()
        .rev()
        .find(|c| c.starts_with("POST /session/s1/execute/sync") && c.contains("bddkit-note"))
        .expect("the note script ran")
}

#[test]
fn a_note_goes_to_the_page_as_an_argument_never_as_script_text() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    let handle = init(&stub, json!({}));
    let dir = artifacts();
    let target = dir.path().join("000001");
    let text = "rewrote <b>history</b>'); alert(1);//";
    let r = dispatch(handle, NOTE, &[], Some(text), &target);
    assert_eq!(r["status"], "passed", "{r}");
    let call = note_script(&stub);
    let body: Value = serde_json::from_str(
        call.split_once(' ')
            .and_then(|(_, rest)| rest.split_once(' '))
            .expect("body")
            .1,
    )
    .expect("JSON");
    assert_eq!(body["args"][0], text);
    assert_eq!(
        body["args"].as_array().expect("args")[1..6],
        [
            json!(16),
            json!(16),
            Value::Null,
            json!("#1a1a1a"),
            json!("#fff8c5")
        ]
    );
    let script = body["script"].as_str().expect("script");
    assert!(
        !script.contains("alert(1)"),
        "the text must not be spliced into the script"
    );
    for needle in [
        "attachShadow",
        "pointer-events",
        "2147483647",
        "textContent",
    ] {
        assert!(script.contains(needle), "the script lacks {needle}");
    }
    drop_instance(handle);
}

#[test]
fn a_shown_note_leaves_a_record_for_the_event_stream() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    let handle = init(&stub, json!({}));
    let dir = artifacts();
    let target = dir.path().join("000001");
    let r = dispatch(handle, NOTE_FOR, &["5"], Some("cron started"), &target);
    assert_eq!(r["status"], "passed", "{r}");
    let d = &r["diagnostics"][0];
    assert_eq!(
        (d["kind"].clone(), d["in_dump"].clone()),
        (json!("note"), json!(false))
    );
    let content: Value =
        serde_json::from_str(d["content"].as_str().expect("content")).expect("JSON");
    assert_eq!(content, json!({"text": "cron started", "seconds": 5}));
    drop_instance(handle);
}

#[test]
fn the_step_position_beats_the_configured_one_and_both_beat_the_default() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    let handle = init(
        &stub,
        json!({"note": {"x": 40, "y": 50, "background": "black", "text": "white"}}),
    );
    let dir = artifacts();
    let target = dir.path().join("000001");
    let args_of = |stub: &Stub| -> Vec<Value> {
        let call = note_script(stub);
        let body = call.splitn(3, ' ').nth(2).expect("body").to_string();
        serde_json::from_str::<Value>(&body).expect("JSON")["args"]
            .as_array()
            .expect("args")
            .clone()
    };
    dispatch(handle, NOTE, &[], Some("a"), &target);
    assert_eq!(
        args_of(&stub)[1..6],
        [
            json!(40),
            json!(50),
            Value::Null,
            json!("white"),
            json!("black")
        ]
    );
    dispatch(handle, NOTE_AT_FOR, &["80", "150", "2"], Some("b"), &target);
    assert_eq!(args_of(&stub)[1..4], [json!(80), json!(150), json!(2)]);
    dispatch(handle, NOTE_AT, &["7", "8"], Some("c"), &target);
    assert_eq!(args_of(&stub)[1..4], [json!(7), json!(8), Value::Null]);
    drop_instance(handle);
}

#[test]
fn hiding_runs_the_same_script_with_no_text_and_leaves_no_record() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    let handle = init(&stub, json!({}));
    let dir = artifacts();
    let target = dir.path().join("000001");
    let r = dispatch(handle, NOTE_HIDE, &[], None, &target);
    assert_eq!(r["status"], "passed", "{r}");
    assert!(r.get("diagnostics").is_none_or(|d| d == &json!([])), "{r}");
    assert!(note_script(&stub).contains("\"args\":[null]"));
    drop_instance(handle);
}

#[test]
fn a_note_without_a_doc_string_or_with_a_bad_number_fails_at_once() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    let handle = init(&stub, json!({"on_failure": "none"}));
    let dir = artifacts();
    let target = dir.path().join("000001");
    let r = dispatch(handle, NOTE, &[], None, &target);
    assert_eq!(r["status"], "fatal");
    assert!(
        r["error"].as_str().expect("error").contains("doc string"),
        "{r}"
    );
    let r = dispatch(handle, NOTE_FOR, &["soon"], Some("x"), &target);
    assert_eq!(r["status"], "fatal");
    assert!(
        r["error"].as_str().expect("error").contains("whole number"),
        "{r}"
    );
    drop_instance(handle);
}

#[test]
fn the_manifest_declares_the_note_steps_as_typed_expressions() {
    let steps = take(bddkit_browser::bddkit_list_steps());
    let expressions: Vec<&str> = steps
        .as_array()
        .expect("array")
        .iter()
        .filter_map(|s| s["expression"].as_str())
        .collect();
    assert_eq!(
        expressions,
        [
            "I show a note:",
            "I show a note at {x:uint},{y:uint}:",
            "I show a note for {seconds:uint} second(s):",
            "I show a note at {x:uint},{y:uint} for {seconds:uint} second(s):",
            "I hide the note",
        ]
    );
    for s in steps.as_array().expect("array").iter().skip(34) {
        assert!(
            s.get("pattern").is_none(),
            "a step declares one of the two: {s}"
        );
    }
}

#[test]
fn the_newlines_the_host_keeps_around_a_doc_string_are_not_part_of_the_note() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    let handle = init(&stub, json!({}));
    let dir = artifacts();
    let target = dir.path().join("000001");
    let r = dispatch(handle, NOTE, &[], Some("\nline one\n\nline two\n"), &target);
    let content: Value =
        serde_json::from_str(r["diagnostics"][0]["content"].as_str().expect("content"))
            .expect("JSON");
    assert_eq!(content["text"], "line one\n\nline two");
    assert!(note_script(&stub).contains("\"args\":[\"line one\\n\\nline two\","));
    drop_instance(handle);
}
