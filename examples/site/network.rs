//! The page of the network steps, `/network`: one control per way a request can
//! go.

use axum::Router;
use axum::body::Bytes;
use axum::http::StatusCode;
use axum::response::{Html, Redirect};
use axum::routing::{get, post};

async fn page() -> Html<&'static str> {
    Html(include_str!("static/network.html"))
}

fn text_page(title: &str, body: &str) -> Html<String> {
    Html(format!(
        "<!doctype html><title>{title}</title><h1>{title}</h1>{body}"
    ))
}

/// How many bytes of the one file of a multipart body arrived: what is between
/// the part's headers and the closing boundary.
async fn upload(body: Bytes) -> Html<String> {
    let start = body.windows(4).position(|w| w == b"\r\n\r\n");
    let end = body.windows(4).rposition(|w| w == b"\r\n--");
    let length = start.zip(end).map(|(start, end)| end - start - 4);
    let length = length.map_or_else(|| "none".to_string(), |n| n.to_string());
    text_page("Uploaded", &format!("<p id=\"received\">{length}</p>"))
}

pub fn routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route("/network", get(page))
        .route(
            "/network/post",
            post(|| async { Redirect::to("/network/landing") }),
        )
        // Sent on to its own address.
        .route(
            "/network/self",
            get(page).post(|| async { Redirect::to("/network/self") }),
        )
        .route(
            "/network/a",
            get(|| async { Redirect::temporary("/network/b") }),
        )
        .route(
            "/network/b",
            get(|| async { Redirect::temporary("/network/landing") }),
        )
        .route(
            "/network/landing",
            get(|| async { text_page("Landed", "") }),
        )
        .route(
            "/network/data",
            get(|| async { "data" }).post(|| async { (StatusCode::CREATED, "made") }),
        )
        .route(
            "/network/broken",
            get(|| async { StatusCode::INTERNAL_SERVER_ERROR }),
        )
        // Never answered.
        .route("/network/hang", post(std::future::pending::<()>))
        .route(
            "/network/old.svg",
            get(|| async { Redirect::temporary("/pixel.svg") }),
        )
        .route("/network/upload", post(upload))
        // A script of the HTML that moved.
        .route(
            "/network/old-script",
            get(|| async { text_page("Old script", "<script src=\"/network/old.js\"></script>") }),
        )
        .route(
            "/network/old.js",
            get(|| async { Redirect::temporary("/errors.js/empty") }),
        )
        // A form answered 307: the browser sends the POST again.
        .route(
            "/network/again",
            get(|| async {
                text_page(
                    "Again",
                    "<form method=\"post\" action=\"/network/resend\"><button>Send again</button></form>",
                )
            }),
        )
        .route(
            "/network/resend",
            post(|| async { Redirect::temporary("/network/data") }),
        )
}
