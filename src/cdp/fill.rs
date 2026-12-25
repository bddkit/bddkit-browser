//! Typing as a user's, key by key, and putting a file into a file input.
//! Obscura sends no `change` for a text field, so the step sends it itself.

use serde_json::{Value, json};

use super::Cdp;
use super::elements::{CONNECTED, STALE, VISIBLE, element_error};
use crate::backend::{Element, Error};

/// The body of the look before typing; it asks `displayed` of `VISIBLE`.
const FILL: &str = include_str!("fill.js");

/// The page may have dropped the focus on hearing of the clear.
const REFOCUS: &str = "function focusField() {
  if (!this.isConnected) return null;
  this.focus();
  return [this.localName === 'textarea'];
}";

const CHANGE: &str = "function sendChange() {
  return this.isConnected ? [this.dispatchEvent(new Event('change', {bubbles: true}))] : null;
}";

const FILLING: &str = "filling in the field";

/// The punctuation of a US keyboard: both characters of a key, its `code` and
/// its `windowsVirtualKeyCode`.
const PUNCTUATION: [(&str, &str, u32); 11] = [
    (";:", "Semicolon", 186),
    ("=+", "Equal", 187),
    (",<", "Comma", 188),
    ("-_", "Minus", 189),
    (".>", "Period", 190),
    ("/?", "Slash", 191),
    ("`~", "Backquote", 192),
    ("[{", "BracketLeft", 219),
    ("\\|", "Backslash", 220),
    ("]}", "BracketRight", 221),
    ("'\"", "Quote", 222),
];

/// The `code` and `windowsVirtualKeyCode` of the key that types `c`; without
/// the second the page sees `keyCode` 0. `None` for a character no key of a US
/// keyboard has.
fn physical(c: char) -> Option<(String, u32)> {
    if c.is_ascii_alphabetic() {
        let upper = c.to_ascii_uppercase();
        return Some((format!("Key{upper}"), u32::from(upper)));
    }
    let digit = c.to_digit(10).or_else(|| {
        let shifted = ")!@#$%^&*(".find(c)?;
        u32::try_from(shifted).ok()
    });
    if let Some(digit) = digit {
        return Some((format!("Digit{digit}"), u32::from('0') + digit));
    }
    if c == ' ' {
        return Some(("Space".to_string(), 32));
    }
    PUNCTUATION
        .iter()
        .find(|(typed, ..)| typed.contains(c))
        .map(|&(_, code, virtual_code)| (code.to_string(), virtual_code))
}

impl Cdp {
    /// Refuses what takes no text, as `WebDriver` does, then focuses the field
    /// and empties it.
    pub fn clear(&self, element: &Element) -> Result<(), Error> {
        let look = format!(
            "function clearField() {{ if (!this.isConnected) return null;\n{VISIBLE}\n{FILL}\n}}"
        );
        match self.read(element, FILLING, &look, &[])?["error"].as_str() {
            Some(error) => Err(Error::Failed(format!("cannot fill in {error}"))),
            None => Ok(()),
        }
    }

    /// Types `text` into the field `clear` focused. A line break is Enter. The
    /// `change` goes out at the end, and in an `input` before an Enter too: a
    /// form that was submitted has no field left to send it on. A field the
    /// typing itself removed gets none, and that is no error.
    pub fn send_keys(&self, element: &Element, text: &str) -> Result<(), Error> {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let textarea = self.read(element, FILLING, REFOCUS, &[])? == true;
        // The clear was a change already.
        let mut changed = true;
        let mut submitted = false;
        for c in text.chars() {
            if c != '\n' {
                self.type_char(c)?;
                changed = true;
            } else if textarea {
                self.enter()?;
                changed = true;
            } else {
                if changed {
                    self.change(element)?;
                    changed = false;
                }
                self.enter()?;
                submitted = true;
                // As after a click: a submit has loaded on return.
                self.round_trip().map_err(Error::Failed)?;
            }
        }
        if !changed {
            return Ok(());
        }
        match self.change(element) {
            // The typing itself took the field away: a code field that submits
            // on its last digit, a textarea that submits on Enter.
            Err(e) if !text.is_empty() && !submitted && e.to_string().ends_with(STALE) => Ok(()),
            result => result,
        }
    }

    fn change(&self, element: &Element) -> Result<(), Error> {
        self.read(element, FILLING, CHANGE, &[]).map(drop)
    }

    fn type_char(&self, c: char) -> Result<(), Error> {
        let mut key = json!({"key": c.to_string()});
        if let Some((code, virtual_code)) = physical(c) {
            key["code"] = json!(code);
            key["windowsVirtualKeyCode"] = json!(virtual_code);
        }
        self.stroke(key, Some(c))
    }

    fn enter(&self) -> Result<(), Error> {
        let key = json!({"key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13});
        self.stroke(key, None)
    }

    /// One key, down with the text it types and up.
    fn stroke(&self, mut key: Value, text: Option<char>) -> Result<(), Error> {
        key["type"] = json!("keyUp");
        let up = key.clone();
        key["type"] = json!("keyDown");
        if let Some(c) = text {
            key["text"] = json!(c.to_string());
        }
        for params in [key, up] {
            self.call("Input.dispatchKeyEvent", &params)
                .map_err(Error::Failed)?;
        }
        Ok(())
    }

    /// Obscura reads the file itself, and refuses without `--allow-file-access`
    /// or for an element that is no file input.
    pub fn attach_file(&self, element: &Element, path: &str) -> Result<(), Error> {
        let doing = "attaching the file";
        let look = json!({"functionDeclaration": CONNECTED});
        // `DOM.setFileInputFiles` answers for a removed element too.
        if self.on_element(element, doing, look)? != true {
            return Err(Error::Failed(format!("{doing}: {STALE}")));
        }
        let params = json!({"objectId": element.id, "files": [path]});
        self.call("DOM.setFileInputFiles", &params)
            .map_err(|e| element_error(doing, e))?;
        // The page's handler may have left the page.
        self.round_trip().map_err(Error::Failed)
    }
}
