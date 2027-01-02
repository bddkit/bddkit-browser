# bddkit-browser

A `bddkit` plugin that drives a real browser, headless or visible, over WebDriver, or [Obscura](#obscura) over CDP, so a `.feature` file can click through a UI in the same scenario as the steps of the other plugins, such as the HTTP and database steps of the `api` and `db` plugins. Resource group: `browser`.

## Building

```bash
cargo build --release
```

The library is written to `target/release/`.

## Installing

Tested against `bddkit` 0.8.3 (the version `ci.yml` pins for the end-to-end jobs); the examples and the tests need 0.7.0 or newer. The example suite also needs the `api` plugin (`bddkit plugin install api`). `bddkit plugin install browser` installs a release, and `bddkit plugin install` with no name installs every plugin a config with `resources.browser` needs. For a build of your own, point a plugin lock file at the built library, in one of:

- `<directory of the --config file>/.bddkit/plugins.yaml` (project scope, takes precedence)
- `~/.config/bddkit/plugins.yaml` (user scope)

```yaml
# .bddkit/plugins.yaml
plugin:
  - name: browser
    path: ../../bddkit-browser/target/release/libbddkit_browser.so
```

- `name` must equal the plugin's manifest name, `browser`.
- `path` is absolute, or **relative to the lock file's own directory** (`.bddkit/`, not the project root, and not the current working directory).
- **`~` is not expanded** in `path` — a `~/...` path reaches `dlopen` verbatim and fails with a confusing "no such file".

## Configuring an instance

Declare one or more named instances under `resources.browser` in the ordinary `bddkit` config. Two modes, chosen by whether `url` is set:

- **Remote mode** — the browser already runs somewhere else: a Selenium Grid, a `selenium/standalone-*` container, a vendor cloud, an `obscura serve`. Point `url` at it.
- **Managed mode** — omit `url` and the plugin brings its own browser and matching driver through [Selenium Manager](https://github.com/SeleniumHQ/selenium_manager_artifacts) (the same tool Selenium's own language bindings use), starts the driver itself on a free port, and stops it when the instance closes. Unix only, and not for Obscura.

```yaml
resources:
  browser:
    chrome:                            # remote mode
      browser: chrome
      url: http://localhost:4444
      base_url: http://localhost:3000
      # optional:
      # headless: false                  (default true; or drive it from an env var: headless: ${BROWSER_HEADLESS:-true})
      # window: 1280x800                 (default; the outer window, on Obscura the viewport)
      # find_timeout_secs: 5             (default; 0 disables the wait)
      # on_failure: screenshot,console   (default: screenshot,console,network; add dom for the page source; "none" writes nothing)
      # note: {text: auto, background: auto, x: 16, y: 16}   (default; `auto` picks a dark or light backing from the page under the note, any CSS colour overrides it)
      # capabilities: {}                 (raw WebDriver capabilities merged on top of what the plugin builds; see Reset)
    firefox:                           # managed mode: no url
      browser: firefox
      base_url: http://localhost:3000
      # optional, managed mode only:
      # version: stable                  (default; also beta, nightly, esr, or a major version such as "131"; exclusive with browser_path)
      # browser_path: /usr/bin/firefox   (use this installed browser, download only its driver; exclusive with version)
      # offline: false                   (default; true never downloads, fails if the cache does not already hold the browser and driver)
      # cache_dir: ~/.cache/bddkit/plugins/browser  (default)
      # proxy: http://proxy:3128         (for the downloads)
      # mirror_url: https://...          (mirror for browser and driver downloads, for networks that cannot reach Google, Mozilla and GitHub)
default_browser: chrome
```

| Key | Type | Required | Default |
|---|---|---|---|
| `browser` | string | yes | — (`chrome`, `firefox`, `edge` or `obscura`) |
| `protocol` | string | no | `cdp` for `obscura`, `webdriver` for the others; no other pair is accepted |
| `url` | string | no | none — set for remote mode, the WebDriver or CDP endpoint to connect to; omit for managed mode. Required for `obscura` |
| `token` | string | no | none; `obscura` only, sent as `Authorization: Bearer <token>` |
| `version` | string | no | `stable` — managed mode only; exclusive with `browser_path` |
| `browser_path` | string | no | none — managed mode only; exclusive with `version` |
| `offline` | boolean | no | `false` — managed mode only |
| `cache_dir` | string | no | `~/.cache/bddkit/plugins/browser` — managed mode only |
| `proxy` | string | no | none — managed mode only |
| `mirror_url` | string | no | none — managed mode only |
| `base_url` | string | no | none — required for a relative `I am on` / `I should be on` |
| `headless` | boolean | no | `true`; refused with `obscura` |
| `window` | string | no | `1280x800`; the size of the outer window, on `obscura` of the viewport |
| `find_timeout_secs` | number | no | `5` |
| `on_failure` | string | no | `screenshot,console,network` |
| `capabilities` | mapping | no | `{}`; refused with `obscura` |
| `note` | mapping | no | `{text: auto, background: auto, x: 16, y: 16}`; see On-page notes |
| `record` | boolean | no | `false`; remote mode only, not with `obscura`, see Session video |
| `video` | mapping | no | none; required with `record: true`, see Session video |

The plugin marks these values as secret: `token`, `video.s3.secret_key` and every value under `video.headers`. `bddkit` also masks what its own privacy rules find in any config, such as the password of a URL with credentials (see [Privacy](https://github.com/bddkit/bddkit/blob/main/docs/privacy.md) in the host documentation). No other key is masked by the plugin.

**One instance is one browser.** If your suite drives more than one, declare several instances and switch between them with `I use "<name>" browser`, the same way `I use "<name>" api` switches API resources.

`selenium-manager` itself — the binary managed mode runs — comes from `$BDDKIT_SELENIUM_MANAGER` if set (a development override), then `PATH`, then a file kept beside the plugin library, which is where a release archive of this plugin puts it. See `examples/README.md`'s Managed mode section for a worked example.

## Checking a configuration

```bash
bddkit resource fields browser --config suite.yaml
```

prints the key table above from the plugin's own manifest, without opening this file.

```bash
bddkit doctor --config suite.yaml --live
```

opens one session per declared instance, reads back the browser's name and version, and closes it — proving the endpoint is reachable and the capabilities are accepted before the first scenario runs.

## Obscura

[Obscura](https://github.com/h4ckf0r0day/obscura) is a lightweight headless browser. `browser: obscura` drives it over CDP, the Chrome DevTools Protocol. Every step in the table below runs on it, with the same text; a few values and selectors differ, such as how a date is typed ([docs/obscura.md](docs/obscura.md)). This plugin is tested with Obscura 0.3.0, with no promise about later versions.

Use Obscura for the fast run and Chrome for the final check. WebSocket, server-sent events, Content-Security-Policy and the browser's own form validation cannot be tested on Obscura: a scenario can pass although the application is broken. [docs/obscura.md](docs/obscura.md) lists the known differences.

Start Obscura before the run; the plugin does not download or start it:

```bash
obscura serve --host 127.0.0.1 --port 9222 --allow-private-network --allow-file-access
```

- `--allow-private-network`: without it Obscura does not open a site on `localhost` or on a private network.
- `--allow-file-access`: without it `I attach the file` fails. Obscura reads the file from its own file system, so the path has to exist where Obscura runs.

Then point an instance at it:

```yaml
resources:
  browser:
    obscura:
      browser: obscura
      url: http://127.0.0.1:9222       # resolved through /json/version; a ws:// endpoint is used as is
      base_url: http://localhost:3000
      # token: my-endpoint-token       # sent as "Authorization: Bearer ...", for an endpoint that asks for one
default_browser: obscura
```

There is no TLS: `url` is `http://` or `ws://`. `headless`, `capabilities` and `record: true` are refused. A screenshot needs an Obscura built with rendering; one built without refuses, and the step shows its message.

### The example suite on Obscura

From a clone of this repository, with `bddkit` 0.7.0 or later, Rust 1.97 or later and Docker on Linux. The `obscura` compose service is the command above in the `h4ckf0r0day/obscura:0.3.0` image, on host networking.

```bash
cargo build --release
bddkit plugin install api
docker compose up -d obscura
cargo run --example site        # stays running: run the next command in a second terminal
```

```bash
DEFAULT_BROWSER=obscura bddkit run --config examples/browser.yaml
```

## Steps

Selectors are CSS by default; prefix with `xpath=` for an XPath expression, or `text=` for any element whose own text contains the string (scoped to `<body>`, so `<title>` can never match). A link is found by its visible text, title, id or image `alt`, then by CSS; a button by its text, `value`, id, name or title, then by CSS; a field by its id, name or placeholder, then by its label, then by CSS.

| # | Kind | Step | Meaning |
|---|---|---|---|
| 0 | action | `I am on "<path>"` | opens a path under base_url, or an absolute URL as is |
| 1 | action | `I reload the page` | reloads the current page |
| 2 | action | `I follow "<link>"` | clicks a link by its text, title, id or image alt, then by CSS |
| 3 | action | `I press "<button>"` | clicks a button by its text, value, id, name or title, then by CSS |
| 4 | action | `I click on "<selector>"` | clicks any element by CSS, xpath= or text= |
| 5 | action | `I fill in "<field>" with "<value>"` | clears and types into a field found by id, name or placeholder, then by its label, then by CSS |
| 6 | action | `I select "<option>" from "<field>"` | picks an option by its text or value in a select field |
| 7 | action | `I check "<field>"` | ticks a checkbox if it is not ticked |
| 8 | action | `I uncheck "<field>"` | unticks a checkbox if it is ticked |
| 9 | action | `I attach the file "<path>" to "<field>"` | sets a file input to a file, path relative to the workspace directory; the browser must be able to see it |
| 10 | action | `I execute the script "<js>"` | runs JavaScript in the page; the return value becomes `<<script_result>>` |
| 11 | action | `I execute the script:` | runs the doc string as JavaScript in the page; the return value becomes `<<script_result>>` |
| 12 | action | `I read the "<selector>" element text as "<name>"` | stores an element's rendered text in a variable |
| 13 | action | `I read the "<attr>" attribute of "<selector>" as "<name>"` | stores an element's attribute in a variable; a missing attribute fails |
| 14 | action | `I take a screenshot` | writes a PNG of the page as `screenshot-<n>.png` into the artifacts directory |
| 15 | assertion | `I should be on "<path>"` | the current URL's path and query (or the whole absolute URL) equal this |
| 16 | assertion | `the page title should be "<text>"` | the document title equals this exactly |
| 17 | assertion | `the page should contain "<text>"` | the rendered text of the page contains this |
| 18 | assertion, negative | `the page should not contain "<text>"` | the rendered text of the page does not contain this |
| 19 | assertion | `the "<selector>" element should contain "<text>"` | the element exists and its rendered text contains this |
| 20 | assertion, negative | `the "<selector>" element should not contain "<text>"` | the element exists and its rendered text does not contain this |
| 21 | assertion | `the "<selector>" element should be visible` | the element exists and is displayed |
| 22 | assertion, negative | `the "<selector>" element should not be visible` | the element is absent or not displayed |
| 23 | assertion | `the "<field>" field should contain "<value>"` | the field's value equals this exactly |
| 24 | assertion | `the "<field>" checkbox should be checked` | the checkbox is ticked |
| 25 | assertion, negative | `the "<field>" checkbox should be unchecked` | the checkbox is not ticked |
| 26 | action | `I dump the browser console` | writes the scenario's console entries as `console.json` into the artifacts directory |
| 27 | action | `I dump the network log` | writes the scenario's requests (method, URL, status, headers, timings — no bodies) as `network.json` |
| 28 | action | `I read the status of the last request to "<path>" as "<name>"` | stores the HTTP status of the most recent request whose path starts with this |
| 29 | assertion, negative | `the browser console should have no errors` | no console.error and no uncaught exception since the scenario started |
| 30 | assertion | `the browser should have sent a "<method>" request to "<path>"` | some request of the scenario has this method and a path starting with this |
| 31 | assertion | `the last request to "<path>" should have status "<code>"` | the most recent request whose path starts with this has completed with this status |
| 32 | action | `I dump the DOM` | writes the page's serialized HTML as `dom-<n>.html` into the artifacts directory |
| 33 | action | `I dump the DOM of "<selector>"` | writes one element's `outerHTML` as `dom-<n>.html`; the selector is CSS, `xpath=` or `text=`, and the element must already be there |
| 34 | action | `I show a note:` | draws the doc string as a note over the page, in a closed shadow root with `pointer-events: none`, so a click under it still lands; a new note replaces the old one |
| 35 | action | `I show a note at <x>,<y>:` | the same, with the note's top left corner `x`,`y` pixels from the top left of the window |
| 36 | action | `I show a note for <seconds> second(s):` | the same, and the note goes away after that long |
| 37 | action | `I show a note at <x>,<y> for <seconds> second(s):` | both |
| 38 | action | `I hide the note` | removes the note, if any |

The screenshot, the three `I read …` steps and the console, network and DOM dumps are `utility` steps: they only store a value or record evidence and check nothing, so a viewer of the event stream can fold them away. `bddkit steps list --json` shows `"utility": true` on them. The mark is read by a bddkit release newer than 0.7.0; an older host ignores it and the steps run unchanged. The click, fill, navigation and script steps, the assertions and the note steps are not marked: the others are what a scenario says, and a note explains the scenario to a human.

## Waits

An action that looks up an element (2–13) waits up to `find_timeout_secs` for it to appear, polling every 100 ms; `0` disables the wait and the action fails immediately on a missing element. An assertion (15–25, 29–31) looks exactly once — it never polls on its own — so a condition that has not settled yet (a click that triggers an async render, a request still in flight) is armed with the host's own eventual assertion: `I expect the next assertion to pass within "N" seconds`. An element that the page replaces between being found and being read (a reload, a form post, a re-render) counts as not met yet in an assertion, so the next attempt of an eventual assertion finds the new one; an action fails on it. A page that has no `body` yet, as one that is still loading, is not met yet either. The dump/read-status steps (26–28) read the console and network buffers as they stand at that instant and never wait for a request to finish — arm an eventual assertion (30 or 31) first when the request they need might still be in flight. The DOM dumps (32–33) take the page as it is at that instant too, and `I dump the DOM of` fails at once, without waiting, on a missing element — arm an eventual assertion about the element first when it may not have rendered yet.

## Evidence

A failed step dumps the current page's URL and title and the last request and reply of the protocol (WebDriver, or CDP on Obscura), always; a screenshot (`screenshot-<n>.png`, path printed), the console log and the network log, unless `on_failure` says otherwise. Files go to the artifacts directory: `--artifacts-dir` (or `BDDKIT_ARTIFACTS_DIR`) if set, otherwise `bddkit-<run id>` under the system temp directory, with one numbered subdirectory per step. The exchange is not filtered by the plugin, so a value the failed step typed can appear in it; `bddkit` masks only the values it already knows as secret. `on_failure` is a comma-separated subset of `screenshot`, `console`, `network`, `dom`, or `none` to add nothing beyond the URL, title and protocol exchange. `dom` is off by default: it writes the page source as `dom-<n>.html` and prints its path, and that file is raw (see Known limits).

An eventual assertion collects all of this once, when it gives up, and not on every attempt: a screenshot taken while the browser moves to another site can take seconds, which would use up the step's window. With `--evidence`, the event stream gets it once too, as evidence of the failed step, so the missed attempts of a step carry no page, screenshot or log of their own. This needs a `bddkit` that speaks plugin ABI 8 (newer than 0.8.3). On an older host a step whose evidence the run keeps collects on every attempt, and may need a longer window around a change of site.

## Failure classes

`bddkit` puts a failure class on every failed step, in the JUnit `type` and in the event stream. The plugin names no class itself, so the failures it reports get the host's default for a plugin:

| What failed | Class |
|---|---|
| An assertion that looked and did not find what it expected (steps 15–25, 30 and 31), including a stale element or a page with no `body` yet in steps 15–25. An eventual assertion that runs out keeps the class of its last attempt | `assertion` |
| Any other failure the plugin reports: an element an action waited for did not appear, `the browser console should have no errors` found errors, the session could not be opened, any other WebDriver or CDP error, a console or network step on a WebDriver session without BiDi | `plugin` |

The host classes what it catches itself, such as an undefined `<<variable>>` (`input`); see [failure classes](https://github.com/bddkit/bddkit/blob/main/docs/failures.md). A rejected `resources.browser` config is not a step failure: the run exits with `2` before the first step.

## Console and network

Steps 26–31 read the same buffers the failure dump does, filled from the moment the session opens and cleared on the per-scenario reset. What is recorded: method, URL, status, headers and timings for a request, never a request or response body, and, for a console entry, its level and text.

On Chrome, Firefox and Edge the buffers come from WebDriver BiDi (`log.entryAdded` for the console, network events for requests). A session opened without a `webSocketUrl` in its WebDriver reply (no BiDi support, or a Grid that does not pass it through) fails every one of these six steps, naming `webSocketUrl` in the error, rather than silently recording nothing. These steps first wait for one answer from the page, so that the events it has already caused are in; a page that gives none within 10 s, for one with an `alert` left open by `unhandledPromptBehavior: ignore`, fails the step. Chrome 131 under load sometimes reports the last request of a redirect chain with the status of the redirect, `307`, which the plugin cannot tell from a real one; Chrome 159 did not in 400 tries.

On Obscura they come from CDP, and the plugin adds the unhandled promise rejections, which Obscura does not report. A request is recorded when the page sends it. Where this differs from the other browsers:

- A clean console does not prove a clean page: some errors never reach it. Obscura also leaves some requests out. Both are listed in [docs/obscura.md](docs/obscura.md).
- Obscura does not tell the status of a redirected navigation or of a redirected `fetch` or `XMLHttpRequest`: step 28 fails and step 31 does not pass, and both say where the request was redirected to. Assert the request with `the browser should have sent ...` and check the status of the final address instead. `network.json` has `redirected_to` on such a request, and after a redirected navigation the entry of the final address has no request headers.
- A redirected image, a redirected `<script src>` of the HTML and a form redirected to its own address show the final status under their own address, with no sign of the redirect, so steps 28 and 31 accept it.
- The wait of steps 26–31 is one turn of the page's event loop. Such a step can take up to about 1 s longer on a page that never yields a timer turn, and as long as a navigation under way takes.

"The browser should have sent a request" and "the last request to `<path>` should have status" are this plugin's own assertions — they see only what the *browser* dispatched, over its own network stack, independent of any response the page's JavaScript did or didn't act on. They answer "did the SPA call the API". What the API answered to the host's own client — a separate connection — is the `api` plugin's `I request` / `the response code is` / `the response body contains JSON` steps, installed separately (`bddkit plugin install api`). `examples/features/order.feature` runs both: the browser-side assertion that `POST /api/orders` happened and returned `201`, then the `api` plugin's GET of the same order by id.

## Reset

Nothing a page stored survives the scenario, on any origin it visited: `localStorage`, `sessionStorage`, IndexedDB, Cache Storage, service workers and cookies all go, and so do the tabs the pages opened. A login from one scenario never leaks into the next. On Chrome, Firefox and Edge each scenario runs in a WebDriver BiDi user context of its own, which is thrown away at its end. The window is put in the top left corner of the screen and sized again, and the scenario starts on `about:blank`. This costs about 30 ms more per scenario than clearing by hand, the `capabilities: {webSocketUrl: false}` below (measured with `selenium/standalone-chrome:4.27.0` on the same machine). The reset needs the BiDi connection: if it drops in the middle of a feature file, the resets after it fail. On Obscura each scenario runs in a CDP browser context of its own, replaced by a new one at its end, and there is no reset by hand.

A user context starts from a clean profile, so some of what `capabilities` set up for the browser's own profile does not reach a scenario. On Chrome these are extensions (`goog:chromeOptions.extensions`) and profile preferences such as permissions (`profile.default_content_setting_values.*`), the download folder and `intl.accept_languages`, which keeps the first language only. Device emulation and `acceptInsecureCerts` are kept. If a suite depends on one of the lost settings, set `capabilities: {webSocketUrl: false}` on the instance: the scenarios then run in the default profile with the reset below, and the console and network steps are not available.

A WebDriver session without BiDi user contexts (no `webSocketUrl` in the reply, one at `wss://`, or a driver that does not know `browser.createUserContext`) is reset by hand, and reaches less: the plugin clears `localStorage` and `sessionStorage` of the current origin only, deletes the cookies visible there, and navigates to `about:blank`. Other origins, IndexedDB, Cache Storage, service workers and opened tabs stay until the feature file ends.

## Session video

`record: true` asks a Selenium Grid to record each session (`se:recordVideo: true` in the session capabilities; your own `capabilities` still merge on top and can override it). When the feature file ends the plugin closes the session, which is what lets the Grid finish the file, then collects it from the place the Grid leaves it and returns it to `bddkit` as a `media` event of the event stream. One session is one video: a file that used two browser instances has two. Remote mode only: `record: true` with no `url` is refused, because managed mode has no Grid to record. Set `headless: false` too: the Grid records its virtual screen, and a headless browser draws nothing on it, so the video shows an empty desktop. Two runnable stands, one with a mounted folder (docker compose) and one with MinIO on Kubernetes, are in `examples/video/`.

```yaml
resources:
  browser:
    chrome:
      browser: chrome
      url: http://grid:4444
      record: ${BDDKIT_UI_RECORD_VIDEO:-false}
      headless: false               # see below: a headless browser leaves the video empty
      video:
        from: https://minio.local/videos/{session_id}.mp4   # or a folder: /mnt/grid-assets/{session_id}/video.mp4
        mode: copy                  # default; link leaves the file where it is
        wait_secs: 60               # default
        s3:                         # SigV4 for MinIO or S3; leave out s3 and headers for anonymous access
          access_key: ${MINIO_ACCESS_KEY}
          secret_key: ${MINIO_SECRET_KEY}
          region: us-east-1         # default
        # headers:                  # instead of s3, copy only
        #   Authorization: Bearer ${VIDEO_TOKEN}
```

`BDDKIT_UI_RECORD_VIDEO` is the variable `bddkit-ui` sets from its "record video" checkbox (`true` or `false`); a suite that reads it as above gets the checkbox for free. Any other variable, or a plain `true`, works the same.

| `video` key | Meaning |
|---|---|
| `from` | Required when `record` is true. Where the Grid leaves the file, with `{session_id}` in it. A path is a local folder (a mounted volume); `http://` or `https://` is an HTTP store. The layout differs between Grid setups, so this plugin does not guess it |
| `mode` | `copy` (default) or `link` |
| `wait_secs` | How long to wait for the file to appear, default `60`, at most `3600`. A local file gets two more seconds to stop growing. Not used by `link` on an HTTP `from`, which does not wait |
| `link_ttl` | How long a presigned link stays valid: `7d` (default), `12h`, `30m`, `90s` or a number of seconds. `link` with `s3` only |
| `s3` | `access_key`, `secret_key`, `region` (default `us-east-1`). Signs requests with AWS Signature Version 4, path-style, over an HTTP `from` |
| `headers` | Headers sent with the `GET` and the `DELETE`. `copy` only; not together with `s3` |

In `copy` mode the plugin closes the session, waits up to `wait_secs` for the file, streams it into the run's artifacts as `video.mp4` and deletes the source. A file counts as ready when it is a finished mp4, that is, it has its `moov` box, which ffmpeg writes only when the recording stops: while it records, the file is a 28-byte header. A local file must also keep its size for two seconds. An HTTP store is asked again until a `GET` returns a finished file, and a partial one is thrown away and never deleted at the source. A recording that is not an mp4 never counts as finished. The source is deleted with the file on a local path (and its `{session_id}` folder, when the folder has that name and is empty) or with `DELETE` over HTTP; S3 needs `s3:DeleteObject` for it.

In `link` mode an HTTP `from` returns the address at once, presigned for `link_ttl` when `s3` is set, and fetches nothing. A local path waits as `copy` does and returns the absolute path, which `bddkit` copies into the artifacts; the source stays.

Config errors, which exit with 2: `record: true` without `video.from`, or with a `from` that lacks `{session_id}`; `record: true` without `url`; `s3` or `headers` with a local `from`; `s3` together with `headers`; `headers` with `link`; `link_ttl` outside `link` with `s3`. A `video` block is checked even while `record` is false.

Every failure while collecting is a warning on the file: the run's exit code does not change, and the scenarios keep their result. A video that was copied but whose source could not be deleted is still returned, with the warning.

Privacy:

- The video is not masked. It shows everything on screen except `type=password` fields. Keep the artifacts directory and the stream out of anything shared.
- A presigned link is access: anyone who has it can download that one file until `link_ttl` runs out, and the link is written to the event stream.
- `access_key` is deliberately not registered as a secret: it is part of a presigned link, and masking it would break the link. `secret_key` and the values of `headers` are registered, and are never sent anywhere but in the signature and the request headers.
- Error text for a missing file names the source without its query string.

Limits:

- A Grid that does not record (no `se:recordVideo` support configured) leaves no file, so every file waits `wait_secs` and ends with a warning. Lower `wait_secs` or set `record` to false.
- `file_end` holds the worker until the file arrives or `wait_secs` passes, so the next file on that worker starts later. One request to the store is cut off after at most 30 seconds, and a redirect from the store is not followed.
- An HTTP store behind plain nginx usually answers `405` to `DELETE` (it needs the dav module), so every file gets a warning. Use `mode: link`, a local folder or an S3 store.
- With the `selenium/video` image, a standalone node needs `SE_VIDEO_RECORD_STANDALONE=true`, or the recorder never sees the session. With `SE_VIDEO_FILE_NAME=auto` the file is `<session_id>.mp4`, and it is written to the recorder's folder from the first second; it becomes playable one to two seconds after the session closes.
- `link` over HTTP returns the address from `from`. When that is an address inside a cluster, the viewer's browser cannot open it.
- If the session fails to open its window after the Grid has started recording, the video stays at the source. The same holds when the run is interrupted: the plugin only closes the session.
- The recording starts when the Grid notices the session, so a position in the video is accurate to about one or two seconds.
- Not checked by `doctor --live`: it opens its session without `record`, and a store has no reliable "exists" probe.

## On-page notes

A note is a short text drawn over the page, so a recorded video explains what happens off screen: data rewritten in the database, a cron job started. A comment in the feature file never reaches the video; a note does.

```gherkin
When I show a note:
  """
  The nightly job has just rewritten last month's balances.
  """
And I show a note at 80,150 for 5 seconds:
  """
  Back on the page after the job.
  """
And I hide the note
```

The steps are 34–38 in the table above. `I show a note:` takes the text from the doc string and puts the note at the configured position; `at <x>,<y>` gives the top left corner in pixels from the top left of the window; `for <seconds> second(s)` removes the note after that long. `I hide the note` removes it at once and does nothing when there is none. A new note replaces the old one, so there is at most one on the page. A `<<variable>>` in the text is interpolated as in any other step.

A note stays until the next note, `I hide the note`, its `for` time, or the end of the scenario. A navigation, a reload or a form post also removes it (see Known limits, item 6). The note is one element in a closed shadow root with `pointer-events: none`: a click goes through it, and the element-covered check of a click step does not see it. It is drawn in screenshots and in the session video. The text is not page content, so `the page should contain` does not find it.

The `note` block of an instance sets the look and the default position:

```yaml
resources:
  browser:
    chrome:
      browser: chrome
      note: {text: auto, background: auto, x: 16, y: 16}
```

| Key | Default | Meaning |
|---|---|---|
| `text` | `auto` | the text colour: any CSS colour, or `auto` |
| `background` | `auto` | the backing colour: any CSS colour, or `auto` |
| `x`, `y` | `16`, `16` | the default position in pixels, non-negative integers |

The note always has its own backing and a shadow, so it reads on any page. With `auto`, the backing is a dark or a light colour, whichever contrasts more with the page under the note's position. The plugin reads the computed background of the element there and of its ancestors, painted over white. Images and gradients are out of reach: on such a page set `background` yourself. With `auto` text, the text is black or white, whichever contrasts more with the backing, at a WCAG ratio of at least 4.5:1. A colour you set wins over `auto`. With an explicit `text` and an `auto` background, the backing is chosen against the text colour. There are no colour options on a step: only the instance config overrides the colours. Any CSS colour syntax works, `oklch()` and `color-mix()` included.

The chosen colours are the value of the `data-bddkit-note` attribute on the note's host element, written `text|backing`, so a scenario can check them with `I execute the script`; `examples/features/notes.feature` does so.

The note steps are not `utility` steps: a note explains the scenario to a human, so a viewer of the event stream does not fold it away. The note's text reaches the event stream as an evidence record of kind `note`. Notes are not masked (Known limits, item 6).

## Parallel runs

One browser session per feature file, opened on its first browser step and closed when the file ends; scenarios within a file share it and get the reset above between them. `concurrency: 8` in the host config is therefore eight browser sessions at once — in remote mode that is the Grid's own business to schedule and size, not this plugin's; in managed mode it is eight browsers running on the machine `bddkit` itself runs on, so size `concurrency` to what that machine can hold.

## Known limits

1. **`I attach the file` needs a browser that can see the path.** In remote mode the WebDriver server or Obscura, not this process, opens the file, so a container must have the path mounted or reachable on its own filesystem. Obscura also needs `--allow-file-access`.
2. **`wss://` is not supported.** `url` itself may be `http://` or `https://`; the real limit is that if the driver then advertises its BiDi channel at `wss://`, this plugin cannot connect to it (`tungstenite` carries no TLS here) — the session still opens, but the console and network steps (26–31) stay unavailable, the same as a driver with no BiDi at all. A CDP endpoint at `wss://` or `https://` is refused.
3. **No iframes, tabs or alerts.** Every lookup runs against the top-level document of the current tab; there is no step to switch frames, open or close a tab, or handle a native `alert`/`confirm`/`prompt`.
4. **Managed mode is Unix-only.** `Mode::Managed` on a non-Unix build fails naming `url` as the way forward; remote mode is unaffected everywhere.
5. **DOM dumps are the serialized document, written raw.** `I dump the DOM` and `on_failure: dom` use the WebDriver page-source endpoint (`DOM.getOuterHTML` on Obscura), which leaves out shadow roots and iframe contents; `I dump the DOM of` is the element's `outerHTML`, which has the same blind spot. Nothing is masked: hidden fields, CSRF tokens and attribute values end up in the file as they are, so keep the artifacts directory out of anything shared. `<n>` counts the dumps of that kind in the scenario, from 1, and starts over at the next scenario.
6. **A note lasts until the page changes, and it is not masked.** A navigation, a reload or a form post removes the note and it does not come back; the scenario reset does too. The text is drawn on the page, so it is in the video and in screenshots, and a `<<variable>>` in it is shown and recorded as its real value. A modal `<dialog>`, a popover or a fullscreen element paints above it. The note's text reaches the event stream as an evidence record of kind `note` (`text`, `seconds`), so only a run that keeps evidence for the step has it.

## Example

A full demo — a site, six feature files, a compose file — lives under `examples/`; see `examples/README.md` for how to run it.

## License

Apache-2.0.
