# AGENTS.md – Working instructions for AI coding agents

This file is the canonical guide for all agents (Claude Code, Codex, Copilot, Cursor …) that work in this repository, and for the people who change it (`CONTRIBUTING.md`). `CLAUDE.md` imports it (`@AGENTS.md`) and adds nothing of its own.

## Project

**HardwareCockpit** – hardware command centre for Windows. Fan control plus monitoring of CPU, GPU, drives and memory. Rust, Windows 10/11 x64 only. Kernel driver: PawnIO. Template for the hardware layer: LibreHardwareMonitor (MPL-2.0). Shape: the service `hwcockpitd` (LocalSystem, the only process that writes to hardware), the UI `hwcockpit-ui` (egui, ADR-0218) and the CLI `hwcockpit`, connected by a named pipe (ADR-0005, ADR-0006). Overview: `docs/02-architecture/overview.md`.

Setup: Windows 10/11 x64. The toolchain is pinned in `rust-toolchain.toml`, and rustup installs it on the first `cargo` call; what else to install - the MSVC build tools, PawnIO - is in `docs/05-development/setup.md`. Commands marked *admin* below need an elevated terminal.

Read before every task:
- `docs/README.md` (structure and conventions)
- `docs/01-requirements/` and `docs/02-architecture/README.md` – what holds now is in the requirements and the present-tense documents
- the decision register (`docs/02-architecture/decisions.md`) – why it is so: one entry per decision, under the number the code cites it by ("ADR-0218"). Read the entries of the area the task touches, found by their area and a search for the subject. Their decisions are taken – do not question them; a decision is changed only by a new entry the user decides
- `docs/05-development/conventions.md`

## Language

- **Everything in the source is English:** identifiers, comments, doc comments, test names, commit messages, API, and the comments in `Cargo.toml`, `deny.toml` and the other build files. Reason: the project is being published (ADR-0011), and outside contributors must be able to read the code.
- **Error messages in library crates** (`thiserror`) and **log output** (`tracing`) are English – they end up in logs, bug reports and diagnostic bundles.
- **Documentation, the decision register, diagrams:** English, British spelling as in `README.md` (colour, behaviour, licence).
- **Answers to the user:** in the user's language.
- **The person behind the project** is not described in documentation, the decision register, code comments, test data or commit messages: no background or experience, no habits, preferences or reactions, no pronouns, nothing about one's own machines beyond the hardware that serves as evidence – not where they stand, what else runs on them or how they are reached –, no names, user names, real paths, host names, serial numbers or addresses. A decision reads "decided on 2026-10-17", a request "asked for on 2026-10-17"; a machine is named by its role and its hardware ("the test machine", "the notebook without a Super I/O chip"). Register dumps and logs are looked through for host names, user names and serial numbers before they are committed.
- **Texts visible to the user** in the UI and CLI: German as the default language, English as the second (NF-012). Notices from the service are language-neutral codes that the UI translates (`docs/02-architecture/ipc.md`).

## Naming scheme

- Brand `HardwareCockpit`, technically always `hwcockpit` (ADR-0292). Never shortened to "Cockpit" - not in a text, a title, a file name or a crate.
- Crates: `hwcockpit-hw`, `hwcockpit-platform`, `hwcockpit-engine`, `hwcockpit-ipc`, `hwcockpit-config`, `hwcockpitd` (service), `hwcockpit` (CLI), `hwcockpit-ui` (the window and the tray), `hwcockpit-ui-core` (what of the window does not depend on egui, ADR-0226). **No `hwcockpit-core`.**
- Sensor and control IDs as stable paths: `lpc/nct6798d/fan/2`.

## Hard rules (never break)

1. **No hardware write path without `restore()`** and without a test that checks the restore. The original state is saved before the first write.
2. **Unknown chips are only read, never written.** What counts as reading – entry sequence, choice of logical device, index, bank and address registers – is set by ADR-0087. A chip of a family whose register map is ported is not unknown; when such a family may be written while it is still unproven on a machine, and with which safeguards, is set by ADR-0173. A chip that contradicts its map (ADR-0043) is never written.
3. **`unsafe` only in `hwcockpit-hw` and `hwcockpit-platform`** (ADR-0012), every block with a `// SAFETY:` comment. All other crates set `#![forbid(unsafe_code)]`.
4. **No legacy port I/O drivers** (known to be vulnerable, flagged by Windows Defender), no kernel drivers of HardwareCockpit's own, no unchecked driver blobs. Only PawnIO modules from official releases, hash checked.
5. **No panics in the service path.** `unwrap`/`expect` only in tests.
6. **Licence:** logic ported from LHM → MPL-2.0 header and source reference (file, commit) in the Rust file. Take no code from GPL projects – only facts and ideas.
7. **No network access.** The service, the window and the CLI open no network connection of their own (NF-010, ADR-0005); there is no update check before 1.0 (ADR-0227).
8. **Load vendor DLLs dynamically**; a missing DLL must not prevent start-up.

## Way of working

- Small, focused changes. One topic per branch and pull request; what a pull request needs is in `CONTRIBUTING.md`.
- Before changing code: name the affected requirement IDs (`docs/01-requirements/`) and ADRs.
- Never make architecture decisions "in passing" in code or comments: write a proposed entry in `docs/02-architecture/decisions.md` under the next free number, by the rules at the head of that file - its area, `State: Proposed`, the options with what speaks for and against each, and the entries it would replace wholly or in part -, and the user decides. Once decided, the entry is condensed to what was decided, why, and what it was chosen over; an entry it replaces says "Changed in part by" or "Replaced by" with the new number. Nothing of a proposed entry is built before it is decided.
- Tests belong to the change. Engine changes: unit tests. Hardware changes: fixture tests against register dumps.
- `cargo fmt` and `.\scripts\test.ps1` before every commit. **The test script, not `cargo test` alone:** most of the window's tests need the feature `mock`, which nothing in the workspace switches on, and the script runs Clippy and rustdoc as CI runs them (`cargo lint`, with every feature; rustdoc with warnings as errors). A second command is a command that gets forgotten.
- Commits: Conventional Commits, with the scopes and the requirement IDs in the body as `docs/05-development/git-workflow.md` sets them (`feat(hw): …`, `fix(service): …`, `docs(decisions): …`).
- Before changing `crates/hwcockpit-hw/`, and whenever unsure about hardware behaviour: read the corresponding LHM file and cite it in the comment – never from memory, never guessed.
- Windows APIs through the `windows` crate (microsoft/windows-rs).
- **Documentation is not evidence (ADR-0054).**
  - A statement about the system's behaviour only holds if it names a citation in code or a test.
  - Before building on such a statement, read the citation.
  - Whoever changes code the documentation points at updates the documentation in the same commit.
  - Whoever writes documentation gives evidence or writes **Planned:**.
  - That the cited paths exist at all is checked by `scripts\check-docs.ps1` (runs as part of `test.ps1`). That the statement next to them is true is checked by nobody but the person who writes it – a green run is no evidence.
- What holds after a change goes into the document of its subject, in the present tense, in the same commit as the code; if it really touches a decision, into a proposed entry of the register.
- A new document begins with the status header of `docs/README.md`.

## What agents do NOT do

- Run hardware tests (`--features hw-tests`), or any other command that drives real fans, on their own. They run only with the user's explicit approval in the current conversation, and each such command is announced first with what it will do.
- Change what an entry of the decision register decides, why, or what it was chosen over. Whoever changes the code keeps an entry's "Described in", "Built in" and "State" true in the same commit; the decision itself changes only by a new entry the user decides.
- Add dependencies with a GPL licence.
- Maintain `docs/08-legal/third-party.md` or the mainboard chips' table of `docs/user-guide/compatibility.md` by hand (both are generated).

## Commands

```
cargo build --workspace
.\scripts\test.ps1                       # all tests: the crates, the window's with the feature mock, Clippy and rustdoc as CI runs them
cargo test --workspace                   # crates only, the window's tests without the feature
cargo test -p hwcockpit-ui --features mock   # the window's tests, all of them
.\scripts\guide-screenshots.ps1          # the user guide's pictures from the window's made-up service (docs/user-guide/images)
.\scripts\compare-pictures.ps1           # every shot of the window beside an earlier picture (target/pictures); -Keep keeps this run's
$env:UPDATE_SNAPSHOTS=1; cargo test -p hwcockpit-ui --features mock kept_pictures; $env:UPDATE_SNAPSHOTS=$null   # accept the window's changed kept pictures (crates/hwcockpit-ui/pictures, ADR-0218)
.\scripts\generate-compatibility.ps1     # the mainboard chips' table of the compatibility list, from the levels in the code (ADR-0290); -Check only compares (part of test.ps1)
cargo lint                               # Clippy as CI runs it: every target, every feature, warnings as errors (part of test.ps1)
cargo fmt --all
cargo run -p hwcockpitd -- --console      # service as a console process (admin; the service stopped first, ADR-0248)
cargo run -p hwcockpitd -- --diagnose --measure --only processor   # detailed report, one section (admin)
cargo run -p hwcockpit -- status          # CLI against the running service
cargo run -p hwcockpit-ui                 # the window against the running service
cargo run -p hwcockpit-ui --features mock -- --mock   # the window with a made-up service and machine
```

The window needs the running service to show anything: without it the hardware pages do not even appear in the side bar, and the curve editor waits for a configuration.

`--mock` puts a made-up service and machine in place of the real ones (`crates/hwcockpit-ui/src/mock.rs`): every page with live readings, writes kept in memory. Its states are chosen by arguments of the form `--mock-<parameter>=<word>`: the module comment of `mock.rs` lists every parameter with the words it takes and what each makes of the made-up machine, and `crates/hwcockpit-ui/src/mock/address.rs` reads them (a word it does not know is said in the log and the default taken). For example `--mock-scenario=offline` is a service that is gone after four seconds, `--mock-cpu=amd` a Ryzen with one chiplet, `--mock-rights=manage` a session with the right "Verwalten". Without them the made-up machine is the scenario `normal`, whose answers `mock/parity.rs` holds to `mock/golden.json`. A run with `--mock` keeps its preferences and its log in a folder of its own, `%TEMP%\HardwareCockpit-mock\`, and never touches the installed window's (`own_folder` in `mock.rs`). For development, design review, the pictures and the tests only – it never ships: the feature `mock` is switched on by nothing in the workspace (`crates/hwcockpit-ui/Cargo.toml`), and `scripts/build-installer.ps1` builds without it.

## Structure

The map; every module begins with a comment that says what it holds.

```
hwcockpit/
├── AGENTS.md, CLAUDE.md, README.md, CONTRIBUTING.md, SECURITY.md, LICENSE, THIRD-PARTY-NOTICES
├── Cargo.toml                 # workspace and its lints; the aliases `cargo lint` and `cargo neutral` in .cargo/config.toml
├── .github/                   # CI workflows and the issue forms
├── build/                     # code the crates' build scripts share
├── fuzz/                      # fuzz targets (docs/06-quality/fuzzing.md)
├── scripts/                   # test.ps1, the checks it runs, the generators, the installer build
├── crates/
│   ├── hwcockpit-hw/           # hardware access – unsafe allowed
│   │   └── src/
│   │       ├── motherboard/   # the mainboard's chips over LPC: Super I/O (Nuvoton, ITE, Winbond, Fintek), the ASUS and Nuvoton embedded controllers, the board table, the bus lock, taking an output over and giving it back
│   │       ├── cpu/           # Intel and AMD processors: temperatures (ADR-0020), cores, load, AMD's SMU table, Intel's telemetry
│   │       ├── gpu/           # graphics (ADR-0024): Intel through D3DKMT and IGCL, NVIDIA through NVAPI with its coolers, AMD
│   │       ├── memory/        # usage (ADR-0032), the modules' temperatures over the SMBus, the memory controller, what the firmware names
│   │       ├── storage/       # drives (ADR-0033): storage IOCTLs, NVMe health, SATA SMART
│   │       ├── network/       # interface throughput (ADR-0035) and the wireless radio
│   │       ├── controller/    # USB coolers, fan controllers and power supplies over HID (ADR-0015)
│   │       ├── acpi/          # the firmware's own interfaces through WMI: the ASUS fans
│   │       ├── probe/         # the sections of the detailed hardware report (ADR-0187)
│   │       ├── pawnio.rs, pawnio/, modules.rs   # the driver binding and the Pawn modules handed to it (ADR-0004)
│   │       ├── battery.rs, rapl.rs, pnp.rs, fingerprint.rs, hid.rs   # the battery, the energy counters, Plug and Play, device digests, the HID transport
│   │       └── sensors.rs     # result types shared by all classes
│   ├── hwcockpit-platform/     # Windows system functions without hardware (service, pipe ACL, token, the WLAN binding ADR-0279) – unsafe allowed
│   ├── hwcockpit-engine/       # sensors, curves, control – platform neutral, no hardware
│   ├── hwcockpit-ipc/          # protocol service ↔ UI/CLI – platform neutral
│   ├── hwcockpit-config/       # configuration model, versioning, migration – platform neutral
│   ├── hwcockpitd/             # Windows service
│   ├── hwcockpit/              # CLI
│   ├── hwcockpit-ui-core/      # what of the window does not depend on egui (ADR-0226): the pipe, the typed requests, a page's logic – no egui
│   └── hwcockpit-ui/           # the window (egui, ADR-0218) and the tray
│       ├── src/               # by who uses a file (ADR-0152); what needs no drawing in hwcockpit-ui-core
│       │   ├── window.rs, app.rs   # the program, its event loop and the window
│       │   ├── pages/<page>/  # what one page uses: overview, processor, …, curve_editor, setup_wizard
│       │   ├── shell/         # what only the frame uses: header, side bar, status bar, palette, log strip
│       │   ├── dialogs/       # the dialogs the frame opens
│       │   ├── charts/, curves/, words/   # shared, by subject
│       │   ├── components/    # shared pieces; the rest of the shared logic at the root
│       │   ├── tray.rs        # the tray; the pipe to the service is hwcockpit-ui-core's bridge.rs
│       │   ├── mock.rs, mock/ # the made-up service of `--mock`, never shipped
│       │   └── testing.rs, testing/, pictures.rs, pictures/   # the window driven and drawn in tests
│       └── pictures/          # the kept pictures the tests hold the window to
└── docs/                      # see docs/README.md; register dumps for tests in docs/03-hardware/register-dumps/
```
