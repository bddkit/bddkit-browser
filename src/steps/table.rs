//! The step table. The index of a step in the list is its identity: append,
//! never reorder.

use serde_json::Value;

use crate::note;

pub struct Step {
    pub pattern: &'static str,
    pub kind: &'static str,
    /// An assertion that passes on absence or on a mismatch.
    pub negative: bool,
    /// A step that only reads a value or records evidence and checks nothing.
    pub utility: bool,
    pub description: &'static str,
}

pub const STEPS: &[Step] = &[
    Step {
        pattern: r#"^I am on "(?P<path>[^"]+)"$"#,
        kind: "action",
        negative: false,
        utility: false,
        description: "opens a path under base_url, or an absolute URL as is",
    },
    Step {
        pattern: r"^I reload the page$",
        kind: "action",
        negative: false,
        utility: false,
        description: "reloads the current page",
    },
    Step {
        pattern: r#"^I follow "(?P<link>[^"]+)"$"#,
        kind: "action",
        negative: false,
        utility: false,
        description: "clicks a link by its text, title, id or image alt, then by CSS",
    },
    Step {
        pattern: r#"^I press "(?P<button>[^"]+)"$"#,
        kind: "action",
        negative: false,
        utility: false,
        description: "clicks a button by its text, value, id, name or title, then by CSS",
    },
    Step {
        pattern: r#"^I click on "(?P<selector>[^"]+)"$"#,
        kind: "action",
        negative: false,
        utility: false,
        description: "clicks any element by CSS, xpath= or text=",
    },
    Step {
        pattern: r#"^I fill in "(?P<field>[^"]+)" with "(?P<value>[^"]*)"$"#,
        kind: "action",
        negative: false,
        utility: false,
        description: "clears and types into a field found by label, name, id or placeholder, then by CSS",
    },
    Step {
        pattern: r#"^I select "(?P<option>[^"]+)" from "(?P<field>[^"]+)"$"#,
        kind: "action",
        negative: false,
        utility: false,
        description: "picks an option by its text or value in a select field",
    },
    Step {
        pattern: r#"^I check "(?P<field>[^"]+)"$"#,
        kind: "action",
        negative: false,
        utility: false,
        description: "ticks a checkbox if it is not ticked",
    },
    Step {
        pattern: r#"^I uncheck "(?P<field>[^"]+)"$"#,
        kind: "action",
        negative: false,
        utility: false,
        description: "unticks a checkbox if it is ticked",
    },
    Step {
        pattern: r#"^I attach the file "(?P<path>[^"]+)" to "(?P<field>[^"]+)"$"#,
        kind: "action",
        negative: false,
        utility: false,
        description: "sets a file input to a file, path relative to the workspace directory; the browser must be able to see it",
    },
    Step {
        pattern: r#"^I execute the script "(?P<js>[^"]+)"$"#,
        kind: "action",
        negative: false,
        utility: false,
        description: "runs JavaScript in the page; the return value becomes <<script_result>>",
    },
    Step {
        pattern: r"^I execute the script:$",
        kind: "action",
        negative: false,
        utility: false,
        description: "runs the doc string as JavaScript in the page; the return value becomes <<script_result>>",
    },
    Step {
        pattern: r#"^I read the "(?P<selector>[^"]+)" element text as "(?P<name>[^"]+)"$"#,
        kind: "action",
        negative: false,
        utility: true,
        description: "stores an element's rendered text in a variable",
    },
    Step {
        pattern: r#"^I read the "(?P<attr>[^"]+)" attribute of "(?P<selector>[^"]+)" as "(?P<name>[^"]+)"$"#,
        kind: "action",
        negative: false,
        utility: true,
        description: "stores an element's attribute in a variable; a missing attribute fails",
    },
    Step {
        pattern: r"^I take a screenshot$",
        kind: "action",
        negative: false,
        utility: true,
        description: "writes a PNG of the page as screenshot-<n>.png into the artifacts directory",
    },
    Step {
        pattern: r#"^I should be on "(?P<path>[^"]+)"$"#,
        kind: "assertion",
        negative: false,
        utility: false,
        description: "the current URL's path and query (or the whole absolute URL) equal this",
    },
    Step {
        pattern: r#"^the page title should be "(?P<text>[^"]*)"$"#,
        kind: "assertion",
        negative: false,
        utility: false,
        description: "the document title equals this exactly",
    },
    Step {
        pattern: r#"^the page should contain "(?P<text>[^"]+)"$"#,
        kind: "assertion",
        negative: false,
        utility: false,
        description: "the rendered text of the page contains this",
    },
    Step {
        pattern: r#"^the page should not contain "(?P<text>[^"]+)"$"#,
        kind: "assertion",
        negative: true,
        utility: false,
        description: "the rendered text of the page does not contain this",
    },
    Step {
        pattern: r#"^the "(?P<selector>[^"]+)" element should contain "(?P<text>[^"]*)"$"#,
        kind: "assertion",
        negative: false,
        utility: false,
        description: "the element exists and its rendered text contains this",
    },
    Step {
        pattern: r#"^the "(?P<selector>[^"]+)" element should not contain "(?P<text>[^"]*)"$"#,
        kind: "assertion",
        negative: true,
        utility: false,
        description: "the element exists and its rendered text does not contain this",
    },
    Step {
        pattern: r#"^the "(?P<selector>[^"]+)" element should be visible$"#,
        kind: "assertion",
        negative: false,
        utility: false,
        description: "the element exists and is displayed",
    },
    Step {
        pattern: r#"^the "(?P<selector>[^"]+)" element should not be visible$"#,
        kind: "assertion",
        negative: true,
        utility: false,
        description: "the element is absent or not displayed",
    },
    Step {
        pattern: r#"^the "(?P<field>[^"]+)" field should contain "(?P<value>[^"]*)"$"#,
        kind: "assertion",
        negative: false,
        utility: false,
        description: "the field's value equals this exactly",
    },
    Step {
        pattern: r#"^the "(?P<field>[^"]+)" checkbox should be checked$"#,
        kind: "assertion",
        negative: false,
        utility: false,
        description: "the checkbox is ticked",
    },
    Step {
        pattern: r#"^the "(?P<field>[^"]+)" checkbox should be unchecked$"#,
        kind: "assertion",
        negative: true,
        utility: false,
        description: "the checkbox is not ticked",
    },
    Step {
        pattern: r"^I dump the browser console$",
        kind: "action",
        negative: false,
        utility: true,
        description: "writes the scenario's console entries as console.json into the artifacts directory",
    },
    Step {
        pattern: r"^I dump the network log$",
        kind: "action",
        negative: false,
        utility: true,
        description: "writes the scenario's requests (method, URL, status, headers, timings — no bodies) as network.json",
    },
    Step {
        pattern: r#"^I read the status of the last request to "(?P<path>[^"]+)" as "(?P<name>[^"]+)"$"#,
        kind: "action",
        negative: false,
        utility: true,
        description: "stores the HTTP status of the most recent request whose path starts with this",
    },
    Step {
        pattern: r"^the browser console should have no errors$",
        kind: "assertion",
        negative: true,
        utility: false,
        description: "no console.error and no uncaught exception since the scenario started",
    },
    Step {
        pattern: r#"^the browser should have sent a "(?P<method>[A-Z]+)" request to "(?P<path>[^"]+)"$"#,
        kind: "assertion",
        negative: false,
        utility: false,
        description: "some request of the scenario has this method and a path starting with this",
    },
    Step {
        pattern: r#"^the last request to "(?P<path>[^"]+)" should have status "(?P<code>\d+)"$"#,
        kind: "assertion",
        negative: false,
        utility: false,
        description: "the most recent request whose path starts with this has completed with this status",
    },
    Step {
        pattern: r"^I dump the DOM$",
        kind: "action",
        negative: false,
        utility: true,
        description: "writes the page's serialized HTML as dom-<n>.html into the artifacts directory; shadow roots and iframe contents are not in it",
    },
    Step {
        pattern: r#"^I dump the DOM of "(?P<selector>[^"]+)"$"#,
        kind: "action",
        negative: false,
        utility: true,
        description: "writes one element's outerHTML as dom-<n>.html; the element must be there already, the step never waits",
    },
];

/// Index of the first note step: `note::STEPS` follow `STEPS` in the list.
pub(super) const NOTE_FIRST: u32 = 34;
const _: () = assert!(STEPS.len() == NOTE_FIRST as usize);

/// `STEPS` first, then the Cucumber-expression steps of `note::STEPS`: the
/// index of a step is its place in this list.
pub fn steps_json() -> String {
    let regex = STEPS.iter().map(|s| ("pattern", s));
    let expressions = note::STEPS.iter().map(|s| ("expression", s));
    let steps: Vec<Value> = regex
        .chain(expressions)
        .map(|(key, s)| serde_json::json!({key: s.pattern, "group": "browser", "kind": s.kind, "negative": s.negative, "utility": s.utility, "description": s.description}))
        .collect();
    Value::Array(steps).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utility_marks_exactly_the_steps_that_only_read_or_record() {
        let steps: Vec<Value> = serde_json::from_str(&steps_json()).expect("JSON");
        let marked: Vec<usize> = (0..steps.len())
            .filter(|&i| {
                steps[i]["utility"]
                    .as_bool()
                    .expect("every step says `utility`")
            })
            .collect();
        assert_eq!(marked, [12, 13, 14, 26, 27, 28, 32, 33]);
    }

    #[test]
    fn every_step_is_anchored_named_and_of_a_known_kind() {
        let steps: Vec<Value> = serde_json::from_str(&steps_json()).expect("JSON");
        assert_eq!(
            steps.len(),
            39,
            "phase 1 declares 26 steps, task 11 adds 6, issue 96 adds 2, issue 42 adds 5 expressions; append, never reorder"
        );
        for (i, s) in steps.iter().enumerate().take(NOTE_FIRST as usize) {
            let p = s["pattern"].as_str().expect("pattern");
            assert!(
                p.starts_with('^') && p.ends_with('$'),
                "step {i} is not anchored: {p}"
            );
            assert!(
                !p.contains("(["),
                "step {i} has an unnamed capture group: {p}"
            );
            assert!(
                !p.contains("(\\d"),
                "step {i} has an unnamed capture group: {p}"
            );
            assert!(
                matches!(s["kind"].as_str(), Some("action" | "assertion")),
                "step {i}"
            );
            assert_eq!(s["group"], "browser");
        }
    }

    #[test]
    fn exactly_the_negative_assertions_are_marked() {
        let steps: Vec<Value> = serde_json::from_str(&steps_json()).expect("JSON");
        let mut negative = Vec::new();
        for s in &steps {
            if s["negative"].as_bool().expect("every step says `negative`") {
                assert_eq!(s["kind"], "assertion", "{}", s["pattern"]);
                negative.push(s["pattern"].as_str().expect("pattern"));
            }
        }
        assert_eq!(
            negative,
            [
                r#"^the page should not contain "(?P<text>[^"]+)"$"#,
                r#"^the "(?P<selector>[^"]+)" element should not contain "(?P<text>[^"]*)"$"#,
                r#"^the "(?P<selector>[^"]+)" element should not be visible$"#,
                r#"^the "(?P<field>[^"]+)" checkbox should be unchecked$"#,
                r"^the browser console should have no errors$",
            ]
        );
    }
}
