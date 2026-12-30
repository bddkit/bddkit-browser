//! bddkit plugin serving the `browser` resource group: a real browser driven
//! over WebDriver (classic HTTP for commands, BiDi for events), or Obscura over
//! CDP. Written
//! against docs/plugin-authoring.md; it must never need the host's source.

mod backend;
mod bidi;
mod buffers;
mod cdp;
mod config;
mod find;
mod instance;
#[cfg(unix)]
mod managed;
mod note;
mod reply;
mod sigv4;
mod socket;
mod steps;
mod video;
mod webdriver;

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Outside `guard`, and safe there only because it provably cannot panic:
/// `CString::new` returns a `Result` and the fallback is a C string literal,
/// which the compiler checks for interior NULs. Anything added here must keep
/// that property.
fn out(s: String) -> *mut c_char {
    CString::new(s)
        .unwrap_or_else(|_| c"{\"ok\":false,\"error\":\"NUL in reply\"}".to_owned())
        .into_raw()
}

/// Inside `guard` at every call site.
fn input(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: `p` is not null (checked above) and is the `request` argument of
    // an export. docs/plugin-authoring.md keeps it valid for the whole call. It
    // does not state NUL termination, but its reference plugin reads the pointer
    // with this same call, so that is the contract in practice. The bytes are
    // copied out before this returns.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

/// A panic must never unwind across the FFI boundary. Every export is
/// guarded, including the trivial ones, so "every export is guarded" is an
/// invariant a reader checks in one pass.
fn guard(envelope_kind: &str, body: impl FnOnce() -> String) -> *mut c_char {
    match catch_unwind(AssertUnwindSafe(body)) {
        Ok(reply) => out(reply),
        Err(_) => out(match envelope_kind {
            "dispatch" => r#"{"status":"fatal","error":"the plugin panicked"}"#.to_string(),
            _ => r#"{"ok":false,"error":"the plugin panicked"}"#.to_string(),
        }),
    }
}

pub fn manifest_json() -> String {
    serde_json::json!({
        "name": "browser",
        "version": env!("CARGO_PKG_VERSION"),
        "groups": ["browser"],
        // One browser per feature file, reset per scenario: per-scenario state
        // means per_worker, by the contract's own rule.
        "concurrency": "per_worker",
        "fields": { "browser": config::fields_json() },
    })
    .to_string()
}

#[unsafe(no_mangle)]
pub extern "C" fn bddkit_abi_version() -> u32 {
    6
}

#[unsafe(no_mangle)]
pub extern "C" fn bddkit_manifest() -> *mut c_char {
    guard("envelope", manifest_json)
}

/// # Safety
/// `s` must be a pointer this library returned and has not yet freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bddkit_free_string(s: *mut c_char) {
    if !s.is_null() {
        // SAFETY: `s` is not null (checked above) and, by this function's
        // contract, came from `CString::into_raw` in `out` and has not been
        // freed, so ownership returns to a `CString` exactly once.
        drop(unsafe { CString::from_raw(s) });
    }
}

/// Eager, at startup, for every declared instance, with nothing connected.
/// Rejecting here is what turns a config typo into exit 2 before the first
/// request instead of a failure halfway through the suite.
#[unsafe(no_mangle)]
pub extern "C" fn bddkit_validate_config(request: *const c_char) -> *mut c_char {
    guard("envelope", move || {
        let value: serde_json::Value = match serde_json::from_str(&input(request)) {
            Ok(v) => v,
            Err(e) => return reply::err(e.to_string()),
        };
        reply::with_secrets(
            config::InstanceConfig::parse(&value["config"]).map(|_| ()),
            &config::secrets(&value["config"]),
        )
    })
}

/// A handle is an index into this table, never a pointer. Instances sit
/// behind `Arc` so a step never runs while this lock is held.
static INSTANCES: Mutex<Option<HashMap<u64, Arc<instance::Instance>>>> = Mutex::new(None);
static NEXT_HANDLE: AtomicU64 = AtomicU64::new(1);

/// Poison means nothing here: the lock covers only `HashMap` calls on a `u64`
/// key and an `Arc` clone, so a panic cannot leave the table half-updated. A
/// handle is never reused, so `insert` replaces nothing and no `Instance` is
/// dropped under the lock.
fn instances() -> MutexGuard<'static, Option<HashMap<u64, Arc<instance::Instance>>>> {
    INSTANCES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn take_instance(handle: u64) -> Option<Arc<instance::Instance>> {
    instances()
        .get_or_insert_with(HashMap::new)
        .get(&handle)
        .cloned()
}

/// For tests: how many handles are live.
pub fn live_instances() -> usize {
    instances().as_ref().map_or(0, HashMap::len)
}

fn parse_request(
    request: *const c_char,
) -> Result<(config::InstanceConfig, serde_json::Value), String> {
    let value: serde_json::Value =
        serde_json::from_str(&input(request)).map_err(|e| e.to_string())?;
    let config = config::InstanceConfig::parse(&value["config"])?;
    Ok((config, value))
}

#[unsafe(no_mangle)]
pub extern "C" fn bddkit_list_steps() -> *mut c_char {
    guard("envelope", steps::steps_json)
}

/// Stateless: opens a session, reads the browser's name, closes it. The one
/// export besides `init_instance` that may be slow and may need the network.
#[unsafe(no_mangle)]
pub extern "C" fn bddkit_probe_config(request: *const c_char) -> *mut c_char {
    guard("envelope", move || match parse_request(request) {
        Ok((config, _)) => match instance::Instance::probe(&config) {
            Ok(()) => reply::ok(),
            Err(error) => reply::err(error),
        },
        Err(error) => reply::err(error),
    })
}

/// Lazy: the first browser step of a feature file. Every call returns a
/// handle distinct from every live one.
#[unsafe(no_mangle)]
pub extern "C" fn bddkit_init_instance(request: *const c_char) -> *mut c_char {
    guard("envelope", move || {
        let (config, _) = match parse_request(request) {
            Ok(x) => x,
            Err(error) => return reply::err(error),
        };
        // `debug` is per dispatch; an instance opened outside one traces
        // nothing until a step under `I am in debug mode` asks.
        let instance = match instance::Instance::open(config, false) {
            Ok(i) => i,
            Err(error) => return reply::err(error),
        };
        let handle = NEXT_HANDLE.fetch_add(1, Ordering::SeqCst);
        instances()
            .get_or_insert_with(HashMap::new)
            .insert(handle, Arc::new(instance));
        serde_json::json!({"ok": true, "handle": handle}).to_string()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn bddkit_dispatch(
    handle: u64,
    step_index: u32,
    request: *const c_char,
) -> *mut c_char {
    guard("dispatch", move || {
        let value: serde_json::Value = match serde_json::from_str(&input(request)) {
            Ok(v) => v,
            Err(e) => return reply::fatal(&e.to_string(), &[]),
        };
        let Some(instance) = take_instance(handle) else {
            return reply::fatal("unknown handle", &[]);
        };
        steps::route(&instance, step_index, &steps::Request::parse(&value))
    })
}

/// What a failed step attaches when its reply carried nothing: the host calls
/// this once, after the last attempt of an eventual assertion, so an earlier
/// attempt never pays for a screenshot.
#[unsafe(no_mangle)]
pub extern "C" fn bddkit_failure_context(handle: u64) -> *mut c_char {
    guard("envelope", move || match take_instance(handle) {
        Some(instance) => reply::context(&steps::failure_context(&instance)),
        None => reply::err("unknown handle"),
    })
}

/// Called at the scenario boundary for every instance this file has used.
#[unsafe(no_mangle)]
pub extern "C" fn bddkit_reset_scenario(handle: u64) -> *mut c_char {
    guard("envelope", move || match take_instance(handle) {
        Some(instance) => match instance.reset() {
            Ok(()) => reply::ok(),
            Err(error) => reply::err(error),
        },
        None => reply::err("unknown handle"),
    })
}

/// ABI 6, after the file's last scenario and before `drop_instance`: closes the
/// session and hands over the Grid's recording. A failure here is a warning on
/// the file, never a failed scenario. Without `record: true` it does nothing.
#[unsafe(no_mangle)]
pub extern "C" fn bddkit_file_end(handle: u64, request: *const c_char) -> *mut c_char {
    guard("envelope", move || {
        let value: serde_json::Value = match serde_json::from_str(&input(request)) {
            Ok(v) => v,
            Err(e) => return reply::err(e.to_string()),
        };
        let Some(instance) = take_instance(handle) else {
            return reply::err("unknown handle");
        };
        let Some(dir) = value["artifacts_dir"].as_str().filter(|d| !d.is_empty()) else {
            return reply::err("the request has no artifacts_dir");
        };
        let outcome = instance.file_end(std::path::Path::new(dir));
        reply::hook(outcome.error.as_deref(), &outcome.diagnostics)
    })
}

/// When the feature file ends, and swept at the end of the run for a file
/// that panicked. Closes the session; the table entry goes either way.
#[unsafe(no_mangle)]
pub extern "C" fn bddkit_drop_instance(handle: u64) -> *mut c_char {
    guard("envelope", move || {
        let removed = instances().get_or_insert_with(HashMap::new).remove(&handle);
        match removed {
            Some(instance) => match instance.close() {
                Ok(()) => reply::ok(),
                Err(error) => reply::err(error),
            },
            None => reply::err("unknown handle"),
        }
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn bddkit_plugin_json_declares_the_abi_the_library_reports() {
        let declared: serde_json::Value =
            serde_json::from_str(include_str!("../bddkit-plugin.json")).expect("valid JSON");
        assert_eq!(
            declared["abi"],
            crate::bddkit_abi_version(),
            "bddkit-plugin.json must name the ABI bddkit_abi_version() returns"
        );
        let manifest: serde_json::Value =
            serde_json::from_str(&crate::manifest_json()).expect("manifest is JSON");
        assert_eq!(
            declared["groups"], manifest["groups"],
            "bddkit-plugin.json must name the groups the manifest claims"
        );
    }

    #[test]
    fn the_manifest_claims_the_browser_group_and_is_per_worker() {
        let v: serde_json::Value = serde_json::from_str(&crate::manifest_json()).expect("JSON");
        assert_eq!(
            v["name"], "browser",
            "the lock entry must name this plugin `browser`"
        );
        assert_eq!(v["groups"], serde_json::json!(["browser"]));
        assert_eq!(
            v["concurrency"], "per_worker",
            "the plugin keeps per-scenario state"
        );
        assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
    }
}
