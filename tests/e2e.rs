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
        std::fs::copy(from.join(file), dir.join("features").join(file)).expect("copy");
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
    let files: Vec<&str> = names.iter().map(String::as_str).collect();
    let dir = project_managed("managed", &site, &examples(), &files);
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

/// A throwaway project on the Obscura at `url`, with only the DOM dumped on a
/// failed step: a screenshot is not there yet.
fn project_obscura(name: &str, site: &Site, url: &str, file: &str) -> PathBuf {
    let dir = setup_project(name, &negatives(), &[file]);
    let site_url = format!("http://localhost:{}", site.port);
    let browser_block = format!(
        "  browser:\n    obscura:\n      browser: obscura\n      url: {url}\n      base_url: {site_url}\n      on_failure: dom\n      find_timeout_secs: 1\n"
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
fn the_obscura_page_steps_pass_against_the_demo_site() {
    let Some((bin, url)) = obscura_stand() else {
        return;
    };
    let site = start_site();
    let dir = project_obscura("obscura-pages", &site, &url, "obscura_pages.feature");
    let (code, output) = bddkit(&bin, &dir, &["run"]);
    assert_eq!(code, Some(0), "{output}");
    let dom = find_file(&dir.join("artifacts"), "dom-1.html")
        .unwrap_or_else(|| panic!("no DOM dump: {output}"));
    let html = std::fs::read_to_string(dom).expect("the dump");
    assert!(html.contains("<h1>Sign in</h1>"), "{html}");
}

/// Runs the one scenario of `obscura_failing.feature` tagged `tag` and checks
/// that it failed for `error`, in which `{site}` is the demo site's URL, and
/// left a DOM dump behind.
fn obscura_scenario_fails(tag: &str, error: &str) -> Option<(String, String)> {
    let (bin, url) = obscura_stand()?;
    let site = start_site();
    let dir = project_obscura(tag, &site, &url, "obscura_failing.feature");
    let (code, output) = bddkit(&bin, &dir, &["run", "--tag", tag]);
    assert_eq!(code, Some(1), "{output}");
    let error = error.replace("{site}", &format!("http://localhost:{}", site.port));
    assert!(output.contains(&error), "no {error:?} in:\n{output}");
    let dom = find_file(&dir.join("artifacts"), "dom-1.html")
        .unwrap_or_else(|| panic!("no DOM dump: {output}"));
    Some((output, std::fs::read_to_string(dom).expect("the dump")))
}

#[test]
fn obscura_fails_to_open_an_address_nothing_listens_on() {
    let Some((output, _)) =
        obscura_scenario_fails("step0", "cannot open http://127.0.0.1:1/: Page.navigate: ")
    else {
        return;
    };
    // Not some other refusal, such as a block on private addresses.
    assert!(output.contains("Connection refused"), "{output}");
}

#[test]
fn obscura_fails_on_the_wrong_url() {
    obscura_scenario_fails(
        "step15",
        r#"the browser is on {site}/login, expected "/elsewhere""#,
    );
}

#[test]
fn obscura_fails_on_the_wrong_title() {
    obscura_scenario_fails(
        "step16",
        r#"the title is "Sign in — bddkit demo", expected "Sign out""#,
    );
}

#[test]
fn obscura_fails_on_text_that_is_not_on_the_page() {
    obscura_scenario_fails("step17", r#"the page does not contain "No such words""#);
}

#[test]
fn obscura_fails_on_text_that_is_on_the_page() {
    obscura_scenario_fails("step18", r#"the page contains "Sign in""#);
}

#[test]
fn obscura_fails_to_read_an_attribute_of_a_missing_element() {
    obscura_scenario_fails("no-element", r##"no element "#nope" found within 1s"##);
}

#[test]
fn obscura_fails_on_a_missing_attribute() {
    obscura_scenario_fails(
        "no-attribute",
        r#"the element has no attribute "data-nope""#,
    );
}

#[test]
fn obscura_fails_on_an_xpath_that_does_not_parse() {
    obscura_scenario_fails(
        "bad-xpath",
        r#"SyntaxError: unexpected end in XPath "//a[""#,
    );
}

#[test]
fn obscura_fails_on_an_xpath_that_finds_an_attribute() {
    obscura_scenario_fails(
        "xpath-attribute",
        r#"SyntaxError: the first match is not an element in XPath "//input/@name""#,
    );
}

#[test]
fn obscura_fails_on_a_css_selector_that_does_not_parse() {
    obscura_scenario_fails("bad-css", "Failed to parse selector 'a['");
}

#[test]
fn obscura_fails_to_dump_a_missing_element() {
    obscura_scenario_fails("no-dump", r##"no element "#nope" on the page"##);
}

#[test]
fn doctor_live_probes_obscura() {
    let Some((bin, url)) = obscura_stand() else {
        return;
    };
    let site = start_site();
    let dir = project_obscura("obscura-doctor", &site, &url, "obscura_pages.feature");
    let (code, output) = bddkit(&bin, &dir, &["doctor", "--live"]);
    assert_eq!(code, Some(0), "{output}");
    assert!(
        output.contains("browser obscura") && output.contains("probed clean"),
        "{output}"
    );
}

/// Runs `lookup.feature` and checks what its steps cannot: the dump of one
/// element.
fn lookup_table_passes(bin: &Path, dir: &Path) {
    let (code, output) = bddkit(bin, dir, &["run", "--cucumber-json", "report.json"]);
    assert_eq!(code, Some(0), "{output}");
    let dom = find_file(&dir.join("artifacts"), "dom-1.html")
        .unwrap_or_else(|| panic!("no DOM dump: {output}"));
    let html = std::fs::read_to_string(dom).expect("the dump");
    assert!(
        html.starts_with("<a ") && html.contains("data-id=\"new-order\""),
        "{html}"
    );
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

#[test]
fn the_lookup_table_passes_on_chrome() {
    let bin = require_stand!();
    let site = start_site();
    let dir = project("lookup-chrome", &site, &negatives(), &["lookup.feature"]);
    lookup_table_passes(&bin, &dir);
}

#[test]
fn the_lookup_table_passes_on_obscura() {
    let Some((bin, url)) = obscura_stand() else {
        return;
    };
    let site = start_site();
    let dir = project_obscura("lookup-obscura", &site, &url, "lookup.feature");
    lookup_table_passes(&bin, &dir);
    assert_lookups_are_quick(&dir.join("report.json"));
}

#[test]
fn reading_elements_passes_on_chrome() {
    let bin = require_stand!();
    let site = start_site();
    let dir = project("read-chrome", &site, &negatives(), &["read.feature"]);
    let (code, output) = bddkit(&bin, &dir, &["run"]);
    assert_eq!(code, Some(0), "{output}");
}

#[test]
fn reading_elements_passes_on_obscura() {
    let Some((bin, url)) = obscura_stand() else {
        return;
    };
    let site = start_site();
    let dir = project_obscura("read-obscura", &site, &url, "read.feature");
    let (code, output) = bddkit(&bin, &dir, &["run", "--cucumber-json", "report.json"]);
    assert_eq!(code, Some(0), "{output}");
    assert_page_text_is_quick(&dir.join("report.json"));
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

#[test]
fn obscura_fails_on_transformed_text_that_is_on_the_page() {
    obscura_scenario_fails("transformed", r#"the page contains "SIGN IN""#);
}

#[test]
fn obscura_fails_to_read_the_text_of_a_missing_element() {
    obscura_scenario_fails("step12", r##"no element "#nope" found within 1s"##);
}

#[test]
fn obscura_fails_on_text_an_element_does_not_show() {
    obscura_scenario_fails(
        "step19",
        r##"element "#secret" does not contain "SECRET": its text is """##,
    );
}

#[test]
fn obscura_fails_on_text_an_element_shows() {
    obscura_scenario_fails(
        "step20",
        r##"element "#upper" contains "SIGN IN": its text is "SIGN IN as Guest""##,
    );
}

#[test]
fn obscura_fails_on_a_hidden_element_that_should_be_visible() {
    obscura_scenario_fails("step21", r##"element "#collapsed" is not visible"##);
}

#[test]
fn obscura_fails_on_a_visible_element_that_should_not_be() {
    obscura_scenario_fails("step22", r##"element "#beside-image" is visible"##);
}

#[test]
fn obscura_fails_on_the_wrong_field_value() {
    obscura_scenario_fails(
        "step23",
        r#"field "Name" holds "typed by the page", expected "from the attribute""#,
    );
}

#[test]
fn obscura_fails_on_an_unticked_checkbox() {
    obscura_scenario_fails("step24", r#"field "Terms" is unchecked"#);
}

#[test]
fn obscura_fails_on_a_ticked_checkbox() {
    obscura_scenario_fails("step25", r#"field "News" is checked"#);
}

#[test]
fn obscura_fails_on_the_shadow_text_of_a_hidden_host() {
    obscura_scenario_fails(
        "shadow-gone",
        r##"element "#shadow-gone" does not contain "SECRET": its text is """##,
    );
}

#[test]
fn clicks_pass_on_chrome() {
    let bin = require_stand!();
    let site = start_site();
    let dir = project("click-chrome", &site, &negatives(), &["click.feature"]);
    let (code, output) = bddkit(&bin, &dir, &["run"]);
    assert_eq!(code, Some(0), "{output}");
}

#[test]
fn clicks_pass_on_obscura() {
    let Some((bin, url)) = obscura_stand() else {
        return;
    };
    let site = start_site();
    let dir = project_obscura("click-obscura", &site, &url, "click.feature");
    let (code, output) = bddkit(&bin, &dir, &["run"]);
    assert_eq!(code, Some(0), "{output}");
}

#[test]
fn obscura_fails_to_follow_a_boxless_link_under_a_banner() {
    let error = r#"<a> is covered by <div class="notice banner">"#;
    let Some((_, dom)) = obscura_scenario_fails("step2", error) else {
        return;
    };
    // The dump is taken after the box was given and taken back.
    assert!(!dom.contains("inline-block"), "{dom}");
}

#[test]
fn obscura_fails_to_press_a_covered_button() {
    obscura_scenario_fails(
        "step3",
        r#"<button> is covered by <div id="banner" class="cookie banner">"#,
    );
}

#[test]
fn obscura_fails_to_click_an_element_without_a_size() {
    obscura_scenario_fails("step4", r#"<div id="zero" class="zero"> has no size"#);
}

#[test]
fn obscura_fails_to_check_a_hidden_checkbox() {
    obscura_scenario_fails(
        "step7",
        r#"<input id="hidden-box" class="gone"> is not displayed"#,
    );
}

#[test]
fn obscura_fails_to_uncheck_a_hidden_checkbox() {
    obscura_scenario_fails(
        "step8",
        r#"<input id="hidden-ticked" class="gone"> is not displayed"#,
    );
}

#[test]
fn obscura_fails_to_press_a_button_that_is_not_displayed() {
    obscura_scenario_fails("not-shown", r#"<button class="gone"> is not displayed"#);
}

#[test]
fn obscura_fails_to_follow_a_missing_link() {
    obscura_scenario_fails("no-link", r#"no link "Nowhere" found within 1s"#);
}

#[test]
fn obscura_fails_to_press_a_missing_button() {
    obscura_scenario_fails("no-button", r#"no button "Nothing" found within 1s"#);
}

#[test]
fn obscura_fails_to_check_a_missing_field() {
    obscura_scenario_fails("no-field", r#"no field "Nobody" found within 1s"#);
}

#[test]
fn obscura_fails_to_follow_a_link_behind_a_modal_dialog() {
    obscura_scenario_fails("modal", r#"<a> is covered by <dialog id="modal">"#);
}

#[test]
fn obscura_fails_to_press_a_button_in_an_inert_form() {
    obscura_scenario_fails("inert", "<button> is inside an inert <form>");
}

/// A refused field got no event at all: the checks come before the clear.
fn nothing_is_typed(failed: Option<(String, String)>) {
    if let Some((_, dom)) = failed {
        assert!(dom.contains(">decoys[]<"), "{dom}");
    }
}

/// Runs `files` of `tests/features` on Chrome.
fn passes_on_chrome(name: &str, files: &[&str]) {
    let bin = require_stand!();
    let site = start_site();
    let dir = project(name, &site, &negatives(), files);
    let (code, output) = bddkit(&bin, &dir, &["run"]);
    assert_eq!(code, Some(0), "{output}");
}

fn passes_on_obscura(name: &str, file: &str) {
    let Some((bin, url)) = obscura_stand() else {
        return;
    };
    let site = start_site();
    let dir = project_obscura(name, &site, &url, file);
    let (code, output) = bddkit(&bin, &dir, &["run"]);
    assert_eq!(code, Some(0), "{output}");
}

#[test]
fn filling_a_form_passes_on_chrome() {
    passes_on_chrome("fill-chrome", &["fill.feature", "fill_chrome.feature"]);
}

#[test]
fn filling_a_form_passes_on_obscura() {
    passes_on_obscura("fill-obscura", "fill.feature");
}

#[test]
fn the_obscura_only_ways_of_filling_a_form_pass() {
    passes_on_obscura("fill-only-obscura", "fill_obscura.feature");
}

#[test]
fn obscura_fails_to_fill_a_disabled_field() {
    nothing_is_typed(obscura_scenario_fails(
        "fill-disabled",
        r#"cannot fill in <input id="disabled">: it is disabled"#,
    ));
}

#[test]
fn obscura_fails_to_fill_a_field_of_a_disabled_fieldset() {
    nothing_is_typed(obscura_scenario_fails(
        "fill-fieldset",
        r#"cannot fill in <input id="in-fieldset">: it is disabled"#,
    ));
}

#[test]
fn obscura_fails_to_fill_a_read_only_field() {
    nothing_is_typed(obscura_scenario_fails(
        "fill-readonly",
        r#"cannot fill in <input id="read-only">: it is read-only"#,
    ));
}

#[test]
fn obscura_fails_to_fill_a_hidden_field() {
    nothing_is_typed(obscura_scenario_fails(
        "fill-hidden",
        r#"cannot fill in <input id="hidden-field" class="gone">: it is not displayed"#,
    ));
}

#[test]
fn obscura_fails_to_fill_in_a_checkbox() {
    obscura_scenario_fails(
        "fill-checkbox",
        r#"cannot fill in <input id="box">: it is a checkbox, which takes no text"#,
    );
}

#[test]
fn obscura_fails_to_fill_a_contenteditable() {
    obscura_scenario_fails(
        "fill-editable",
        r#"cannot fill in <div id="rich">: typing into a contenteditable is not supported on obscura"#,
    );
}

#[test]
fn obscura_fails_to_select_a_missing_option() {
    obscura_scenario_fails("no-option", r#"no option "Nope" in field "options""#);
}

#[test]
fn obscura_fails_to_select_a_disabled_option() {
    obscura_scenario_fails(
        "option-disabled",
        r#"cannot select from <select id="options">: the option is disabled"#,
    );
}

#[test]
fn obscura_fails_to_select_an_option_of_a_disabled_group() {
    obscura_scenario_fails(
        "group-disabled",
        r#"cannot select from <select id="options">: the option is disabled"#,
    );
}

#[test]
fn obscura_fails_to_select_from_a_disabled_select() {
    obscura_scenario_fails(
        "select-disabled",
        r#"cannot select from <select id="disabled-select">: it is disabled"#,
    );
}

#[test]
fn obscura_fails_to_select_from_a_hidden_select() {
    obscura_scenario_fails(
        "select-hidden",
        r#"cannot select from <select id="hidden-select" class="gone">: it is not displayed"#,
    );
}

#[test]
fn obscura_fails_to_attach_a_file_to_a_text_field() {
    obscura_scenario_fails("not-a-file", "Node is not a file input element");
}
