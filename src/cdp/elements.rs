//! Elements of the page. A handle is the remote `objectId`, not a node number:
//! after a navigation the browser no longer knows the id, while a number could
//! name another element of the new page.

use serde_json::{Value, json};

use super::{Cdp, string};
use crate::backend::{Element, Error, Strategy};

/// Our own `XPath`, because Obscura's answers with the wrong element.
const XPATH: &str = include_str!("xpath.js");

/// `displayed(element)`, by `WebDriver`'s rules.
pub(super) const VISIBLE: &str = include_str!("visible.js");

/// `textOf(element)`, the text as rendered; it asks `displayed` of `VISIBLE`.
const TEXT: &str = include_str!("text.js");

/// The group of every handle, released together at a scenario's reset.
const HANDLES: &str = "bddkit";

pub(super) const STALE: &str = "stale element: it is no longer on the page";

/// `WebDriver`'s "Get Element Attribute", as `[value]`; `null` for a removed
/// element, which Obscura still answers for. The boolean names are those
/// `ChromeDriver` answers `true` for.
const ATTRIBUTE: &str = "function(name) {
  if (!this.isConnected) return null;
  const booleans = ['allowfullscreen', 'allowpaymentrequest', 'async', 'autofocus', 'autoplay', 'checked', 'compact', 'complete', 'controls', 'declare', 'default', 'defaultchecked', 'defaultselected', 'defer', 'disabled', 'ended', 'formnovalidate', 'hidden', 'indeterminate', 'iscontenteditable', 'ismap', 'itemscope', 'loop', 'multiple', 'muted', 'nohref', 'nomodule', 'noresize', 'noshade', 'novalidate', 'nowrap', 'open', 'paused', 'playsinline', 'pubdate', 'readonly', 'required', 'reversed', 'scoped', 'seamless', 'seeking', 'selected', 'truespeed', 'willvalidate'];
  if (booleans.includes(name.toLowerCase())) return [this.hasAttribute(name) ? 'true' : null];
  return [this.getAttribute(name)];
}";

/// `WebDriver`'s "Is Element Selected".
const SELECTED: &str = "function isSelected() {
  if (!this.isConnected) return null;
  if (this.localName === 'option') return [this.selected];
  return [this.localName === 'input' && ['checkbox', 'radio'].includes(this.type) && this.checked];
}";

/// The live property, not the attribute.
const PROPERTY: &str = "function readProperty(name) {
  return this.isConnected ? [this[name] ?? null] : null;
}";

pub(super) const CONNECTED: &str = "function() { return this.isConnected; }";

/// What a command about a handle that means nothing any more reads as.
pub(super) fn element_error(doing: &str, error: String) -> Error {
    if error.contains("Could not find object with given id") {
        Error::Failed(format!("{doing}: {STALE}"))
    } else {
        Error::Failed(error)
    }
}

/// The handle in the reply to a lookup; `None` when it found nothing.
fn found(reply: &Value) -> Result<Option<Element>, Error> {
    if let Some(details) = reply.get("exceptionDetails") {
        let exception = &details["exception"];
        let thrown = exception["description"]
            .as_str()
            .or_else(|| details["text"].as_str())
            .unwrap_or("the script threw");
        // The first line: the rest is the stack of our own script.
        let thrown = thrown.lines().next().unwrap_or(thrown).to_string();
        return Err(if exception["className"] == "SyntaxError" {
            Error::InvalidSelector(thrown)
        } else {
            Error::Failed(thrown)
        });
    }
    Ok(reply["result"]["objectId"]
        .as_str()
        .map(|id| Element { id: id.to_string() }))
}

impl Cdp {
    /// One look over the document, or from `within` down.
    pub fn find(
        &self,
        using: Strategy,
        value: &str,
        within: Option<&Element>,
    ) -> Result<Option<Element>, Error> {
        let element = match within {
            None => self.find_in_document(using, value)?,
            Some(within) => self.find_within(within, using, value)?,
        };
        // Obscura answers `null` for a selector that does not parse.
        if element.is_none() && using == Strategy::Css {
            self.check_css(value)?;
        }
        Ok(element)
    }

    fn find_in_document(&self, using: Strategy, value: &str) -> Result<Option<Element>, Error> {
        let value = json!(value);
        let expression = match using {
            Strategy::Css => format!("document.querySelector({value})"),
            // The expression first: a failure dump cuts a long command short.
            Strategy::XPath => {
                format!("((x, find) => find(x, document))({value}, {XPATH}\n)")
            }
        };
        let params = json!({"expression": expression, "objectGroup": HANDLES});
        found(
            &self
                .call("Runtime.evaluate", &params)
                .map_err(Error::Failed)?,
        )
    }

    fn find_within(
        &self,
        element: &Element,
        using: Strategy,
        value: &str,
    ) -> Result<Option<Element>, Error> {
        let look = match using {
            Strategy::Css => "this.querySelector(value)".to_string(),
            Strategy::XPath => format!("({XPATH}\n)(value, this)"),
        };
        let doing = "looking inside the element";
        let params = json!({
            "objectId": element.id,
            "objectGroup": HANDLES,
            "functionDeclaration":
                format!("function(value) {{ return this.isConnected ? {look} : 'stale'; }}"),
            "arguments": [{"value": value}],
        });
        let reply = self
            .call("Runtime.callFunctionOn", &params)
            .map_err(|e| element_error(doing, e))?;
        if reply["result"]["value"] == "stale" {
            return Err(Error::Failed(format!("{doing}: {STALE}")));
        }
        found(&reply)
    }

    /// Asks the one command that refuses a bad selector. Its node number is not
    /// used: an element that has appeared since is found by the next look.
    fn check_css(&self, selector: &str) -> Result<(), Error> {
        let document = self
            .call("DOM.getDocument", &json!({"depth": 0}))
            .map_err(Error::Failed)?;
        let params = json!({"nodeId": document["root"]["nodeId"], "selector": selector});
        match self.call("DOM.querySelector", &params) {
            Ok(_) => Ok(()),
            Err(e) if e.contains("Failed to parse selector") => Err(Error::InvalidSelector(e)),
            Err(e) => Err(Error::Failed(e)),
        }
    }

    /// The value of `function` run on `element`.
    pub(super) fn on_element(
        &self,
        element: &Element,
        doing: &str,
        mut params: Value,
    ) -> Result<Value, Error> {
        params["objectId"] = json!(element.id);
        params["returnByValue"] = json!(true);
        let mut reply = self
            .call("Runtime.callFunctionOn", &params)
            .map_err(|e| element_error(doing, e))?;
        // Throws: `found` reads an exception the same way.
        found(&reply)?;
        Ok(reply["result"]["value"].take())
    }

    /// What `declaration` says about `element`: it answers `[value]`, or
    /// `null` for a removed element, which Obscura still answers for.
    pub(super) fn read(
        &self,
        element: &Element,
        doing: &str,
        declaration: &str,
        arguments: &[Value],
    ) -> Result<Value, Error> {
        let arguments: Vec<Value> = arguments.iter().map(|a| json!({"value": a})).collect();
        let params = json!({"functionDeclaration": declaration, "arguments": arguments});
        match self.on_element(element, doing, params)?.get_mut(0) {
            Some(value) => Ok(value.take()),
            None => Err(Error::Failed(format!("{doing}: {STALE}"))),
        }
    }

    /// The text as rendered; `""` for an element that is not displayed.
    pub fn text(&self, element: &Element) -> Result<String, Error> {
        let declaration = format!(
            "function readText() {{ if (!this.isConnected) return null;\n{VISIBLE}\n{TEXT}\nreturn [textOf(this)]; }}"
        );
        let text = self.read(element, "reading the text", &declaration, &[])?;
        Ok(text.as_str().unwrap_or_default().to_string())
    }

    /// The text of the body as rendered; `None` when there is no body.
    pub fn page_text(&self) -> Result<Option<String>, String> {
        let text = self.evaluate(&format!(
            "document.body ? (function readText() {{\n{VISIBLE}\n{TEXT}\nreturn textOf(this); }}).call(document.body) : null"
        ))?;
        match text {
            Value::Null => Ok(None),
            Value::String(text) => Ok(Some(text)),
            other => Err(format!("Runtime.evaluate: the text of the page is {other}")),
        }
    }

    pub fn displayed(&self, element: &Element) -> Result<bool, Error> {
        let declaration = format!(
            "function isDisplayed() {{ if (!this.isConnected) return null;\n{VISIBLE}\nreturn [displayed(this)]; }}"
        );
        let doing = "checking that the element is visible";
        Ok(self.read(element, doing, &declaration, &[])? == true)
    }

    pub fn selected(&self, element: &Element) -> Result<bool, Error> {
        let doing = "checking that the element is selected";
        Ok(self.read(element, doing, SELECTED, &[])? == true)
    }

    pub fn property(&self, element: &Element, name: &str) -> Result<Value, Error> {
        let doing = format!("reading the property {name:?}");
        self.read(element, &doing, PROPERTY, &[json!(name)])
    }

    /// The attribute, not the property; a boolean one that is present reads
    /// `true`.
    pub fn attribute(&self, element: &Element, name: &str) -> Result<Option<String>, Error> {
        let doing = format!("reading the attribute {name:?}");
        let params = json!({"functionDeclaration": ATTRIBUTE, "arguments": [{"value": name}]});
        match self.on_element(element, &doing, params)?.get(0) {
            Some(value) => Ok(value.as_str().map(str::to_string)),
            None => Err(Error::Failed(format!("{doing}: {STALE}"))),
        }
    }

    pub fn outer_html(&self, element: &Element) -> Result<String, Error> {
        let doing = "reading the DOM of the element";
        let params = json!({"functionDeclaration": CONNECTED});
        // `DOM.getOuterHTML` answers for a removed element too.
        if self.on_element(element, doing, params)? != true {
            return Err(Error::Failed(format!("{doing}: {STALE}")));
        }
        let reply = self
            .call("DOM.getOuterHTML", &json!({"objectId": element.id}))
            .map_err(|e| element_error(doing, e))?;
        string(&reply, "outerHTML").map_err(Error::Failed)
    }

    /// Lets the browser forget every handle given out so far.
    pub fn release_elements(&self) -> Result<(), String> {
        self.call(
            "Runtime.releaseObjectGroup",
            &json!({"objectGroup": HANDLES}),
        )
        .map(drop)
    }
}
