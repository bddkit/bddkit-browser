# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.5.1](https://github.com/bddkit/bddkit-browser/compare/v0.5.0...v0.5.1) - 2027-01-01

### Fixed

- *(cdp)* capitalize text as Chrome 159 does

### Other

- *(cdp)* skip the overflow walk when only the page clips

## [0.5.0](https://github.com/bddkit/bddkit-browser/compare/v0.4.5...v0.5.0) - 2026-12-30

### Added

- Obscura for teams that run it: README section and an example instance
- *(obscura)* the network steps, a request seen as it is sent
- *(obscura)* the browser console steps and the console of a failure
- *(obscura)* scripts, window size, screenshots and on-page notes

### Fixed

- take evidence once per polled assertion under --evidence
- a polled assertion takes its failure evidence once, when it gives up
- a page assertion is retried while the page has no body
- an assertion looks again when its element went stale

### Other

- a feat on 0.x raises the minor version
- name Obscura in the field help, the package description and CLAUDE.md
- how Obscura differs from Chrome, the dangerous rows kept by scenarios
- *(obscura)* a scenario for each way a broken app passes on Obscura
- *(obscura)* skip the overflow walk for a box inside its ancestors
- pin what a parent's overflow cuts off
- *(obscura)* test on Obscura 0.3.0

## [0.4.5](https://github.com/bddkit/bddkit-browser/compare/v0.4.4...v0.4.5) - 2026-12-25

### Added

- type, select and attach files on obscura
- click and tick checkboxes on obscura
- read element text, visibility and state on obscura
- find elements on obscura with our own xpath
- run navigation and page steps on obscura over CDP
- connect to obscura over CDP and keep one context per feature file
- check a browser obscura config, sessions not available yet

### Fixed

- a scenario leaves nothing in the browser for the next one

### Other

- share the CDP socket with the BiDi client
- require e2e scenarios for every step that runs on Obscura
- run the same features on Chrome and Obscura
- run the phase-1 steps against a real obscura
- a test is seen to fail before the code is written
- put a backend layer between the steps and WebDriver

## [0.4.4](https://github.com/bddkit/bddkit-browser/compare/v0.4.3...v0.4.4) - 2026-12-24

### Added

- *(examples)* --host option for the demo site ([#47](https://github.com/bddkit/bddkit-browser/pull/47))

### Other

- fill README gaps and exercise I attach the file
- session video stands for a mounted folder and for MinIO on Kubernetes ([#47](https://github.com/bddkit/bddkit-browser/pull/47))
- *(readme)* minimum bddkit is 0.7.0, the first release that accepts plugin ABI 6 ([#46](https://github.com/bddkit/bddkit-browser/pull/46))

## [0.4.3](https://github.com/bddkit/bddkit-browser/compare/v0.4.2...v0.4.3) - 2026-12-18

### Added

- *(steps)* mark the read and evidence steps as utility ([#44](https://github.com/bddkit/bddkit-browser/pull/44))
- *(note)* auto contrast for the note's colours
- *(note)* on-page note steps

### Other

- *(note)* on-page notes section, steps, colours and auto contrast ([#45](https://github.com/bddkit/bddkit-browser/pull/45))
- note steps, note config key and limits in the README

## [0.4.2](https://github.com/bddkit/bddkit-browser/compare/v0.4.1...v0.4.2) - 2026-12-15

### Added

- record the session video through Selenium Grid

### Fixed

- *(deps)* update crates with RustSec advisories or yanked versions

### Other

- a recorded browser must not be headless
- check dependencies with cargo deny

## [0.4.1](https://github.com/bddkit/bddkit-browser/compare/v0.4.0...v0.4.1) - 2026-11-29

### Added

- mark the negative assertion steps (bddkit/bddkit-browser#33)

### Other

- mark the negative steps in the step table (bddkit/bddkit-browser#33)
- test against bddkit 0.6.1 (bddkit/bddkit-browser#33)
- the examples and tests need bddkit 0.6.0 or newer
- test against bddkit 0.6.0, example paths relative to the config
- describe the plugin as of bddkit 0.5.0
- the examples need the api plugin, the host has no HTTP steps
- install the api plugin the examples need

## [0.4.0](https://github.com/bddkit/bddkit-browser/compare/v0.3.0...v0.4.0) - 2026-11-08

### Added

- [**breaking**] move to plugin ABI 4

### Other

- point the crate metadata at the bddkit organization
- correct comments the code health review found wrong
- enforce the code health limits in Clippy and CI
- split the stub suite into modules
- add CLAUDE.md for coding agents

## [0.3.0](https://github.com/bddkit/bddkit-browser/compare/v0.2.1...v0.3.0) - 2026-10-30

### Added

- [**breaking**] plugin ABI 3 (bddkit/bddkit#173)

## [0.2.1](https://github.com/bddkit/bddkit-browser/compare/v0.2.0...v0.2.1) - 2026-10-16

### Added

- publish bddkit-plugin.json with every release (bddkit/bddkit-browser#7)

## [0.2.0](https://github.com/bddkit/bddkit-browser/compare/v0.1.0...v0.2.0) - 2026-10-13

### Added

- [**breaking**] speak plugin ABI 2 (bddkit/bddkit#90)
- number screenshot and DOM dump file names within a scenario (bddkit/bddkit#96)
- add I dump the DOM and on_failure dom (bddkit/bddkit#96)

### Other

- a missing stand fails the e2e suite in CI instead of skipping it
- example a second numbered dump and on_failure dom (bddkit/bddkit#96)
