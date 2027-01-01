//! The demo site: what `examples/features` drive and what `tests/e2e/`
//! runs against. Plain HTML and vanilla JavaScript served by axum, with a
//! small JSON API and a WebSocket echo — enough surface for every step.

#![expect(
    clippy::expect_used,
    reason = "a demo site, not the plugin: a bad bind or a poisoned lock should end it"
)]

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Mutex;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

mod differs;
mod errors;
mod network;

#[derive(Default)]
struct App {
    orders: Mutex<HashMap<String, String>>,
    next_order: Mutex<u64>,
}

type Shared = Arc<App>;

fn page(name: &str) -> &'static str {
    match name {
        "login" => include_str!("static/login.html"),
        "dashboard" => include_str!("static/dashboard.html"),
        "order" => include_str!("static/order.html"),
        "profile" => include_str!("static/profile.html"),
        "broken" => include_str!("static/broken.html"),
        _ => include_str!("static/live.html"),
    }
}

fn session(headers: &HeaderMap) -> Option<String> {
    let cookies = headers.get(header::COOKIE)?.to_str().ok()?;
    cookies
        .split(';')
        .map(str::trim)
        .find_map(|c| c.strip_prefix("session="))
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

async fn login_page() -> Html<&'static str> {
    Html(page("login"))
}

#[derive(Deserialize)]
struct Login {
    email: String,
    password: String,
}

async fn login(Form(form): Form<Login>) -> Response {
    if form.password == "secret" && !form.email.is_empty() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::SET_COOKIE,
            format!("session={}; Path=/", form.email)
                .parse()
                .expect("cookie"),
        );
        (headers, Redirect::to("/dashboard")).into_response()
    } else {
        Redirect::to("/login?error=1").into_response()
    }
}

async fn logout() -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::SET_COOKIE,
        "session=; Path=/; Max-Age=0".parse().expect("cookie"),
    );
    (headers, Redirect::to("/login")).into_response()
}

async fn dashboard(headers: HeaderMap) -> Response {
    match session(&headers) {
        Some(email) => Html(page("dashboard").replace("{{email}}", &email)).into_response(),
        None => Redirect::to("/login").into_response(),
    }
}

async fn order_page(headers: HeaderMap) -> Response {
    match session(&headers) {
        Some(_) => Html(page("order")).into_response(),
        None => Redirect::to("/login").into_response(),
    }
}

async fn create_order(State(app): State<Shared>, headers: HeaderMap) -> Response {
    if session(&headers).is_none() {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error": "sign in first"})),
        )
            .into_response();
    }
    let id = {
        let mut n = app.next_order.lock().expect("counter");
        *n += 1;
        format!("ord-{n}")
    };
    app.orders
        .lock()
        .expect("orders")
        .insert(id.clone(), "paid".to_string());
    (
        StatusCode::CREATED,
        Json(json!({"id": id, "status": "paid"})),
    )
        .into_response()
}

async fn read_order(State(app): State<Shared>, Path(id): Path<String>) -> Response {
    match app.orders.lock().expect("orders").get(&id) {
        Some(status) => Json(json!({"id": id, "status": status})).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "no such order"})),
        )
            .into_response(),
    }
}

/// The page of the lookup tests, its 1,000 rows written here.
async fn xpath() -> Html<String> {
    let rows = (1..=1000).fold(String::new(), |mut rows, n| {
        // Writing to a `String` cannot fail.
        let _ = writeln!(
            rows,
            "<tr data-n=\"{n}\"><td><a href=\"#\" title=\"t{n}\" data-id=\"a{n}\">row {n}</a></td>\
                 <td><button data-id=\"edit{n}\">Edit {n}</button></td>\
                 <td><input name=\"n{n}\" data-id=\"n{n}\"></td></tr>"
        );
        rows
    });
    Html(include_str!("static/xpath.html").replace("{{rows}}", &rows))
}

/// Fills and reads every storage of an origin, for the reset between scenarios.
async fn storage() -> Html<&'static str> {
    Html(include_str!("static/storage.html"))
}

/// A tab that reports itself on the console for as long as it lives.
async fn pinging() -> Html<&'static str> {
    Html(
        "<!doctype html><title>Pinging</title><script>setInterval(() => console.error('the tab is alive'), 100)</script>",
    )
}

/// A service worker that does nothing but be registered.
async fn worker() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/javascript")], "")
}

async fn read() -> Html<&'static str> {
    Html(include_str!("static/read.html"))
}

/// The page of the clipping scenarios of `read.feature`.
async fn clip() -> Html<&'static str> {
    Html(include_str!("static/clip.html"))
}

/// An `overflow` on `body`, on the root or on both, for the visibility check.
async fn clip_window(Path(on): Path<String>) -> Result<Html<String>, StatusCode> {
    let overflow = match on.as_str() {
        "body" => "body { overflow-x: hidden; }",
        "root" => "html { overflow: hidden; }",
        "both" => "html { overflow-x: hidden; } body { overflow: hidden; }",
        _ => return Err(StatusCode::NOT_FOUND),
    };
    Ok(Html(
        include_str!("static/clip_window.html").replace("{{overflow}}", overflow),
    ))
}

/// An image of the reading page, so it has a size on every engine.
async fn pixel() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "image/svg+xml")],
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>"#,
    )
}

async fn click() -> Html<&'static str> {
    Html(include_str!("static/click.html"))
}

async fn fill() -> Html<&'static str> {
    Html(include_str!("static/fill.html"))
}

/// A page that takes a second to answer: a click has to wait for it.
async fn slow() -> Html<&'static str> {
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    Html("<!doctype html><title>Arrived</title><h1>Arrived at last</h1>")
}

async fn profile_page() -> Html<&'static str> {
    Html(page("profile"))
}

#[derive(Deserialize)]
struct Profile {
    country: String,
    #[serde(default)]
    newsletter: Option<String>,
    #[serde(default)]
    bio: String,
}

async fn save_profile(Form(form): Form<Profile>) -> Html<String> {
    let newsletter = if form.newsletter.is_some() {
        "yes"
    } else {
        "no"
    };
    Html(format!(
        "<!doctype html><title>Profile saved</title><h1>Profile saved</h1>\
         <p data-test=\"summary\">country={} newsletter={newsletter} bio={}</p><a href=\"/profile\">Back</a>",
        form.country, form.bio
    ))
}

async fn broken() -> Html<&'static str> {
    Html(page("broken"))
}

async fn live() -> Html<&'static str> {
    Html(page("live"))
}

async fn ws(upgrade: WebSocketUpgrade) -> Response {
    upgrade.on_upgrade(echo)
}

async fn echo(mut socket: WebSocket) {
    while let Some(Ok(message)) = socket.recv().await {
        if let Message::Text(text) = message {
            let reply = format!("echo: {text}");
            if socket.send(Message::Text(reply.into())).await.is_err() {
                break;
            }
        }
    }
}

fn router() -> Router {
    Router::new()
        .route("/", get(|| async { Redirect::to("/login") }))
        .route("/login", get(login_page).post(login))
        .route("/logout", get(logout))
        .route("/dashboard", get(dashboard))
        .route("/orders/new", get(order_page))
        .route("/api/orders", post(create_order))
        .route("/api/orders/{id}", get(read_order))
        .route("/profile", get(profile_page).post(save_profile))
        .route("/broken", get(broken))
        .route("/xpath", get(xpath))
        .route("/read", get(read))
        .route("/clip", get(clip))
        .route("/clip/{on}", get(clip_window))
        .route("/storage", get(storage))
        .route("/sw.js", get(worker))
        .route("/pinging", get(pinging))
        .route("/pixel.svg", get(pixel))
        .route("/click", get(click))
        .route("/fill", get(fill))
        .route("/slow", get(slow))
        .route("/live", get(live))
        .route("/ws", get(ws))
        .merge(differs::routes())
        .merge(errors::routes())
        .merge(network::routes())
        .with_state(Arc::new(App::default()))
}

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let mut port: u16 = 3000;
    let mut host = String::from("127.0.0.1");
    while let Some(arg) = args.next() {
        if arg == "--port" {
            port = args.next().and_then(|p| p.parse().ok()).unwrap_or(port);
        } else if arg == "--host" {
            host = args.next().unwrap_or(host);
        }
    }
    let listener = tokio::net::TcpListener::bind((host.as_str(), port))
        .await
        .expect("bind");
    // The first line of stdout is the port: `--port 0` lets a test pick a free one.
    println!("{}", listener.local_addr().expect("addr").port());
    eprintln!(
        "bddkit demo site on http://{}:{}",
        host,
        listener.local_addr().expect("addr").port()
    );
    axum::serve(listener, router()).await.expect("serve");
}
