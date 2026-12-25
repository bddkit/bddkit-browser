//! Mink-style element lookup: what `I follow "Sign in"` means in XPath.
//! Every lookup is a list of strategies tried in order; the first non-empty
//! answer wins. No JavaScript — everything goes through the backend's `find`.

use std::time::{Duration, Instant};

use crate::backend::{Backend, Element, Error, Strategy};

/// An XPath string literal for `s`, whatever quotes it contains.
pub fn xpath_literal(s: &str) -> String {
    if !s.contains('\'') {
        format!("'{s}'")
    } else if !s.contains('"') {
        format!("\"{s}\"")
    } else {
        let parts: Vec<String> = s.split('\'').map(|p| format!("'{p}'")).collect();
        format!("concat({})", parts.join(", \"'\", "))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lookup {
    /// For messages: `link "Sign in"`, `element "#cart"`.
    pub what: String,
    pub strategies: Vec<(Strategy, String)>,
    /// True for a named lookup (link/button/field) whose CSS strategy is the
    /// bare-text fallback, not a selector the tester wrote. There an
    /// `invalid selector` from the driver just means the text isn't valid
    /// CSS — treat it as "no match", not as a broken query. `selector()`
    /// keeps this false: its CSS comes straight from the tester, so an
    /// invalid one is their bug to see, not a wait to swallow.
    pub css_fallback_is_lenient: bool,
}

/// A `<selector>` argument: CSS by default, `xpath=…`, or `text=…` for an
/// element whose own text nodes contain the string (`body` would otherwise
/// match first).
pub fn selector(raw: &str) -> Lookup {
    let strategy = if let Some(xpath) = raw.strip_prefix("xpath=") {
        (Strategy::XPath, xpath.to_string())
    } else if let Some(text) = raw.strip_prefix("text=") {
        // Scoped to the body so `<title>` can never win.
        (
            Strategy::XPath,
            format!(
                "//body//*[text()[contains(normalize-space(.), {})]]",
                xpath_literal(text)
            ),
        )
    } else {
        (Strategy::Css, raw.to_string())
    };
    Lookup {
        what: format!("element {raw:?}"),
        strategies: vec![strategy],
        css_fallback_is_lenient: false,
    }
}

pub fn link(text: &str) -> Lookup {
    let x = xpath_literal(text);
    Lookup {
        what: format!("link {text:?}"),
        strategies: vec![
            (
                Strategy::XPath,
                format!("//a[normalize-space(.)={x} or @title={x} or @id={x} or .//img[@alt={x}]]"),
            ),
            (
                Strategy::XPath,
                format!("//a[contains(normalize-space(.), {x})]"),
            ),
            (Strategy::Css, text.to_string()),
        ],
        css_fallback_is_lenient: true,
    }
}

const BUTTON_INPUT: &str = "(@type='submit' or @type='button' or @type='reset' or @type='image')";

pub fn button(text: &str) -> Lookup {
    let x = xpath_literal(text);
    Lookup {
        what: format!("button {text:?}"),
        strategies: vec![
            (
                Strategy::XPath,
                format!(
                    "//button[normalize-space(.)={x} or @value={x} or @id={x} or @name={x} or @title={x}] \
                     | //input[{BUTTON_INPUT} and (@value={x} or @id={x} or @name={x} or @title={x})]"
                ),
            ),
            (
                Strategy::XPath,
                format!(
                    "//button[contains(normalize-space(.), {x})] | //input[{BUTTON_INPUT} and contains(@value, {x})]"
                ),
            ),
            (Strategy::Css, text.to_string()),
        ],
        css_fallback_is_lenient: true,
    }
}

/// `input` (not a button), `textarea` or `select`.
const FIELD: &str = "//*[(self::input and not(@type='submit' or @type='button' or @type='reset' or @type='image')) or self::textarea or self::select]";
const FIELD_INSIDE_LABEL: &str = ".//*[self::input or self::select or self::textarea]";

pub fn field(text: &str) -> Lookup {
    let x = xpath_literal(text);
    Lookup {
        what: format!("field {text:?}"),
        strategies: vec![
            (
                Strategy::XPath,
                format!("{FIELD}[@id={x} or @name={x} or @placeholder={x}]"),
            ),
            (
                Strategy::XPath,
                format!(
                    "{FIELD}[@id=//label[normalize-space(.)={x}]/@for] | //label[normalize-space(.)={x}]{}",
                    FIELD_INSIDE_LABEL.trim_start_matches('.')
                ),
            ),
            (
                Strategy::XPath,
                format!(
                    "{FIELD}[@id=//label[contains(normalize-space(.), {x})]/@for] | //label[contains(normalize-space(.), {x})]{}",
                    FIELD_INSIDE_LABEL.trim_start_matches('.')
                ),
            ),
            (Strategy::Css, text.to_string()),
        ],
        css_fallback_is_lenient: true,
    }
}

/// Relative to the found `select`.
pub fn option_xpath(text: &str) -> String {
    let x = xpath_literal(text);
    format!(".//option[normalize-space(.)={x} or @value={x}]")
}

/// One look: the first strategy with an answer.
pub fn find_once(backend: &Backend, lookup: &Lookup) -> Result<Option<Element>, Error> {
    for (strategy, value) in &lookup.strategies {
        match backend.find(*strategy, value) {
            Ok(Some(element)) => return Ok(Some(element)),
            Ok(None) => {}
            Err(Error::InvalidSelector(_))
                if lookup.css_fallback_is_lenient && *strategy == Strategy::Css => {}
            Err(e) => return Err(e),
        }
    }
    Ok(None)
}

/// An action's wait: poll every 100 ms up to `timeout`. This is the one
/// `sleep` in the plugin — clicking a button that is about to render is the
/// ordinary case, not the eventual one. Assertions never come here.
pub fn wait_for(
    backend: &Backend,
    lookup: &Lookup,
    timeout: Duration,
) -> Result<Option<Element>, Error> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(element) = find_once(backend, lookup)? {
            return Ok(Some(element));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xpath_literals_survive_both_kinds_of_quote() {
        assert_eq!(xpath_literal("plain"), "'plain'");
        assert_eq!(xpath_literal("it's"), "\"it's\"");
        assert_eq!(
            xpath_literal(r#"say "it's""#),
            r#"concat('say "it', "'", 's"')"#
        );
    }

    #[test]
    fn a_selector_defaults_to_css_and_honours_the_prefixes() {
        assert_eq!(
            selector("#cart").strategies,
            vec![(Strategy::Css, "#cart".to_string())]
        );
        assert_eq!(
            selector("xpath=//a[1]").strategies,
            vec![(Strategy::XPath, "//a[1]".to_string())]
        );
        let by_text = selector("text=Pay now");
        assert_eq!(by_text.strategies[0].0, Strategy::XPath);
        assert!(
            by_text.strategies[0]
                .1
                .starts_with("//body//*[text()[contains(normalize-space(.), 'Pay now')]]")
        );
    }

    #[test]
    fn named_lookups_try_exact_then_partial_then_css() {
        let l = link("Sign in");
        assert_eq!(l.strategies.len(), 3);
        assert!(l.strategies[0].1.contains("normalize-space(.)='Sign in'"));
        assert!(
            l.strategies[1]
                .1
                .contains("contains(normalize-space(.), 'Sign in')")
        );
        assert_eq!(l.strategies[2], (Strategy::Css, "Sign in".to_string()));
        assert_eq!(l.what, "link \"Sign in\"");

        let b = button("Pay");
        assert!(
            b.strategies[0].1.contains("//button[") && b.strategies[0].1.contains("@type='submit'")
        );

        let f = field("E-mail");
        assert!(f.strategies[0].1.contains("@placeholder='E-mail'"));
        assert!(
            f.strategies[1]
                .1
                .contains("//label[normalize-space(.)='E-mail']/@for")
        );
        assert!(
            f.strategies[2]
                .1
                .contains("//label[contains(normalize-space(.), 'E-mail')]")
        );
        assert_eq!(
            f.strategies.last(),
            Some(&(Strategy::Css, "E-mail".to_string()))
        );

        assert_eq!(
            option_xpath("Latvia"),
            ".//option[normalize-space(.)='Latvia' or @value='Latvia']"
        );
    }

    /// The lookup table of `tests/features/lookup.feature` runs what these
    /// functions build: the page it reads must not drift from them.
    #[test]
    fn the_lookup_page_holds_the_expressions_built_here() {
        let page = include_str!("../examples/site/static/xpath.html");
        let strategy = |l: Lookup, n: usize| l.strategies[n].1.clone();
        for xpath in [
            strategy(link("New order"), 0),
            strategy(link("New ord"), 1),
            strategy(link("Logo pic"), 0),
            strategy(button("Send"), 0),
            strategy(button("Send lat"), 1),
            strategy(button("Pay \"it's\" now"), 0),
            strategy(field("E-mail"), 0),
            strategy(field("Phone"), 1),
            strategy(field("address"), 2),
            strategy(field("Inside"), 1),
            strategy(selector("text=row 77"), 0),
            option_xpath("Latvia"),
        ] {
            let held = xpath
                .replace('&', "&amp;")
                .replace('"', "&quot;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            assert!(page.contains(&format!("content=\"{held}\"")), "{xpath}");
        }
    }
}
