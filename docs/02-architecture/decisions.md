Status: Valid | Updated: 2026-12-06

# Decisions

What holds now is in the documents: the requirements in `docs/01-requirements/`, then the present-tense documents of `docs/02-architecture/` to `docs/07-operations/`, which cite the code (ADR-0054). This register says **why**. It holds one entry per decision, under the number the code, the tests and the documents cite it by ("ADR-0218"): what was decided, the reason that carried it, what it was chosen over where knowing that helps, and the document that describes it with its evidence.

## The decisions that shape the system

**Foundations**

- [ADR-0001](#adr-0001) Rust as the core language
- [ADR-0002](#adr-0002) Windows as the only target platform
- [ADR-0003](#adr-0003) LibreHardwareMonitor as the template of the hardware layer
- [ADR-0004](#adr-0004) PawnIO as the kernel driver
- [ADR-0005](#adr-0005) Process model - a service and unprivileged clients
- [ADR-0006](#adr-0006) The pipe between the service and its clients
- [ADR-0008](#adr-0008) Configuration format and storage location
- [ADR-0010](#adr-0010) Licence: MPL-2.0 throughout
- [ADR-0012](#adr-0012) `hwcockpit-platform` for Windows system functions
- [ADR-0292](#adr-0292) The project is called HardwareCockpit

**Writing to the hardware**

- [ADR-0014](#adr-0014) Write path and verification levels
- [ADR-0043](#adr-0043) A chip without a dump is read, and checks its own map
- [ADR-0087](#adr-0087) What hard rule 2 counts as "only reading"
- [ADR-0173](#adr-0173) Writing a family before it is proven
- [ADR-0065](#adr-0065) When another process writes the same output
- [ADR-0082](#adr-0082) Takeover only with a watchdog and a standby notification
- [ADR-0078](#adr-0078) What happens when the handback to the firmware fails
- [ADR-0223](#adr-0223) When an output taken over can no longer be driven

**When something goes wrong**

- [ADR-0020](#adr-0020) Emergency rule - source and thresholds
- [ADR-0142](#adr-0142) The emergency rule's thresholds - nearer the limit by itself, settable within bounds
- [ADR-0253](#adr-0253) An emergency rule for the graphics card and the drives
- [ADR-0052](#adr-0052) After a panic the service hands the fans back at once
- [ADR-0060](#adr-0060) Acquisition apart from control

**Interfaces and the window**

- [ADR-0086](#adr-0086) Protocol compatibility from 1.0, crates stay internal
- [ADR-0204](#adr-0204) Plugins speak the pipe protocol
- [ADR-0218](#adr-0218) The window is built with egui
- [ADR-0226](#adr-0226) What of the window does not depend on egui

**How it is built, documented and shipped**

- [ADR-0054](#adr-0054) Evidence rule: the documents say only what the code backs
- [ADR-0174](#adr-0174) The documents say what holds, the register why
- [ADR-0011](#adr-0011) Repository hosting
- [ADR-0227](#adr-0227) The release chain - signing, update check, upgrade, reporting
- [ADR-0234](#adr-0234) PawnIOLib is loaded only with its publisher's signature
- [ADR-0274](#adr-0274) A package for others is signed where a certificate is named

## How an entry is written, proposed and replaced

- **One entry per decision**, in number order. A new decision takes the next free number; a number is never given again. A number without an entry belonged to a decision that is wholly gone, and nothing cites it.
- **An entry has:** the anchor `<a id="adr-NNNN"></a>`; the heading `### ADR-NNNN · <title>`; its area in italics on a line of its own; then
  - **Decided:** what holds now, concrete - crates, files, types, limits;
  - **Why:** the reason that carried the decision; a measured fact where the reason was a measurement;
  - **Instead of:** only where the rejected option helps a reader who is tempted to undo the decision;
  - **Described in:** the documents that describe it; where none does, **Built in:** with the code, or **Planned:** where nothing is built;
  - **State:** only where the decision is not simply in force - proposed, or decided and not built.
- **Short, impersonal, without dates:** about fifty to ninety words; no person, no history of how it came about - only what holds and why.
- **A new decision** is written as an entry with `**State:** Proposed`, its options as a list - each with what speaks for and against it - and the entries it would replace wholly or in part. The user decides. Then the options are condensed into **Decided**, **Why** and **Instead of**, and the State line goes. An entry it changes in part says so in its **Decided** ("changed in part by ADR-NNNN"); an entry it replaces wholly keeps only its heading, its area and the line **Replaced by** ADR-NNNN.
- **What an entry decides** changes only by such a new decision. Its links, **Described in**, **Built in** and **State** are kept true by whoever changes the code, in the same commit.
- `scripts/check-docs.ps1` checks that the paths the entries cite exist.

**Areas:** *hardware* - chips, drivers, sensors, the hardware layer; *service* - the service's behaviour, the engine, the emergency rule, the pipe, the configuration; *window* - the window and the command line, what a user sees and operates; *process* - documentation, licences, build, tests, publication, conventions.

## The register

<a id="adr-0001"></a>
### ADR-0001 · Rust as the core language

*process*

- **Decided:** HardwareCockpit is written in Rust: the service, the control engine, the hardware layer and - with the toolkit ADR-0218 chose - the window. The hardware logic is written anew in Rust, with LibreHardwareMonitor as its technical template (ADR-0003), not taken over as .NET code.
- **Why:** a process close to the kernel that runs a control loop around the clock should be memory-safe, without a runtime and without garbage-collector pauses; a Rust crate for hardware access on Windows is of value on its own.
- **Instead of:** .NET (the template's code usable at once, but a runtime and GC pauses in the service); C++ (every SDK native, but memory-safety risks next to the kernel).
- **Described in:** [components.md](components.md), [overview.md](overview.md)

<a id="adr-0002"></a>
### ADR-0002 · Windows as the only target platform

*process*

- **Decided:** HardwareCockpit runs on Windows 10 and 11, x64, only. The engine, the configuration and the protocol (`hwcockpit-engine`, `hwcockpit-config`, `hwcockpit-ipc`) stay free of Windows, so a port is not ruled out by design; Windows code lives in `hwcockpit-hw`, `hwcockpit-platform` and the programs (ADR-0012).
- **Why:** Windows has no system driver for the monitoring chips, so reaching them safely is the problem worth solving there; other systems drive them already, and a tool there would sit on an entirely different hardware layer.
- **Instead of:** Windows and Linux - two different hardware layers to build and keep.
- **Described in:** [components.md](components.md), [overview.md](overview.md), [rust-guidelines.md](../05-development/rust-guidelines.md)

<a id="adr-0003"></a>
### ADR-0003 · LibreHardwareMonitor as the template of the hardware layer

*hardware*

- **Decided:** The hardware layer is written anew in Rust with an architecture of its own, and LibreHardwareMonitor (MPL-2.0, C#) is read as its template: Super I/O registers, bank switching, board tables, NVAPI structures, CPU registers. Ported register or table logic counts as a derived work: the Rust file carries an MPL-2.0 header and cites the source file and commit (AGENTS.md, rule 6). No .NET process runs beside HardwareCockpit.
- **Why:** that knowledge was gathered over many years, and the datasheets of current Nuvoton chips are not public; working it out anew is unrealistic. Porting keeps one stack and a clean licence position, with file-level copyleft for the ported files only.
- **Instead of:** LibreHardwareMonitor as a .NET sidecar (two runtimes for good); independent research.
- **Described in:** [overview.md](overview.md), [sources.md](../03-hardware/sources.md)

<a id="adr-0004"></a>
### ADR-0004 · PawnIO as the kernel driver

*hardware*

- **Decided:** Port I/O, MSR and PCI access go through PawnIO alone: `PawnIOLib` (LGPL-2.1), loaded dynamically, with `pawnio_open`, `pawnio_load` and `pawnio_execute`, and only through the device I/O control interface, for which the driver's licence exception keeps HardwareCockpit outside the GPL. The Pawn modules come unchanged from official releases, embedded and hash-checked; the driver checks a module's signature and refuses a changed one (ADR-0064). How the driver reaches a machine is ADR-0013's.
- **Why:** the legacy port I/O driver has a known vulnerability (CVE-2020-14979), is flagged by Windows Defender and blocked under HVCI; a driver of HardwareCockpit's own would need an EV certificate, Microsoft attestation and lasting responsibility for kernel code. PawnIO is signed and maintained, and the module a program loads fixes what it may do in the kernel.
- **Instead of:** the legacy port I/O driver; a kernel driver of HardwareCockpit's own.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [overview.md](overview.md), [security-model.md](security-model.md), [sources.md](../03-hardware/sources.md)

<a id="adr-0005"></a>
### ADR-0005 · Process model - a service and unprivileged clients

*service*

- **Decided:** `hwcockpitd` runs as a Windows service under LocalSystem, starts automatically and regulates from system start, with nobody logged on. It is the only process that writes to hardware, gives up every privilege it does not need (`SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO`) and has SID type `UNRESTRICTED`, so its service SID can stand in access lists. The window (`hwcockpit-ui`) and the command line (`hwcockpit`) run unprivileged in the user's session and are clients over the pipe (ADR-0006). The service has no network access whatsoever; an update check would run in the window (planned, ADR-0227). Vendor graphics interfaces are attached so that they can be exchanged, because the service runs in session 0.
- **Why:** only SYSTEM and administrators may open the PawnIO device, a UAC-filtered token is not enough, while the window should need no admin rights; a crash of the window must not stop the control, and the control must work before logon. A SYSTEM process without network has no network attack surface.
- **Instead of:** one elevated process - a window crash stops the control, the window runs as administrator, and without a logon nothing regulates.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [components.md](components.md), [overview.md](overview.md), [project-overview.md](project-overview.md), [security-model.md](security-model.md), [first-control.md](../03-hardware/first-control.md), [first-write-enable.md](../03-hardware/first-write-enable.md), [gpu-intel.md](../03-hardware/gpu-intel.md), [setup.md](../05-development/setup.md), [security-concept.md](../06-quality/security-concept.md), [installer.md](../07-operations/installer.md), [updates.md](../07-operations/updates.md)

<a id="adr-0006"></a>
### ADR-0006 · The pipe between the service and its clients

*service*

- **Decided:**
  - **Transport:** one named pipe, `\\.\pipe\hwcockpit`, created by the service with `FILE_FLAG_FIRST_PIPE_INSTANCE`, `PIPE_REJECT_REMOTE_CLIENTS` and a DACL of its own, never a default or NULL DACL: interactive users may read and write but not create instances, network logons are refused.
  - **Protocol:** JSON-RPC 2.0 in UTF-8, each message framed by a 4-byte little-endian length, at most 4 MiB; a handshake first, then one frame of readings per control cycle to subscribers.
  - **Identity:** impersonation at identification level, its result always checked; never the client's PID.
  - **Rights:** "read" for every interactive user; "operate" for administrators, through the linked token without a UAC prompt, and for accounts or groups named as operators; "manage" only for an elevated administrator.
- **Why:** local and bound to a Windows identity, with no open port, and usable from any JSON-RPC library; the hardening answers the known faults of privileged pipes - NULL DACL, squatting, PID authorisation, unchecked impersonation. "Operate" without UAC is a narrow delegation: it offers nothing that runs code or touches arbitrary files, and the emergency rule and hardware limits need "manage".
- **Instead of:** a local WebSocket (an open TCP port, no Windows identity); gRPC over the pipe (more tooling than simple third-party clients should need).
- **Described in:** [functional.md](../01-requirements/functional.md), [non-functional.md](../01-requirements/non-functional.md), [components.md](components.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [overview.md](overview.md), [security-model.md](security-model.md), [fuzzing.md](../06-quality/fuzzing.md), [security-concept.md](../06-quality/security-concept.md)

<a id="adr-0008"></a>
### ADR-0008 · Configuration format and storage location

*service*

- **Decided:** The control configuration - outputs, curves, custom sensors, calibration, profiles, rights - is one JSON file per machine in `%ProgramData%\HardwareCockpit\`, which only SYSTEM and administrators may write. It changes only through the pipe: the service checks schema and meaning, writes atomically and keeps backups. Every file carries `schema_version` and is migrated step by step, the original saved first. A file that cannot be read does not stop the service: it takes no output over and reports the error, with no silent fallback to a backup (ADR-0062). The JSON schema is generated from the Rust types (`crates/hwcockpit-config/config.schema.json`). The window's preferences live per user in `%AppData%\HardwareCockpit\`.
- **Why:** a service running as SYSTEM must interpret only files that only SYSTEM and administrators can write; one configuration per machine fits hardware that exists once, and it works before anyone logs on.
- **Instead of:** profiles in `%AppData%` (user-writable files read by SYSTEM, and none before logon); TOML (unwieldy for nested curve graphs); SQLite (neither diffable nor editable).
- **Described in:** [components.md](components.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [overview.md](overview.md), [project-overview.md](project-overview.md), [security-model.md](security-model.md), [conventions.md](../05-development/conventions.md), [release-process.md](../07-operations/release-process.md)

<a id="adr-0009"></a>
### ADR-0009 · Extensibility in version 1

*service*

- **Decided:** Version 1 is extended by readings, never by controls. A program of its own delivers sensor values over the pipe once a session with the right "operate" has approved it (F-025, ADR-0214); they appear as `ext/<program>/<sensor>`, may feed curves and custom sensors, never set an output, and count as invalid after a validity timeout, so that dependent outputs take their error behaviour. The file sensor this ADR also allowed is gone (changed in part by ADR-0224). Plugins are programs of their own that speak the pipe protocol (ADR-0204); no foreign code runs in the service.
- **Why:** most of what plugins would bring - a thermometer in a water loop, a value from a script - is had without a sandbox and without foreign code in the process that writes to hardware; foreign code runs in processes of its own, with its account's rights.
- **Instead of:** plugins in a sandbox from version 1 - interfaces bound early, a sandbox to build and keep.
- **Described in:** [functional.md](../01-requirements/functional.md), [components.md](components.md), [data-model.md](data-model.md), [overview.md](overview.md), [security-model.md](security-model.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0010"></a>
### ADR-0010 · Licence: MPL-2.0 throughout

*process*

- **Decided:** The whole repository is under MPL-2.0: `LICENSE` with the unchanged text, `license = "MPL-2.0"` in the workspace and every crate, and the SPDX line with the licence's notice in every source file. Files ported from LibreHardwareMonitor and other MPL sources keep their header and source citation. `PawnIOLib` and the embedded PawnIO modules stay LGPL-2.1, named in `THIRD-PARTY-NOTICES`; no GPL code, no GPL dependencies. `publish = false` stays: a licence is not a decision to publish crates. Whether replacing a module meets the LGPL is an open legal question, since the driver loads only modules its publisher signed (changed in part by ADR-0064).
- **Why:** one licence is the easiest to keep, protects the project's own files from closed forks and leaves the crates usable in other software; `hwcockpit-hw` consists largely of ported MPL files anyway.
- **Instead of:** MIT OR Apache-2.0 (a permanently mixed licence in `hwcockpit-hw`, closed forks of the app); GPL-3.0 (deters users of the crates and of the local interface).
- **Described in:** [overview.md](overview.md), [project-overview.md](project-overview.md), [conventions.md](../05-development/conventions.md), [rust-guidelines.md](../05-development/rust-guidelines.md)

<a id="adr-0011"></a>
### ADR-0011 · Repository hosting

*process*

- **Decided:** The repository is not public before the first version (M3) - changed in part by ADR-0296, which makes it public before. From the first version, after successful tests, GitHub is the public home of the code, its issues, pull requests, releases and CI.
- **Why:** until feasibility is proven the approach can be discarded or rebuilt without public expectations of support; afterwards the breadth of hardware depends on contributions - register dumps, board tables, reports - which arrive where people already are.
- **Instead of:** public on GitHub from the start; GitHub as a read-only mirror, where contributions would land unprocessed.
- **Described in:** [overview.md](overview.md), [information-architecture.md](../04-design/information-architecture.md), [build.md](../05-development/build.md), [conventions.md](../05-development/conventions.md), [git-workflow.md](../05-development/git-workflow.md), [rust-guidelines.md](../05-development/rust-guidelines.md), [setup.md](../05-development/setup.md), [installer.md](../07-operations/installer.md), [release-process.md](../07-operations/release-process.md)

<a id="adr-0012"></a>
### ADR-0012 · `hwcockpit-platform` for Windows system functions

*process*

- **Decided:** Windows functions without a hardware connection - service helpers and the privilege list, the pipe with its DACL, the caller's identity and rights, power notifications, folder access lists, process hardening - live in the crate `hwcockpit-platform`, which offers them as safe functions. `unsafe` is allowed in exactly two crates, `hwcockpit-hw` and `hwcockpit-platform`, every block with a `// SAFETY:` comment; every other crate sets `#![forbid(unsafe_code)]`. `hwcockpit-engine`, `hwcockpit-config` and `hwcockpit-ipc` depend on neither of them nor on `windows`: the protocol is in `hwcockpit-ipc`, its pipe transport in `hwcockpit-platform`.
- **Why:** the pipe's DACL, impersonation, token checks and the privilege list need `unsafe` Windows calls; in `hwcockpit-hw` they would turn a hardware library into a general Windows crate, and no maintained wrapper covers them all.
- **Instead of:** everything in `hwcockpit-hw`; third-party wrapper crates only.
- **Described in:** [components.md](components.md), [ipc.md](ipc.md), [overview.md](overview.md), [project-overview.md](project-overview.md), [security-model.md](security-model.md), [conventions.md](../05-development/conventions.md), [rust-guidelines.md](../05-development/rust-guidelines.md), [fuzzing.md](../06-quality/fuzzing.md)

<a id="adr-0013"></a>
### ADR-0013 · Delivering the kernel driver

*hardware*

- **Decided:** The installer carries PawnIO's unmodified `PawnIO_setup.exe` (`crates/hwcockpit-ui/vendor/`, its digest checked at the build) and runs it with `-install -silent`, so a person sees one installation and one rights prompt; the signed `.sys` is never extracted or shipped alone. The minimum version is the carried one (`MINIMUM_PAWNIO`, 2.2.0.0), and nothing is downloaded (ADR-0171). A required restart is said, and until then HardwareCockpit only reads. Without the driver it keeps running on vendor interfaces and Windows, mainboard fans visibly locked, with a button that installs it afterwards (F-046). Uninstalling leaves PawnIO, unless the installer brought it and the person ticks the unticked box "PawnIO entfernen" ("Remove PawnIO", ADR-0267).
- **Why:** a second, visible installation is too much to expect of anyone installing HardwareCockpit; PawnIO's licence allows redistributing the unmodified installer, not the driver file, and the carried package works offline.
- **Instead of:** a download during setup; a signed driver of HardwareCockpit's own; refusing to start without the driver.
- **Described in:** [functional.md](../01-requirements/functional.md), [ipc.md](ipc.md), [build.md](../05-development/build.md), [installer.md](../07-operations/installer.md)

<a id="adr-0014"></a>
### ADR-0014 · Write path and verification levels

*hardware*

- **Decided:**
  - **The original state is raw bytes.** Before the first write to an output, the registers that carry its state - mode, target, the DC/PWM bit - are saved byte for byte and written to disk; `restore()` plays them back, target before mode, and reads back to check. The interpretation serves display only, and the DC/PWM bit is never written. The read-back after a write reads the actual-value register, never the target.
  - **The unit of proof is the register family** - the chips that share one map. A family is proven for writing once takeover and hand-back are shown on one real machine with a measured change of speed: the banked Nuvoton chips (ADR-0100). Other families are written unproven under ADR-0173. The levels for reading became information rather than a lock (ADR-0043, ADR-0048).
- **Why:** an output has a mode; writing back a percentage would leave it in manual mode and the board's automatic gone. Bytes played back uninterpreted also restore modes the code does not know. Proof per chip model would block 66 detected chips; the map is what they share.
- **Instead of:** saving an interpreted state or the percentage; proof per chip model; enabling per vendor.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [data-model.md](data-model.md), [overview.md](overview.md), [security-model.md](security-model.md), [README.md](../03-hardware/README.md), [first-control.md](../03-hardware/first-control.md), [first-write-enable.md](../03-hardware/first-write-enable.md), [super-io.md](../03-hardware/super-io.md), [usb-devices.md](../03-hardware/usb-devices.md), [first-run-setup.md](../04-design/first-run-setup.md), [support.md](../07-operations/support.md)

<a id="adr-0015"></a>
### ADR-0015 · USB HID fan controllers

*hardware*

- **Decided:** External controllers on USB HID are a second transport inside `hwcockpit-hw` (`hid.rs`, `controller/`), not a crate of their own, reached through `hidapi` with the feature `windows-native`, so that no C code is built and no `unsafe` of HardwareCockpit's own arises. HID needs no administrator rights, yet only the service opens the devices (ADR-0005); one another process holds is named and left alone. For the Aquaero only facts are used - report IDs, offsets, scalings - in the project's own form, without an MPL header; its readings are checked by the device's own arithmetic (P = U · I in every channel), and it stays "from tables" until the channel-to-socket order and the temperature path are seen on its display. Which USB families are written is ADR-0182's.
- **Why:** ADR-0012 holds `unsafe` to two crates, and enumerating devices by hand is `unsafe` code of no value of its own; a device the test machine's fans hung on made the generic write machinery provable on real hardware.
- **Instead of:** a crate `hwcockpit-usb`; HID through the `windows` crate by hand; waiting for a protocol description from the maker.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [ipc.md](ipc.md), [usb-devices.md](../03-hardware/usb-devices.md), [fuzzing.md](../06-quality/fuzzing.md)

<a id="adr-0016"></a>
### ADR-0016 · Detecting the speed sensor of an output

*service*

- **Decided:** Beside the sensor the hardware suggests - preselected, never saved unasked - the service can detect it: `identify.start`, `identify.cancel` and the notification `identify.progress`, right "operate", with a lease, and never while a calibration runs (`busy`). It holds the output at 100 %, then at 60 % - or 10 points above its saved minimum or start, at most 80 % - lets each level settle for 5 cycles and averages 3. A sensor has followed if its speed fell by at least 150 rpm and 15 %; the answer names every one, clearest first, and nothing is stored until someone confirms. Afterwards the output returns to its curve or its firmware; the emergency rule aborts the run. The setup's "Erkennen" ("Detect") and "Noch einmal hochdrehen" ("Spin up again") use it.
- **Why:** a cable, a Y-splitter or a header without a tach signal breaks any fixed rule; two levels the service sets itself also catch a fan the BIOS holds at 100 %.
- **Instead of:** detecting during calibration (misses a fan already at 100 %); watching regulation passively (needs regulation already running).
- **Described in:** [data-model.md](data-model.md), [ipc.md](ipc.md), [first-run-setup.md](../04-design/first-run-setup.md)

<a id="adr-0017"></a>
### ADR-0017 · The window's log

*window*

- **Decided:** The window keeps a log of its own, per user, in `%LOCALAPPDATA%\HardwareCockpit\logs\`, through `tracing-appender`: one file a day, the last seven kept, level `warn` unless `HWCOCKPIT_LOG` says otherwise, written synchronously; a debug build also writes to stderr (`crates/hwcockpit-ui/src/logging.rs`). The diagnostic bundle collects it and removes account names.
- **Why:** an error in the tray, the autostart or window creation has nobody to be shown to; a file with the user survives a crash and a lost connection, the most frequent failure. Synchronous, because the window ends with `std::process::exit`, which would lose a background writer's last lines.
- **Instead of:** the Windows event log (needs a source registered by an installer); reporting to the service (fails exactly when the connection is the problem).
- **Described in:** [data-model.md](data-model.md), [overview.md](overview.md), [security-model.md](security-model.md), [information-architecture.md](../04-design/information-architecture.md), [support.md](../07-operations/support.md)

<a id="adr-0018"></a>
### ADR-0018 · Fan roles

*service*

- **Decided:** An output has an optional role in the configuration, `controls.<id>.role`: `cpu`, `case` or `radiator`, and `pump` (ADR-0019); missing means none. The hardware cannot say it - headers are numbered, not labelled - so the person sets it in the setup, one choice per header, prefilled from the name given. The setup writes one curve per preset and role in use: CPU and radiator follow the lead temperature, the radiator with more hysteresis; case fans follow a case temperature; a fan without a role gets the CPU curve.
- **Why:** the role is a property of the fan one hears and belongs beside its name; case fans should follow the air in the case, not every load spike of the processor.
- **Instead of:** deriving the role from the name (a rename would silently change it); asking only while a fan is spinning.
- **Described in:** [data-model.md](data-model.md), [first-run-setup.md](../04-design/first-run-setup.md)

<a id="adr-0019"></a>
### ADR-0019 · The pump role

*service*

- **Decided:** A pump is protected in the service, for every way in. The planner never lets an output with the role `pump` stand still; the check of the file refuses `role: "pump"` with `zero_rpm_allowed: true`, and a pump on a curve without `params.minimum`; `calibration.start` refuses a pump (`unsupported`, reason `pump`), as it refuses an output nobody has ruled a pump out on (ADR-0066). Detection stays allowed. The setup runs a pump fixed at 100 %, unmeasured; only with "Pumpe nach Temperatur regeln" ("Control pump by temperature") ticked does it follow a curve, its minimum set to 60 % if none is. A fixed duty is at least its minimum, else 60 % (ADR-0079).
- **Why:** a pump must not stand still and must not go through a calibration, which drives down to standstill; how low a given pump may run only its datasheet knows, so a minimum is required rather than guessed.
- **Instead of:** the protection only in the window (the command line and a hand-edited file get past it).
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [usb-devices.md](../03-hardware/usb-devices.md), [curve-editor.md](../04-design/curve-editor.md), [first-run-setup.md](../04-design/first-run-setup.md), [ui-tests.md](../06-quality/ui-tests.md)

<a id="adr-0020"></a>
### ADR-0020 · Emergency rule - source and thresholds

*service*

- **Decided:**
  - **Source:** the processor's temperature, read through PawnIO's `IntelMSR` and `AMDFamily17`: the package on Intel (`cpu/0/temp/package`), Tctl on AMD (`cpu/0/temp/tctl`). Each graphics card and drive has a rule of its own beside it (ADR-0253).
  - **Intel:** in at the throttling point (TjMax less TCC offset), or 5 K under TjMax where that is higher (ADR-0142); out 10 K below.
  - **AMD:** the part's figure as AMD states it where the table names the part, otherwise 95 °C Tctl in and 85 out (ADR-0172).
  - **Hold:** ten seconds of readings above the threshold (ADR-0076, ADR-0258).
  - **Set** with the right "manage" in the section `safety`, within bounds the service enforces (ADR-0142).
  - **Without a source no output is taken over** (`emergency_unarmed`); a source lost later hands the outputs back after a grace (ADR-0059, ADR-0223).
- **Why:** the processor itself says when it is too hot, and that is when every fan has to help; with enough cooling it is not reached in everyday use. A rule that cannot be switched off must not be silently missing.
- **Instead of:** shortly before TjMax, or one fixed figure for every part (fires in everyday use on some, never on others); regulating without the rule.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [asus-embedded-controller.md](../03-hardware/asus-embedded-controller.md), [cpu.md](../03-hardware/cpu.md), [first-control.md](../03-hardware/first-control.md), [storage-memory-network.md](../03-hardware/storage-memory-network.md), [first-run-setup.md](../04-design/first-run-setup.md), [hardware-and-command-palette.md](../04-design/hardware-and-command-palette.md)

<a id="adr-0022"></a>
### ADR-0022 · Custom sensors

*service*

- **Decided:** Time average, mix (`max`, `min`, `average`, `sum`, `subtract`) and offset are computed in the engine after reading and before control, stored under `sensors.custom` with a `name`, IDs `custom/…`. Inputs and result are temperatures only. A custom sensor may use other custom sensors; the check refuses cycles. It is invalid when an input is; a time average is invalid only while its input is, and otherwise averages the valid values in its window. The emergency rule never sees them. Limits: 64 custom sensors, 2 to 8 inputs per mix, a window of 1 to 3600 s. They are edited under "Eigene Sensoren" ("Custom sensors") on the curves' page, in its draft.
- **Why:** appended to the inventory, they reach layout, frame, history and curves without a special case; temperatures only, because curves follow temperatures; chains, because smoothing a mix is the most frequent wish.
- **Instead of:** any kind of sensor (no curve could use the result); invalid while any gap is in the window (a minute of error behaviour for one dropout).
- **Described in:** [data-model.md](data-model.md), [ipc.md](ipc.md), [storage-memory-network.md](../03-hardware/storage-memory-network.md), [curve-editor.md](../04-design/curve-editor.md)

<a id="adr-0023"></a>
### ADR-0023 · Import and export of the configuration

*service*

- **Decided:** An export is `config.get` written to a file chosen in Windows' own save dialog. An import is `config.import`: the service migrates, checks and stores the document, and it replaces the whole configuration, calibrations and pairings included. A newer version is refused (`unsupported_version`), an invalid file returns its problems, and hardware this machine lacks is no error. Without the right "manage", what needs it - log level, event log, `safety`, `security`, an output's floors - is kept from the configuration in force and named in `kept`. The window shows a summary first and then asks "Behalten" ("Keep") or "Zurücknehmen" ("Revert"), with no clock (ADR-0038). Command line: `hwcockpit config export|import|check`.
- **Why:** after an import exactly the file applies, which is what restoring a backup means; a partial import could tear references apart.
- **Instead of:** keeping this machine's calibrations; choosing sections; refusing the import for want of "manage".
- **Described in:** [ipc.md](ipc.md), [ui-tests.md](../06-quality/ui-tests.md)

<a id="adr-0024"></a>
### ADR-0024 · Monitoring the integrated graphics

*hardware*

- **Decided:** Graphics adapters are read by the service, never written, in `hwcockpit-hw/src/gpu/`: load per engine and memory through D3DKMT (`D3DKMTQueryStatistics`); the integrated graphics' power through RAPL (`MSR_PP1_ENERGY_STATUS`, through PawnIO's `IntelMSR`); clock, temperature and voltage through Intel's IGCL (`ControlLib.dll`, loaded dynamically - if it is missing, only those values are). Every engine the driver reports is a sensor, `gpu/intel/<n>/load/<engine>`, and `load/total` is the highest of them. `system.info` lists adapters under `graphics`, the frame other vendors moved into later.
- **Why:** D3DKMT gives the numbers Windows' own statistics give, with no driver and no admin rights; the energy counter was in reach through a module already loaded; no engine is hidden, since the driver never says an unnamed one is unimportant.
- **Instead of:** Windows performance counters (summed per process, engines only numbered, delayed).
- **Described in:** [functional.md](../01-requirements/functional.md), [hardware-matrix.md](../01-requirements/hardware-matrix.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [gpu-intel.md](../03-hardware/gpu-intel.md), [hardware-and-command-palette.md](../04-design/hardware-and-command-palette.md)

<a id="adr-0025"></a>
### ADR-0025 · Error behaviour per output

*service*

- **Decided:** When an output's curve has no valid reading, the output holds its last value for three cycles and then takes its error behaviour, `on_error`: `"hardware_auto"`, the default - back to the firmware through `restore()` - or `{"fixed": N}`, never below the output's minimum and never 0 %. It returns to its curve after three valid cycles in a row. A pump runs at 100 % whatever is set, and so does an output without an automatic of its own, a USB device's, where no fixed value is set (changed in part by ADR-0250). The emergency rule takes precedence and takes a handed-back output over again. The frame carries one entry per output of the layout, in its order.
- **Why:** the board's automatic follows its own sensor and stays quiet, where 100 % for every dropout turned everything up for a briefly missing adapter; three cycles each way keep a flickering sensor from toggling between board and curve.
- **Instead of:** 100 % always; holding the last value (a fan at 25 % while the temperature rises unseen).
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [components.md](components.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [asus-embedded-controller.md](../03-hardware/asus-embedded-controller.md), [first-control.md](../03-hardware/first-control.md), [curve-editor.md](../04-design/curve-editor.md)

<a id="adr-0026"></a>
### ADR-0026 · A failed sensor stays visible

*service*

- **Decided:** In the frame the reason `blind` stands for every output in error behaviour, and the drive says where it went: `[null, "blind"]` back with the hardware, `[70, "blind"]` at its fixed value. `hardware` is kept for an output no profile regulates (changes ADR-0025 in that point). The rule it stands for, and is cited for: a missing reading is shown as missing, never as nought or a made-up value.
- **Why:** with ADR-0025's default a failed sensor would have looked like a fan nobody set up; one reason for the failure, whatever the output does next, keeps it visible without a new field.
- **Instead of:** a reason of its own for "handed back for lack of a reading"; a warning in the status beside an unchanged frame.
- **Described in:** [ipc.md](ipc.md), [storage-memory-network.md](../03-hardware/storage-memory-network.md), [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0027"></a>
### ADR-0027 · The command line's remaining duties

*window*

- **Decided:** `hwcockpit config reload` calls `config.reload` (right "manage"): the service rereads, migrates and checks its file and stores it as the next revision, or refuses it and keeps the one in force. `hwcockpit sensors refresh` calls `sensors.rescan` (right "operate"), which detects the hardware as after waking: outputs briefly handed back, enumerated again, taken over after the grace. `hwcockpit service stop|start` uses the service control manager and, without administrator rights, says so rather than elevating. `hwcockpit window show|hide` signals the window through named events of the logon session, never through the service; hide closes it into the tray.
- **Why:** detecting anew takes the proven path of waking rather than enumerating under outputs in manual mode; a command line that opens UAC prompts by itself stops scripts.
- **Instead of:** rescanning without handing back (a backend's re-initialisation could take a chip out of manual mode); elevating by itself.
- **Described in:** [ipc.md](ipc.md), [storage-memory-network.md](../03-hardware/storage-memory-network.md)

<a id="adr-0028"></a>
### ADR-0028 · The emergency rule moves only the regulated outputs

*service*

- **Decided:** In an emergency the outputs the active profile regulates go to 100 %, one handed back in error behaviour included, which is taken over again for it; an output whose device has an automatic of its own - a graphics card's fan - goes back to that instead (changed in part by ADR-0041). An output without a profile stays with its firmware and appears as `[null, "hardware"]`. The window says "alle geregelten Ausgänge auf 100 %" ("all regulated outputs at 100 %"); where the rule holds and moves nothing, that is no emergency - no alarm, band or notification (changed in part by ADR-0139).
- **Why:** HardwareCockpit touches only what someone has set up; a fan deliberately left with the BIOS, or a fresh installation with nothing set up, is not taken over, and a firmware curve mostly follows the processor anyway.
- **Instead of:** taking over every writable output in an emergency.
- **Described in:** [ipc.md](ipc.md), [security-model.md](security-model.md), [security-concept.md](../06-quality/security-concept.md)

<a id="adr-0029"></a>
### ADR-0029 · Registering the service

*service*

- **Decided:** The service's own program registers it: `--install` copies the programs to `%ProgramFiles%\HardwareCockpit\` and registers the copy; `--uninstall` stops the service, runs `--restore-only` and deregisters, keeping the registration on code 4. Name and display name `HardwareCockpit`, own process, LocalSystem, automatic start, SID type `UNRESTRICTED`, the reduced privilege list, the event source (ADR-0030). Recovery: restart after 1 s on the first two failures, `--restore-only` from the third, the count reset after 24 hours, an error exit counted as a failure. The installed files are `hwcockpit-service.exe` and `hwcockpit-cli.exe` (changed in part by ADR-0130, ADR-0096). Without administrator rights it says so and does not elevate.
- **Why:** one place, in Rust with tests, holds the whole service configuration, and the installer calls it rather than repeating it (ADR-0040); a program that runs as SYSTEM must lie where only administrators can replace it.
- **Instead of:** the command line registering (it would have to know another program's settings); `sc.exe` scripts (the settings twice, code 4 unchecked); registering in place from a folder the user can write to.
- **Described in:** [components.md](components.md), [security-model.md](security-model.md), [setup.md](../05-development/setup.md), [installer.md](../07-operations/installer.md)

<a id="adr-0030"></a>
### ADR-0030 · Windows event log and a size brake for the log

*service*

- **Decided:** The daily log file stays the service's main log. Where switched on (ADR-0031), a short, fixed list of what an administrator must know also goes to the Application log under the source `HardwareCockpit`, with a message table in the service's program: a failed start, the emergency rule on and off, a failed hand-back, a rescue by `--restore-only`, an unreadable configuration, a hung loop, a panic. The list is a type with fixed numbers (`Event` in `crates/hwcockpitd/src/eventlog.rs`, changed in part by ADR-0063). A day's file takes everything up to 50 MiB, then only warnings, errors and the audit, and nothing past 100 MiB; refusals are written once a minute and counted (changed in part by ADR-0202).
- **Why:** administrators and central monitoring look into the Event Viewer first, and only what matters belongs there; at the verbose level a day's file was estimated at 70 to 200 MB, over a gigabyte in a week.
- **Instead of:** a manifest-based channel of its own (much more effort, fewer people look there); mirroring every warning; rotation by size (a new dependency, no longer one file a day).
- **Described in:** [data-model.md](data-model.md), [ipc.md](ipc.md), [project-overview.md](project-overview.md), [support.md](../07-operations/support.md)

<a id="adr-0031"></a>
### ADR-0031 · The event log is a setting, off by default

*service*

- **Decided:** Writing ADR-0030's events to the Windows Application log is the setting `general.event_log`, off by default, changed only with the right "manage" and in force at once, without a restart; an import without "manage" keeps it. `--install` registers the event source whether it is on or not. The log file gets the same events either way. Two are written to the event log whatever the setting: a panic's report (ADR-0052) and a pipe instance that cannot be created (ADR-0053).
- **Why:** on a private machine the Application log is someone else's stage, and unasked entries - an emergency switching on and off at a notebook's throttling point - stand out badly; in a company, monitoring wants exactly them.
- **Instead of:** always writing; on by default.
- **Described in:** [data-model.md](data-model.md), [ipc.md](ipc.md), [project-overview.md](project-overview.md), [installer.md](../07-operations/installer.md), [support.md](../07-operations/support.md)

<a id="adr-0032"></a>
### ADR-0032 · Memory in monitoring

*hardware*

- **Decided:** Memory is a backend that only reads, through Windows: used, total and load of the physical memory and of the commit from `GlobalMemoryStatusEx`, and the standby list from the "Memory" performance counters through PDH (changed in part by ADR-0158; `GetPerformanceInfo` only where they fail). Sensors `memory/0/data/…` and `memory/0/load/…`, no controls, never a source of the emergency rule. The modules' temperatures over the SMBus belong to the same topic, read through official PawnIO SMBus modules (ADR-0180). Memory has a page of its own and a card on the overview.
- **Why:** one documented call, no driver and no privilege, so it also runs without PawnIO (F-046); a value taken from an undocumented system query would have to be guessed anew with every Windows update.
- **Instead of:** the physical memory alone (a machine that pages heavily looks like one with memory free).
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [storage-memory-network.md](../03-hardware/storage-memory-network.md)

<a id="adr-0033"></a>
### ADR-0033 · Drives in monitoring

*hardware*

- **Decided:** Drives are only read, with no kernel driver and no vendor DLL: `DeviceIoControl` on `\\.\PhysicalDriveN`, the storage IOCTLs for NVMe and ATA pass-through for SATA. Nothing is ever written to a drive, and no vendor-specific NVMe command is sent. The temperature is read every cycle, the endurance values every 60 s - life, data read and written, power-on hours and count, uncorrected errors, with the kinds `Count` and `Duration`; the full attribute table comes on request through a call of its own. A drive is `storage/<n>`, re-found by a hash of its serial number (`state\places.json`, ADR-0228). One page "Datenträger" ("Drives"), a card per device. A hard disk is read only while Windows says it runs (ADR-0166); capacity and letters (ADR-0042) and activity and rates (ADR-0216) came later.
- **Why:** a drive is the one part where a slip costs data; the documented IOCTLs answer beside running I/O and need no elevation.
- **Instead of:** Windows' storage reliability counters over WMI (elevation needed, narrow types); temperature alone.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [components.md](components.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [project-overview.md](project-overview.md), [storage-memory-network.md](../03-hardware/storage-memory-network.md)

<a id="adr-0034"></a>
### ADR-0034 · Notices in the window and the event history

*window*

- **Decided:** The service is the source of what happened. A second `tracing` layer keeps its recent lines, structured - time, level, target, message, code, fields - in a bounded ring buffer that ends with the service; `log.tail` (right "read") returns at most 500 from a level up, fetched on request and never streamed. The window shows the machine's state in a light in the header, an emergency as a line over every page while it lasts, detection warnings on the overview only, and a new notice once as a toast. The events, in German, are on the page "Ereignisse" ("Events"); the English log lines have a view of their own (changed in part by ADR-0094). A past emergency is an alarm the service keeps until acknowledged (changed in part by ADR-0105).
- **Why:** the window is not always open, so only the service can know what happened at night; the window reads fields rather than parsing a log format nobody promised as an interface.
- **Instead of:** the window reading the log file itself; a light that shows only the present (a seconds-long emergency stays unseen).
- **Described in:** [ipc.md](ipc.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0035"></a>
### ADR-0035 · Network in monitoring

*hardware*

- **Decided:** Network interfaces are read through one call, `GetIfTable2`, with no driver, no rights and no write path. Only real hardware appears - neither loopback nor tunnel - connected or not; a disconnected interface stays listed and reports no values. Six sensors each: `throughput/in|out`, the difference of two readings; `data/in|out`, the counters since the interface started; `load/in|out`, each direction against its own link speed, absent where none is reported. An interface is `network/<n>`, re-found by a hash of its `InterfaceGuid` (`state\places.json`, ADR-0228). IP and MAC addresses are never read. A card on the overview, and a page of its own (ADR-0036).
- **Why:** a pulled cable or a switched Wi-Fi must not change the layout, or curves and history lose their columns; Windows renumbers interfaces, while the GUID persists.
- **Instead of:** only connected interfaces; everything Windows enumerates (fifteen to twenty mostly silent rows).
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [components.md](components.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [project-overview.md](project-overview.md), [storage-memory-network.md](../03-hardware/storage-memory-network.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0036"></a>
### ADR-0036 · A page of its own for the network

*window*

- **Decided:** The network has a page under "Hardware", after the drives, with one card per interface in the form of the drives page: name, adapter and state, link speed, the two throughputs large, load and counters small, and a chart of received and sent over the chosen span in the first two series colours, with a legend. A disconnected interface is a quiet card, not a hole and not greyed out. The overview's card stays and leads to the page. A measurement that sends data itself would run in the window, never in the service (AGENTS.md, rule 7).
- **Why:** the page is the place for what comes later - a measurement measures one line, so it belongs in that line's card - made once rather than broken out of a card afterwards.
- **Instead of:** the overview's card alone (ADR-0035 first had it so); one shared chart for every interface; a list with a detail pane, a layout no other page has.
- **Described in:** [storage-memory-network.md](../03-hardware/storage-memory-network.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0037"></a>
### ADR-0037 · Where a fan gets its curve

*window*

- **Decided:** Assigning a curve to an output is a change of the configuration, stored through `config.put` and checked like any other; the service stays the only writer, and the emergency rule stands above it. Any profile can be edited, not only the running one, and the window says which. Where it happens moved: on the page "Profile & Kurven" ("Profiles & curves"), where each profile owns its curves (changed in part by ADR-0193); the short form `controls.assign` is gone (ADR-0197). What stays of this ADR is "Alles ans BIOS" ("Everything to the BIOS", `controls.release_all` and `controls.resume`), which hands every output to its firmware without stopping the service - with no question before it since ADR-0244.
- **Why:** after the setup no way was left to give a fan a curve (F-001, F-002); profiles should be preparable without switching the machine; and a rescue that works in any state is the button most wanted when something goes wrong.
- **Instead of:** assigning from the overview's card of outputs.
- **Described in:** [ipc.md](ipc.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0038"></a>
### ADR-0038 · No clock in the confirmation dialogue

*window*

- **Decided:** Nothing in the window reverts a change by itself. The question after a change that can be heard waits with "Behalten" ("Keep") and "Zurücknehmen" ("Revert") for as long as it takes, and it is asked only where the stored change acts now (changed in part by ADR-0242). What has nothing to hear is asked about beforehand, as an import is; "Alles ans BIOS" asks nothing and offers its way back in a receipt (changed in part by ADR-0244). Reverting is done by hand.
- **Why:** the countdown took a change away while its result was still being listened to, and it never protected against someone who confirms a dangerous setting and walks away; that case is the emergency rule's, and without the rule's source nothing is driven at all.
- **Instead of:** a clock for fixed duties only; a longer clock.
- **Described in:** [curve-editor.md](../04-design/curve-editor.md), [design-system.md](../04-design/design-system.md), [information-architecture.md](../04-design/information-architecture.md), [STYLE.md](../04-design/mockups/STYLE.md)

<a id="adr-0039"></a>
### ADR-0039 · Curves that do not cool

*service*

- **Decided:** The check of the configuration in `hwcockpit-config` warns about a curve that falls while the temperature rises, and one that sends a fan below its start in the heat; its findings have a level, `deny` or `warn`. A warning is stored only once confirmed, as a property of the protocol: `config.put` answers `needs_confirmation` unless `accept_warnings` is set - for the warnings the change brings (changed in part by ADR-0146) - and `config.import` asks about every warning of the file. Loading at start never refuses; it logs. Too little duty in the heat is warned about on temperatures no emergency rule watches (ADR-0109), as are a duty of 0 % by hand, a fixed curve at 0 % and an offset to 0 % in the heat (ADR-0253). The curve editor shows them in its warning band.
- **Why:** the person keeps the decision about their machine, but not casually; checked in the service, because files also arrive by the command line, an import and a hand edit.
- **Instead of:** refusing such curves (a wall, and yesterday's file no longer loads); warning in the window alone.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [curve-editor.md](../04-design/curve-editor.md)

<a id="adr-0040"></a>
### ADR-0040 · The installer

*process*

- **Decided:** An NSIS package installs per machine into `%ProgramFiles%\HardwareCockpit`, with no choice of folder, and leaves the service to the service's own program: it calls `hwcockpit-service.exe --install` after putting the files down and `--uninstall` before removing them, so `install.rs` stays the one truth for registration and privilege list, with fixed, documented exit codes. `--install` registers nothing from a folder another account may change. The one exception: the uninstaller deregisters a service whose program is missing itself, once the machine has restarted since it last ran (changed in part by ADR-0237). A certificate is left to publication (ADR-0011); until then the package is unsigned.
- **Why:** NSIS gives several languages in one installer, and MSI's strength, enterprise distribution, is not this program's case; the knowledge of how to install the service, kept twice, would drift apart exactly at the privilege list.
- **Instead of:** WiX/MSI, describing the service once more in XML; a ZIP with a manual `--install`; a self-signed certificate.
- **Described in:** [project-overview.md](project-overview.md), [security-model.md](security-model.md), [build.md](../05-development/build.md), [installer.md](../07-operations/installer.md), [release-process.md](../07-operations/release-process.md)

<a id="adr-0041"></a>
### ADR-0041 · Reading and controlling NVIDIA graphics cards

*hardware*

- **Decided:** An NVIDIA card's temperatures, fans and coolers are read and set through NVAPI alone (`nvapi64.dll`, loaded dynamically); load and memory come from Windows' graphics kernel (ADR-0161). A cooler's lower limit as NVAPI reports it (30 % on a GT 1030) is shown and taken into a curve's minimum. In an emergency the cooler goes back to the card's own automatic control, not to 100 %. No cooler is writable until a proof has passed on its card's model, and a passively cooled card proves nothing (changed in part by ADR-0177).
- **Why:** only NVAPI reports the limit; without it the window would show 20 % while the card runs 30 %. The emergency rule fires on the processor's temperature, and the card knows its own better.
- **Instead of:** NVML - documented and stable, but blind to the limit.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [non-functional.md](../01-requirements/non-functional.md), [ipc.md](ipc.md), [project-overview.md](project-overview.md), [security-model.md](security-model.md), [gpu-nvidia.md](../03-hardware/gpu-nvidia.md), [nvidia-highest-temperature.md](../03-hardware/nvidia-highest-temperature.md)

<a id="adr-0042"></a>
### ADR-0042 · Capacity, partitions and drive letters

*hardware*

- **Decided:** A drive's page names its capacity, its partitions and the letters on it with their size and free space, so that a device can be recognised as a disk in the machine. The partition table is read once; the letters and their free space again every minute with the health (changed in part by ADR-0149). Free space never becomes a sensor: no history, nothing a curve can follow.
- **Why:** a serial number does not say which disk is meant; the letter does. A free-space sensor would bring a ticked quantity with a history in by the back door.
- **Described in:** [ipc.md](ipc.md), [storage-memory-network.md](../03-hardware/storage-memory-network.md)

<a id="adr-0043"></a>
### ADR-0043 · A chip without a dump is read, and checks its own map

*hardware*

- **Decided:** Every chip whose register map is ported is read; its level - `Contradicted`, `FromTables`, `SelfChecked`, `ReadVerified`, `WriteVerified` - says how far its numbers can be trusted and stands at the number. A self-check at every start (ADR-0048) gives `SelfChecked`; a chip that fails it is still read, marked, and never written. A dump proves the access scheme (`Banked`, `IteIndexed`, `EcSpace`); LibreHardwareMonitor supplies the map. Writing still needs proof (changed in part by ADR-0048, ADR-0173).
- **Why:** the rule "a dump or silence" left seventeen finished ITE maps mute and made a known chip look like none. Whoever knows their board spots a wrong value at once - feedback only visible numbers can bring.
- **Instead of:** a plausibility range check - a map shifted by one byte often yields plausible values.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [non-functional.md](../01-requirements/non-functional.md), [README.md](README.md), [ipc.md](ipc.md), [project-overview.md](project-overview.md), [usb-devices.md](../03-hardware/usb-devices.md), [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0044"></a>
### ADR-0044 · No simulated mainboard on a machine without a chip

*service*

- **Decided:** A machine without a supported Super I/O chip has no mainboard outputs: no setup, no calibration and no curve for a fan nobody installed. Without a readable temperature source the emergency rule is unarmed and nothing is taken over (ADR-0020). The simulated chip (`MockBackend`) is added only under `--rehearse`.
- **Why:** the simulated chip was an invented case fan, regulated every second, and it propped the emergency rule on a temperature that never reached its limit - a rule that looks like protection and cannot fire.
- **Instead of:** keeping it with a "simulated" mark - a mark does not excuse offering a device that does not exist.
- **Described in:** [overview.md](overview.md), [project-overview.md](project-overview.md), [security-model.md](security-model.md)

<a id="adr-0045"></a>
### ADR-0045 · The cores on AMD: chiplets, and no band

*hardware*

- **Decided:** Zen reports no temperature per core. The processor's value is Tctl; each chiplet's temperature (Tdie, not Tctl's scale) is read as `cpu/0/temp/ccd-0` and up, shown as "CCD 1", in a field of its own (`ProcessorInfo::chiplets`), never in `cores`. On AMD the overview draws no core band: the warmest chiplet and the spread stand as figures. The chiplets are "from tables" (ADR-0043); which models, ADR-0046.
- **Why:** a band needs spread, which one or two chiplets lack, and an upper limit, which no Zen register reports. Calling a chiplet a core would make two "cores" stand for sixteen.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [cpu.md](../03-hardware/cpu.md)

<a id="adr-0046"></a>
### ADR-0046 · The AMD chiplets: the model table and the valid bit

*hardware*

- **Decided:** A chiplet's temperature is read at `0x00059800 + offset + index × 4`, offset and upper bound taken per family and model from a table of nine groups - Zen and Zen+ included, up to sixteen chiplets - wider than LibreHardwareMonitor's `Amd17Cpu.cs`. The bound is no count: every chiplet is asked, all ones are discarded, bit 11 must say valid, and bits 10:0 give `raw × 0.125 − 49` (`crates/hwcockpit-hw/src/cpu/amd/ccd.rs`).
- **Why:** the number of devices comes from the hardware, not from a table's length - an invented chiplet would look like a cold one. The porting source's formula reads 256 K too low where the valid bit is clear.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [cpu.md](../03-hardware/cpu.md)

<a id="adr-0047"></a>
### ADR-0047 · Which readings declare a trust level

*hardware*

- **Decided:** Only reverse-engineered register paths declare a level: the mainboard chips not confirmed against a dump and, on AMD, the processor's temperatures (`cpu/0/temp/`, `from-tables`). Interfaces whose vendor documents their meaning declare none. The levels travel as a list of their own, `sources` in `system.info` (prefix and level), which marks every reading under the prefix. A level is declared beside its register path; raising it by a matching dump is not built.
- **Why:** a mark standing everywhere would say nothing, and a number without one reads as checked. The processor is no chip one writes, so it gets no `ChipInfo`.
- **Described in:** [ipc.md](ipc.md)

<a id="adr-0048"></a>
### ADR-0048 · What the self-check proves: the family and the access

*hardware*

- **Decided:** `SelfChecked` means: the detection names the chip, and the self-check proves the monitor block belongs to that family and is addressed correctly. It reads registers with one right answer, as LibreHardwareMonitor's `Nct677X.cs` and `IT87XX.cs` do - on Nuvoton the vendor word `0x5CA3` across the bank switch, the family byte `0xC1` and the bank register's read-back; on ITE `0x58` reading `0x90` or `0x7F`. A register that does not answer never counts as a contradiction.
- **Why:** the earlier check on the fan-source enumeration let three random bytes in five through, and an absent register (`0xFF`) confirmed the map.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md)

<a id="adr-0049"></a>
### ADR-0049 · Load per core from Windows, one row per core

*hardware*

- **Decided:** The load per core comes from `NtQuerySystemInformation` with `SystemProcessorPerformanceInformation`, as LibreHardwareMonitor's `CpuLoad.cs` reads it, the buffer checked against the reported length (`crates/hwcockpit-hw/src/cpu/load.rs`). A core's threads are combined, so load, temperature and clock list the same cores; the total load is their mean.
- **Why:** load is no register - only the operating system knows it. The performance counters' names are localised, and 22 loads beside 16 temperatures line nothing up.
- **Instead of:** PDH performance counters; one row per logical processor.
- **Described in:** [security-model.md](security-model.md), [cpu.md](../03-hardware/cpu.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0050"></a>
### ADR-0050 · A core's type is named by its rank

*window*

- **Decided:** Windows' `EfficiencyClass` is shown as the core's rank among the classes the processor reports - "schnell" (fast), "mittel" (middle), "sparsam" (frugal) - and not at all where every core shares one. The tip adds the vendor's term where a table keyed on vendor and number of classes knows it: Intel's P-, E- and LP-E-Core.
- **Why:** four cores at 1.1 GHz read as idle unless their type stands beside them. A rank holds on any processor; "E" beside a Zen 5c core would say something false about its architecture.
- **Described in:** [page-layout.md](../04-design/page-layout.md)

<a id="adr-0051"></a>
### ADR-0051 · One way for each kind of control

*window*

- **Decided:** Each kind of control - tip, explanation, choice, menu, tabs, dialog, scroll bar - is built once and used everywhere, with its focus, keys and screen-reader description, and its look comes from the project's tokens, never the system's. Every explanation is reachable by the keyboard; words that must outlast the pointer open in a sheet that can be copied and closes with Escape.
- **Why:** pointer-only tips hid every explanation from the keyboard, system menus broke the look, and each place solved focus and Escape anew.
- **Instead of:** the system's scroll bars - leaving Windows' own scrolling behaviour is the accepted cost.
- **Described in:** [ipc.md](ipc.md), [curve-editor.md](../04-design/curve-editor.md), [design-system.md](../04-design/design-system.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0052"></a>
### ADR-0052 · After a panic the service hands the fans back at once

*service*

- **Decided:** The release build unwinds on a panic; `hwcockpitd` does not compile otherwise. The control loop catches a panic per pass, hands every control back through the poisoned lock, keeps `state\restore.json` and exits with code 3 for a restart. A panic on another thread that may write marks the service faulted, and the loop does the same. Every panic goes to the log and the event log. A request's panic closes only its connection (ADR-0085), a reading source's switches that source off (ADR-0201); the power callback (ADR-0089) and the service's body (ADR-0233) catch their own.
- **Why:** with `abort`, a panic in the loop - which holds the hardware lock - left every fan at its last duty, a standstill included, until the restart.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [data-model.md](data-model.md), [security-model.md](security-model.md), [rust-guidelines.md](../05-development/rust-guidelines.md), [fuzzing.md](../06-quality/fuzzing.md)

<a id="adr-0053"></a>
### ADR-0053 · Connection limits of the pipe

*service*

- **Decided:** The service takes 32 connections at most and eight per Windows account, counted by the user SID of the client's token; the last two are kept for a session with `manage` (changed in part by ADR-0264). A client over the limit is disconnected. A connection that has not greeted within 5 s is closed. The limits are constants in the code, not settings.
- **Why:** 32 silent connections from any signed-in user locked everyone out - administrators and the window included - until the service restarted. A setting would be one more way round the limit.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [security-model.md](security-model.md)

<a id="adr-0054"></a>
### ADR-0054 · Evidence rule: the documents say only what the code backs

*process*

- **Decided:** In `docs/02-architecture/` (without the ADRs), `03-hardware/`, `05-development/`, `06-quality/`, `07-operations/` and the user guide, a statement of what the system does names its citation - path and symbol, ideally a test. What is not built begins with **Planned:**; what is not checked on hardware says so. Code and the documents citing it change in one commit. `scripts/check-docs.ps1` checks that cited paths exist.
- **Why:** plans written as facts read as facts: an agent that reads "the client checks the server" builds no such check, and a false security statement is worse than none.
- **Described in:** [README.md](README.md), [overview.md](overview.md), [intel-documents.md](../03-hardware/intel-documents.md), [nvidia-highest-temperature.md](../03-hardware/nvidia-highest-temperature.md), [page-layout.md](../04-design/page-layout.md), [review-checklist.md](../06-quality/review-checklist.md)

<a id="adr-0055"></a>
### ADR-0055 · Hard disks without a health query until the sleep check

*hardware*

- **Replaced by** ADR-0166: a hard disk is read only while Windows reports it running; a drive not reported as non-spinning counts as a hard disk, and one whose power state is unknown is not read (`asleep_protected`).

<a id="adr-0056"></a>
### ADR-0056 · The history is thinned out, not kept without limit

*service*

- **Decided:** Each series keeps every reading for at most an hour, within 16 MB for all series together (`MEMORY_BUDGET` in `crates/hwcockpitd/src/history.rs`), and before that, back to `history_minutes`, one triple per minute - mean, lowest, highest, or a gap. Both tiers stay below 25 MB in every valid configuration; the window draws the minutes as a band.
- **Why:** a valid configuration - a day at a 100 ms tick over 512 series - needed about 1.8 GB, against 50 MB for the whole service (NF-004). Each minute's extremes keep a short peak visible.
- **Described in:** [functional.md](../01-requirements/functional.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0057"></a>
### ADR-0057 · A line with a code survives the log level

*service*

- **Decided:** The ring buffer behind `log.tail` keeps lines from the configured level up (default `warn`), but a line with a `code` always, at its own level (`on_event` in `crates/hwcockpitd/src/logbuffer.rs`). So the window's event list gets every named occasion, `emergency_off` included, and can pair a beginning with its end. Which codes exist the code says (changed in part by ADR-0063).
- **Why:** half the codes lie below `warn`, so by default no emergency ever ended in the window. Raising `emergency_off` to a warning would make the level, and the line's colour, a lie.
- **Described in:** [ipc.md](ipc.md)

<a id="adr-0058"></a>
### ADR-0058 · A boot is recognised by Windows' boot counter

*service*

- **Decided:** A saved original state belongs to the boot that Windows' counter `BootId` (under `Session Manager\Memory Management\PrefetchParameters`) names, kept in `state\restore.json` (`BootIdentity` in `crates/hwcockpit-platform/src/lib.rs`); wall clock less uptime remains only the fallback where a counter is missing. A file from another boot is set aside as `restore.json.stale-<seconds>`, never deleted.
- **Why:** a computed identifier splits one boot in two when the clock jumps, and the next start took its own saved original for a foreign one, losing the board's automatic control until a cold start.
- **Described in:** [data-model.md](data-model.md), [security-model.md](security-model.md), [installer.md](../07-operations/installer.md)

<a id="adr-0059"></a>
### ADR-0059 · What the emergency rule does when its source fails

*service*

- **Decided:** `system.status` reports the rule's state at all times: `unarmed`, `armed`, `active` or `source_lost`. The source counts as lost only when every source of the rule is silent or not credible (ADR-0081). The alarm comes at once; after 30 s of silence every driven output goes back to its firmware - to 100 % where it has none - and is taken over again after 30 s of readings. Graphics cards and drives have rules of their own (ADR-0253).
- **Why:** a missing value is no value above the threshold, so a silent source left the only safeguard disarmed with nobody told.
- **Instead of:** everything to 100 % - unbearable for long, so the program gets switched off.
- **Described in:** [ipc.md](ipc.md), [security-model.md](security-model.md)

<a id="adr-0060"></a>
### ADR-0060 · Acquisition apart from control

*service*

- **Decided:** Each source that only reads (`SensorSource`) runs on a sampler thread of its own; the control loop copies the snapshots, and a value three intervals old is stale and leads into the error behaviour (ADR-0025). The hardware lock guards only writes and LPC sequences; there is no asynchronous runtime. The engine counts seconds, not passes, and the loop ticks on a high-resolution waitable timer one step above normal priority. Changed in part by ADR-0068, ADR-0140 and ADR-0141 (the rule's source read apart, and raised); the proposed ADR-0259 would raise the watchdog.
- **Why:** one hanging read - a hard disk spinning up - held the lock that the loop and both hand-backs need, and a timeout cancels no blocked `DeviceIoControl`.
- **Instead of:** tokio with timeouts.
- **Described in:** [components.md](components.md), [overview.md](overview.md), [security-model.md](security-model.md), [rust-guidelines.md](../05-development/rust-guidelines.md)

<a id="adr-0061"></a>
### ADR-0061 · Harden the pipe against exhaustion

*service*

- **Decided:** The named pipe stays (ADR-0006) and is hardened, most lasting damage first: a failed accept is retried at growing intervals and reported once (`ipc_unreachable`); a quota per account, with spare instances so a refusal can be given (ADR-0053); deadlines - 5 s to greet, a minute without a request; a write a client does not take within 5 s ends the connection.
- **Why:** one ordinary account could hold every instance until the service restarted. Recovery comes first because it alone makes such a success temporary.
- **Instead of:** RPC over `ncalrpc` - it would lose the plain JSON-RPC clients that F-044 and F-025 need.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [components.md](components.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [fuzzing.md](../06-quality/fuzzing.md)

<a id="adr-0062"></a>
### ADR-0062 · An unreadable configuration is sealed, not overwritten

*service*

- **Decided:** A `config.json` that cannot be read stays untouched: the service runs on the defaults, regulates nothing and refuses every write with `config_sealed`, which `system.status` reports; a sealed `Settings` has no way to amend, so no caller can forget. Only a whole file ends the seal - `config.reload` of a repaired file or `config.restore_backup` (ADR-0069) - with the right `manage`.
- **Why:** the first pass saved the drives' places and so wrote the defaults over the user's file; a promise kept by a comment was broken two files away.
- **Instead of:** setting the file aside and running on defaults as though they were a configuration.
- **Described in:** [data-model.md](data-model.md), [ipc.md](ipc.md), [release-process.md](../07-operations/release-process.md)

<a id="adr-0063"></a>
### ADR-0063 · Events and notices: one list, in the code

*service*

- **Decided:** A line with a `code` is an **event** when it also carries the target `eventlog`: it goes with a fixed, never reused number into the Windows event log, and the events are the variants of `Event` in `crates/hwcockpitd/src/eventlog.rs`, written only through `report!`. A code alone makes a **notice**, seen only in the window - `controls_released`, `controls_resumed`.
- **Why:** three hand-kept lists disagreed, and a coded line missing from the table vanished silently; with a type, a code without a number cannot be written. The event log stays a list of what an administrator must know.
- **Described in:** [ipc.md](ipc.md)

<a id="adr-0064"></a>
### ADR-0064 · Replacing a kernel module needs no switch

*hardware*

- **Decided:** A module file beside the program (`modules/<name>.bin`) still replaces the embedded one without a further condition, and the loaded bytes' SHA-256 is reported. The PawnIO driver refuses a module whose signature fails (test `the_driver_refuses_a_module_whose_prefix_was_changed` in `crates/hwcockpit-hw/src/pawnio.rs`), so only another signed module can take its place, and the licence page no longer counts this as LGPL replaceability (changes ADR-0010 in part).
- **Why:** the exposure - an elevated `--diagnose` run from a folder its user can write to - is closed by the driver itself; a switch would harden nothing.
- **Instead of:** an allowlist of hashes, which would end replaceability outright.
- **Described in:** [security-model.md](security-model.md)

<a id="adr-0065"></a>
### ADR-0065 · When another process writes the same output

*service*

- **Decided:** Before each write the service compares the output's registers with its own last write, under the held bus lock. If another process wrote, the output goes back to its firmware at once and stays there - frame `foreign`, event `foreign_write` - until `controls.reclaim`; the emergency rule no longer covers it (ADR-0028), and the window says so.
- **Why:** every cycle of fighting makes the saved original worth less - `restore()` would end by writing back bytes the other program no longer expects. The output belongs to whoever was there first.
- **Instead of:** taking it back after a quiet spell - against a permanent second writer, a switch every thirty seconds.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [components.md](components.md), [ipc.md](ipc.md), [overview.md](overview.md), [security-model.md](security-model.md), [gpu-nvidia.md](../03-hardware/gpu-nvidia.md), [usb-devices.md](../03-hardware/usb-devices.md)

<a id="adr-0066"></a>
### ADR-0066 · A header not ruled out as a pump is not calibrated

*service*

- **Decided:** Calibration, which drives an output down until it stops, runs only where the saved answer `pump_ruled_out: true` says no pump hangs on the header; otherwise `calibration.start` refuses with `pump_not_ruled_out`. Setting it takes `manage` (ADR-0225). A curve point at 0 % stays possible, and no pump header is pre-assigned from board tables.
- **Why:** calibration is the one path on which a pump stops without anyone wanting it; a curve point at 0 % is a value someone entered. A pre-assigned role looks measured, and a wrong one protects the wrong header.
- **Described in:** [data-model.md](data-model.md), [ipc.md](ipc.md), [first-run-setup.md](../04-design/first-run-setup.md)

<a id="adr-0067"></a>
### ADR-0067 · After a wake the chip is asked again

*service*

- **Decided:** After a wake nothing is written until each output taken over is compared with its saved bytes and with the service's last write; where the registers hold neither, the firmware has set them anew, and they become the saved original (event `state_recaptured`). The hardware is asked, not Windows, so every kind of wake is treated alike; a foreign write during sleep looks the same, and that is accepted.
- **Why:** measured on a notebook with Modern Standby, `BootId` and the uptime carry on across hibernation while POST resets the Super I/O registers; the old bytes would set a state nobody chose.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [security-model.md](security-model.md), [first-write-enable.md](../03-hardware/first-write-enable.md), [usb-devices.md](../03-hardware/usb-devices.md)

<a id="adr-0068"></a>
### ADR-0068 · What `diagnostics.report` may touch in the running service

*service*

- **Decided:** The report requested over the pipe reads the hardware afresh, not from the samplers' snapshot (the memory modules' SMBus scan excepted, ADR-0160), and only one is built at a time; a second asker gets `busy`. This corrects ADR-0060's note that the report would read from the snapshot.
- **Why:** the report exists to show what the hardware says - registers, which no snapshot holds - and one filtered through the interpretation it checks could never reveal a wrong register map.
- **Described in:** [ipc.md](ipc.md)

<a id="adr-0069"></a>
### ADR-0069 · Who puts the backup back

*service*

- **Decided:** `config.backups` lists the saved configurations (time, revision, curves and profiles) and `config.restore_backup` puts the chosen one in place of `config.json`, both with the right `manage`. The file that was there is set aside as `config.json.broken-<seconds>`, not overwritten; an unreadable copy is listed and refused. This is the way out of the seal of ADR-0062.
- **Why:** otherwise it meant entering a folder only administrators may open and copying a file named in Unix seconds. Which version to keep is the user's choice, not the service's guess.
- **Described in:** [functional.md](../01-requirements/functional.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [hardware-and-command-palette.md](../04-design/hardware-and-command-palette.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0070"></a>
### ADR-0070 · How a new hardware class gets into the service

*process*

- **Decided:** The service is cut by responsibility: `ipc/` into transport, session, rights, board and a handler module per subject; the control loop into `control/`; opening devices and building backends into `startup.rs`; `main.rs` keeps the life cycle. A trait for hardware classes waited for two classes of one kind and came with AMD graphics (ADR-0178).
- **Why:** a new class touched ten places the compiler did not tie together, and `ipc.rs` had over 3,000 lines; a trait drawn from six classes, four of them exceptions, would have been a guess.
- **Described in:** [components.md](components.md), [ipc.md](ipc.md), [gpu-amd.md](../03-hardware/gpu-amd.md)

<a id="adr-0071"></a>
### ADR-0071 · How the large components are cut up

*process*

- **Decided:** The window's recurring pieces - card, key figure, labelled row, sparkline, gauge bar - are shared components (`crates/hwcockpit-ui/src/components/`, `crates/hwcockpit-ui/src/charts/`); pages compose them, are cut along their own sections, and keep what they reckon in a tested module apart from what they draw. The pieces came first, then the pages, then the logic. A page has no line limit.
- **Why:** seven pages held 45 % of the window's code, each with its own drifted copy of the same pieces (a unit at 11 px on one page, 12 px on the next). Cutting first would have spread the copies over more files, and a line limit would have rewarded exactly that.
- **Described in:** [design-system.md](../04-design/design-system.md), [test-strategy.md](../06-quality/test-strategy.md)

<a id="adr-0072"></a>
### ADR-0072 · Named type sizes for the window

*window*

- **Decided:** Type sizes are named constants in `size` of `crates/hwcockpit-ui/src/look.rs`, named by role, not a scale. This entry named the four that carry most places - `CAPS` 10.5 pt, `SMALL` 11, `NOTE` 11.5, `TEXT` 12 - without moving a value; names for the recurring rest followed (changed in part by ADR-0119). Whether the sizes become a scale stays open.
- **Why:** 323 places wrote 20 sizes, six within 2.5 px, and four values carried 80 %. Shared pieces found no callers because every switch became a negotiation over half a pixel. Names moved nothing on screen; a scale would have moved every page.
- **Instead of:** the mockups' scale, whose names would have meant other values.
- **Described in:** [design-system.md](../04-design/design-system.md), [conventions.md](../05-development/conventions.md), [accessibility.md](../06-quality/accessibility.md), [ui-tests.md](../06-quality/ui-tests.md)

<a id="adr-0074"></a>
### ADR-0074 · Shared button shapes

*window*

- **Decided:** Buttons take their look from shared shapes: the dialogs' action (`action` in `crates/hwcockpit-ui/src/dialogs/shell.rs`) and the small button of a part (`crates/hwcockpit-ui/src/components/minor.rs`); the bar button (`bar_button.rs`) joined later. What every user of a shape draws alike belongs to the shape; what they differ in, such as wrapping a label, stays with the caller. A button that differs on purpose keeps its own shape and says why.
- **Why:** 100 buttons in 33 files had no shared shape, and the curve editor could not be cut without copying its button rule six times. Sharing moved no value: a shape weighs exactly what it replaces.
- **Instead of:** one button component taking a kind and a behaviour - a second way of making a button.
- **Described in:** [design-system.md](../04-design/design-system.md)

<a id="adr-0075"></a>
### ADR-0075 · What the event list says when the emergency moves nothing

*window*

- **Decided:** The event list words an emergency by how many outputs the rule had to move (the event's `controls`): with none, the threshold was exceeded and the fans stayed with the BIOS; with some, every regulated output ran at full. Consecutive entries with the same code, level and sentence - for alarms, also the same output - fold into one with their count, last time and summed duration (`fold` in `crates/hwcockpit-ui/src/events.rs`). The log file folds nothing.
- **Why:** on a notebook (Core Ultra 7 155H) without a regulated output the list said "the emergency rule took hold" 22 times in 47 minutes - an intervention that never happened, repeated until nothing else was visible.
- **Described in:** [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0076"></a>
### ADR-0076 · The hold time of the emergency rule

*service*

- **Decided:** The processor's emergency rule takes hold only after its entry threshold has been held for 10 s (`HOLD_S` in `crates/hwcockpitd/src/emergency.rs`), counted in seconds of valid readings (ADR-0258). The hold can be set from 0 to 60 s in the configuration's section `safety`, with the right `manage` (changed in part by ADR-0142).
- **Why:** at 3 s a Core Ultra 7 155H (entry 92 °C, exit 82 °C) took hold 22 times in 47 minutes: a notebook package crosses the 10 K band in seconds. Ten seconds above the throttling point speak of the cooling, not of a boost spike; meanwhile the chip throttles itself - performance lost, not safety.
- **Instead of:** a lower exit threshold, which moves a safety value.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [security-model.md](security-model.md)

<a id="adr-0077"></a>
### ADR-0077 · The window's tokens are the source, the mockups are the draft

*window*

- **Decided:** The values that apply to the window - colours, type sizes, spacing, radii, motion, layers - are the tokens in `crates/hwcockpit-ui/src/look.rs`. `docs/04-design/design-system.md` describes what is built and why; `docs/04-design/mockups/` is a drafting space that binds nothing and is neither updated nor deleted.
- **Why:** the window and the mockups' `tokens.css` disagreed in names and values, and the design document disagreed with itself about which was binding, so every question about a value had two answers. A source has to be one. Whether the window's values are good is not claimed.
- **Instead of:** pulling the window onto the mockups' values - the largest visible change.
- **Described in:** [04-design/README.md](../04-design/README.md), [design-system.md](../04-design/design-system.md), [mockups/README.md](../04-design/mockups/README.md), [conventions.md](../05-development/conventions.md)

<a id="adr-0078"></a>
### ADR-0078 · What happens when the handback to the firmware fails

*service*

- **Decided:** An output the firmware does not demonstrably have back stays driven at 100 %, and the handback is retried every pass (`hand_back` in `crates/hwcockpitd/src/control.rs`). Where nobody retries - the clean stop, `--restore-only` - it is left at full and `state\restore.json` keeps its original. The bus lock is never bypassed for it (ADR-0083); while another process holds the bus, the write at full waits too and the output keeps its last duty (ADR-0220).
- **Why:** a failed handback was logged once and never retried: a case fan held at 0 % by its curve, its sensor failed and the bus busy, would stay stopped with no reading - and the emergency rule reads that sensor. Without a temperature, full speed is the one safe value.
- **Instead of:** keeping the last duty - quiet, but possibly a fan that stands.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [components.md](components.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [first-control.md](../03-hardware/first-control.md), [first-write-enable.md](../03-hardware/first-write-enable.md), [support.md](../07-operations/support.md)

<a id="adr-0079"></a>
### ADR-0079 · The lower limit of a pump at a fixed duty

*service*

- **Decided:** A fixed duty for an output with the role pump is at least its `params.minimum`, or 60 % (`PUMP_FLOOR`) where none is entered. The check refuses a file below that (`pump_floor` in `crates/hwcockpit-config/src/validate.rs`); the planner raises an unchecked file to the floor (`parameters` in `crates/hwcockpit-engine/src/plan.rs`).
- **Why:** a pump never stops (ADR-0019), yet a fixed duty had no floor and a typed 0 % reached the chip. One rule now covers curve and fixed value, with the 60 % the setup already used; no measurement supports another figure. At run time nobody reads a refusal, so the engine corrects.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [data-model.md](data-model.md), [security-model.md](security-model.md), [usb-devices.md](../03-hardware/usb-devices.md)

<a id="adr-0080"></a>
### ADR-0080 · A mix curve with a blind input is blind

*service*

- **Decided:** A `mix` curve answers with all its inputs or not at all: if one input has no reading, the mix has none, the output's reason becomes `blind`, and after its grace period its error behaviour takes over (ADR-0025; `mix` in `crates/hwcockpit-engine/src/curve.rs`). Every input is still evaluated, so its own state moves on.
- **Why:** the mix used to drop a failed input silently: the fan followed the rest, the error behaviour was never reached, and in a difference the second input became the minuend. Custom sensors already answered all or nothing. Accepted: a brief graphics driver restart may hand the fan to its error behaviour.
- **Described in:** [data-model.md](data-model.md), [rust-guidelines.md](../05-development/rust-guidelines.md)

<a id="adr-0081"></a>
### ADR-0081 · When the source of the emergency rule counts as failed

*service*

- **Decided:** Besides going stale, the emergency rule's source counts as lost when it reads outside 5-130 °C, or stays exactly the same for ten minutes while the processor's total load swings by at least 20 percentage points (`SourceScreen` in `crates/hwcockpit-engine/src/plausibility.rs`). The rule then reports `source_lost`, and curves on that temperature go to their error behaviour.
- **Why:** a raw 0 read as a valid 0 °C, or a frozen value, left the rule showing "armed" while it could never take hold. The load condition is needed because Intel reports whole degrees and an idle machine can truly hold 45 °C for ten minutes.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [ipc.md](ipc.md), [security-model.md](security-model.md)

<a id="adr-0082"></a>
### ADR-0082 · Takeover only with a watchdog and a standby notification

*service*

- **Decided:** If the watchdog thread or the standby notification cannot be started, the service takes over no output: the fans stay with their firmware, readings continue, and `system.info` and the event `unguarded` name the reason (`guarded` in `crates/hwcockpitd/src/main.rs`, `start_guarded` in `crates/hwcockpitd/src/watchdog.rs`).
- **Why:** these two restore the safe state - the watchdog ends a hung loop so the restart hands back, the notification hands back before sleep. Control without them can leave a fan stuck; the same reasoning keeps the service from taking over without the emergency rule's source (ADR-0020).
- **Instead of:** taking over anyway with a warning in the log.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0083"></a>
### ADR-0083 · A bus mutex held permanently

*hardware*

- **Decided:** HardwareCockpit never bypasses the shared bus mutexes (`Global\Access_ISABUS.HTP.Method`, `Global\Access_PCI` and the others in `crates/hwcockpit-hw/src/motherboard/bus_lock.rs`). A lock not had within its path's deadline is the state "bus busy" (`HwError::BusBusy`, `busy` in `system.status`): reported, nothing newly taken over, outputs already taken over as ADR-0078 says. The clean stop and `--restore-only` wait up to 3 s (`BusLock::acquire_until`).
- **Why:** index and data port are a stateful pair; an access in the middle of another process's hits the wrong registers on both sides. Against a process that holds the lock, reporting and staying safe is all the convention allows (who may hold it: ADR-0220).
- **Instead of:** bypassing the lock after a deadline.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [first-write-enable.md](../03-hardware/first-write-enable.md)

<a id="adr-0084"></a>
### ADR-0084 · The audit is kept in a file of its own, protected

*service*

- **Decided:** Who called which changing method, with the account's name, goes to an audit of its own, `audit\hwcockpitd-audit.<date>.log` under `%ProgramData%\HardwareCockpit`, readable by SYSTEM and administrators only. The service log in `logs\` stays readable by every user and names no account; a diagnostic report leaves the audit out.
- **Why:** the window hid these lines from readers without `operate`, yet they stood in a file every account could open, so on a shared machine anybody could see who changed the curves. The ordinary log must stay attachable to any user's bug report.
- **Instead of:** making all of `logs\` administrators-only.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [data-model.md](data-model.md), [security-concept.md](../06-quality/security-concept.md), [support.md](../07-operations/support.md)

<a id="adr-0085"></a>
### ADR-0085 · A program error in a request closes only the connection

*service*

- **Decided:** A panic while the service answers a request is caught (`contained` in `crates/hwcockpitd/src/panic.rs`): the connection closes, the event `request_panicked` is logged, the service is not marked faulty and regulation carries on. A panic in the watchdog or a calibration still hands back and ends the service with code 3 (ADR-0052).
- **Why:** every interactive user holds `read`, so a request that trips a bug could otherwise stop regulation for everyone. The pipe's threads never hold the hardware lock, so no fan is left half-written. Cost: a lock the panic poisons stays poisoned - a poisoned settings lock stops saving until the restart.
- **Described in:** [security-model.md](security-model.md)

<a id="adr-0086"></a>
### ADR-0086 · Protocol compatibility from 1.0, crates stay internal

*service*

- **Decided:** No workspace crate is published (`publish = false`); programs talk to HardwareCockpit through the wire protocol alone, described in `crates/hwcockpit-ipc/openrpc.json` (ADR-0232). Before 1.0 the protocol version in the greeting must match exactly; from 1.0 new methods, fields and variants must not break an older client. Clients skip unknown fields, read unknown enumeration values as `unknown` and keep unknown error codes as numbers; an unknown right grants nothing. Open: how `config.get` serves an older client without losing fields on save.
- **Why:** the wire is the one contract worth keeping stable; semver on Rust types would freeze internal structure for nobody.
- **Instead of:** offering `hwcockpit-ipc` as a library.
- **Described in:** [ipc.md](ipc.md)

<a id="adr-0087"></a>
### ADR-0087 · What hard rule 2 counts as "only reading"

*hardware*

- **Decided:** Reading is any access that only selects what is read next and leaves no state that changes the chip's behaviour: the configuration mode's entry and exit, the logical device's choice, the index, bank and address registers. Writing - fan mode, duty, thresholds, device activation, base addresses - stays forbidden on unknown chips; a chip known only by its family mask is read like its relative and never written. The AMD SMU's version, table-address and table-copy commands count as reading (changed in part by ADR-0183).
- **Why:** a Super I/O chip cannot be read without writing its select registers, as the template does (`LibreHardwareMonitorLib/Hardware/Motherboard/Lpc/LpcPort.cs`). That a select register might act on an unknown chip is accepted; the alternative reads nothing.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [security-model.md](security-model.md), [asus-embedded-controller.md](../03-hardware/asus-embedded-controller.md), [nvidia-highest-temperature.md](../03-hardware/nvidia-highest-temperature.md), [super-io.md](../03-hardware/super-io.md), [usb-devices.md](../03-hardware/usb-devices.md)

<a id="adr-0088"></a>
### ADR-0088 · Overflow checks in release builds

*service*

- **Decided:** The release profile sets `overflow-checks = true` for `hwcockpit-engine`, `hwcockpit-hw` and `hwcockpitd`, since extended on the same grounds to `hwcockpit-platform`, `hwcockpit-ipc` and `hwcockpit-config` (`Cargo.toml`); intended wrapping is written `wrapping_*`. The window's and the command line's own crates keep the default - they have no safe state to fall into.
- **Why:** a wrapped integer in regulation or decoding is an arbitrary duty or reading, while a panic ends in a handback and a restart (ADR-0052). Measured cost per one-second cycle: a regulation pass over eight outputs 0.96 → 1.30 µs, decoding an NCT6779D 0.95 → 0.99 µs.
- **Described in:** [rust-guidelines.md](../05-development/rust-guidelines.md)

<a id="adr-0089"></a>
### ADR-0089 · A panic in the power callback is caught, and the handback happens before sleep

*service*

- **Decided:** A panic on the way to sleep is caught twice: `on_power_change` in `crates/hwcockpit-platform/src/power.rs` lets no handler's panic reach the power manager, and the service's handler (`handed_back_if_it_panics` in `crates/hwcockpitd/src/machine.rs`) calls `on_panic` with the lock now free, so the outputs go back before sleep; the service then ends with code 3. A panic in the service's body outside the loop is ADR-0233's (changed in part).
- **Why:** the power callback is the one callback that drives hardware itself - it hands back on suspend because the loop may get no further pass. Left to abort, a bug there would keep fans taken over through sleep.
- **Described in:** [security-model.md](security-model.md)

<a id="adr-0091"></a>
### ADR-0091 · The core groups sit in the processor card

*window*

- **Decided:** The processor's four core groups stand inside the processor card, and how many stand abreast follows from the width: a group's least width comes from its core count and the band's lane width (`band_width` in `crates/hwcockpit-ui/src/pages/processor/band.rs`, `fold_of` in `crates/hwcockpit-ui/src/processor.rs`), with no layout switch. The rows/bars switch stays. Their place in a half-width column is replaced by ADR-0092 (changed in part).
- **Why:** the card's state column only repeated temperature and load from the readings above and stood mostly empty. A layout switch would offer a position that is never the better one; the width already knows the answer.
- **Described in:** [page-layout.md](../04-design/page-layout.md)

<a id="adr-0092"></a>
### ADR-0092 · What is looked up sits at the foot of the processor card

*window*

- **Decided:** The processor card has no second column. The core groups span its width, one, two or four abreast and never three - the card counts its columns itself (`columns_of` in `crates/hwcockpit-ui/src/processor.rs`) - and the details rarely looked for (emergency rule, throttling point, TjMax, TCC offset, voltage, sensor, driver module) stand in a sunken footer after the hour (`crates/hwcockpit-ui/src/pages/processor/facts.rs`).
- **Why:** beside the groups, the details' column was as tall as theirs and mostly empty; as a footer the card is about half as tall, and what is looked up follows what is watched. Three abreast would leave the fourth group alone below.
- **Described in:** [page-layout.md](../04-design/page-layout.md)

<a id="adr-0093"></a>
### ADR-0093 · Who picks the lines of the history

*window*

- **Decided:** The person picks the at most four sensors each history chart on the overview draws, per kind, stored as `chart_lines` in `ui.json`. A newly picked sensor's hour is fetched from the service (`history(ids)`); a fifth pick drops the oldest; a sensor keeps its colour slot until taken off; an identifier that no longer exists is dropped and filled from the service's order.
- **Why:** the first four in the service's order showed the package and three cores and nothing else - not the history of any sensor F-052 asks for. A line starting mid-chart would claim a silence (ADR-0026). Four stays: a fifth colour fails the palette check under colour vision deficiency.
- **Described in:** [data-model.md](data-model.md), [design-system.md](../04-design/design-system.md), [ui-tests.md](../06-quality/ui-tests.md)

<a id="adr-0094"></a>
### ADR-0094 · The log viewer as its own page

*window*

- **Decided:** The service's log lines are a page of their own, System → "Protokoll" ("Log"), apart from the events. The picked line stands whole beside the list; search and target filter act on the at most 500 lines loaded, which the page says; "Folgen" ("Follow"), off by default, asks every two seconds only while the page is shown and the switch on; the recording level is set there. No folder is opened. The same list also opens in a strip at the window's foot (changed in part by ADR-0126).
- **Why:** as a tab of the events page the log was overlooked; whoever looks for logs looks under System. Lines are compared, so the whole line stands beside the list instead of unfolding in it.
- **Described in:** [information-architecture.md](../04-design/information-architecture.md), [test-strategy.md](../06-quality/test-strategy.md)

<a id="adr-0095"></a>
### ADR-0095 · The info page

*window*

- **Decided:** A page System → "Info", not a dialog, carries the versions of window, service and protocol side by side (the command line's too, ADR-0128); the build as `git describe --always --dirty` at build time, "unbekannt" ("unknown") without a checkout, never a date; the PawnIO driver and each module with its checksum; every item of `THIRD-PARTY-NOTICES`, its text in the installation; the files' paths as copyable text. No network, no button that opens a folder - changed in part by ADR-0297, which makes the documentation's address a link. Layout: ADR-0131.
- **Why:** the obligations of MPL-2.0 and LGPL-2.1 are met in the program, not only in the repository, and a bug report needs a build to name. A time stamp from `build.rs` would show the first build for ever.
- **Described in:** [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0096"></a>
### ADR-0096 · Who owns `hwcockpit.exe` in the target folder

*process*

- **Decided:** The path `target\<profile>\hwcockpit.exe` belongs to Cargo alone. The installed command line is `hwcockpit-cli.exe`, renamed from Cargo's `hwcockpit.exe` when the installer is built (`scripts/build-installer.ps1`), and the window looks for that name beside itself; service and window install as `hwcockpit-service.exe` and `hwcockpit-ui.exe` (ADR-0130).
- **Why:** the window's packaging step copied a stored command line over Cargo's fresh build, so tests starting `CARGO_BIN_EXE_hwcockpit` ran a weeks-old program and failed only in workspace runs. Renaming the installed program removes the collision at its root.
- **Instead of:** renaming only the build output, or a test that builds its own program.
- **Described in:** [build.md](../05-development/build.md), [installer.md](../07-operations/installer.md)

<a id="adr-0097"></a>
### ADR-0097 · The info page gets tabs

*window*

- **Replaced by** ADR-0131: the info page is a grid of cards with everything visible and no tabs.

<a id="adr-0098"></a>
### ADR-0098 · The side bar can be folded by hand

*window*

- **Decided:** The side bar (216 px, folded to its 56 px of icons) can be folded by a button at its foot, and the choice is kept (`sidebar_folded` in `ui.json`). In a window narrower than 1180 px the width has the last word: the bar is folded whatever was chosen, the button is not drawn, and the choice returns with the room (`narrow` in `crates/hwcockpit-ui/src/shell/sidebar.rs`).
- **Why:** an open bar in a narrow or zoomed window - 380 units wide at 200 % - would take more than half of it. Below 1180 px the button could only offer the state already in force, a promise without effect.
- **Instead of:** the choice winning, or an overlay bar with a focus trap of its own.
- **Described in:** [data-model.md](data-model.md), [hardware-and-command-palette.md](../04-design/hardware-and-command-palette.md)

<a id="adr-0099"></a>
### ADR-0099 · When an icon may stand without its word

*window*

- **Decided:** An icon may leave its word undrawn; the word is never missing. All three hold: the word is the icon's tip for the pointer over its whole square; it is the control's name for a screen reader, the icon staying hidden (`hidden` in `crates/hwcockpit-ui/src/shell/access.rs`); the reason stands at the call site. Only for small closed sets with customary shapes - theme switch, window buttons, the side bar's fold - never for a curve, a sensor or a profile.
- **Why:** an absolute "never" had been broken twice unnoticed; a condition tells the next control what it must bring. The theme switch shrank from 171 to 121 px in a header that already wrapped.
- **Instead of:** "never" with a growing list of exceptions.
- **Described in:** [design-system.md](../04-design/design-system.md)

<a id="adr-0100"></a>
### ADR-0100 · How the proof writes without opening the gate

*hardware*

- **Decided:** The proof run that writes to a register family before it is enabled is a `#[test]` in the test module of `crates/hwcockpit-hw/src/motherboard/superio.rs`, behind the feature `hw-tests`, reaching the private monitor directly; the library gets no second path to the write registers. It does nothing unless `HWCOCKPIT_HW_TEST_OUTPUT` names an output, with no default, and hands back in a guard, so a failed assertion still restores. After enablement it stays as the restore's round trip.
- **Why:** the gate refuses writes until the proof, and the proof is a write. A feature-gated library function would be in every build with all features, which `cargo lint` uses; a test item is in no build but the test's.
- **Instead of:** a feature-gated write function, or a fourth verification level.
- **Described in:** [security-model.md](security-model.md), [first-write-enable.md](../03-hardware/first-write-enable.md), [rust-guidelines.md](../05-development/rust-guidelines.md)

<a id="adr-0101"></a>
### ADR-0101 · How the bus locks are created and held

*hardware*

- **Decided:** Each shared bus lock is created once per process and held, not made and closed per access; it is created with an explicit access list; where creating is refused, an existing lock is opened with `SYNCHRONIZE | MUTEX_MODIFY_STATE`; and "another process has the bus" is told apart from "the bus cannot be used". The list itself grants SYSTEM and the administrators only (changed in part by ADR-0220).
- **Why:** measured on the test machine (ASUS P8Z77-I DELUXE): the object existed only during accesses, so whoever created it next set its list, and lists denying even waiting failed 3 of 60 reads while HardwareCockpit's own service ran, none without it. Full control for everyone, as the template grants (`LibreHardwareMonitorLib/Hardware/Mutexes.cs`), would let anyone rewrite the list.
- **Described in:** [security-model.md](security-model.md), [asus-embedded-controller.md](../03-hardware/asus-embedded-controller.md)

<a id="adr-0102"></a>
### ADR-0102 · Ctrl+B folds the side bar

*window*

- **Decided:** Ctrl+B folds and unfolds the side bar. Below 1180 px it does nothing, by the button's own test (`choosable`), and it rests while a dialog holds the keyboard. The key is part of the button's name and tip, so a screen reader hears it: "Seitenleiste einklappen (Strg+B)" ("Fold side bar (Ctrl+B)").
- **Why:** a shortcut is worth what hands already know, and Ctrl+B is the familiar one for a side bar; "bold" cannot collide in a window without rich text. A key that silently changed a choice the narrow window does not show would answer in secret.
- **Instead of:** Ctrl+Shift+B, or F9, which many notebooks put behind Fn.
- **Described in:** [hardware-and-command-palette.md](../04-design/hardware-and-command-palette.md)

<a id="adr-0103"></a>
### ADR-0103 · The command palette knows the fold, and shows shortcuts

*window*

- **Decided:** The palette leaves out what cannot be done at all (an output this build may not write) and lists what cannot be done now, locked, with the reason beside it (`disabled` and `aside` on `Entry` in `crates/hwcockpit-ui/src/shell/palette.rs`). Below 1180 px the fold command is listed locked; its title turns with what a press would do, and both verbs are search words. An entry may show its key on the right (`shortcut`).
- **Why:** the palette is where somebody searches, and a search deserves the true answer that the command exists. A locked entry with its reason promises nothing, unlike a drawn button that does nothing.
- **Described in:** [hardware-and-command-palette.md](../04-design/hardware-and-command-palette.md)

<a id="adr-0104"></a>
### ADR-0104 · An absence names its reason, where it is

*window*

- **Decided:** The processor keeps its side bar entry when the service cannot read its temperature; the entry carries the reason where the reading would stand, and the processor page says which reason (`processor_badge` in `crates/hwcockpit-ui/src/shell/sidebar.rs`, `processor_unreadable` in `crates/hwcockpit-ui/src/pages/processor.rs`). Other devices still appear only when reported.
- **Why:** every machine has a processor, so a missing entry always means "cannot be read", and the service tells its outcomes apart (`open_processor`); the explanation stood on the very page the side bar hid. For other devices the window cannot tell "not reported" from "not there", and an entry would claim unchecked hardware.
- **Described in:** [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0105"></a>
### ADR-0105 · Alarms and their events

*service*

- **Decided:** The service raises, clears and keeps a fixed set of alarms and hands every client the same list in `system.status` (`Book` in `crates/hwcockpitd/src/alarms.rs`); no thresholds of the user's own in version 1. Each alarm has a priority (high or medium), a recommended action and a state - unacknowledged, acknowledged, cleared; a cleared one stays until acknowledged, which needs `operate`. A fan or pump counts as stopped when its tachometer reads 0 rpm for 20 s at or above its start duty (40 % uncalibrated) or after a start from standstill; a stopped pump or processor fan sends every regulated output to full (changed in part by ADR-0255). The emergency is an alarm only where the rule moves something (changed in part by ADR-0139).
- **Why:** a stalled fan or pump went unnoticed, and what the window showed vanished with it. Kept in the service, every window and the command line agree.
- **Described in:** [functional.md](../01-requirements/functional.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0106"></a>
### ADR-0106 · Windows notifications for an emergency and a lost service

*window*

- **Decided:** The window's process, running with the window closed too, sends a Windows notification once when the emergency rule takes hold and once when the service has been out of reach for more than 10 s, none when either ends; switches `notify_emergency` and `notify_service_lost` in `ui.json`, on by default. The tray icon has four states: normal, warning, emergency, no connection. Changed in part: high alarms notify too (ADR-0114), a hint comes on the first close (ADR-0116), the wording follows the machine (ADR-0138), nothing is announced where the rule moves nothing (ADR-0139), urgent ones sound and open the alarm list (ADR-0245).
- **Why:** with no window open - the normal state - nothing reached the person when the machine stopped being protected as configured.
- **Instead of:** a notification for every alarm.
- **Described in:** [functional.md](../01-requirements/functional.md), [data-model.md](data-model.md), [design-principles.md](../04-design/design-principles.md), [design-system.md](../04-design/design-system.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0107"></a>
### ADR-0107 · A message catalogue and the second language

*window*

- **Decided:** Every text a user reads is in one typed catalogue per language, in Rust: `crates/hwcockpit-ui/src/words.rs` with `de.rs` and `en.rs` for the window and the tray, one of the same shape for the command line. Until chosen under Settings, the language follows Windows' display language - German there, English elsewhere. Temperatures are carried in °C; °F is a display preference applied by one formatter. The service's notices stay language-neutral codes.
- **Why:** the compiler then refuses a language that lacks a message or misnames a parameter, as it refuses a type that no longer matches the service, and no dependency is added.
- **Instead of:** ICU MessageFormat at run time, whose placeholders nobody checks.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [data-model.md](data-model.md), [project-overview.md](project-overview.md), [information-architecture.md](../04-design/information-architecture.md), [conventions.md](../05-development/conventions.md)

<a id="adr-0108"></a>
### ADR-0108 · Ramps and output parameters on the output's card

*window*

- **Decided:** Rise, fall, offset and minimum are set on the output's card, page "Ausgänge" ("Outputs"), section "Verhalten" ("Behaviour") (`crates/hwcockpit-ui/src/pages/control/behaviour.rs`). Rise and fall show as the time from 0 to 100 % and are stored as percent per second (`step_up`, `step_down`); "Aus" ("Off") is no limit. The curve editor shows them read-only, linked to the card. The presets set a fall - 30 s for "Leise" ("Quiet"), 15 s for "Ausgewogen" ("Balanced") - and no rise limit.
- **Why:** these belong to the output (`ControlConfig`), not to the curve: one curve can drive several outputs, and a pump needs other values than a case fan on it. A slow fall makes the largest audible difference.
- **Described in:** [curve-editor.md](../04-design/curve-editor.md), [first-run-setup.md](../04-design/first-run-setup.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0109"></a>
### ADR-0109 · A warning for too little duty in the heat, outside the emergency rules' reach

*service*

- **Decided:** When a configuration is stored, the service warns, with a confirmation, about a curve whose effective duty at a critical temperature is under a minimum (the warning `curve_too_low_hot`; `check_heat` in `crates/hwcockpit-config/src/validate/heat.rs`):
  - drive: its own warning temperature, else 70 °C - 40 %;
  - graphics core: the highest temperature its driver states through Windows less 10 K (ADR-0215), else 85 °C - 50 %; NVAPI's sensor range is no limit (changed in part by ADR-0121);
  - board, case, custom sensor: 70 °C - 40 %.

  A temperature an emergency rule watches - the processor's, or a card's or drive's own - is left to that rule.
- **Why:** away from the rules a timid curve had no safety net. A device's own limit comes first; the fallbacks are cautious choices without a data sheet.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [03-hardware/README.md](../03-hardware/README.md), [gpu-nvidia.md](../03-hardware/gpu-nvidia.md), [nvidia-highest-temperature.md](../03-hardware/nvidia-highest-temperature.md), [curve-editor.md](../04-design/curve-editor.md)

<a id="adr-0110"></a>
### ADR-0110 · What the window leaves out of 1.0

*window*

- **Decided:** Not in 1.0: automatic profile switching, which comes after 1.0 in an ADR of its own (until then by hand); the density switch "Einfach / Experte" ("Simple / Expert"), dropped for good - presets, curve templates, plain words and explanations do its work; and a page "Plugins & API", which waits for external sensors and writing through the API - meanwhile the Info page's card "Verbindung zum Dienst" ("Connection to the service", ADR-0131) names the pipe, the protocol and the rights.
- **Why:** the design documents described features nothing in the code prepared, so every review counted them as gaps and pages were designed around them. Two densities would mean every page twice, tested twice.
- **Described in:** [curve-editor.md](../04-design/curve-editor.md), [design-system.md](../04-design/design-system.md), [information-architecture.md](../04-design/information-architecture.md), [mockups/README.md](../04-design/mockups/README.md), [mockups/STYLE.md](../04-design/mockups/STYLE.md)

<a id="adr-0111"></a>
### ADR-0111 · Previewing a curve against an output

*window*

- **Decided:** The curve editor offers "Vorschau gegen" ("Preview against") every output, the first follower preselected, and draws that output's minimum, start and stop, the unreachable zone and the effective line as if it followed the curve - computed in the window, marked as a preview, nothing written until the curve is applied (`shaping_against` in `crates/hwcockpit-ui/src/curves/shape.rs`). The choice is kept with the window; shared test vectors hold its computation to the engine's.
- **Why:** a new curve could be judged only once saved, assigned and in force. The preview judges it first, without writing a draft to hardware and without moving assignment off the outputs page (ADR-0037).
- **Instead of:** assigning from the editor, or the fan following the draft for a while.
- **Described in:** [curve-editor.md](../04-design/curve-editor.md), [ui-tests.md](../06-quality/ui-tests.md)

<a id="adr-0112"></a>
### ADR-0112 · A spacing scale, and names for motion and layers

*window*

- **Decided:** Spacing takes eight named steps 2 pt apart (`SPACE` in `crates/hwcockpit-ui/src/look.rs`, 2 to 16), with `GAP` (12) between cards; odd values stay literal where a drawing needs them. Motion has one duration (`DUR`, 240 ms) and named easings, none under Windows' reduced motion; layers are named in `z`. A 4/8 grid is open, to be judged page by page with pictures.
- **Why:** of 1,089 literal spacing values the eight steps covered 81 %. Naming them, as ADR-0072 did for type, made the scatter visible without moving a pixel - provable by putting the values back. A grid changes every page's density, a design decision rather than a token pass.
- **Instead of:** the 4/8 grid the design document once named.
- **Described in:** [design-system.md](../04-design/design-system.md), [conventions.md](../05-development/conventions.md)

<a id="adr-0113"></a>
### ADR-0113 · A calibrated start and stop take effect by being written

*service*

- **Decided:** The engine applies `params.start` and `params.stop` and nothing else (`parameters` in `crates/hwcockpit-engine/src/plan.rs`). A successful calibration writes its measured start and stop into them in the same change (`store` in `crates/hwcockpitd/src/calibrating.rs`), the first-run setup does so for a measured fan that has neither, and the output's card offers "Messwerte übernehmen" ("Use the measurements") where they differ.
- **Why:** the engine never read the calibration, so the stop band and the kick from standstill worked only with hand-written values. Writing them keeps one rule: what acts is what the card shows.
- **Instead of:** the engine falling back to the calibration - an implicit value that would change running machines unasked.
- **Described in:** [data-model.md](data-model.md), [ipc.md](ipc.md), [first-run-setup.md](../04-design/first-run-setup.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0114"></a>
### ADR-0114 · High-priority alarms in the tray and as notifications

*window*

- **Decided:** An unacknowledged high-priority alarm, active or cleared, puts the tray icon in its emergency state and names the alarm in the tooltip; acknowledged and still active, the warning state. Each high alarm sends one Windows notification when raised - once per alarm number, none on clearing or acknowledging; medium alarms do not notify. It shares `notify_emergency`, labelled "Bei einem Notfall oder einem dringenden Alarm" ("On an emergency or an urgent alarm"). The emergency counts only where the rule moves something (changed in part by ADR-0139).
- **Why:** a stopped pump or a silenced safeguard is the same occasion as an emergency - the machine unprotected, probably nobody looking. A third switch would ask what nobody answers differently.
- **Described in:** [functional.md](../01-requirements/functional.md), [data-model.md](data-model.md), [security-model.md](security-model.md), [design-principles.md](../04-design/design-principles.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0115"></a>
### ADR-0115 · Fahrenheit in the curve editor

*window*

- **Decided:** Where °F is chosen, the curve editor shows and takes every temperature in °F - points, fields, grid (68 to 203 °F, a line every 10 °F), arrow keys (1 °F, 5 with Shift), sentences - converting at its edge (`to_field`, `from_shown` in `crates/hwcockpit-ui/src/words/locale.rs`). Storage stays °C, unrounded: 130 °F is stored as 54.44… °C and reads back as 130 °F; differences convert by 9/5 without the offset. Engine, service, command line and file are unchanged.
- **Why:** °F is a display preference (ADR-0107), and the page whose numbers decide the fans was the one page ignoring it.
- **Instead of:** a unit in the configuration - shared by everyone on the machine, and display carried in the file.
- **Described in:** [functional.md](../01-requirements/functional.md), [data-model.md](data-model.md), [curve-editor.md](../04-design/curve-editor.md), [conventions.md](../05-development/conventions.md)

<a id="adr-0116"></a>
### ADR-0116 · A hint on the first close

*window*

- **Decided:** The first time a person closes the window, one Windows notification, "HardwareCockpit läuft weiter" ("HardwareCockpit keeps running"), says how to reopen it and how to quit. Once per user (`close_hint_shown` in `ui.json`, set once Windows accepted it); never on a start into the tray, `hwcockpit window hide` or "Beenden" ("Quit"); behind no switch (`App::after_close` in `crates/hwcockpit-ui/src/app.rs`, `hint_due` in `crates/hwcockpit-ui/src/tray.rs`).
- **Why:** closing hides the window while regulation goes on, so a first close looks like quitting. The hint comes after the window has gone and holds nothing up - help once, not an occasion.
- **Instead of:** a question before the window closes - the pop-up design principle 7 rules out.
- **Described in:** [design-principles.md](../04-design/design-principles.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0117"></a>
### ADR-0117 · Data quality per value

*service*

- **Decided:** A frame carries, beside its values `s`, an optional sparse field `q` saying of each `null` value whether it is `stale` - with its last value and since when - or `missing` (`Frame::q` in `crates/hwcockpit-ipc/src/protocol.rs`, filled by `frame_of` in `crates/hwcockpitd/src/ipc/board.rs`). Valid values cost nothing; older peers ignore the field. The window draws a stale value in its ink with "Stand hh:mm:ss" ("as of"), a missing one as a dash. A reason for a missing value, source class by source class, is not built yet.
- **Why:** `null` merged stale and missing although the engine treats them differently - a stale value still drives its curve until the error behaviour takes over (ADR-0025).
- **Described in:** [ipc.md](ipc.md), [asus-embedded-controller.md](../03-hardware/asus-embedded-controller.md), [design-system.md](../04-design/design-system.md), [page-layout.md](../04-design/page-layout.md), [ui-tests.md](../06-quality/ui-tests.md)

<a id="adr-0118"></a>
### ADR-0118 · AMD graphics are read through ADL, read only

*hardware*

- **Decided:** AMD cards are read through ADL - `atiadlxx.dll`, which comes with the driver, loaded dynamically and ported from LibreHardwareMonitor's `AtiAdlxx.cs` - as NVIDIA cards are through `nvapi64.dll`: temperatures, fan, power, clocks, voltage, memory. Nothing is written: no setting function is bound and the cooler is offered `writable: false`. Not yet checked on a real card.
- **Why:** the licence of AMD's newer library, ADLX, rules out a published MPL-2.0 program, hand-written bindings included: derivative works for internal use only, no use that requires a free licence. The driver's own DLL brings no vendor SDK into the tree.
- **Instead of:** ADLX for writing beside ADL for reading - the same licence. The price: ADL writes only through Overdrive5, so a current Radeon is read and not driven.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [data-model.md](data-model.md), [gpu-amd.md](../03-hardware/gpu-amd.md)

<a id="adr-0119"></a>
### ADR-0119 · Names for the rest of the type sizes

*window*

- **Decided:** Beside the four sizes of ADR-0072, six more are named, each for a role that recurs in three places or more: `size::DETAIL` 12.5, `BODY` 14 (ADR-0123), `HEAD` 14, `GLYPH` 15, `GAUGE` 17, `BIG` 26 (`size` in `crates/hwcockpit-ui/src/look.rs`). Every place of such a value takes its constant, also where its role differs. They are names, not yet a scale.
- **Why:** a recurring size typed by hand can be typed anywhere; named, the set stays countable in one place, nothing moves on screen, and a later scale is six values to change. It gives up ADR-0072's deliberate visibility of the odd sizes.
- **Instead of:** deciding a real type scale first, which moves pixels on every page.
- **Described in:** [design-system.md](../04-design/design-system.md)

<a id="adr-0120"></a>
### ADR-0120 · The held temperature in the frame

*service*

- **Decided:** The frame names, per output, the temperature its curve holds under hysteresis - the optional field `h` (`Frame::h`, `HeldTemperature` in `crates/hwcockpit-ipc/src/protocol.rs`), read out of the engine's curve state. The curve editor draws the band from the held temperature less the hysteresis to it plus the hysteresis, sets ring and dot there, and says how far the reading may still move. A combination curve is not listed. When an entry is sent was changed in part by ADR-0124.
- **Why:** the engine knows the number. A window reckoning it from the frames it has seen would be a second implementation of the engine's rule, wrong after every connect until the reading had moved far enough - the mistake of an earlier preview that drew a duty the fan did not get.
- **Described in:** [ipc.md](ipc.md), [curve-editor.md](../04-design/curve-editor.md)

<a id="adr-0121"></a>
### ADR-0121 · NVAPI's temperature range is not a limit

*hardware*

- **Decided:** The upper end of an NVIDIA sensor's range (`DefaultMaxTemp`, 127 °C on the GT 1030) is never handed on as the card's limit; it is only printed in the hardware report and the log. A card's limit is what its driver states through Windows' graphics kernel (ADR-0215, which changed this in part); where it states none, a curve on the card is held to the assumed 85 °C and its warning says `limit = "assumed"`.
- **Why:** −40 to 127 is a signed byte's range, not a statement about the card. Taken as a limit less 10 K, it let pass a curve below 50 % at 85 °C and named the device as the source. The porting source reads only the current temperature.
- **Instead of:** the vendor's management library for a limit per card - a second DLL for one vendor, made unnecessary by ADR-0215.
- **Described in:** [ipc.md](ipc.md), [03-hardware/README.md](../03-hardware/README.md), [gpu-nvidia.md](../03-hardware/gpu-nvidia.md), [nvidia-highest-temperature.md](../03-hardware/nvidia-highest-temperature.md), [curve-editor.md](../04-design/curve-editor.md)

<a id="adr-0122"></a>
### ADR-0122 · A shape for the buttons of a bar

*window*

- **Decided:** A third button shape beside the dialog's action and a part's small button (ADR-0074): the bar button, a row background in the ordinary text size, with an accented variant (`crates/hwcockpit-ui/src/components/bar_button.rs`). It draws undo and redo - one piece, alike in both bars of the curve editor, reading the editor's stack - and discard and apply over open changes. The reload after a failed load is a plain bar button, the one in the notice of a change made elsewhere a plain link. The profile switch keeps its own shape.
- **Why:** once the curve editor was cut into pieces, each bar would have drawn these buttons again; one shape leaves one place with a button of its own instead of four. A shape with a single user is no shape.
- **Described in:** [curve-editor.md](../04-design/curve-editor.md), [design-system.md](../04-design/design-system.md)

<a id="adr-0123"></a>
### ADR-0123 · The body text is 14 pt

*window*

- **Decided:** Running text is 14 pt (`size::BODY` in `crates/hwcockpit-ui/src/look.rs`), one point more than before; labels, notes and detail values keep 10.5 to 12.5. The heading of a card or a dialog (`size::HEAD`) is 14 as well and is told from the body by its weight alone.
- **Why:** 13 is small for long sentences at the usual viewing distance, and the window explains a great deal in sentences - running text is 18 to 74 % of the visible characters, depending on the page. It is one value, changed back in one line.
- **Instead of:** letting every smaller step grow with it, which makes every page less dense.
- **Described in:** [design-system.md](../04-design/design-system.md)

<a id="adr-0124"></a>
### ADR-0124 · The held temperature is sent also while it is the reading

*service*

- **Decided:** `h` lists an output in every cycle in which its curve - a graph or a linear curve with a hysteresis above nought - holds a temperature, also where that equals the sensor's reading and while the sensor has no valid reading. Outputs on a curve without hysteresis, on a fixed duty or a combination are never listed. The window draws the band for as long as the output is listed.
- **Why:** with equal entries left out, the band blinked on a sensor that reads in whole degrees - on the made-up machine it went and came back about every four seconds. Listing it always is the only way the window draws what it is told and nothing else, at about thirty bytes per such output and frame.
- **Instead of:** the window reading "not listed" as "holds its reading", or a flag in `hello` saying so - either a rule of the service the window must know by heart.
- **Described in:** [ipc.md](ipc.md), [curve-editor.md](../04-design/curve-editor.md)

<a id="adr-0125"></a>
### ADR-0125 · One bar at the top of the window

*window*

- **Replaced by** ADR-0127: after the trial this ADR called for, the window is built without decorations and its header is the title bar.

<a id="adr-0126"></a>
### ADR-0126 · The log in a strip at the foot of the window

*window*

- **Decided:** Beside the log page, a strip between the page and the status bar draws the same list again, smaller: the level, "Folgen" (follow), the lines; a line pressed opens the log page on it. The status bar's button or Ctrl+J opens and closes it; its height runs from four lines to two fifths of the window; it is not offered in a window too small, on the log page or during the setup. "Folgen" asks only while the strip is drawn.
- **Why:** to watch what the service says while changing something - a curve point, a hand-back - without leaving the page. It is one list in two sizes, not a second view to keep in step, and every closer look goes to the page.
- **Instead of:** the strip in place of the page (no room for the search and the side column); tabs with the events, which are not read beside other work.
- **Described in:** [data-model.md](data-model.md), [hardware-and-command-palette.md](../04-design/hardware-and-command-palette.md), [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0127"></a>
### ADR-0127 · The header is the title bar

*window*

- **Decided:** The window is built without decorations and its header is the title bar: icon and name at the left, the search, a free stretch, the states and the theme, and minimise, maximise or restore and close at the right end. The bar drags the window and maximises on a double click; the window answers resizing at every edge; its close button raises the same close request as Windows' did, so an unsaved draft is still asked about. The side bar's fold button stands at the side bar's foot.
- **Why:** one name and one bar, and 31 px more for every page from 1120 px of width; everything checked in the trial worked. Below 1120 px the header takes two rows and is 8 px higher than the two bars were, at widths the window does not open in.
- **Instead of:** Windows' title bar over the header, with the name written twice. The snap-layouts flyout on the maximise button is given up; it would need native hit-testing (`HTMAXBUTTON`) and an ADR of its own.
- **Described in:** [security-model.md](security-model.md), [hardware-and-command-palette.md](../04-design/hardware-and-command-palette.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0128"></a>
### ADR-0128 · Every program says which build it is

*window*

- **Decided:** The window, the service and the command line each name their build: the commit (`git describe --always --dirty`) and that commit's day, from `build/identity.rs`, which all three build scripts include. The service sends it as the optional `build` of `system.info`; the window asks the command line beside it, unelevated (`hwcockpit-cli version --plain`). The info and service pages say for each whether it is the window's build, older, newer, or not comparable (`unbekannt`, `-dirty`).
- **Why:** the version number is the same for every build, and a window ran against a service fifteen days older with only a file's date to show it. A commit's date belongs to the source - the same on every machine and rebuild - and orders builds; a build time taken in a build script goes stale (ADR-0095), and a file's date says when it was copied.
- **Described in:** [ipc.md](ipc.md), [information-architecture.md](../04-design/information-architecture.md), [build.md](../05-development/build.md)

<a id="adr-0129"></a>
### ADR-0129 · The service has a page of its own

*window*

- **Decided:** A page for the service is the first entry of the side bar's group System. It says how the service stands - from what Windows says of the installed service and whether anything answers on the pipe - with start, stop and restart, the last two after a question; the start type as a setting, the account, process, path and build; what it regulates, with the control page's own actions; the log level and event log, moved from the settings page; and what it last did. Windows is asked without elevation; changes go through the command line started elevated (ADR-0006).
- **Why:** nothing works without the service, yet its state was spread over a settings card, the status bar, the info page and Windows' own list of services.
- **Instead of:** a larger card on the settings page, where nobody looks for it; a page and the card, two places to set one thing.
- **Described in:** [ipc.md](ipc.md), [hardware-and-command-palette.md](../04-design/hardware-and-command-palette.md), [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0130"></a>
### ADR-0130 · The service is installed as `hwcockpit-service.exe`

*process*

- **Decided:** The service is installed as `hwcockpit-service.exe`, beside `hwcockpit-ui.exe` and `hwcockpit-cli.exe`. The crate and the program Cargo builds keep the name `hwcockpitd`, and the service's name in Windows stays "HardwareCockpit". `--install` copies the program that runs under the installed name and removes a `hwcockpitd.exe` an older installation left (`retire_former` in `crates/hwcockpitd/src/install.rs`).
- **Why:** a copy staged beside the window under the service's build name took the path where Cargo puts its own build, whichever was written last, and installing by that path nearly installed a service a week behind the checkout. Another installed name removes the clash at its root, as ADR-0096 did for the command line.
- **Instead of:** another name for Cargo's program - two files a word apart in one folder, one of them a snapshot.
- **Described in:** [components.md](components.md), [overview.md](overview.md), [security-model.md](security-model.md), [build.md](../05-development/build.md), [setup.md](../05-development/setup.md), [installer.md](../07-operations/installer.md)

<a id="adr-0131"></a>
### ADR-0131 · The info page as a grid, without tabs

*window*

- **Decided:** The info page shows everything at once in a grid of cards: a head band with the name, the window's version and commit, that HardwareCockpit sends nothing, a verdict on whether the programs fit together and a button that copies the page as text for a bug report; the components - the three programs' builds compared (ADR-0128), the protocol, the driver and each module with its checksum; the connection to the service and the files side by side; the licences across the width. The tabs of ADR-0097 are gone.
- **Why:** behind tabs one card of four was seen at a time, each as wide as the page with its text in a third of it; and whether the service is the window's build is a table to read at a glance, not behind a tab. The page scrolls for it.
- **Described in:** [ipc.md](ipc.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0132"></a>
### ADR-0132 · The overview's state as a band over the hardware's tiles

*window*

- **Decided:** The overview opens with the system state as a band across the page: the warmest reading, the alarms with the way to their history, what the loop is doing with what detection found missing, the profile and the cycle - side by side from 900 px of page, stacked below; a part with nothing to say is not drawn. Under it the processor, each graphics adapter and the memory share a row in equal parts, at a height of their own. Changed in part by ADR-0136 (the emergency is a tag) and ADR-0276 (the battery is a part of the band).
- **Why:** as one of four equally high tiles, the state set the row's height: with an alarm and a warning the three hardware tiles stood empty for 114 to 219 px in a window 1730 px wide. The band is the one layout that does not depend on how much the state has to say that day.
- **Instead of:** filling the other tiles with more readings or stretched charts.
- **Described in:** [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0133"></a>
### ADR-0133 · How much of the radio is read

*hardware*

- **Decided:** The wireless radio is only read, never set, and nothing of it is a curve source or part of the emergency rule. No network name, access-point address or neighbour's identifier leaves the screen - not in an ID, the log, an event, a report, a diagnostic bundle or a fixture. The service never drives a scan, and every absence names its reason with the way to the Windows setting. The own connection is read by the service (ADR-0157); the neighbourhood by the window, on a press (ADR-0278, which changed this in part).
- **Why:** Windows refuses the Wi-Fi scan and connection queries without consent to precise location, because access-point addresses locate the machine, and the consent prompt appears only in a user's process outside System32 - never in the LocalSystem service. A scan may send probe requests and slows the connection it measures.
- **Described in:** [functional.md](../01-requirements/functional.md), [ipc.md](ipc.md), [mockups/README.md](../04-design/mockups/README.md)

<a id="adr-0134"></a>
### ADR-0134 · The graphics page in the form of the processor's

*window*

- **Decided:** A graphics unit's page is one card in the processor's bands: the head; the first four readings the unit reports of temperature, fan speed, load, power, clock and memory, each with its hour; engines, memory, coolers and further sensors as groups whose bars carry the last hour's span, idle engines folded into one line; one chart of the hour with a switch for the reading; and what is looked up - maker, PCI identifier, the interface of each reading - as a strip at the foot.
- **Why:** two devices of one kind should read alike. The old form showed eleven of twelve engines at 0 %, rows with a thousand pixels between name and value, and two charts filling half the page with two lines along their floor.
- **Instead of:** two columns with small charts, or only mending the old form's emptiest parts.
- **Described in:** [ipc.md](ipc.md), [hardware-and-command-palette.md](../04-design/hardware-and-command-palette.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0135"></a>
### ADR-0135 · Every page is as wide as the widest

*window*

- **Decided:** Every page grows up to 1600 px (`PAGE_WIDTH_WIDE` in `crates/hwcockpit-ui/src/look.rs`) and gets equal margins beyond; only the setup keeps 1180 px (`PAGE_WIDTH`), which stays the width a page is drawn for. Charts take the room, lists of rows flow into more columns, the settings stand in two columns of cards, and the overview's step to sixteen columns is gone.
- **Why:** with three wide pages and the rest at 1180 px, the content jumped in width from page to page - in a window 1730 px wide the processor's page ran to the edge while the overview stood between margins of 170 px. Measured at 1600 px, nothing broke.
- **Instead of:** no limit at all - a settings row across 3200 px of an ultrawide screen is not read.
- **Described in:** [page-layout.md](../04-design/page-layout.md)

<a id="adr-0136"></a>
### ADR-0136 · The emergency is said once in red

*window*

- **Decided:** On the overview the emergency is no second red bar: the state band carries a tag "Notfall" (emergency) beside its heading, with the mark that explains it behind the tag, and the band over every page stays the alert, the only live region. What the mark says never contradicts that band. Since ADR-0139, which changed this in part, there is no tag where the rule moves nothing.
- **Why:** once the state became a band, its emergency line was a second full-width red bar under the first, and its fixed sentence contradicted the band above on a machine that regulates nothing. The line also made the band 55 px higher, so the page shifted when the rule took hold.
- **Instead of:** nothing of it in the state, leaving the system state silent about the state that outranks all others; no band over the overview, unlike every other page.
- **Described in:** [page-layout.md](../04-design/page-layout.md)

<a id="adr-0137"></a>
### ADR-0137 · The memory each program holds, on the info page

*window*

- **Decided:** The info page's list of components says what the window and the service hold now: the private working set, the figure Windows' Task Manager shows for a process, read in `hwcockpit-platform` (`process_memory.rs`) every five seconds while the page is visible. The service reports its own, as the optional `process_memory_bytes` of `system.status`; the command line and the driver get a dash with a one-word reason. A figure that cannot be read is missing, never wrong.
- **Why:** only a running process has a figure, and Windows refuses a window without elevation the question about the LocalSystem service - so the service, the one witness that may always read itself, reports it. Windows' own figure lets anybody hold the page against it.
- **Described in:** [ipc.md](ipc.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0138"></a>
### ADR-0138 · Every program words the emergency as the window does

*window*

- **Decided:** Wherever a program of HardwareCockpit says what an emergency does - the Windows notification's title, the command line's alarm line - it uses the window's words, which name the regulated fans only: "Notfall: alle geregelten Lüfter auf 100 % oder zurück bei ihrem Gerät" ("emergency: all regulated fans at 100 % or back with their device"), in place of the title of ADR-0106. Tests hold the notification's and the command line's words to the window's catalogues. The wordings for a machine that regulates nothing went with ADR-0139, which changed this in part: that is no emergency.
- **Why:** "alle Lüfter auf 100 %" ("all fans at 100 %") is untrue on a machine whose fans the BIOS has, at the one moment it matters; one thing is said one way in every program.
- **Built in:** `crates/hwcockpit-ui/src/notify.rs`, `crates/hwcockpit/src/words/de.rs`

<a id="adr-0139"></a>
### ADR-0139 · No emergency where the rule moves nothing

*service*

- **Decided:** An emergency is the rule holding with at least one output at 100 %, or handed back to its own automatic (ADR-0175, which changed this in part). Where it holds with nothing to move, nothing is raised - no alarm, band, tray mark, notification or tag; the processor's page names the quiet state in a notice's colour (its name: ADR-0143), the event list keeps one line, and the log writes it at `info`, with nothing to the Windows event log. The rule itself is untouched and cannot be switched off.
- **Why:** on a notebook (Core Ultra 7 155H) without a supported board chip the firmware throttles at 92 °C by design, and the rule took hold 40 to 73 times a day with no output to move - each time an alarm of the highest priority about a state in which nothing was done and nothing could be. An alarm should mean something is being done.
- **Instead of:** a longer hold, or notifications switched off. The price: outputs left without a curve or handed to the BIOS raise no alarm either.
- **Described in:** [ipc.md](ipc.md), [security-model.md](security-model.md), [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md), [support.md](../07-operations/support.md)

<a id="adr-0140"></a>
### ADR-0140 · The emergency rule's source does not wait for the cores

*service*

- **Decided:** The processor is read in two parts on two threads, each going stale alone: what the emergency rule needs - the package's temperature, its power and the loads, unbound calls - and the sweep over the cores, which binds the thread to each core once for everything it asks (`SensorSource::slow_part`; `Cores` in `crates/hwcockpitd/src/cpu.rs`). Identifiers are unchanged. A read longer than its interval is written to the log, for every source.
- **Why:** with every processor busy, binding to each of sixteen cores three times a pass took up to 13 s, and the package temperature, read last, was as old as the sweep. The rule lost its source up to 25 times a day - unable to enter, its hold starting again, curves on the package falling to their error behaviour - when the machine was busiest.
- **Instead of:** a higher priority first, which rested on an inference; ADR-0141 took it up once measured.
- **Described in:** [components.md](components.md), [ipc.md](ipc.md), [overview.md](overview.md), [security-model.md](security-model.md), [cpu.md](../03-hardware/cpu.md), [support.md](../07-operations/support.md)

<a id="adr-0141"></a>
### ADR-0141 · The rule's source is read at the control loop's priority

*service*

- **Decided:** The thread that reads the emergency rule's source runs one step above normal, as the control loop does, and no other sampler does (`SensorSource::waited_for`; `rule_source_thread_comes_first` in `crates/hwcockpit-platform/src/pace.rs`). It is the one exception to ADR-0060's "the control loop and nothing else". ADR-0259 proposes the watchdog as a third such thread; that is not decided.
- **Why:** measured over nine minutes of load on every processor: at normal priority the package's own unbound pass still took up to 4.6 s and the network reader 5.2 s, while the raised loop strayed by 66 ms at most. Under the same load afterwards, no pass of the raised thread took over a second.
- **Instead of:** every sampler raised, as ADR-0060 argued against; the source read in the loop, which a hanging read would stop; more patience before "source lost".
- **Described in:** [components.md](components.md)

<a id="adr-0142"></a>
### ADR-0142 · The emergency rule's thresholds - nearer the limit by itself, settable within bounds

*service*

- **Decided:**
  - By itself, on Intel, the rule enters at the higher of the throttling point and 5 K under TjMax, and leaves 10 K lower; on AMD at the limit the part states (ADR-0172, which changed this in part).
  - Entry, exit and hold can be set in the configuration's section `safety` - for the machine, not per profile - with the right "Manage" only, in the settings page's card for the rule.
  - Bounds: entry from 60 °C to the processor's limit (95 °C Tctl on an AMD part with no stated figure), exit 5 to 30 K under it, hold 0 to 60 s. A value outside is refused, not clamped; every change is a notice naming who, from what, to what.
- **Why:** at the throttling point, a processor running as its firmware intends is an emergency: the notebook (Core Ultra 7 155H) throttles at 92 °C under a 110 °C limit, so regulated fans would go to 100 % on every long load. 5 K under the limit means the chip's own throttling has failed - 105 °C there.
- **Instead of:** thresholds per profile - a profile switched by a hotkey must not move a safety threshold; clamping, which would make the file and the rule two truths.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [asus-embedded-controller.md](../03-hardware/asus-embedded-controller.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0143"></a>
### ADR-0143 · The quiet state is named after the rule's threshold

*window*

- **Decided:** The state in which the rule holds with nothing to move (ADR-0139) is called "Prozessor an der Notfallschwelle" ("processor at the emergency threshold") - in the processor page's head, in the rule's row there and on the service page, and on the command line. "Drosselpunkt" (throttling point) stays the word for the processor's own throttling point.
- **Why:** since ADR-0142 the rule no longer enters at the throttling point - on the notebook (Core Ultra 7 155H) it throttles at 92 °C and the rule enters at 105 - so the former name, "at the throttling point", was untrue. The threshold's name is true for every entry; the price is the word "Notfall" in a state that is no emergency, explained beside it.
- **Instead of:** two names depending on where the entry lies - one state, two names.
- **Described in:** [ipc.md](ipc.md), [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0144"></a>
### ADR-0144 · The rule's card accepts the warnings it did not cause

*window*

- **Replaced by** ADR-0146: the service asks only about the warnings a change brings, so the card needs no rule of its own for accepting them.

<a id="adr-0145"></a>
### ADR-0145 · Renaming an output accepts the warnings it did not cause

*window*

- **Replaced by** ADR-0146: the service asks only about the warnings a change brings, so renaming needs no rule of its own for accepting them.

<a id="adr-0146"></a>
### ADR-0146 · The service asks about the warnings a change brings

*service*

- **Decided:** `config.put` answers `needs_confirmation` only for warnings the configuration in force does not already carry - the same code, parameters and place - and names only those; a curve's finding is placed by the curve's identifier (ADR-0148). `config.import` still asks about every warning the file carries, and `config.validate` reports all. A place without a dialogue whose change brings a warning is refused in the warning's own words. Changed in part by ADR-0147 and ADR-0148.
- **Why:** the acceptance was not kept, so one confirmed curve walled off every later store from places that cannot ask - the rule's card, an output's name, the setup, an import's take-back. A warning's path cannot tell old from new (lowering an output's minimum warns on the curve's path); the stored document can, and the service holds it.
- **Instead of:** each place accepting by a rule of paths (ADR-0144, ADR-0145), which would wave a new warning through; the window comparing, for the window alone.
- **Described in:** [ipc.md](ipc.md)

<a id="adr-0147"></a>
### ADR-0147 · A take-back accepts the warnings of what it puts back

*window*

- **Decided:** Every take-back in the window is sent with `accept_warnings`: an output's behaviour on the control page, an import, the curve editor's, and the one after a saved copy is put back. Only a take-back, offered right after the change it undoes; a change in the forward direction never is.
- **Why:** a change can take a warning away - a raised minimum - and its take-back then brings the warning again; refused on a page without a dialogue, "take back" could not restore the state of a moment ago. What it restores was stored a moment before, warnings and all.
- **Instead of:** the take-back asking again about a warning already answered.
- **Described in:** [ipc.md](ipc.md)

<a id="adr-0148"></a>
### ADR-0148 · A curve's warning is the curve's and not its place's

*service*

- **Decided:** Where the service asks which warnings a document brings (ADR-0146), a finding about a curve is the same finding when it has the same code and parameters and concerns the same curve by its identifier, wherever that curve stands in either list. Another curve in a confirmed one's place is asked about. The findings sent back keep their paths by position (`by_curve` in `crates/hwcockpitd/src/settings.rs`).
- **Why:** positions move - the setup writes curves in an order of its own, so a confirmed curve moved from index 13 to 4 and the setup, which has no dialogue, was refused - and a swapped-in curve with the same numbers passed as confirmed. The identifier does not move.
- **Instead of:** fixing the setup's order alone; an identifier-keyed path in the protocol, which every client would parse for a comparison only the service makes.
- **Described in:** [ipc.md](ipc.md)

<a id="adr-0149"></a>
### ADR-0149 · A drive's free space is read again every minute, and shown

*hardware*

- **Decided:** The drive letters on a drive, with their size and free space, cross the protocol as `DriveInfo.volumes` in alphabetical order, read again once a minute with the drive's health; the partition table is still read once. They are no sensor and have no history - nothing a curve can follow. The ring on the overview and the drives page takes the drive's size as the whole, with space on no letter as a part of its own. Changes ADR-0042's "static, not ticked" for letters and free space.
- **Why:** a free-space figure read at the service's start is wrong an hour later, on a service that runs for weeks; a sensor would let a curve follow a filling disk, which ADR-0042 ruled out.
- **Described in:** [ipc.md](ipc.md), [storage-memory-network.md](../03-hardware/storage-memory-network.md), [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0150"></a>
### ADR-0150 · A core's temperature bar ends at TjMax, and the throttling point is a mark on it

*window*

- **Decided:** A core's temperature bar, on the processor's page and the overview's tile, ends at TjMax where the processor reports it; the throttling point is a quiet mark on that scale, named in the scale's sentence and absent where it equals TjMax. The chart of the hour gains the throttling point as a third line, drawn like the rule's two only where the hour reaches it. The rule's threshold, a setting, never ends a scale.
- **Why:** the temperature is TjMax less a readout, so a reading can pass the throttling point but not TjMax - cores at 95 °C beside a 92 °C throttling point drew full bars - and the throttling point moves with the firmware's offset: none just after start, 18 K later in the same run.
- **Instead of:** ending at the hour's highest reading, which draws one temperature differently from hour to hour.
- **Described in:** [page-layout.md](../04-design/page-layout.md)

<a id="adr-0151"></a>
### ADR-0151 · The service follows a throttling point that moves

*service*

- **Decided:** TjMax and the TCC offset are read again once a minute on the cores' thread, and a change is followed: the reported throttling point, the rule armed by itself (not while it holds outputs), the bounds of a set rule - a set entry outside them falls back to the automatic with `emergency_thresholds_refused` - and the temperatures from a new TjMax. A change is the notice `throttle_point_changed`, and `system.changed` makes clients ask `system.info` again. Nothing is smoothed or inferred.
- **Why:** on the notebook (Core Ultra 7 155H) the offset read nought 25 s after the machine came up and 18 K at 85 s, while the service, started with Windows, opened the processor at about 20 s - so every start ran with a throttling point of 110 instead of 92 °C and the rule at 110 instead of 105.
- **Instead of:** one read some minutes after start, with one measurement behind it; holding the processor back, which would leave the rule without a source.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [ipc.md](ipc.md), [cpu.md](../03-hardware/cpu.md)

<a id="adr-0152"></a>
### ADR-0152 · Where a source file lives

*process*

- **Decided:** A file of the window lives by who uses it, not by its name: `pages/<page>/` for what one page uses (named after the page, as `curve_editor`), `shell/` for the frame, `dialogs/` for the dialogs it opens, `charts/`, `curves/` and `words/` by subject, `components/` for other shared pieces, the root for the rest; a file moves when a second page uses it. What needs no drawing lives in `hwcockpit-ui-core` (ADR-0226, which changed this in part). In every crate a module with submodules is a file beside its folder, never `mod.rs`, held by Clippy's `mod_module_files`.
- **Why:** some 400 files stood in one folder with page prefixes as the only order, and the graph of uses showed the prefixes wrong in places - the curve model serves the side bar and the palette, not the editor alone. Two module styles compiled side by side with nothing choosing.
- **Instead of:** folders by kind, where a change to one page touches several.
- **Described in:** [components.md](components.md), [project-overview.md](project-overview.md), [design-system.md](../04-design/design-system.md), [conventions.md](../05-development/conventions.md)

<a id="adr-0153"></a>
### ADR-0153 · The programs that hold the most memory

*window*

- **Decided:** The service reads the programs that hold the most memory when asked (`memory.programs`), never every cycle and never on the control loop's thread; the window asks every five seconds while the overview (five rows) or the memory page (ten) is visible. A row is a program - every process of one executable summed, with their count - and its figure the private working set. No sensor, no history; a process Windows gives no figure for is left out of the sums.
- **Why:** read by the service, every client gets the same list, and the LocalSystem service may open processes a window may not. The names reach every reading session, but they are the names Windows gives such a session anyway; the account is not sent. One program is often many processes.
- **Instead of:** the window reading Windows itself.
- **Described in:** [functional.md](../01-requirements/functional.md), [ipc.md](ipc.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0154"></a>
### ADR-0154 · The memory modules the firmware names

*hardware*

- **Decided:** The service reads the firmware's SMBIOS table (type 17, through `GetSystemFirmwareTable` with `RSMB`, offsets after LibreHardwareMonitor's `SMBios.cs`) once at start and sends its entries as `memory_modules` in `system.info`. The memory page gathers alike entries into one line - count, size, kind, speed, maker and part number - with the places in a tip, names the empty sockets in one line, keeps the firmware's words for a place without guessing stick or soldered, and shows no serial number. An empty field is a dash.
- **Why:** what a module is - size, kind, speed, place, maker - is no reading: the firmware lists it, and it needs no bus and no elevation. Eight identical rows say less than one line that counts them.
- **Described in:** [functional.md](../01-requirements/functional.md), [hardware-matrix.md](../01-requirements/hardware-matrix.md), [ipc.md](ipc.md), [cpu.md](../03-hardware/cpu.md), [storage-memory-network.md](../03-hardware/storage-memory-network.md)

<a id="adr-0155"></a>
### ADR-0155 · The programs that use the processor most

*window*

- **Decided:** `processor.programs` answers with each program's share of the whole processor since the service last read it: the service keeps every process's processor time from the previous question (by process number and creation time), so the window's question every five seconds while the processor page is visible gets the share over those five seconds; the first answer is `measuring`. A row is a program, as for the memory (ADR-0153); ten rows, on the processor page only.
- **Why:** a share is time used over an interval, so it needs two readings; the interval between two questions costs one pass per question, as the memory's list does. A pass every cycle would sweep some 300 processes a second for a list nobody may be looking at.
- **Instead of:** two readings a second apart in one question - a session's thread held for a second, and a noisier share.
- **Described in:** [functional.md](../01-requirements/functional.md), [ipc.md](ipc.md)

<a id="adr-0156"></a>
### ADR-0156 · A start screen while the window gets ready

*window*

- **Decided:** The window's first picture is a start screen: the emblem, the name and five real steps - the connection, the machine's description, the layout with a frame, the configuration, the recorded hour - ticked off as they happen, with a bar that counts steps, never a per cent. The window is shown once that picture stands. It ends when every step is done, at once when the service cannot be reached, or after three seconds (`LIMIT` in `crates/hwcockpit-ui/src/shell/start.rs`), with no minimum time, at every build of the window; reduced motion, contrast themes and screen readers are respected.
- **Why:** measured against the made-up service, the first picture came after 44 to 72 ms but the first reading only after 0.8 to 1.3 s - a window filling itself in piece by piece. Real steps say what the window waits for; a per cent would be made up.
- **Instead of:** a separate splash window - two windows on the taskbar for a moment.
- **Described in:** [ipc.md](ipc.md), [overview.md](overview.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0157"></a>
### ADR-0157 · What the wireless card reads

*hardware*

- **Decided:** A wireless interface's connection is read through `wlanapi.dll`. The RSSI in dBm is a sensor (`network/<n>/signal`). `network.list` carries the channel's number and the standard, or `standard_missing: location` where Windows withholds the standard. There is no band and no quality in per cent (changes ADR-0133 in part).
- **Why:** Measured as LocalSystem: with Windows' location setting off, quality, PHY type and rates are refused, but RSSI and channel are not. A channel number belongs to several bands, so a band would be a guess.
- **Instead of:** the quality in per cent; a band inferred from the number.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [storage-memory-network.md](../03-hardware/storage-memory-network.md), [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0158"></a>
### ADR-0158 · The memory as in use, standby and free

*hardware*

- **Decided:** The memory is split into in use, standby and free, which add up to the total. Standby is the sum of the three `\Memory\Standby Cache …` performance counters, read through PDH by their English names. Where those cannot be read, `SystemCache` capped at what is available stands in. `memory/0/data/standby` replaced `data/cache` (changes ADR-0032 in part).
- **Why:** `SystemCache` is mostly the standby list, which also counts as available. "Used minus cache" therefore subtracted it from a figure it was never in, and the test machine (ASUS P8Z77-I DELUXE) showed programs at 0 B. Standby, free and zero lists add up to what is available, to the byte.
- **Instead of:** `GetPerformanceInfo` alone, calling the standby list "cache".
- **Described in:** [storage-memory-network.md](../03-hardware/storage-memory-network.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0159"></a>
### ADR-0159 · The board's values in the system state

*window*

- **Decided:** The board's values stand as tiles in the overview's system state, under a head that names the board and the chip. The user chooses and renames them; implausible inputs are marked and left out of the first choice. The warmest value, in the window and in the tray, counts chosen temperatures only. The choice and the names are kept in the service's configuration (`sensors.overview`, `sensors.names`). Input names and dividers come from the template's board table.
- **Why:** On the test machine (NCT6779D), unconnected inputs read 104 to 114 °C and became the "warmest value", and no single reading shows that an input is unconnected. Kept in the configuration, the choice is the same in the window, the tray and the command line.
- **Instead of:** the window's per-user preferences.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [super-io.md](../03-hardware/super-io.md), [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0160"></a>
### ADR-0160 · What ships for diagnosis

*process*

- **Decided:** No diagnostic program ships beside the window, the service and the command line. What a probe established becomes a section of the hardware report (`--diagnose`, `diagnostics.report`). `hwcockpit history export` writes the recorded hour as CSV. ADR-0187 changed this in part: the probes are sections of a detailed run of the same binary (`--diagnose --measure`).
- **Why:** Every shipped program runs on a stranger's machine, often elevated, and must be signed, translated and maintained. A stranger sends one file more readily than running several tools.
- **Instead of:** shipping the probes; a separate diagnostic program.
- **Described in:** [ipc.md](ipc.md), [project-overview.md](project-overview.md), [cpu.md](../03-hardware/cpu.md), [storage-memory-network.md](../03-hardware/storage-memory-network.md), [support.md](../07-operations/support.md)

<a id="adr-0161"></a>
### ADR-0161 · An NVIDIA card beyond its temperature

*hardware*

- **Decided:** An NVIDIA card is read through NVAPI and the graphics kernel's statistics. The engines, load and memory in use come from the kernel, as for every graphics unit. Clocks, memory size, voltage and hot spot come from NVAPI. The two sources are matched by PCI identifiers; without an unambiguous match, the kernel values are left out.
- **Why:** Load and memory then mean the same on every graphics unit, and the card stays readable if NVAPI breaks after a driver update. A wrong match would show one card's load under another card's name.
- **Instead of:** NVAPI alone; NVML as a third interface.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [data-model.md](data-model.md), [gpu-amd.md](../03-hardware/gpu-amd.md), [gpu-nvidia.md](../03-hardware/gpu-nvidia.md)

<a id="adr-0162"></a>
### ADR-0162 · What a SATA drive's attributes mean, by maker

*hardware*

- **Decided:** A SATA drive's SMART rows are named and interpreted by its maker's profile. The profile is resolved from the model and the leading attribute numbers, in DiskInfoToolkit's order (the template's storage library, ported under MPL-2.0). Samsung's meanings are ported: names, life and amounts. The makers tried earlier are ported for detection only. Every name and derived figure carries its profile and attribute number.
- **Why:** An attribute's number is standard, but its meaning belongs to the maker. Keeping the order stops another maker's drive from being read as a Samsung. Checked on a Samsung SSD 830: life 92 %.
- **Instead of:** numbers only, which gives no life or amount written for any SATA SSD.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [ipc.md](ipc.md), [storage-memory-network.md](../03-hardware/storage-memory-network.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0163"></a>
### ADR-0163 · The outputs page as a list of rows

*window*

- **Decided:** The outputs page (the control page until ADR-0193) shows each output as a compact row: name, mode, duty bar, speed, source temperature and a small hour. One row opens at a time, with the hour large and the settings below. Outputs the BIOS drives and that turn nothing stand last, marked "kein Lüfter?" (no fan?).
- **Why:** A card per output was about 900 px tall, so six outputs filled several screens. Rows keep a single column and work in a narrow window.
- **Instead of:** list and detail side by side, which gets cramped below about 1100 px.
- **Described in:** [hardware-and-command-palette.md](../04-design/hardware-and-command-palette.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0164"></a>
### ADR-0164 · The outputs in the system state, and no outputs card on the overview

*window*

- **Decided:** The overview has no outputs card. The held outputs stand in the loop's part of the system state; ADR-0165 changed this in part and made them cards. They are counted by the same rule as the header (`driving_of`), so band and header cannot disagree. Calibration moved into an output's opened row on the outputs page.
- **Why:** The loop's part, the widest in the band, said one word on an ordinary day. The outputs card wasted a column and repeated the outputs page.
- **Described in:** [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0165"></a>
### ADR-0165 · The held outputs as small cards in the system state

*window*

- **Decided:** Each output held in the current cycle is a small card in the loop's part of the system state: name and role, the duty as an arc, the speed, and its source's temperature. A card opens the outputs page at its row. Outputs left to their board by choice are not shown. Outputs in trouble have cards of their own (changed in part by ADR-0241). Wide cards draw their hour (ADR-0167).
- **Why:** A line of small text hid what the program is for. Fan control should be visible at a glance where the page opens.
- **Described in:** [page-layout.md](../04-design/page-layout.md)

<a id="adr-0166"></a>
### ADR-0166 · Hard disks: letting them sleep, and judging them

*hardware*

- **Decided:** A drive with a seek penalty, or one Windows says nothing about, counts as a hard disk. Before it is read, Windows is asked on a query-only handle whether it is running. A sleeping disk keeps its last readings; where Windows cannot say, the disk is not read (`asleep_protected`). It is judged by DiskInfoToolkit's rule: serious below a threshold, watch where 05h, C5h or C6h count. Replaces ADR-0055.
- **Why:** Asking a sleeping disk for data wakes it, once a minute all day. Asking Windows needs no drive command and no write-capable handle, and the defaults lean towards "not read". Not yet measured on a real hard disk.
- **Instead of:** ATA `CHECK POWER MODE` through pass-through.
- **Described in:** [ipc.md](ipc.md), [storage-memory-network.md](../03-hardware/storage-memory-network.md)

<a id="adr-0167"></a>
### ADR-0167 · The held outputs' cards grow, with their last hour

*window*

- **Decided:** The held outputs' cards share the width of the loop's part, at least 184 px each. A card at least 328 px wide draws the output's last hour beside its figures, from the same records and by the same rules as the outputs page's rows (`charts/output.rs`). A narrow card draws no hour. ADR-0169 changed this in part: the hour is drawn in two bands.
- **Why:** Two cards used about 420 px of a part twice that wide. Growing them fills the width without adding height.
- **Instead of:** a card with a large figure, a bar and the hour, 70 px taller.
- **Described in:** [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0168"></a>
### ADR-0168 · A memory module's maker named by the service

*hardware*

- **Decided:** Where SMBIOS type 17 holds a JEDEC code instead of a maker, the service sends the maker's name in `maker` and the code in `maker_code`. The name is the brand, or else JEP106's company name (`memory/jep106.rs`, generated by `scripts/generate-jep106.mjs`). The window keeps no list of its own.
- **Why:** The layer that reads the firmware knows what its fields mean. Every client, the report included, then names the same maker, and the raw code stays available for checking.
- **Instead of:** naming the maker in the window alone.
- **Described in:** [ipc.md](ipc.md)

<a id="adr-0169"></a>
### ADR-0169 · The held outputs' hour in two bands, with its axes

*window*

- **Decided:** A wide held output's hour is drawn as two bands: duty above (solid), speed below (dashed). Each band has its own base line, a dotted line at half its scale, and its unit. "vor 60 min … jetzt" (60 min ago … now) stands once underneath. An output without a duty sensor draws its speed band alone.
- **Why:** Two lines in one box, each on its own scale, hung in the air and crossed. Axes make them read as a chart, for about 12 px of height.
- **Described in:** [page-layout.md](../04-design/page-layout.md)

<a id="adr-0171"></a>
### ADR-0171 · PawnIO comes from the installer, and nothing is downloaded

*hardware*

- **Decided:** The installer carries the unmodified `PawnIO_setup.exe` and installs from it, and so does the window's button; nothing is downloaded. The minimum version is the carried package (`MINIMUM_PAWNIO`). A test and `scripts/build-installer.ps1`, which refuses an older package, hold it there. A newer driver comes with a new installer. This replaces ADR-0013's download.
- **Why:** The download was for a carried package older than the minimum, a case the build gate rules out. It would cost a network path, a signature check and tests, and protect nothing.
- **Instead of:** a checked download in the installer or the window.
- **Described in:** [installer.md](../07-operations/installer.md)

<a id="adr-0172"></a>
### ADR-0172 · The emergency rule's limit on an AMD processor

*service*

- **Decided:** On AMD the emergency rule takes AMD's stated Tjmax for the part, from a table matched by whole words of the brand string (`PARTS` in `cpu/amd/limits.rs`, each line with its amd.com page). Entry is at that figure in Tctl, exit 10 K below, and no higher entry can be set. Where Tctl runs above the die, the offset is added (after LibreHardwareMonitor's `Amd17Cpu.cs`). A part not in the table keeps 95 °C entry and 85 °C exit (changes ADR-0020 and ADR-0142 in part).
- **Why:** No register gives the limit on Zen, and AMD's figures range from 89 to 105 °C. A single assumed 95 °C never acts on parts rated below it and fires under ordinary load on parts rated above it.
- **Instead of:** one figure for every part; only a higher bound.
- **Described in:** [target-hardware.md](../01-requirements/target-hardware.md), [security-model.md](security-model.md), [cpu.md](../03-hardware/cpu.md)

<a id="adr-0173"></a>
### ADR-0173 · Writing a family before it is proven

*hardware*

- **Decided:** A chip family whose register map is ported is written before any machine proves it, behind four safeguards (changes ADR-0014 and ADR-0043 in part):
  - S1: a restore test per family, against constructed registers;
  - S2: an output with a speed sensor is calibrated first, and handed back if its fan does not follow or follows the wrong way;
  - S3: the mark "Chip ungeprüft" (chip unchecked);
  - S4: a passed proof run (`hwcockpit prove`) lifts the mark on that machine, and its record lifts it for everyone.

  Chips behind an EC window ask once before the first write. A chip that contradicts its map is never written. A pump or an output without a speed sensor waits for consent or a proof (ADR-0252).
- **Why:** Most families can never be proven on a real machine. The first proof (NCT6779D) showed that the method holds: saved bytes come back whatever the map says, and S2 catches a fan that does not answer. The realistic worst case is a fan that stands or roars until a restart.
- **Instead of:** a proof before any write, which would leave most families never written.
- **Described in:** [functional.md](../01-requirements/functional.md), [hardware-matrix.md](../01-requirements/hardware-matrix.md), [non-functional.md](../01-requirements/non-functional.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [project-overview.md](project-overview.md), [security-model.md](security-model.md), [first-write-enable.md](../03-hardware/first-write-enable.md), [super-io.md](../03-hardware/super-io.md), [usb-devices.md](../03-hardware/usb-devices.md), [support.md](../07-operations/support.md)

<a id="adr-0174"></a>
### ADR-0174 · The documents say what holds, the register why

*process*

- **Decided:** What holds now is in the requirements and the present-tense documents, with evidence (ADR-0054). Why it is so is in this register: one entry per decision, under the number the code cites. A decision changes only by a new entry, and the entry it changes or replaces says so.
- **Why:** nobody can read the history of every decision before a task; a reader needs the present state and, beside it, the reason - not a chain of records to be put together.
- **Instead of:** decision records that stay as written and are read together with every later record that replaced a part of them.
- **Described in:** [README.md](README.md), [../README.md](../README.md)

<a id="adr-0175"></a>
### ADR-0175 · Writing a graphics card's coolers

*hardware*

- **Decided:** An NVIDIA card's coolers are written by a writer thread of their own, outside the hardware lock, and the loop does not wait for it. A proof holds per card model, on every driver. In an emergency a cooler goes back to the card's automatic, which counts as moved by the rule (changes ADR-0139 in part). The hand-back is set by ADR-0176 and the release by ADR-0177. A proof by feedback alone, for a card without a fan speed, is not built.
- **Why:** The card's driver is known to hang (ADR-0060). Under the lock a hang would stop every fan curve until the watchdog acts, while the card's own automatic is a safe place to be stuck.
- **Instead of:** the card behind the lock; a proof per driver version.
- **Described in:** [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [gpu-nvidia.md](../03-hardware/gpu-nvidia.md)

<a id="adr-0176"></a>
### ADR-0176 · What a graphics card's cooler is handed back with

*hardware*

- **Decided:** A cooler is handed back by writing the policy "auto" (32). The hand-back counts once the card reports the policy it was found with, or on the newer interface the mode. The saved state keeps that policy for the check (changes ADR-0175 in part).
- **Why:** Measured on the test machine's GT 1030: written back with its found policy 16, the card stayed on manual at its 30 % floor; after "auto" it reported 16 again. Rule 1 holds for the state measured, not for the value written.
- **Instead of:** writing back the found policy.
- **Described in:** [data-model.md](data-model.md), [security-model.md](security-model.md), [gpu-nvidia.md](../03-hardware/gpu-nvidia.md)

<a id="adr-0177"></a>
### ADR-0177 · A cooler's proof needs a card whose fan turns

*hardware*

- **Decided:** Every NVIDIA cooler is offered as `writable: false`, and writes to it are refused, until a proof run measured by the cooler's own fan speed has passed on that card model. Until then the proof run is the only writer (`may_take` in `nvidia/coolers.rs`). A pass on a passively cooled card does not count (changes ADR-0041 and ADR-0175 in part).
- **Why:** The test machine's GT 1030 has no fan, yet NVAPI accepts its levels and reads them back. Such feedback proves the interface, not a fan.
- **Instead of:** releasing writes on the card's feedback alone.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [gpu-nvidia.md](../03-hardware/gpu-nvidia.md)

<a id="adr-0178"></a>
### ADR-0178 · A trait for graphics adapters

*hardware*

- **Decided:** Intel's processor graphics, NVIDIA and AMD implement one trait, `GraphicsClass`, in `crates/hwcockpitd/src/graphics.rs`. It covers opening or saying there is none, adapters and their places, `GraphicsInfo`, the report section and the sampled source. Start-up, `system.info` and the report walk `CLASSES`. The other hardware classes keep their own code, and the per-vendor configuration lists stay.
- **Why:** AMD graphics needed the same ten places a third time. Three alike classes give a trait its shape; the other classes differ too much.
- **Instead of:** one trait for every class; no trait.
- **Described in:** [components.md](components.md), [gpu-amd.md](../03-hardware/gpu-amd.md), [gpu-nvidia.md](../03-hardware/gpu-nvidia.md)

<a id="adr-0179"></a>
### ADR-0179 · The processor's vendors

*hardware*

- **Decided:** Each processor vendor is a file of its own behind the trait `ProcessorVendor` in `hwcockpit-hw` (`cpu/intel.rs`, `cpu/amd.rs`). `VENDORS` chooses the file before any register is asked. The service keeps one backend, and the identifiers and the emergency rule's source are unchanged.
- **Why:** The aim is not to save places. Intel's path is documented and proven, while AMD's comes from tables, and a file per vendor keeps AMD changes off Intel's proven path.
- **Instead of:** one file with a vendor `enum`, split by subject.
- **Described in:** [cpu.md](../03-hardware/cpu.md)

<a id="adr-0180"></a>
### ADR-0180 · The memory modules' temperatures over SPD

*hardware*

- **Decided:** Module temperatures are read over the SMBus, read-only: nothing is written to the bus or the chipset, and no page is switched. The bus is touched only where SMBIOS names DDR3, DDR4 or DDR5, through PawnIO's `SmbusI801` or `SmbusPIIX4` under `Global\Access_SMBUS.HTP.Method`. On AMD the port is read but never moved. Only "read byte/word data" to 18h-1Fh and 50h-57h can be built, and these reads are pinned against recorded logs. Sensors and hubs are detected by identity (JEDEC JESD21-C, JESD300-5). Built, but not yet proven on any machine.
- **Why:** The temperature needs no write: DDR3 and DDR4 sensors are not paged, and a standard DDR5 hub keeps its registers reachable. A write can rewrite or permanently lock a module's EEPROM, which no restart undoes.
- **Instead of:** page writes for hubs that hide their registers.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [data-model.md](data-model.md), [security-model.md](security-model.md), [storage-memory-network.md](../03-hardware/storage-memory-network.md), [support.md](../07-operations/support.md)

<a id="adr-0181"></a>
### ADR-0181 · The ASUS embedded controller's sensors

*hardware*

- **Decided:** On ASUS desktop boards in the template's table (49 models, matched exactly), the embedded controller's sensors are read through PawnIO's `LpcACPIEC` under `Global\Access_EC`: chipset, VRM, water, flow, extra headers and CPU current. They are read only while `general.embedded_controller` is on, which is off by default and needs the right to manage. Only the bank register is written, and it is restored; the handshake is never skipped. On unlisted boards the EC ports are never touched.
- **Why:** The firmware uses the same ports under a lock HardwareCockpit cannot take, so an interleaving can spoil the firmware's own write. That risk is for whoever manages the machine to take; it is not a default. Not checked on any board.
- **Instead of:** always on; not read at all.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [project-overview.md](project-overview.md), [security-model.md](security-model.md), [03-hardware/README.md](../03-hardware/README.md), [asus-embedded-controller.md](../03-hardware/asus-embedded-controller.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0182"></a>
### ADR-0182 · USB devices beyond the Aquaero

*hardware*

- **Decided:** USB HID coolers, controllers and power supplies ported from the template are read. Three families are written, the Arctic controller, the MSI CoreLiquid coolers and the Kraken X42 to X72, behind ADR-0173's S1 to S4, and a pump never goes below its floor. A device that is not read is listed (`not_read`). Serial devices and IPMI come later. ADR-0254 (the Arctic's hand-back floor) and ADR-0288 (the Kraken X only at firmware 6.2.0) change this in part.
- **Why:** A cooler's liquid temperature is a curve source nothing else gives. Writes happen only where the device's state can be saved and played back, so rule 1 holds.
- **Instead of:** reading only; writing every family the template writes, which would break rule 1.
- **Described in:** [functional.md](../01-requirements/functional.md), [hardware-matrix.md](../01-requirements/hardware-matrix.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [project-overview.md](project-overview.md), [security-model.md](security-model.md), [03-hardware/README.md](../03-hardware/README.md), [usb-devices.md](../03-hardware/usb-devices.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0183"></a>
### ADR-0183 · The Ryzen SMU and its power table

*hardware*

- **Decided:** On every Zen processor, the per-core clock, requested voltage and power come from `AMDFamily17` alone, and the SVI2 voltages on the Zen to Zen 3 models named. The SMU's power table (TDC, EDC, fabric and memory clocks, SoC temperature) is read through `RyzenSMU` only while `general.smu_table` is on (off by default, right to manage). It is read for the template's four table versions only, by four calls under `Global\Access_PCI`. Its three commands count as reading (changes ADR-0087 in part).
- **Why:** Reading the table means sending commands into a mailbox shared with the firmware and with processes that may not take the lock. That exposure is for whoever manages the machine to take. The closed call set keeps the module's overclocking functions unreachable.
- **Instead of:** the table always on; the registers only.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [project-overview.md](project-overview.md), [security-model.md](security-model.md), [cpu.md](../03-hardware/cpu.md), [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md), [support.md](../07-operations/support.md)

<a id="adr-0184"></a>
### ADR-0184 · The processor's telemetry

*hardware*

- **Decided:** On Intel processors that `IntelOOBMSM` loads on (Meteor Lake to Nova Lake), the PMT telemetry at PCI 00:0A.0 is read as sensors, without a switch: temperatures (PCH, DRAM, system agent, media and graphics among them), package and regulator energy, and memory and I/O bandwidth. Offsets come from a table ported per GUID from Intel's PMT descriptions. Units are corrected by measurement where a transform did not fit, and unmeasured GUIDs are marked. Only three read calls are made, and the telemetry is not a source for the emergency rule.
- **Why:** The module only reads sample regions; no channel, command or select register is shared, so there is nothing to switch. On the notebook without a Super I/O chip (Core Ultra 7 155H), it is the only path to memory, chipset and graphics temperatures.
- **Instead of:** temperatures only; Intel's XML evaluated at run time.
- **Described in:** [functional.md](../01-requirements/functional.md), [hardware-matrix.md](../01-requirements/hardware-matrix.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [cpu.md](../03-hardware/cpu.md), [gpu-intel.md](../03-hardware/gpu-intel.md), [intel-documents.md](../03-hardware/intel-documents.md), [storage-memory-network.md](../03-hardware/storage-memory-network.md), [support.md](../07-operations/support.md)

<a id="adr-0185"></a>
### ADR-0185 · An ASUS notebook's fans through ACPI

*hardware*

- **Decided:** An ASUS notebook's fans are read through the firmware's ATK ACPI-WMI class, by the status query `DSTS` alone, through a closed call set (`acpi/asus.rs`). A model whose firmware tables were read is read without a switch. Any other ASUS notebook is read only while `general.asus_firmware_fans` is on, which needs the right to manage. Speed comes in steps of 100 rpm. Nothing is driven, and the fans are not a source for the emergency rule.
- **Why:** On the ASUS Vivobook S 16, every ID asked reads memory only, but the same method writes or enters SMM for other IDs. On a firmware nobody has read, a status query is therefore not known to be a read. WMI needs no driver, port or bus lock.
- **Instead of:** every ASUS notebook without a switch; listed models only.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [project-overview.md](project-overview.md), [security-model.md](security-model.md), [03-hardware/README.md](../03-hardware/README.md), [asus-notebook-fans.md](../03-hardware/asus-notebook-fans.md), [information-architecture.md](../04-design/information-architecture.md), [support.md](../07-operations/support.md)

<a id="adr-0186"></a>
### ADR-0186 · The battery

*hardware*

- **Decided:** A notebook's batteries are read through Windows' battery class and never written: `GENERIC_READ` handles, three query IOCTLs, never the serial number, unique ID or manufacture date. Every five seconds the service offers charge level, energy, signed rate, voltage, time left and temperature under `battery/<n>` (new sensor kinds `Energy` and `Level`); design capacity, wear - the full charge's unclamped share, without a verdict - and cycles are facts in `system.info`. A page "Akku" (Battery) shows them, the overview a part of its state band (changed in part by ADR-0276). Nothing feeds the emergency rule; a desktop shows nothing.
- **Why:** What matters about a notebook battery is its wear and its draw, which Windows' own summary does not show. The risk is the lowest of any class: documented calls, a handle that cannot write, Windows' own driver behind it.
- **Described in:** [functional.md](../01-requirements/functional.md), [hardware-matrix.md](../01-requirements/hardware-matrix.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [README.md](../03-hardware/README.md), [battery.md](../03-hardware/battery.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0187"></a>
### ADR-0187 · The probes in the shipped program

*process*

- **Decided:** Beside the quick report, the shipped service binary writes a detailed one: `hwcockpitd --diagnose --measure`, standalone and elevated, with every source over a minute (two with load), the raw record of each call and captures for fixtures. Each probe is a section in `crates/hwcockpit-hw/src/probe/` that its example calls. Load, firmware commands and extended registers run only behind check boxes, off by default; `IntelMCHBAR` is embedded. Started from the settings page or `hwcockpit report --detailed`.
- **Why:** New hardware enters through probes, and a machine nobody can hand a probe to sends only what the shipped program writes. A process of its own keeps the long run away from the control.
- **Instead of:** shipping the probes as programs - more to sign, and copies that drift.
- **Described in:** [components.md](components.md), [ipc.md](ipc.md), [project-overview.md](project-overview.md), [security-model.md](security-model.md), [cpu.md](../03-hardware/cpu.md), [intel-documents.md](../03-hardware/intel-documents.md), [storage-memory-network.md](../03-hardware/storage-memory-network.md), [information-architecture.md](../04-design/information-architecture.md), [support.md](../07-operations/support.md)

<a id="adr-0188"></a>
### ADR-0188 · Writing a card's coolers through the newer interface

*hardware*

- **Decided:** An NVIDIA card whose `ClientFanCoolersGetControl` and `GetStatus` answer is written through `ClientFanCoolersSetControl`; other cards keep `SetCoolerLevels`. The writer reads the whole control table, changes only the driven entry, writes it back and reads it again; the hand-back (mode 0, level 0) is checked, and a change to an entry not driven hands the cooler back and marks the output. The proof per card model drives to 80 % or the found level plus 30 points, whichever is further, and needs the speed to follow.
- **Why:** A card such as the GTX 1650 answers only the newer interface, so it could be read but not driven. The safeguards decided for cards apply unchanged.
- **Instead of:** a switch in front of it - NVIDIA's own driver owns the channel.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [gpu-nvidia.md](../03-hardware/gpu-nvidia.md), [hardware-and-command-palette.md](../04-design/hardware-and-command-palette.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0189"></a>
### ADR-0189 · Outputs added and removed on the curves page

*window*

- **Replaced by** ADR-0190: outputs added and removed in the curve's list of outputs rather than in the editor's footer (today "Lüfter dieser Kurve", ADR-0193).

<a id="adr-0190"></a>
### ADR-0190 · Outputs added to and removed from a curve on its page

*window*

- **Decided:** Outputs are put on a curve and taken off it in the curve's list of outputs, today "Lüfter dieser Kurve" (Fans of this curve, ADR-0193): a trash button hands one back to the board, a "+" adds one or more. An output of another curve is moved, never shared; a read-only one is greyed with its reason; one waiting for calibration or proof may be chosen and says so. Nothing reaches a fan before "Übernehmen" (Apply). The profile is the page's tab (changed by ADR-0191 and ADR-0193).
- **Why:** Whoever has just shaped a curve wants to put it on a fan there; moving keeps one curve per output.
- **Instead of:** chips and a profile choice in the editor's footer (ADR-0189) - too complicated.
- **Described in:** [curve-editor.md](../04-design/curve-editor.md)

<a id="adr-0191"></a>
### ADR-0191 · The profile on the curves page, and a page of profiles

*window*

- **Replaced by** ADR-0193: the profiles as tabs of the one page "Profile & Kurven"; the separate page "Profile" removed.

<a id="adr-0192"></a>
### ADR-0192 · Profiles created, renamed and deleted

*window*

- **Decided:** Profiles are created, renamed and deleted from their tabs on "Profile & Kurven" (Profiles & curves; the place changed by ADR-0193). A new profile is a copy of one - the default - or empty, every output with the board. Each change is a step of the page's draft, undone with Ctrl+Z and stored with "Übernehmen" (Apply); activating waits for open changes. The running and the last profile cannot be deleted. Names are unique; the identifier is made from the name once and kept through renames.
- **Why:** Deleting never moves a fan, and a stable identifier keeps the tray, the references and the history of switches working after a rename.
- **Described in:** [curve-editor.md](../04-design/curve-editor.md)

<a id="adr-0193"></a>
### ADR-0193 · Profiles own their curves - one page "Profile & Kurven"

*window*

- **Decided:** Every curve belongs to exactly one profile (`profile` of `CurveDef`), and a mix takes curves of its own profile only. One page, "Profile & Kurven" (Profiles & curves), shows the profiles as tabs - the running one with a green dot - and the chosen profile's curves with the fans following each; assigning happens there alone, and a fixed duty is a curve of the kind "Fest" (Fixed). The control page became "Ausgänge" (Outputs), without assignment or manual override. An older configuration is converted once: shared curves copied, unused ones given to the running profile, fixed duties made "Fest" curves. The curves stand as cards beside their editor (changed in part by ADR-0275).
- **Why:** People think profile → curves → fans. With global curves, a copied profile shared its curves with the original, and nobody could see which fan followed what.
- **Instead of:** global curves with a profile choice and a page of profiles (ADR-0190 to ADR-0192).
- **Described in:** [data-model.md](data-model.md), [ipc.md](ipc.md), [curve-editor.md](../04-design/curve-editor.md), [design-system.md](../04-design/design-system.md), [hardware-and-command-palette.md](../04-design/hardware-and-command-palette.md), [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0194"></a>
### ADR-0194 · A tree of the sensors

*window*

- **Decided:** The sensors page groups by default as a tree, device › kind › sensor, each level folding with its count; the flat groupings stay. The columns are star, sensor, value, "Min (1 h)" and "Max (1 h)" from the hour the service keeps, and eye; identifier and source move into the picked sensor's detail. Favourites are a group above the devices. What is open is kept in `ui.json`; a search opens every match without changing that; the keyboard walks it as a tree grid.
- **Why:** A flat table with dozens of sensors per device grows long; folding keeps it readable, and the hour's lowest and highest come from data the window fetches already.
- **Described in:** [data-model.md](data-model.md), [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0195"></a>
### ADR-0195 · The uninstaller deletes HardwareCockpit's data on request

*process*

- **Decided:** The uninstaller's box "Auch Einstellungen, Kurven und Protokolle löschen" (Also delete settings, curves and logs), unticked by default, deletes `%ProgramData%\HardwareCockpit` and the uninstalling user's HardwareCockpit folders under `%APPDATA%` and `%LOCALAPPDATA%` - only after `--uninstall` has handed every fan back, never on an update or a silent uninstall. Where the data directory was not the service's own, `%ProgramData%` is left alone (changed in part by ADR-0222).
- **Why:** A window's preferences outlived an uninstall into the next install. Unticked, so that a reinstall to repair the program keeps the curves.
- **Described in:** [security-model.md](security-model.md), [installer.md](../07-operations/installer.md)

<a id="adr-0196"></a>
### ADR-0196 · The debug symbols of a release

*process*

- **Decided:** Every build an installer is made from rewrites its paths (`--remap-path-prefix`: the working tree as `hwcockpit`, cargo home and toolchain under neutral names) and packs the three programs' PDBs into `HardwareCockpit_<version>_symbols.zip` with its SHA-256, after checking that nothing names a path under a user's profile. The archive is neither shipped nor published; it is kept with the release while the version is supported, at least until the release after next.
- **Why:** A backtrace is readable only with the PDB of the very build that crashed, and unrewritten paths carry the building user's name.
- **Described in:** [build.md](../05-development/build.md), [rust-guidelines.md](../05-development/rust-guidelines.md), [installer.md](../07-operations/installer.md), [release-process.md](../07-operations/release-process.md), [support.md](../07-operations/support.md)

<a id="adr-0197"></a>
### ADR-0197 · No short form for assigning an output

*service*

- **Decided:** The protocol has no `controls.assign`: an output gets its curve through `config.put`, checked as every change is, and a request for the old method is answered `method_not_found`. `Mode::Manual` stays in the configuration and the engine for a fixed duty a file may hold. The protocol's version stayed 1. (Replaces ADR-0037 in part.)
- **Why:** Since profiles own their curves (ADR-0193), the window stores its whole draft with `config.put`, and nothing but the service's own tests still sent the method.
- **Built in:** `crates/hwcockpitd/src/ipc.rs`

<a id="adr-0198"></a>
### ADR-0198 · The floor of a fan that may not stand still

*service*

- **Decided:** An output that may not stand still is never driven below its running floor: its stop threshold or its minimum, whichever is higher, else 30 % (`running_floor` in `crates/hwcockpit-config/src/validate.rs`), for curves and fixed duties alike. Calibration, identification and proof runs drive on purpose and are not floored.
- **Why:** "May not stand still" has to hold without a calibration too: a fan with that setting and no minimum was written 0 % by its curve, or below a calibrated stop threshold, and stood. The 30 % is chosen, not measured; a calibration replaces it.
- **Instead of:** requiring a minimum - a configuration that runs would become one that is refused.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [data-model.md](data-model.md)

<a id="adr-0199"></a>
### ADR-0199 · One request per chip behind an EC window

*hardware*

- **Decided:** On the chips behind an EC window (NCT6683D, NCT6686D, NCT6687D), every output whose duty changes in a pass goes into one request to `0xA01`, in one hold of the bus lock; hand-backs of several outputs share a request the same way. A failed write closes the request and fails all its outputs; the next pass tries them again.
- **Why:** One request per output held the system-wide bus lock about 100 ms per fan, which every other process waited out. Waiting outside the lock would let another process into an open request.
- **Described in:** [super-io.md](../03-hardware/super-io.md)

<a id="adr-0200"></a>
### ADR-0200 · A stop that cannot hand an output back runs it at full

*service*

- **Decided:** At the clean stop, and in the recovery run of `--restore-only`, an output whose hand-back is refused is written 100 % before the run ends; the state file keeps its original. ADR-0078's rule - what cannot be handed back runs at full - thereby holds on every path.
- **Why:** Otherwise a fan driven at 0 % stays there in manual mode until the service starts again, for instance when another process holds the bus during a stop for an update.
- **Instead of:** an exit code that makes Windows restart the service - a deliberate stop would become a restart.
- **Described in:** [security-model.md](security-model.md)

<a id="adr-0201"></a>
### ADR-0201 · A panic in a source that only reads switches that source off

*service*

- **Decided:** A panic on the sampler thread of a source that only reads - drives, network, battery, embedded controller and the like - switches off that source alone: its sensors go stale, curves on them take their error behaviour (ADR-0025), and `source_panicked` goes into the event log. A panic anywhere else still ends the service (changes ADR-0052 in part).
- **Why:** A source that cannot write cannot leave the hardware in a state that needs the service to end; a defect in a drive's reader should not stop the regulation of every fan.
- **Described in:** [security-model.md](security-model.md)

<a id="adr-0202"></a>
### ADR-0202 · Refusals are throttled, and warnings and the audit capped

*service*

- **Decided:** A refused request is audited the first time per account and method in a minute; the rest of that minute are counted and said once as `held_back`. Refused connections and misbehaving frames are throttled per account alike. Past ADR-0030's 50 MiB of detail, a day's log file takes only warnings, errors and the audit, and at 100 MiB nothing more that day (changes ADR-0030 in part).
- **Why:** Any reader could send a forbidden request hundreds of times a second and fill `%ProgramData%` with audit lines no cap stopped. The first refusal stays visible with its time.
- **Described in:** [data-model.md](data-model.md), [security-model.md](security-model.md), [support.md](../07-operations/support.md)

<a id="adr-0203"></a>
### ADR-0203 · Account names only in the audit

*service*

- **Decided:** Which account a session is, is written only in the audit, which administrators alone may read. A connection's span in the log carries its session number, coded lines name the session, and `config.changed` names the account (`by`) only to sessions that may operate.
- **Why:** ADR-0084 hid the account from readers on disk, but it still reached them through the log every user reads, the ring buffer behind the events page and `config.changed`. Now no reader learns who changed what.
- **Instead of:** showing who changed what, as transparency on a machine with few accounts.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [ipc.md](ipc.md), [support.md](../07-operations/support.md)

<a id="adr-0204"></a>
### ADR-0204 · Plugins speak the pipe protocol

*service*

- **Decided:** A plugin is a program of its own and a client of the pipe, bound by the rights of ADR-0006; no code of others runs in the service. The one long-lived public interface is `hwcockpit-ipc`: public types `#[non_exhaustive]`, every method a type with name, parameters, result and right (`crates/hwcockpit-ipc/src/methods.rs`), stable error codes. The engine, the configuration's internals and the hardware layer stay internal. Programs deliver sensors, never outputs (ADR-0214).
- **Why:** Code of others in the process that writes to the hardware would run as LocalSystem beside the fan control, and would freeze the internal interfaces.
- **Instead of:** plugins as crates implementing the engine's `Backend` trait.
- **Described in:** [functional.md](../01-requirements/functional.md), [components.md](components.md), [ipc.md](ipc.md)

<a id="adr-0205"></a>
### ADR-0205 · A hold time for starting and stopping, 30 s unless set

*service*

- **Decided:** Every output has a hold time (`params.hold_s`): once started or stopped, a fan stays so at least that long. It is 30 s where absent (`CONTROL_HOLD_S`), 0 for none, at most 300 s. The emergency rule goes past it, and a request of 50 % or more starts a fan stopped within its hold at once (changed in part by ADR-0257).
- **Why:** A fan whose curve sits on its stop threshold otherwise starts and stops every second - audible, and hard on the bearing. Settable, for an output that should react sooner.
- **Described in:** [data-model.md](data-model.md), [curve-editor.md](../04-design/curve-editor.md)

<a id="adr-0206"></a>
### ADR-0206 · Every curve's source is checked for its range

*service*

- **Decided:** A curve's source outside what its kind of sensor can give - a temperature outside −40 to 125 °C, a load outside 0 to 100 % - counts as unavailable: the output takes its error behaviour (ADR-0025) with the reason `implausible`. A frozen value is not refused for a curve, only marked (ADR-0212).
- **Why:** A value no sensor of its kind can have says nothing about the temperature - a board input without a thermistor reads 127 °C and would run its fans at full for good. A steady value may be real, as water in a loop is.
- **Described in:** [ipc.md](ipc.md), [security-model.md](security-model.md)

<a id="adr-0207"></a>
### ADR-0207 · The hardware layer refuses the NCT6687D-R itself

*hardware*

- **Decided:** Detection takes the board's names from the firmware tables and marks an NCT6687D-R `Writing::Never`, so the hardware layer's own gate (`may_write` in `crates/hwcockpit-hw/src/motherboard/superio.rs`) refuses it for every caller; the service keeps its own check as well.
- **Why:** The chip answers as an NCT6687D, and only the board's names tell the two apart; any caller but the service - an example program, a tool - would have written it with the NCT6687D's map. The gate is where every rule of ADR-0173 belongs.
- **Described in:** [super-io.md](../03-hardware/super-io.md)

<a id="adr-0208"></a>
### ADR-0208 · A connection's rights follow a changed list of operators

*service*

- **Decided:** After every stored change of `security.operators`, the service finds the rights of each open session again, against the groups its token showed when it connected, and tells the session with `session.rights`. A session that loses `operate` loses its calibration, identification or proof run as on a lost lease. A group joined after connecting counts from the next connection.
- **Why:** Taking an account off the list must take effect at once, not when that account's window happens to close its connection.
- **Instead of:** disconnecting a session whose rights shrink - whatever runs would break off.
- **Described in:** [ipc.md](ipc.md)

<a id="adr-0209"></a>
### ADR-0209 · A busy EC window as a busy source

*service*

- **Decided:** Besides a held bus, only a held EC window (NCT6683D, NCT6686D, NCT6687D) makes a source busy: the mainboard backend turns `HwError::Busy` into `BackendError::Busy`, `system.status` names the source `busy`, and the window shows its band "Hardwarezugang belegt" (Hardware access in use). A graphics driver call that does not return stays an access error and a stale read (ADR-0140).
- **Why:** The band's advice - end what holds the access - helps against another process at the EC. A hanging NVAPI or ADL call is the service's own, and the advice would send somebody looking for a process that is not there.
- **Described in:** [ipc.md](ipc.md)

<a id="adr-0210"></a>
### ADR-0210 · Windows and its power plan in system.info

*service*

- **Decided:** The service describes the Windows it runs on. `system.info` carries `windows` - edition, version, build, firmware type, Secure Boot, memory integrity, the vulnerable-driver blocklist, the boot - read once at start, and `power_plan` - plan, mode and the last hour's changes - followed while it runs. A change is announced (`system.changed`, the notice `power_plan_changed`) and marked in the processor page's charts. Nothing of it names a user or the machine.
- **Why:** The report answers the first question of every bug report itself, and a clock that jumps with Windows' power mode shows its reason where it is seen.
- **Instead of:** only the fixed facts, read once - leaving out exactly the power mode.
- **Described in:** [ipc.md](ipc.md)

<a id="adr-0211"></a>
### ADR-0211 · A report does not end a running calibration

*service*

- **Decided:** The window asks `diagnostics.report` - for the hardware report and the diagnostic bundle - over a second connection of its own, closed with the answer, a refusal or the time limit; every other question, the status and the frames stay on the first. For that time the account holds two of its eight connections.
- **Why:** A report can outlast the ten-second lease of a calibration, identification or proof run; on one connection it held back the requests that renew the lease, ending the run, and froze the readings. The lease keeps its guarantee: a fan returns to its curve when the window is gone.
- **Instead of:** a request in progress renewing the lease.
- **Described in:** [ipc.md](ipc.md)

<a id="adr-0212"></a>
### ADR-0212 · Who says that a curve's source is frozen

*service*

- **Decided:** The service judges every temperature a curve follows by the emergency rule's measure - unchanged for ten minutes while the processor's load swung by 20 points - and says it: `frozen` in `system.status`, the notices `curve_source_frozen` and `curve_source_moving`, and a mark in the window and `hwcockpit status` worded as what was seen ("steht seit 10 min, obwohl die Last schwankte" - still for 10 min although the load swung). The curve keeps following the value (ADR-0206).
- **Why:** "Why did the fan not speed up?" is asked afterwards, and only the service's judgement is in the log then. A reading in whole degrees can be still legitimately, hence a mark and not a failure.
- **Described in:** [ipc.md](ipc.md)

<a id="adr-0213"></a>
### ADR-0213 · How the dispatcher is searched for faults

*process*

- **Decided:** `dispatch` is searched by the property test `no_request_makes_the_dispatcher_panic`: every protocol method (`methods::ALL`, without `diagnostics.report`) and made-up names, parameters up to the frame's size, each answer within two seconds. It runs 256 cases at every `test.ps1` and 20 000 in the heavy CI workflow (`HWCOCKPIT_DISPATCH_CASES`).
- **Why:** Any account may send requests of up to 4 MiB, and a slow handler stalls the control loop until the watchdog hands every fan back. The test covers that without cutting `hwcockpitd` into a library or needing a nightly toolchain.
- **Instead of:** a libFuzzer target on `dispatch` - the next step should a fault slip past.
- **Described in:** [fuzzing.md](../06-quality/fuzzing.md)

<a id="adr-0214"></a>
### ADR-0214 · How a program delivers its own sensors

*service*

- **Decided:** A program names itself and its sensors (`external.register`) and delivers values (`external.push`) only once somebody with `operate` has allowed it; the approval (`api_clients`) knows it by its account and the name it gives itself. Its temperatures, speeds and flows are sensors `ext/<program>/<sensor>` that a curve may follow, never the emergency rule. Limits: 8 programs, 32 sensors each, one value per sensor and second, valid 5 to 300 s (30 s by default). Refusing answers only a waiting request; taking an approval back is `revoke` (changed in part by ADR-0270).
- **Why:** It builds ADR-0009, and one question per program tells a person that something feeds the curves that did not come with the machine.
- **Described in:** [functional.md](../01-requirements/functional.md), [hardware-matrix.md](../01-requirements/hardware-matrix.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md)

<a id="adr-0215"></a>
### ADR-0215 · What Windows reports of a graphics adapter

*hardware*

- **Decided:** From Windows' graphics kernel two more things are read. A card's limits: the temperature before damage becomes its reported maximum, so an NVIDIA card's heat warning asks 10 K below it, and the graphics page names where the card throttles; nought means not reported. And the NPU's load, from the compute-only adapters, as a sensor on the processor page. Temperature, fan and clocks stay with the vendor's interface (changes ADR-0121 in part).
- **Why:** NVAPI's highest temperature is a sensor's range, not a limit; the limit the driver states - 92 °C, throttling from 83 °C, on a GTX 1650 - is the real one, without a second vendor library.
- **Described in:** [ipc.md](ipc.md), [cpu.md](../03-hardware/cpu.md), [gpu-nvidia.md](../03-hardware/gpu-nvidia.md), [nvidia-highest-temperature.md](../03-hardware/nvidia-highest-temperature.md), [curve-editor.md](../04-design/curve-editor.md), [hardware-and-command-palette.md](../04-design/hardware-and-command-palette.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0216"></a>
### ADR-0216 · A drive's activity and its read and write rates

*hardware*

- **Decided:** Each drive has three sensors - `storage/N/load/activity`, `storage/N/throughput/read` and `storage/N/throughput/write` - from `IOCTL_DISK_PERFORMANCE` on a handle opened for queries alone, the difference of two answers each cycle. A hard disk is counted only while Windows says it runs. They are no curve source; curves still follow temperatures (changes ADR-0033 in part).
- **Why:** HardwareCockpit keeps a history: a drive's temperature beside what it was doing shows afterwards whether work or warm air heated it. Whether a curve may follow a load is a question for every load, not for drives.
- **Described in:** [functional.md](../01-requirements/functional.md), [hardware-matrix.md](../01-requirements/hardware-matrix.md), [storage-memory-network.md](../03-hardware/storage-memory-network.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0217"></a>
### ADR-0217 · The memory's timings are not read by the service

*hardware*

- **Decided:** The running service does not read the memory controller's clock and timings; they stay in the detailed report, behind its check box for extended registers (ADR-0187). A fixed list of registers that a public document describes field by field may be read by the service once such documents exist for the newer processors - by a new ADR.
- **Why:** Today that would show timings on one generation only (Ivy Bridge: 11-13-13-31 read on a Core i7-3770K, as its datasheet describes) at the cost of a path in the service; decoding newer processors without their document is guessing, and a wrong timing is worse than none.
- **Described in:** [intel-documents.md](../03-hardware/intel-documents.md)

<a id="adr-0218"></a>
### ADR-0218 · The window is built with egui

*window*

- **Decided:** The window and the tray are one Rust program, `hwcockpit-ui`, drawn with egui (egui-winit, egui-wgpu; pinned, now 0.38, each update a change of its own) on wgpu's OpenGL backend by default. It calls the protocol, the engine and the configuration rather than copying them, and one catalogue holds its German and English words. A screen reader reaches it through AccessKit; contrast themes and reduced motion are followed. Closed to the tray it gives up window and renderer, under 64 MB. Tests hold its drawing to kept pictures, against a made-up service (feature `mock`) that never ships.
- **Why:** Everything the window talks about is Rust already, so one language serves the whole product, and the curve editor previews and refuses what the engine and the configuration do. Measured: 76-94 MB open on OpenGL, curve points dragged at 60 frames a second, at most 58.6 MB in the tray.
- **Described in:** [components.md](components.md), [overview.md](overview.md), [project-overview.md](project-overview.md), [security-model.md](security-model.md), [design-system.md](../04-design/design-system.md), [hardware-and-command-palette.md](../04-design/hardware-and-command-palette.md), [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md), [conventions.md](../05-development/conventions.md), [rust-guidelines.md](../05-development/rust-guidelines.md), [test-strategy.md](../06-quality/test-strategy.md), [ui-tests.md](../06-quality/ui-tests.md)

<a id="adr-0219"></a>
### ADR-0219 · The setup package is an NSIS script of the project's own

*process*

- **Decided:** The installer is `crates/hwcockpit-ui/windows/installer.nsi`, kept in the repository with its German and English strings and compiled by `makensis` from `scripts/build-installer.ps1`. It installs per machine; its start-menu shortcut carries the window's `AppUserModelID`, so notifications appear under HardwareCockpit's name. A press in the notification centre, left open by this decision, is answered by a COM activator (changed in part by ADR-0245).
- **Why:** With no generator left, everything the installer says and does stays in the repository, and only an installer can give the shortcut its name.
- **Instead of:** another generator whose template decides what the installer says.
- **Described in:** [project-overview.md](project-overview.md), [build.md](../05-development/build.md), [installer.md](../07-operations/installer.md), [release-process.md](../07-operations/release-process.md)

<a id="adr-0220"></a>
### ADR-0220 · The bus locks are SYSTEM's and the administrators'

*hardware*

- **Decided:** Every bus lock HardwareCockpit creates (ISA, PCI, SMBus, EC) grants access to SYSTEM and the administrators only (`D:(A;;0x001F0001;;;SY)(A;;0x001F0001;;;BA)`). A lock found already made is opened as before and said once in the log. Where a lock a taken-over output needs is held beyond the watchdog's patience, the high alarm `bus_held` is raised, with a notification and an event-log entry (changes ADR-0101 in part).
- **Why:** With access for everyone, any account could wait on a lock once and never release it, freezing every taken-over output at its last duty - 0 % included - since writes, hand-back and full speed all need it. Only SYSTEM and the administrators can use the bus through PawnIO anyway.
- **Instead of:** going around the lock after a deadline - it would hit another process's registers.
- **Described in:** [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md)

<a id="adr-0221"></a>
### ADR-0221 · A data directory the service could not secure is not written

*service*

- **Decided:** Before anything is written, the data directory is repaired: a link in its place is removed as a link, a folder another account made is moved aside whole (`HardwareCockpit.untrusted-<time>-<hex>`), and either is made afresh. Where the root, `state\` or `backups\` still cannot be made the service's own, the run only reads - nothing written there, nothing taken over - and says why, in the event log too. Writers take their folder from what was secured. What such a run believes is changed in part by ADR-0260.
- **Why:** Any account may create `%ProgramData%\HardwareCockpit` first, as a junction; SYSTEM's writes would land where it chose, a known way to raise one's rights. Without a safe place for `restore.json` nothing may be taken over (AGENTS.md, rule 1).
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [first-run-setup.md](../04-design/first-run-setup.md)

<a id="adr-0222"></a>
### ADR-0222 · Uninstalling where the data directory is not the service's own

*service*

- **Decided:** In a run that only reads (ADR-0221), a saved state from an earlier boot counts as nothing to hand back, so `--uninstall` goes through; one that cannot be believed - also one in a folder that is not the service's own (ADR-0260) - ends it with code 10, and the uninstaller stops and says why. Code 11 means removed, but the data directory was not the service's own: `%ProgramData%\HardwareCockpit` stays even with the delete box ticked (changes ADR-0195 in part).
- **Why:** A file from an earlier boot names nothing still driven. And `RMDir /r` deletes what a junction inside the folder points to (measured with makensis 3.11), so a folder another account holds is never deleted with administrator rights.
- **Described in:** [components.md](components.md), [security-model.md](security-model.md), [installer.md](../07-operations/installer.md), [support.md](../07-operations/support.md)

<a id="adr-0223"></a>
### ADR-0223 · When an output taken over can no longer be driven

*service*

- **Decided:** Three cases end in a state that is said:
  - **Writes keep failing** (not for a held bus, a sleep or a stall) for the watchdog's patience: the output is handed back to its firmware, else run at 100 % with the hand-back asked again, and stays given up (`undriveable`) until `controls.reclaim`.
  - **The emergency rule has no source** for 30 s: every output the plan drives goes back to its firmware - one without an automatic of its own runs at full - and is taken over again after 30 s of readings.
  - **`restore.json` cannot be read at the start:** nothing is taken over; a person with `manage` may run every output at full without a saved state (`controls.full`), the one exception to rule 1. A damaged file last written before the boot is set aside instead (changed in part by ADR-0239).

  Each is an alarm or state in `system.status`, with a notification and an event-log entry.
- **Why:** In each case a fan stood where it was last left - at nought, where a curve let it rest - unregulated, and nobody was told. The answers extend ADR-0078's "hand back, else full" and ADR-0059's "hand back without a source" to the cases they did not reach.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [gpu-nvidia.md](../03-hardware/gpu-nvidia.md), [usb-devices.md](../03-hardware/usb-devices.md)

<a id="adr-0224"></a>
### ADR-0224 · No file sensors; readings from outside come over the pipe

*service*

- **Decided:** There are no file sensors (F-023 dropped) and no folder any account may write to: a reading from outside arrives only from a program allowed under ADR-0214, bound to its account. A configuration still naming `file/<name>` is loaded with the warning `file_sensor_gone`; such a reference has no reading, and an output following it takes its error behaviour (replaces ADR-0009 in part).
- **Why:** Any account without rights could create a used sensor's file first and steer fans by it, or crowd it out with 32 earlier names. The pipe already names the program and its account.
- **Instead of:** binding each file sensor to the account that first wrote it.
- **Described in:** [functional.md](../01-requirements/functional.md), [hardware-matrix.md](../01-requirements/hardware-matrix.md), [data-model.md](data-model.md), [overview.md](overview.md), [security-model.md](security-model.md), [information-architecture.md](../04-design/information-architecture.md), [installer.md](../07-operations/installer.md)

<a id="adr-0225"></a>
### ADR-0225 · Who may lower the cooling, and what reading shows of accounts

*service*

- **Decided:** Three lines:
  - A fan with the role "CPU" on a mainboard header stands still only where "Darf stillstehen (0 %)" (May stand still) is ticked; undecided keeps it at its running floor (ADR-0198).
  - Taking the role "Pumpe" (Pump) off, setting `pump_ruled_out` and allowing an output to stand still take `manage`, as does lowering a pump's or kept-turning fan's minimum or stop threshold (changed in part by ADR-0251); an import without `manage` keeps them as they stood.
  - To a session without `operate`, `config.get` and `api.consents.list` answer the operators' SIDs and other accounts empty, naming what was withheld.
- **Why:** Each draws a line an accepted decision drew in words: a pump is never stopped by accident (ADR-0019), hardware limits take `manage` (ADR-0006), accounts are not shown to whoever merely reads (ADR-0203). Otherwise any program in an administrator's session could stop the pump in two changes, without a prompt.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [curve-editor.md](../04-design/curve-editor.md), [first-run-setup.md](../04-design/first-run-setup.md)

<a id="adr-0226"></a>
### ADR-0226 · What of the window does not depend on egui

*process*

- **Decided:** What of the window needs no drawing lives in `hwcockpit-ui-core`, a crate without egui: the pipe to the service (`bridge.rs`), the requests typed by the protocol's methods (`requests.rs`), a wake function in place of the event loop's proxy, the logic of calibration and proof runs, and choices not yet acted on that must outlast a window closed to the tray. `hwcockpit-ui` keeps the drawing (changes ADR-0152 in part).
- **Why:** The compiler keeps egui out: a wrong request is a compile error, a page's logic can be tested without a renderer, and the cut was still a move of files.
- **Instead of:** the same line inside `hwcockpit-ui`, held by a test.
- **Described in:** [components.md](components.md), [overview.md](overview.md), [project-overview.md](project-overview.md), [conventions.md](../05-development/conventions.md)

<a id="adr-0227"></a>
### ADR-0227 · The release chain - signing, update check, upgrade, reporting

*process*

- **Decided:** Four parts of the way from a build to a machine:
  - a package for others is built with `scripts/build-installer.ps1 -Release`: refused on a changed tree, signed and every signature checked with `signtool verify /pa` where a certificate is named, built unsigned and said so otherwise (changed in part by ADR-0274; more refusals by ADR-0261, ADR-0273);
  - no update check before 1.0;
  - an update keeps the previous programs as `*.previous` and puts them back where the new service cannot be set up; an older package asks first, "Nein" (No) the default;
  - `SECURITY.md`, and a CycloneDX list of contents named in `SHA256SUMS`; a hosted release run that attests the build is planned for the move to GitHub.
- **Why:** Nothing told a package for one's own machine from one passed on; now the build holds the difference. A failed upgrade must not end regulation, and a downgrade, which can seal a newer configuration (ADR-0231), becomes a choice.
- **Instead of:** an update check that downloads and starts the installer - a path to elevation from the window.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [components.md](components.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [overview.md](overview.md), [security-model.md](security-model.md), [build.md](../05-development/build.md), [security-concept.md](../06-quality/security-concept.md), [installer.md](../07-operations/installer.md), [release-process.md](../07-operations/release-process.md), [updates.md](../07-operations/updates.md)

<a id="adr-0228"></a>
### ADR-0228 · Where the devices' places are kept, and what an ambiguous device gets

*service*

- **Decided:**
  - Device places - drives, interfaces, graphics adapters - and the board are kept in `state\places.json`, written atomically without revision or backup, not in the configuration (replacing that part of ADR-0033 and ADR-0035).
  - An import whose file names another board asks first (`foreign_board`).
  - Two NVIDIA cards of one model are told apart by their PCI bus; where that fails, their outputs are `unassigned` and driven by no curve until someone says which is which - that answer is not built yet.
  - Every Super I/O chip with a map is bound, a second of one model as `lpc/<model>-1`.
- **Why:** A drive coming or going wrote a revision and a backup, crowding out the person's own. A place given afresh is an invented one: better a curve on no card than on the wrong one. The board anchors what a pump hangs on.
- **Described in:** [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [gpu-nvidia.md](../03-hardware/gpu-nvidia.md), [storage-memory-network.md](../03-hardware/storage-memory-network.md), [super-io.md](../03-hardware/super-io.md), [release-process.md](../07-operations/release-process.md)

<a id="adr-0229"></a>
### ADR-0229 · Vendor libraries and a crash of the service - measured first

*service*

- **Decided:** The graphics vendors' libraries stay in the service, although an access violation inside one ends the process past every panic net. First measured: how long a killed service takes to hand back or regulate every output again, whether an NVIDIA card keeps a manual cooler policy once the process died, and whether a log shows such a crash. A separate reading process, with its own ADR, follows only on a gap over 5 s or either finding.
- **Why:** The gap was found in principle, not as a crash; a second process is a cost against a risk nobody had measured.
- **Planned:** not built yet.
- **State:** decided, not built yet: no measurement is made.

<a id="adr-0230"></a>
### ADR-0230 · The desktop functions in `hwcockpit-platform`

*process*

- **Decided:** `hwcockpit-platform` stays one crate in two parts: what the window and the command line need of the desktop - notifications, file dialogs, appearance, language, icon, autostart, the elevated start - lives under `hwcockpit_platform::desktop`, and a test fails where the service's sources name it.
- **Why:** The linker already keeps the window's code out of the service; what was missing is a line a reviewer of the service's `unsafe` code can see, drawn without a third crate that allows `unsafe` (ADR-0012).
- **Instead of:** a crate `hwcockpit-desktop`; Cargo features, which one build command switches on together.
- **Described in:** [components.md](components.md)

<a id="adr-0231"></a>
### ADR-0231 · A configuration written by a newer version

*service*

- **Decided:** A `config.json` of a newer format drives nothing: the service seals it with the code `too_new`. Before every migration the newer service keeps the old file as `config.v<N>.json`, never pruned while it is the newest of its format, and the older service offers to put it back, with a backup's right (ADR-0069). The format stays 1 until the first release.
- **Why:** A file this build does not fully understand must drive nothing (`deny_unknown_fields`); but a downgrade is no damage, and needs a way back the backups cannot prune.
- **Instead of:** reading a newer file as far as understood - the field skipped may be a floor.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [installer.md](../07-operations/installer.md), [release-process.md](../07-operations/release-process.md), [updates.md](../07-operations/updates.md)

<a id="adr-0232"></a>
### ADR-0232 · A machine-readable description of the protocol

*service*

- **Decided:** Programs read the pipe's protocol from an OpenRPC document, `crates/hwcockpit-ipc/openrpc.json` - every method with its right, parameters and result, a JSON schema per message -, generated from the table `methods!` and `schemars` derives (feature `schema`) and held to the types by a test. From 1.0 a test compares it with the last release's and fails on what an older client could not read.
- **Why:** The table already described the protocol inside the build; let out, it lets others generate a client and makes ADR-0086's no-break promise a check of the build.
- **Instead of:** a schema written by hand, which drifts.
- **Described in:** [components.md](components.md), [ipc.md](ipc.md)

<a id="adr-0233"></a>
### ADR-0233 · A panic in the service's body is a stop with code 3

*service*

- **Decided:** `run_as_service` runs `serve` inside `catch_unwind`: a panic in the start or the clean stop hands back through the armed machine, if there is one, keeps `state\restore.json`, and ends as a stop with `ERROR_SERVICE_SPECIFIC_ERROR` and code 3, which the recovery actions restart. `service_main` and the control handler still abort (changes ADR-0052 and ADR-0089 in part).
- **Why:** The body knows what is held and how to hand it back; a panic anywhere in `serve` then ends as one in the loop does, and Windows records the service's own stop rather than a vanished process.
- **Instead of:** a guard in the platform's `service_main`, which cannot hand anything back.
- **Described in:** [security-model.md](security-model.md), [installer.md](../07-operations/installer.md)

<a id="adr-0234"></a>
### ADR-0234 · PawnIOLib is loaded only with its publisher's signature

*hardware*

- **Decided:** Before `LoadLibraryExW` the service holds `PawnIOLib.dll` against change and asks `WinVerifyTrust` - no UI, revocation from the cache alone, no network - whether its Authenticode signature holds and matches what `pawnio/signature.rs` pins (four parts, ADR-0266). A refused library counts as no driver: mainboard fans stay with the firmware, and the window says why (ADR-0269; revocation: ADR-0238).
- **Why:** The library runs as LocalSystem in the one process that writes to hardware; a folder's rights are not enough to trust it, and a warning after the load protects nothing.
- **Instead of:** loading it and warning.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [pawnio.md](../03-hardware/pawnio.md), [installer.md](../07-operations/installer.md)

<a id="adr-0235"></a>
### ADR-0235 · The service's log writes detail on a thread of its own

*service*

- **Decided:** Warnings, errors, the panic report and the audit are written at once by the thread that says them; `info` to `trace` go through a bounded queue to a writer thread, into the same capped file. A full queue drops lines, and a later warning says how many; an exit with code 3 does not wait for the queue.
- **Why:** The many lines held the loop and the callbacks at a stalling disk - at `debug` long enough for the watchdog -, while the lines that explain a stop must be on disk before `process::exit`.
- **Instead of:** everything asynchronous with a flush before exit - the flush waits on the disk that may be the cause.
- **Described in:** [overview.md](overview.md), [support.md](../07-operations/support.md)

<a id="adr-0236"></a>
### ADR-0236 · USB outputs are written by a thread per device

*service*

- **Decided:** Each written USB device - the Arctic controller, the MSI CoreLiquid coolers, the Kraken X - has a writer thread that owns its HID link (`usb/outputs/writer.rs`), the pattern of ADR-0175. A write leaves the latest duty in a mailbox; its error returns with the next write. A hand-back waits for the thread until a deadline and is `Pending` past it, the saved state kept; several devices share one deadline.
- **Why:** The code's own waits - about 2.5 s for an MSI write - add up past the watchdog's three seconds and the 1.5 s before sleep, all under the hardware lock; a budget per pass cannot split one write.
- **Described in:** [security-model.md](security-model.md), [usb-devices.md](../03-hardware/usb-devices.md)

<a id="adr-0237"></a>
### ADR-0237 · Uninstalling a service whose program is missing

*process*

- **Decided:** Where `hwcockpit-service.exe` is missing but the service registered, the uninstaller deregisters it itself - `sc.exe delete`, the event source removed, the data folder kept - only if the service is stopped and no state file is from this boot: `restore.json` absent, or its `boot_counter` not the system's `BootId`. Otherwise it stops and names both ways out: install again, or restart and repeat (changes ADR-0040 in part).
- **Why:** After a restart the firmware has every register back and the registration drives nothing; within the boot, only the program could still hand back what the state file names.
- **Described in:** [security-model.md](security-model.md), [installer.md](../07-operations/installer.md)

<a id="adr-0238"></a>
### ADR-0238 · A revocation Windows could not check does not refuse PawnIOLib

*hardware*

- **Decided:** `CERT_E_REVOCATION_FAILURE` from `WinVerifyTrust` - the revocation could not be checked from the cache - lets `PawnIOLib.dll` load where everything else matches the pin, and the log says so; every other failure still refuses (changes ADR-0234 in part).
- **Why:** The check keeps a planted library out; a signature by the pinned publisher, valid in every other respect, is not one, and a machine that was merely offline should not lose its fans' regulation. Accepted: a withdrawn certificate is noticed only once the cache knows of it.
- **Described in:** [ipc.md](ipc.md), [security-model.md](security-model.md), [pawnio.md](../03-hardware/pawnio.md)

<a id="adr-0239"></a>
### ADR-0239 · A damaged state file from before the boot is set aside

*service*

- **Decided:** A damaged `state\restore.json` last written before the current boot began is set aside as `restore.json.stale-<seconds>` with a warning of its own, and the start goes on. One from this boot, or one whose times cannot be read, still stops regulation for that run (changes ADR-0223 in part).
- **Why:** ADR-0223 holds back because a crashed run of this boot may have left outputs taken over; a file from before the boot cannot have, since the restart gave them back. Otherwise one damaged file silenced regulation for good.
- **Described in:** [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [installer.md](../07-operations/installer.md)

<a id="adr-0240"></a>
### ADR-0240 · The language of the command line

*window*

- **Decided:** The command line speaks German or English: `HWCOCKPIT_LANG` set to `de` or `en` wins; otherwise the window's chosen language, then the installer's, then the Windows display language - the window's own chain (ADR-0107). Other values are ignored; every text exists in both catalogues.
- **Why:** One language per account, whichever part speaks; and a script or a bug report can fix the language it reads without touching the window's.
- **Instead of:** a `--lang` switch, which every command would have to parse.
- **Described in:** [components.md](components.md), [conventions.md](../05-development/conventions.md)

<a id="adr-0241"></a>
### ADR-0241 · The system state shows the outputs in trouble

*window*

- **Decided:** The overview's system state draws, before the held outputs, a card for every output in trouble - `blind`, `implausible`, `foreign`, `undriveable`, `source_lost`, `all_full` - with who drives it now, the reason, since when, and its open alarm with "Quittieren" (Acknowledge). Outputs left to the board by choice stay off it; a held card with an open alarm is marked (changes ADR-0165 in part).
- **Why:** The window shows at every moment who drives the hardware, and a deviation belongs at its object; the normal state stays calm.
- **Instead of:** a card for every writable output - idle cards as noise.
- **Described in:** [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0242"></a>
### ADR-0242 · The curve editor asks after a store only where it is heard

*window*

- **Decided:** The curve editor asks "Behalten" or "Zurücknehmen" (Keep, Take back) after a store only where the curve moves an output now - an output of the running profile follows it and regulation is not with the BIOS -, by the test the page "Ausgänge" (Outputs) uses; otherwise a receipt says why it does not act yet. A take-back leaves the edit one redo away (changes ADR-0038 in part).
- **Why:** A question after every store is answered unread and protects nothing; it belongs where a fan can be heard, by one rule for both pages.
- **Described in:** [curve-editor.md](../04-design/curve-editor.md), [design-system.md](../04-design/design-system.md)

<a id="adr-0243"></a>
### ADR-0243 · The curve editor's draft follows what is stored elsewhere

*window*

- **Decided:** A revision stored elsewhere is merged into the editor's draft by part: what the draft has not changed - the active profile, outputs' settings, untouched curves - is taken in, and only a curve or setting changed on both sides is a conflict, said at that curve. "Neu laden" (Reload) asks first and leaves an undo step. Curves and assignments are drafted; an output's own values are stored at once.
- **Why:** Drafts were lost because the window's own stores - a profile switched in the tray, a change on an output - were treated as strangers.
- **Instead of:** one draft for the whole window, losing the immediate sound of a change on an output.
- **Described in:** [ipc.md](ipc.md), [overview.md](overview.md), [curve-editor.md](../04-design/curve-editor.md), [design-system.md](../04-design/design-system.md)

<a id="adr-0244"></a>
### ADR-0244 · "Alles ans BIOS" behaves the same from every place

*window*

- **Decided:** "Alles ans BIOS" (Everything to the BIOS) hands every output to its firmware at one press, without a question, from the window, the palette and the tray alike. A receipt - a toast, or a Windows notification from the tray - offers "Regelung wieder aufnehmen" (Resume regulation), and a failure is said the same way (changes ADR-0038 in part).
- **Why:** The command leads into the safe state (NF-001) and is undone with one press; a question costs time exactly when someone hurries, and the receipt covers a slip.
- **Described in:** [functional.md](../01-requirements/functional.md), [design-system.md](../04-design/design-system.md), [hardware-and-command-palette.md](../04-design/hardware-and-command-palette.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0245"></a>
### ADR-0245 · Urgent notifications are heard and open the alarms

*window*

- **Decided:** The notifications for the emergency rule and for an alarm of high priority sound with Windows' default sound and stay long; the one for a lost service stays silent and short. A press in the notification centre reaches the window through a COM activator the installer registers (`desktop/activator.rs`) and opens the header's alarm list while an alarm is open, the Events page otherwise (changes ADR-0106 and ADR-0219 in part).
- **Why:** These occasions mean the machine is not protected as configured and must not be missed for looking late. A COM activator is Windows' documented way and cannot be started from a link.
- **Instead of:** a `hwcockpit:` protocol, which any web page could start.
- **Described in:** [functional.md](../01-requirements/functional.md), [components.md](components.md), [ipc.md](ipc.md), [project-overview.md](project-overview.md), [security-model.md](security-model.md), [design-principles.md](../04-design/design-principles.md), [information-architecture.md](../04-design/information-architecture.md), [installer.md](../07-operations/installer.md), [release-process.md](../07-operations/release-process.md)

<a id="adr-0246"></a>
### ADR-0246 · Accessibility as a requirement

*window*

- **Decided:** NF-013, a "Should": the window meets WCAG 2.2 level AA as WCAG2ICT applies it to software, and EN 301 549 chapter 11, with 2.2.2 excepted for the live readings. Automated sweeps check what they can, a screen-reader pass follows a written list before a release, and known gaps stand in `06-quality/accessibility.md`; two of them - keys for scrolling boxes, slider actions - are a Must before the first release.
- **Why:** The window was close to AA, its gaps known; a Must throughout would have made the list a release blocker before their order was decided.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [design-system.md](../04-design/design-system.md), [accessibility.md](../06-quality/accessibility.md), [screen-reader-check.md](../06-quality/screen-reader-check.md), [ui-tests.md](../06-quality/ui-tests.md), [release-process.md](../07-operations/release-process.md)

<a id="adr-0247"></a>
### ADR-0247 · Switching profiles by a condition

*service*

- **Decided:** After 1.0 (ADR-0110), the service switches profiles by ordered rules on a running program (by its file name), a time of day or the power source; the first rule that applies wins, a default profile otherwise. A manual switch holds until a condition next changes, and the window says why a profile runs ("automatisch, weil game.exe läuft": automatic, because game.exe runs).
- **Why:** These cover the usual cases - a game, the night, a battery; only the service switches alike for every account and with nobody logged on.
- **Instead of:** a temperature condition, which would fight the curves.
- **Planned:** not built yet.
- **State:** decided, not built yet.

<a id="adr-0248"></a>
### ADR-0248 · One run of the service at a time

*service*

- **Decided:** Every run that may drive or hand back a fan - the service, `--console`, `--rehearse`, `--restore-only`, `--uninstall` - takes the mutex `Global\HardwareCockpit.Service` (SYSTEM and administrators only) before it reads the configuration, and holds it to its end. A second service or console run ends at once with code 13; `--restore-only` and `--uninstall` wait up to 10 s, and the lock of a holder that died is taken over.
- **Why:** The pipe's first instance came too late: a second run had already adopted the state file and drove the same fans as a foreign writer.
- **Instead of:** `--restore-only` refusing, which would give up a recovery started a moment early.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [components.md](components.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [setup.md](../05-development/setup.md), [installer.md](../07-operations/installer.md), [support.md](../07-operations/support.md)

<a id="adr-0249"></a>
### ADR-0249 · The DLL search path is System32 alone

*process*

- **Decided:** `restrict_dll_search` sets the default DLL search of all three programs to `LOAD_LIBRARY_SEARCH_SYSTEM32` alone; their own folder is not searched, and a DLL of HardwareCockpit's own, should one ever ship, is loaded by its full path.
- **Why:** With its folder in the flags, Windows searches a program's folder before System32, so an elevated `--diagnose` started from a downloads folder would load a DLL planted beside it; nothing is loaded from there anyway.
- **Described in:** [security-model.md](security-model.md)

<a id="adr-0250"></a>
### ADR-0250 · A blind curve on an output without an automatic of its own

*service*

- **Decided:** A curve without a valid reading for three seconds, on an output with no automatic of its own (`no_firmware_automatic`, the USB devices' outputs), runs that output at 100 % until readings return, in place of the hand-back; a fixed duty stored for it still wins (changes ADR-0025 in part).
- **Why:** Its hand-back would send the duty it was found at, which knows nothing of the heat; ADR-0223 answered the same question for the emergency rule's lost source with full.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [usb-devices.md](../03-hardware/usb-devices.md), [curve-editor.md](../04-design/curve-editor.md)

<a id="adr-0251"></a>
### ADR-0251 · Who may lower the floor of a pump or of a fan kept turning

*service*

- **Decided:** On a pump, or an output that may not stand still, lowering "Minimum" or "Stopp" (Stop) below the duty it is held at takes `manage`, judged from the files alone; raising or keeping it stays with `operate`, and a calibration's stored thresholds are not judged. An import without `manage` keeps the floor in force. The window does it through the elevated command line (ADR-0263) (changes ADR-0225 in part).
- **Why:** ADR-0225 guarded the role and standing still, but the numbers that make the same floor let any program in an administrator's session make a pump crawl without a prompt.
- **Instead of:** free down to 60 % and 30 % - chosen numbers as a rights boundary.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [ipc.md](ipc.md), [security-model.md](security-model.md)

<a id="adr-0252"></a>
### ADR-0252 · A pump or an output without a speed signal on an unproven chip

*hardware*

- **Decided:** On a chip written unproven and without a proof on this board, a pump and an output without a speed sensor stay with the board's regulation, the control page saying why, until a proof run has passed on one of that chip's fan outputs on this machine, or someone with `manage` has consented for that output; consents are kept per output in `state\proven.json` (changes ADR-0173 in part).
- **Why:** On these outputs nothing sees a wrong map: no calibration can run, many families' read-back reads the register just written, some self-checks cannot fail - and a pump on a wrong register is the serious case.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [non-functional.md](../01-requirements/non-functional.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md)

<a id="adr-0253"></a>
### ADR-0253 · An emergency rule for the graphics card and the drives

*service*

- **Decided:** Beside the processor's rule, each graphics card and each drive has a rule of its own that takes every regulated output to full (changes ADR-0020 and ADR-0039 in part):
  - a card at `TemperatureWarning`, else `TemperatureMax` less 10 K, else 85 °C; a processor's graphics have none;
  - a drive at the warning temperature it reports, else 55 °C for a hard disk and 70 °C for one that does not spin; a removable medium has none;
  - out 10 K below the entry, in after ten seconds of readings; a missing reading neither enters, holds nor hands back;
  - warnings at save for 0 % set by hand, a flat curve at 0 % and an offset that takes a curve to 0 % in the heat; the window names what no rule watches (NF-014).
- **Why:** Case fans stayed quiet while a card or an NVMe drive heated under a cool processor. The device knows where its trouble starts, and its limit was already read.
- **Instead of:** fixed figures alone - a card built for 90 °C would take every fan to full in an ordinary game.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [gpu-nvidia.md](../03-hardware/gpu-nvidia.md), [nvidia-highest-temperature.md](../03-hardware/nvidia-highest-temperature.md), [curve-editor.md](../04-design/curve-editor.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0254"></a>
### ADR-0254 · The Arctic controller's channels are handed back at 50 % at least

*service*

- **Decided:** At every hand-back, before sleep included, a channel of the Arctic fan controller returns to the duty it was found at, but to 50 % at least (`ARCTIC_HAND_BACK_FLOOR`); the saved state keeps the duty as found. A deliberate exception to AGENTS.md rule 1 (changes ADR-0182 in part).
- **Why:** The Arctic regulates nothing itself: its found duty follows no temperature, may be nought after a loss of power, and stays. Rule 1 means "as safe as found"; 50 % turns nearly every fan without the noise of full speed.
- **Instead of:** 100 % at every end - loud where the found duty served.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [usb-devices.md](../03-hardware/usb-devices.md)

<a id="adr-0255"></a>
### ADR-0255 · A pump or the processor's fan that stands while driven

*service*

- **Decided:** While a pump, or a fan with the role CPU, stands although driven - `pump_stopped`, or `fan_stopped` at high priority -, every output the active profile regulates runs at 100 %, the standing one included, until the alarm clears (reason `stall_full`). A fan started from standstill that shows no speed 20 s later raises its alarm even below its start threshold (changes ADR-0105 in part).
- **Why:** These two heat something at once when they stand; a notification asks a person, full speed acts while nobody is there. The alarm's own condition triggers it, with no figure of its own.
- **Described in:** [functional.md](../01-requirements/functional.md), [ipc.md](ipc.md), [security-model.md](security-model.md)

<a id="adr-0256"></a>
### ADR-0256 · A watchdog from the moment an output is adopted

*service*

- **Decided:** Where a run adopts outputs an earlier run of this boot left driven, a watch runs until the control loop's first pass; past 7 s it does what the watchdog does - the adopted outputs back to their firmware, at full where refused, with the hardware lock free; the process ended with code 3 with the lock held.
- **Why:** The watchdog starts just before the loop, so that a bus wait is not taken for a hang; until then adopted fans stood unwatched at a dead run's duty, nought included, and a hang in a hardware call never ended the process. 7 s exceeds NF-008's three seconds plus the watchdog's shortest stall.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [support.md](../07-operations/support.md)

<a id="adr-0257"></a>
### ADR-0257 · The hold time does not keep a fan from a clear request

*service*

- **Decided:** A fan that may stand still and stopped within its hold time starts at once, with its kick, when its curve asks for 50 % or more (`CLEAR_REQUEST`); below that the hold works as before, and the hold before a stop is unchanged (changes ADR-0205 in part).
- **Why:** The hold is against a fan cycling on its stop threshold, not against a sudden load - a fan just stopped stood out its hold while its curve asked for 70 %. A fixed figure needs no calibration and lies above the 40 % taken as an uncalibrated fan's start.
- **Described in:** [data-model.md](data-model.md), [curve-editor.md](../04-design/curve-editor.md)

<a id="adr-0258"></a>
### ADR-0258 · A missing reading pauses the emergency rule's hold

*service*

- **Decided:** The emergency rule's ten-second hold counts seconds of readings: a pass without a valid reading neither adds nor resets, a reading below the threshold resets, and a silence as long as the lost-source grace (30 s) starts it again (changes ADR-0020 in part).
- **Why:** Reset by every gap, the hold let a source that drops a reading every few seconds - passes of up to 4.6 s under full load were measured (ADR-0141) - keep the rule out on a hot processor. A missing reading says nothing about the temperature.
- **Instead of:** a missing reading counted as hot - a dropout would take a cool machine's fans to full.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [security-model.md](security-model.md)

<a id="adr-0259"></a>
### ADR-0259 · The watchdog at the control loop's priority

*service*

- **Decided:** Proposed: the watchdog's thread runs one step above normal priority, like the control loop and the emergency rule's source, through a third named function in `crates/hwcockpit-platform/src/pace.rs`. First the load measurement of ADR-0141 is repeated, recording how late the watchdog looks with and without the step.
- **Why:** A safeguard starved by the load it guards against is weaker than it looks: under full load, threads at ordinary priority had passes of up to 5.2 s, while the raised loop strayed 66 ms at most.
- **Planned:** not built yet.
- **State:** Proposed, not decided.

<a id="adr-0260"></a>
### ADR-0260 · What a run without a data directory of its own believes

*service*

- **Decided:** A data directory that refuses SYSTEM a look at its owner is moved aside, under a name nobody can guess. A run whose data directory is still not its own believes a file only where that directory and the sub-folder holding it are owned by SYSTEM or the administrators and are no links; otherwise it runs on the defaults and adopts no saved state, and `--restore-only` and `--uninstall` end with code 10 (changes ADR-0221 and ADR-0222 in part).
- **Why:** A file that passes its owner check can be moved into a folder another account made, and would steer the chip's registers and the rights. Believing nothing would strand fans where only the service's own folder failed to be secured.
- **Described in:** [data-model.md](data-model.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [support.md](../07-operations/support.md)

<a id="adr-0261"></a>
### ADR-0261 · A release waits for the advisories

*process*

- **Decided:** `-Release` of the setup package and of the diagnostic bundle refuses while `cargo deny check advisories`, against a freshly fetched database, names an advisory no exception lets through. The exceptions stand in `scripts/advisories.ps1`, each with its RUSTSEC number, a reason and a last day at most 90 days on; those that held are written beside the package and named in `SHA256SUMS`. CI stays non-blocking.
- **Why:** CI must not fail on what no commit can fix; the moment a package leaves for others is where a known advisory gets looked at.
- **Instead of:** ignoring it in `deny.toml`, which silences CI too.
- **Described in:** [security-model.md](security-model.md), [release-process.md](../07-operations/release-process.md), [support.md](../07-operations/support.md)

<a id="adr-0262"></a>
### ADR-0262 · Consenting to a chip and proving a family take manage

*service*

- **Decided:** `controls.consent` - a chip's first takeover behind an EC window, and the per-output consents of ADR-0252 - and `proof.start` on a family or model no proof has passed on take `manage` instead of `operate`; without it the window starts `hwcockpit-cli consent` or `prove` elevated, one UAC prompt. Proofs of proven models, cancelling, identifying and calibrating stay with `operate`, and earlier consents stay given.
- **Why:** `operate` reaches every program in an administrator's session without a prompt, while merely reading the embedded controller already took `manage` - the stronger right guarded the smaller risk.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [ipc.md](ipc.md), [security-model.md](security-model.md)

<a id="adr-0263"></a>
### ADR-0263 · The floors are changed by the command line, not by an elevated window

*window*

- **Decided:** A floor change that takes `manage` (ADR-0225, ADR-0251) is made by `hwcockpit-cli floor <output> <change>`, a closed set of one-field changes - `pump off`, `no-pump`, `may-stand`, `minimum <percent>`, `stop <percent|none>` - against the revision it read. The window keeps the fields editable and starts the verb elevated, one UAC prompt per change, and never restarts itself elevated.
- **Why:** An elevated window runs its file dialogs, preferences, log and autostart writer with an administrator's token for a few fields; a prompt that names one change says what it is for.
- **Instead of:** an elevated `config import`, which carries everything.
- **Described in:** [ipc.md](ipc.md), [security-model.md](security-model.md), [curve-editor.md](../04-design/curve-editor.md), [first-run-setup.md](../04-design/first-run-setup.md)

<a id="adr-0264"></a>
### ADR-0264 · Two pipe instances listen, and two places wait for managing

*service*

- **Decided:** Two pipe instances listen, `FILE_FLAG_FIRST_PIPE_INSTANCE` on the first alone. Of the 32 connections, 30 are open to every session within its eight per account, the last two only to a session with `manage` - an elevated administrator, not an operator -, which takes an open place first (changes ADR-0053 in part).
- **Why:** A program connecting and closing in a loop kept the one listening instance busy, and the window reported the service unreachable; four accounts at eight connections filled every place, an elevated administrator among the refused.
- **Described in:** [components.md](components.md), [ipc.md](ipc.md), [security-model.md](security-model.md)

<a id="adr-0265"></a>
### ADR-0265 · The configuration on disk is for the administrators

*service*

- **Decided:** `config.json`, the copies `config.v<N>.json` and `backups\` are readable by SYSTEM and the administrators alone; users may still list the data directory, without inheriting from it, to find `logs\`, which stays readable. The window and the command line read the configuration over the pipe only.
- **Why:** The pipe withholds the operators' SIDs and allowed programs' accounts from a session without `operate` (ADR-0225); the disk keeps the same.
- **Instead of:** the whole directory for the administrators - support asks users for the logs, which hold no account (ADR-0203).
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [data-model.md](data-model.md), [security-model.md](security-model.md), [support.md](../07-operations/support.md)

<a id="adr-0266"></a>
### ADR-0266 · PawnIOLib is held to its issuer, its key and a lowest version

*hardware*

- **Decided:** `PawnIOLib.dll` loads only where four parts match the pins of `pawnio/signature.rs`: the signer's subject - name, organisation, country; the issuing certificate's subject; the SHA-256 of the signer's public key, from a short list an announced renewal is added to; and a file version at least that of the PawnIO setup HardwareCockpit carries. The log names each part that differs (changes ADR-0234 in part).
- **Why:** The name alone let any certificate that names itself so, and any older library its publisher signed, run as LocalSystem.
- **Instead of:** the file's digest - every PawnIO release would need a HardwareCockpit release.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [pawnio.md](../03-hardware/pawnio.md), [installer.md](../07-operations/installer.md)

<a id="adr-0267"></a>
### ADR-0267 · The uninstaller offers to remove the PawnIO it installed

*process*

- **Decided:** Where its installer ran PawnIO's setup with success on a machine without PawnIO, HardwareCockpit records `PawnIOInstalledByHardwareCockpit` in its uninstall entry, kept across updates. The uninstaller then offers an unticked box "PawnIO entfernen" (Remove PawnIO), saying that other programs may use the driver, and runs PawnIO's own uninstaller if it is ticked; a silent uninstallation never does (changes ADR-0013 in part).
- **Why:** A generic hardware-access driver left behind stays open to every administrator's process; another program may rely on it, so a person decides.
- **Described in:** [installer.md](../07-operations/installer.md)

<a id="adr-0268"></a>
### ADR-0268 · Two programs wait per account, and a request goes with its session

*service*

- **Decided:** Of the eight programs that may wait to be allowed to deliver sensors (ADR-0214), at most two per account - a third gets `limit_reached` with `data.per_account` 2 -, and a waiting request, with the window's question, goes when the connection that sent it closes.
- **Why:** One account could fill all eight places and keep others from asking, and the requests of programs long gone kept theirs. The session is the program, so no expiry figure is needed.
- **Described in:** [ipc.md](ipc.md), [security-model.md](security-model.md)

<a id="adr-0269"></a>
### ADR-0269 · The words for a refused PawnIOLib, by what helps

*window*

- **Decided:** A refused `PawnIOLib.dll` is said by what helps, in the window, the command line and the detailed report alike (changes ADR-0234 in part):
  - unsigned, invalid or another signer: `driver_untrusted` - the file was replaced; installing PawnIO again helps, with the install button;
  - the publisher under another issuer or key: `driver_certificate_new` - a renewed certificate, which takes an update of HardwareCockpit; no button, which would install an older PawnIO;
  - a file version below the lowest: `driver_library_outdated`, with the button;
  - with several parts off: the subject first, then issuer or key, then version.
- **Why:** One warning for all sent a person, after PawnIO's next certificate, to a reinstallation that changes nothing.
- **Described in:** [ipc.md](ipc.md), [security-model.md](security-model.md), [pawnio.md](../03-hardware/pawnio.md)

<a id="adr-0270"></a>
### ADR-0270 · A consent decision says what it answers

*service*

- **Decided:** `api.consents.decide` takes `id`, `allow` and `revoke`, false where absent. `allow: false` refuses a waiting request and only that - with none waiting it answers `not_found` and changes nothing; `revoke: true` takes the approval back, together with any request of the program still waiting, in one call. "Ablehnen" ("Refuse") in the window and `deny` send the first, the take-back on the settings page and `revoke` the second.
- **Why:** a request leaves with its program's connection (ADR-0268). A refusal that arrived after it had left took the whole approval back, and every sensor the program delivered with it. An answer must not do more than the question asked.
- **Described in:** [ipc.md](ipc.md)

<a id="adr-0271"></a>
### ADR-0271 · Taking the role "CPU" off keeps the fan turning

*window*

- **Decided:** Where the role "CPU" is taken off an output whose standstill nobody decided, the window writes `zero_rpm_allowed: false` beside the new role - in the form "Name und Rolle" ("Name and role") and in the first-run setup, for every session. The fan keeps turning, a hint under the role says so, and letting it stand still stays the box "Darf stillstehen" ("May stand still"). The service's rule (ADR-0225) is unchanged.
- **Why:** an undecided standstill means "may not" only for the role "CPU", so the role change alone would let the fan stop, which needs the right to manage. Writing the forbidden standstill takes nothing away and needs no prompt, and renaming a fan never changes whether it stops.
- **Instead of:** `cpu off` in the elevated command of ADR-0263 - a prompt about one thing that changes another.
- **Described in:** [security-model.md](security-model.md), [first-run-setup.md](../04-design/first-run-setup.md), [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0272"></a>
### ADR-0272 · A failed hand-back after a foreign write leaves the output to the other program

*service*

- **Decided:** When the hand-back after another program's write to a taken-over output fails, the service leaves the output to that program and writes nothing more to it - no full speed, no repeated hand-back. The frame gives the reason `foreign_unreturned`, and the alarm `foreign_writer` says that the other program alone drives the output. ADR-0078's full speed is for outputs nobody drives, not for displaced ones.
- **Why:** a displaced output has a driver. Writing over it restarts the fight over the fan that ADR-0065 ended, the duty flipping between the other program's value and 100 %. And the alarm must not claim a hand-back that did not happen.
- **Described in:** [non-functional.md](../01-requirements/non-functional.md), [ipc.md](ipc.md), [security-model.md](security-model.md)

<a id="adr-0273"></a>
### ADR-0273 · A vulnerability is reported on GitHub alone

*process*

- **Decided:** Vulnerabilities are reported only through GitHub's private vulnerability reporting; no address is published. `SECURITY.md` carries the placeholder `REPORTING-LINK-NOT-SET` until the repository moves to GitHub, and `scripts/build-installer.ps1 -Release` refuses to build while it stands. Receipt is confirmed within 7 days, a critical fault fixed within 90, and the fix published as a GitHub security advisory.
- **Why:** no package leaves before the repository is public, so until then nobody outside has anything to report; after it, GitHub's way is private, needs no address and leads straight to the advisory that publishes the fix. A published address collects spam and must be answered for good.
- **Instead of:** an e-mail address before and beside GitHub. The cost accepted: a reporter without a GitHub account has no way to report.
- **Described in:** [installer.md](../07-operations/installer.md), [release-process.md](../07-operations/release-process.md)

<a id="adr-0274"></a>
### ADR-0274 · A package for others is signed where a certificate is named

*process*

- **Decided:** `-Release` of `scripts/build-installer.ps1` and `scripts/build-diagnostic.ps1` keeps its other refusals but builds without a certificate. A certificate named (`-Thumbprint`, `HWCOCKPIT_SIGN_THUMBPRINT`) signs, and every signature is checked; without one the build says the release is unsigned, and `SHA256SUMS` stands beside it. The signing code (`scripts/signing.ps1`) stays.
- **Why:** SmartScreen builds reputation per publisher and file, so no certificate - EV included - spares a new file the warning, while one costs money and a renewal at least every 459 days. What a signature does buy, telling a changed package from the genuine one, stays possible the day a certificate is named.
- **Instead of:** no package for others without a certificate (ADR-0227).
- **Described in:** [security-model.md](security-model.md), [build.md](../05-development/build.md), [security-concept.md](../06-quality/security-concept.md), [installer.md](../07-operations/installer.md), [release-process.md](../07-operations/release-process.md), [support.md](../07-operations/support.md), [updates.md](../07-operations/updates.md)

<a id="adr-0275"></a>
### ADR-0275 · The curves of a profile as cards beside their editor

*window*

- **Decided:** On "Profile & Kurven" ("Profiles & curves") each curve of the profile is a card - name, kind, value now, its shape drawn small with the operating point as a dot, its fans as chips - and the chosen curve's editor stands beside the cards; below 900 px of page, under them. Fans, source, behaviour and limits fold open under the editor's graph and point table. The custom sensors are cards in the same grid.
- **Why:** a curve is told apart by its shape, so the list shows the shape; with the editor beside the cards, changing one curve and seeing the others is one view, and the width goes to cards and graph instead of a column of settings.
- **Instead of:** cards over the whole width with the editor as a layer over them - the cards and the shape being changed are not seen together.
- **Described in:** [curve-editor.md](../04-design/curve-editor.md), [design-system.md](../04-design/design-system.md), [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0276"></a>
### ADR-0276 · The battery as a part of the overview's state band

*window*

- **Decided:** Where the machine has a battery, the overview's state band gets a part for it right after the warmest reading, and the battery's card among the hardware cards goes. The part shows "AKKU" ("Battery") leading to its page, the charge level large with a bar, the state in words and the time left while discharging; several batteries get a line each. Without a battery the band is as before. Where the part stands is ADR-0277's (changed in part by ADR-0277).
- **Why:** the charge level belongs to how the machine stands, as the warmest reading does, and on a notebook it is among the first things looked for; the band had the room, while the card held one figure.
- **Described in:** [battery.md](../03-hardware/battery.md), [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0277"></a>
### ADR-0277 · The battery beside or under the warmest reading

*window*

- **Decided:** The battery's part of the state band (ADR-0276) stands beside the warmest reading while the loop's part keeps as many columns of cards as it has without it and every part keeps its least width; otherwise under the warmest reading, in its column and at its width. On a narrow page, where all parts stack, it is under it.
- **Why:** measured on the made-up notebook with outputs, the part beside the warmest reading took 180 px from the loop: at 1240 × 760 the loop's cards fell to one a row and the band grew from 381 to 592 px; from 900 to 912 px of page with alarms waiting, five parts did not fit.
- **Instead of:** always under - the band of a machine without outputs would grow for nothing.
- **Described in:** [battery.md](../03-hardware/battery.md), [information-architecture.md](../04-design/information-architecture.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0278"></a>
### ADR-0278 · The networks in range on a page of their own, and the band on the card

*hardware*

- **Decided:** On a press on the page "Wifi" under "Netzwerk" ("Network"), the window searches for the networks in range and shows each band's channel occupancy and a table - never on a timer, never when the page opens, never in the service. The network page's card keeps only the band of this machine's own connection, "Kanal 116 · 5 GHz" ("Channel 116"), while Windows reports that channel number; the overview's card gets none of it. ADR-0133's rules stand: no SSID or BSSID leaves the screen, and nothing of a search is a sensor.
- **Why:** only a search gives the frequency, the one way to say which band a channel number means - the numbers repeat across 2.4, 5 and 6 GHz. The band holds while the connection stays put; a count of neighbours ages, and belongs where somebody has just pressed.
- **Instead of:** the whole verdict on the card, or the band kept for five minutes by the clock.
- **Described in:** [functional.md](../01-requirements/functional.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0279"></a>
### ADR-0279 · The wireless binding lives in `hwcockpit-platform`

*hardware*

- **Decided:** The binding to `wlanapi.dll` - the dynamic load, the client handle, the queries - lives in `crates/hwcockpit-platform/src/wireless.rs`. The service's three readings (ADR-0157, made in `hwcockpit-hw`) and the window's search (ADR-0278) both call it, and `hwcockpit-hw` depends on `hwcockpit-platform`, its one edge inside the workspace.
- **Why:** the window forbids `unsafe` and must never carry the hardware layer - PawnIO, the bus lock, the LPC access - into an unprivileged process. A WLAN query touches no chip and no driver of the project's, which is what the platform crate is for: Windows system functions without hardware.
- **Instead of:** the window depending on `hwcockpit-hw` - only discipline would then keep it from the hardware; or a crate of its own for one file.
- **Described in:** [components.md](components.md)

<a id="adr-0280"></a>
### ADR-0280 · The band outlives the search, the neighbourhood does not

*window*

- **Decided:** What a search found lives while the page "Wifi" is open and is dropped when it is left; nothing of another network is kept or written anywhere. The band of this machine's own connection is kept per interface in `ui.json` (`wireless_bands`: channel number and band, keyed by the hash of the `InterfaceGuid`, ADR-0035 - changed in part by ADR-0295, which keys it by the card's description) and shown only while Windows reports that channel number.
- **Why:** a band that went with the page would almost never reach the card, the place where nobody presses anything. The pair is a fact about this machine's own radio, like the channel shown every cycle, and names no neighbour and no place.
- **Instead of:** keeping it only while the window runs - lost at every close, and indistinguishable from missing.
- **Described in:** [data-model.md](data-model.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0281"></a>
### ADR-0281 · A colour role that keys and means nothing

*window*

- **Decided:** The design system's sixth colour role is a key that means nothing: hues that say only "this shape is that row", used on the Wifi page's spectrum and table and nowhere else. Nothing rests on colour alone - the own connection is filled, the picked network ringed -, a contrast theme drops the hues, and the palette stays clear of the entity and status colours. How many hues is ADR-0282's (changed in part by ADR-0282).
- **Why:** networks sharing a channel have identical outlines, and nothing tied a row to its shape. A network is no entity of this machine; a hue here carries identity and no value, so colour still means something everywhere else.
- **Instead of:** colour by signal - an encoding that collides with the status colours and keys nothing.
- **Described in:** [design-system.md](../04-design/design-system.md), [STYLE.md](../04-design/mockups/STYLE.md)

<a id="adr-0282"></a>
### ADR-0282 · Six keys, clear of the colours that mean something

*window*

- **Decided:** The key role (ADR-0281) has six hues, blue through to wine, with a value per theme (`keys` in `crates/hwcockpit-ui/src/look.rs`): each at 3:1 on all five grounds, at least 11 Oklab units (×100) from `accent`, `good`, `warn`, `bad` and the four series colours, and 9 from one another, all held by `look/contrast.rs`. Keys are given per band, strongest network first.
- **Why:** measured, no eight readable hues keep 9 units from the reserved colours, which occupy exactly the lightness a readable key needs; the green and amber arc is ruled out. Six covers the worst case measured on one channel, and across a band position tells networks apart.
- **Instead of:** eight keys, two of them 8 units from `good` and `warn`.
- **Described in:** [design-system.md](../04-design/design-system.md), [STYLE.md](../04-design/mockups/STYLE.md)

<a id="adr-0283"></a>
### ADR-0283 · What counts as keyboard operation, for the focus ring

*window*

- **Decided:** A pointer press hides the focus ring; only a key on `OPERATING` in `crates/hwcockpit-ui/src/shell/focus.rs` brings it back - `Tab`, the arrows, `Home`, `End`, `PageUp`, `PageDown`, `Enter`, `Space`, `Escape`. In a text field any key counts, and a focus the window moves itself in a frame in which a key fell (the palette on `Strg+K`) is ringed.
- **Why:** the ring says "the keyboard is here"; a shortcut or a letter that moved nothing re-armed it on what the pointer had picked. The price is a list to keep - a new key that walks something, left off it, moves the focus unseen - so a test names every key.
- **Instead of:** `Tab` alone - the arrows in lists and traps would move the focus unseen.
- **Described in:** [design-system.md](../04-design/design-system.md)

<a id="adr-0284"></a>
### ADR-0284 · The own connection's signal over time; the neighbours' not

*window*

- **Decided:** The Wifi page draws this connection's own signal over time, from the sensor `<prefix>/signal` the service already records (ADR-0157), at the foot of its card on the spectra's scale, -30 to -95 dBm, over the span of the page's small charts (ADR-0293). No search, no new sensor, nothing stored. The neighbours' signals over time are not drawn; doing so - as dots from the searches somebody pressed - needs a decision of its own, above all on how long such a record lives (ADR-0280).
- **Why:** the own signal's past costs nothing and answers what the page is opened for: is the signal getting worse, and since when. A curve of the neighbours means minutes of searching, each search slowing the connection it measures.
- **Described in:** [page-layout.md](../04-design/page-layout.md)

<a id="adr-0285"></a>
### ADR-0285 · The processor's particulars in a sheet at its name

*window*

- **Decided:** A badge "Kenndaten" ("Particulars") after the processor's name opens a sheet in three groups - processor (code name, socket, thermal design power where a register holds it, family, model, stepping), clock and build (the page's live clock and voltage, cores, threads), cache - with the instruction sets under them, only what the machine itself says. The service reads them once and sends them as optional fields of `ProcessorInfo`: caches from `GetLogicalProcessorInformationEx`, the socket from the firmware's processor structure, as LibreHardwareMonitor's `SMBios.cs` reads it.
- **Why:** a page full of what is watched should not give a card's height to what is looked up once; and a particular from a table of models is a claim about a processor never seen (ADR-0044).
- **Instead of:** process node, revision name and AMD's design power from tables; multiplier and bus clock, which are not read.
- **Described in:** [functional.md](../01-requirements/functional.md), [ipc.md](ipc.md), [cpu.md](../03-hardware/cpu.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0286"></a>
### ADR-0286 · What HardwareCockpit can do to the hardware, said before it does

*window*

- **Decided:** A notice, "Bevor du fortfährst" ("Before you go on"), says that HardwareCockpit can drive fans and pumps and drives none until a curve is assigned, that it is an early version whose unchecked hardware the window marks and whose faults can slow or stop a fan or pump, that the hand-back to the BIOS is no guarantee, and that it comes without warranty as far as the law allows. It stands after the licence in the setup package, "Next" greyed until a box is ticked, and in the window before the first-run setup, once per Windows account; both show it again only for a changed text, and the info page keeps it.
- **Why:** the package reaches whoever installs a LocalSystem service and a kernel driver, the window every account about to drive a fan - and the setup's second step already drives every output.
- **Described in:** [installer.md](../07-operations/installer.md)

<a id="adr-0287"></a>
### ADR-0287 · A contribution is signed off

*process*

- **Decided:** A contribution is accepted under the MPL-2.0 and no other licence, and each of its commits carries `Signed-off-by:` (`git commit -s`), stating the Developer Certificate of Origin 1.1 - changed in part by ADR-0298, which asks no commit for a sign-off. Code from elsewhere names its source and keeps its copyright lines; GPL code is refused. An attached dump or report is contributed under the same licence and may become a fixture. The project's own commits carry no sign-off, and no list of authors is kept.
- **Why:** the licence's own grant settles the licence of what comes in; the sign-off asks, for the price of a flag, the one thing it does not - where the change comes from. A contributor licence agreement would mean personal data to keep and a named party to it.
- **Built in:** `CONTRIBUTING.md`

<a id="adr-0288"></a>
### ADR-0288 · The Kraken X is written only at the firmware the template knows

*hardware*

- **Decided:** On listing a Kraken X42 to X72, the service asks once for its firmware version, as LibreHardwareMonitor's `KrakenV2.cs` does (`10 01`; the first of at most ten reports beginning `11 01`, bytes `0x11` to `0x13`). Only at exactly 6.2.0 are its outputs writable, behind ADR-0173's mark and proof run; another version or no answer leaves them read only, with the version named. A proof does not outrank the version.
- **Why:** one product identifier covers four coolers, and the template has seen the write command work at one firmware alone; such a cooler always has a pump, which a command read differently can stop. Reading needs no answer, so the cooler is still read.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [ipc.md](ipc.md), [security-model.md](security-model.md), [usb-devices.md](../03-hardware/usb-devices.md)

<a id="adr-0289"></a>
### ADR-0289 · A proof outlives a firmware update

*hardware*

- **Decided:** A passed proof is kept in `state\proven.json` by chip and board - the chip's prefix and model, the board's maker and product as its firmware names them - and stays through an update of the board's firmware; a graphics card's and a USB device's proof likewise through an update of their own. The firmware's version is read elsewhere and is no part of the key (changed in part by ADR-0294). The Kraken X's version gate (ADR-0288) is apart from this.
- **Why:** a proof is about the chip's register map on the board, and an update changes neither; what it can change, the firmware's setup of the outputs, is saved afresh at every boot. A version in the key would cost every user of an unproven family a proof run per update.
- **Described in:** [first-write-enable.md](../03-hardware/first-write-enable.md)

<a id="adr-0290"></a>
### ADR-0290 · A table of levels, each with its evidence

*hardware*

- **Decided:** The level of each mainboard register family - `Verification`, `Writing` and the recordings both rest on - stands in one table, `LEVELS` in `crates/hwcockpit-hw/src/motherboard/superio.rs`. A test holds every row from `ReadVerified` up to a recording in `docs/03-hardware/register-dumps/` that a test reads, and every `WriteVerified` or `Proven` row to a `write-proof-` record. The compatibility list's table of mainboard chips is generated from it (`scripts/generate-compatibility.ps1`).
- **Why:** the levels stood in hand-written `match` arms with the evidence in comments: no arm could reach `ReadVerified`, nothing checked that a recording existed, and the user's list was kept by hand. A level now rises only with its evidence.
- **Instead of:** a data file outside the crate - changeable without the test that reads the recording.
- **Described in:** [hardware-matrix.md](../01-requirements/hardware-matrix.md), [porting-checklist.md](../03-hardware/porting-checklist.md), [register-dumps/README.md](../03-hardware/register-dumps/README.md)

<a id="adr-0291"></a>
### ADR-0291 · The modules' source goes where the modules go

*process*

- **Decided:** The source archive of the release the embedded PawnIO modules come from lies beside them in `crates/hwcockpit-hw/modules/` as `PawnIO.Modules-<release>-source.zip`, whole and unchanged, its SHA-256 written down. The setup package installs it beside `LICENSE-LGPL-2.1.txt`, the diagnostic bundle carries it, and `THIRD-PARTY-NOTICES` and the list of parts name it.
- **Why:** the modules are under LGPL-2.1-or-later, so whoever passes them on gives their source with them, and an address on another's server is not the source. Beside the program it holds for every copy - the package and a bundle passed on by hand alike - with nothing to keep up later, for about a megabyte.
- **Instead of:** fetching the archive when a release is built - an archive a server makes on request promises no stable bytes.
- **Described in:** [installer.md](../07-operations/installer.md), [support.md](../07-operations/support.md)

<a id="adr-0292"></a>
### ADR-0292 · The project is called HardwareCockpit

*process*

- **Decided:** The product is called HardwareCockpit, and `hwcockpit` wherever the name is typed: the crates `hwcockpit-*`, the programs `hwcockpit-ui.exe`, `hwcockpit-service.exe` and `hwcockpit-cli.exe`, the pipe `\\.\pipe\hwcockpit`, the variables `HWCOCKPIT_…`. The window, the setup package, the folders, the service and the entry under "Apps" say HardwareCockpit; it is never shortened to "Cockpit". Sensor IDs, the configuration format and the protocol's methods carry no name. The emblem, an instrument dial with a pointer, came with the name.
- **Why:** the program reads processor, graphics, drives, memory, network and battery as well as fans, and the name says so; look-ups found no mark, crate, package, repository or registered domain of it. Brand and technical name keep one spelling each, the technical one short enough to type.
- **Described in:** [design-system.md](../04-design/design-system.md)

<a id="adr-0293"></a>
### ADR-0293 · Every chart's span is chosen at its head, and kept

*window*

- **Decided:** Every large chart has a label in its head, "5 min" with a chevron, opening a list of the spans on offer - 1, 5 and 15 min, 1 h, and further as `history_minutes` keeps; a page's small charts share one label, "Kleine Diagramme" ("Small charts"). Each choice is kept by the chart's role in `ui.json` (`chart_spans`, keys such as `overview/temperature`, `<page>/small`); unchosen, the overview's charts start at 5 min, the others at an hour. A span is a cut of the record the window holds: no request, no protocol change.
- **Why:** the overview's one switch was lost whenever the window closed to the tray, and every other chart had a fixed hour. A label keeps one width whatever is offered, and one label per page adds one tab stop to the overview instead of up to ten.
- **Instead of:** a row of buttons in each head - it breaks into a second line below about 520 px.
- **Described in:** [data-model.md](data-model.md), [page-layout.md](../04-design/page-layout.md)

<a id="adr-0294"></a>
### ADR-0294 · The board's firmware version is read, and is no part of a proof's key

*hardware*

- **Decided:** The version string of the board's firmware (SMBIOS type 0, `firmware_version` in `crates/hwcockpit-hw/src/memory/firmware.rs`) is read: the ASUS notebook's fan gate holds it against the version a model's tables were read on (ADR-0185), and the diagnostic report and the measuring run name it. The proof store neither reads nor keeps it (`Entry` and `Board` in `crates/hwcockpitd/src/proven.rs`); a proof's key stays chip and board (ADR-0289).
- **Why:** a proof is about the chip's map on the board, which a firmware update does not change. That the version is to hand makes keying a proof by it cheaper to build, not more useful.
- **Instead of:** the version in a proof's key, or kept beside the proof with a notice after every update.
- **Described in:** [first-write-enable.md](../03-hardware/first-write-enable.md)

<a id="adr-0295"></a>
### ADR-0295 · The remembered band is kept by the card's name

*window*

- **Decided:** `wireless_bands` in `ui.json` keeps each wireless card's channel and band under the card's description as the service reports it (`NetworkInfo::adapter`; `SeenBand` in `crates/hwcockpit-ui/src/preferences.rs`), not under the hash of its `InterfaceGuid` (changes ADR-0280 in part). Two cards of one model share an entry.
- **Why:** the protocol carries no hash of the interface to the window, and a description names a model, not a machine or a person; the file stays on the machine. A hash would add a field to every network reading for a remark beside the channel.
- **Instead of:** the hash of the `InterfaceGuid`, sent by the service with each card's readings.
- **Described in:** [data-model.md](data-model.md)

<a id="adr-0296"></a>
### ADR-0296 · Public before the first version

*process*

- **Decided:** The repository is public on GitHub, `AZ9W/hwcockpit`, before the first version, with its issues and CI; until the first version a package is published only as a pre-release, and the README says the state (changes ADR-0011 in part).
- **Why:** the hardware reports, the contribution that moves the project furthest (`CONTRIBUTING.md`), can arrive while the register maps are still unproven. Expectations of support are met by the word on the state and the pre-release mark rather than by keeping the repository closed.
- **Instead of:** the code alone, with issues and releases off - no report could arrive; closed until the first version.
- **Described in:** [git-workflow.md](../05-development/git-workflow.md), [release-process.md](../07-operations/release-process.md)

<a id="adr-0297"></a>
### ADR-0297 · The info page links to the documentation

*window*

- **Decided:** The card "Dateien" of the info page gives the documentation as the address of its first page on GitHub (`DOCS_ADDRESS` in `crates/hwcockpit-ui/src/pages/info/places.rs`), shown as the repository's address. A press on it hands the address to the browser Windows opens addresses with; a button beside it copies it. It is the window's one link out (changes ADR-0095 in part).
- **Why:** since ADR-0296 the documentation has a public address, and a path a reader has to look up in a repository is one step more than a link. The window itself opens no connection, so NF-010 holds.
- **Instead of:** the address to copy only, with nothing that opens it.
- **Described in:** [information-architecture.md](../04-design/information-architecture.md)

<a id="adr-0298"></a>
### ADR-0298 · No commit is signed off

*process*

- **Decided:** No commit carries `Signed-off-by:`, a contribution's no more than the project's own, and nothing checks for the line (changes ADR-0287 in part). The rest of ADR-0287 holds: a contribution comes under the MPL-2.0 alone, code from elsewhere names its source and keeps its copyright lines, GPL code is refused.
- **Why:** for a project of this size the line is a formality. The licence's own grant settles what comes in, and where code comes from is named in the file's header (`CONTRIBUTING.md`); a line on every commit and a check on every pull request would be one more step for each contributor and one more thing to hold.
- **Instead of:** the sign-off on every commit of a contribution, with a check that refuses a pull request without it (ADR-0287).
- **Built in:** `CONTRIBUTING.md`

<a id="adr-0299"></a>
### ADR-0299 · The program's identifier is `hwcockpit.ui`

*process*

- **Decided:** The window's `AppUserModelID` - the name Windows keeps its notifications and their settings under, carried by the start menu's shortcut (ADR-0219) - is `hwcockpit.ui` (`APP_ID` in `crates/hwcockpit-ui/src/notify.rs`, `HWCOCKPIT_APP_ID` in `crates/hwcockpit-ui/windows/shortcut.nsh`). It is settled before the first package, because a later change would leave every installed copy's notification settings behind under the old name.
- **Why:** the technical name of ADR-0292, and nothing it does not own: Windows asks only for a string without spaces, and the project has no domain to write backwards.
- **Instead of:** `de.hwcockpit.ui`, which reads as a domain the project does not hold; `io.github.az9w.hwcockpit`, the account's address backwards, which ties the name to the account.
- **Described in:** [installer.md](../07-operations/installer.md)
