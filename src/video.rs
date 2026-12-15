//! The session video of a Selenium Grid. `record: true` asks the Grid to
//! record each session (`se:recordVideo`); when the feature file ends,
//! `Recording::collect` waits for the file the Grid leaves in its store and
//! either copies it into the run's artifacts (`copy`, the source is deleted) or
//! hands the host a link to it (`link`). Every failure is a warning on the file.

use std::fs;
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};
use url::Url;

use crate::config::{optional_bool, optional_string};
use crate::reply::{Diagnostic, VideoSource};
use crate::sigv4::{self, Credentials};

/// How often the store is asked for a file that is not there yet.
const POLL: Duration = Duration::from_millis(500);
/// A local file counts as finished when its size has not changed for this long:
/// ffmpeg writes it gradually and an unfinished mp4 does not open.
const STABLE: Duration = Duration::from_secs(2);
const DEFAULT_WAIT_SECS: u64 = 60;
/// A longer wait is a mistake, and an absurd one overflows `Instant`.
const MAX_WAIT_SECS: u64 = 3600;
/// SigV4's own maximum.
const DEFAULT_LINK_TTL_SECS: u64 = 7 * 24 * 3600;
const FILE_NAME: &str = "video.mp4";
const SESSION_ID: &str = "{session_id}";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Copy,
    Link,
}

/// `record: true` and what the `video` block says about where the file is.
#[derive(Debug, Clone)]
pub struct VideoConfig {
    pub mode: Mode,
    /// A path or an `http(s)://` URL, with `{session_id}` in it.
    pub from: String,
    pub wait: Duration,
    pub link_ttl_secs: u64,
    pub s3: Option<Credentials>,
    pub headers: Vec<(String, String)>,
}

/// The `video` block as written, before `record` decides whether it is needed.
struct Block {
    mode: Mode,
    from: Option<String>,
    wait: Duration,
    link_ttl_secs: Option<u64>,
    s3: Option<Credentials>,
    headers: Vec<(String, String)>,
}

fn is_http(from: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        from.get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })
}

fn only_keys(v: &Map<String, Value>, allowed: &[&str], what: &str) -> Result<(), String> {
    match v.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(format!(
            "unknown key \"{k}\" in \"{what}\"; known keys are {}",
            allowed.join(", ")
        )),
        None => Ok(()),
    }
}

fn required_str(v: &Value, key: &str, what: &str) -> Result<String, String> {
    match optional_string(v, key)? {
        Some(s) if !s.is_empty() => Ok(s),
        _ => Err(format!("\"{what}\" requires a non-empty string \"{key}\"")),
    }
}

/// `7d`, `12h`, `30m`, `90s` or a bare number of seconds.
fn parse_ttl(v: &Value) -> Result<u64, String> {
    let bad = || {
        "\"link_ttl\" must be a duration such as 7d, 12h, 30m, 90s or a number of seconds, and not zero".to_string()
    };
    let secs = match v {
        Value::Number(n) => n.as_u64().ok_or_else(bad)?,
        Value::String(s) => {
            let s = s.trim();
            let (digits, unit) = match s.char_indices().last() {
                Some((i, c @ ('s' | 'm' | 'h' | 'd'))) => (s.get(..i).unwrap_or(""), Some(c)),
                _ => (s, None),
            };
            let n: u64 = digits.parse().map_err(|_| bad())?;
            n.checked_mul(match unit {
                Some('m') => 60,
                Some('h') => 3600,
                Some('d') => 86_400,
                _ => 1,
            })
            .ok_or_else(bad)?
        }
        _ => return Err(bad()),
    };
    if secs == 0 { Err(bad()) } else { Ok(secs) }
}

fn parse_s3(v: &Value) -> Result<Credentials, String> {
    let map = v
        .as_object()
        .ok_or("\"video.s3\" must be a mapping with access_key and secret_key")?;
    only_keys(map, &["access_key", "secret_key", "region"], "video.s3")?;
    Ok(Credentials {
        access_key: required_str(v, "access_key", "video.s3")?,
        secret_key: required_str(v, "secret_key", "video.s3")?,
        region: optional_string(v, "region")?.unwrap_or_else(|| "us-east-1".to_string()),
    })
}

fn parse_headers(v: &Value) -> Result<Vec<(String, String)>, String> {
    let map = v
        .as_object()
        .ok_or("\"video.headers\" must be a mapping of header names to strings")?;
    map.iter()
        .map(|(k, v)| match v {
            Value::String(s) => Ok((k.clone(), s.clone())),
            _ => Err(format!("\"video.headers\" value of {k:?} must be a string")),
        })
        .collect()
}

fn present<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    v.get(key).filter(|x| !x.is_null())
}

fn parse_block(v: &Value) -> Result<Block, String> {
    let map = v.as_object().ok_or("\"video\" must be a mapping")?;
    only_keys(
        map,
        &["mode", "from", "wait_secs", "link_ttl", "s3", "headers"],
        "video",
    )?;
    let mode = match optional_string(v, "mode")?.as_deref() {
        None | Some("copy") => Mode::Copy,
        Some("link") => Mode::Link,
        Some(other) => {
            return Err(format!(
                "\"video.mode\" must be copy or link, got {other:?}"
            ));
        }
    };
    let wait = match present(v, "wait_secs") {
        None => Duration::from_secs(DEFAULT_WAIT_SECS),
        Some(n) => match n.as_u64() {
            Some(secs) if secs <= MAX_WAIT_SECS => Duration::from_secs(secs),
            _ => {
                return Err(format!(
                    "\"video.wait_secs\" must be an integer from 0 to {MAX_WAIT_SECS}"
                ));
            }
        },
    };
    let link_ttl_secs = present(v, "link_ttl").map(parse_ttl).transpose()?;
    let s3 = present(v, "s3").map(parse_s3).transpose()?;
    let headers = present(v, "headers")
        .map(parse_headers)
        .transpose()?
        .unwrap_or_default();
    let from = optional_string(v, "from")?.filter(|f| !f.is_empty());
    if let Some(from) = &from
        && !is_http(from)
        && (s3.is_some() || !headers.is_empty())
    {
        return Err(
            "\"video.s3\" and \"video.headers\" are for an http(s) \"from\"; a local path needs neither"
                .to_string(),
        );
    }
    if s3.is_some() && !headers.is_empty() {
        return Err("\"video.s3\" and \"video.headers\" cannot be used together".to_string());
    }
    if mode == Mode::Link && !headers.is_empty() {
        return Err(
            "\"video.headers\" cannot be used with mode link: the browser's video player sends none"
                .to_string(),
        );
    }
    if link_ttl_secs.is_some() && !(mode == Mode::Link && s3.is_some()) {
        return Err("\"video.link_ttl\" applies only to mode link with \"video.s3\"".to_string());
    }
    Ok(Block {
        mode,
        from,
        wait,
        link_ttl_secs,
        s3,
        headers,
    })
}

/// The `record` and `video` keys of an instance body. `Some` only when
/// `record` is true. A `video` block is checked whenever it is present, so a
/// typo does not wait for the day the recording is switched on.
pub fn parse(config: &Value, managed: bool) -> Result<Option<VideoConfig>, String> {
    let record = optional_bool(config, "record", false)?;
    let block = present(config, "video").map(parse_block).transpose()?;
    if !record {
        return Ok(None);
    }
    if managed {
        return Err(
            "\"record\" needs a Selenium Grid: set \"url\"; managed mode has nothing to record the session"
                .to_string(),
        );
    }
    let block = block.ok_or("\"record\" is true, so \"video\" with a \"from\" is required")?;
    let from = block
        .from
        .ok_or("\"record\" is true, so \"video.from\" is required")?;
    if !from.contains(SESSION_ID) {
        return Err(format!(
            "\"video.from\" must contain {SESSION_ID}: the Grid names the file after the session"
        ));
    }
    if is_http(&from) {
        let probe = from.replace(SESSION_ID, "x");
        let Some(url) = Url::parse(&probe).ok().filter(|u| u.host_str().is_some()) else {
            return Err("\"video.from\" is not an absolute http(s) URL".to_string());
        };
        // A password in the URL would travel in the `url` of a link, unmasked.
        if !url.username().is_empty() || url.password().is_some() {
            return Err(
                "\"video.from\" must not carry credentials; use \"video.s3\" or \"video.headers\""
                    .to_string(),
            );
        }
    }
    Ok(Some(VideoConfig {
        mode: block.mode,
        from,
        wait: block.wait,
        link_ttl_secs: block.link_ttl_secs.unwrap_or(DEFAULT_LINK_TTL_SECS),
        s3: block.s3,
        headers: block.headers,
    }))
}

/// Values the host must never print: header values and the S3 secret key.
/// The access key is not one: it is part of a presigned URL, and masking it
/// would break the link.
pub fn secrets(config: &Value) -> Vec<String> {
    let Some(video) = present(config, "video") else {
        return Vec::new();
    };
    let mut out: Vec<String> = present(video, "headers")
        .and_then(Value::as_object)
        .map(|m| {
            m.values()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    out.extend(
        present(video, "s3")
            .and_then(|s3| s3.get("secret_key"))
            .and_then(Value::as_str)
            .map(str::to_string),
    );
    out.retain(|s| !s.is_empty());
    out
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0))
}

/// What `bddkit_file_end` answers: a warning, a video, or both.
#[derive(Default)]
pub struct Outcome {
    pub error: Option<String>,
    pub diagnostics: Vec<Diagnostic>,
}

impl Outcome {
    fn failed(error: String) -> Self {
        Self {
            error: Some(error),
            diagnostics: Vec::new(),
        }
    }
}

/// A source URL as it may be shown: no query, no credentials.
fn shown(url: &Url) -> String {
    let mut url = url.clone();
    url.set_query(None);
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.to_string()
}

/// Whether the file is an mp4 with its `moov` box. ffmpeg writes that box last,
/// when the recording stops: a recording in progress is a `ftyp` header (28
/// bytes) that stays that size, or `ftyp` and `mdat` without `moov`, and
/// neither plays. Looking for it is what tells a finished file from a partial
/// one, which a size that has not changed does not (ffmpeg buffers its output).
fn has_moov(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let Ok(len) = file.metadata().map(|m| m.len()) else {
        return false;
    };
    let mut at = 0u64;
    while at + 8 <= len {
        let mut head = [0u8; 8];
        if file.seek(SeekFrom::Start(at)).is_err() || file.read_exact(&mut head).is_err() {
            return false;
        }
        let kind = &head[4..];
        let size = match u32::from_be_bytes([head[0], head[1], head[2], head[3]]) {
            0 => len - at,
            1 => {
                let mut wide = [0u8; 8];
                if file.read_exact(&mut wide).is_err() {
                    return false;
                }
                u64::from_be_bytes(wide)
            }
            n => u64::from(n),
        };
        if size < 8 || at + size > len {
            // Not a box, or one that is still being written.
            return false;
        }
        if kind == b"moov" {
            return true;
        }
        at += size;
    }
    false
}

/// The file is a finished mp4 and its size has not changed for `stable_for`.
fn wait_local(
    path: &Path,
    wait: Duration,
    stable_for: Duration,
    poll: Duration,
) -> Result<(), String> {
    // The wait is for the file to appear; the stability check gets its own time on top.
    let deadline = Instant::now() + wait + stable_for;
    let mut seen: Option<(u64, Instant)> = None;
    loop {
        let now = Instant::now();
        let len = fs::metadata(path)
            .ok()
            .filter(|m| m.is_file() && m.len() > 0 && has_moov(path))
            .map(|m| m.len());
        seen = match (len, seen) {
            (Some(len), Some((was, since))) if len == was => {
                if now.duration_since(since) >= stable_for {
                    return Ok(());
                }
                Some((was, since))
            }
            (Some(len), _) => Some((len, now)),
            (None, _) => None,
        };
        if now >= deadline {
            return Err(format!(
                "no finished video at {} after {}s",
                path.display(),
                wait.as_secs()
            ));
        }
        sleep(poll);
    }
}

/// Deletes the file and, when its directory is named after the session, the
/// directory if it is empty. A directory with any other name is never touched:
/// with `from: /mnt/assets/{session_id}.mp4` it is the mount itself.
fn remove_local(path: &Path, session_id: &str) -> Result<(), String> {
    fs::remove_file(path).map_err(|e| format!("deleting {}: {e}", path.display()))?;
    if let Some(dir) = path.parent()
        && dir.file_name().is_some_and(|n| n == session_id)
    {
        // Not empty is fine: the Grid may keep other files for the session.
        let _ = fs::remove_dir(dir);
    }
    Ok(())
}

type Response = ureq::http::Response<ureq::Body>;

/// One finished session's video, as `file_end` needs it.
pub struct Recording {
    pub config: VideoConfig,
    pub session_id: String,
    pub started_at_unix_ms: u64,
}

impl Recording {
    pub fn collect(&self, artifacts_dir: &Path) -> Outcome {
        // The id comes from the Grid and goes into a path that is deleted and a URL.
        if self.session_id.is_empty()
            || !self
                .session_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Outcome::failed(
                "the Grid returned a session id with unexpected characters; the video was left alone"
                    .to_string(),
            );
        }
        let source = self.config.from.replace(SESSION_ID, &self.session_id);
        match (is_http(&source), self.config.mode) {
            (true, Mode::Copy) => self.copy_http(&source, artifacts_dir),
            (true, Mode::Link) => self.link_http(&source),
            (false, Mode::Copy) => self.copy_local(Path::new(&source), artifacts_dir),
            (false, Mode::Link) => self.link_local(Path::new(&source)),
        }
    }

    fn found(&self, source: VideoSource, warning: Option<String>) -> Outcome {
        Outcome {
            error: warning,
            diagnostics: vec![Diagnostic::video(source, self.started_at_unix_ms)],
        }
    }

    fn copy_local(&self, source: &Path, artifacts_dir: &Path) -> Outcome {
        if let Err(e) = wait_local(source, self.config.wait, STABLE, POLL) {
            return Outcome::failed(e);
        }
        let copied = fs::create_dir_all(artifacts_dir)
            .and_then(|()| fs::copy(source, artifacts_dir.join(FILE_NAME)));
        if let Err(e) = copied {
            return Outcome::failed(format!("copying {}: {e}", source.display()));
        }
        let warning = remove_local(source, &self.session_id).err();
        self.found(VideoSource::Path(FILE_NAME.to_string()), warning)
    }

    fn link_local(&self, source: &Path) -> Outcome {
        if let Err(e) = wait_local(source, self.config.wait, STABLE, POLL) {
            return Outcome::failed(e);
        }
        match std::path::absolute(source) {
            Ok(path) => self.found(VideoSource::Path(path.display().to_string()), None),
            Err(e) => Outcome::failed(format!("resolving {}: {e}", source.display())),
        }
    }

    fn link_http(&self, source: &str) -> Outcome {
        let link = match (&self.config.s3, Url::parse(source)) {
            (Some(s3), Ok(url)) => sigv4::presign(s3, &url, self.config.link_ttl_secs).to_string(),
            _ => source.to_string(),
        };
        self.found(VideoSource::Url(link), None)
    }

    fn copy_http(&self, source: &str, artifacts_dir: &Path) -> Outcome {
        let Ok(url) = Url::parse(source) else {
            return Outcome::failed("\"video.from\" is not a valid URL".to_string());
        };
        let agent = http_agent(self.config.wait);
        let dest = artifacts_dir.join(FILE_NAME);
        if let Err(e) = fs::create_dir_all(artifacts_dir) {
            return Outcome::failed(format!("creating {}: {e}", artifacts_dir.display()));
        }
        let deadline = Instant::now() + self.config.wait;
        let mut last;
        loop {
            // Anything but 200 is "not yet": S3 answers 403, not 404, for a
            // missing key when the credentials cannot list the bucket.
            last = match self.request(&agent, "GET", &url) {
                Ok(resp) if resp.status().as_u16() == 200 => match stream_to(resp, &dest) {
                    Ok(()) if has_moov(&dest) => break,
                    Ok(()) => "the video is not finished yet".to_string(),
                    Err(e) => e,
                },
                Ok(resp) => format!("status {}", resp.status().as_u16()),
                Err(e) => e,
            };
            if Instant::now() >= deadline {
                let _ = fs::remove_file(&dest);
                return Outcome::failed(format!(
                    "no video at {} after {}s (last answer: {last})",
                    shown(&url),
                    self.config.wait.as_secs()
                ));
            }
            sleep(POLL);
        }
        let warning = match self.request(&agent, "DELETE", &url) {
            Ok(resp) if resp.status().is_success() => None,
            Ok(resp) => Some(format!(
                "deleting {}: status {}",
                shown(&url),
                resp.status().as_u16()
            )),
            Err(e) => Some(format!("deleting {}: {e}", shown(&url))),
        };
        self.found(VideoSource::Path(FILE_NAME.to_string()), warning)
    }

    fn request(&self, agent: &ureq::Agent, method: &str, url: &Url) -> Result<Response, String> {
        let auth = match &self.config.s3 {
            Some(s3) => sigv4::sign(s3, method, url),
            None => self.config.headers.clone(),
        };
        let mut request = ureq::http::Request::builder()
            .method(method)
            .uri(url.as_str());
        for (name, value) in auth {
            request = request.header(name, value);
        }
        let request = request.body(()).map_err(|e| e.to_string())?;
        agent.run(request).map_err(|e| e.to_string())
    }
}

/// A video is far larger than the limit `read_to_vec` applies, so the body goes
/// to the file as a stream.
fn stream_to(response: Response, dest: &Path) -> Result<(), String> {
    let copied = fs::File::create(dest)
        .and_then(|mut file| std::io::copy(&mut response.into_body().into_reader(), &mut file));
    copied.map(|_| ()).map_err(|e| {
        let _ = fs::remove_file(dest);
        format!("reading the video: {e}")
    })
}

/// `wait` bounds how long one answer may take; the long global timeout is for
/// streaming the body. No redirects: a store has no reason to send one, and
/// custom headers must not follow it to another host.
fn http_agent(wait: Duration) -> ureq::Agent {
    let answer = wait.clamp(Duration::from_secs(5), Duration::from_secs(30));
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_connect(Some(answer))
        .timeout_recv_response(Some(answer))
        .timeout_global(Some(Duration::from_mins(10)))
        .build()
        .new_agent()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config(extra: &Value) -> Value {
        let mut base = json!({"browser": "chrome", "url": "http://grid:4444", "record": true});
        if let (Some(b), Some(e)) = (base.as_object_mut(), extra.as_object()) {
            b.extend(e.clone());
        }
        base
    }

    fn refused(extra: &Value, needle: &str) {
        let error = parse(&config(extra), false).expect_err("refused");
        assert!(error.contains(needle), "{error:?} should name {needle:?}");
    }

    #[test]
    fn record_false_needs_nothing_and_true_needs_a_from_with_the_session_id() {
        assert!(
            parse(&json!({"url": "http://g:4444"}), false)
                .unwrap()
                .is_none()
        );
        assert!(parse(&json!({"record": false}), false).unwrap().is_none());
        refused(&json!({}), "video");
        refused(&json!({"video": {}}), "video.from");
        refused(&json!({"video": {"from": "/mnt/v.mp4"}}), "{session_id}");
    }

    #[test]
    fn record_in_managed_mode_is_refused() {
        let body = json!({"record": true, "video": {"from": "/m/{session_id}.mp4"}});
        let error = parse(&body, true).expect_err("refused");
        assert!(error.contains("Selenium Grid"), "{error}");
    }

    #[test]
    fn the_combinations_the_issue_forbids_are_refused() {
        let s3 = json!({"access_key": "a", "secret_key": "s"});
        refused(
            &json!({"video": {"from": "/m/{session_id}.mp4", "s3": s3}}),
            "http(s)",
        );
        refused(
            &json!({"video": {"from": "/m/{session_id}.mp4", "headers": {"A": "b"}}}),
            "http(s)",
        );
        refused(
            &json!({"video": {"from": "https://m/{session_id}", "s3": s3, "headers": {"A": "b"}}}),
            "together",
        );
        refused(
            &json!({"video": {"from": "https://m/{session_id}", "mode": "link", "headers": {"A": "b"}}}),
            "mode link",
        );
        refused(
            &json!({"video": {"from": "https://m/{session_id}", "link_ttl": "1h"}}),
            "link_ttl",
        );
        refused(
            &json!({"video": {"from": "https://m/{session_id}", "mode": "link", "link_ttl": "1h"}}),
            "link_ttl",
        );
        refused(
            &json!({"video": {"from": "https://m/{session_id}", "mode": "tape"}}),
            "tape",
        );
        refused(
            &json!({"video": {"from": "https://m/{session_id}", "bogus": 1}}),
            "bogus",
        );
        refused(
            &json!({"video": {"from": "https://m/{session_id}", "s3": {"access_key": "a"}}}),
            "secret_key",
        );
    }

    #[test]
    fn a_video_block_is_checked_even_when_record_is_false() {
        let body = json!({"record": false, "video": {"mode": "tape"}});
        assert!(parse(&body, false).is_err());
    }

    #[test]
    fn defaults_and_a_full_s3_link_parse() {
        let c = parse(
            &config(&json!({"video": {"from": "/m/{session_id}/video.mp4"}})),
            false,
        )
        .unwrap()
        .expect("recording");
        assert_eq!(c.mode, Mode::Copy);
        assert_eq!(c.wait, Duration::from_mins(1));
        assert_eq!(c.link_ttl_secs, 604_800);
        let c = parse(
            &config(&json!({"video": {
                "from": "https://minio/videos/{session_id}.mp4", "mode": "link",
                "link_ttl": "12h", "wait_secs": 5,
                "s3": {"access_key": "a", "secret_key": "s", "region": "eu-west-1"}}})),
            false,
        )
        .unwrap()
        .expect("recording");
        assert_eq!(
            (c.mode, c.link_ttl_secs, c.wait),
            (Mode::Link, 43_200, Duration::from_secs(5))
        );
        assert_eq!(c.s3.expect("s3").region, "eu-west-1");
    }

    #[test]
    fn a_ttl_takes_units_or_seconds_and_refuses_the_rest() {
        assert_eq!(parse_ttl(&json!("7d")).unwrap(), 604_800);
        assert_eq!(parse_ttl(&json!("30m")).unwrap(), 1800);
        assert_eq!(parse_ttl(&json!("90s")).unwrap(), 90);
        assert_eq!(parse_ttl(&json!("90")).unwrap(), 90);
        assert_eq!(parse_ttl(&json!(3600)).unwrap(), 3600);
        for bad in [
            json!("0"),
            json!("d"),
            json!("1w"),
            json!(-1),
            json!(true),
            json!(""),
        ] {
            assert!(parse_ttl(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn header_values_and_the_secret_key_are_secrets_the_access_key_is_not() {
        let body = json!({"video": {"headers": {"Authorization": "Bearer t0k", "X": "y"}}});
        let mut found = secrets(&body);
        found.sort();
        assert_eq!(found, ["Bearer t0k", "y"]);
        let body = json!({"video": {"s3": {"access_key": "AK", "secret_key": "SK"}}});
        assert_eq!(secrets(&body), ["SK"]);
        assert!(secrets(&json!({})).is_empty());
    }

    #[test]
    fn a_shown_source_has_no_query_and_no_credentials() {
        let url = Url::parse("https://user:pw@minio/videos/a.mp4?token=SECRET&X-Amz-Signature=z")
            .unwrap();
        let text = shown(&url);
        assert_eq!(text, "https://minio/videos/a.mp4");
    }

    fn boxed(kind: [u8; 4], payload: &[u8]) -> Vec<u8> {
        let size = u32::try_from(payload.len() + 8).unwrap();
        [&size.to_be_bytes()[..], &kind, payload].concat()
    }

    /// What ffmpeg leaves while it records: the 28-byte header, nothing more.
    fn recording() -> Vec<u8> {
        boxed(*b"ftyp", b"isom\0\0\x02\0isomiso2mp41")
    }

    fn finished() -> Vec<u8> {
        [
            recording(),
            boxed(*b"mdat", b"frames"),
            boxed(*b"moov", b"index"),
        ]
        .concat()
    }

    #[test]
    fn only_an_mp4_with_its_moov_box_counts_as_finished() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v.mp4");
        assert_eq!(
            recording().len(),
            28,
            "the header the Grid's recorder leaves"
        );
        let cases: Vec<(&str, Vec<u8>, bool)> = vec![
            ("header only", recording(), false),
            (
                "header and frames",
                [recording(), boxed(*b"mdat", b"frames")].concat(),
                false,
            ),
            ("finished", finished(), true),
            (
                "moov first, as a fragmented mp4 starts",
                [recording(), boxed(*b"moov", b"i")].concat(),
                true,
            ),
            (
                "a moov cut short",
                finished()[..finished().len() - 2].to_vec(),
                false,
            ),
            ("not an mp4", b"hello world, not a box".to_vec(), false),
            ("empty", Vec::new(), false),
        ];
        for (what, bytes, want) in cases {
            fs::write(&path, bytes).unwrap();
            assert_eq!(has_moov(&path), want, "{what}");
        }
        // A 64-bit size (`1`, then the real length after the type) before the moov.
        let mut wide = vec![0, 0, 0, 1];
        wide.extend(b"mdat");
        wide.extend(24u64.to_be_bytes());
        wide.extend([0u8; 8]);
        fs::write(&path, [recording(), wide, boxed(*b"moov", b"i")].concat()).unwrap();
        assert!(has_moov(&path), "a box with a 64-bit size");
        assert!(!has_moov(&dir.path().join("missing.mp4")));
    }

    #[test]
    fn a_growing_file_is_not_ready_until_its_size_settles() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v.mp4");
        let writer = {
            let path = path.clone();
            std::thread::spawn(move || {
                // ffmpeg: a header for a while, then the whole file at once.
                fs::write(&path, recording()).unwrap();
                sleep(Duration::from_millis(500));
                fs::write(&path, finished()).unwrap();
            })
        };
        let started = Instant::now();
        wait_local(
            &path,
            Duration::from_secs(5),
            Duration::from_millis(300),
            Duration::from_millis(20),
        )
        .expect("settles");
        writer.join().unwrap();
        assert!(
            started.elapsed() >= Duration::from_millis(800),
            "ready only after the file was finished plus the stable window: {:?}",
            started.elapsed()
        );
        assert_eq!(fs::read(&path).unwrap(), finished());
    }

    #[test]
    fn a_finished_file_is_collected_even_with_no_wait() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v.mp4");
        fs::write(&path, finished()).unwrap();
        wait_local(
            &path,
            Duration::ZERO,
            Duration::from_millis(200),
            Duration::from_millis(20),
        )
        .expect("the stability window is not part of the wait");
    }

    #[test]
    fn a_wait_beyond_the_cap_and_credentials_in_the_url_are_refused() {
        refused(
            &json!({"video": {"from": "/m/{session_id}.mp4", "wait_secs": 3601}}),
            "wait_secs",
        );
        refused(
            &json!({"video": {"from": "/m/{session_id}.mp4", "wait_secs": u64::MAX}}),
            "wait_secs",
        );
        refused(
            &json!({"video": {"from": "https://user:pw@m/{session_id}.mp4"}}),
            "credentials",
        );
        assert!(is_http("HTTPS://m/x") && is_http("http://m/x") && !is_http("/m/x"));
    }

    #[test]
    fn an_unexpected_session_id_leaves_the_video_alone() {
        let dir = tempfile::tempdir().unwrap();
        let victim = dir.path().join("keep.mp4");
        fs::write(&victim, b"v").unwrap();
        let recording = Recording {
            config: parse(
                &config(
                    &json!({"video": {"from": format!("{}/{{session_id}}", dir.path().display())}}),
                ),
                false,
            )
            .unwrap()
            .expect("recording"),
            session_id: "../keep.mp4".to_string(),
            started_at_unix_ms: 1,
        };
        let outcome = recording.collect(dir.path());
        assert!(outcome.error.is_some() && outcome.diagnostics.is_empty());
        assert!(victim.is_file());
    }

    #[test]
    fn a_missing_or_empty_file_runs_out_the_wait() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v.mp4");
        let error = wait_local(
            &path,
            Duration::from_millis(100),
            Duration::ZERO,
            Duration::from_millis(20),
        )
        .expect_err("never appears");
        assert!(error.contains("no finished video"), "{error}");
        fs::write(&path, recording()).unwrap();
        assert!(
            wait_local(
                &path,
                Duration::from_millis(100),
                Duration::ZERO,
                Duration::from_millis(20)
            )
            .is_err(),
            "a header with no moov is a recording in progress"
        );
        fs::write(&path, b"").unwrap();
        assert!(
            wait_local(
                &path,
                Duration::from_millis(100),
                Duration::ZERO,
                Duration::from_millis(20)
            )
            .is_err()
        );
    }

    #[test]
    fn only_a_directory_named_after_the_session_is_removed() {
        let root = tempfile::tempdir().unwrap();
        let session_dir = root.path().join("sess1");
        fs::create_dir(&session_dir).unwrap();
        let file = session_dir.join("video.mp4");
        fs::write(&file, b"v").unwrap();
        remove_local(&file, "sess1").unwrap();
        assert!(
            !session_dir.exists(),
            "the session directory goes with its file"
        );
        // `from: <root>/{session_id}.mp4`: the parent is the mount, not the session's.
        let flat = root.path().join("sess2.mp4");
        fs::write(&flat, b"v").unwrap();
        remove_local(&flat, "sess2").unwrap();
        assert!(
            root.path().exists(),
            "a directory with another name is never removed"
        );
        // A session directory that still holds other files stays.
        let busy = root.path().join("sess3");
        fs::create_dir(&busy).unwrap();
        fs::write(busy.join("video.mp4"), b"v").unwrap();
        fs::write(busy.join("log.txt"), b"l").unwrap();
        remove_local(&busy.join("video.mp4"), "sess3").unwrap();
        assert!(busy.join("log.txt").exists());
    }
}
