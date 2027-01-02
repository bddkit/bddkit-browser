//! What the page logged and requested in this scenario. The instance owns the
//! buffers, the backend's event channel fills them, the reset empties them.

use serde::Serialize;
use url::Url;

#[derive(Debug, Clone, Serialize)]
pub struct ConsoleEntry {
    pub level: String,
    pub text: String,
    /// `console` for `console.*` calls, `javascript` for uncaught exceptions.
    pub source: String,
    pub timestamp: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct NetworkEntry {
    pub request_id: String,
    /// Which hop of a redirect chain: the hops share `request_id`. `BiDi` only.
    #[serde(skip)]
    pub redirect_count: u64,
    pub method: String,
    pub url: String,
    pub request_headers: Vec<(String, String)>,
    pub started_at: u64,
    pub status: Option<u16>,
    pub response_headers: Vec<(String, String)>,
    pub completed_at: Option<u64>,
    /// Where the request was sent on to. Set by the CDP side only, where the
    /// status of the redirect itself is never told.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub redirected_to: Option<String>,
    /// No answer will come, and the backend may use the id again.
    #[serde(skip)]
    pub failed: bool,
}

#[derive(Debug, Default)]
pub struct Buffers {
    pub console: Vec<ConsoleEntry>,
    pub network: Vec<NetworkEntry>,
    /// The text of the CDP exception the last console event was, when it was
    /// one: a `console.error` that repeats it is the same failure.
    pub thrown: Option<String>,
}

impl Buffers {
    pub fn clear(&mut self) {
        self.console.clear();
        self.network.clear();
        self.thrown = None;
    }

    pub fn errors(&self) -> impl Iterator<Item = &ConsoleEntry> {
        self.console.iter().filter(|e| e.level == "error")
    }

    /// The most recent request whose URL path starts with `prefix`, any method.
    pub fn last_to(&self, prefix: &str) -> Option<&NetworkEntry> {
        self.network
            .iter()
            .rev()
            .find(|e| path_starts_with(&e.url, prefix))
    }
}

pub fn path_starts_with(url: &str, prefix: &str) -> bool {
    Url::parse(url).is_ok_and(|u| u.path().starts_with(prefix))
}
