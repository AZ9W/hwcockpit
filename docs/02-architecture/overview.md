Status: In review | Updated: 2026-12-05

# Architecture overview

Structured according to arc42 (shortened). Details are in `components.md`, `data-model.md`, `ipc.md` and `security-model.md`; decisions exclusively in `adr/`.

## 1. Introduction and goals

**Task:** HardwareCockpit monitors and controls the hardware of a Windows PC – fans via curves of several types, with custom sensors, calibration and control parameters per output, plus monitoring of CPU, GPU, drives, RAM and network – and presents everything in a user interface that people want to install (`00-project/scope.md`).

**Quality goals** (by priority):

| No. | Goal | Requirements |
|---|---|---|
| 1 | **Hardware safety:** every fault leads to a safe state; no write access without restore | NF-001, NF-002, F-006 |
| 2 | **Reliable control:** independent of the UI, on time, also after sleep | F-040, F-045, NF-003, NF-008 |
| 3 | **IT security:** the process close to the kernel is not a way in | NF-005, NF-006, NF-007, NF-010 |
| 4 | **Economy of resources:** service and UI barely noticeable in the background | NF-004 |
| 5 | **Attractive, direct user interface** | F-050 to F-055, NF-012 |

**Stakeholders:**

| Role | Expectation |
|---|---|
| Maintainers | A manageable architecture for a project developed with AI agents; clear rules |
| Enthusiasts, silent builders | Full control or quiet without register knowledge; no surprises |
| Developers and tinkerers | Local API, external sensors, later plugins |
| AI agents | Unambiguous rules and limits (AGENTS.md) |
| Future contributors | A comprehensible hardware layer, fixture tests, hardware reports |
| PawnIO project | Use according to the integration guide; contributions of new modules to the official repository |

## 2. Constraints

| Kind | Constraint | Source |
|---|---|---|
| Technical | Windows 10/11 x64 only | ADR-0002 |
| Technical | Rust for service, engine, hardware layer; `windows` crate for Windows APIs | ADR-0001, CLAUDE.md |
| Technical | Kernel access only via PawnIO; no legacy port I/O driver of the kind Windows Defender flags, no own drivers | ADR-0004, NF-005 |
| Technical | LHM as the template for the subject matter | ADR-0003 |
| Technical | User interface in Rust with egui 0.38, drawn by wgpu on OpenGL | ADR-0218 |
| Organisational | Developed with AI agents; documentation and code in English | AGENTS.md |
| Organisational | Public on GitHub before the first version; packages as pre-releases until then | ADR-0011, ADR-0296 |
| Legal | Ported LHM files MPL-2.0; `PawnIOLib` and modules LGPL-2.1; no GPL code, no GPL dependencies; HardwareCockpit's own code MPL-2.0 (`Cargo.toml`, `license`) | ADR-0003, ADR-0004, ADR-0010 |

## 3. Context and scope

Source: `diagrams/context-system-context.mmd`

```mermaid
flowchart LR
    user(["User<br/>enthusiast, silent builder, tinkerer"])
    dev(["Third-party software<br/>scripts, plugins"])
    cv["HardwareCockpit<br/>service, UI, CLI"]
    pawn["PawnIO<br/>signed kernel driver + modules"]
    vendor["Vendor APIs<br/>NVAPI, NVML, ADLX"]
    win["Windows<br/>service control, SMBIOS, power, storage IOCTLs"]
    hw[("Hardware<br/>Super I/O, EC, CPU, GPU, drives, RAM")]
    upd["Update server<br/>HTTPS, can be switched off"]

    user -->|"Dashboard, curve editor, tray, CLI"| cv
    dev -->|"JSON-RPC over named pipe:<br/>read, external sensors"| cv
    cv -->|"Run modules (ioctl)"| pawn
    pawn -->|"Port I/O, MSR, PCI"| hw
    cv -->|"dynamically loaded DLLs"| vendor
    vendor --> hw
    cv -->|"Win32 APIs"| win
    win --> hw
    cv -.->|"UI only: version query"| upd
```

| Neighbouring system | Interface | Direction |
|---|---|---|
| User | UI (dashboard, curve editor, tray), CLI | in/out |
| Third-party software | JSON-RPC over named pipe: read, after consent external sensors (F-044, F-025) | in/out |
| PawnIO | `PawnIOLib` (dynamic), embedded modules | out |
| Vendor APIs | NVAPI, NVML, ADLX (dynamically loaded) | out |
| Windows | Service control, power events, SMBIOS, storage IOCTLs, performance data | in/out |
| Update server | HTTPS version query, from the UI only, can be switched off | out |

## 4. Solution strategy

| Goal | Approach | Decision |
|---|---|---|
| Control independent of the UI, UI unprivileged | Windows service as the only hardware writer; UI and CLI as clients | ADR-0005 |
| Secure local communication | Named pipe with its own DACL, JSON-RPC 2.0, three rights levels | ADR-0006 |
| Modern, own user interface | A window in Rust with egui, calling the protocol, the engine and the configuration directly; chosen by measurement | ADR-0218 |
| Versioned, safe configuration | JSON with migrations; the control configuration belongs to the service, changes only via IPC | ADR-0008 |
| Extensible without a plugin host in v1 | File and external sensors; `Backend` trait for a later plugin host | ADR-0009 |
| `unsafe` kept manageable | Only in `hwcockpit-hw` and `hwcockpit-platform`; the rest `forbid(unsafe_code)` | ADR-0012 |
| Testable without hardware | Engine as pure calculation; `MockBackend`; fixture tests against register dumps | `components.md`, `06-quality/test-strategy.md` |

## 5. Building block view

**Level 1 – processes:**

| Building block | Task |
|---|---|
| `hwcockpitd` | Service: hardware access, control loop, watchdog, configuration, IPC server |
| `hwcockpit-ui` | User interface: dashboard, curve editor, histories, tray (egui, ADR-0218); **Planned:** the update check (ADR-0005), not before 1.0 (ADR-0227) |
| `hwcockpit-ui-core` | What of the window does not depend on egui (ADR-0226): the pipe client, the requests typed by the protocol's methods, a page's logic; **Planned:** the model, the words, the curves and the made-up service |
| `hwcockpit` | CLI: automation, diagnostics, Manage actions with elevated rights |

**Level 2 – crates:** see `components.md` (cut, dependency rules, diagram).

## 6. Runtime view

### 6.1 Control cycle

Source: `diagrams/runtime-control-cycle.mmd`

```mermaid
sequenceDiagram
    autonumber
    participant T as Tick (default 1 s)
    participant L as Control loop
    participant B as Backends (hardware, external)
    participant E as Engine
    participant W as Watchdog
    participant P as IPC server

    T->>L: Tick
    L->>W: Heartbeat
    L->>B: Read sensors
    B-->>L: Values with status (valid, stale, unavailable)
    L->>E: tick(values, Δt)
    Note over E: Custom sensors, curves, control parameters,<br/>hardware limits, emergency rule
    E-->>L: Target values per control
    L->>B: Write every target value, changed or not
    L-)P: Frame (sensors and controls)
    P-)P: Distribute to subscribers
```

**Every duty, every pass.** The loop writes every control's duty on every pass, whether it changed or not; what is said only when it changes is the log line (`Said`, in `Regulating::apply` in `crates/hwcockpitd/src/control.rs`). Every write first reads the output's mode and target and compares them with the service's own last write, so a write by anybody else – a firmware's included – is seen on the next pass (`apply` in `crates/hwcockpit-hw/src/motherboard/takeover.rs`; `security-model.md`, 2.2). The heartbeat is left at the top of the pass, before anything takes the hardware lock: a pass that hangs holding the lock must not have counted as a sign of life on its way in (`run` in `crates/hwcockpitd/src/control.rs`). Values arrive valid, stale or unavailable (`SensorStatus` in `crates/hwcockpit-engine/src/model.rs`); there are no file sensors (ADR-0224).

**Δt and not "one pass".** The engine is handed the elapsed time and does not count passes: the tick is adjustable (`cycle_ms`, default 1000 ms – `crates/hwcockpit-config/src/lib.rs`, `DEFAULT_CYCLE_MS`), and a hold time of three seconds must stay three seconds when somebody sets it to 100 ms. The Δt is **capped** at the patience of the watchdog – five times the tick, at least three seconds (`crates/hwcockpitd/src/control.rs`, `run`; `crates/hwcockpitd/src/watchdog.rs`, `patience_for`): a gap in which the loop did not run – sleep, a hanging read – is not time in which a condition held. Evidence: `crates/hwcockpit-engine/src/model.rs`, `Step::between`, and `crates/hwcockpit-engine/src/regulation.rs`, tests `a_shorter_cycle_does_not_change_what_a_configuration_does` and `a_control_goes_blind_after_the_same_time_whatever_the_cycle`.

Two counters stay counters, because they ask for signs of life and not for time: the patience of the watchdog (`crates/hwcockpitd/src/watchdog.rs`, `PATIENCE`, raised in the number of looks only so far that it never falls below three seconds) and the recovery after a failure (`crates/hwcockpitd/src/machine.rs`, `RECOVERY_CYCLES`). Elapsed time is no sign of life.

### 6.2 Start, sleep, wake-up, stop

Source: `diagrams/runtime-lifecycle.mmd`

```mermaid
sequenceDiagram
    participant SCM as Service control (SCM)
    participant D as hwcockpitd
    participant H as Hardware backends
    participant C as Configuration

    SCM->>D: Start
    D->>D: Hardening (DLL search paths), logging
    D->>H: Open PawnIO, detect board and chips
    D->>D: Check state/restore.json
    alt File from the same boot (unclean end)
        D->>H: restore() with the saved original state
    else File missing or from an older boot
        D->>H: Read and persist the original state
    end
    D->>C: Load, migrate, validate
    alt Configuration valid
        D->>H: Take over controls
    else invalid
        D->>D: Take over no controls, report the error
    end
    D->>D: Start IPC server and control loop
    Note over SCM,D: Goal: first control in under 3 s (NF-008)

    SCM->>D: Sleep (PBT_APMSUSPEND or suspend notification)
    D->>H: restore() of all controls
    SCM->>D: Wake-up (PBT_APMRESUMEAUTOMATIC)
    D->>H: Re-detect, keep using the saved original state
    D->>H: Re-apply the configuration (F-045)

    SCM->>D: Stop or shutdown (preshutdown)
    D->>H: restore() of all controls
    D->>D: Delete state/restore.json
```

### 6.3 UI start and connection

`hwcockpit-ui` starts with the logon (autostart, optionally minimised), connects to the pipe, checks the server PID, sends `session.hello`, loads the configuration and subscribes to frames; the history (`sensors.history`) follows a batch at a time between the window's questions and the frames, and a window opened later from the tray asks the bridge for it again (`Fetching` and `HOUR_AGAIN` in `crates/hwcockpit-ui-core/src/bridge.rs`, ADR-0156). On closing into the tray, the UI destroys the window, its context and its renderer; the process and the tray icon stay (`App::close` in `crates/hwcockpit-ui/src/app.rs`, `crates/hwcockpit-ui/src/tray.rs`). Sequence and messages: `ipc.md`.

### 6.4 Configuration change

UI or CLI send `config.put` with `base_revision` → the service checks rights (fields in `security`/`safety` require `manage`), validates, writes atomically with a backup, increments `revision` and applies the change from the next cycle → `config.changed` to all clients. With a stale revision the service answers with `conflict`; the client reloads and merges. The window's curve editor merges every revision it did not store itself into its draft part by part, a conflict only where both sides changed the same part, and tells a store of this window - another page, the tray - from somebody else's by the revision the bridge hands it (ADR-0243; `crates/hwcockpit-ui/src/curves/merging.rs`, `Sink::stored_here` in `crates/hwcockpit-ui-core/src/bridge.rs`; `docs/04-design/curve-editor.md`, section 7).

**Saving is not a start.** The loop rebuilds the regulator for the new configuration, and every output that both the old and the new plan regulate carries on where it stood – also across the saves the service makes itself when it records the places of the drives. Three levels: spin state and last duty always go along, so step limit and hold time apply across the save. The state of the inputs (grace period, error behaviour, `recover_s`) goes along as long as the curve reads the same sensors; a curve on a sensor without a reading goes into the error behaviour at once, as on the first pass. The state of the curve (hysteresis, auto curve, mix) is taken along by the new regulator only if the curve is unchanged. After wake-up and re-detection every output starts afresh, because it went back to the firmware before. Evidence: `crates/hwcockpit-engine/src/regulation.rs`, `Regulator::carry_states_from`; `crates/hwcockpitd/src/control.rs`, `run`; tests `a_saved_configuration_keeps_a_fan_within_its_step_limit` (`regulation.rs`) and `a_saved_configuration_does_not_kick_a_running_fan` (`crates/hwcockpitd/src/main.rs`).

### 6.5 Faults

UI crash, hanging control loop, panic, hard crash, sensor failure, emergency: `security-model.md`, section 2.2.

## 7. Deployment view

Source: `diagrams/deployment-processes.mmd`

```mermaid
flowchart TB
    subgraph user["User session – unprivileged"]
        ui["hwcockpit-ui.exe<br/>egui window, tray"]
        cli["hwcockpit-cli.exe<br/>CLI"]
        ext["Third-party software<br/>API client"]
    end
    subgraph s0["Session 0 – LocalSystem, reduced privileges, no network"]
        daemon["hwcockpit-service.exe<br/>control loop, watchdog, IPC server"]
    end
    subgraph kernel["Kernel"]
        pawnio["PawnIO driver"]
        gpudrv["GPU driver"]
    end
    subgraph files["File system"]
        pd["%ProgramData%\HardwareCockpit<br/>config.json, backups, state, logs, sensors"]
        ad["%AppData%\HardwareCockpit<br/>ui.json"]
    end

    ui -->|"Named pipe"| daemon
    cli -->|"Named pipe"| daemon
    ext -->|"Named pipe"| daemon
    daemon -->|"PawnIOLib, ioctl"| pawnio
    daemon -->|"NVAPI, NVML, ADLX"| gpudrv
    daemon --> pd
    ui --> ad
```

| Artefact | Location | Installed by |
|---|---|---|
| `hwcockpit-service.exe` (the service, built as `hwcockpitd`; ADR-0130), `hwcockpit-cli.exe`, `hwcockpit-ui.exe` | `%ProgramFiles%\HardwareCockpit\` | HardwareCockpit installer |
| Service `hwcockpitd` (autostart, LocalSystem, privilege list, SID type, recovery actions) | Service control | HardwareCockpit installer |
| Configuration, state, logs | `%ProgramData%\HardwareCockpit\` with ACLs (`data-model.md`) | Service or installer |
| UI preferences, autostart entry | `%AppData%\HardwareCockpit\`, `HKCU\…\Run` | UI |
| PawnIO driver | System | PawnIO setup – the installer checks and offers the installation (ADR-0004) |

Possible extension: a helper process in the user session for GPU APIs, if the tests from ADR-0005 require it (own ADR).

## 8. Cross-cutting concepts

- **Fail-safe:** safe state = hardware automatic; original state persisted per boot; watchdog, panic hook, recovery actions (`security-model.md`).
- **Error handling:** `thiserror` in libraries, `anyhow` in binaries; no panics in the service path. Failures degrade selectively: a missing vendor DLL only deactivates its backend; missing PawnIO lets vendor APIs and Windows sensors keep running; an invalid configuration leads to "take over no controls".
- **Logging:** `tracing`; service logs in `%ProgramData%\HardwareCockpit\logs\hwcockpitd.<date>.log`, daily, 7 files, level from `general.log_level` (default `warn`, can be changed at runtime, right "Manage") or `HWCOCKPIT_LOG`, the audit (target `audit`) always; warnings, errors and the audit written at once by the thread that says them, `info` to `trace` through a bounded queue and a writer thread of their own, a full queue dropping and counting rather than waiting, and an orderly stop waiting half a second at most for it (ADR-0235, `Queue` in `crates/hwcockpitd/src/logging.rs`); in a console run additionally `info` on the console; the log of the UI per user in `%LOCALAPPDATA%\HardwareCockpit\logs\`, daily, 7 files, level `warn` or `HWCOCKPIT_LOG` (ADR-0017); at debug level, per control cycle one line with all readings, duties and the duration, every write to a control output, every change of the saved hardware states, every non-writing IPC request with its duration, every calibration step and the raw bytes of the control outputs of the mainboard chip (mode, target and actual registers, that is what a takeover would save) on every detection and every change – every register write of a takeover or handback with old and new byte (`register written`) – on hardware only once a family is enabled for writing (ADR-0014); an error that recurs every cycle (control output not writable, backend not readable) is warned about at its start and at every change, the repetitions are at debug level, the end at info; writing IPC requests in the audit log. The diagnostic bundle for support bundles logs, configuration and register dump (`07-operations/support.md`).
- **Configuration:** JSON, `schema_version`, step-by-step migrations, revision against lost changes, backups (ADR-0008, `data-model.md`).
- **Concurrency:** ordinary threads, no asynchronous runtime. Control loop in a thread of its own; one sampler thread for each source that is only read - two for the processor, whose cores are read apart from what the emergency rule needs (ADR-0140) -, and the loop copies their snapshot. The hardware lock now only protects writes and LPC register sequences – a read that hangs, hangs alone (ADR-0060, `components.md`).
- **Time and units:** control with a monotonic clock; timestamps in frames as Unix milliseconds; internally only SI-like units (°C, RPM, V, W, MHz, %, B, B/s).
- **Internationalisation:** the UI translates (German, English, NF-012); service and API deliver language-neutral codes with parameters.
- **Testability:** engine as a pure function over readings and time; `MockBackend` behind `--rehearse` (ADR-0044); fixture tests against register dumps (NF-011); hardware tests manual only (`06-quality/test-strategy.md`).
- **Extensibility:** `SensorSource` for everything that is read, `Backend` for what is also written – hardware, file and external sensors, later plugins (ADR-0009, ADR-0060).

## 9. Decisions

The decisions are in the decision register, `decisions.md`, one entry each under the number the code cites it by; the decisions that shape the system stand at its head.

**There is no list of them here:** a second list that has to be brought up to date by hand is not brought up to date, and an architecture overview that claims something false about the decisions is worse than one that points at them (ADR-0054).

Whatever individual decisions this text needs, it names in place.

## 10. Quality scenarios

| No. | Scenario | Expected reaction | Goal |
|---|---|---|---|
| Q1 | UI crashes while editing a curve | Control runs unchanged; preview lease ends after 10 s at the latest | 1, 2 |
| Q2 | Service process is killed hard | After at most ~3 s control again or hardware automatic | 1 |
| Q3 | Wake-up from S3 or Modern Standby | Control active again without intervention, first control < 3 s | 2 |
| Q4 | Standard user tries to set a fan | Error `unauthorized`, entry in the audit log | 3 |
| Q5 | 24 h idle under `--rehearse` | Service < 1 % CPU, < 50 MB RAM | 4 |
| Q6 | UI in the tray | Window and renderer given up, UI process < 64 MB private working set (ADR-0218) | 4 |
| Q7 | Port a new chip from LHM | Detection and decoding testable via fixture without hardware | Maintainability |
| Q8 | API client delivers nonsense or stops sending | Values marked invalid, error behaviour takes effect, emergency rule unaffected | 1, 3 |

## 11. Risks and technical debt

| Risk | Impact | Measure |
|---|---|---|
| PawnIO depends on a single maintainer; new chip accesses need contributions to the module repository | Hardware breadth and the future of the driver path | Early contributions; follow the integration guide; driver access encapsulated behind `hwcockpit-hw` |
| GPU APIs in Session 0: ADLX only to a limited extent and only with a logged-on user; NVAPI according to its documentation only from Session 1 | GPU fans possibly not controllable from the service | Read test in M1; exchangeable GPU backends; if necessary a helper process (own ADR) |
| NVAPI fan functions are undocumented | Breakage with driver updates | Check NVML as the official alternative; driver version in diagnostics |
| Modern Standby does not give services a reliable suspend event | No `restore()` before sleeping, manual mode lost after waking up | Additional suspend/resume notification; cyclic mode check |
| egui's breaking changes with each release | Effort at every update of the window's crates | Versions pinned in `crates/hwcockpit-ui/Cargo.toml`; updated deliberately (ADR-0218, consequences) |
| Hardware breadth grows slowly (one board at first) | Few users can use HardwareCockpit | Fixtures from the register dumps of users' hardware reports; community from M3 |
| A process outside HardwareCockpit writes to the same chip at the same time | Mutual overwriting | **Implemented:** the named mutexes of the shared mutex convention (`crates/hwcockpit-hw/src/motherboard/bus_lock.rs`, `ISA_BUS_MUTEX`, `PCI_BUS_MUTEX`) and a check whether the value is still the one HardwareCockpit wrote (ADR-0065; `motherboard/takeover.rs`, `look_again`, `Afterwards`) |
| ~~Licence not decided yet~~ | – | **Decided on 2026-09-28:** MPL-2.0 for the whole repository (ADR-0010; `Cargo.toml`, `license`). Publication on crates.io remains open – `publish = false` keeps it from happening by accident |
| Knowledge kept in people's heads (bus factor) | Knowledge lost when a maintainer leaves | The present-tense documents, the decision register, AGENTS.md |

**Technical debt.** There is deliberately no list here: a copy would be double maintenance. What is not built yet stands in the documents as **Planned:**, at the place it concerns.
