Status: Valid | Updated: 2026-12-06

# Conventions

## Language
- **Source code entirely in English:** identifiers, comments, doc comments, test names, commit messages, API, as well as the comments in build files (`Cargo.toml`, `deny.toml`, `clippy.toml`, `rust-toolchain.toml`, `.cargo/config.toml`, CI definitions). The project is being published (ADR-0011) and is meant to be readable for outside contributors.
- **Error messages in library crates and log output:** English. They appear in logs and diagnostic bundles, not in the UI.
- **Docs, the decision register, diagrams:** English, British spelling (colour, behaviour, licence), as in the root `README.md`.
- **Texts visible to the user** in the UI and CLI: German as the default language, English as the second (NF-012). For this, the service delivers language-neutral codes with parameters (`02-architecture/ipc.md`).
  - The window's catalogue: see "The window" below.
  - The command line has a catalogue of the same shape (ADR-0107, ADR-0240): `Words` in `crates/hwcockpit/src/words.rs`, implemented by German (`crates/hwcockpit/src/words/de.rs`, with the comments about the wording) and English (`crates/hwcockpit/src/words/en.rs`); a catalogue that leaves a text out does not compile. That the English says every text and holds no German is held by `every_text_is_said_in_english_and_not_in_german` in `crates/hwcockpit/src/words/tests.rs`; where the command line says what the window says, each language holds to the window's catalogue of that language (`WINDOW_SAID` in `de.rs` and in `crates/hwcockpit/src/words/en/tests.rs`). Its command words stay English in both languages.
  - The command line chooses its language once at the start: `HWCOCKPIT_LANG` (`de` or `en`, any other value ignored), else the chain the window follows - the language stored in `ui.json`, else the installer's, else the display language (`crates/hwcockpit/src/language.rs`; `account_language` in `crates/hwcockpit-platform/src/desktop/language.rs`, which `wanted_language` in `crates/hwcockpit-ui/src/words/locale.rs` goes through as well).

## Naming scheme
- Brand: **HardwareCockpit**. Technically `hwcockpit` everywhere (crates, binaries, paths, registry, package IDs).
- Crates: `hwcockpit-hw`, `hwcockpit-platform`, `hwcockpit-engine`, `hwcockpit-ipc`, `hwcockpit-config`, `hwcockpitd` (service), `hwcockpit` (CLI), `hwcockpit-ui` (the window and the tray), `hwcockpit-ui-core` (what of the window does not depend on egui, ADR-0226). No `hwcockpit-core`. Cut and dependency rules: `02-architecture/components.md`.
- Sensor/control IDs: stable paths `lpc/nct6798d/fan/2`, `gpu/nvidia/0/temp/core`.
- **JSON: everything snake_case** – in the configuration file (ADR-0008) as in the protocol (`02-architecture/ipc.md`).
  - **Fields:** `schema_version`, `cycle_ms`, `log_level`, `base_revision`. That is what they are called in Rust, so `serde` writes them into the file the same way without renaming: field, JSON key, JSON schema, docs and the window are the same string and can be found with one search.
  - **Values of an enumeration likewise:** `"graph"`, `"zero_rpm"`, `"hardware_auto"`. For this, `#[serde(rename_all = "snake_case")]` sits on the enumeration, because Rust variants are CamelCase.
  - **No camelCase**, not in the window either: it reads the keys as they come. A single `eventLog` between `log_level` and `cycle_ms` would be the outlier somebody looks for later.
  - There is no universally valid rule for JSON; what matters is that a file and an interface follow one consistently. A switch would be a schema change with a migration for every existing file.

## Rust
- `rustfmt` and `clippy` (`-D warnings`) are mandatory; CI blocks otherwise.
- `unsafe` only in `hwcockpit-hw` and `hwcockpit-platform` (ADR-0012), every block with a `// SAFETY:` comment. All other crates set `#![forbid(unsafe_code)]`.
- Errors: `thiserror` in libraries, `anyhow` only in binaries.
- Logging: `tracing`; no `println!` outside the CLI.
- No panics in the service; `unwrap`/`expect` only in tests.
- **A module with submodules is a file beside its folder** - `cpu.rs` with `cpu/`, never `cpu/mod.rs` (ADR-0152). Held by the clippy lint `mod_module_files` in `[workspace.lints.clippy]` of `Cargo.toml`: a new `mod.rs` fails the gate.
- **The window: menu, tray and window belong to the thread that runs the event loop.**
  - The tray's menu entries cannot leave it: `tray-icon`'s items are not `Send`, so the compiler refuses a call on them from the bridge's thread.
  - Whoever changes something on the tray from the bridge's thread works out the change there and hands it over as an event that is not waited for (`tray::Shows` through `UserEvent::Tray`); the loop carries it out.
  - That is how `Watch::show` in `crates/hwcockpit-ui/src/watch.rs` does it; the loop applies it in `Tray::show` (`crates/hwcockpit-ui/src/tray.rs`).
  - Waiting for the other thread while holding a lock is a deadlock; a hand-over that is not waited for cannot deadlock.

## FFI
- Bindings are written by hand in the module that loads the library and checked in; nothing is generated at build time.
- Vendor DLLs (`nvapi64.dll`, ADLX, `PawnIOLib.dll`) are loaded dynamically; their absence must never prevent the start.

## The window (`hwcockpit-ui`)
- The window is drawn with egui 0.38 (ADR-0218); the crate is Rust like the others and follows the section above. `#![forbid(unsafe_code)]` holds in it (`crates/hwcockpit-ui/src/window.rs`).
- **Every value comes from `crates/hwcockpit-ui/src/look.rs`** (ADR-0077): the colours of both themes (`LIGHT`, `DARK`, each a `Palette` with a field per token), the series' colours, the fonts, the ten type sizes (`size::CAPS` 10.5 pt to `size::BIG` 26 pt, ADR-0072), the eight spacing steps (`SPACE`, 2 to 16, ADR-0112), the radius, the page widths, the duration and easing of a transition and the layers (`z`). The tests at the foot of `look.rs` hold each value; the contrast each pair of ink and ground reaches is counted in `crates/hwcockpit-ui/src/look/contrast.rs`, and the smallest type in `crates/hwcockpit-ui/src/look/smallest_type.rs`. That is the source of truth, not `04-design/mockups/` – the mockups are the design space and bind nothing.
- Texts from hardware, configuration and third-party software are drawn as text, never interpreted (`02-architecture/security-model.md`).
- The window never talks to the service by a generic "call an arbitrary method" path of its own: a page writes its question down typed by the protocol's method (`Requests::ask::<M: Method>` in `crates/hwcockpit-ui-core/src/requests.rs`, ADR-0226; test `a_question_is_written_from_its_method`), a thread of the window's waits for an answer the same way (`Desk::call` in `crates/hwcockpit-ui-core/src/bridge.rs`), and the bridge puts it to the service over the pipe, where the service checks the caller's rights. An answer is read as its method answers with `answer_of` (`requests.rs`; test `an_answer_is_read_as_its_method_answers`). **Planned:** most pages still take their answers apart with `serde_json::from_value` where they arrive; they move to `answer_of` as they are touched (ADR-0226).
- Notices from the service arrive as a language-neutral code with parameters and are translated in the window (NF-012). **One catalogue per language** (ADR-0107):
  - `Words` in `crates/hwcockpit-ui/src/words.rs` is the list of everything the window and the tray say; German (`crates/hwcockpit-ui/src/words/de.rs`) and English (`crates/hwcockpit-ui/src/words/en.rs`) each implement it, and no text has a default, so a catalogue that leaves one out does not compile. A text is a method: a constant one returns `&'static str`, a sentence about something is a function of what it is about. The reasons behind a wording stand once, beside the German text. What is the same in every language – the brand, the dash, the arithmetic of bytes and durations – is in `crates/hwcockpit-ui/src/words/shared.rs`.
  - English is British and holds no German: `the_english_catalogue_is_english` in `words.rs`, and every page drawn in English against the made-up service with no German found on it (`crates/hwcockpit-ui/src/pages/english.rs`).
  - The language is the one stored under Settings, or else the Windows display language: German where it is German, English otherwise (`wanted_language` in `crates/hwcockpit-ui/src/words/locale.rs`, which follows `account_language` in `crates/hwcockpit-platform/src/desktop/language.rs`). Numbers and dates are written for the display language where it is a form of the language spoken, for `de-DE` or `en-GB` otherwise (`tag_for`); temperatures go through `temperature` and `temperature_delta` of the `Locale`, in the unit chosen (ADR-0115). The window draws every frame anew, so a change of language or unit is in force from the next frame, on the page it was on (`words.rs`, "Which catalogue").
  - The findings' sentences are a catalogue of their own with a German and an English table (`crates/hwcockpit-ui/src/words/issues.rs`).
  - The tray, the file dialogs and the notifications speak through the same catalogue, which the process keeps while no window exists (`current` and `adopt` in `words.rs`).
  - **The installer's choice comes first.** The installer stores the language picked in it under `HKCU\Software\hwcockpit\HardwareCockpit`, value `Installer Language`, a decimal language identifier. Where `ui.json` stores no language, the program stores that choice there at start, before the tray speaks and before the window asks for it (`installer_language` in `crates/hwcockpit-platform/src/desktop/language.rs`; `adopt_installer_language` in `crates/hwcockpit-ui/src/preferences.rs`, called from `crates/hwcockpit-ui/src/window.rs`; tests `the_installer_s_language_is_taken_where_none_is_stored` and `a_stored_language_outranks_the_installer`). A language stored already is never replaced. A silent installation stores no choice, and the display language decides as above.
- **No router.** The page is a value of the frame's state, named by an address (`#/hardware/cpu`) and stored as `last_page` (`crates/hwcockpit-ui/src/shell/route.rs`).
- **Where a file lives** (ADR-0152, in part superseded by ADR-0226): by who uses it, not by its name. Held by review alone: no test or lint finds a page's file used from outside its page; the compiler holds only the line to `hwcockpit-ui-core`, below.
  - What of the window needs no drawing lives in the crate `hwcockpit-ui-core`, which depends on no egui, winit or wgpu, so the compiler holds the line (`crates/hwcockpit-ui-core/Cargo.toml`): so far the pipe (`bridge.rs`), the requests (`requests.rs`), what Windows says of the service (`service.rs`), the wake function the model and the watch are given in place of the event loop's proxy (`wake.rs`), and the logic of the calibration, the proof run and a few figures (`calibration.rs`, `proof.rs`, `builds.rs`, `drives.rs`, `extent.rs`, `extremes.rs`, `fan_header.rs`, `memory.rs`). The window names each of them at its root (`use hwcockpit_ui_core::{bridge, …}` in `crates/hwcockpit-ui/src/window.rs`), so its files say `crate::bridge::…` on either side of the line. **Planned:** the model, the words, the curves, the charts' geometry, the made-up service and the preferences move there as well (ADR-0226); each still depends on something drawn (`docs/02-architecture/components.md`).
  - What exactly one page uses is in that page's module and folder, `crates/hwcockpit-ui/src/pages/<page>.rs` and `pages/<page>/` (`overview`, `curve_editor`, `setup_wizard`). What only the window's frame uses – header, side bar, status bar, command palette, log strip – is in `crates/hwcockpit-ui/src/shell/`; the dialogs the frame opens in `crates/hwcockpit-ui/src/dialogs/`.
  - What several of them use goes by subject where it has one – `charts/` (it draws a chart or decides how one looks), `curves/` (it reckons, edits or holds a curve), `words/` (it says something or chooses the language) – and otherwise by kind: a piece drawn on several pages to `components/`, the rest to the root of `crates/hwcockpit-ui/src/`.
  - A test stays beside its subject, in its module. What drives the whole window is in `crates/hwcockpit-ui/src/testing.rs` and `testing/`, the pictures in `crates/hwcockpit-ui/src/pictures.rs` and `pictures/`; both, and the made-up service (`mock.rs`, `mock/`), are compiled only with the feature `mock`. Code built only for such a test stands behind two attributes, `#[cfg(test)]` and `#[cfg(feature = "mock")]`, never one `cfg(all(test, ...))` (`rust-guidelines.md`, "What Clippy counts as a test").

## Licence header

Every source file of the project's own begins with the MPL-2.0 notice (ADR-0010): the SPDX line and the notice of the licence's Exhibit A, as a comment of the file's kind - `//` in Rust and JavaScript, `#` in PowerShell, `<!-- -->` in HTML, `/* */` in CSS; below a shebang or a doctype where a file has one.

```rust
// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
```

A file ported from LibreHardwareMonitor keeps its own header with the source citation (AGENTS.md, rule 6). Not the documentation under `docs/`, and not a file a generator writes. `scripts/check-licence-headers.ps1` checks it, as part of `test.ps1`.

## Hardware writes
- No write path without `restore()`; see `03-hardware/porting-checklist.md`.
- Unknown chips: read only.
- Every write is logged (debug level) with chip, register, old and new value.

## Documentation
- Every public function in `hwcockpit-hw` and `hwcockpit-engine` has doc comments.
- Architecture decisions exclusively as entries of the decision register (`docs/02-architecture/decisions.md`).
- **Markdown without hard wraps:** each paragraph, list item and block quote stands on one line, with no line break inside it; the editor wraps (decided on 2026-12-06). Code blocks, tables, HTML and comments keep their lines, and a generated file keeps what its generator writes (`docs/08-legal/third-party.md`). Comments in the source code and commit messages stay wrapped.
