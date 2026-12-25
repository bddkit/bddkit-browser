//! Steps that drive the page, run scripts and read values out of it.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use url::Url;

use super::evidence::{numbered, write_artifact};
use super::{Fail, Request, act, fatal, scalar_text, unknown_step};
use crate::backend::Strategy;
use crate::config::InstanceConfig;
use crate::find;
use crate::instance::Instance;

fn resolve_url(config: &InstanceConfig, path: &str) -> Result<Url, Fail> {
    if let Ok(absolute) = Url::parse(path) {
        return Ok(absolute);
    }
    let base = config.base_url.as_ref().ok_or_else(|| {
        fatal(format!(
            "{path:?} is a relative path and \"base_url\" is not set on this instance"
        ))
    })?;
    base.join(path)
        .map_err(|e| fatal(format!("cannot join {path:?} to {base}: {e}")))
}

fn resolve_file(workspace_dir: &str, path: &str) -> PathBuf {
    let p = Path::new(path);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        Path::new(workspace_dir).join(p)
    }
}

pub(super) fn run_action(
    instance: &Instance,
    index: u32,
    req: &Request,
) -> Result<Map<String, Value>, Fail> {
    let s = &instance.backend;
    let arg = |n: usize| req.arg(n);
    let mut vars = Map::new();
    match index {
        0 => s.navigate(resolve_url(&instance.config, &arg(0))?.as_str())?,
        1 => s.refresh()?,
        2 => s.click(&act(instance, &find::link(&arg(0)))?)?,
        3 => s.click(&act(instance, &find::button(&arg(0)))?)?,
        4 => s.click(&act(instance, &find::selector(&arg(0)))?)?,
        5 => {
            let e = act(instance, &find::field(&arg(0)))?;
            s.clear(&e)?;
            s.send_keys(&e, &arg(1))?;
        }
        6 => {
            let lookup = find::field(&arg(1));
            let select = act(instance, &lookup)?;
            let option = s
                .find_in(&select, Strategy::XPath, &find::option_xpath(&arg(0)))?
                .ok_or_else(|| fatal(format!("no option {:?} in {}", arg(0), lookup.what)))?;
            s.click(&option)?;
        }
        7 | 8 => {
            let wanted = index == 7;
            let e = act(instance, &find::field(&arg(0)))?;
            if s.selected(&e)? != wanted {
                s.click(&e)?;
            }
        }
        9 => {
            let path = resolve_file(&req.ctx.workspace_dir, &arg(0));
            if !path.is_file() {
                return Err(fatal(format!("{} is not a file", path.display())));
            }
            let e = act(instance, &find::field(&arg(1)))?;
            s.attach_file(&e, &path.display().to_string())?;
        }
        10 | 11 => {
            let js = if index == 10 {
                arg(0)
            } else {
                req.docstring
                    .clone()
                    .ok_or_else(|| fatal("`I execute the script:` needs a doc string"))?
            };
            let result = s.execute(&js, &[])?;
            vars.insert(
                "script_result".to_string(),
                Value::String(scalar_text(&result)),
            );
        }
        12 => {
            let e = act(instance, &find::selector(&arg(0)))?;
            let text = s.text(&e)?;
            vars.insert(arg(1), Value::String(text.trim().to_string()));
        }
        13 => {
            let e = act(instance, &find::selector(&arg(1)))?;
            let value = s
                .attribute(&e, &arg(0))?
                .ok_or_else(|| fatal(format!("the element has no attribute {:?}", arg(0))))?;
            vars.insert(arg(2), Value::String(value));
        }
        14 => {
            let png = s.screenshot()?;
            let name = numbered(&instance.screenshots, "screenshot", "png");
            let path = write_artifact(&req.ctx, &name, &png)?;
            if req.ctx.debug {
                eprintln!("[browser] screenshot: {}", path.display());
            }
        }
        other => return Err(unknown_step(other)),
    }
    Ok(vars)
}
