//! The end-to-end suite: the real `bddkit` binary, this crate's `cdylib`,
//! the demo site from `examples/site`, and a browser at
//! `BDDKIT_BROWSER_URL` (default: the compose container on :4444).
//!
//! `bddkit` and the browser are external, so every test skips itself —
//! printing why — when either is missing. `examples/features` is what runs
//! here: the example and the proof are one thing.
//!
//! The `obscura` tests are opt-in: they run against the Obscura at
//! `BDDKIT_OBSCURA_URL` and skip when it is not set.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    reason = "helpers here are not #[test] functions, so clippy.toml's allow-*-in-tests misses them"
)]

mod obscura_failing;
mod suite;

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn browser_url() -> String {
    std::env::var("BDDKIT_BROWSER_URL").unwrap_or_else(|_| "http://localhost:4444".to_string())
}

fn managed_wanted() -> bool {
    std::env::var("BDDKIT_BROWSER_MANAGED").is_ok_and(|v| v == "1")
}

fn browser_is_up() -> bool {
    ureq::get(format!("{}/status", browser_url()))
        .call()
        .is_ok()
}

/// `BDDKIT_BIN`, then `bddkit` on `PATH`, then a sibling `../bddkit` build.
fn bddkit_bin() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("BDDKIT_BIN") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(path) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join("bddkit");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    [
        root.join("../bddkit/target/release/bddkit"),
        root.join("../bddkit/target/debug/bddkit"),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

/// A missing stand is a skip on a laptop and a failure in CI (`CI` is set by
/// GitHub Actions): a job that cannot reach its browser must not go green
/// having run no example at all.
fn skip(reason: &str) {
    assert!(std::env::var_os("CI").is_none(), "no stand in CI: {reason}");
    eprintln!("SKIP: {reason}");
}

macro_rules! require_stand {
    () => {
        match (bddkit_bin(), browser_is_up()) {
            (Some(bin), true) => bin,
            (None, _) => {
                skip("no bddkit binary — set BDDKIT_BIN, put bddkit on PATH, or build ../bddkit");
                return;
            }
            (_, false) => {
                skip(&format!(
                    "no WebDriver at {} — `docker compose up -d chrome` or set BDDKIT_BROWSER_URL",
                    browser_url()
                ));
                return;
            }
        }
    };
}

mod uncaught;

fn cargo() -> Command {
    let mut c = Command::new(env!("CARGO"));
    c.current_dir(env!("CARGO_MANIFEST_DIR"));
    c
}

fn build_plugin() -> PathBuf {
    let out = cargo().arg("build").output().expect("cargo build");
    assert!(
        out.status.success(),
        "plugin build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target/debug")
        .join(format!(
            "{}bddkit_browser{}",
            std::env::consts::DLL_PREFIX,
            std::env::consts::DLL_SUFFIX
        ));
    assert!(path.exists(), "missing {}", path.display());
    path
}

/// The demo site on a free port; killed on drop.
struct Site {
    child: Child,
    port: u16,
}

impl Drop for Site {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start_site() -> Site {
    let mut child = cargo()
        .args(["run", "--quiet", "--example", "site", "--", "--port", "0"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("cargo run --example site");
    let stdout = child.stdout.take().expect("stdout");
    let mut first = String::new();
    BufReader::new(stdout)
        .read_line(&mut first)
        .expect("the site prints its port first");
    let port: u16 = first
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("not a port: {first:?}"));
    Site { child, port }
}

/// The directory, plugin lock and copied feature files shared by every
/// throwaway project; the caller finishes it off with `write_config`.
fn setup_project(name: &str, from: &Path, files: &[&str]) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("bddkit-browser-e2e-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("features")).expect("mkdir");
    std::fs::create_dir_all(dir.join(".bddkit")).expect("mkdir");
    for file in files {
        let name = Path::new(file).file_name().expect("a file name");
        let target = dir.join("features").join(name);
        assert!(
            !target.exists(),
            "two features in one file: {}",
            target.display()
        );
        std::fs::copy(from.join(file), target).expect("copy");
    }
    std::fs::write(
        dir.join(".bddkit/plugins.yaml"),
        format!(
            "plugin:\n  - name: browser\n    path: {}\n",
            build_plugin().display()
        ),
    )
    .expect("lock");
    dir
}

/// Writes `cfg.yaml`: the shared `api` resource plus `browser_block` (the
/// whole `resources.browser` section, indented two spaces, one instance).
fn write_config(dir: &Path, site_url: &str, browser_block: &str) {
    std::fs::write(
        dir.join("cfg.yaml"),
        format!(
            "paths: [features]\nconcurrency: 1\nresources:\n  api:\n    site:\n      base_url: {site_url}\n{browser_block}"
        ),
    )
    .expect("config");
}

/// A throwaway project pointing at the site and a remote Chrome. Each name
/// in `files` is copied in from `from`.
fn project(name: &str, site: &Site, from: &Path, files: &[&str]) -> PathBuf {
    let dir = setup_project(name, from, files);
    let site_url = format!("http://localhost:{}", site.port);
    let browser_block = format!(
        "  browser:\n    chrome:\n      browser: chrome\n      url: {}\n      base_url: {site_url}\n",
        browser_url()
    );
    write_config(&dir, &site_url, &browser_block);
    dir
}

/// A throwaway project with no `url`: managed mode brings its own Firefox.
fn project_managed(name: &str, site: &Site, from: &Path, files: &[&str]) -> PathBuf {
    let dir = setup_project(name, from, files);
    let site_url = format!("http://localhost:{}", site.port);
    let browser_block =
        format!("  browser:\n    firefox:\n      browser: firefox\n      base_url: {site_url}\n");
    write_config(&dir, &site_url, &browser_block);
    dir
}

fn run(bin: &Path, dir: &Path) -> std::process::Output {
    Command::new(bin)
        .args(["run", "--config", "cfg.yaml"])
        .current_dir(dir)
        .output()
        .expect("bddkit")
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/features")
}

fn negatives() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/features")
}

/// Every `.feature` file name directly under `dir`, for a `project` call
/// that wants the whole directory rather than a hand-picked subset.
fn feature_names(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .expect("features dir")
        .map(|entry| entry.expect("entry").file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".feature"))
        .collect()
}

#[test]
fn the_examples_pass_against_the_demo_site() {
    let bin = require_stand!();
    let site = start_site();
    let names = feature_names(&examples());
    let files: Vec<&str> = names.iter().map(String::as_str).collect();
    let dir = project("examples", &site, &examples(), &files);
    let out = run(&bin, &dir);
    assert!(
        out.status.success(),
        "examples failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn a_failing_step_dumps_the_page_a_screenshot_and_the_last_exchange() {
    let bin = require_stand!();
    let site = start_site();
    let dir = project("failing", &site, &negatives(), &["failing.feature"]);
    let out = run(&bin, &dir);
    assert_eq!(
        out.status.code(),
        Some(1),
        "a failed scenario exits 1:\n{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("--- Page (text) ---"), "{stdout}");
    assert!(stdout.contains("--- Screenshot (image) ---"), "{stdout}");
    assert!(stdout.contains("--- WebDriver (http) ---"), "{stdout}");
    assert!(
        stdout.contains("/login"),
        "the page URL is in the dump: {stdout}"
    );
    let screenshot = stdout
        .lines()
        .find(|l| l.trim_end().ends_with("screenshot-1.png"))
        .expect("a screenshot path is printed");
    assert!(Path::new(screenshot.trim()).is_file(), "{screenshot}");
}

#[test]
fn a_console_error_fails_the_scenario_with_the_entries_in_the_dump() {
    let bin = require_stand!();
    let site = start_site();
    let dir = project("console", &site, &negatives(), &["console_errors.feature"]);
    let out = run(&bin, &dir);
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("boom: the widget failed to load"),
        "{stdout}"
    );
    assert!(stdout.contains("uncaught in the widget"), "{stdout}");
    assert!(stdout.contains("--- Console (json) ---"), "{stdout}");
}

#[test]
fn doctor_live_probes_the_browser() {
    let bin = require_stand!();
    let site = start_site();
    let names = feature_names(&examples());
    let files: Vec<&str> = names.iter().map(String::as_str).collect();
    let dir = project("doctor", &site, &examples(), &files);
    let out = Command::new(&bin)
        .args(["doctor", "--live", "--config", "cfg.yaml"])
        .current_dir(&dir)
        .output()
        .expect("doctor");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // The plain renderer marks a passing row with a checkmark and its own
    // detail text ("probed clean"), never the literal word "ok" — that only
    // appears in `--json`.
    assert!(
        stdout.contains("browser chrome") && stdout.contains("probed clean"),
        "{stdout}"
    );
}

/// Managed mode downloads its own Firefox and geckodriver through Selenium
/// Manager (cold cache: hundreds of MB, several minutes) — opt in with
/// `BDDKIT_BROWSER_MANAGED=1`, and point `BDDKIT_SELENIUM_MANAGER` at the
/// manager binary if it is not already on `PATH` or beside the plugin.
#[test]
fn the_examples_pass_on_a_managed_firefox() {
    let Some(bin) = bddkit_bin() else {
        skip("no bddkit binary — set BDDKIT_BIN, put bddkit on PATH, or build ../bddkit");
        return;
    };
    if !managed_wanted() {
        eprintln!(
            "SKIP: set BDDKIT_BROWSER_MANAGED=1 to run the managed Firefox suite (downloads Firefox into ~/.cache/bddkit on a cold cache)"
        );
        return;
    }
    let site = start_site();
    let names = feature_names(&examples());
    // The reset too: user contexts are the browser's doing, so Firefox gets its own run of it.
    let files: Vec<String> = names
        .iter()
        .map(|name| format!("examples/features/{name}"))
        .chain([
            "tests/features/reset.feature".to_string(),
            "tests/features/reset_tabs.feature".to_string(),
        ])
        .collect();
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let dir = project_managed("managed", &site, &root(), &files);
    let out = run(&bin, &dir);
    assert!(
        out.status.success(),
        "managed firefox failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The `bddkit` binary and the Obscura to run against. `None` is a skip: the
/// variable is the opt-in, so without it there is nothing to fail, in CI too.
/// With it a stand that does not answer is a missing one. The image has no
/// shell or `curl` for a compose healthcheck, so the wait is here.
fn obscura_stand() -> Option<(PathBuf, String)> {
    let Some(url) = std::env::var("BDDKIT_OBSCURA_URL")
        .ok()
        .filter(|url| !url.is_empty())
    else {
        eprintln!(
            "SKIP: set BDDKIT_OBSCURA_URL=http://127.0.0.1:9222 to run the Obscura suite (`docker compose up -d obscura`)"
        );
        return None;
    };
    let Some(bin) = bddkit_bin() else {
        skip("no bddkit binary — set BDDKIT_BIN, put bddkit on PATH, or build ../bddkit");
        return None;
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    // Each try has its own limit: an endpoint that accepts and never answers
    // would otherwise outlast the deadline.
    let answers = || {
        ureq::get(format!("{url}/json/version"))
            .config()
            .timeout_global(Some(Duration::from_secs(2)))
            .build()
            .call()
            .is_ok()
    };
    while !answers() {
        if Instant::now() > deadline {
            skip(&format!("no Obscura at {url}"));
            return None;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Some((bin, url))
}

/// A throwaway project on the Obscura at `url`, with a screenshot and the DOM
/// kept of a failed step.
fn project_obscura(name: &str, site: &Site, url: &str, from: &Path, files: &[&str]) -> PathBuf {
    let dir = setup_project(name, from, files);
    let site_url = format!("http://localhost:{}", site.port);
    let browser_block = format!(
        "  browser:\n    obscura:\n      browser: obscura\n      url: {url}\n      base_url: {site_url}\n      on_failure: screenshot,dom\n      find_timeout_secs: 1\n"
    );
    write_config(&dir, &site_url, &browser_block);
    dir
}

/// `bddkit <command>` in `dir`, its artifacts under `dir/artifacts`.
fn bddkit(bin: &Path, dir: &Path, args: &[&str]) -> (Option<i32>, String) {
    let out = Command::new(bin)
        .args(args)
        .args(["--config", "cfg.yaml"])
        .env("BDDKIT_ARTIFACTS_DIR", dir.join("artifacts"))
        .current_dir(dir)
        .output()
        .expect("bddkit");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.code(), text)
}

/// The first file called `name` anywhere under `dir`.
fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().find_map(|entry| {
        let path = entry.path();
        if path.is_dir() {
            find_file(&path, name)
        } else {
            (entry.file_name() == name).then_some(path)
        }
    })
}

#[test]
fn doctor_live_probes_obscura() {
    let Some((bin, url)) = obscura_stand() else {
        return;
    };
    let site = start_site();
    let dir = project_obscura(
        "obscura-doctor",
        &site,
        &url,
        &negatives(),
        &["pages.feature"],
    );
    let (code, output) = bddkit(&bin, &dir, &["doctor", "--live"]);
    assert_eq!(code, Some(0), "{output}");
    assert!(
        output.contains("browser obscura") && output.contains("probed clean"),
        "{output}"
    );
}

/// Every file called `dom-<n>.html` under `dir`, read.
fn dom_dumps(dir: &Path) -> Vec<String> {
    let mut dumps = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            dumps.extend(dom_dumps(&path));
        } else if entry.file_name().to_string_lossy().starts_with("dom-") {
            dumps.push(std::fs::read_to_string(path).expect("the dump"));
        }
    }
    dumps
}

/// Runs a project of the shared features and checks what their steps cannot:
/// the content of the dumps of one element and of the page.
fn features_pass(bin: &Path, dir: &Path, args: &[&str]) {
    let mut run = vec!["run", "--cucumber-json", "report.json"];
    run.extend(args);
    let (code, output) = bddkit(bin, dir, &run);
    assert_eq!(code, Some(0), "{output}");
    // Which files ran, with how many scenarios, in the log of a green run.
    eprintln!("{output}");
    let dumps = dom_dumps(&dir.join("artifacts"));
    assert!(
        dumps
            .iter()
            .any(|html| html.starts_with("<a ") && html.contains("data-id=\"new-order\"")),
        "no dump of the one link: {dumps:?}"
    );
    assert!(
        dumps.iter().any(|html| html.contains("<h1>Sign in</h1>")),
        "no dump of the page: {dumps:?}"
    );
}

#[test]
fn the_features_pass_on_chrome() {
    let bin = require_stand!();
    let site = start_site();
    let files = [suite::BOTH, suite::CHROME_ONLY].concat();
    let dir = project("features-chrome", &site, &root(), &files);
    features_pass(&bin, &dir, &[]);
}

#[test]
fn the_features_pass_on_obscura() {
    let Some((bin, url)) = obscura_stand() else {
        return;
    };
    let site = start_site();
    let files = [suite::BOTH, suite::OBSCURA_ONLY].concat();
    let dir = project_obscura("features-obscura", &site, &url, &root(), &files);
    features_pass(&bin, &dir, &[]);
    assert_lookups_are_quick(&dir.join("report.json"));
    assert_page_text_is_quick(&dir.join("report.json"));
}

/// Our evaluator's speed: the page holds about 6,000 elements. Every step that
/// looks up an expression read from it, the lookups of `find.rs` among them,
/// takes well under a second.
fn assert_lookups_are_quick(report: &Path) {
    let report = std::fs::read(report).expect("the report");
    let report: serde_json::Value = serde_json::from_slice(&report).expect("JSON");
    let slowest = report
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|feature| feature["elements"].as_array().into_iter().flatten())
        .flat_map(|scenario| scenario["steps"].as_array().into_iter().flatten())
        .filter(|step| {
            let name = step["name"].as_str().unwrap_or("");
            name.contains("of \"xpath=<<x>>\"")
        })
        .map(|step| step["result"]["duration"].as_u64().expect("a duration"))
        .max()
        .expect("a lookup step in the report");
    let slowest = Duration::from_nanos(slowest);
    eprintln!("slowest lookup: {slowest:?}");
    assert!(slowest < Duration::from_secs(1), "{slowest:?}");
}

/// The text of a page of about 7,000 elements takes under 2 s.
fn assert_page_text_is_quick(report: &Path) {
    let report = std::fs::read(report).expect("the report");
    let report: serde_json::Value = serde_json::from_slice(&report).expect("JSON");
    let step = report
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|feature| feature["elements"].as_array().into_iter().flatten())
        .flat_map(|scenario| scenario["steps"].as_array().into_iter().flatten())
        .find(|step| {
            step["name"]
                .as_str()
                .is_some_and(|name| name.contains("\"row 1000\""))
        })
        .expect("the step of the large page in the report");
    let took = Duration::from_nanos(step["result"]["duration"].as_u64().expect("a duration"));
    eprintln!("text of the large page: {took:?}");
    assert!(took < Duration::from_secs(2), "{took:?}");
}

/// Not a default of either browser, so that only the setting gives it.
const WINDOW: (u32, u32) = (1100, 650);

/// Runs `window.feature` with a window of `WINDOW` on the `browser` block and
/// returns the three screenshots of its last scenario.
fn window_screenshots(
    bin: &Path,
    name: &str,
    site: &Site,
    browser: &str,
    url: &str,
) -> [Vec<u8>; 3] {
    let dir = setup_project(name, &root(), &["tests/features/window.feature"]);
    let site_url = format!("http://localhost:{}", site.port);
    let (width, height) = WINDOW;
    let browser_block = format!(
        "  browser:\n    one:\n      browser: {browser}\n      url: {url}\n      base_url: {site_url}\n      window: {width}x{height}\n"
    );
    write_config(&dir, &site_url, &browser_block);
    let (code, output) = bddkit(bin, &dir, &["run"]);
    assert_eq!(code, Some(0), "{output}");
    [1, 2, 3].map(|n| {
        let file = find_file(&dir.join("artifacts"), &format!("screenshot-{n}.png"))
            .unwrap_or_else(|| panic!("no screenshot {n}: {output}"));
        std::fs::read(file).expect("the screenshot")
    })
}

/// The width and height in the header of a PNG.
fn png_size(png: &[u8]) -> (u32, u32) {
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "not a PNG");
    let number = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().expect("4 bytes"));
    (number(16), number(20))
}

#[test]
fn the_window_and_the_screenshot_on_chrome() {
    let bin = require_stand!();
    let site = start_site();
    let [plain, again, noted] =
        window_screenshots(&bin, "window-chrome", &site, "chrome", &browser_url());
    // The window of Chrome is the outer one: only the width is the page's.
    assert_eq!(png_size(&plain).0, WINDOW.0);
    assert!(plain == again, "two shots of an unchanged page differ");
    assert!(plain != noted, "the note is not in the screenshot");
}

#[test]
fn the_window_and_the_screenshot_on_obscura() {
    let Some((bin, url)) = obscura_stand() else {
        return;
    };
    let site = start_site();
    let [plain, again, noted] = window_screenshots(&bin, "window-obscura", &site, "obscura", &url);
    assert_eq!(png_size(&plain), WINDOW);
    assert!(plain == again, "two shots of an unchanged page differ");
    assert!(plain != noted, "the note is not in the screenshot");
}
