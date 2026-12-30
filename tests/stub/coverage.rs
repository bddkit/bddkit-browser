//! Every step that runs on Obscura is exercised by `tests/e2e` there: by a
//! feature that passes and, for an assertion, by a scenario that fails on
//! purpose. A step opened on CDP without them turns this red.

use std::path::Path;

use crate::cdp::ON_CDP;
use crate::take;

#[path = "../e2e/suite.rs"]
pub(crate) mod suite;

/// The e2e tests of the failing scenarios: a scenario nobody runs proves
/// nothing.
const FAILING_TESTS: &str = include_str!("../e2e/obscura_failing.rs");

pub(crate) struct Scenario {
    pub(crate) tags: Vec<String>,
    /// Each step line without its keyword, its arguments emptied.
    steps: Vec<String>,
}

/// `I check "bare"` and `^I check "(?P<field>[^"]+)"$` both become
/// `I check ""`: the patterns are regexes, and this crate has no `regex`.
/// A note step is a Cucumber expression: `{x:uint}` and the number or
/// `<<variable>>` in its place both become `#`.
fn line_shape(line: &str) -> String {
    if line.starts_with("I show a note") {
        let words = line.split(' ').map(|word| {
            let parts = word.split(',').map(|part| {
                let bare = part.trim_end_matches(':');
                let end = &part[bare.len()..];
                let number = !bare.is_empty() && bare.bytes().all(|b| b.is_ascii_digit());
                if number || (bare.starts_with("<<") && bare.ends_with(">>")) {
                    format!("#{end}")
                } else if bare == "second" || bare == "seconds" {
                    format!("second(s){end}")
                } else {
                    part.to_string()
                }
            });
            parts.collect::<Vec<_>>().join(",")
        });
        return words.collect::<Vec<_>>().join(" ");
    }
    let parts = line.split('"').enumerate();
    let kept: Vec<&str> = parts
        .map(|(i, part)| if i % 2 == 0 { part } else { "" })
        .collect();
    kept.join("\"")
}

fn pattern_shape(pattern: &str) -> String {
    if !pattern.starts_with('^') {
        let parts = pattern.split('{').enumerate();
        return parts
            .map(|(i, part)| match part.split_once('}') {
                Some((_, after)) if i > 0 => format!("#{after}"),
                _ => part.to_string(),
            })
            .collect();
    }
    let mut rest = pattern.trim_start_matches('^').trim_end_matches('$');
    let mut shape = String::new();
    while let Some((before, group)) = rest.split_once("\"(?P<") {
        let (_, after) = group.split_once(")\"").expect("a quoted group");
        shape.push_str(before);
        shape.push_str("\"\"");
        rest = after;
    }
    shape + rest
}

/// The scenarios of one feature file, a `Background` among them.
pub(crate) fn scenarios(file: &str) -> Vec<Scenario> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
    let text = std::fs::read_to_string(&path).expect("a feature of the suite");
    let mut found: Vec<Scenario> = Vec::new();
    let mut tags = Vec::new();
    for line in text.lines().map(str::trim) {
        // The host puts the tags of these on every scenario below them, which
        // this reader does not.
        if line.starts_with("Feature:") || line.starts_with("Examples:") {
            assert!(tags.is_empty(), "{file}: a tag above {line:?}");
        }
        if line.starts_with('@') {
            tags.extend(line.split_whitespace().map(|t| t[1..].to_string()));
        } else if ["Scenario", "Background"]
            .iter()
            .any(|k| line.starts_with(k))
        {
            found.push(Scenario {
                tags: std::mem::take(&mut tags),
                steps: Vec::new(),
            });
        } else if let Some((keyword, step)) = line.split_once(' ')
            && ["Given", "When", "Then", "And", "But"].contains(&keyword)
        {
            let scenario = found.last_mut().expect("a step inside a scenario");
            scenario.steps.push(line_shape(step));
        }
    }
    found
}

#[test]
fn every_step_on_obscura_has_its_e2e_scenarios() {
    let passing: Vec<String> = [suite::BOTH, suite::OBSCURA_ONLY]
        .concat()
        .into_iter()
        .flat_map(scenarios)
        .flat_map(|s| s.steps)
        .collect();
    // The last step is the one that fails: an assertion earlier in a scenario
    // passed.
    let failing: Vec<String> = scenarios(suite::OBSCURA_FAILING)
        .into_iter()
        .filter(|s| {
            s.tags
                .iter()
                .any(|t| FAILING_TESTS.contains(&format!("\"{t}\"")))
        })
        .filter_map(|mut s| s.steps.pop())
        .collect();

    let steps = take(bddkit_browser::bddkit_list_steps());
    let steps = steps.as_array().expect("an array");
    let mut uncovered = Vec::new();
    for &index in ON_CDP {
        let step = &steps[index as usize];
        let pattern = step["pattern"].as_str().or(step["expression"].as_str());
        let shape = pattern_shape(pattern.expect("a pattern"));
        if !passing.contains(&shape) {
            uncovered.push(format!("step {index} {shape}: no passing scenario"));
        }
        if step["kind"] == "assertion" && !failing.contains(&shape) {
            uncovered.push(format!("step {index} {shape}: no failing scenario"));
        }
    }
    assert!(uncovered.is_empty(), "{}", uncovered.join("\n"));
}
