//! One browser session for one feature file: opened on the file's first
//! browser step, reset between its scenarios, closed when the file ends.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use url::Url;

use crate::backend::Backend;
use crate::buffers::Buffers;
use crate::config::{InstanceConfig, Mode};
#[cfg(unix)]
use crate::managed::{self, ManagedDriver};
use crate::reply::{Ctx, Diagnostic};
use crate::video::{self, Outcome, Recording};

/// What `open` holds onto for the driver process it started, managed mode
/// only — `ManagedDriver` on Unix, nothing at all elsewhere, so the match in
/// `open` still has a concrete type for its tuple on every platform even
/// though only one arm ever produces `Some`.
#[cfg(unix)]
type DriverHandle = ManagedDriver;
#[cfg(not(unix))]
type DriverHandle = ();

/// What `bddkit_failure_context` needs from a dispatch that left its evidence
/// for later; it is given only the handle.
pub struct Pending {
    pub ctx: Ctx,
    /// Captured at the dispatch, before any later command replaces it.
    pub last: Option<Diagnostic>,
}

pub struct Instance {
    pub config: InstanceConfig,
    pub backend: Backend,
    /// The console and network of this scenario. Cleared by `reset`.
    pub buffers: Arc<Mutex<Buffers>>,
    /// How many screenshots and DOM dumps this scenario has written, so a
    /// file name says which one it is. Cleared by `reset`.
    pub screenshots: AtomicU32,
    pub doms: AtomicU32,
    /// The last dispatch, when it answered `not_yet` without its evidence.
    pub pending: Mutex<Option<Pending>>,
    /// The driver process this instance started, managed mode only.
    #[cfg(unix)]
    driver: Mutex<Option<ManagedDriver>>,
    /// `record: true`: the session id and start time `file_end` needs.
    recording: Option<Recording>,
    /// `file_end` closes the session, and `drop_instance` follows it: the
    /// second close must not send a second `DELETE`.
    closed: AtomicBool,
}

impl Instance {
    /// `debug` seeds the backend's initial trace state only; every dispatch
    /// afterward follows the request through `Backend::set_debug`.
    pub fn open(config: InstanceConfig, debug: bool) -> Result<Self, String> {
        let buffers = Arc::default();
        let (backend, driver, recording) = match &config.mode {
            // No recording: a CDP endpoint has none.
            Mode::Cdp { url, token } => {
                let backend =
                    Backend::open_cdp(url, token.as_deref(), config.window, &buffers, debug)
                        .map_err(|e| format!("cannot open a CDP session at {url}: {e}"))?;
                (backend, None, None)
            }
            _ => Self::open_webdriver(&config, &buffers, debug)?,
        };
        #[cfg(not(unix))]
        let _: Option<DriverHandle> = driver;
        if debug {
            eprintln!("[browser] {}", backend.describe());
        }
        Ok(Self {
            config,
            backend,
            buffers,
            screenshots: AtomicU32::new(0),
            doms: AtomicU32::new(0),
            pending: Mutex::new(None),
            #[cfg(unix)]
            driver: Mutex::new(driver),
            recording,
            closed: AtomicBool::new(false),
        })
    }

    /// A `WebDriver` session, at the configured endpoint or at a driver
    /// started for it.
    fn open_webdriver(
        config: &InstanceConfig,
        buffers: &Arc<Mutex<Buffers>>,
        debug: bool,
    ) -> Result<(Backend, Option<DriverHandle>, Option<Recording>), String> {
        let (url, binary, driver): (Url, Option<PathBuf>, Option<DriverHandle>) = match &config.mode
        {
            Mode::Remote { url } => (url.clone(), None, None),
            // Before anything opens: a CDP endpoint must never be sent WebDriver.
            Mode::Cdp { .. } => return Err("a CDP endpoint does not speak WebDriver".to_string()),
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
        let binary = binary.map(|p| p.display().to_string());
        let capabilities = config.session_capabilities(binary.as_deref());
        let mut backend = Backend::open_webdriver(&url, &capabilities, debug).map_err(|e| {
            format!(
                "cannot open a {} session at {url}: {e}",
                config.browser.browser_name()
            )
        })?;
        let recording = config
            .record
            .clone()
            .zip(backend.session_id())
            .map(|(config, id)| Recording {
                config,
                session_id: id.to_string(),
                started_at_unix_ms: video::now_ms(),
            });
        if let Err(e) = Self::prepare(&mut backend, config.window, buffers, debug) {
            let _ = backend.close();
            return Err(e);
        }
        Ok((backend, driver, recording))
    }

    /// What a new session needs before the first step.
    fn prepare(
        backend: &mut Backend,
        window: (u32, u32),
        buffers: &Arc<Mutex<Buffers>>,
        debug: bool,
    ) -> Result<(), String> {
        backend.connect_events(buffers, debug)?;
        // A user context's window is sized as it opens.
        if !backend.isolate(window)? {
            let (w, h) = window;
            backend
                .set_window_size(w, h)
                .map_err(|e| format!("cannot size the window to {w}x{h}: {e}"))?;
        }
        Ok(())
    }

    /// `HttpState::reset` for a browser.
    pub fn reset(&self) -> Result<(), String> {
        self.backend.clear_browser_state(self.config.window)?;
        self.screenshots.store(0, Ordering::Relaxed);
        self.doms.store(0, Ordering::Relaxed);
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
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
        // The check's own error says more than a close that fails after it.
        let closed = instance.close();
        result.and(closed)
    }
}
