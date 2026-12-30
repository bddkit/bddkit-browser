//! The pages of `docs/obscura.md`: `/differs/{case}`, one per difference in
//! which a scenario passes on Obscura though the application is broken. A page
//! says what happened to it in `#log`.

use axum::Router;
use axum::extract::Path;
use axum::http::{HeaderName, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect};
use axum::routing::get;

/// Ahead of every case. A page whose policy blocks scripts keeps `#log` empty.
const HEAD: &str = "<p id=\"log\"></p>\
     <script>function say(t) { document.getElementById('log').textContent += t + ' ' }</script>";

/// A case and what it adds to the page.
const CASES: &[(&str, &str)] = &[
    // Connections with nothing behind them.
    (
        "websocket",
        "<script>const s = new WebSocket('ws://127.0.0.1:1/'); s.onopen = () => say('connected'); s.onerror = () => say('refused')</script>",
    ),
    (
        "eventsource",
        "<script>const s = new EventSource('/differs.none'); s.onopen = () => say('connected'); s.onerror = () => say('refused')</script>",
    ),
    // What the browser should not let through a form.
    (
        "required",
        "<form action=\"/differs/arrived\"><input name=\"name\" required><button>Send</button></form>",
    ),
    (
        "email",
        "<form action=\"/differs/arrived\"><input type=\"email\" name=\"email\" value=\"nobody\"><button>Send</button></form>",
    ),
    (
        "pattern",
        "<form action=\"/differs/arrived\"><input name=\"code\" pattern=\"[0-9]+\" value=\"abc\"><button>Send</button></form>",
    ),
    (
        "hidden-required",
        "<form action=\"/differs/arrived\"><input name=\"terms\" required style=\"display:none\"><button>Send</button></form>",
    ),
    ("arrived", "<h1>The form arrived</h1>"),
    (
        "validity",
        "<form id=\"f\"><input name=\"name\" required></form><script>const f = document.getElementById('f'); \
         if (f.checkValidity() && f.reportValidity() && !f.elements.name.validity.valueMissing) say('accepted'); else say('rejected')</script>",
    ),
    ("maxlength", "<input name=\"code\" maxlength=\"3\">"),
    (
        "typed",
        "<input type=\"number\" name=\"number\"><input type=\"date\" name=\"date\"><input type=\"time\" name=\"time\">",
    ),
    ("inert", "<form inert><input name=\"q\"></form>"),
    (
        "enter",
        "<span id=\"keys\" data-enter=\"ann&#10;\"></span>\
         <form action=\"/differs/arrived\"><input name=\"first\"><input name=\"second\"></form>",
    ),
    // Headers and attributes that forbid something. The headers are in `headers`.
    ("csp-script", "<script>say('ran')</script>"),
    (
        "csp-image",
        "<script>const i = new Image(); i.onload = () => say('loaded'); i.onerror = () => say('blocked'); i.src = '/pixel.svg'</script>",
    ),
    (
        "csp-connect",
        "<script>fetch('/pixel.svg').then(() => say('fetched'), () => say('blocked'))</script>",
    ),
    (
        "csp-form",
        "<form action=\"/differs/arrived\"><button>Send</button></form>",
    ),
    ("csp-meta", "<script>say('ran')</script>"),
    (
        "integrity",
        "<script src=\"/differs.js/plain\" integrity=\"sha256-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\"></script>",
    ),
    ("nosniff", "<script src=\"/differs.js/text\"></script>"),
    (
        "module-type",
        "<script type=\"module\" src=\"/differs.js/text-module\"></script>",
    ),
    (
        "frame-options",
        "<script>onmessage = e => say(e.data)</script><iframe src=\"/differs/denied\"></iframe>",
    ),
    (
        "denied",
        "<script>parent.postMessage('framed', '*')</script>",
    ),
    (
        "sandbox",
        "<script>onmessage = e => say(e.data)</script><iframe sandbox src=\"/differs/framed\"></iframe>",
    ),
    (
        "framed",
        "<script>parent.postMessage('framed', '*')</script>",
    ),
    // What is on the screen.
    ("popover", "<div id=\"menu\" popover>The menu is open</div>"),
    (
        "until-found",
        "<p hidden=\"until-found\"><button id=\"words\" onclick=\"say('clicked')\">Folded away</button></p>",
    ),
    (
        "content-visibility",
        "<div style=\"content-visibility:hidden\"><button id=\"words\" onclick=\"say('clicked')\">Folded away</button></div>",
    ),
    (
        "collapse",
        "<p id=\"words\" style=\"visibility:collapse\">Folded away</p>",
    ),
    (
        "svg",
        "<svg width=\"100\" height=\"100\"><rect id=\"part\" width=\"50\" height=\"50\"></rect></svg>",
    ),
    (
        "area",
        "<img src=\"/pixel.svg\" width=\"100\" height=\"100\" usemap=\"#m\">\
         <map name=\"m\"><area id=\"part\" shape=\"rect\" coords=\"0,0,50,50\" href=\"#spot\"></map>",
    ),
    (
        "details",
        "<details name=\"panel\" open><summary>One</summary><p id=\"first\">First panel</p></details>\
         <details name=\"panel\"><summary id=\"second\">Two</summary><p>Second panel</p></details>",
    ),
    // Clicks.
    (
        "contents",
        "<button id=\"go\" style=\"display:contents\" onclick=\"say('clicked')\">Go</button>",
    ),
    (
        "modals",
        "<dialog id=\"low\"><button onclick=\"say('clicked')\">Lower</button></dialog>\
         <dialog id=\"high\" style=\"width:80%;height:80%\">On top</dialog>\
         <script>document.getElementById('low').showModal(); document.getElementById('high').showModal()</script>",
    ),
    (
        "shadow-modal",
        "<button onclick=\"say('clicked')\">Behind</button><div id=\"host\"></div>\
         <script>const root = document.getElementById('host').attachShadow({ mode: 'open' }); \
         root.innerHTML = '<dialog style=\"width:80%;height:80%\">On top</dialog>'; root.querySelector('dialog').showModal()</script>",
    ),
    (
        "custom-element",
        "<my-box></my-box><script>customElements.define('my-box', class extends HTMLElement { connectedCallback() { \
         const b = document.createElement('button'); b.textContent = 'Go'; b.onclick = () => say('clicked'); \
         this.addEventListener('click', () => say('host')); this.attachShadow({ mode: 'open' }).append(b) } })</script>",
    ),
    // Leaving the page.
    (
        "blank-link",
        "<a href=\"/differs/target\" target=\"_blank\">Open apart</a>",
    ),
    (
        "blank-form",
        "<form action=\"/differs/target\" target=\"_blank\"><button>Open apart</button></form>",
    ),
    ("target", "<h1>The other page</h1>"),
    (
        "dead-link",
        "<h1>Still here</h1><a href=\"http://127.0.0.1:1/\">Leave</a>",
    ),
    (
        "forbidden-link",
        "<h1>Still here</h1><a href=\"/differs.status/403\">Leave</a>",
    ),
    (
        "error-link",
        "<h1>Still here</h1><a href=\"/differs.status/500\">Leave</a>",
    ),
    (
        "loop-link",
        "<h1>Still here</h1><a href=\"/differs.loop\">Leave</a>",
    ),
    // Permissions.
    (
        "worker",
        "<script>navigator.serviceWorker.register('/differs.none').then(() => say('registered'), () => say('refused'))</script>",
    ),
    (
        "location",
        "<script>navigator.geolocation.getCurrentPosition(() => say('located'), () => say('denied'))</script>",
    ),
    (
        "clipboard-write",
        "<script>navigator.clipboard.writeText('x').then(() => say('copied'), () => say('denied'))</script>",
    ),
    (
        "clipboard-read",
        "<script>navigator.clipboard.writeText('x').catch(() => {}).then(() => navigator.clipboard.readText()).then(t => say('read[' + t + ']'), () => say('denied'))</script>",
    ),
];

/// The response header of a case that has one of its own.
fn own_header(name: &str) -> Option<(HeaderName, &'static str)> {
    let csp = |policy| Some((header::CONTENT_SECURITY_POLICY, policy));
    match name {
        "csp-script" => csp("script-src 'none'"),
        "csp-image" => csp("img-src 'none'"),
        "csp-connect" => csp("connect-src 'none'"),
        "csp-form" => csp("form-action 'none'"),
        "denied" => Some((header::X_FRAME_OPTIONS, "DENY")),
        _ => None,
    }
}

async fn page(Path(name): Path<String>) -> impl IntoResponse {
    let Some((_, case)) = CASES.iter().find(|(case, _)| *case == name) else {
        return Err(StatusCode::NOT_FOUND);
    };
    // A policy in a `<meta>` counts only in the head.
    let meta = if name == "csp-meta" {
        "<meta http-equiv=\"Content-Security-Policy\" content=\"script-src 'none'\">"
    } else {
        ""
    };
    let mut response = Html(format!(
        "<!doctype html><title>{name}</title>{meta}<body>{HEAD}{case}"
    ))
    .into_response();
    if let Some((header, value)) = own_header(&name) {
        response
            .headers_mut()
            .insert(header, axum::http::HeaderValue::from_static(value));
    }
    Ok(response)
}

/// `plain` is served as a script; the other two as text a browser must not
/// run, `text` with `nosniff` too.
async fn script(Path(name): Path<String>) -> impl IntoResponse {
    let kind = if name == "plain" {
        "text/javascript"
    } else {
        "text/plain"
    };
    let mut response = ([(header::CONTENT_TYPE, kind)], "say('ran')").into_response();
    if name == "text" {
        response.headers_mut().insert(
            header::X_CONTENT_TYPE_OPTIONS,
            axum::http::HeaderValue::from_static("nosniff"),
        );
    }
    response
}

pub fn routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route("/differs/{case}", get(page))
        .route("/differs.js/{name}", get(script))
        .route(
            "/differs.status/403",
            get(|| async { StatusCode::FORBIDDEN }),
        )
        .route(
            "/differs.status/500",
            get(|| async { StatusCode::INTERNAL_SERVER_ERROR }),
        )
        .route(
            "/differs.loop",
            get(|| async { Redirect::temporary("/differs.loop") }),
        )
}
