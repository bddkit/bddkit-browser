//! Steps on the console and network buffers the backend's event channel fills.

use serde_json::{Map, Value};

use super::evidence::write_artifact;
use super::{Fail, Request, fatal, not_yet, unknown_step};
use crate::buffers::{Buffers, path_starts_with};
use crate::instance::Instance;

fn with_buffers<T>(instance: &Instance, f: impl FnOnce(&Buffers) -> T) -> Result<T, Fail> {
    instance.backend.require_events()?;
    // Before the lock: the thread that reads the reply takes it for events.
    instance.backend.settle_events()?;
    let guard = instance
        .buffers
        .lock()
        .map_err(|_| fatal("the event buffers are poisoned"))?;
    Ok(f(&guard))
}

pub(super) fn run_browser_log(
    instance: &Instance,
    index: u32,
    req: &Request,
) -> Result<Map<String, Value>, Fail> {
    let arg = |n: usize| req.arg(n);
    let mut vars = Map::new();
    match index {
        26 | 27 => {
            let (name, value) = with_buffers(instance, |b| {
                if index == 26 {
                    (
                        "console.json",
                        serde_json::to_value(&b.console).unwrap_or(Value::Null),
                    )
                } else {
                    (
                        "network.json",
                        serde_json::to_value(&b.network).unwrap_or(Value::Null),
                    )
                }
            })?;
            let rendered = serde_json::to_string_pretty(&value).unwrap_or_default();
            let path = write_artifact(&req.ctx, name, rendered.as_bytes())?;
            if req.ctx.debug {
                eprintln!("[browser] {name}: {}\n{rendered}", path.display());
            }
        }
        28 => {
            let status = with_buffers(instance, |b| b.last_to(&arg(0)).and_then(|e| e.status))?
                .ok_or_else(|| {
                    fatal(format!(
                        "no completed request to {:?} in this scenario",
                        arg(0)
                    ))
                })?;
            vars.insert(arg(1), Value::String(status.to_string()));
        }
        29 => {
            let errors: Vec<String> = with_buffers(instance, |b| {
                b.errors()
                    .map(|e| format!("[{}] {}", e.source, e.text))
                    .collect()
            })?;
            if !errors.is_empty() {
                return Err(fatal(format!(
                    "{} error(s) in the browser console:\n{}",
                    errors.len(),
                    errors.join("\n")
                )));
            }
        }
        30 => {
            let seen = with_buffers(instance, |b| {
                b.network
                    .iter()
                    .any(|e| e.method == arg(0) && path_starts_with(&e.url, &arg(1)))
            })?;
            if !seen {
                return Err(not_yet(format!(
                    "no {} request to {:?} yet",
                    arg(0),
                    arg(1)
                )));
            }
        }
        31 => {
            let found = with_buffers(instance, |b| {
                b.last_to(&arg(0)).map(|e| (e.method.clone(), e.status))
            })?;
            match found {
                None => return Err(not_yet(format!("no request to {:?} yet", arg(0)))),
                Some((method, None)) => {
                    return Err(not_yet(format!(
                        "the {method} request to {:?} has no response yet",
                        arg(0)
                    )));
                }
                Some((method, Some(status))) if status.to_string() != arg(1) => {
                    return Err(not_yet(format!(
                        "the last {method} request to {:?} answered {status}, expected {}",
                        arg(0),
                        arg(1)
                    )));
                }
                Some(_) => {}
            }
        }
        other => return Err(unknown_step(other)),
    }
    Ok(vars)
}
