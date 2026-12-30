//! `suite::UNCAUGHT`: each way a page fails is exactly one error in the
//! console, with the page's own words.

use std::path::Path;

use super::{
    bddkit, bddkit_bin, browser_is_up, browser_url, obscura_stand, project, project_obscura, root,
    skip, start_site, suite,
};

/// What the error of each case says.
const SAYS: &[(&str, &str)] = &[
    ("inline", "inline boom"),
    ("syntax", "SyntaxError"),
    ("timer", "timer boom"),
    ("frame", "frame boom"),
    ("listener", "listener boom"),
    ("microtask-error", "microtask boom"),
    ("microtask-string", "bare microtask"),
    ("rejection-error", "rejection boom"),
    ("rejection-string", "bare rejection"),
    ("async", "async boom"),
    ("module", "module boom"),
    ("inserted-module", "the order service said HTTP 404"),
    ("import", "/errors.js/nowhere"),
    ("worker", "worker boom"),
    ("console", "console boom"),
    ("pending", "pending boom"),
];

/// Runs the feature and reads from the report what the last step of each
/// scenario said, keyed by the case the scenario ends on.
fn check(bin: &Path, dir: &Path) {
    let (code, output) = bddkit(bin, dir, &["run", "--cucumber-json", "report.json"]);
    assert_eq!(code, Some(1), "{output}");
    let report = std::fs::read(dir.join("report.json")).expect("the report");
    let report: serde_json::Value = serde_json::from_slice(&report).expect("JSON");
    let scenarios = report[0]["elements"].as_array().expect("scenarios");
    let mut seen = Vec::new();
    let mut wrong = Vec::new();
    for scenario in scenarios {
        let steps = scenario["steps"].as_array().expect("steps");
        let case = steps
            .iter()
            .filter_map(|s| s["name"].as_str()?.split_once("\"/errors/"))
            .map(|(_, rest)| rest.trim_end_matches('"'))
            .next_back()
            .expect("a step that opens a case");
        seen.push(case.to_string());
        let says = SAYS
            .iter()
            .find(|(name, _)| *name == case)
            .unwrap_or_else(|| panic!("no expectation for {case}"))
            .1;
        let error = steps.last().expect("a step")["result"]["error_message"]
            .as_str()
            .unwrap_or("passed");
        if !error.contains("\n1 error(s) in the browser console:\n") || !error.contains(says) {
            wrong.push(format!("{case}: {error}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
    for (name, _) in SAYS {
        assert!(seen.iter().any(|s| s == name), "{name} did not run");
    }
}

#[test]
fn each_failure_is_one_console_error_on_chrome() {
    let bin = require_stand!();
    let site = start_site();
    let dir = project("uncaught-chrome", &site, &root(), &[suite::UNCAUGHT]);
    check(&bin, &dir);
}

#[test]
fn each_failure_is_one_console_error_on_obscura() {
    let Some((bin, url)) = obscura_stand() else {
        return;
    };
    let site = start_site();
    let dir = project_obscura("uncaught-obscura", &site, &url, &root(), &[suite::UNCAUGHT]);
    check(&bin, &dir);
}
