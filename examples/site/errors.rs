//! One page per way a page can fail, and per way that must stay quiet, for the
//! console steps: `/errors/{case}`. Every page shows `ran` in `#mark` once its
//! case has had time to happen.

use axum::Router;
use axum::extract::Path;
use axum::http::{StatusCode, header};
use axum::response::{Html, IntoResponse};
use axum::routing::get;

/// What a case adds to the page.
fn case(name: &str) -> Option<&'static str> {
    Some(match name {
        // One failure each.
        "inline" => "<script>throw new Error('inline boom')</script>",
        "syntax" => "<script>let = ;</script>",
        "timer" => "<script>setTimeout(() => { throw new Error('timer boom') })</script>",
        "frame" => {
            "<script>requestAnimationFrame(() => { throw new Error('frame boom') })</script>"
        }
        "listener" => {
            "<script>document.body.addEventListener('x', () => { throw new Error('listener boom') }); document.body.dispatchEvent(new Event('x'))</script>"
        }
        "microtask-error" => {
            "<script>queueMicrotask(() => { throw new Error('microtask boom') })</script>"
        }
        "microtask-string" => "<script>queueMicrotask(() => { throw 'bare microtask' })</script>",
        "rejection-error" => "<script>Promise.reject(new Error('rejection boom'))</script>",
        "rejection-string" => "<script>Promise.reject('bare rejection')</script>",
        "async" => "<script>(async () => { await null; throw new Error('async boom') })()</script>",
        "module" => "<script type=module>throw new Error('module boom')</script>",
        "inserted-module" => {
            "<script>const s = document.createElement('script'); s.type = 'module'; s.src = '/errors.js/inserted'; document.body.append(s)</script>"
        }
        "import" => "<script>import('/errors.js/nowhere')</script>",
        "worker" => "<script>new Worker('/errors.js/worker')</script>",
        "console" => "<script>console.error('console boom')</script>",
        // Reported before the page's long timer is over.
        "pending" => {
            "<script>setTimeout(() => {}, 60000); Promise.reject(new Error('pending boom'))</script>"
        }
        // Nothing to report.
        "caught" => {
            "<script>const p = Promise.reject(new Error('caught')); p.catch(() => {})</script>"
        }
        "prevented" => {
            "<script>addEventListener('unhandledrejection', e => e.preventDefault()); Promise.reject(new Error('prevented'))</script>"
        }
        "warn" => "<script>console.warn('only a warning')</script>",
        "image-404" => "<img src='/errors.js/nowhere'>",
        "script-404" => {
            "<script>const s = document.createElement('script'); s.src = '/errors.js/nowhere'; document.body.append(s)</script>"
        }
        // Chrome reports these, Obscura says nothing about them.
        "xhr" => {
            "<script>const x = new XMLHttpRequest(); x.addEventListener('load', () => { throw new Error('xhr boom') }); x.open('GET', '/errors.js/empty'); x.send()</script>"
        }
        "file-reader" => {
            "<script>const f = new FileReader(); f.addEventListener('load', () => { throw new Error('reader boom') }); f.readAsText(new Blob(['a']))</script>"
        }
        "abort" => {
            "<script>const a = new AbortController(); a.signal.addEventListener('abort', () => { throw new Error('abort boom') }); a.abort()</script>"
        }
        "intersection" => {
            "<script>new IntersectionObserver(() => { throw new Error('intersection boom') }).observe(document.getElementById('mark'))</script>"
        }
        "resize" => {
            "<script>new ResizeObserver(() => { throw new Error('resize boom') }).observe(document.getElementById('mark'))</script>"
        }
        "silenced" => {
            "<script>console.error = () => {}; setTimeout(() => { throw new Error('silenced boom') })</script>"
        }
        "silenced-listener" => {
            "<script>console.error = () => {}; document.body.addEventListener('x', () => { throw new Error('silenced listener boom') }); document.body.dispatchEvent(new Event('x'))</script>"
        }
        "module-syntax" => "<script type=module src='/errors.js/bad-syntax'></script>",
        "module-export" => "<script type=module src='/errors.js/bad-import'></script>",
        "iframe-throw" => {
            "<iframe srcdoc=\"<script>throw new Error('iframe boom')</script>\"></iframe>"
        }
        "iframe-syntax" => "<iframe srcdoc=\"<script>let = ;</script>\"></iframe>",
        "iframe-src-throw" => {
            "<iframe srcdoc=\"<script src=/errors.js/inserted></script>\"></iframe>"
        }
        "iframe-src-syntax" => {
            "<iframe srcdoc=\"<script src=/errors.js/bad-syntax></script>\"></iframe>"
        }
        _ => return None,
    })
}

async fn page(Path(name): Path<String>) -> Result<Html<String>, StatusCode> {
    let case = case(&name).ok_or(StatusCode::NOT_FOUND)?;
    // The mark's script is apart from the case's, which may not even parse.
    Ok(Html(format!(
        "<!doctype html><title>{name}</title><body><p id=\"mark\">waiting</p>\
         <script>setTimeout(() => {{ document.getElementById('mark').textContent = 'ran' }}, 1000)</script>\
         {case}"
    )))
}

async fn script(Path(name): Path<String>) -> Result<impl IntoResponse, StatusCode> {
    let body = match name.as_str() {
        // The message holds what a script that did not load is told.
        "inserted" => "throw new Error('the order service said HTTP 404')",
        "worker" => "throw new Error('worker boom')",
        "bad-syntax" => "export const = ;",
        "bad-import" => "import { nothing } from '/errors.js/empty'",
        "empty" => "",
        _ => return Err(StatusCode::NOT_FOUND),
    };
    Ok(([(header::CONTENT_TYPE, "text/javascript")], body))
}

pub fn routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route("/errors/{case}", get(page))
        .route("/errors.js/{name}", get(script))
}
