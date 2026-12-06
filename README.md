# HardwareCockpit

Control centre for the hardware of a Windows PC: fans, temperatures, voltages and load - monitored, controlled and displayed in one place. Fan control with curves of several kinds, custom sensors and a calibration per fan, plus monitoring of CPU, GPU, storage and memory.

> **⚠ ALPHA - a very early development version.** Its packages are pre-releases - the first is 0.1.0-alpha.1, under [Releases](https://github.com/AZ9W/hwcockpit/releases) - and HardwareCockpit is not ready for everyday use. Much of what it does has not been tested in full on real hardware: many chips, cards and devices are read and written from their published maps and checked against register dumps and made-up devices only. HardwareCockpit hands every fan back to the BIOS when it stops, crashes or hangs, but until a part has been proven on a machine, watch your temperatures when you let it drive your fans - and expect things to change, break and move between versions.

**As a monitoring tool it can be used today.** A fresh installation controls no fan: its one profile assigns nothing, and every fan stays with the BIOS until you assign a curve or run the first-run setup. Reading is built to be harmless: the mainboard chip is only read, under the system-wide bus lock, and nothing is written to a fan register; memory modules are only asked for their temperature, and nothing on them is changed. What carries more risk is switched off as HardwareCockpit ships it and says so where you switch it on - reading the embedded controller, the processor's SMU table and the ASUS firmware's fans - and the detailed report's extra ticks warn that they can, at worst, hang the machine. Fan control is the part that still needs testing on as many different boards, cards and coolers as possible: reports from your hardware help most (see below).

The hardware layer - the actual core of the project - is being built right now.

What works today: reading the mainboard's Super I/O chip (Nuvoton, ITE, Winbond and Fintek families), Intel and AMD processors, NVIDIA, AMD and Intel graphics, memory, NVMe/SATA drives, network throughput, a notebook's battery, USB coolers, fan controllers and power supplies, and - on supported ASUS boards and notebooks - the embedded controller and the firmware's fans; and showing all of it in the UI and on the command line. Writing to fans, always with its restore path, is enabled for the Nuvoton NCT6791D group, whose write path has been proven on a real board, and for the other Super I/O families, NVIDIA coolers and several USB coolers on their published maps: those outputs are marked "unchecked" in the window until a proof run on the machine has passed, and some are only written after it (ADR-0173). Much of the newer hardware support is tested against register dumps and constructed devices but not yet checked on real hardware (`docs/01-requirements/hardware-matrix.md`).

How to install and use it: the [user guide](docs/user-guide/README.md).

<table>
  <tr>
    <td><img src="docs/user-guide/images/readme-overview-light.png" alt="The overview in the light theme"></td>
    <td><img src="docs/user-guide/images/readme-overview-dark.png" alt="The overview in the dark theme"></td>
  </tr>
  <tr>
    <td align="center">The overview, light</td>
    <td align="center">… and dark, following Windows</td>
  </tr>
</table>

## A look inside

The pictures are of the window's development mode, a made-up machine with a 16-core Core i9 and an NVIDIA card in the middle of a game (`scripts/guide-screenshots.ps1`).

**The processor**, every core in rows - temperature against the throttling point, clock with the performance and efficient cores told apart, load and voltage, each with where it lay over the last hour:

![The processor page with sixteen cores in rows](docs/user-guide/images/readme-processor.png)

**The graphics card** - temperature, fan, load and clock with their last hour, the engines and the memory:

![The graphics page of an NVIDIA card under load](docs/user-guide/images/readme-graphics.png)

**Fan control** - profiles as tabs, curves drawn and dragged in the editor, with the fans each curve drives, the hysteresis band and the hardware's limits shown where they bite:

![The curve editor on the profiles and curves page](docs/user-guide/images/readme-fan-control.png)

**The signal path** - which sensor feeds which curve, and which curve drives which fan, right now:

![The outputs page with its signal path](docs/user-guide/images/readme-outputs.png)

## Helping with your hardware: reports and register dumps

Most chips, cards and devices HardwareCockpit knows come from published register maps, and a map becomes proven only when a real machine confirms it. A report from your machine is the fastest way there - and the only way for a chip HardwareCockpit does not know yet.

**What to send.** On the settings page, under **Hardware report**:

- **Create report…** - what the service reads right now: the detection of the Super I/O chip, its complete register block as a hex table, and every reading with the registers it comes from and how HardwareCockpit interprets them. For a chip HardwareCockpit does not recognise, the configuration space of every slot that answers instead, so that it can be identified later without going back to the machine. It only reads; no fan is driven.
- **Create detailed report…** - a minute of readings taken once a second, also without the service running. Ticks add a load, the processor firmware's table or the memory controller's registers; each says what it risks before you choose it.
- **Create diagnostic bundle…** - for a problem rather than a chip: the report together with the service's state, the configuration and the last two days of the logs. Before reproducing the problem, set the **Log level** to **Verbose**.

Without the window, in an administrator terminal in the program folder: `hwcockpit-service.exe --diagnose` writes the report as `hwcockpit-report-<token>.txt`, and `hwcockpit-cli report --detailed` the detailed one.

**What makes a report useful.** Add what the BIOS shows for the same machine at the same time - fan speeds, temperatures, voltages - and which header each fan is plugged into. A value that differs between the BIOS and the report points straight at the line of the map that is wrong.

**What it contains about you.** Nothing it does not need. A report names neither the computer nor a serial number: it names itself by a random token, and serial numbers appear only as pseudonyms that change with every report. The diagnostic bundle also replaces your account, domain, computer name and profile folder in the logs. Every report is plain text, shown to you before it is saved, and saved only where you choose - HardwareCockpit sends nothing anywhere. Read it before you pass it on.

**Where to send it.** Attach the file to an issue that names the board, the processor and the graphics card, and what you expected to see - the issue form "Hardware report" asks for each of them, and "Proof run" for the record of a passed or failed **Prove writing**. Register dumps that confirm or correct a map are kept as test fixtures in `docs/03-hardware/register-dumps/` and checked by the tests from then on; `CONTRIBUTING.md` says what happens with a report, and `docs/user-guide/compatibility.md` what is checked so far.

More: the [user guide's troubleshooting page](docs/user-guide/troubleshooting.md#reports) and, for developers, `docs/07-operations/support.md`.

## Shape

A service does the controlling, the user interface only looks on:

- **`hwcockpitd`** - Windows service running as LocalSystem, owning the control loop and the watchdog. The only process that writes to hardware.
- **`hwcockpit-ui`** - user interface (egui), with the tray, unprivileged.
- **`hwcockpit`** - command line for automation and diagnostics.

They talk over a named pipe using JSON-RPC 2.0. The reasoning behind all of this is in the decision register, `docs/02-architecture/decisions.md`.

```
 hardware ──PawnIO / Win32 / vendor DLLs──▶ hwcockpitd ──\\.\pipe\hwcockpit──▶ hwcockpit-ui ──frames──▶ window, tray
                                             (reads,       (JSON-RPC 2.0)  └──▶ hwcockpit (CLI)
                                              regulates,
                                              publishes)
```

### Crates

| Crate | Kind | Purpose |
|---|---|---|
| `hwcockpit-hw` | library | Hardware access: PawnIO binding, Super I/O (Nuvoton, ITE), CPU (MSR/SMN), GPU (D3DKMT, Intel IGCL, NVAPI), memory, storage IOCTLs, network, USB HID. Knows nothing about the engine. `unsafe` allowed. |
| `hwcockpit-platform` | library | Windows plumbing without hardware: named pipe with its DACL, client identity, service control, power notifications, event log, autostart, single instance. `unsafe` allowed. |
| `hwcockpit-config` | library | Configuration model, JSON schema, migration and validation. Platform neutral. |
| `hwcockpit-engine` | library | The `Backend` trait, curves, custom sensors, the regulator with its emergency rule, fan calibration. Pure computation, no I/O, platform neutral. |
| `hwcockpit-ipc` | library | JSON-RPC 2.0 messages, length-prefixed codec, a generic client. Platform neutral. |
| `hwcockpitd` | binary | The service: control loop, watchdog, adapters from `hwcockpit-hw` to `Backend`, pipe server, config store, in-memory history, install/uninstall. |
| `hwcockpit` | binary | Command line against the running service. |
| `hwcockpit-ui` | binary | The window (egui, drawn by wgpu), the tray and the notifications. |
| `hwcockpit-ui-core` | library | What of the window does not depend on egui: the pipe client, the requests typed by the protocol's methods, a page's logic (ADR-0226). |

Only `hwcockpitd` depends on `hwcockpit-hw`. Every crate except `hwcockpit-hw` and `hwcockpit-platform` sets `#![forbid(unsafe_code)]`.

### How a reading travels

1. **Acquisition.** `hwcockpit-hw` reads the chip, CPU, GPU or drive. Kernel access goes through the signed PawnIO driver and its hash-checked modules, and vendor DLLs are loaded at runtime. If one of them is missing, only that part goes dark.
2. **Regulation.** Once per cycle (1 s by default) the service's control loop:
   - reads every backend under a single hardware lock;
   - computes custom sensors;
   - lets the engine decide each fan's duty;
   - writes only what changed;
   - publishes a frame and appends it to the history.

   A watchdog thread, a panic hook, a power listener and a restore file on disk return the fans to the firmware if anything goes wrong.
3. **Publication.** One thread per pipe client picks up new frames and pushes them as `sensors.frame` notifications. A frame holds every value in layout order. These threads never take the hardware lock, so a stuck client cannot stall regulation.
4. **Display.** The window's bridge thread receives frames and hands them to the window's model (`crates/hwcockpit-ui/src/model.rs`), which holds the current frame and the hour behind it; the pages derive their numbers from it each time the window is drawn.

Requests go the other way. Changing a curve, starting a calibration or activating a profile each travel from the page through the bridge as a JSON-RPC request. The service checks the caller's rights (read / operate / manage) and writes an audit entry.

## Guardrails

- **Safety before features.** No write access to hardware without a recovery path. On crash, shutdown or lost connection the hardware returns to a known safe state.
- **Honest about the hardware.** What cannot be controlled is shown as such instead of being hidden.
- **Open, and no cloud.** No telemetry, no accounts. The service has no network access at all.

## Development

Prerequisites and setup: `docs/05-development/setup.md`. The toolchain is pinned in `rust-toolchain.toml`.

```
cargo build --workspace
cargo test --workspace
cargo lint                               # clippy with -D warnings
cargo neutral                            # proves engine, config and IPC stay platform neutral
cargo fmt --all
cargo run -p hwcockpitd                   # service as a console process
cargo run -p hwcockpit -- status          # command line
```

Hardware tests (`--features hw-tests`) drive real fans. They run manually, with admin rights, never in CI.

Without the service, the UI shows "not connected". `cargo run -p hwcockpit-ui --features mock -- --mock` opens the window against a made-up service and machine, every page with live readings and the states chosen by arguments (`crates/hwcockpit-ui/src/mock.rs`); it never ships. To see the safety paths without touching real fans, run `hwcockpitd --rehearse`. On a machine without a supported chip, it adds a simulated fan, walks through a calibration, a suspend and a stall, and then exits. It does not regulate.

Parser tests for the mainboard chips check against register dumps from real boards (`docs/03-hardware/register-dumps/`). `scripts/build-installer.ps1` builds the three programs for a release, checks the bundled PawnIO setup and compiles the setup package with NSIS (`docs/07-operations/installer.md`).

## Documentation

The documentation lives in `docs/`; start at `docs/README.md`. What holds now is in the requirements and the present-tense documents after them; the decision register (`docs/02-architecture/decisions.md`) says why, one entry per decision, and leads from it to the documents that describe it. Documentation, source code, comments and commit messages are English; the user interface speaks German and English, following the Windows display language until another is chosen under Settings (NF-012).

| Topic | Location |
|---|---|
| Vision, scope, roadmap | `docs/00-project/` |
| Requirements | `docs/01-requirements/` |
| Tour of the code as it stands | `docs/02-architecture/project-overview.md` |
| Architecture and decisions | `docs/02-architecture/` |
| Decisions and their reasons | `docs/02-architecture/decisions.md` |
| Installing and using HardwareCockpit | `docs/user-guide/` |
| Hardware knowledge | `docs/03-hardware/` |
| User interface and mockups | `docs/04-design/` |
| Conventions and guidelines | `docs/05-development/` |

Instructions for AI coding agents are in `AGENTS.md`.

## Standing on other people's work

HardwareCockpit would not be feasible without three projects, and all three deserve to be named before the licence section rather than buried in it:

- **[LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor)** (MPL-2.0) spent fifteen years collecting knowledge about monitoring chips whose datasheets are not public, and published it under a licence that lets others build on it. Files whose logic derives from it say so in their header, name the source file and commit, and stay under MPL-2.0.
- **[PawnIO](https://pawnio.eu/)** by namazso solves the hard problem of privileged hardware access: it gives it without shipping a vulnerable kernel driver. HardwareCockpit uses it instead of reinventing that risk. The driver's source is GPL-2.0-or-later with an exception for programs that talk to it only through its device interface, which is all HardwareCockpit does; its signed installer is passed on unmodified, as its terms allow. Its library, PawnIOLib, is LGPL-2.1-or-later and loaded at runtime.
- **[DiskInfoToolkit](https://github.com/Blacktempel/DiskInfoToolkit)** (MPL-2.0), the library LibreHardwareMonitor reads drives with. The storage ioctls, the NVMe health page, the makers' meanings of SATA attributes and the health judgement of a hard disk are ported from it and stay under MPL-2.0 (ADR-0033).

Beyond those three, HardwareCockpit learns from and is built on the following. The complete list of every package that reaches a shipped program, with its licence text, is generated into `docs/08-legal/third-party.md`; what is bundled or ported by hand is in `THIRD-PARTY-NOTICES`.

**Sources of facts**

- **[Intel Platform Monitoring Technology](https://github.com/intel/Intel-PMT)** (Apache-2.0) – where each sample of the processor telemetry lies on Core Ultra processors, read from Intel's descriptions into a table (ADR-0184).
- **[jep106](https://github.com/Yatekii/jep106)** (MIT or Apache-2.0) – the manufacturer codes of JEDEC's JEP106 that name a memory module's maker, read from that crate's list and generated into a table (ADR-0168).

**At runtime**

- **[PawnIO.Modules](https://github.com/namazso/PawnIO.Modules)** (LGPL-2.1-or-later) – nine modules, embedded unmodified and hash-checked: `LpcIO` for the Super I/O chip, `LpcACPIEC` for the embedded controller, `IntelMSR`, `IntelOOBMSM`, `IntelMCHBAR`, `AMDFamily17` and `RyzenSMU` for the processor, its telemetry and its memory controller, and `SmbusI801` and `SmbusPIIX4` for the memory modules' sensors.
- **[egui](https://github.com/emilk/egui)** with **egui-winit**, **egui-wgpu** and **egui_extras** (MIT or Apache-2.0) – the window, drawn by **wgpu**, its controls told to screen readers through **AccessKit**, its icons drawn by **resvg**; **tray-icon** for the tray and its menu.
- **[windows-rs](https://github.com/microsoft/windows-rs)** (MIT or Apache-2.0) – every Windows API call, and **hidapi** for USB HID devices.
- **serde** and **schemars** – the configuration format and its JSON schema.
- **tracing**, **thiserror**, **anyhow** and **sha2** – logging, errors and the digest check on driver modules.
- The vendors' own libraries, loaded only where the graphics driver installed them: NVIDIA's NVAPI, AMD's ADL and Intel's Graphics Control Library. None of them is shipped.

**Building and checking**

- **Rust** and **Cargo**, with **proptest**, **insta**, **criterion** and **libFuzzer** (`cargo fuzz`) for property tests, snapshot tests, benchmarks and fuzzing; **cargo-nextest** as the test runner on request and **cargo-machete** for unused dependencies; **cargo-llvm-cov**, **Miri**, **cargo-mutants** and **cargo-geiger** for the heavy runs started by hand.
- **egui_kittest** for driving the window in tests and drawing its pictures.
- **Node.js** for the two `.mjs` scripts that generate tables (`scripts/generate-board-table.mjs`, `scripts/generate-jep106.mjs`).
- **cargo-about** and **cargo-deny** for the licence list and the dependency policy, and **embed-resource** for the resources of the service and the window.
- **Mermaid** for the architecture diagrams (`docs/02-architecture/diagrams/*.mmd`).

## Licence

HardwareCockpit is licensed under the Mozilla Public License 2.0 (`LICENSE`; decided on 2026-09-28, ADR-0010). Files ported from LibreHardwareMonitor and DiskInfoToolkit keep their MPL-2.0 header and their source reference; the PawnIO modules embedded in the service stay under LGPL-2.1-or-later, with their licence text beside them. The documentation, its pictures and the register dumps under `docs/` stand under the same licence as the code. Details: `docs/08-legal/licences.md`.

HardwareCockpit is an independent project. It is not affiliated with, endorsed by or sponsored by any maker of hardware. Names of makers and of their products are used only to say which hardware is meant; they are trademarks of their owners. The name HardwareCockpit is not licensed with the source code (MPL-2.0, section 2.3; `docs/08-legal/trademark.md`).
