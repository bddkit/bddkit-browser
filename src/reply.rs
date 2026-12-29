//! Every reply the plugin sends is built here, so the shape the host parses
//! has one author.

use serde_json::{Value, json};

/// The per-dispatch context the host hands over with every step.
#[derive(Clone)]
pub struct Ctx {
    pub artifacts_dir: String,
    pub workspace_dir: String,
    pub debug: bool,
    /// The run keeps this step's evidence.
    pub evidence: bool,
    /// The host turns a failure context diagnostic marked `evidence` into an
    /// `evidence` event.
    pub context_evidence: bool,
}

/// One piece of evidence in a failure dump. `kind` is what the host renders
/// in the `--- <title> (<kind>) ---` header; `text`, `json`, `http` and
/// `image` are the conventional values.
#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub title: String,
    pub kind: &'static str,
    pub content: Option<String>,
    pub path: Option<String>,
    /// ABI 6, read only from a `bddkit_scenario_end` / `bddkit_file_end` reply:
    /// a link to a file kept elsewhere, instead of a `path`.
    pub url: Option<String>,
    pub media_type: Option<&'static str>,
    /// When the recording began, by this machine's clock.
    pub started_at_unix_ms: Option<u64>,
    /// `false`: evidence only, kept out of the console dump.
    pub in_dump: Option<bool>,
    /// Read only from a `bddkit_failure_context` reply: record it as evidence
    /// of the failed step too. A host that does not know the key ignores it.
    pub evidence: bool,
}

impl Diagnostic {
    fn new(title: impl Into<String>, kind: &'static str) -> Self {
        Self {
            title: title.into(),
            kind,
            content: None,
            path: None,
            url: None,
            media_type: None,
            started_at_unix_ms: None,
            in_dump: None,
            evidence: false,
        }
    }

    /// An on-page note shown by a step: `content` is JSON text with the note's
    /// `text` and `seconds`. Evidence only, so a failure dump never repeats it.
    pub fn note(content: String) -> Self {
        Self {
            content: Some(content),
            in_dump: Some(false),
            ..Self::new("Note", "note")
        }
    }

    pub fn text(title: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            content: Some(content.into()),
            ..Self::new(title, "text")
        }
    }

    pub fn http(title: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            content: Some(content.into()),
            ..Self::new(title, "http")
        }
    }

    pub fn json(title: impl Into<String>, value: &Value) -> Self {
        let rendered = serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string());
        Self {
            content: Some(rendered),
            ..Self::new(title, "json")
        }
    }

    pub fn image(title: impl Into<String>, path: impl Into<String>) -> Self {
        Self::file(title, "image", path)
    }

    /// A file the plugin wrote: the host prints the path, the reader opens it.
    pub fn file(title: impl Into<String>, kind: &'static str, path: impl Into<String>) -> Self {
        Self {
            path: Some(path.into()),
            ..Self::new(title, kind)
        }
    }

    /// A recording that the host copies in (`path`) or links to (`url`).
    pub fn video(source: VideoSource, started_at_unix_ms: u64) -> Self {
        let mut d = Self::new("Video", "video");
        match source {
            VideoSource::Path(p) => d.path = Some(p),
            VideoSource::Url(u) => d.url = Some(u),
        }
        d.media_type = Some("video/mp4");
        d.started_at_unix_ms = Some(started_at_unix_ms);
        d
    }

    /// Absent keys are left out: a hook diagnostic names exactly one of `path`
    /// and `url`, and the host refuses one that carries both or neither.
    fn to_json(&self) -> Value {
        let mut v = json!({"title": self.title, "kind": self.kind});
        for (key, value) in [
            ("content", self.content.clone()),
            ("path", self.path.clone()),
            ("url", self.url.clone()),
            ("media_type", self.media_type.map(str::to_string)),
        ] {
            if let Some(value) = value {
                v[key] = Value::String(value);
            }
        }
        if let Some(ms) = self.started_at_unix_ms {
            v["started_at_unix_ms"] = json!(ms);
        }
        if let Some(in_dump) = self.in_dump {
            v["in_dump"] = json!(in_dump);
        }
        if self.evidence {
            v["evidence"] = json!(true);
        }
        v
    }
}

pub enum VideoSource {
    Path(String),
    Url(String),
}

fn diagnostics_json(diagnostics: &[Diagnostic]) -> Value {
    Value::Array(diagnostics.iter().map(Diagnostic::to_json).collect())
}

/// The envelope shared by validate / init / drop / reset / probe.
pub fn ok() -> String {
    r#"{"ok":true}"#.to_string()
}

pub fn err(error: impl Into<String>) -> String {
    json!({"ok": false, "error": error.into()}).to_string()
}

/// The reply of `bddkit_failure_context`.
pub fn context(diagnostics: &[Diagnostic]) -> String {
    json!({"diagnostics": diagnostics_json(diagnostics)}).to_string()
}

/// The reply of `bddkit_file_end`: diagnostics ride on `ok: true` and on
/// `ok: false` alike, because a recording can be copied and its source still
/// fail to delete.
pub fn hook(error: Option<&str>, diagnostics: &[Diagnostic]) -> String {
    let mut v = json!({"ok": error.is_none(), "diagnostics": diagnostics_json(diagnostics)});
    if let Some(error) = error {
        v["error"] = json!(error);
    }
    v.to_string()
}

/// The reply of `bddkit_validate_config`: `secrets` are values the host must
/// never print, registered whether the config is accepted or refused.
pub fn with_secrets(result: Result<(), String>, secrets: &[String]) -> String {
    let mut v = match result {
        Ok(()) => json!({"ok": true}),
        Err(error) => json!({"ok": false, "error": error}),
    };
    if !secrets.is_empty() {
        v["secrets"] = json!(secrets);
    }
    v.to_string()
}

pub fn passed() -> String {
    r#"{"status":"passed"}"#.to_string()
}

/// A passed step that hands back evidence; the host drops it unless the run
/// keeps evidence for the step.
pub fn passed_with_diagnostics(diagnostics: &[Diagnostic]) -> String {
    json!({"status": "passed", "diagnostics": diagnostics_json(diagnostics)}).to_string()
}

pub fn passed_with(vars: &Value) -> String {
    json!({"status": "passed", "vars": vars}).to_string()
}

/// One fresh observation says the condition is not met yet. Only an
/// assertion may answer this; without an armed eventual assertion the host
/// treats it as a failure, so the message says what was observed.
pub fn not_yet(error: &str, diagnostics: &[Diagnostic]) -> String {
    json!({"status": "not_yet", "error": error, "diagnostics": diagnostics_json(diagnostics)})
        .to_string()
}

/// The observation itself failed; retrying cannot help.
pub fn fatal(error: &str, diagnostics: &[Diagnostic]) -> String {
    json!({"status": "fatal", "error": error, "diagnostics": diagnostics_json(diagnostics)})
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_passed_reply_carries_vars_and_nothing_else() {
        let v: Value =
            serde_json::from_str(&passed_with(&json!({"orderId": "ord-1"}))).expect("JSON");
        assert_eq!(v["status"], "passed");
        assert_eq!(v["vars"]["orderId"], "ord-1");
        assert!(v.get("diagnostics").is_none());
    }

    #[test]
    fn a_failure_renders_every_diagnostic_kind() {
        let diagnostics = [
            Diagnostic::text("Page", "http://x\nTitle"),
            Diagnostic::image("Screenshot", "/tmp/a/screenshot.png"),
            Diagnostic::json("Console", &json!([{"level": "error"}])),
        ];
        let v: Value = serde_json::from_str(&fatal("boom", &diagnostics)).expect("JSON");
        assert_eq!(v["status"], "fatal");
        assert_eq!(v["error"], "boom");
        assert_eq!(v["diagnostics"][0]["kind"], "text");
        assert_eq!(v["diagnostics"][1]["kind"], "image");
        assert_eq!(v["diagnostics"][1]["path"], "/tmp/a/screenshot.png");
        assert!(v["diagnostics"][1].get("content").is_none());
        assert_eq!(v["diagnostics"][2]["kind"], "json");
        assert!(
            v["diagnostics"][2]["content"]
                .as_str()
                .expect("content")
                .contains("\"level\"")
        );
    }

    #[test]
    fn a_hook_reply_carries_diagnostics_on_a_failure_too() {
        let video = Diagnostic::video(VideoSource::Url("https://s3.local/v.mp4".into()), 42);
        let v: Value = serde_json::from_str(&hook(Some("delete failed"), &[video])).expect("JSON");
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"], "delete failed");
        let d = &v["diagnostics"][0];
        assert_eq!(d["kind"], "video");
        assert_eq!(d["url"], "https://s3.local/v.mp4");
        assert_eq!(d["started_at_unix_ms"], 42);
        assert!(d.get("path").is_none(), "exactly one of path and url");
        let ok: Value = serde_json::from_str(&hook(None, &[])).expect("JSON");
        assert_eq!(ok["ok"], true);
        assert!(ok.get("error").is_none());
    }

    #[test]
    fn secrets_ride_on_both_outcomes_of_a_validation() {
        let secrets = ["tok".to_string()];
        let accepted: Value = serde_json::from_str(&with_secrets(Ok(()), &secrets)).expect("JSON");
        assert_eq!(accepted["secrets"], json!(["tok"]));
        let bad: Value =
            serde_json::from_str(&with_secrets(Err("no".into()), &secrets)).expect("JSON");
        assert_eq!(
            (bad["ok"].clone(), bad["secrets"].clone()),
            (json!(false), json!(["tok"]))
        );
        assert_eq!(with_secrets(Ok(()), &[]), ok());
    }

    #[test]
    fn not_yet_and_envelopes_have_the_documented_shape() {
        let v: Value = serde_json::from_str(&not_yet("still loading", &[])).expect("JSON");
        assert_eq!(v["status"], "not_yet");
        assert_eq!(v["diagnostics"], json!([]));
        assert_eq!(ok(), r#"{"ok":true}"#);
        let e: Value = serde_json::from_str(&err("bad")).expect("JSON");
        assert_eq!(e["ok"], false);
        assert_eq!(e["error"], "bad");
    }
}
