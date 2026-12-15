//! `record: true`: the session capability, and `bddkit_file_end` collecting the
//! Grid's file from a local folder or from an HTTP store (here a stub that
//! keeps the requests it was sent).

use super::*;

use axum::http::HeaderMap;
use axum::response::IntoResponse;

fn boxed(kind: [u8; 4], payload: &[u8]) -> Vec<u8> {
    let size = u32::try_from(payload.len() + 8).expect("size");
    [&size.to_be_bytes()[..], &kind, payload].concat()
}

/// The 28 bytes ffmpeg leaves while a recording is in progress.
fn mp4_header() -> Vec<u8> {
    boxed(*b"ftyp", b"isom\0\0\x02\0isomiso2mp41")
}

/// A finished mp4: the header, the frames, the index ffmpeg writes last.
fn mp4(frames: &[u8]) -> Vec<u8> {
    [
        mp4_header(),
        boxed(*b"mdat", frames),
        boxed(*b"moov", b"index"),
    ]
    .concat()
}

#[derive(Default)]
struct MediaState {
    files: HashMap<String, Vec<u8>>,
    /// `GET` answers 404 this many times before it serves the file.
    misses: u32,
    /// Then it serves only the header, as a recorder does until it stops.
    header_only: u32,
    delete_status: u16,
    /// `METHOD path?query`, with the headers of the request.
    seen: Vec<(String, HeaderMap)>,
}

struct Media {
    url: String,
    state: Arc<Mutex<MediaState>>,
    _rt: tokio::runtime::Runtime,
}

fn start_media(files: &[(&str, Vec<u8>)], misses: u32, delete_status: u16) -> Media {
    start_media_with(files, misses, 0, delete_status)
}

fn start_media_with(
    files: &[(&str, Vec<u8>)],
    misses: u32,
    header_only: u32,
    delete_status: u16,
) -> Media {
    let state = Arc::new(Mutex::new(MediaState {
        files: files
            .iter()
            .map(|(p, b)| ((*p).to_string(), b.clone()))
            .collect(),
        misses,
        header_only,
        delete_status,
        seen: Vec::new(),
    }));
    let rt = tokio::runtime::Runtime::new().expect("runtime");
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    let app = Router::new()
        .fallback(media_handler)
        .with_state(Arc::clone(&state));
    rt.spawn(async move { axum::serve(listener, app).await.expect("serve") });
    Media {
        url: format!("http://{addr}"),
        state,
        _rt: rt,
    }
}

async fn media_handler(
    State(state): State<Arc<Mutex<MediaState>>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
) -> axum::response::Response {
    let mut st = state.lock().expect("media state");
    let path = uri.path().to_string();
    st.seen.push((format!("{method} {uri}"), headers));
    match method.as_str() {
        "GET" if st.misses > 0 => {
            st.misses -= 1;
            StatusCode::NOT_FOUND.into_response()
        }
        "GET" if st.header_only > 0 && st.files.contains_key(&path) => {
            st.header_only -= 1;
            (StatusCode::OK, mp4_header()).into_response()
        }
        "GET" => match st.files.get(&path) {
            Some(bytes) => (StatusCode::OK, bytes.clone()).into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        "DELETE" => {
            let status = StatusCode::from_u16(st.delete_status).expect("status");
            if status.is_success() {
                st.files.remove(&path);
            }
            status.into_response()
        }
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

fn seen(media: &Media) -> Vec<(String, HeaderMap)> {
    std::mem::take(&mut media.state.lock().expect("media state").seen)
}

fn header(h: &HeaderMap, name: &str) -> String {
    h.get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

fn file_end(handle: u64, dir: &Path) -> Value {
    let request = json!({"artifacts_dir": dir.display().to_string()});
    take(bddkit_browser::bddkit_file_end(
        handle,
        c(&request.to_string()).as_ptr(),
    ))
}

fn session_deletes(stub: &Stub) -> usize {
    calls(stub)
        .iter()
        .filter(|c| c.starts_with("DELETE /session/s1") && !c.contains("cookie"))
        .count()
}

fn recording(stub: &Stub, video: &Value) -> u64 {
    init(stub, json!({"record": true, "video": video}))
}

#[test]
fn record_asks_the_grid_to_record_and_a_probe_does_not() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    let handle = recording(&stub, &json!({"from": "/nowhere/{session_id}.mp4"}));
    let open = calls(&stub)
        .into_iter()
        .find(|c| c.starts_with("POST /session "))
        .expect("a session was opened");
    assert!(open.contains("\"se:recordVideo\":true"), "{open}");
    drop_instance(handle);

    let probe = json!({"config": config_for(&stub, json!({
        "record": true, "video": {"from": "/nowhere/{session_id}.mp4"}}))["config"]});
    let r = take(bddkit_browser::bddkit_probe_config(
        c(&probe.to_string()).as_ptr(),
    ));
    assert_eq!(r["ok"], true, "{r}");
    let opens: Vec<String> = calls(&stub)
        .into_iter()
        .filter(|c| c.starts_with("POST /session "))
        .collect();
    assert_eq!(opens.len(), 2);
    assert!(
        !opens[1].contains("se:recordVideo"),
        "a probe must not make the Grid record: {}",
        opens[1]
    );
}

#[test]
fn a_user_capability_still_wins_over_the_recording_one() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    let handle = init(
        &stub,
        json!({"record": true, "video": {"from": "/n/{session_id}.mp4"},
               "capabilities": {"se:recordVideo": false}}),
    );
    let open = calls(&stub)
        .into_iter()
        .find(|c| c.starts_with("POST /session "))
        .expect("a session");
    assert!(open.contains("\"se:recordVideo\":false"), "{open}");
    drop_instance(handle);
}

#[test]
fn without_record_file_end_does_nothing_and_drop_still_closes_the_session() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    let handle = init(&stub, json!({}));
    let dir = artifacts();
    let r = file_end(handle, dir.path());
    assert_eq!(r["ok"], true);
    assert_eq!(r["diagnostics"], json!([]));
    assert_eq!(session_deletes(&stub), 0, "the session stays open");
    assert_eq!(drop_instance(handle)["ok"], true);
    assert_eq!(session_deletes(&stub), 1);
}

#[test]
fn copy_waits_for_the_file_streams_it_into_artifacts_and_deletes_the_source() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    let media = start_media(&[("/videos/s1.mp4", mp4(b"VIDEO-BYTES"))], 2, 204);
    let handle = recording(
        &stub,
        &json!({"from": format!("{}/videos/{{session_id}}.mp4", media.url), "wait_secs": 10}),
    );
    let dir = artifacts();
    let r = file_end(handle, dir.path());
    assert_eq!(r["ok"], true, "{r}");
    let d = &r["diagnostics"][0];
    assert_eq!(d["kind"], "video");
    assert_eq!(d["path"], "video.mp4");
    assert_eq!(d["media_type"], "video/mp4");
    assert!(d["started_at_unix_ms"].as_u64().is_some_and(|ms| ms > 0));
    assert!(d.get("url").is_none(), "exactly one of path and url");
    assert_eq!(
        std::fs::read(dir.path().join("video.mp4")).expect("copied"),
        mp4(b"VIDEO-BYTES")
    );
    let log = seen(&media);
    let methods: Vec<&str> = log.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(
        methods,
        [
            "GET /videos/s1.mp4",
            "GET /videos/s1.mp4",
            "GET /videos/s1.mp4",
            "DELETE /videos/s1.mp4"
        ],
        "polled until it appeared, then deleted"
    );
    assert!(
        log.iter().all(|(_, h)| h.get("authorization").is_none()),
        "anonymous access sends no credentials"
    );
    assert_eq!(session_deletes(&stub), 1, "the session was closed first");
    assert_eq!(drop_instance(handle)["ok"], true);
    assert_eq!(session_deletes(&stub), 1, "and is not closed twice");
}

#[test]
fn s3_credentials_sign_both_the_get_and_the_delete() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    let media = start_media(&[("/bucket/s1.mp4", mp4(b"V"))], 0, 204);
    let handle = recording(
        &stub,
        &json!({"from": format!("{}/bucket/{{session_id}}.mp4", media.url),
                "s3": {"access_key": "AKID", "secret_key": "SKEY", "region": "eu-west-1"}}),
    );
    let dir = artifacts();
    assert_eq!(file_end(handle, dir.path())["ok"], true);
    let log = seen(&media);
    assert_eq!(log.len(), 2, "{log:?}");
    for (line, h) in &log {
        let auth = header(h, "authorization");
        assert!(
            auth.starts_with("AWS4-HMAC-SHA256 Credential=AKID/")
                && auth.contains("/eu-west-1/s3/aws4_request")
                && auth.contains("SignedHeaders=host;x-amz-content-sha256;x-amz-date"),
            "{line}: {auth}"
        );
        assert_eq!(header(h, "x-amz-content-sha256"), "UNSIGNED-PAYLOAD");
        assert_eq!(header(h, "x-amz-date").len(), 16, "{line}");
        assert!(!auth.contains("SKEY"));
    }
    drop_instance(handle);
}

#[test]
fn custom_headers_go_with_the_get_and_the_delete() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    let media = start_media(&[("/v/s1.mp4", mp4(b"V"))], 0, 204);
    let handle = recording(
        &stub,
        &json!({"from": format!("{}/v/{{session_id}}.mp4", media.url),
                "headers": {"Authorization": "Bearer tok-1"}}),
    );
    let dir = artifacts();
    assert_eq!(file_end(handle, dir.path())["ok"], true);
    let log = seen(&media);
    assert_eq!(log.len(), 2);
    assert!(
        log.iter()
            .all(|(_, h)| header(h, "authorization") == "Bearer tok-1")
    );
    drop_instance(handle);
}

#[test]
fn a_refused_delete_is_a_warning_and_the_video_is_still_returned() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    let media = start_media(&[("/v/s1.mp4", mp4(b"V"))], 0, 405);
    let handle = recording(
        &stub,
        &json!({"from": format!("{}/v/{{session_id}}.mp4", media.url)}),
    );
    let dir = artifacts();
    let r = file_end(handle, dir.path());
    assert_eq!(r["ok"], false, "{r}");
    assert!(
        r["error"]
            .as_str()
            .is_some_and(|e| e.contains("deleting") && e.contains("405"))
    );
    assert_eq!(
        r["diagnostics"][0]["path"], "video.mp4",
        "the copy already succeeded"
    );
    assert!(dir.path().join("video.mp4").is_file());
    drop_instance(handle);
}

#[test]
fn a_file_that_never_appears_is_a_warning_naming_the_wait_and_hiding_the_query() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    let media = start_media(&[], 0, 204);
    let handle = recording(
        &stub,
        &json!({"from": format!("{}/v/{{session_id}}.mp4?token=SECRET-TOKEN", media.url),
                "wait_secs": 1}),
    );
    let dir = artifacts();
    let r = file_end(handle, dir.path());
    assert_eq!(r["ok"], false);
    let error = r["error"].as_str().expect("an error");
    assert!(
        error.contains("no video") && error.contains("after 1s"),
        "{error}"
    );
    assert!(error.contains("404"), "{error}");
    assert!(!error.contains("SECRET-TOKEN"), "{error}");
    assert_eq!(r["diagnostics"], json!([]));
    assert!(!dir.path().join("video.mp4").exists());
    drop_instance(handle);
}

#[test]
fn an_http_link_is_returned_at_once_and_nothing_is_fetched_or_deleted() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    let media = start_media(&[], 0, 204);
    let from = format!("{}/v/{{session_id}}.mp4", media.url);
    let handle = recording(&stub, &json!({"from": from, "mode": "link"}));
    let dir = artifacts();
    let r = file_end(handle, dir.path());
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(
        r["diagnostics"][0]["url"],
        format!("{}/v/s1.mp4", media.url)
    );
    assert!(r["diagnostics"][0].get("path").is_none());
    assert!(seen(&media).is_empty(), "a link is not fetched");
    assert_eq!(
        session_deletes(&stub),
        1,
        "the session is closed so the Grid finishes the file"
    );
    drop_instance(handle);
}

#[test]
fn an_s3_link_is_presigned_for_its_ttl() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    let media = start_media(&[], 0, 204);
    let handle = recording(
        &stub,
        &json!({"from": format!("{}/bucket/{{session_id}}.mp4", media.url), "mode": "link",
                "link_ttl": "1h", "s3": {"access_key": "AKID", "secret_key": "SKEY"}}),
    );
    let dir = artifacts();
    let r = file_end(handle, dir.path());
    let url = r["diagnostics"][0]["url"]
        .as_str()
        .expect("a url")
        .to_string();
    assert!(
        url.starts_with(&format!("{}/bucket/s1.mp4?", media.url)),
        "{url}"
    );
    for part in [
        "X-Amz-Algorithm=AWS4-HMAC-SHA256",
        "X-Amz-Credential=AKID%2F",
        "%2Fus-east-1%2Fs3%2Faws4_request",
        "X-Amz-Expires=3600",
        "X-Amz-SignedHeaders=host",
        "X-Amz-Signature=",
    ] {
        assert!(url.contains(part), "{part} missing from {url}");
    }
    assert!(!url.contains("SKEY"));
    assert!(seen(&media).is_empty());
    drop_instance(handle);
}

#[test]
fn a_local_copy_waits_for_the_growing_file_then_moves_it_and_its_session_directory() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    let assets = tempfile::tempdir().expect("assets");
    let session_dir = assets.path().join("s1");
    std::fs::create_dir(&session_dir).expect("dir");
    let file = session_dir.join("video.mp4");
    let writer = {
        let file = file.clone();
        std::thread::spawn(move || {
            // As ffmpeg does: a header while it records, the whole file when it stops.
            std::fs::write(&file, mp4_header()).expect("write");
            std::thread::sleep(std::time::Duration::from_millis(1500));
            std::fs::write(&file, mp4(b"aaabbbccc")).expect("write");
        })
    };
    let handle = recording(
        &stub,
        &json!({"from": format!("{}/{{session_id}}/video.mp4", assets.path().display()),
                "wait_secs": 20}),
    );
    let dir = artifacts();
    let r = file_end(handle, dir.path());
    writer.join().expect("writer");
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["diagnostics"][0]["path"], "video.mp4");
    assert_eq!(
        std::fs::read(dir.path().join("video.mp4")).expect("copied"),
        mp4(b"aaabbbccc"),
        "copied finished, not the header the recorder leaves while it records"
    );
    assert!(
        !file.exists() && !session_dir.exists(),
        "the source and its directory are gone"
    );
    assert!(assets.path().exists(), "the mount itself stays");
    drop_instance(handle);
}

#[test]
fn a_local_link_returns_the_absolute_path_and_keeps_the_source() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    let assets = tempfile::tempdir().expect("assets");
    let file = assets.path().join("s1.mp4");
    std::fs::write(&file, mp4(b"done")).expect("write");
    let handle = recording(
        &stub,
        &json!({"from": format!("{}/{{session_id}}.mp4", assets.path().display()),
                "mode": "link", "wait_secs": 20}),
    );
    let dir = artifacts();
    let r = file_end(handle, dir.path());
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["diagnostics"][0]["path"], file.display().to_string());
    assert!(file.is_file(), "a link keeps the source");
    drop_instance(handle);
}

#[test]
fn validate_config_registers_header_values_and_the_secret_key_as_secrets() {
    let _guard = serial();
    let request = json!({"group": "browser", "instance": "x", "options": {}, "config": {
        "browser": "chrome", "url": "http://grid:4444", "record": true,
        "video": {"from": "https://m/{session_id}", "headers": {"Authorization": "Bearer hdr-1"}}}});
    let r = take(bddkit_browser::bddkit_validate_config(
        c(&request.to_string()).as_ptr(),
    ));
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["secrets"], json!(["Bearer hdr-1"]));
    // A refusal carries them too, so the error text is masked.
    let mut bad = request.clone();
    bad["config"]["video"]["mode"] = json!("link");
    let r = take(bddkit_browser::bddkit_validate_config(
        c(&bad.to_string()).as_ptr(),
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["secrets"], json!(["Bearer hdr-1"]));
}

#[test]
fn file_end_for_an_unknown_handle_is_a_failed_envelope() {
    let _guard = serial();
    let dir = artifacts();
    let r = file_end(u64::MAX, dir.path());
    assert_eq!(r["ok"], false);
}

#[test]
fn file_end_without_an_artifacts_dir_copies_and_deletes_nothing() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    let assets = tempfile::tempdir().expect("assets");
    let file = assets.path().join("s1.mp4");
    std::fs::write(&file, mp4(b"v")).expect("write");
    let handle = recording(
        &stub,
        &json!({"from": format!("{}/{{session_id}}.mp4", assets.path().display()), "wait_secs": 0}),
    );
    let r = take(bddkit_browser::bddkit_file_end(handle, c("{}").as_ptr()));
    assert_eq!(r["ok"], false);
    assert!(file.is_file(), "the source is untouched");
    drop_instance(handle);
}

#[test]
fn a_header_only_answer_is_polled_again_and_the_source_is_deleted_only_once_finished() {
    let _guard = serial();
    let stub = start_stub(StubState::default());
    // The store answers 200 with the 28-byte header twice, as a recorder's
    // folder does while ffmpeg has not written the rest.
    let media = start_media_with(&[("/v/s1.mp4", mp4(b"FINAL"))], 0, 2, 204);
    let handle = recording(
        &stub,
        &json!({"from": format!("{}/v/{{session_id}}.mp4", media.url), "wait_secs": 10}),
    );
    let dir = artifacts();
    let r = file_end(handle, dir.path());
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(
        std::fs::read(dir.path().join("video.mp4")).expect("copied"),
        mp4(b"FINAL"),
        "the finished file, not the header"
    );
    let log = seen(&media);
    let deletes = log.iter().filter(|(l, _)| l.starts_with("DELETE")).count();
    let gets = log.iter().filter(|(l, _)| l.starts_with("GET")).count();
    assert_eq!((gets, deletes), (3, 1), "{log:?}");
    assert!(
        log.last().is_some_and(|(l, _)| l.starts_with("DELETE")),
        "the delete comes after the finished copy"
    );
    drop_instance(handle);
}
