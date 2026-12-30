//! Each scenario of `suite::OBSCURA_FAILING` fails for its own reason: an
//! assertion step that is always green turns its test red.

use super::{bddkit, find_file, obscura_stand, project_obscura, root, start_site, suite};

/// Runs the one scenario of `suite::OBSCURA_FAILING` tagged `tag` and checks
/// that it failed for `error`, in which `{site}` is the demo site's URL, and
/// left a DOM dump behind.
fn obscura_scenario_fails(tag: &str, error: &str) -> Option<(String, String)> {
    let (bin, url) = obscura_stand()?;
    let site = start_site();
    let dir = project_obscura(tag, &site, &url, &root(), &[suite::OBSCURA_FAILING]);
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
    let Some((output, _)) = obscura_scenario_fails(
        "step15",
        r#"the browser is on {site}/login, expected "/elsewhere""#,
    ) else {
        return;
    };
    let screenshot = output
        .lines()
        .map(str::trim)
        .find(|l| l.ends_with("screenshot-1.png"))
        .unwrap_or_else(|| panic!("no screenshot: {output}"));
    assert!(std::path::Path::new(screenshot).is_file(), "{screenshot}");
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

#[test]
fn obscura_fails_on_a_script_that_throws() {
    obscura_scenario_fails("script-throws", "Error: the widget is broken");
}

#[test]
fn obscura_fails_on_a_script_that_does_not_parse() {
    obscura_scenario_fails("script-syntax", "SyntaxError: ");
}

#[test]
fn obscura_fails_on_a_rejected_promise() {
    obscura_scenario_fails("script-rejects", "Error: the request failed");
}

#[test]
fn obscura_fails_on_a_circular_result() {
    obscura_scenario_fails("script-circular", "Converting circular structure to JSON");
}

/// What a script that returns a part of the page is told.
const NO_ELEMENTS: &str = "return its text or an attribute";

#[test]
fn obscura_fails_on_an_element_as_a_script_result() {
    obscura_scenario_fails("script-element", NO_ELEMENTS);
}

#[test]
fn obscura_fails_on_an_element_inside_a_script_result() {
    obscura_scenario_fails("script-element-inside", NO_ELEMENTS);
}

#[test]
fn obscura_fails_on_the_window_as_a_script_result() {
    obscura_scenario_fails("script-window", NO_ELEMENTS);
}

#[test]
fn obscura_fails_on_a_list_of_elements_as_a_script_result() {
    obscura_scenario_fails("script-list", NO_ELEMENTS);
}

#[test]
fn obscura_fails_on_a_bigint_as_a_script_result() {
    obscura_scenario_fails("script-bigint", "Do not know how to serialize a BigInt");
}

#[test]
fn obscura_fails_on_an_error_in_the_console() {
    obscura_scenario_fails(
        "step29",
        "1 error(s) in the browser console:\n[javascript] Error: inline boom",
    );
}

#[test]
fn obscura_fails_on_a_request_that_was_not_sent() {
    obscura_scenario_fails("step30-method", r#"no DELETE request to "/login" yet"#);
    obscura_scenario_fails("step30-path", r#"no GET request to "/nowhere" yet"#);
}

#[test]
fn obscura_fails_on_another_status() {
    obscura_scenario_fails(
        "step31",
        r#"the last GET request to "/login" answered 200, expected 500"#,
    );
}

/// What a step that asks for the status of the login's redirect is told.
const REDIRECTED: &str = r#"the POST request to "/login" was redirected to "/dashboard"; Obscura does not tell the status of a redirect"#;

#[test]
fn obscura_fails_on_the_status_of_a_redirected_request() {
    obscura_scenario_fails("step31-redirected", REDIRECTED);
    obscura_scenario_fails("step28-redirected", REDIRECTED);
}

/// Obscura reports a redirected `fetch` another way than a navigation.
#[test]
fn obscura_fails_on_the_status_of_a_redirected_fetch() {
    obscura_scenario_fails(
        "step31-fetch-redirected",
        r#"the POST request to "/network/post" was redirected to "/network/landing""#,
    );
}
