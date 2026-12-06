Status: Valid | Updated: 2026-11-15

# Rust project guidelines

How the Cargo workspace is set up: toolchain, manifests, lints, rules, CI and build profiles. Complements `conventions.md` (language, naming scheme, ground rules) and `components.md` (crate cut). The files themselves come into being with M0.

> Principle: everything that can be checked by machine belongs in lints and CI, not in a document. Only the decisions no tool can enforce are written here – and the configuration that enforces them.

## 1. Toolchain

`rust-toolchain.toml` in the repository root fixes compiler and components for all developers and the CI:

```toml
[toolchain]
channel = "1.99.1"
components = ["rustfmt", "clippy"]
targets = ["x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu"]
```

- **Fixed version instead of `stable`:** reproducible builds; new Clippy lints do not turn the CI red overnight. Price: the version is raised deliberately, as a commit of its own (`build:`) with an eye on new lints.
- `x86_64-unknown-linux-gnu` is not a target system (ADR-0002), but serves as proof of the platform neutrality of `hwcockpit-engine`, `hwcockpit-config` and `hwcockpit-ipc` (section 6).
- **MSRV** is the pinned version. HardwareCockpit is an application, not a library; a more conservative policy ("stable minus N") would only be needed once crates are published.
- Nightly only when a concrete feature forces it – then with the reasoning in an ADR.

## 2. Workspace and manifests

Root `Cargo.toml`:

```toml
[workspace]
resolver = "3"
members = ["crates/*"]

[workspace.package]
edition = "2024"
rust-version = "1.98"
publish = false            # until the licence is decided (ADR-0010)

[workspace.dependencies]
# one place for all versions; concrete selection with M0
serde = { version = "1", features = ["derive"] }
thiserror = "2"
tracing = "0.1"
```

- Every member crate inherits with `edition.workspace = true`, `rust-version.workspace = true` and `serde = { workspace = true }`.
- `Cargo.lock` is checked in.
- No `license` field as long as ADR-0010 is open; `publish = false` prevents accidental publishing.

## 3. Formatting and lints

`cargo fmt` is binding, the CI enforces `--check`. A `rustfmt.toml` only for a justified deviation – the default style is the common denominator.

Lints live centrally in the manifest (workspace `Cargo.toml`, `[workspace.lints]`), not as `#![deny(...)]` in the code. The block there is the source; here is what it wants (adopted on 2026-10-04):

- **`unsafe`** (rule 3): `undocumented_unsafe_blocks`, `multiple_unsafe_ops_per_block` (one operation per block, so that every SAFETY comment speaks for exactly what it covers), `missing_safety_doc`, `mem_forget` and `unsafe_op_in_unsafe_fn` are `deny`. The other way round, `unnecessary_safety_comment` and `unnecessary_safety_doc` warn: a SAFETY comment or a `# Safety` section where nothing is unsafe. The first reads the words "SAFETY:" anywhere in the comments above an item, the crate's own documentation at the top of a file included, so prose about such comments writes `SAFETY` without the colon (`crates/hwcockpit-hw/src/lib.rs`, `crates/hwcockpit-platform/src/lib.rs`). `fn_to_numeric_cast_any` is `deny`.
- **Panics** (rule 5): `unwrap_used`, `expect_used`, `panic`, `todo`, `unimplemented`, `dbg_macro` are `deny`; `clippy.toml` allows the first three in tests. `string_slice` warns. `unreachable` warns as well; a test that has to fail on a case says `panic!`, which `clippy.toml` allows there. `exit` warns: ending the process skips every destructor and every clean stop after it, and the four functions that end it on purpose say why with `#[expect]` - `regulate_catching_a_panic` in `crates/hwcockpitd/src/control.rs` (ADR-0052), `refuse_a_second_run` and `run_restore_only` in `crates/hwcockpitd/src/main.rs`, and `line` in `crates/hwcockpit/src/main.rs`.
- **Errors and numbers** (adopted on 2026-11-15): `map_err_ignore`, `unused_result_ok`, `float_cmp_const` and `lossy_float_literal` warn. Where a `map_err(|_| ...)` dropped a cause that says something, the cause is kept: the window's decoding of a configuration goes through `Failure::logged` (`crates/hwcockpit-ui-core/src/bridge.rs`), which says it in the window's log. The same for four more, decided on 2026-11-15: a failed write of a takeover keeps its cause as text (`TakeoverError::Unwritable`, `crates/hwcockpit-hw/src/motherboard/takeover.rs`), a message the service cannot write as JSON keeps serde's (`Unsent::Unwritable`, `crates/hwcockpitd/src/ipc/transport.rs`), why the pipe did not lead to the service is said in the window's log once for each change (`Heard` in `bridge.rs`), and a question let go unanswered is `unreachable` there rather than `timeout` (`unanswered` in `bridge.rs`). Where it says nothing - an out-of-range conversion, a null byte the message names already, a pipe that did not take a client's bytes - or where the error is a code with no room for one (`Unread`), the site says so with `#[expect]`.
- **Rust** (the same day): `unnameable_types`, `unused_qualifications`, `unused_lifetimes` and `unit_bindings` warn, `non_ascii_idents` is `deny`. `unnameable_types` was set in `hwcockpit-ipc` alone before. The build scripts include `build/identity.rs`, which names what it uses by its full path; the scripts therefore import none of those names (the comment at its top).
- **Rustdoc:** `[workspace.lints.rustdoc]` makes `broken_intra_doc_links`, `private_intra_doc_links` and `invalid_codeblock_attributes` `deny`, so a broken link fails `cargo doc` without `-D warnings` as well; `bare_urls` warns.
- **Output:** `print_stdout` and `print_stderr` warn; the CLI, the installer and the example `read-dump` allow them in their root via `#[expect]`.
- **Exceptions:** `allow_attributes` and `allow_attributes_without_reason` are `deny` – only `#[expect(…, reason = "…")]`.
- **`missing_debug_implementations`** warns.
- **Deliberately not:** `let_underscore_drop` (110 hits on 2026-10-04, almost all discarded results of clean-up calls; the dangerous case, a lock guard, is caught by `let_underscore_lock`, which Clippy forbids anyway). `tests_outside_test_module` (25 hits on 2026-11-15 once the test code had its two attributes - see "What Clippy counts as a test" below -, every one of them a test only ever built as a test: in the integration tests under `tests/`, whose files the lint does not take for test modules, 17 of them inside a proptest macro). Both are said in `Cargo.toml` where they would stand.
- **Crate-local:** `missing_errors_doc` in `hwcockpit-config`, `hwcockpit-ipc` and `hwcockpit-engine`. `indexing_slicing` warns in the four crates of the service path, `hwcockpitd`, `hwcockpit-hw`, `hwcockpit-platform` and `hwcockpit-engine`, set in each one's root (`#![warn(clippy::indexing_slicing)]` in `crates/hwcockpitd/src/main.rs` and in the `lib.rs` of the other three): an index or a slice out of range is a panic that `unwrap_used` does not see. Instead `get`, `get_mut`, iterators with `zip` and `take`, `split_first_chunk` and slice patterns; a fallback that cannot occur is written as one, with a comment why. The only `#[expect]` are on the two compile-time checks of the NCT register tables (`crates/hwcockpit-hw/src/motherboard/nct.rs`, `nct/newer.rs`), where an index out of range stops the build. Turned on on 2026-11-11 with all 174 sites it found at once (118 in `hwcockpit-hw`, 39 in `hwcockpitd`, 13 in `hwcockpit-engine`, 4 in `hwcockpit-platform`).
- **`indexing_slicing` as a ratchet** in the other five (adopted on 2026-11-15): `hwcockpit-ipc` and `hwcockpit-config`, which the service runs as well, and `hwcockpit-ui-core`, `hwcockpit-ui` and the command line, again with `#![warn]` in each root (`lib.rs`, `crates/hwcockpit-ui/src/window.rs`, `crates/hwcockpit/src/main.rs`). The sites found that day are not rewritten but frozen: each file that indexed starts with a file-wide `#![expect(clippy::indexing_slicing, reason = "...")]`, to be dropped when the file is next worked on, and a new file is held to the lint from the start. 95 files: 85 in `hwcockpit-ui`, 15 of them the made-up service (`mock/`), 5 in the command line, 3 in `hwcockpit-ui-core`, one each in `hwcockpit-config` (`validate.rs`) and `hwcockpit-ipc` (`codec.rs`); in the command line's root itself the expectation stands on `main` alone, since a file-wide one there would cover the whole crate.
- **What Clippy counts as a test:** the allowances of `clippy.toml` hold in a function marked `#[test]` and in an item behind a plain `#[cfg(test)]`; an item behind `cfg(all(test, ...))` is not one to it. So code built only as a test whose condition has a second part is always written as two attributes, `#[cfg(test)]` first and then the other condition - `#[cfg(test)]` and `#[cfg(feature = "mock")]` for the window's code against its made-up service, as at `mod pictures` in `crates/hwcockpit-ui/src/window.rs` -, never as one `cfg(all(test, ...))` (decided on 2026-11-15). `scripts/check-licence-headers.ps1`, run by `test.ps1`, fails on the one-attribute form in `crates/`. The window's tests that read its sources leave out every item behind a `#[cfg(test)]` wherever it stands, not only the module at a file's foot (`crates/hwcockpit-ui/src/sources.rs`). A condition that also holds outside tests is not test code and stays as it is: `cfg(all(windows, any(test, feature = "test-support")))` in `crates/hwcockpit-platform/src/folder.rs` builds its item for the feature too.
- **`f32::max` and `f32::min` in the engine:** both give the other number where one is `NaN`, so a curve that cannot be computed passes for a number - where a blind input is to make a mix blind (ADR-0080) and a `NaN` is to become no value. `crates/hwcockpit-engine/clippy.toml` names them in `disallowed-methods`. Clippy reads the nearest `clippy.toml` and no other, so that file repeats the workspace's allowances for tests. Each of the 22 uses found on 2026-11-15 says with `#[expect]` why no `NaN` reaches it or why the other number is the answer wanted - `Percent::max` and `Percent::min` among them (`crates/hwcockpit-engine/src/model.rs`), which keep `f32`'s behaviour by design.

In every crate `[lints] workspace = true`. `clippy.toml` allows `unwrap`, `expect`, `panic!` and indexing in tests; the engine's own `clippy.toml` the same.

- **Separation:** `warn` in the manifest, `-D warnings` in the CI. Locally nothing blocks, no warning lands in `main`.
- `clippy::pedantic` is deliberately loud: switch it on and allow unsuitable lints selectively.
- Exceptions in the code with `#[expect(…, reason = "…")]` instead of `#[allow]`, so that outdated exceptions stand out.
- **`unsafe_code` is deliberately not in the workspace:** `forbid` could no longer be lifted in `hwcockpit-hw` and `hwcockpit-platform`. Instead, all remaining crates carry `#![forbid(unsafe_code)]` in their root (AGENTS.md, rule 3; ADR-0012). The CLI allows `print_stdout` in its root via `#[expect]`.

## 4. Rules no tool enforces

The basis is the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/) and the official Style Guide (which `rustfmt` implements). Project-specific, in addition to `conventions.md`:

### Errors and panics
- `thiserror` in library crates, `anyhow` only at the application boundary in the binaries.
- Panics are for programming errors, not for expectable error states. `expect("…")` only with a reason why the case is impossible.

### Async
- **No `tokio` in the project's own code, no asynchronous runtime.** Until 2026-09-30 this said "`tokio` only where I/O requires it: `hwcockpitd`, `hwcockpit-ui`, pipe transport"; it was never like that, and ADR-0060 decided on concurrency without it. No crate of the project names it in its `Cargo.toml`, and `cargo tree -p hwcockpitd -i tokio` does not find it in the service at all. Nor in the window: `cargo tree -p hwcockpit-ui -i tokio` finds no package of that name (2026-11-08).
- Instead, ordinary operating system threads: the control loop in a thread of its own, one sampler thread for each source that is only read, and one for each connection. Sharing is done through `Mutex` and atomics, not through channels (`02-architecture/components.md`).
- The reason is not taste: a `DeviceIoControl` that hangs cannot be cancelled, only locked away on a thread of its own – and a thread that nobody collects any more is an occupied worker in an async runtime (`crates/hwcockpit-engine/src/sampling.rs`, module header).

### Dependencies
- A new dependency only after checking maintenance state, licence and size of the transitive tree. The service is held to a stricter standard than the UI.
- No GPL (rule 6) – `cargo deny` checks this in the CI run, against the allow list of `deny.toml`; `about.toml`, field `accepted`, keeps the same list for the licence list.
- `default-features = false` where it saves ballast; keep the project's own features additive.
- **Where the project and a dependency pull in the same crate, one version is the aim**. As of 2026-11-08 `windows` is one copy, 0.62.2, shared with the window's accessibility layer (`cargo tree --workspace -e normal -i windows@0.62.2`). `cargo deny` reports duplicate versions as a warning (`deny.toml`, `[bans]`, `multiple-versions`); `cargo tree -d --workspace -e normal` lists 16 entries on the target system (2026-11-08).

### Documentation
- Doc comments for everything public, examples as doctests.
- `missing_docs` is active as a warning; that is the lower limit, not the goal.

## 5. Tests

Levels and rules are in `06-quality/test-strategy.md`. Tools:

- All tests run through `scripts\test.ps1`: `cargo test --workspace`, and the window's tests with its made-up service as well, `cargo test -p hwcockpit-ui --features mock` without a filter by name, since nothing else switches the feature on (ADR-0218); with `-Nextest`, `cargo nextest run --workspace` and the doctests with `cargo test --workspace --doc` instead, where `cargo-nextest` is installed. `insta` for snapshots of register decoding (`06-quality/test-strategy.md`).
- `proptest` for properties of the engine (monotonicity, limits), `criterion` for benchmarks (`crates/*/benches/`).
- `cargo miri test` only for the platform-neutral crates and the pipe's read buffer, by hand (section 6). Miri cannot execute FFI calls and therefore cannot check the core of `hwcockpit-hw` – there, fixture tests remain the means of choice.
- Hardware tests (`--features hw-tests`) never run in the CI.
- **`cargo test --all-features` is not a harmless command** (ADR-0100): it switches `hw-tests` on as well. On a machine with PawnIO, run elevated, the round trip of `crates/hwcockpit-hw/src/motherboard/superio.rs` writes to the board's chip as soon as `HWCOCKPIT_HW_TEST_OUTPUT` names an output, and the driving test moves a fan as soon as `HWCOCKPIT_HW_TEST_DRIVE` names one. Without either variable both do nothing. `cargo lint` sets `--all-features` too, but only compiles. Set neither variable in a shell that runs anything else.

## 6. CI

What runs on every push and pull request is in `.github/workflows/ci.yml`; in this order:

```sh
cargo fmt --all --check
cargo lint                                   # alias: clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo neutral --locked                       # alias: check of the neutral crates for Linux
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
.\scripts\test.ps1                           # crates with doctests, the window's tests with its made-up service, Clippy and rustdoc again, doc paths
cargo build --workspace --release --locked
cargo machete
cargo deny --locked check licenses bans sources
cargo deny --locked check advisories         # not blocking
```

The neutrality check is the proof that the platform-neutral crates have stayed neutral (ADR-0002, ADR-0012). The release build checks the bolt against `panic = "abort"` on the profile that is actually shipped. A separate MSRV run is not needed, because MSRV and the pinned toolchain are identical.

By hand, through the actions page, `.github/workflows/heavy.yml` starts the heavy runs: test coverage (`cargo llvm-cov`), Miri over the neutral crates and the pipe's read buffer, mutation tests of the engine and of what hands the fans back and takes them over (`cargo mutants`; `restore.rs`, `recovery.rs`, `machine.rs`, `watchdog.rs` and `control.rs` of `hwcockpitd`, `motherboard/takeover.rs` of `hwcockpit-hw`), the fuzz targets for five minutes each (`cargo fuzz`), the unsafe inventory of the service including dependencies (`cargo geiger`) and the benchmarks. Each run is a job of its own and depends on no other. They do not run on every push, because each one takes a quarter of an hour to hours (decided 2026-10-04). The fuzzing has its own guide in `06-quality/fuzzing.md`. Every tool is installed at a pinned version, and `actions/checkout` is named by the commit of its tag.

| Tool | Purpose |
|---|---|
| `cargo-deny` (`deny.toml`) | RustSec advisories, licences (GPL forbidden), duplicate versions, allowed sources. Installation: `cargo install cargo-deny --locked`. The project's own crates are exempted through `private = { ignore = true }`; they have been MPL-2.0 since ADR-0010, and `LICENSE` in the root directory applies to all of them |
| `cargo-about` (`about.toml`, `about.hbs`) | Provides `08-legal/third-party.md`. It is not the tool that is called, but `scripts\generate-notices.ps1`. Installation: `cargo install cargo-about --features cli` (without `--features cli` no command line is produced). Caution: the order of `accepted` in `about.toml` decides which licence applies in the case of multiple licensing. Do not maintain by hand |
| `cargo-machete` | Find unused dependencies |
| Caching of the `target` directory | **Planned:** shorter runs on the hosted runner, which starts empty every time |

The CI runs on GitHub's hosted Windows runner (`build.md`).

## 7. Build profiles

```toml
[profile.release]
lto = "thin"
codegen-units = 1
panic = "unwind"
debug = "line-tables-only"

[profile.release.package.hwcockpit-engine]
overflow-checks = true
# likewise hwcockpit-hw, hwcockpitd, hwcockpit-platform, hwcockpit-ipc and hwcockpit-config

[profile.dev]
debug = "line-tables-only"

[profile.dev.package."*"]
opt-level = 2
```

The workspace `Cargo.toml` is authoritative; the block here is an excerpt.

- **`panic = "unwind"`** is a safety decision, not a matter of taste (ADR-0052). Until 2026-09-28 this said `abort`, justified by the panic hook already giving the controls back. In the most likely case that is not true: if the control loop panics, it is itself holding the hardware lock, `try_lock` fails on the thread's own lock — and without unwinding there is neither the handback by the loop nor the one by the watchdog. The fans would then stay at their last value until the service restarts, in the worst case at "off". With unwinding the loop catches its own panic, gives back through the poisoned lock and ends with code 3. **`hwcockpitd` aborts the build** if somebody sets this profile back (`compile_error!` at the top of `main.rs`) — a test cannot guard this, because Cargo always builds tests with unwinding. Cost: somewhat larger program files due to the unwinding tables.
- **`overflow-checks = true`** for `hwcockpit-engine`, `hwcockpit-hw` and `hwcockpitd` (ADR-0088). A wrapped integer value would there be an arbitrary duty or reading; with the check it becomes a panic, and under ADR-0052 that ends with a handback to the firmware and a restart. Before switching it on, on 2026-10-04 all places were reviewed that Clippy's `arithmetic_side_effects` reports in the three crates (96 in `hwcockpit-hw`, 16 in `hwcockpit-engine`, 42 in `hwcockpitd`). Two could really overflow and are fixed: `rpm_for_duty` with a speed that drops between two duties (`crates/hwcockpit-engine/src/calibration.rs`, test `a_speed_that_dips_between_two_duties_is_read_between_them`), and the sum of two durations in `crates/hwcockpit-engine/src/identify.rs`. Cost, measured with `cargo bench` (`crates/hwcockpit-engine/benches/regulation.rs`, `crates/hwcockpit-hw/benches/decode.rs`): a control pass over eight outputs 0.96 → 1.30 µs, the planner 2.94 → 3.12 µs, decoding an NCT6779D 0.95 → 0.99 µs – per one-second tick. Likewise for `hwcockpit-platform`, the buffer lengths and offsets of the service's Windows calls, and for `hwcockpit-ipc` and `hwcockpit-config`, which read what the service is handed from outside – the framing and messages of the pipe, the configuration and its check (decided on 2026-11-14; the fifteen sites Clippy names in the two were read on that day, none is reached by a number from outside). All three are linked into the UI and the CLI as well and trip there too (`Cargo.toml`, `[profile.release.package.*]`). The UI's and the CLI's own crates stay without; there is no safe state there for a panic to lead into.
- **`debug = "line-tables-only"`** keeps backtraces in logs and diagnostic bundles usable (`07-operations/support.md`). Under MSVC the information ends up in a PDB next to the EXE. The PDB is not shipped: the build of the installer rewrites the build paths in it and packs the three into an archive that is kept with the release (ADR-0196, `07-operations/release-process.md`, section 2). A backtrace only names functions and lines when the PDB of that very build lies beside the program as it is taken (`07-operations/support.md`, "Reading a backtrace").
- **`debug = "line-tables-only"` in the dev profile** as well, since 2026-11-09: a backtrace from a debug build or a failing test still names file and line, a debugger no longer shows local variables. With full debug information every test binary of the workspace was large, and `target` had grown past 300 GB.
- `opt-level = 2` for dependencies keeps debug runs usably fast without compiling the project's own code slowly.

## 8. Checklist for setting up the repository (M0)

- [ ] `rust-toolchain.toml`
- [ ] `Cargo.toml` with `[workspace.lints]` and `[workspace.dependencies]`
- [ ] `Cargo.lock` checked in
- [ ] `clippy.toml`; `rustfmt.toml` only if needed
- [ ] `deny.toml`
- [ ] `.cargo/config.toml` with aliases, e.g. `lint` and `neutral` for the platform neutrality check
- [ ] CI definition (`build.md`)
- [ ] `README.md`
- [ ] `CHANGELOG.md`, generated from the commits (`git-workflow.md`)
- [ ] `LICENSE` – open until ADR-0010
- [ ] `CONTRIBUTING.md` – only with publication (ADR-0011)

## 9. Open points

- Concrete dependencies and versions with M0.
- Rules for raising the pinned toolchain (rhythm, who checks the new lints).
