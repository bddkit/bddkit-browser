//! On-page notes: a text drawn over the page so a recorded video explains
//! what happens off screen.
//!
//! The note is one element in a closed shadow root, `pointer-events: none`
//! and topmost. It lives in the page, so a navigation removes it and the
//! reset between scenarios (`about:blank`) does too. Only the script below
//! touches the page, and it takes everything as arguments, never spliced
//! into its text, so a note cannot inject markup or script.

use serde_json::{Value, json};

use crate::reply::Diagnostic;
use crate::steps::Step;

/// Indices continue after `steps::STEPS`; the dispatch maps them back.
pub const STEPS: &[Step] = &[
    Step {
        pattern: "I show a note:",
        kind: "action",
        negative: false,
        description: "draws the doc string as a note over the page until the next note, `I hide the note`, a navigation or the end of the scenario",
    },
    Step {
        pattern: "I show a note at {x:uint},{y:uint}:",
        kind: "action",
        negative: false,
        description: "the same, with the note's top left corner at x,y pixels from the top left of the window",
    },
    Step {
        pattern: "I show a note for {seconds:uint} second(s):",
        kind: "action",
        negative: false,
        description: "the same, and the note goes away after this many seconds",
    },
    Step {
        pattern: "I show a note at {x:uint},{y:uint} for {seconds:uint} second(s):",
        kind: "action",
        negative: false,
        description: "the same, at x,y and for this many seconds",
    },
    Step {
        pattern: "I hide the note",
        kind: "action",
        negative: false,
        description: "removes the note that is on the page, if any",
    },
];

/// Arguments: text (`null` hides), x, y, seconds (`null`: no time limit),
/// text colour, background colour.
pub const SCRIPT: &str = r"
const [text, x, y, seconds, color, background] = arguments;
for (const old of document.querySelectorAll('[data-bddkit-note]')) old.remove();
if (text === null) return;
const host = document.createElement('div');
host.setAttribute('data-bddkit-note', '');
const force = (el, css) => {
  for (const [name, value] of Object.entries(css)) el.style.setProperty(name, value, 'important');
};
force(host, {
  display: 'block', visibility: 'visible', opacity: '1',
  position: 'fixed', left: x + 'px', top: y + 'px', margin: '0', padding: '0',
  'z-index': '2147483647', 'pointer-events': 'none',
});
const box = document.createElement('div');
force(box, {
  display: 'block', 'box-sizing': 'border-box', 'max-width': '40vw', padding: '10px 14px',
  color, background, 'border-radius': '6px', 'box-shadow': '0 2px 10px rgba(0, 0, 0, 0.45)',
  font: '16px/1.4 sans-serif', 'white-space': 'pre-wrap', 'overflow-wrap': 'anywhere',
  'pointer-events': 'none',
});
box.textContent = text;
host.attachShadow({ mode: 'closed' }).appendChild(box);
document.documentElement.appendChild(host);
if (seconds !== null) setTimeout(() => host.remove(), Math.min(seconds * 1000, 2147483647));
";

/// The `note:` block of an instance: colours and the default position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteConfig {
    pub text: String,
    pub background: String,
    pub x: u32,
    pub y: u32,
}

impl Default for NoteConfig {
    fn default() -> Self {
        Self {
            text: "#1a1a1a".to_string(),
            background: "#fff8c5".to_string(),
            x: 16,
            y: 16,
        }
    }
}

impl NoteConfig {
    pub fn parse(config: &Value) -> Result<Self, String> {
        let mut note = Self::default();
        let block = match config.get("note") {
            None | Some(Value::Null) => return Ok(note),
            Some(Value::Object(block)) => block,
            Some(_) => return Err("\"note\" must be a mapping".to_string()),
        };
        for key in block.keys() {
            if !matches!(key.as_str(), "text" | "background" | "x" | "y") {
                return Err(format!(
                    "unknown key \"note.{key}\"; known keys are text, background, x, y"
                ));
            }
        }
        for (key, slot) in [
            ("text", &mut note.text),
            ("background", &mut note.background),
        ] {
            match block.get(key) {
                None | Some(Value::Null) => {}
                Some(Value::String(s)) if !s.trim().is_empty() => *slot = s.trim().to_string(),
                Some(_) => {
                    return Err(format!(
                        "\"note.{key}\" must be a CSS colour, a non-empty string"
                    ));
                }
            }
        }
        for (key, slot) in [("x", &mut note.x), ("y", &mut note.y)] {
            match block.get(key) {
                None | Some(Value::Null) => {}
                Some(v) => {
                    *slot = v
                        .as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                        .ok_or_else(|| {
                            format!("\"note.{key}\" must be a non-negative integer, got {v}")
                        })?;
                }
            }
        }
        Ok(note)
    }

    /// The script's arguments for a note; `at` and `seconds` come from the step.
    pub fn show_args(
        &self,
        text: &str,
        at: Option<(u32, u32)>,
        seconds: Option<u32>,
    ) -> Vec<Value> {
        let (x, y) = at.unwrap_or((self.x, self.y));
        vec![
            json!(text),
            json!(x),
            json!(y),
            json!(seconds),
            json!(self.text),
            json!(self.background),
        ]
    }
}

/// The script's arguments for `I hide the note`: no text, nothing else read.
pub fn hide_args() -> Vec<Value> {
    vec![Value::Null]
}

/// The record of a shown note, for the event stream (evidence only: it is
/// not part of a failure dump).
pub fn record(text: &str, seconds: Option<u32>) -> Diagnostic {
    Diagnostic::note(json!({"text": text, "seconds": seconds}).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_apply_without_a_block() {
        assert_eq!(
            NoteConfig::parse(&json!({})).expect("parses"),
            NoteConfig::default()
        );
    }

    #[test]
    fn a_block_overrides_only_what_it_names() {
        let n =
            NoteConfig::parse(&json!({"note": {"background": "black", "x": 80}})).expect("parses");
        assert_eq!(
            (n.background.as_str(), n.x, n.y, n.text.as_str()),
            ("black", 80, 16, "#1a1a1a")
        );
    }

    #[test]
    fn every_refusal_names_the_key() {
        for (body, needle) in [
            (json!({"note": "red"}), "must be a mapping"),
            (json!({"note": {"colour": "red"}}), "note.colour"),
            (json!({"note": {"text": ""}}), "note.text"),
            (json!({"note": {"x": -1}}), "note.x"),
            (json!({"note": {"y": "top"}}), "note.y"),
        ] {
            let e = NoteConfig::parse(&body).expect_err("refused");
            assert!(e.contains(needle), "{e}");
        }
    }

    #[test]
    fn a_step_position_beats_the_configured_one() {
        let n = NoteConfig::default();
        assert_eq!(
            n.show_args("hi", Some((80, 150)), Some(5))[1..4],
            [80, 150, 5]
        );
        assert_eq!(
            n.show_args("hi", None, None)[1..4],
            [json!(16), json!(16), Value::Null]
        );
    }

    #[test]
    fn the_record_carries_the_text_and_the_time() {
        let d = record("cron ran", Some(5));
        assert_eq!(d.kind, "note");
        let body: Value =
            serde_json::from_str(d.content.as_deref().expect("content")).expect("JSON");
        assert_eq!(body, json!({"text": "cron ran", "seconds": 5}));
    }
}
