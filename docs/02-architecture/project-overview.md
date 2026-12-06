Status: Draft | Updated: 2026-12-05

# Project overview – what is in the code

A rough tour of the **actual state of the source code** (as of 2026-09-26). It complements `overview.md` (arc42, target architecture) and `components.md` (cut and rules): those two documents describe how it is supposed to be, this one how it is built. Where the two diverge, that is in section 8.

Decisions are exclusively in `adr/`; this document only refers to them.

## 1. At a glance

```mermaid
flowchart LR
    subgraph hwk["Hardware and drivers"]
        sio[("Super I/O<br/>NCT, ITE")]
        cpu[("CPU<br/>MSR, SMN")]
        gpu[("GPU<br/>Intel, NVIDIA")]
        sys[("RAM, drives,<br/>network")]
    end
    subgraph d["hwcockpitd – LocalSystem"]
        hwc["hwcockpit-hw<br/>read, write, restore"]
        ad["Adapter → Backend trait"]
        loop["Control loop<br/>main thread, 1 s"]
        eng["hwcockpit-engine<br/>curves, emergency rule"]
        board["Board + history<br/>(Arc&lt;Mutex&gt;)"]
        srv["IPC server<br/>one thread per client"]
    end
    subgraph u["User session"]
        cli["hwcockpit<br/>CLI"]
        ui["hwcockpit-ui<br/>egui window, tray"]
        uicore["hwcockpit-ui-core<br/>bridge.rs, typed requests"]
    end

    sio -->|"PawnIO LpcIO"| hwc
    cpu -->|"PawnIO IntelMSR / AMDFamily17"| hwc
    gpu -->|"D3DKMT, IGCL, NVAPI"| hwc
    sys -->|"Win32, IOCTLs"| hwc
    hwc --> ad --> loop
    loop <--> eng
    loop --> board
    board --> srv
    srv -->|"\\.\pipe\hwcockpit<br/>JSON-RPC 2.0"| cli
    srv -->|"\\.\pipe\hwcockpit<br/>JSON-RPC 2.0"| ui
```

Three processes, one direction for readings: **hardware → service → pipe → UI/CLI**. Only the service touches hardware; UI and CLI are pure clients (ADR-0005).

## 2. The crates and how they fit together

Size in lines of Rust, rounded.

| Crate | Kind | Purpose | Depends on | Size | `unsafe` |
|---|---|---|---|---|---|
| `hwcockpit-hw` | Library | Hardware access: PawnIO, Super I/O, CPU, GPU, RAM, drives, network, HID. Does not know the engine. | – (only `windows`, `sha2`) | 15 k | allowed |
| `hwcockpit-platform` | Library | Windows system functions without hardware: pipe with DACL, client identity, service control, power events, event log, autostart, single instance, UAC, notifications and the COM class a press on one in the notification centre reaches (ADR-0245) | – (only `windows`, and the `windows-core` it is built on for that class, `crates/hwcockpit-platform/Cargo.toml`) | 5 k | allowed |
| `hwcockpit-config` | Library | Configuration model (`serde`), migration, validation; JSON schema (`schemars`, feature `schema`, `config.schema.json`) | – | 3.7 k | forbidden |
| `hwcockpit-engine` | Library | `Backend` trait, `MockBackend`, curves, custom sensors, planning, `Regulator`, calibration, tacho assignment | config | 6.9 k | forbidden |
| `hwcockpit-ipc` | Library | JSON-RPC 2.0 types, methods and notifications, codec with a length prefix, generic client | config | 2 k | forbidden |
| `hwcockpitd` | Binary | Service: control loop, watchdog, adapters, IPC server, configuration storage, history, installation | all five libraries | 19.8 k | forbidden |
| `hwcockpit` | Binary | Command line | config, ipc, platform | 2.7 k | forbidden |
| `hwcockpit-ui` | Binary | The window in egui and the tray (ADR-0218) | config, ipc, platform, ui-core; `egui`, `egui-winit`, `egui-wgpu`, `tray-icon` | 305 k with its tests (2026-11-08) | forbidden |
| `hwcockpit-ui-core` | Library | What of the window does not depend on egui (ADR-0226): the pipe client, the requests typed by the protocol's methods, a page's logic | config, ipc, platform | 8.7 k with its tests (2026-11-12) | forbidden |

```mermaid
flowchart TB
    daemon["hwcockpitd"] --> hw["hwcockpit-hw"]
    daemon --> engine["hwcockpit-engine"]
    daemon --> ipc["hwcockpit-ipc"]
    daemon --> platform["hwcockpit-platform"]
    daemon --> config["hwcockpit-config"]
    cli["hwcockpit"] --> ipc
    cli --> platform
    cli --> config
    ui["hwcockpit-ui"] --> ipc
    ui --> platform
    ui --> config
    ui --> uicore["hwcockpit-ui-core"]
    uicore --> ipc
    uicore --> platform
    uicore --> config
    engine --> config
    ipc --> config
```

Important rules that are enforced in the code:

- **Platform-neutral:** `hwcockpit-engine`, `hwcockpit-config` and `hwcockpit-ipc` also compile for Linux; `cargo neutral` checks this (`.cargo/config.toml`).
- **Hardware only in the service:** only `hwcockpitd` depends on `hwcockpit-hw`. The translation into the `Backend` trait lives as an adapter in the service, not in `hwcockpit-hw` (rule 5 in `components.md`).
- **`unsafe`** only in `hwcockpit-hw` and `hwcockpit-platform` (ADR-0012); Clippy refuses blocks without `// SAFETY:` (`undocumented_unsafe_blocks = "deny"`).

## 3. Who obtains the values from the hardware

Two levels: `hwcockpit-hw` knows **how** a value is read; the adapters in `hwcockpitd` turn that into sensors and controls with stable IDs for the engine.

### 3.1 `hwcockpit-hw` – access paths

| Area | File(s) | Access path | Reads | Writes |
|---|---|---|---|---|
| Driver | `pawnio.rs`, `modules.rs` | `PawnIOLib.dll` dynamically (path from the registry, LGPL); three modules (`LpcIO`, `IntelMSR`, `AMDFamily17`) embedded and checked by SHA-256 | – | – |
| Mainboard | `motherboard/superio.rs`, `hwm.rs`, `nct.rs`, `ite.rs`, `bus_lock.rs` | PawnIO `LpcIO`; bus mutex `Global\Access_ISABUS.HTP.Method` of the shared mutex convention | voltages, temperatures, fan speeds, duties, control modes | only via `takeover.rs` |
| Write path | `motherboard/takeover.rs` | `save()` saves raw bytes, `apply()` sets duty and manual mode, `restore()` writes both back and reads back | – | One `OutputMap` a family: the Nuvoton chips, proven on a machine; ITE, Winbond and Fintek written but unproven (ADR-0173; `ChipModel::writing` and `may_write` in `motherboard/superio.rs`, test `the_write_gate_asks_the_table_not_the_chip`) |
| Processor | `cpu.rs`, `intel.rs`, `amd.rs`, `cores.rs`, `ccd.rs`, `rapl.rs` | PawnIO MSR (Intel) or SMN (AMD) | package/Tctl temperature, cores (Intel), CCDs (AMD Zen), package power (RAPL) | no |
| Graphics | `gpu/d3dkmt.rs`, `igcl.rs`, `intel.rs`, `nvapi.rs` | D3DKMT (vendor-neutral), Intel `ControlLib.dll`, `nvapi64.dll` – all DLLs dynamic | load, memory, clock, temperature, voltage; on NVIDIA also fan duty and speed | no |
| Memory | `memory.rs` | `GlobalMemoryStatusEx`, `GetPerformanceInfo` | usage | no |
| Drives | `storage/*.rs` | `DeviceIoControl` on `\\.\PhysicalDriveN`: NVMe health log, ATA SMART, partitions | temperature, health, usage | no |
| Network | `network.rs` | `GetIfTable2` | connection state, speed, byte counters | no |
| USB devices | `hid.rs`, `controller.rs` and a module per family under `controller/` | `hidapi`; a question only as a `Query` its family module makes (ADR-0182) | the Aquaero, the other Aqua Computer devices, NZXT Krakens, the Arctic controller, MSI coolers, the Razer controller, AeroCool hubs, Corsair and MSI power supplies - read by the service since 2026-10-20 (`crates/hwcockpitd/src/usb.rs`; `docs/03-hardware/usb-devices.md`) | no |

Shared result types: `sensors.rs`. Every detected mainboard chip carries a verification level (`FromTables` < `SelfChecked` < `ReadVerified` < `WriteVerified`, ADR-0043); the Nuvoton banked family is `ReadVerified` through register dumps of real boards, the ITE chips so far come only from tables.

If a driver or a DLL is missing, only the affected area fails: without PawnIO, graphics, RAM, drives and network keep running (AGENTS.md, rule 8).

### 3.2 Adapters in the service

`crates/hwcockpit-engine/src/backend.rs` defines the trait through which the service treats all sources alike:

```rust
pub trait Backend: Send {
    fn id(&self) -> &str;
    fn enumerate(&mut self) -> Result<Inventory, BackendError>;
    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError>;
    fn write(&mut self, control: &ControlId, duty: Duty) -> Result<(), BackendError>;
    fn restore(&mut self, control: &ControlId) -> Result<(), BackendError>;
    // plus prepare, saved_states, adopt with a default implementation
}
```

| Adapter (`crates/hwcockpitd/src/`) | ID prefix | Content |
|---|---|---|
| `hardware.rs` – `LpcBackend` | `lpc/<chip>` | Super I/O; the only backend with a write path |
| `cpu.rs` | `cpu/0` | temperatures, package power |
| `gpu.rs` | `gpu/intel/<n>` | Intel graphics |
| `nvidia.rs` | `gpu/nvidia/<n>` | NVIDIA; fan as a control with `writable: false` (ADR-0041) |
| `memory.rs` | `memory/0` | usage |
| `storage.rs` | `storage/<slot>` | temperature per cycle, health once a minute |
| `network.rs` | `network/<slot>` | throughput |

`slots.rs` keeps the place numbers of drives and interfaces stable across re-detections (ADR-0033, ADR-0035). `Backends` (engine) bundles all adapters, routes writes by prefix and keeps reading when a single backend fails. This is assembled in `main.rs::backends_with()`. The `MockBackend` is only added with `--rehearse` and only without a real chip (ADR-0044).

### 3.3 The control cycle

The control loop (`Regulating::run` in `main.rs`) runs in the **main thread** of the service, tick `general.cycle_ms` (default 1000 ms, allowed 100 to 10 000):

1. Heartbeat to the watchdog.
2. Under the hardware lock (`machine.rs`, `Arc<Mutex<Machine>>`): handle a pending release or re-detection, read all backends.
3. Re-plan on changed hardware or configuration (`plan.rs`).
4. Calculate custom sensors, `Regulator::tick()` decides per control (curve, manual value, emergency rule), advance a running calibration.
5. Write changed duties.
6. Publish: timestamp, entry in the history (`history.rs`), new frame on the `Board` (`seq` + 1).
7. Wait until the next tick.

Alongside run: the **watchdog thread** (5 missed heartbeats → hand controls back or end the process), the **power thread** (hand everything back before sleep, re-detect after waking up) and a **panic hook** (`panic.rs`). The original state of the hardware is additionally on disk (`restore.rs`), so that `hwcockpitd --restore-only` can hand back after a hard crash.

## 4. Who reads the values and how they get there

### 4.1 Transport

- **Named pipe** `\\.\pipe\hwcockpit`, created in `hwcockpit-platform/src/pipe.rs`. DACL: SYSTEM and Administrators full access, logged-on users read/write; remote clients rejected.
- **Framing:** 4 bytes length (little endian) + UTF-8 JSON, at most 4 MiB (`hwcockpit-ipc/src/codec.rs`).
- **Protocol:** JSON-RPC 2.0, `PROTOCOL_VERSION = 1`, must match exactly before 1.0.
- **Rights** per request based on the client token: `Read` (every logged-on user), `Operate` (administrator), `Manage` (elevated token). Writing methods end up in the audit log (tracing target `audit`).

### 4.2 From the cycle to the client

There are **no channels and no asynchronous runtime**: the loop writes into shared state, the IPC threads poll it.

```mermaid
sequenceDiagram
    participant L as Control loop
    participant B as Board / history
    participant S as Client thread (per connection)
    participant C as Window or CLI

    C->>S: session.hello, sensors.subscribe
    S-->>C: Layout (order of the sensors)
    C->>S: sensors.history
    S->>B: Read history
    S-->>C: {t[], series[]}
    loop every tick
        L->>B: set_cycle(values, duties), seq + 1
    end
    loop woken on every cycle
        S->>B: new seq?
        S-)C: sensors.frame {seq, t, layout, s[], c[]}
    end
```

- A **frame** contains all readings as an array in layout order (`s`, missing values as `null`) and per control duty and reason (`c`). If the hardware changes, the layout number rises; the client fetches the new layout with `sensors.list`.
- The **history** is kept in memory only: `history_minutes` (default 60) × cycle, at most 512 series, at most 32 IDs per request.
- Further notifications: `config.changed`, `calibration.progress`, `identify.progress`.
- The IPC threads **never** take the hardware lock – a hanging client cannot hold up the control. Limits: 32 connections, 100 requests/s.

### 4.3 The clients

| Client | How it reads |
|---|---|
| `hwcockpit-ui` | See section 5 |
| `hwcockpit` (CLI) | `status`, `sensors`, `watch` (subscribes to frames and prints them), `config export/import/check/reload`, `history export` (the recorded hour as CSV, ADR-0160), `calibrate`, `identify`, `log-level`, `event-log`, `embedded-controller` (ADR-0181), `smu-table` (ADR-0183), `asus-fans` (ADR-0185), `report` (the quick hardware report, and with `--detailed` the run over time of the service's binary, elevated, ADR-0187); `service start/stop` directly via service control, `window show/hide` via named events. Exit codes 0/1/2/3. |
| Third-party software | Can use the same pipe with the read right (F-044); there is no published API documentation yet. |

The complete list of methods is in `ipc.md` and `crates/hwcockpit-ipc/src/protocol.rs`.

## 5. How the user interface is built

### 5.1 One process

**`crates/hwcockpit-ui` (Rust, egui 0.38, ADR-0218)** – the unprivileged window and tray, one process (`crates/hwcockpit-ui/src/window.rs`):

- `bridge.rs`: a thread of its own with the pipe client. Connects, logs on (`session.hello`), fetches `system.info`, subscribes to frames, loads the history and the profiles. On loss of connection: a notice to the window, a new attempt after 2 s. Questions from the window wait in a queue of at most 16; each carries its deadline (5 s, a diagnostic report 60 s), an expired one is no longer put, and a timeout does not end the session (`answer_within`, test `a_question_nobody_waits_for_is_not_put`). A question whose answer's channel is closed unanswered is told `unreachable` at once, as one put to a closed queue is, and not `timeout` (decided on 2026-11-15; `unanswered`, test `a_question_let_go_unanswered_is_unreachable_and_a_late_one_a_timeout`).
- **What the bridge learns** goes to the window through the trait `Sink`: `Feed` in `crates/hwcockpit-ui/src/model.rs` keeps it in the `Model` and wakes the window through a function it is given (`Wake` in `crates/hwcockpit-ui-core/src/wake.rs`), which `window.rs` makes from the event loop's proxy (`UserEvent::Data` in `crates/hwcockpit-ui/src/app.rs`) - the model and the watch name no event loop (ADR-0226).
- **A page's question** is written down while it draws, typed by the protocol's method (`Requests::ask::<M: Method>` in `crates/hwcockpit-ui-core/src/requests.rs`, ADR-0226); the event loop puts it to the bridge's desk (`Desk` in `bridge.rs`) on a thread of its own and hands the answer back to whoever asked. Pages never touch the pipe directly.
- **The line to egui** (ADR-0226): the pipe, the requests and the logic that needs no drawing are in `crates/hwcockpit-ui-core`, which depends on no egui; the window names those modules at its root (`window.rs`). **Planned:** the model, the words, the curves, the charts' geometry, the made-up service and the preferences follow.
- `tray.rs`: tray icon with live values, profile menu, autostart (`--minimized`), in the window's own event loop (`tray-icon`, ADR-0218); `watch.rs` works out what it shows on the bridge's thread and sends the notifications (`notify.rs`). Closing destroys the window and its renderer, the process stays in the tray; the first close by a person says so once in a Windows notification (`App::after_close` in `app.rs`).
- Single instance and autostart come from `hwcockpit-platform`; window position in `%AppData%\HardwareCockpit\ui.json`, written on closing and a second after the window last moved (`Settling` in `app.rs`), log in `%LOCALAPPDATA%\HardwareCockpit\logs\`. A second start lets the running one come to the front before it fetches it (`let_it_come_forward` in `crates/hwcockpit-platform/src/instance.rs`). The autostart box shows the entry as Windows will start it: off where Windows' list of startup apps switched it off, or where it starts a program elsewhere (`Autostart` in `crates/hwcockpit-ui/src/control.rs`, `approved` in `crates/hwcockpit-platform/src/desktop/autostart.rs`).
- File dialogs and notifications are Windows' own, asked from Rust (`crates/hwcockpit-platform/src/desktop/file_dialog.rs`, `crates/hwcockpit-platform/src/desktop/toast.rs`).
- **The frame** (`crates/hwcockpit-ui/src/shell.rs`): the header as the title bar, the side bar, the page, the log strip and the status bar, laid out box by box. Which page is shown is the frame's state, named by an address (`#/hardware/cpu`) and stored as `last_page` (`crates/hwcockpit-ui/src/shell/route.rs`).
- **Files** go by who uses them (ADR-0152): `crates/hwcockpit-ui/src/pages/` with a module and a folder per page (fourteen folders, the curve editor and the first-run setup among them), `shell/` for the frame, `dialogs/` for the dialogs, `charts/`, `curves/` and `words/` by subject, `components/` for the shared pieces.
- **Pages:** overview, sensors, events, processor, graphics (per adapter), memory, drives, network, battery, curves, control, logs, service, settings, info; above them the first-run setup and the command palette (Ctrl+K, `crates/hwcockpit-ui/src/shell/command_palette.rs`).
- **Charts:** painted with egui's painter (`crates/hwcockpit-ui/src/charts.rs`): histories with min/max per pixel column (`charts/chart.rs`, `charts/band.rs`), small hours (`charts/spark.rs`), own plots for curves and calibration.
- **Texts:** one catalogue in Rust for the window and the tray, German and English (NF-012, ADR-0107): `crates/hwcockpit-ui/src/words.rs` with `words/de.rs` and `words/en.rs`, chosen by the choice under Settings or else the Windows display language (`wanted_language` in `crates/hwcockpit-ui/src/words/locale.rs`); the service's language-neutral codes are translated there.
- **Design:** the tokens of the design system under their own names, light and dark (`crates/hwcockpit-ui/src/look.rs`), Segoe UI Variable and Cascadia Mono from Windows, Segoe UI and Consolas where those are missing, as on Windows 10 (`fonts` in `look.rs`).

### 5.2 From the frame to the number on the screen

1. The service sends `sensors.frame`.
2. `bridge.rs` checks the layout number and hands it to its `Sink`.
3. `Feed::frame` in `model.rs` keeps the frame's readings in the `Model` where its layout is the one held, writes it into the hour (`Record` in `crates/hwcockpit-ui/src/charts/history.rs`) and wakes the event loop.
4. The event loop draws the window anew (`app.rs`); the page looks a sensor up in the layout the model holds and reads its value from the frame.
5. The page writes it with the catalogue's locale (`figure` and the temperature unit of `Locale` in `crates/hwcockpit-ui/src/words/locale.rs`), "–" without a value.

With the window closed into the tray there is no window to draw; the model and its hour keep running, and a window opened again draws from them at once.

Without a service the window shows that it is not connected. For development it runs against a made-up service: `cargo run -p hwcockpit-ui --features mock -- --mock` (`crates/hwcockpit-ui/src/mock.rs`). Such a run keeps its preferences, its log and its records of the last run in `%TEMP%\HardwareCockpit-mock\`, never the installed window's, and its tray icon's tooltip says it is the made-up service (`own_folder` in `mock.rs`, `marked` in `crates/hwcockpit-ui/src/tray.rs`).

## 6. Configuration and storage

| What | Where | Who writes |
|---|---|---|
| `config.json` (curves, controls, profiles, custom sensors, `general`) | `%ProgramData%\HardwareCockpit\` | only the service, atomically, 10 backups; clients via `config.put` with `base_revision` (ADR-0008) |
| Saved hardware state | `%ProgramData%\HardwareCockpit\state\restore.json` | service |
| Service log | `%ProgramData%\HardwareCockpit\logs\` | service; on request additionally the Windows event log (ADR-0030, ADR-0031) |
| UI preferences, UI log | `%AppData%` or `%LOCALAPPDATA%\HardwareCockpit\` | UI |

`hwcockpit-config` knows `schema_version = 1`; the migration chain is set up but has no step yet.

## 7. Build, test, delivery

- **Tools:** Rust 1.99.1 (`rust-toolchain.toml`), edition 2024; `cargo lint` (Clippy `pedantic`, `-D warnings`), `cargo neutral`, `cargo deny` with a licence allowlist without GPL. CRT statically linked.
- **Tests:** around 780 unit tests, all in `#[cfg(test)]` modules (service 276, hardware 186, engine 116). The hardware layer is checked against **register dumps** of real boards (`docs/03-hardware/register-dumps/`, via `include_str!`). Tests with real hardware only with the feature `hw-tests`, manually and with approval. (As of 2026-09-26; the window's own tests, with the feature `mock`, are in `06-quality/test-strategy.md`.)
- **CI:** none set up yet (`05-development/build.md`).
- **Installer:** `scripts/build-installer.ps1` builds the three programs in release, checks the PawnIO setup and compiles the setup package from the project's own NSIS script, `crates/hwcockpit-ui/windows/installer.nsi`, which calls `hwcockpit-service.exe --install` (ADR-0040, ADR-0219; `07-operations/installer.md`).
- **Operating modes of the service:** service (default), `--console`, `--rehearse`, `--restore-only`, `--install`, `--uninstall`, `--diagnose`.

### State of the hardware (2026-09-26)

- **Reading:** NCT6779D, NCT6791D and related chips; Intel and AMD processors; Intel and NVIDIA graphics; RAM, NVMe/SATA, network.
- **From tables, unchecked:** 17 ITE chips, Aquacomputer Aquaero.
- **Writing:** path with `restore()` and tests present, but not enabled for any chip – fans on mainboard headers have not been checked yet.
- **Open:** AMD graphics (ADLX), RAM temperatures, USB controllers as a backend, second language, licence (ADR-0010).

## 8. Divergences between documentation and code

Noticed during the comparison; only recorded here, not corrected.

| Document | Statement | Code |
|---|---|---|
| `overview.md` §8, `components.md` §5 | IPC on an asynchronous runtime, broadcast channel, bounded channels to the control loop | Only `std::thread`; shared state (`Board`, `Desk`, atomics), client threads poll every 20 ms |
| `components.md` §4, `overview.md` §6.1 | `Engine::step(readings, now)` | `Regulator::tick(&Readings) -> Outcome` |
| `components.md` §5 | Control loop in a thread of its own with raised priority | Main thread; the waiting time is not shortened by the duration of the pass |
| `AGENTS.md`, `components.md` §6 | Folder `fixtures/` | Register dumps are in `docs/03-hardware/register-dumps/` |
| `overview.md` §7, context diagram | NVML, ADLX | NVAPI without NVML; ADLX not implemented |
| `components.md` §2 | Update check in `hwcockpit-ui` | Not present |
| `overview.md` §11 | "no code yet" | Around 58 000 lines of Rust |
| `01-requirements/hardware-matrix.md` | State 2026-09-20; GPU, CPU, drives without an entry | Reading has been implemented in the meantime |

## 9. Getting started for newcomers

| Question | File |
|---|---|
| What happens in one tick? | `crates/hwcockpitd/src/main.rs` (`Regulating::run`) |
| How is a curve evaluated? | `crates/hwcockpit-engine/src/curve.rs`, `regulation.rs` |
| Which methods does the pipe have? | `crates/hwcockpit-ipc/src/protocol.rs`, `crates/hwcockpitd/src/ipc.rs` (`route`) |
| How is an NCT chip read? | `crates/hwcockpit-hw/src/motherboard/nct.rs`, `hwm.rs` |
| How is control handed back? | `motherboard/takeover.rs`, `crates/hwcockpitd/src/restore.rs`, `recovery.rs`, `watchdog.rs` |
| How does a value get into the UI? | `crates/hwcockpit-ui-core/src/bridge.rs`, `crates/hwcockpit-ui/src/model.rs` |
| Why is it like this? | `docs/02-architecture/decisions.md` |
