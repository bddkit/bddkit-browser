//! Which features `tests/e2e` runs on which browser: the one place where the
//! two differ. The coverage test of the stub suite reads it too, so a step
//! counts only in a feature that really runs.

/// The same files on Chrome and on Obscura; only the `browser` resource
/// differs.
pub const BOTH: &[&str] = &[
    "examples/features/login.feature",
    "examples/features/forms.feature",
    "examples/features/notes.feature",
    "examples/features/evidence.feature",
    "examples/features/console.feature",
    "examples/features/order.feature",
    "tests/features/network.feature",
    "tests/features/lookup.feature",
    "tests/features/read.feature",
    "tests/features/click.feature",
    "tests/features/fill.feature",
    "tests/features/pages.feature",
    "tests/features/reset.feature",
    "tests/features/script.feature",
    // What must not fail step 29.
    "tests/features/quiet.feature",
];

#[allow(dead_code, reason = "the stub suite does not read it")]
pub const CHROME_ONLY: &[&str] = &[
    // A date is typed in the order of the browser's locale there.
    "tests/features/fill_chrome.feature",
    // What Obscura does not have to show: caches, service workers, a new tab.
    "tests/features/reset_tabs.feature",
];

pub const OBSCURA_ONLY: &[&str] = &[
    // One scenario for each difference in filling a form:
    // - a date is typed as the field holds it, not in the locale's order;
    // - `change` follows each Enter and the end of the step, where Chrome
    //   waits for the field to lose focus;
    // - so a textarea and a `change` field send it without losing focus;
    // - an option chosen again stays chosen in a multiple select, where
    //   WebDriver's click takes it back;
    // - a tracked field hears that it was emptied, which WebDriver's clear
    //   hides from it;
    // - a select sends `input` and `change`, Chrome only `change`.
    "tests/features/fill_obscura.feature",
    // A function or symbol result stores nothing, an `undefined` member is
    // left out and a `Date` is its ISO string.
    "tests/features/script_obscura.feature",
    // What Obscura does not report, so step 29 passes where Chrome fails it.
    "tests/features/unseen_obscura.feature",
    // Where Obscura shows the final status of a redirected request.
    "tests/features/network_obscura.feature",
    // Capitalized text after an apostrophe and outside Latin, which the
    // versions of Chrome read differently.
    "tests/features/read_obscura.feature",
    // The rows of the first table of docs/obscura.md, with the tagged
    // scenarios of the files above.
    "tests/features/differs_obscura.feature",
];

/// Every scenario fails at step 29, on both browsers, run by a test of its own.
#[allow(dead_code, reason = "the stub suite does not read it")]
pub const UNCAUGHT: &str = "tests/features/uncaught.feature";

/// One scenario for each way a step fails on purpose, each run by its own test.
pub const OBSCURA_FAILING: &str = "tests/features/obscura_failing.feature";
