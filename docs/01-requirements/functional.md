Status: Draft | Updated: 2026-12-05

# Functional requirements

The minimum scope is every requirement below marked "Must".

## Controls (fan control)

| ID | Requirement | Prio |
|---|---|---|
| F-001 | A control can be held at a fixed percentage: by a flat curve (F-014). There is no duty set by hand beside the curves and no command of the CLI for one (decided on 2026-11-28) | Must |
| F-002 | A control can be assigned to a curve | Must |
| F-003 | A control can be paired with a speed sensor (manually or automatically) | Must |
| F-004 | Calibration: determining start %, stop %, min/max RPM and the RPM-to-% characteristic | Must |
| F-005 | Control parameters: step up %, step down %, start %, stop %, offset %, minimum % | Must |
| F-006 | On exit, on a crash or on loss of connection, a control hands control back to the hardware/the BIOS | Must |

## Curves

| ID | Requirement | Prio |
|---|---|---|
| F-010 | Linear (min/max temperature, min/max speed, hysteresis, response time) | Must |
| F-011 | Graph (freely editable points) | Must |
| F-012 | Mix (max, min, average, sum, subtract over several curves) | Must |
| F-013 | Trigger (idle/load thresholds with a hold function) | Must |
| F-014 | Flat (fixed value) | Must |
| F-015 | Sync (follows another control, absolute or proportional offset) | Must |
| F-016 | Auto (control loop towards a target temperature, deadband, step) | Should |
| F-017 | A linear, graph, trigger, flat or auto curve can work in RPM mode, provided the control is calibrated; a sync and a mix curve are always in percent (decided on 2026-11-28; until then "every curve") | Should |
| F-018 | Option "ignore hysteresis at min/max" | Should |

## Sensors

| ID | Requirement | Prio |
|---|---|---|
| F-020 | Temperature, speed, voltage, load, clock, power as sensor types; since 2026-10-20 current and flow as well, for USB devices (ADR-0182), and energy and level, for a battery (ADR-0186) | Must |
| F-021 | Custom sensor: time average | Must |
| F-022 | Custom sensor: mix (max, min, average, sum, subtract) | Must |
| F-023 | ~~Custom sensor: file (first line, °C)~~ - **Dropped on 2026-11-12, ADR-0224**: a reading from outside arrives over the pipe, with the approval of F-025 (ADR-0214), and no longer through a folder any account may write to | - |
| F-024 | Custom sensor: offset (absolute or proportional) | Must |
| F-056 | The custom sensors of F-021, F-022 and F-024 are temperatures and nothing else (decided on 2026-11-28) | Must |
| F-025 | External sensor: third-party programs report readings via the local API after approval; sensors only, never controls - no program brings an output of its own to HardwareCockpit (ADR-0009, ADR-0204; confirmed on 2026-11-28); validity timeout (ADR-0009). The numbers are ADR-0214's: 8 programs, 32 sensors each, one value per sensor and second, a validity of 5 to 300 s (30 s where none is named); a session with the right "operate" approves | Should |

## Hardware areas

| ID | Requirement | Prio |
|---|---|---|
| F-030 | Mainboard fans via Super I/O (Nuvoton, ITE, Fintek) | Must |
| F-031 | NVIDIA GPU: read temperatures, read and set fans; represent the lower limit and the 0 RPM behaviour correctly | Must |
| F-032 | AMD GPU: read temperatures and fans. Setting the fans is not part of version 1 (F-057; decided on 2026-11-28 - until then this requirement asked for it, and nothing of it had been built or checked on a card) | Must |
| F-057 | AMD GPU: set the fans and represent the zero RPM threshold - after a proof run on a real card | Won't (1.0) |
| F-033 | CPU temperatures Intel and AMD; since 2026-10-15 the programs that use the processor most (ADR-0155) | Must |
| F-034 | Drives: temperature, S.M.A.R.T. attributes; since 2026-10-27 their activity and read and write rates (ADR-0216) | Should |
| F-035 | Memory: usage, where available temperature (DIMM sensors); since 2026-10-15 the programs that hold the most memory (ADR-0153) and the memory devices the firmware names (ADR-0154) | Should |
| F-036 | Network: throughput | Could |
| F-039 | Wireless: the networks in range, on a page of its own and searched only when the user asks; from it the band of this machine's own connection, which the card keeps (ADR-0278). The search runs in the window and never in the service, and nothing of the neighbourhood leaves the screen (ADR-0133). Numbered F-037 until 2026-11-28; F-037 is the USB devices' number since 2026-10-20 | Could |
| F-037 | USB devices (ADR-0182): coolers, fan controllers and power supplies the template reads - Aqua Computer, NZXT Kraken, Arctic, MSI CoreLiquid, Razer, AeroCool, Corsair HXi/RMi, MSI Ai1300P - are read as sensors (temperatures, liquid temperature, pump and fan speeds, the duty as reported, flow, voltage, current, power), never written until their write path is built (for the Arctic controller, the MSI coolers and the Kraken X42 to X72, under ADR-0173's safeguards); a device HardwareCockpit knows and does not read is named on the sensors page and in the diagnostic report; devices that come and go are followed. A Kraken X42 to X72 stays unwritten until a proof run on a real device has shown that it falls back to its own control after the hand-back, which sends it nothing (decided on 2026-11-28) | Should |
| F-058 | A graphics card put in, taken out or exchanged while the service runs is not followed until the service starts again: a card that was reset is found again, a different set of cards is not. A known limit, decided on 2026-11-28 to stay | - |
| F-059 | Mainboard: the temperatures and voltages the Super I/O chip measures, read (decided on 2026-11-28) | Could |
| F-060 | Winbond W836xx and the Nuvoton chips behind an EC window (NCT6683, NCT6686, NCT6687): read; written only as unproven families under the safeguards of NF-032 (decided on 2026-11-28) | Could |
| F-061 | Intel integrated graphics: load, memory, clock, temperature and power, read (ADR-0024; decided on 2026-11-28) | Could |
| F-062 | Processor: the power it draws, and on a Core Ultra the further readings of its telemetry (ADR-0184), read (decided on 2026-11-28) | Could |
| F-072 | Processor: what it is, as far as the machine itself says it - code name where the service knows one, socket, family, model and stepping, cores and threads, the caches and the instruction sets -, in a sheet behind a badge beside its name, with the clock and the voltage the page reads (ADR-0285; `crates/hwcockpit-hw/src/cpu/particulars.rs`, `crates/hwcockpit-ui/src/pages/processor/particulars.rs`, test `the_badge_opens_the_sheet_of_particulars_and_escape_closes_it` in `crates/hwcockpit-ui/src/pages/processor/cases.rs`). Nothing from a table of models: no process node, no revision name (decided on 2026-11-28) | Could |
| F-038 | Battery: charge level, state, rate, voltage, remaining time, full charge against design capacity; temperature and cycle count where reported; never the serial number (ADR-0186) | Could |

## Service, configuration, interfaces

| ID | Requirement | Prio |
|---|---|---|
| F-040 | Control runs as a Windows service independently of the UI | Must |
| F-041 | Configuration as a versioned file; import/export | Must |
| F-063 | The last ten configurations are kept as backups, which the user lists and restores (ADR-0069; decided on 2026-11-28) | Must |
| F-042 | Several profiles with manual switching | Should |
| F-043 | CLI: load configuration, refresh sensors, stop the service, show/hide the window | Must |
| F-064 | CLI: calibrate a control (F-004) | Should |
| F-065 | CLI: export the history as CSV | Should |
| F-066 | A diagnostic report from the service and a diagnostic bundle from the window, made on request and kept on this machine (decided on 2026-11-28) | Should |
| F-044 | Local API for third-party software: every program of a signed-in user reads; a program changes what the Windows account it runs under may change - the rights of the pipe (ADR-0006) -, and there is no approval per program for that (decided on 2026-11-28; until then "write only with approval"). The approval of F-025 is for the readings a program delivers | Should |
| F-045 | Correct behaviour on sleep/resume: re-initialisation of the hardware, re-application of the configuration | Must |
| F-046 | Read-only operation without a kernel driver: GPU, drives, RAM, CPU load and network keep working; mainboard fans are visibly locked with an explanation and a button to install the driver afterwards (ADR-0013). **Planned:** the processor's load without the driver - on 2026-11-28 the service opens no processor without it (`open_processor` in `crates/hwcockpitd/src/startup.rs`), so the load is missing as well; decided on 2026-11-28 that it is to work | Must |
| F-047 | Alarms: the service raises, clears and keeps a fixed set of alarms – emergency active, pump stopped, fan stopped (duty at or above its start, or started from standstill, paired tachometer at 0 rpm for 20 s), emergency rule without a source, sensor failed, foreign writer, bus held by another program, output that cannot be driven, state unreadable (nine kinds, confirmed on 2026-11-28; `Kind` in `crates/hwcockpitd/src/alarms.rs`) – each with a priority, a state (unacknowledged, acknowledged, cleared) and a recommended action; every client sees the same list, acknowledging needs the right "operate", and raising and clearing are recorded as events (ADR-0105). While a pump or the fan with the role CPU stands, every regulated output runs at 100 % until it turns again (ADR-0255). The alarms are not kept across a restart of the service, which finds them anew (decided on 2026-11-28) | Must |
| F-067 | With one action the user hands every output back to the BIOS and takes the regulation up again: from the overview, the outputs page, the tray and the command palette (ADR-0244; decided on 2026-11-28) | Must |

## User interface

| ID | Requirement | Prio |
|---|---|---|
| F-050 | Dashboard with live values of all sensors and controls | Must |
| F-051 | Curve editor with direct manipulation (drag points, live preview) | Must |
| F-052 | History charts (time series) for any sensors. The service keeps the last hour at full resolution and 24 h by the minute, in memory only: a restart of the service empties it (ADR-0056; decided on 2026-11-28 to stay so) | Must |
| F-053 | Tray icon with key values, start minimised, autostart | Must |
| F-054 | Customisable appearance: a light and a dark theme and the system's choice between them; the contrast themes of Windows are followed. An overview the user arranges is not part of version 1 (decided on 2026-11-28; Could, after 1.0) | Should |
| F-055 | Calibration is visualised live | Should |
| F-068 | While no output is regulated, the overview offers a guided setup: it names the hardware and what the emergency rules watch, calibrates and names the outputs, offers the profiles to start from and reports what holds afterwards (`docs/04-design/first-run-setup.md`; decided on 2026-11-28) | Must |
| F-069 | A notification from Windows for an emergency, an alarm of high priority and a service that has been out of reach for more than 10 s - one per event, also while the window is closed into the tray (ADR-0106, ADR-0114, ADR-0245; decided on 2026-11-28) | Should |
| F-070 | The window can be zoomed from 25 % to 500 % (decided on 2026-11-28) | Should |
| F-071 | Temperatures are shown in °C or °F, as the user chooses (ADR-0115; decided on 2026-11-28) | Should |

## What is not promised

Decided on 2026-11-28: the further commands of the CLI - the log level, the register dumps, `smu-table`, `embedded-controller`, `asus-fans` and the others that F-043 and F-064 to F-066 do not name - and, in the window, the command palette and the log strip are tools. They are there, and they may change or go without a requirement being touched.
