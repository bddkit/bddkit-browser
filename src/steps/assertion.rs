//! Assertions on the page and its elements, one fresh look each.

use url::Url;

use super::{Fail, Request, collapse, fatal, look, not_yet, scalar_text, unknown_step};
use crate::backend::Strategy;
use crate::find;
use crate::instance::Instance;

/// `wanted` absolute: scheme, host, port, path and query must match.
/// Relative: `path?query` of the current URL must equal it. Fragments never count.
fn same_location(current: &Url, wanted: &str) -> bool {
    if let Ok(w) = Url::parse(wanted) {
        current.scheme() == w.scheme()
            && current.host_str() == w.host_str()
            && current.port_or_known_default() == w.port_or_known_default()
            && current.path() == w.path()
            && current.query() == w.query()
    } else {
        let have = match current.query() {
            Some(q) => format!("{}?{q}", current.path()),
            None => current.path().to_string(),
        };
        have == wanted
    }
}

pub(super) fn run_assertion(instance: &Instance, index: u32, req: &Request) -> Result<(), Fail> {
    let s = &instance.backend;
    let arg = |n: usize| req.arg(n);
    match index {
        15 => {
            let raw = s.current_url()?;
            let current = Url::parse(&raw).map_err(|e| {
                fatal(format!(
                    "the browser reports a URL that does not parse, {raw:?}: {e}"
                ))
            })?;
            if !same_location(&current, &arg(0)) {
                return Err(not_yet(format!(
                    "the browser is on {raw}, expected {:?}",
                    arg(0)
                )));
            }
        }
        16 => {
            let title = s.title()?;
            if title != arg(0) {
                return Err(not_yet(format!(
                    "the title is {title:?}, expected {:?}",
                    arg(0)
                )));
            }
        }
        17 | 18 => {
            let body = s
                .find(Strategy::Css, "body")?
                .ok_or_else(|| fatal("the page has no body element"))?;
            let text = collapse(&s.text(&body)?);
            let wanted = collapse(&arg(0));
            let has = text.contains(&wanted);
            if has != (index == 17) {
                let verb = if index == 17 {
                    "does not contain"
                } else {
                    "contains"
                };
                return Err(not_yet(format!("the page {verb} {wanted:?}")));
            }
        }
        19 | 20 => {
            let lookup = find::selector(&arg(0));
            let Some(e) = look(instance, &lookup)? else {
                return Err(not_yet(format!("no {} on the page", lookup.what)));
            };
            let text = collapse(&s.text(&e)?);
            let wanted = collapse(&arg(1));
            if text.contains(&wanted) != (index == 19) {
                let verb = if index == 19 {
                    "does not contain"
                } else {
                    "contains"
                };
                return Err(not_yet(format!(
                    "{} {verb} {wanted:?}: its text is {text:?}",
                    lookup.what
                )));
            }
        }
        21 | 22 => {
            let lookup = find::selector(&arg(0));
            let visible = match look(instance, &lookup)? {
                Some(e) => s.displayed(&e)?,
                None => false,
            };
            if visible != (index == 21) {
                let state = if visible { "visible" } else { "not visible" };
                return Err(not_yet(format!("{} is {state}", lookup.what)));
            }
        }
        23 => {
            let lookup = find::field(&arg(0));
            let Some(e) = look(instance, &lookup)? else {
                return Err(not_yet(format!("no {} on the page", lookup.what)));
            };
            let value = scalar_text(&s.property(&e, "value")?);
            if value != arg(1) {
                return Err(not_yet(format!(
                    "{} holds {value:?}, expected {:?}",
                    lookup.what,
                    arg(1)
                )));
            }
        }
        24 | 25 => {
            let lookup = find::field(&arg(0));
            let Some(e) = look(instance, &lookup)? else {
                return Err(not_yet(format!("no {} on the page", lookup.what)));
            };
            let checked = s.selected(&e)?;
            if checked != (index == 24) {
                let state = if checked { "checked" } else { "unchecked" };
                return Err(not_yet(format!("{} is {state}", lookup.what)));
            }
        }
        other => return Err(unknown_step(other)),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_location_compares_path_and_query_or_the_whole_url() {
        let u = Url::parse("http://app.test:3000/login?error=1#top").expect("url");
        assert!(same_location(&u, "/login?error=1"));
        assert!(!same_location(&u, "/login"));
        assert!(same_location(&u, "http://app.test:3000/login?error=1"));
        assert!(!same_location(&u, "https://app.test:3000/login?error=1"));
    }
}
