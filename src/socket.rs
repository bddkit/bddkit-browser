//! A protocol socket, for CDP and for WebDriver BiDi alike: one WebSocket, a
//! reader thread that routes replies to the waiting calls by `id` and folds the
//! events into the instance's buffers.

use std::collections::HashMap;
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{Value, json};
use tungstenite::client::IntoClientRequest;
use tungstenite::http::HeaderValue;
use tungstenite::http::header::AUTHORIZATION;
use tungstenite::protocol::{Role, WebSocketConfig};
use tungstenite::{HandshakeError, Message, WebSocket};
use url::Url;

use crate::buffers::Buffers;
use crate::webdriver::truncate;

/// For the TCP connect, the handshake and each write.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// The largest message read. A DOM dump is one message in one frame, and the
/// default limit of a frame, 16 MiB, closes the socket on a large page.
const MAX_MESSAGE: usize = 256 << 20;

/// Which protocol speaks over the socket: how its events are read, and the name
/// the trace and the errors give it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    Cdp,
    Bidi,
}

impl Protocol {
    fn label(self) -> &'static str {
        match self {
            Self::Cdp => "cdp",
            Self::Bidi => "bidi",
        }
    }

    fn closed(self) -> &'static str {
        match self {
            Self::Cdp => "the CDP socket is closed",
            Self::Bidi => "the BiDi socket is closed",
        }
    }
}

/// A `load` lifecycle event: which frame, and which of its documents.
pub struct Load {
    pub frame: String,
    pub loader: String,
}

/// What the calls and the reader thread share.
struct Shared {
    protocol: Protocol,
    /// The calls waiting for a reply, or why none will ever come. One lock for
    /// both: a call cannot register after the reader has gone and then wait
    /// out its whole deadline.
    pending: Mutex<Result<HashMap<u64, mpsc::Sender<Value>>, String>>,
    /// CDP only: the session of our own `attachToTarget`, replaced with the
    /// page at a reset. Events of any other are not this page's to record:
    /// Obscura also attaches one by itself and repeats the network events on
    /// it.
    session: Mutex<Option<String>>,
    /// Who waits for the page's `load` events; dropped with the socket.
    loads: Mutex<Option<Sender<Load>>>,
    buffers: Arc<Mutex<Buffers>>,
    debug: AtomicBool,
}

/// The last command, rendered only when a dump asks for it.
struct Exchange {
    method: String,
    params: Value,
    /// The reply, or why there is none.
    outcome: Result<Value, String>,
}

pub struct Connection {
    /// A second client over a clone of the reader's stream, so that a send
    /// never waits for the reader, which blocks in `read`.
    // ponytail: a pong or close echo the reader writes on its own could
    // interleave with a large send; give one thread the socket if it happens.
    writer: Mutex<WebSocket<TcpStream>>,
    stream: TcpStream,
    shared: Arc<Shared>,
    reader: Mutex<Option<JoinHandle<()>>>,
    next_id: AtomicU64,
    last: Mutex<Option<Exchange>>,
    /// How long a call waits for its reply.
    deadline: Duration,
}

/// `TcpStream::connect` has no deadline of its own, and `localhost` may name
/// `::1` before the address that listens.
fn connect_tcp(url: &Url) -> Result<TcpStream, String> {
    let mut last = "the host has no address".to_string();
    for address in url.socket_addrs(|| None).map_err(|e| e.to_string())? {
        match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
            Ok(stream) => return Ok(stream),
            Err(e) => last = e.to_string(),
        }
    }
    Err(last)
}

impl Connection {
    pub fn open(
        protocol: Protocol,
        url: &Url,
        authorization: Option<&HeaderValue>,
        buffers: Arc<Mutex<Buffers>>,
        debug: bool,
        deadline: Duration,
    ) -> Result<Self, String> {
        if url.scheme() != "ws" {
            return Err("not ws://: there is no TLS in this build of the plugin".to_string());
        }
        let io = |e: std::io::Error| e.to_string();
        let stream = connect_tcp(url)?;
        stream.set_nodelay(true).map_err(io)?;
        let handshake = deadline.min(CONNECT_TIMEOUT);
        stream.set_read_timeout(Some(handshake)).map_err(io)?;
        stream
            .set_write_timeout(Some(CONNECT_TIMEOUT))
            .map_err(io)?;
        let (write_half, shutdown_half) = (
            stream.try_clone().map_err(io)?,
            stream.try_clone().map_err(io)?,
        );
        let mut request = url
            .as_str()
            .into_client_request()
            .map_err(|e| e.to_string())?;
        if let Some(value) = authorization {
            request.headers_mut().insert(AUTHORIZATION, value.clone());
        }
        let limits = WebSocketConfig::default()
            .max_message_size(Some(MAX_MESSAGE))
            .max_frame_size(Some(MAX_MESSAGE));
        let handshaken = tungstenite::client::client_with_config(request, stream, Some(limits));
        let (socket, _) = handshaken.map_err(|e| match e {
            // A blocking socket interrupts only when its read timeout runs out.
            HandshakeError::Interrupted(_) => {
                format!("no answer to the handshake within {handshake:?}")
            }
            HandshakeError::Failure(e) => format!("handshake: {e}"),
        })?;
        // From here on the reader blocks; `shutdown` is what wakes it. The
        // timeouts belong to the socket, so the clone sets the reader's too.
        shutdown_half.set_read_timeout(None).map_err(io)?;
        let shared = Arc::new(Shared {
            pending: Mutex::new(Ok(HashMap::new())),
            protocol,
            session: Mutex::new(None),
            loads: Mutex::new(None),
            buffers,
            debug: AtomicBool::new(debug),
        });
        let reader = std::thread::spawn({
            let shared = Arc::clone(&shared);
            move || read_loop(socket, &shared)
        });
        Ok(Self {
            writer: Mutex::new(WebSocket::from_raw_socket(write_half, Role::Client, None)),
            stream: shutdown_half,
            shared,
            reader: Mutex::new(Some(reader)),
            next_id: AtomicU64::new(1),
            last: Mutex::new(None),
            deadline,
        })
    }

    /// The last command and what came of it, as a failure dump shows it.
    pub fn last_exchange(&self) -> Option<String> {
        lock(&self.last).as_ref().map(|last| {
            let outcome = match &last.outcome {
                Ok(reply) => reply.to_string(),
                Err(e) => e.clone(),
            };
            format!(
                "{}\n{}\n\n{}",
                last.method,
                truncate(&last.params.to_string()),
                truncate(&outcome)
            )
        })
    }

    /// The session whose events fill the buffers.
    pub fn record_session(&self, session: &str) {
        *lock(&self.shared.session) = Some(session.to_string());
    }

    /// The page's `load` events from now on. Ask before sending the command
    /// that causes one: it can be read before the caller starts to wait.
    pub fn watch_loads(&self) -> Receiver<Load> {
        let (sender, loads) = mpsc::channel();
        *lock(&self.shared.loads) = Some(sender);
        loads
    }

    /// Why no call can be answered any more.
    pub fn closed_reason(&self) -> String {
        lock(&self.shared.pending)
            .as_ref()
            .err()
            .cloned()
            .unwrap_or_else(|| self.shared.protocol.closed().to_string())
    }

    pub fn set_debug(&self, on: bool) {
        self.shared.debug.store(on, Ordering::Relaxed);
    }

    /// Sends one CDP command and waits for its reply's `result`.
    pub fn call(
        &self,
        method: &str,
        params: &Value,
        session: Option<&str>,
    ) -> Result<Value, String> {
        let mut reply = self.request(method, params, session, self.deadline)?;
        if let Some(error) = reply.get("error") {
            let message = error["message"].as_str().unwrap_or("unknown error");
            return Err(format!("{method}: {message} ({})", error["code"]));
        }
        Ok(reply["result"].take())
    }

    /// Sends one command and waits `deadline` for its reply, returned whole:
    /// what a refusal looks like is the protocol's.
    pub fn request(
        &self,
        method: &str,
        params: &Value,
        session: Option<&str>,
        deadline: Duration,
    ) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let mut request = json!({"id": id, "method": method, "params": params});
        if let Some(session) = session {
            request["sessionId"] = json!(session);
        }
        let request = request.to_string();
        let reply = self.exchange(id, &request, &traced(method, id, &request), deadline);
        *lock(&self.last) = Some(Exchange {
            method: method.to_string(),
            params: shown(method, params),
            outcome: reply.clone(),
        });
        reply.map_err(|e| format!("{method}: {e}"))
    }

    fn exchange(
        &self,
        id: u64,
        request: &str,
        trace: &str,
        deadline: Duration,
    ) -> Result<Value, String> {
        let (sender, reply) = mpsc::channel();
        lock(&self.shared.pending)
            .as_mut()
            .map_err(|e| e.clone())?
            .insert(id, sender);
        if self.shared.debug.load(Ordering::Relaxed) {
            let label = self.shared.protocol.label();
            eprintln!("[browser] {label} > {}", truncate(trace));
        }
        let sent = lock(&self.writer).send(Message::Text(request.into()));
        if let Err(e) = sent {
            // Half a frame may be on the wire: nothing after it can be read.
            let reason = format!("{}: {e}", self.shared.protocol.closed());
            fail_all(&self.shared, reason.clone());
            let _ = self.stream.shutdown(Shutdown::Both);
            return Err(reason);
        }
        reply.recv_timeout(deadline).map_err(|e| match e {
            RecvTimeoutError::Timeout => {
                if let Ok(pending) = lock(&self.shared.pending).as_mut() {
                    pending.remove(&id);
                }
                format!("no reply within {deadline:?}")
            }
            // The sender is dropped only when the reader gives up.
            RecvTimeoutError::Disconnected => self.closed_reason(),
        })
    }

    /// Closes the socket and stops the reader. Idempotent, and it cannot hang:
    /// `shutdown` wakes a blocked `read` whatever the peer does.
    pub fn shutdown(&self) {
        let _ = self.stream.shutdown(Shutdown::Both);
        if let Some(reader) = lock(&self.reader).take() {
            let _ = reader.join();
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// A key event carries one typed character, of a password too, and no filter
/// that looks for the value can see it: its params are never shown.
fn shown(method: &str, params: &Value) -> Value {
    if method == "Input.dispatchKeyEvent" {
        Value::Null
    } else {
        params.clone()
    }
}

/// The debug trace of the command `request` serializes.
fn traced(method: &str, id: u64, request: &str) -> String {
    if method == "Input.dispatchKeyEvent" {
        json!({"id": id, "method": method}).to_string()
    } else {
        request.to_string()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Every waiting call and every later one gets `reason`. The first reason
/// stays.
fn fail_all(shared: &Shared, reason: String) {
    {
        let mut pending = lock(&shared.pending);
        if pending.is_ok() {
            *pending = Err(reason);
        }
    }
    // After the reason is set: whoever waits for a `load` reads it next.
    *lock(&shared.loads) = None;
}

fn read_loop(mut socket: WebSocket<TcpStream>, shared: &Shared) {
    let reason = loop {
        match socket.read() {
            Ok(Message::Text(text)) => {
                if shared.debug.load(Ordering::Relaxed) {
                    let label = shared.protocol.label();
                    eprintln!("[browser] {label} < {}", truncate(&text));
                }
                if let Ok(message) = serde_json::from_str::<Value>(&text) {
                    route(shared, message);
                }
            }
            Ok(Message::Close(_)) => break shared.protocol.closed().to_string(),
            Ok(_) => {}
            Err(e) => break format!("{}: {e}", shared.protocol.closed()),
        }
    };
    fail_all(shared, reason);
}

fn route(shared: &Shared, message: Value) {
    let Some(id) = message["id"].as_u64() else {
        if shared.protocol == Protocol::Bidi {
            lock(&shared.buffers).apply(&message);
            return;
        }
        // Any session's: a navigation the page made itself may report on the
        // one Obscura attached. The connection has one page, and the waiter
        // checks the frame.
        forward_load(shared, &message);
        let ours = lock(&shared.session);
        if ours.is_some() && message["sessionId"].as_str() == ours.as_deref() {
            lock(&shared.buffers).apply_cdp(&message);
        }
        return;
    };
    let waiting = lock(&shared.pending)
        .as_mut()
        .ok()
        .and_then(|p| p.remove(&id));
    if let Some(sender) = waiting {
        let _ = sender.send(message);
    }
}

fn forward_load(shared: &Shared, event: &Value) {
    let params = &event["params"];
    if event["method"] != "Page.lifecycleEvent" || params["name"] != "load" {
        return;
    }
    if let Some(waiting) = lock(&shared.loads).as_ref() {
        let text = |key: &str| params[key].as_str().unwrap_or("").to_string();
        let _ = waiting.send(Load {
            frame: text("frameId"),
            loader: text("loaderId"),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_character_is_neither_traced_nor_kept_for_a_dump() {
        let key = "Input.dispatchKeyEvent";
        let params = json!({"type": "keyDown", "key": "H", "text": "H"});
        let request = json!({"id": 7, "method": key, "params": params}).to_string();
        assert_eq!(
            traced(key, 7, &request),
            json!({"id": 7, "method": key}).to_string()
        );
        assert_eq!(shown(key, &params), Value::Null);
        assert_eq!(traced("Page.reload", 7, &request), request);
        assert_eq!(shown("Page.reload", &params), params);
    }
}
