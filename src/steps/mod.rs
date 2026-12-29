//! The dispatch on a step's index; `table` declares the steps in that order.

mod action;
mod assertion;
mod browser_log;
mod evidence;
mod table;

use std::sync::{MutexGuard, PoisonError};

use serde_json::{Map, Value};

use crate::backend::{self, Element};
use crate::find::{self, Lookup};
use crate::instance::{Instance, Pending};
use crate::note;
use crate::reply::{self, Ctx, Diagnostic};

use action::run_action;
use assertion::run_assertion;
use browser_log::run_browser_log;
use evidence::{evidence, run_dom_dump};
use table::NOTE_FIRST;
pub use table::{Step, steps_json};

/// What the host interpolates `<<null>>` to. NUL bytes cannot occur in
/// `.feature` text, so the sentinel cannot collide with a real value.
const NULL_SENTINEL: &str = "\u{0}__bddkit_null__\u{0}";

pub struct Request {
    pub args: Vec<String>,
    pub docstring: Option<String>,
    pub ctx: Ctx,
}

impl Request {
    fn arg(&self, n: usize) -> String {
        self.args.get(n).cloned().unwrap_or_default()
    }

    pub fn parse(v: &Value) -> Self {
        let args = v["args"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|x| x.as_str().unwrap_or("").to_string())
                    .collect()
            })
            .unwrap_or_default();
        Self {
            args,
            docstring: v["docstring"].as_str().map(str::to_string),
            ctx: Ctx {
                artifacts_dir: v["artifacts_dir"].as_str().unwrap_or("").to_string(),
                workspace_dir: v["workspace_dir"].as_str().unwrap_or("").to_string(),
                debug: v["debug"].as_bool().unwrap_or(false),
                evidence: v["evidence"].as_bool().unwrap_or(false),
                context_evidence: v["context_evidence"].as_bool().unwrap_or(false),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    NotYet,
    Fatal,
    /// Fatal, except to an assertion, which looks again.
    Stale,
}

struct Fail {
    status: Status,
    error: String,
}

fn fatal(error: impl Into<String>) -> Fail {
    Fail {
        status: Status::Fatal,
        error: error.into(),
    }
}

fn not_yet(error: impl Into<String>) -> Fail {
    Fail {
        status: Status::NotYet,
        error: error.into(),
    }
}

impl From<backend::Error> for Fail {
    fn from(e: backend::Error) -> Self {
        let status = match e {
            backend::Error::Stale(_) => Status::Stale,
            backend::Error::InvalidSelector(_) | backend::Error::Failed(_) => Status::Fatal,
        };
        Fail {
            status,
            error: e.to_string(),
        }
    }
}

impl Fail {
    fn retried_if_stale(mut self) -> Self {
        if self.status == Status::Stale {
            self.status = Status::NotYet;
        }
        self
    }
}

pub fn route(instance: &Instance, index: u32, req: &Request) -> String {
    pending(instance).take();
    instance.backend.set_debug(req.ctx.debug);
    // A CDP session runs navigation, clicks, typing, selects, checkboxes and
    // file inputs, the assertions, reading an element's text or attribute and
    // the DOM dumps. The rest is refused before anything is asked of the
    // browser: the console and network steps only read the buffers, so "no
    // console errors" would pass on a page nobody read.
    if instance.backend.is_cdp() && !matches!(index, 0..=9 | 12 | 13 | 15..=25 | 32 | 33) {
        let last: Vec<_> = instance.backend.last_exchange().into_iter().collect();
        let reason = format!("step {index} is not supported on obscura yet");
        return reply::fatal(&reason, &last);
    }
    if req
        .args
        .iter()
        .chain(req.docstring.iter())
        .any(|a| a.contains(NULL_SENTINEL))
    {
        return reply::fatal("<<null>> has no meaning in a browser", &[]);
    }
    let outcome = if index >= NOTE_FIRST {
        run_note(instance, index, req)
            .map(|diagnostics| reply::passed_with_diagnostics(&diagnostics))
    } else {
        run(instance, index, req).map(|vars| {
            if vars.is_empty() {
                reply::passed()
            } else {
                reply::passed_with(&Value::Object(vars))
            }
        })
    };
    match outcome {
        Ok(passed) => passed,
        Err(Fail { status, error }) => {
            let last = instance.backend.last_exchange();
            match status {
                // The host may look again, and evidence can take seconds: a
                // screenshot during a change of site blocks the driver. A run
                // that keeps evidence gets it here only from a host that
                // cannot take it from the failure context.
                Status::NotYet if !req.ctx.evidence || req.ctx.context_evidence => {
                    *pending(instance) = Some(Pending {
                        ctx: req.ctx.clone(),
                        last,
                    });
                    reply::not_yet(&error, &[])
                }
                Status::NotYet => reply::not_yet(&error, &evidence(instance, &req.ctx, last)),
                Status::Fatal | Status::Stale => {
                    reply::fatal(&error, &evidence(instance, &req.ctx, last))
                }
            }
        }
    }
}

fn pending(instance: &Instance) -> MutexGuard<'_, Option<Pending>> {
    instance
        .pending
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// The evidence of a `not_yet` that turned out to be the step's last word.
/// Empty otherwise: the host asks this too when another plugin's step fails.
pub fn failure_context(instance: &Instance) -> Vec<Diagnostic> {
    let left = pending(instance).take();
    let mut out = left.map_or_else(Vec::new, |p| evidence(instance, &p.ctx, p.last));
    for diagnostic in &mut out {
        diagnostic.evidence = true;
    }
    out
}

/// Whitespace collapsed to single spaces and trimmed: the text as rendered,
/// not as the HTML source has it.
fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A scalar as the host wants it in a variable: strings bare, `null` empty,
/// anything else as JSON text.
fn scalar_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// An action's element: wait up to `find_timeout`, then fail naming it.
fn act(instance: &Instance, lookup: &Lookup) -> Result<Element, Fail> {
    let timeout = instance.config.find_timeout;
    find::wait_for(&instance.backend, lookup, timeout)?.ok_or_else(|| {
        fatal(format!(
            "no {} found within {}s",
            lookup.what,
            timeout.as_secs()
        ))
    })
}

/// An assertion's element: one look.
fn look(instance: &Instance, lookup: &Lookup) -> Result<Option<Element>, Fail> {
    Ok(find::find_once(&instance.backend, lookup)?)
}

fn run(instance: &Instance, index: u32, req: &Request) -> Result<Map<String, Value>, Fail> {
    match index {
        0..=14 => run_action(instance, index, req),
        15..=25 => run_assertion(instance, index, req)
            .map(|()| Map::new())
            .map_err(Fail::retried_if_stale),
        26..=31 => run_browser_log(instance, index, req),
        32 | 33 => run_dom_dump(instance, index, req).map(|()| Map::new()),
        other => Err(unknown_step(other)),
    }
}

fn unknown_step(index: u32) -> Fail {
    fatal(format!("unknown step index {index}"))
}

/// The note steps: draw, replace or remove the note. A shown note is
/// recorded as evidence for the event stream.
fn run_note(instance: &Instance, index: u32, req: &Request) -> Result<Vec<Diagnostic>, Fail> {
    let number = |n: usize| {
        req.arg(n)
            .parse::<u32>()
            .map_err(|_| fatal(format!("{:?} is not a whole number", req.arg(n))))
    };
    let (at, seconds) = match index {
        34 => (None, None),
        35 => (Some((number(0)?, number(1)?)), None),
        36 => (None, Some(number(0)?)),
        37 => (Some((number(0)?, number(1)?)), Some(number(2)?)),
        38 => {
            instance.backend.execute(note::SCRIPT, &note::hide_args())?;
            return Ok(Vec::new());
        }
        other => return Err(unknown_step(other)),
    };
    let text = req
        .docstring
        .as_deref()
        .ok_or_else(|| fatal("`I show a note` needs a doc string with the note's text"))?;
    // The host keeps the doc string's leading and trailing newline.
    let text = text.strip_prefix('\n').unwrap_or(text);
    let text = text.strip_suffix('\n').unwrap_or(text);
    let args = instance.config.note.show_args(text, at, seconds);
    instance.backend.execute(note::SCRIPT, &args)?;
    Ok(vec![note::record(text, seconds)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapse_and_scalar_text_do_what_the_spec_says() {
        assert_eq!(collapse("  Welcome,\n\t ann  "), "Welcome, ann");
        assert_eq!(scalar_text(&Value::Null), "");
        assert_eq!(scalar_text(&serde_json::json!("x")), "x");
        assert_eq!(scalar_text(&serde_json::json!({"a": 1})), "{\"a\":1}");
    }
}
