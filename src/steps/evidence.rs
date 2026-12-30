//! What a step writes out: artifacts, the DOM dump and a failure's evidence.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::Value;

use super::{Fail, Request, fatal, look};
use crate::find;
use crate::instance::Instance;
use crate::reply::{Ctx, Diagnostic};

/// Writes one artifact, creating `artifacts_dir` on first use (the host
/// allocates the path but never creates it).
pub(super) fn write_artifact(ctx: &Ctx, name: &str, bytes: &[u8]) -> Result<PathBuf, Fail> {
    std::fs::create_dir_all(&ctx.artifacts_dir)
        .map_err(|e| fatal(format!("creating {}: {e}", ctx.artifacts_dir)))?;
    let path = Path::new(&ctx.artifacts_dir).join(name);
    std::fs::write(&path, bytes).map_err(|e| fatal(format!("writing {}: {e}", path.display())))?;
    Ok(path)
}

/// `<stem>-<n>.<ext>`, `n` counting up from 1 within the scenario.
pub(super) fn numbered(counter: &AtomicU32, stem: &str, ext: &str) -> String {
    format!(
        "{stem}-{}.{ext}",
        counter.fetch_add(1, Ordering::Relaxed) + 1
    )
}

/// The page, or one element of it, written out as an artifact.
pub(super) fn run_dom_dump(instance: &Instance, index: u32, req: &Request) -> Result<(), Fail> {
    let html = if index == 32 {
        instance.backend.source()?
    } else {
        let lookup = find::selector(&req.arg(0));
        let e = look(instance, &lookup)?
            .ok_or_else(|| fatal(format!("no {} on the page", lookup.what)))?;
        instance.backend.outer_html(&e)?
    };
    let name = numbered(&instance.doms, "dom", "html");
    let path = write_artifact(&req.ctx, &name, html.as_bytes())?;
    if req.ctx.debug {
        eprintln!("[browser] dom: {}", path.display());
    }
    Ok(())
}

/// What a failed step attaches. `last` is the exchange of the step itself,
/// captured before the evidence calls below overwrite it.
pub(super) fn evidence(
    instance: &Instance,
    ctx: &Ctx,
    last: Option<Diagnostic>,
) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let url = instance
        .backend
        .current_url()
        .unwrap_or_else(|e| format!("(unavailable: {e})"));
    let title = instance
        .backend
        .title()
        .unwrap_or_else(|e| format!("(unavailable: {e})"));
    out.push(Diagnostic::text("Page", format!("{url}\n{title}")));
    if instance.config.on_failure.screenshot {
        match instance
            .backend
            .screenshot()
            .map_err(|e| fatal(e.to_string()))
            .and_then(|png| {
                let name = numbered(&instance.screenshots, "screenshot", "png");
                write_artifact(ctx, &name, &png)
            }) {
            Ok(path) => out.push(Diagnostic::image("Screenshot", path.display().to_string())),
            Err(e) => out.push(Diagnostic::text(
                "Screenshot",
                format!("not taken: {}", e.error),
            )),
        }
    }
    if instance.config.on_failure.dom {
        match instance
            .backend
            .source()
            .map_err(|e| fatal(e.to_string()))
            .and_then(|html| {
                let name = numbered(&instance.doms, "dom", "html");
                write_artifact(ctx, &name, html.as_bytes())
            }) {
            Ok(path) => out.push(Diagnostic::file("DOM", "html", path.display().to_string())),
            Err(e) => out.push(Diagnostic::text("DOM", format!("not taken: {}", e.error))),
        }
    }
    let events = instance.backend.require_events().is_ok();
    if events
        && instance.config.on_failure.console
        && let Err(e) = instance.backend.settle_events()
    {
        out.push(Diagnostic::text(
            "Console",
            format!("may be incomplete: {e}"),
        ));
    }
    if events && let Ok(b) = instance.buffers.lock() {
        if instance.config.on_failure.console {
            out.push(Diagnostic::json(
                "Console",
                &serde_json::to_value(&b.console).unwrap_or(Value::Null),
            ));
        }
        // A CDP session does not show its network yet: a redirected request is
        // recorded under its final address.
        if instance.config.on_failure.network && !instance.backend.is_cdp() {
            out.push(Diagnostic::json(
                "Network",
                &serde_json::to_value(&b.network).unwrap_or(Value::Null),
            ));
        }
    }
    out.extend(last);
    out
}
