//! A click as a user's: the look at the element, three mouse events, and one
//! more round trip.

use serde_json::{Value, json};

use super::Cdp;
use super::elements::{STALE, VISIBLE};
use crate::backend::{Element, Error};

/// The body of the look before a click; it asks `displayed` of `VISIBLE`.
const CLICK: &str = include_str!("click.js");

/// Takes back the box `CLICK` gave: the `style` attribute as it was. If the
/// page has written to it since, only `display` goes back, and only while it
/// is still ours; 0.2.9 reports the priority as a part of the value.
const UNSTYLE: &str = "function unstyle(had, wrote, display, priority) {
  if (this.getAttribute('style') === wrote) {
    if (had === null) this.removeAttribute('style');
    else this.setAttribute('style', had);
  } else if (/^inline-block/.test(this.style.getPropertyValue('display'))) {
    this.style.setProperty('display', display, priority);
    if (had === null && !this.getAttribute('style')) this.removeAttribute('style');
  }
}";

const DOING: &str = "clicking the element";

impl Cdp {
    /// Clicks what a user would reach. A navigation the click started has
    /// loaded on return; one the page starts later is not waited for.
    pub fn click(&self, element: &Element) -> Result<(), Error> {
        let look = format!(
            "function aimClick() {{ if (!this.isConnected) return null;\n{VISIBLE}\n{CLICK}\n}}"
        );
        let aim = self.read(element, DOING, &look, &[])?;
        let refused = aim["error"].as_str().map(|e| format!("cannot click {e}"));
        let unselectable = aim["unselectable"]
            .as_str()
            .map(|e| format!("cannot select from {e}"));
        let outcome = match refused.or(unselectable) {
            Some(error) => Err(Error::Failed(error)),
            None if aim["disabled"] == true => Ok(false),
            None if aim["chosen"] == true => Ok(true),
            None => self.press(&aim["x"], &aim["y"]).map(|()| true),
        };
        // Only now: Obscura looks for the target on every mouse event.
        let restored = self.unstyle(element, &aim["restore"]);
        let clicked = outcome?;
        restored?;
        // A command sent after a click that started a navigation is answered
        // on the new page, once it has loaded.
        if clicked {
            self.round_trip().map_err(Error::Failed)?;
        }
        Ok(())
    }

    fn press(&self, x: &Value, y: &Value) -> Result<(), Error> {
        for kind in ["mouseMoved", "mousePressed", "mouseReleased"] {
            // A move with a button down is a drag to the page.
            let button = if kind == "mouseMoved" { "none" } else { "left" };
            let params = json!({"type": kind, "x": x, "y": y, "button": button, "clickCount": 1});
            self.call("Input.dispatchMouseEvent", &params)
                .map_err(Error::Failed)?;
        }
        Ok(())
    }

    /// Runs `UNSTYLE` with what the look saved; `null` when it gave no style.
    fn unstyle(&self, element: &Element, saved: &Value) -> Result<(), Error> {
        let Some(saved) = saved.as_array() else {
            return Ok(());
        };
        let arguments: Vec<Value> = saved.iter().map(|a| json!({"value": a})).collect();
        let params = json!({"functionDeclaration": UNSTYLE, "arguments": arguments});
        match self.on_element(element, DOING, params) {
            // The click opened another page, and the handle went with this one.
            Err(e) if e.to_string().ends_with(STALE) => Ok(()),
            result => result.map(drop),
        }
    }
}
