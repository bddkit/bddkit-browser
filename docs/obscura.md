# Checked on Obscura 0.3.0

The differences between `browser: obscura` and Chrome that a scenario can see. Obscura is its own engine: use it for the fast run and Chrome for the final check. The list was made against Chrome 159 and its scenarios were run against Chrome 131.

Each row of the first table has an id. A scenario tagged with that id asserts what Obscura does, and runs on Obscura only. When a new version of Obscura changes the behaviour, the scenario fails: remove the row and the scenario, or correct both. `diff-change-on-blur` and `diff-tracked-field` come from how the plugin types on Obscura, so their scenarios change only with the plugin. `tests/stub/differences.rs` fails when a row has no scenario or a tag has no row. Some lines of the other two sections are pinned by untagged scenarios, which the test does not track.

## A scenario passes though the application is broken

| Id | On Obscura |
|---|---|
| `diff-websocket` | A `WebSocket` reports `open` with no server behind it. |
| `diff-eventsource` | An `EventSource` reports `open` for an address that answers 404. |
| `diff-constraints` | A form with an empty `required` field (a hidden one too), a bad `type=email` value or a value against `pattern` is submitted. |
| `diff-check-validity` | `checkValidity()` and `reportValidity()` are always `true` and `validity.valueMissing` is `false`, so a page that validates through them accepts everything. |
| `diff-csp` | Content-Security-Policy is not applied, from the header or from a `<meta>` tag: `script-src`, `img-src`, `connect-src`, `form-action`. |
| `diff-integrity` | Subresource Integrity is not checked: a script with a wrong `integrity` runs. |
| `diff-mime` | `X-Content-Type-Options: nosniff` and the MIME type of a module script are ignored. |
| `diff-frame-options` | `X-Frame-Options: DENY` is ignored: the frame loads and runs its scripts. |
| `diff-sandbox` | An `<iframe sandbox src>` runs its scripts. |
| `diff-popover` | A closed `[popover]` is painted: `should be visible` and `page should contain` pass before it is opened. |
| `diff-hidden-content` | A click on a button inside `hidden=until-found` or `content-visibility: hidden` content passes. |
| `diff-collapse` | `visibility: collapse` counts as visible, and its text as page text. |
| `diff-svg-area` | An SVG child and an `<area>` are never displayed, so `should not be visible` passes on them. |
| `diff-contents` | A `display: contents` element is clicked. |
| `diff-modals` | With two modal dialogs a click in the lower one passes. A modal dialog inside a shadow root does not block the page behind it. |
| `diff-custom-element` | A click on a custom element without a `display` of its own can land beside the control in its shadow tree and pass. |
| `diff-maxlength` | `maxlength` is not enforced. |
| `diff-typed-fields` | Number, date and time fields take any text. |
| `diff-inert` | A field in an `[inert]` form takes text. |
| `diff-enter` | Enter in a field submits a form that has two fields and no submit button. |
| `diff-change-on-blur` | A text field gets its `change` at the end of the fill step, without losing focus. |
| `diff-tracked-field` | Emptying a field whose value a framework tracks (React and the like) is heard by the page. WebDriver's clear is not heard. |
| `diff-details` | `<details name>` groups are not exclusive: the first panel stays open. |
| `diff-blank-target` | `target=_blank`, of a link or a form, opens in the same tab, and the next steps run on the new page. |
| `diff-failed-navigation` | A click that leads to a dead address, a bare 403 or 500 or a redirect loop leaves the old page, and the click passes. |
| `diff-service-worker` | `navigator.serviceWorker.register()` resolves for a script that does not exist. |
| `diff-permissions` | Geolocation is granted without a prompt, a clipboard write succeeds and a clipboard read returns an empty string. |
| `diff-silent-listener` | A throw in a listener of `XMLHttpRequest`, `FileReader` or `AbortSignal` is not in the console. |
| `diff-silent-observer` | A throw in an `IntersectionObserver` or `ResizeObserver` callback is not in the console. |
| `diff-silent-module` | A syntax error or a missing export in a module of the HTML is not in the console. |
| `diff-silent-iframe` | A throw or a syntax error in a script of an iframe is not in the console. |
| `diff-silent-replaced` | A page that replaces `console.error` also silences the throws in its timers and event listeners. |
| `diff-redirect-image` | A redirected image shows only its own address, with the final status. |
| `diff-redirect-script` | A redirected `<script src>` of the HTML shows only its own address, with the final status. |
| `diff-redirect-method` | A `POST` answered 307 shows its final address as a `GET`, though the `POST` was sent again. |

## A scenario fails though the application works

Typing, selects and forms:

- A date is typed as the field holds it (`2026-12-25`), not in the order of the browser's locale (`12252026`).
- A tab in a value is typed as text and does not move the focus.
- Choosing an already chosen option of a multiple select keeps it. WebDriver removes it.
- Reset buttons do nothing. `form.reset()` from a script works.
- `event.submitter` is missing and `new FormData(form, submitter)` ignores the button, so a form handled by script loses the pressed button.
- `formaction` on a button is ignored.
- Enter submits without the name and value of the default button.
- There is no `keypress` event, so a mask built on it lets every character in.
- `<form method=dialog>` is sent as an ordinary form: the page reloads and the `close` event is lost.
- `FormData` has no value of a form-associated custom element.
- `autofocus` does not focus.
- `execCommand` does nothing, so a rich text editor cannot be driven.
- For the page's own scripts, `option.selected = true` on a second option of a single select, after another was set the same way, leaves the first one selected.

Navigation and waiting:

- A navigation from a zero-delay timer or a quick `fetch` after a click is not always waited for.
- After a click an iframe is not waited for, nor an image slower than about 2 s.
- A chain of more than about 10 script navigations stops on the way, as in a long sign-on handover.
- `javascript:` links do nothing.
- A download, a CSV or a 204 answer replaces the page.
- `<meta http-equiv=refresh>` is not followed.
- Going back rebuilds the page: typed values are lost.
- A hanging image or script holds the page for 30 s and the step then passes. Chrome waits 300 s.
- `window.open()` opens nothing and returns `null`.

Elements and text:

- An element larger than the scroller around it fails as covered.
- The text of a shadow tree of a `display: none` host is empty.
- `button` and `select` inherit `text-transform`, so their text reads in the transformed case.
- `text-transform: capitalize` follows Chrome 159: `o'neil` reads `O'neil`, and a letter outside Latin stays lowercase. Chrome 131 reads `O'Neil` and capitalizes such a letter.
- `option:checked` ignores the live choice, and `:disabled` misses a field of a disabled `fieldset`.
- A click on an SVG child or an `<area>` fails as not displayed.
- A closed or dismissed `[popover]` stays visible, so `should not be visible` fails.
- The `following` and `preceding` XPath axes are slow over many context nodes.
- A `dir=rtl` scroller ignores a negative `scrollLeft`.

What the engine does not have:

- WebSocket and EventSource messages never arrive, and a `fetch` stream comes in one piece at the end.
- No `transitionend` or `animationend`: CSS transitions jump to the end, and an element removed on `transitionend` stays.
- No Cache Storage and no service workers.
- No video or audio, and no WebGL.
- `isSecureContext`, `DragEvent`, `DataTransfer`, view transitions, WebAuthn, `PaymentRequest` and `command`/`commandfor` are missing.
- No `storage` event between documents, and a `SharedWorker` never answers.
- An iframe whose `src` is a `blob:` URL stays empty.
- The time zone is `Europe/Berlin` whatever the machine has. `OBSCURA_TIMEZONE` sets it.

Scripts and the window:

- `I execute the script` stores nothing for a function or a symbol, leaves out a member that is `undefined` and writes a `Date` as its ISO string. Chrome stores `{}`, `null` and `{}`.
- `arguments` as the result is stored as an object, not an array, and an empty `NodeList` of an iframe as `{"length":0}`.
- `window` sets the viewport. On Chrome it is the outer window, so the page is lower there.

Console and network:

- An error that `preventDefault()` or `window.onerror` handles is still reported.
- A rejection that gets its handler in a zero-delay timer is reported.
- `sendBeacon`, `<link rel=preload>` and `<video>` send nothing, and `sendBeacon` still returns `true`.
- The `GET` that follows a redirect to the same address is not recorded.
- A form redirected to an address that refuses the connection shows one failed request, with no status and no sign of the redirect.
- The addresses in the middle of a redirect chain of a navigation are not recorded, a redirected stylesheet or module of the HTML appears only under its final address, and preflights are not reported.

## A step refuses

- Typing into a `contenteditable` fails.
- Choosing a disabled option, an option of a disabled group or an option of a disabled select fails. On Chrome a disabled option passes without being chosen.
- The selectors `:invalid`, `:valid`, `:required`, `:optional`, `:read-only`, `:read-write`, `:default`, `:in-range`, `:user-invalid`, `:autofill`, `:defined`, `:target`, `:placeholder-shown`, `:lang()`, `:dir()`, `:open`, `:modal` and `:nth-child(... of ...)` are refused.
- Attaching a file needs `obscura serve --allow-file-access`. The path has to exist where Obscura runs.
- A host on localhost or a private network needs `--allow-private-network`.
- The config refuses `capabilities`, `headless`, `record: true` and `https://` or `wss://` endpoints.
- A self-signed certificate fails the step, and there is no switch to accept it. A private CA works through `SSL_CERT_FILE`.
- A page that takes more than 30 s fails. `OBSCURA_NAV_TIMEOUT_MS` raises the limit.
- Opening a bare 403, 429 or 500 is an error. Chrome shows its error page and the step passes.
- A script that returns a `BigInt`, a string with a lone surrogate or plain data with a numeric `nodeType` and a string `nodeName` fails.
