# CLAUDE.md — bddkit-browser

Agent orientation for this plugin repository.

`bddkit-browser` is a plugin for `bddkit`, a Gherkin-based acceptance-testing tool in Rust: this plugin drives a real browser, headless or visible, over WebDriver and BiDi. It is a `cdylib` loaded by the host at run time; resource group: `browser`; plugin ABI 6 (`bddkit-plugin.json`). `README.md` is the tester-facing description of the steps.

## Where the contract lives

The authoring contract is `docs/plugin-authoring.md` in the `bddkit/bddkit` repository (https://github.com/bddkit/bddkit/blob/main/docs/plugin-authoring.md); the host's side of it is `src/plugin/CLAUDE.md` there. If your memory has no entry saying where a local checkout of the host is, do not guess a path: ask the operator for a folder or a URL and save the answer as a `reference` memory. A change to the ABI is made in the host first and then followed here.

## Rules only the plugin can keep (host cannot check them)

- **Every `extern "C"` export runs inside `catch_unwind`, argument decoding included.** Unwinding across the FFI boundary is undefined behaviour. A panic becomes `{"status":"fatal","error":"the plugin panicked"}` for dispatch and `{"ok":false,"error":"…"}` for the rest.
- **Only JSON strings cross the boundary** — never a Rust type, never a borrowed slice. `rustc` has no stable ABI.
- **Never print to stdout.** The host composes a file's output atomically; a plugin line lands inside another worker's failure dump. Evidence goes back as `diagnostics` in the reply.
- **`<<null>>` arrives as two real NUL bytes inside a `String`** after the plugin's own JSON parse, so `CString::new(arg)` fails on it. Handle it before building a C string.
- **Instance config is plain scalars, sequences and mappings.** A YAML tag in a `resources.<group>` body does not parse.
- **The plugin is written against `docs/plugin-authoring.md` and must never need the host's source.** The manifest, the step list and every reply are JSON written by hand (`serde_json::json!`) to the shapes the document describes; the document is the only thing keeping them in step with the host.

## Layout

`src/lib.rs` the exports and guard · `config.rs` instance config · `instance.rs` per-instance state · `steps/` the steps: `table.rs` declares them in order, `mod.rs` dispatches on the index, `action.rs` / `assertion.rs` / `browser_log.rs` run them, `evidence.rs` writes artifacts and the failure dump · `backend.rs` the `Backend` enum between the steps and a protocol, with the neutral `Element`, `Strategy` and `Error`; steps, `find.rs` and `instance.rs` never name a protocol module · `webdriver.rs` / `bidi.rs` the two protocols of its `WebDriver` variant · `cdp/` its `Cdp` variant: the socket and its reader thread, the context and page of one instance, the events (it runs the navigation steps, the clicks and checkboxes, the assertions, the element lookup, reading an element's text or attribute and the DOM dumps only, the rest is refused in `steps::route`; `elements.rs` holds the element handles, `click.rs` is a click (`click.js` looks in one call: a box for an element Obscura gives none, the scroll, the point and what covers it; then the mouse events and one more round trip, which waits out a navigation), `visible.js` is `WebDriver`'s visibility and `text.js` the rendered text of the page and of an element, both after the Selenium atoms, and `xpath.js` is our own XPath 1.0, sent with each lookup, because the `document.evaluate` of Obscura drops the conditions it does not know and returns the wrong element; what the exports cannot show is tested in `cdp/tests.rs`) · `buffers.rs` the console and network of a scenario, owned by the instance and filled by the backend · `find.rs` Mink-style element lookup through the backend's `find`, no JavaScript of its own · `managed.rs` managed mode: Selenium Manager finds or downloads the browser and driver (Unix only in v1) · `reply.rs` reply shapes · `video.rs` the session video: `record`/`video` config, collecting the Grid's file in `bddkit_file_end` · `sigv4.rs` AWS SigV4 on `ring` for an S3 store · `tests/stub/` a WebDriver stub and a CDP stub (`cdp.rs`, its page in `cdp/pages.rs`), `tests/e2e.rs` a real browser · `examples/`, `docker-compose.yml` the browser stand.

## Dev workflow

- Edition 2024, `rust-version` 1.97 (CI pins the toolchain). Dependency versions are not bumped without being asked.
- Red first: a test is written before the code it covers and seen to fail for the expected reason, not on a compile error or a missing stand; the PR quotes the command and the failure line. A new assertion step gets a passing and a failing scenario in `tests/e2e.rs`. A refactor that changes no behaviour is the exception: the existing tests, unchanged, are its check.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` must be clean.
- Code health limits, enforced in CI: a function has at most 100 lines as Clippy counts them (no blank lines or comments), blocks nest at most 5 levels (Clippy also counts `mod`, `impl` and `fn`), and a Rust, `.feature` or YAML file (workflows aside) has at most 1,000 lines. The policy is `[lints.clippy]` in `Cargo.toml` and `clippy.toml`; the reasoning is bddkit/bddkit#200. An exception is `#[expect(..., reason = "...")]`, with a link to a tracking issue when it is a function over the limit. Two exceptions cover a whole file: the integration test crates (`tests/e2e.rs`, `tests/stub/main.rs`) allow `expect_used`, `unwrap_used` and `panic` at the top, and the demo site (`examples/site/main.rs`) expects `expect_used`.
- `cargo test --locked --lib --test stub` is the fast suite (no browser). `bddkit plugin install api` (the examples and the suite declare `resources.api`) and `docker compose up -d --wait chrome`, then `cargo test --locked --test e2e -- --test-threads=1 --nocapture` runs the end-to-end suite; run it single-threaded.
- The Obscura stand is the `obscura` compose service: `serve --allow-private-network` on `127.0.0.1:9222`, host networking, so it reaches the demo site on `localhost:3000`. Its tests are opt-in: `docker compose up -d obscura`, then `BDDKIT_OBSCURA_URL=http://127.0.0.1:9222 cargo test --locked --test e2e obscura -- --test-threads=1 --nocapture`. Without the variable they print `SKIP:` and pass; every one of them has `obscura` in its name, which is how CI selects them.
- Everything in the repository is English: code, comments, error messages, documentation. Conversational replies follow the operator's language.
- Markdown: never soft-wrap prose; one paragraph or list item is one physical line.
- `CHANGELOG.md` (where present) is generated by release-plz from commit messages — never hand-edit it. Use Conventional Commits.
