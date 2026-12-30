//! `docs/obscura.md` and the scenarios say the same thing: each row of its
//! first table has a scenario that runs on Obscura only, tagged with the row's
//! id, and each such tag has a row.

use std::collections::BTreeSet;
use std::path::Path;

use crate::coverage::{scenarios, suite};

const PREFIX: &str = "diff-";

/// The ids in the first column of the table of the first section.
fn rows() -> BTreeSet<String> {
    let text = include_str!("../../docs/obscura.md");
    let first = text.split("\n## ").nth(1).expect("a first section");
    let mut ids = BTreeSet::new();
    // The header and the line under it are not rows.
    let table = first.lines().filter(|line| line.starts_with('|'));
    for line in table.skip(2) {
        let id = line.strip_prefix("| `").and_then(|l| l.split_once('`'));
        let Some((id, _)) = id else {
            panic!("a row without an id: {line}");
        };
        assert!(id.starts_with(PREFIX), "not an id: {id}");
        assert!(ids.insert(id.to_string()), "two rows: {id}");
    }
    assert!(!ids.is_empty(), "no rows in the first section");
    ids
}

/// Every `.feature` of the repository, as `suite` names them.
fn features() -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    ["tests/features", "examples/features"]
        .into_iter()
        .flat_map(|dir| {
            std::fs::read_dir(root.join(dir))
                .expect("a features directory")
                .map(move |entry| {
                    let name = entry.expect("an entry").file_name();
                    format!("{dir}/{}", name.to_str().expect("a UTF-8 name"))
                })
        })
        .collect()
}

#[test]
fn every_dangerous_difference_has_its_row_and_its_scenario() {
    let mut tagged = BTreeSet::new();
    for file in features() {
        for tag in scenarios(&file).into_iter().flat_map(|s| s.tags) {
            if tag.starts_with(PREFIX) {
                assert!(
                    suite::OBSCURA_ONLY.contains(&file.as_str()),
                    "@{tag} in {file}, which does not run on Obscura only"
                );
                tagged.insert(tag);
            }
        }
    }
    let rows = rows();
    let unpinned: Vec<&String> = rows.difference(&tagged).collect();
    let unlisted: Vec<&String> = tagged.difference(&rows).collect();
    assert!(
        unpinned.is_empty() && unlisted.is_empty(),
        "rows without a scenario: {unpinned:?}\nscenarios without a row: {unlisted:?}"
    );
}
