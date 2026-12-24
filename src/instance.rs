//! One browser session for one feature file: opened on the file's first
//! browser step, reset between its scenarios, closed when the file ends.

use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::sync::PoisonError;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use url::Url;

use crate::backend::Backend;
use crate::buffers::Buffers;
use crate::config::{InstanceConfig, Mode};
#[cfg(unix)]
use crate::managed::{self, ManagedDriver};
use crate::video::{self, Outcome, Recording};

/// What `open` holds onto for the driver process it started, managed mode
/// only — `ManagedDriver` on Unix, nothing at all elsewhere, so the match in
/// `open` still has a concrete type for its tuple on every platform even
/// though only one arm ever produces `Some`.
#[cfg(unix)]
type DriverHandle = ManagedDriver;
#[cfg(not(unix))]
type DriverHandle = ();

pub struct Instance {
    pub config: InstanceConfig,
    pub backend: Backend,
    /// The console and network of this scenario. Cleared by `reset`.
    pub buffers: Arc<Mutex<Buffers>>,
    /// How many screenshots and DOM dumps this scenario has written, so a
    /// file name says which one it is. Cleared by `reset`.
    pub screenshots: AtomicU32,
    pub doms: AtomicU32,
    /// The driver process this instance started, managed mode only.
    #[cfg(unix)]
    driver: Mutex<Option<ManagedDriver>>,
    /// `record: true`: the session id and start time `file_end` needs.
    recording: Option<Recording>,
    /// `file_end` closes the session, and `drop_instance` follows it: the
    /// second close must not send a second `DELETE`.
    closed: AtomicBool,
}

/// Storage is cleared while the page is still on the application's origin:
/// on `about:blank` the access throws, and a scenario that never navigated
/// is on `about:blank` — hence the try/catch, so a reset is never failed by
/// a page that had nothing to clear.
const CLEAR_STORAGE: &str =
    "try { window.localStorage.clear(); window.sessionStorage.clear(); } catch (e) {}";

impl Instance {
    /// `debug` seeds the backend's initial trace state only; every dispatch
    /// afterward follows the request through `Backend::set_debug`.
    pub fn open(config: InstanceConfig, debug: bool) -> Result<Self, String> {
        let (url, binary, driver): (Url, Option<PathBuf>, Option<DriverHandle>) = match &config.mode
        {
            Mode::Remote { url } => (url.clone(), None, None),
            // Before anything opens: a CDP endpoint must never be sent WebDriver.
            Mode::Cdp { .. } => {
                return Err(
                    "protocol cdp is not ready: this build of the plugin checks an obscura config but cannot open a session yet"
                        .to_string(),
                );
            }
            #[cfg(unix)]
            Mode::Managed(m) => {
                let resolved = managed::resolve(config.browser, m)?;
                let process =
                    ManagedDriver::start(&resolved.driver_path, debug, Duration::from_secs(10))?;
                (process.url().clone(), resolved.browser_path, Some(process))
            }
            #[cfg(not(unix))]
            Mode::Managed(_) => {
                return Err(
                    "managed mode is not supported on this platform; set \"url\" to a WebDriver endpoint"
                        .to_string(),
                );
            }
        };
        #[cfg(not(unix))]
        let _ = driver;
        let binary = binary.map(|p| p.display().to_string());
        let capabilities = config.session_capabilities(binary.as_deref());
        let mut backend = Backend::open_webdriver(&url, &capabilities, debug).map_err(|e| {
            format!(
                "cannot open a {} session at {url}: {e}",
                config.browser.browser_name()
            )
        })?;
        let recording = config.record.clone().map(|config| Recording {
            config,
            session_id: backend.session_id().to_string(),
            started_at_unix_ms: video::now_ms(),
        });
        let (w, h) = config.window;
        if let Err(e) = backend.set_window_size(w, h) {
            let _ = backend.close();
            return Err(format!("cannot size the window to {w}x{h}: {e}"));
        }
        let buffers = Arc::default();
        if let Err(e) = backend.connect_events(&buffers, debug) {
            let _ = backend.close();
            return Err(e);
        }
        if debug {
            eprintln!("[browser] {}", backend.describe());
        }
        Ok(Self {
            config,
            backend,
            buffers,
            screenshots: AtomicU32::new(0),
            doms: AtomicU32::new(0),
            #[cfg(unix)]
            driver: Mutex::new(driver),
            recording,
            closed: AtomicBool::new(false),
        })
    }

    /// `HttpState::reset` for a browser. Order matters — see `CLEAR_STORAGE`.
    pub fn reset(&self) -> Result<(), String> {
        self.backend
            .execute(CLEAR_STORAGE, &[])
            .map_err(|e| format!("clearing web storage: {e}"))?;
        self.backend
            .delete_cookies()
            .map_err(|e| format!("deleting cookies: {e}"))?;
        self.backend
            .navigate("about:blank")
            .map_err(|e| format!("leaving the page: {e}"))?;
        self.screenshots.store(0, Ordering::Relaxed);
        self.doms.store(0, Ordering::Relaxed);
        if let Ok(mut b) = self.buffers.lock() {
            b.clear();
        }
        Ok(())
    }

    pub fn close(&self) -> Result<(), String> {
        if self.closed.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        let result = self
            .backend
            .close()
            .map_err(|e| format!("closing the session: {e}"));
        #[cfg(unix)]
        {
            let mut guard = self.driver.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(mut d) = guard.take() {
                d.stop();
            }
        }
        result
    }

    /// `bddkit_file_end`: closes the session, which is what makes the Grid
    /// finish the file, then collects it. Nothing to do without `record`.
    pub fn file_end(&self, artifacts_dir: &Path) -> Outcome {
        let Some(recording) = &self.recording else {
            return Outcome::default();
        };
        let closed = self.close();
        let mut outcome = recording.collect(artifacts_dir);
        if let Err(error) = closed {
            outcome.error = Some(match outcome.error {
                Some(other) => format!("{error}; {other}"),
                None => error,
            });
        }
        outcome
    }

    /// `doctor --live`: open, read the browser's name and version, close. The
    /// session is opened without `record`, or the Grid would write a video no
    /// one collects.
    pub fn probe(config: &InstanceConfig) -> Result<(), String> {
        let mut config = config.clone();
        config.record = None;
        let instance = Self::open(config, false)?;
        let result = instance.backend.check_identity();
        instance.close()?;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cdp_instance_is_refused_without_touching_the_endpoint() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.set_nonblocking(true).expect("nonblocking");
        let url = format!("http://{}", listener.local_addr().expect("address"));
        let config = InstanceConfig::parse(&serde_json::json!({"browser": "obscura", "url": url}))
            .expect("valid");
        let (done, result) = std::sync::mpsc::channel();
        std::thread::spawn(move || done.send(Instance::open(config, false).map(|_| ())));
        let outcome = result.recv_timeout(Duration::from_secs(3));
        assert!(
            listener.accept().is_err(),
            "open connected to the CDP endpoint"
        );
        let error = outcome.expect("open returns at once").expect_err("refused");
        assert!(error.contains("protocol cdp is not ready"), "{error}");
    }
}
