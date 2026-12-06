Status: Draft | Updated: 2026-12-05

# Support

## Hardware report (`hwcockpitd --diagnose`)

For machines the project has no access to. The tool detects the Super I/O chips, reads their register block and writes everything into **one text file** that can be sent back. It starts no service, no control loop and no IPC.

### What the run does to the machine

It reads. The chip is briefly put into configuration mode and taken out again, and before every register read, its address is written (`docs/03-hardware/super-io.md`). **No fan is driven, no setting is changed.** Nothing is left behind that would have to be restored.

Where the firmware names DDR3, DDR4 or DDR5 modules, the run scans their SMBus as the service's start does: the controller's module, the SMBus lock and reads only (ADR-0180). Where the stored configuration has `general.smu_table` on, an AMD processor's SMU is asked for its table with the commands the service sends for it (ADR-0183); switched off, or with no configuration, it is sent nothing (`crates/hwcockpitd/src/diagnose.rs`, module head).

A run without administrator rights cannot open the stored configuration: only the system and the administrators may (ADR-0265). The report then says so under its line `Elevated:` - "Configuration: not read - only an administrator may open it" -, and its switches count as off; an elevated run that is refused the file all the same says what the store said (`Asked::from_loaded`, `write_configuration` in `crates/hwcockpitd/src/diagnose.rs`; tests `an_unelevated_run_says_the_configuration_is_an_administrator_s_to_read`, `an_elevated_run_says_why_the_configuration_was_refused`).

### Building the diagnostic bundle

```
.\scripts\build-diagnostic.ps1              # for one's own machines
.\scripts\build-diagnostic.ps1 -Release     # for others
```

It builds `target\release\hwcockpitd.exe` in release. The program goes to others, so it is built the way the installer's programs are, with the paths rewritten (ADR-0196): the working tree as `hwcockpit`, the cargo home as `cargo`, the toolchain as `rust`. Afterwards the script checks the program and its PDB, as plain text and as UTF-16, and ends with an error if either names a path under a user's profile - left alone, the program would carry the building user's name to the target machine. The PDB stays behind; the bundle does not carry it. Evidence: `scripts/build-diagnostic.ps1`; the rewriting and the check are shared with the installer's build in `scripts/build-paths.ps1` (`Initialize-BuildPaths`, `Assert-BuildOutput`).

**Built as a release is** (ADR-0274). The bundle starts the program with administrator rights on a machine the project cannot get at. With `-Release` the script stops before building on a working tree with changes and while `cargo deny check advisories` names an advisory that no exception in the setup package's list lets through (ADR-0261, decided for the bundle on 2026-11-18); an exception that held is written into the bundle as `HardwareCockpit_<version>_advisory-exceptions.txt` and named in `SHA256SUMS`. Unlike the setup package it does not ask for the link to report to in `SECURITY.md`, which the bundle does not carry. Where a certificate is named - `-Thumbprint <SHA-1>` or `HWCOCKPIT_SIGN_THUMBPRINT`, as for the setup package - the program is signed after the check of its paths, and a release checks the signature as the setup package's is checked: `signtool verify /pa`, the signer the certificate named, a timestamp. Without a certificate the bundle is built unsigned, a release too, and the script says so at the end (ADR-0274, decided on 2026-11-19); whether the program is the one sent is then told only by its SHA-256, given to the recipient by another way than the bundle (`LIESMICH.txt`). Evidence: `scripts/build-diagnostic.ps1`; signing and checking shared with `scripts/build-installer.ps1` in `scripts/signing.ps1` (`Set-Signature`, `Assert-Signature`), the advisories in `scripts/advisories.ps1` (`Assert-Advisories`, `Write-AdvisoryRecord`; test `a_release_waits_for_the_advisories` in `crates/hwcockpit-ui/src/installer_script.rs`); the PawnIO setup checked against `crates/hwcockpit-ui/vendor/pawnio.txt` and the service's minimum version in `scripts/pawnio-setup.ps1` (`Assert-PawnIOSetup`), as for the setup package.

The bundle is the folder `target\release\bundle\diagnostic\HardwareCockpit_<version>_diagnostic\`, made afresh at every run.

The script does not set `RUSTFLAGS`, and refuses to run when it is set: the variable would displace the `rustflags` of `.cargo/config.toml`, which carry `+crt-static`. That links the MSVC runtime statically. Without it, the target machine needs the VC++ Redistributable; with it, the binary depends only on Windows system libraries. Checkable via the import table: `VCRUNTIME140.dll` must not appear.

The bundle contains:

| File | Purpose |
|---|---|
| `hwcockpitd.exe` | from the release build above, signed where a certificate is named |
| `Bericht erstellen.cmd` | starts `hwcockpitd.exe --diagnose` beside it with administrator rights, asked for the program itself, so that Windows' prompt names the signed program and its publisher; afterwards it lists the report, or says that the prompt was declined |
| `LIESMICH.txt` | what the bundle does, how to check it, the steps, what to do when it does not work, and under which licence the program stands - German, then English; UTF-8 with BOM |
| `PawnIO_setup.exe` | if the target machine does not have PawnIO yet |
| `LICENSE.txt`, `THIRD-PARTY-NOTICES.txt`, `LICENSE-LGPL-2.1.txt`, `DEPENDENCY-LICENSES.txt` | the licences, the same four files under the same names as an installation carries (`docs/07-operations/installer.md`): the program is passed on, and with it the PawnIO modules and the crates built into it. With `-Release` the generated list is asked to be current before the build (`scripts/generate-notices.ps1 -Check`) |
| `PawnIO.Modules-<release>-source.zip` | the source of the PawnIO modules in the program, the archive that lies beside them in `crates/hwcockpit-hw/modules/`, whole and under its own name (ADR-0291): the bundle passes the modules on to somebody else's machine, and their source goes with them. The build stops where the folder does not hold exactly one such archive (`scripts/build-diagnostic.ps1`) |
| `SHA256SUMS` | the SHA-256 of the other files, in the format `sha256sum -c` reads |

The script and the readme are kept in the repository, `crates/hwcockpitd/diagnostic/`, with CRLF line endings wherever it is checked out (`.gitattributes`); the script without a BOM, which would spoil its first line (tests `the_bundle_s_script_asks_windows_for_the_program_itself`, `the_bundle_s_readme_names_every_file_of_the_bundle` in `crates/hwcockpitd/src/diagnose.rs`).

### Prerequisites on the target machine

1. **PawnIO installed.** The `PawnIOLib.dll` is not shipped, but found via the registry (`…\Uninstall\PawnIO`, `InstallLocation`).
2. **Administrator rights.** Without them, the driver refuses access. The tool checks this beforehand and aborts with a clear message – a run without rights would otherwise look like a machine without a chip, the most misleading of all error messages.

### What is in the report

Version of the tool, an identifier of the report, run time, PawnIO version (package version from the registry **and** interface version of the library – the two differ), origin of the module, detection result per slot and the complete register block as a hex table.

For every chip with a sensor map, the interpreted values follow: voltages, temperatures, control outputs with their raw bytes and fan speeds. After that comes the **register map**:
- the setting registers that determine what is read – for Nuvoton the battery monitoring (`0x5D`) and the sources of the two configurable channels (`0x621`, `0x622`), for ITE `0x77`, `0x13` and the enable bits of the counters;
- after that, every reading with the registers it comes from, their content and the interpretation.

How far a map is confirmed on hardware is stated at the chip under "Verified". For a family that is taken over from the tables only (ITE), the map is the evidence it needs: whoever sends the report back can compare every line with the BIOS, and a deviation points directly at the line that is wrong (ADR-0014). For a confirmed family (Nuvoton NCT6791D group), it shows where a value comes from that looks strange.

**Since 2026-10-20 the report carries what the probes established** (ADR-0160), each section read through the same hardware layer the service reads with, and nothing the service does not read:

- **"Processor power (Intel)":** PL1 and PL2 with window, enable and clamp, the lock, the power information (TDP, minimum, maximum, longest window), the turbo steps, and which of the three counters of time held back by power answer and which are refused, with the error; a register not read, or a processor that is not Intel's, is said per line (`write_power_with` in `crates/hwcockpitd/src/diagnose.rs`; tests `the_power_section_says_each_fact_and_each_counter`, `the_power_section_says_what_was_not_read_per_line`).
- **"Memory modules on the SMBus":** the kinds the firmware names, and only where one is DDR3, DDR4 or DDR5 the scan of ADR-0180 - the controller, the lock, the write disable or the port asked with -1, every call with its answer and each place's verdict (`write_memory_bus_with`; tests `the_smbus_section_shows_the_scan_call_by_call`, `the_smbus_section_does_not_touch_the_bus_without_ddr_kinds`). The report of the running service shows the scan the service made at its start; `--diagnose` scans as the service's start does (`scan_bus` in `crates/hwcockpitd/src/memory.rs`).
- **"Processor cores (AMD)"** and **"SMU table (ADR-0183)":** each core's clock, requested voltage and power from two sweeps, the regulator's words with their voltages, and the SMU's table - only while `general.smu_table` is on; switched off, one line says so and no command goes to the SMU (`write_amd_cores_with`, `write_smu_with`; tests `the_amd_section_shows_each_core_and_the_regulator_s_words`, `the_smu_section_sends_nothing_with_the_switch_off`). Details: `docs/03-hardware/cpu.md`.

If no chip was matched, the report instead contains the **configuration space** of every responding slot, once per probe. With it, an unknown chip can usually be identified afterwards, without anyone having to go to the machine again – the difference between a lost run and a usable one.

**No personal data, no file names, no serial numbers.** The report is plain text and can be inspected before sending – the window shows it before it saves it.

This sentence stood here before it was true: the machine name was in the header **and** in the file name, the serial number of the Aquacomputer device in plain text, and the serial numbers of the drives as unsalted SHA-256 hashes – with fifteen characters the search space is small enough to calculate them back. Now:

- **No machine name**, neither in the header nor in the file name. Instead, the report names itself with a random token. The token is in the header and forms the file name, so that file and content can be matched up without either of them naming the machine.
- **Serial numbers only as a pseudonym**, salted with a salt that is drawn afresh for every report. Within one report, the same device is the same pseudonym – whoever reads it needs that. Across two reports it is not – nobody needs that, and a stranger should not have it.
- **Without a salt, nothing at all.** If no randomness can be obtained from the system, the place says "left out". A report with a gap is honest; one with a reversible hash looks protected and is not.

The price, so that it is named: the pseudonym in the report is **not** the hash with which `config.json` remembers the place of a drive. A report can therefore not be matched against a configuration. The configuration is not sent, the report is.

Evidence: `crates/hwcockpitd/src/diagnose.rs`, `Pseudonyms`, tests `a_report_names_neither_the_machine_nor_a_serial_number` and `nothing_is_pseudonymised_without_a_salt`.

### Making use of a report that was sent back

1. Hold the detection result against `docs/01-requirements/hardware-matrix.md` and update the matrix.
2. Store the register block as a fixture: `docs/03-hardware/register-dumps/<chip>-<board>-<date>.txt`, in the form its `README.md` describes.
3. If an earlier register dump of the same machine is there: compare line by line. The output format is the same for every dump.
4. Have a test read the fixture and hold the map to it, as `the_it8688e_reads_what_its_recorded_registers_hold` in `crates/hwcockpit-hw/src/motherboard/ite.rs` does, and say in the test whether the file carries a second source for its readings.
5. Bring `docs/user-guide/compatibility.md` up to date with the matrix.

## Detailed hardware report (`hwcockpitd --diagnose --measure`)

The second depth of the report (ADR-0187): the quick report above, and then every source over time - a reading a second for a minute, two with load - with the raw record of the calls and the captures that fixtures are built on. It is the same binary, run the same way: standalone in an elevated prompt, not through the pipe and not inside the running service, which may run beside it or not at all (`crates/hwcockpitd/src/measure.rs`).

```
hwcockpit-service.exe --diagnose --measure [--seconds N] [--load] [--firmware]
    [--registers] [--only s1,s2,...] [--out FILE]
cargo run -p hwcockpitd -- --diagnose --measure --only processor
```

- **Duration:** 60 s, 120 s with `--load`; `--seconds N` sets the total, from 10 to 3600. One tick a second; each line of a tick starts with the second since the start and the phase - `idle` without load, else `before`, `load` and `after` (`Timeline`; test `the_load_has_the_middle_half`).
- **The file:** `--out FILE`, else `hwcockpit-report-<token>-detailed.txt` where the quick report would go. The last lines are the quick report's: "Report written to: …". Exit code 0; a command line it does not understand ends with 2 and the usage (tests `a_bad_value_is_refused_with_what_is_wrong`, `only_takes_the_section_names`).
- **What it holds, in this order:** a header - "detailed", the duration, the ticks given, the phases, the sections and those that do not apply to the machine -, the quick report unless `--only` is given, then each section under the heading `Detailed: <name> - …` (test `the_report_has_its_header_the_quick_report_and_the_headings_in_order`).

### The sections

Each probe of `crates/hwcockpit-hw/examples/` that the report needs is a section in `crates/hwcockpit-hw/src/probe/`, and the example drives the same section: a probe and the report cannot drift apart.

| Name for `--only` | What it reads | Probe | Tick |
|---|---|---|---|
| `processor` | the reading the emergency rule watches, its limit, chiplets or cores, load, clocks, voltages and powers per core, the regulator's voltages, the time a power limit held the processor back | `probe-cpu` | - |
| `energy` | which energy counters answer, and the watts of each | `probe-rapl` | - |
| `board` | the mainboard chip as the control loop reads it, and whether every input went on answering | `watch-board` | - |
| `modules` | the SMBus scan with every call, then the modules' temperatures | `probe-spd` | - |
| `smu` | the SMU's table: version, address, the raw words, then a copy and a read each second | `probe-smu` | `--firmware` |
| `controller` | the memory controller's registers (Intel), raw and decoded where a document describes them | `probe-mchbar` | `--registers` |
| `telemetry` | the processor's telemetry: capabilities, discovery, each sample raw and as a reading | `probe-oobmsm` | - |
| `notebook-fans` | an ASUS notebook's fans: each call's raw answer and duration | `probe-asus-fan` | `--firmware` for a model that is not listed |
| `battery` | each battery's level, energy left, rate and voltage | - | - |
| `graphics` | NVAPI's thermal sensors, clocks, utilisations and core voltage, ADL's readings, the graphics kernel's loads and memory | - | - |
| `drives` | each drive's temperature at the start and at the end | - | - |
| `smbios` | the firmware's board and memory structures as bytes, for a fixture | `capture-smbios` | - |

A section that does not apply - the SMU on anything but an AMD processor whose code name the module knows, the memory controller and the telemetry on anything but Intel, the notebook's fans on anything but ASUS - is named in the header and left out; one that fails says so in its own text, and the run goes on (`plan`; test `what_does_not_apply_is_left_out`).

### The ticks, and what each risks

Each is off unless given. On the command line they are the flags of `hwcockpit report --detailed [--load] [--firmware] [--registers] [--seconds N] [<file>]`, which starts this binary through one rights prompt, says before it starts how long it takes and what each flag given does, and writes `hwcockpit-report-detailed-<token>.txt` where no file is named; Ctrl+C ends only the waiting (`crates/hwcockpit/src/report.rs`). `hwcockpit report [<file>]` without `--detailed` writes the quick report through the pipe and needs the running service and the right "Bedienen". In the window the settings page's report card has the row "Ausführlicher Bericht": the three ticks, each with its risk printed beside it whether set or not, and a button that starts the run through one rights prompt, shows how long it has run and shows the text before it is saved as `hwcockpit-report-detailed-<token>-<date>.txt` (`crates/hwcockpit-ui/src/pages/settings/report.rs`, `crates/hwcockpit-ui/src/pages/settings/detailed.rs`, `crates/hwcockpit-ui/src/detailed.rs`). Whoever sends the file is asked to read it first, as with the quick report.

- **`--load`** puts every core in a tight integer loop for the middle half of the run (`Generator` in `crates/hwcockpit-hw/src/probe/load.rs`). The processor grows warm and the fans loud; nothing is written. The load stops at the middle half's end, and whatever else ends the run - Ctrl+C, an error, a section that unwinds -, since it stops when it is dropped (tests `the_load_stops_when_asked_and_when_dropped`, `a_run_stamps_each_tick_and_stops_the_load`, `a_stop_ends_the_run_and_the_load`).
- **`--firmware`** sends commands to the processor's firmware: the SMU is asked once a second to copy its table (ADR-0183), through a mailbox any caller may use without the shared lock - an overlap can make either side's command run wrongly. On an ASUS notebook whose model is not listed, the same tick lets its firmware be asked the closed set of three fans (ADR-0185), as the stored switch `general.asus_firmware_fans` does: nobody has read what that firmware's status query does. A listed model is asked in any case. Without the tick the SMU's section is one line, "Not asked", and is not opened (test `the_gated_sections_are_not_opened_without_their_tick`).
- **`--registers`** reads the memory controller's window through `IntelMCHBAR`, embedded since ADR-0187: only the ranges a public Intel document gives, but whether reading a reserved word there has an effect of its own no document at hand says. Without the tick: one line, not opened.

The processor's telemetry needs no tick (ADR-0184).

### What it never does

Write a fan output, touch a write path, calibrate or prove: no section can, and a test holds the run's sources to naming none of it (test `nothing_in_the_detailed_run_writes`). The writes and the proof runs have their own path (ADR-0173).

### What can hang

- A tick that takes longer than its second is not asked again until it has answered, as the service's sources are not; the seconds it missed are said after it (test `a_slow_tick_is_not_asked_again_until_it_answers`).
- A section that does not open within the run, or gives no tail within 20 s of the end, is said so and left (test `a_section_that_hangs_is_left`); the quick report is waited for at most 300 s.
- **Ctrl+C** - and closing the window - stops the load, asks every section for its tail for 2 s and writes the file with what was read, through the console handler `--console` uses (`on_console_stop` in `crates/hwcockpit-platform/src/service.rs`).

### What leaves the machine

The same as with the quick report: the report names itself by a token, the quick report carries serial numbers as salted pseudonyms only, and the sections carry none - the drives by number and model, the SMBIOS capture with every serial number and asset tag replaced and the system's UUID left out (`crates/hwcockpit-hw/src/probe/smbios.rs`, test `the_board_and_the_memory_stay_and_their_serials_do_not`), the telemetry without its raw regions or configuration space (`Depth::Samples` in `crates/hwcockpit-hw/src/probe/telemetry.rs`), a battery never asked its serial number, unique ID or manufacture date (`crates/hwcockpitd/src/measure/battery.rs`). The person reads the file before it goes anywhere.

## Handing the hardware back (`hwcockpitd --restore-only`)

Hands back every control that the service had taken over, and exits. No control, no watchdog, no IPC. Intended for two situations:

- The service repeatedly fails to start. The service control manager calls the mode as a recovery action, so that the fans do not remain standing in manual mode.
- Before uninstalling.

```
hwcockpitd --restore-only
```

Needs the same rights as the service (administrator), because it has to touch the chips. Without them it reports a failure – it does not claim to have handed back what it could not reach.

**Not beside a running service** (ADR-0248): the run takes the lock every run of the service takes, and waits up to 10 s for it – long enough for a service that crashed or stopped to be gone. Where the service, or a `--console` run, still holds it after that, nothing is handed back: the run says so, writes `already_running` to the Windows event log and ends with 13 (`RECOVERY_PATIENCE` and `refuse_a_second_run` in `crates/hwcockpitd/src/main.rs`). Stop the service first.

**Exit codes:**

| Code | Meaning |
|---|---|
| 0 | nothing was open, or everything is back |
| 4 | at least one control could not be handed back – it runs at 100 % where that could be written |
| 10 | the saved state could not be believed or read, in a data folder that is not the service's own: nothing was handed back (ADR-0222) |
| 13 | another run of the service – the service itself, or `--console` – still held the hardware after 10 s: nothing was handed back, and that run hands back itself when it stops (ADR-0248) |

With 4, do not uninstall: the affected fans continue to be driven, and after the removal there would be nothing left that could hand them back. **A fan whose hand-back is refused runs at 100 %** – not at whatever duty the run before left it, which may be 0 % – and the saved state file keeps its original for the next run (ADR-0078; `Driver::full_where_not_handed_back` in `crates/hwcockpitd/src/restore.rs`, called from `crates/hwcockpitd/src/recovery.rs`; test `a_control_that_will_not_go_back_is_left_at_full` there). The log says so for each with "could not hand back - left at full". A graphics card or a USB device whose own writer is still handing back is left to that writer. What is missing is in the lines before – mostly missing rights or a chip that this version cannot operate. The run can be repeated as often as needed.

After a restart of the machine, the mode is moot: the firmware has set the registers again itself at start-up. The run says so and ends with 0.

## Diagnostic bundle

**The window builds it** (ADR-0017): one text file with the hardware report, the system state, the configuration and the last two days of the service's, the window's and the command line's log, the last megabyte of each file. Before it is shown, this session's account, its domain, the computer's name and the user's profile folder are replaced, and every `user="…"` of the service's log becomes `user="<account>"`. A SID that carries the identifier of a machine or a domain - an operator's, a program's account, one in a log - keeps only the account's number (`S-1-5-21-<domain-id>-1001`), any other SID longer than the well-known ones becomes `<sid>`, and the well-known ones (`S-1-5-18`, `S-1-5-32-544`, `S-1-1-0`) stay readable, since they say which group was meant and nothing about the machine (`sids_hidden`). The window shows the file and saves it where the person says, and sends nothing (`crates/hwcockpit-ui/src/bundle.rs`, errands `Bundle` and `SaveBundle` in `crates/hwcockpit-ui/src/control.rs`; tests `the_names_of_this_session_are_replaced`, `every_account_of_the_service_s_log_is_replaced`, `the_sids_of_accounts_are_hidden_and_the_well_known_ones_stay` and `what_is_no_sid_is_left_alone`). On the settings page it is the second action of the card "Hardware-Bericht", "Diagnosepaket erstellen …", which needs no right and no running service (`crates/hwcockpit-ui/src/pages/settings/report.rs`). What the service cannot answer - it is not running - is said in its section, and the logs come all the same.

By hand, too: **the service's log** is in `%ProgramData%\HardwareCockpit\logs\hwcockpitd.<date>.log`, one file per day, the last seven. It contains warnings and errors. The service writes more at a higher log level – in the UI under *Einstellungen → Dienst* (*Settings → Service*) or in a command prompt as administrator with `hwcockpit log-level info` (back with `hwcockpit log-level warn`). That applies immediately, without a restart; `hwcockpit log-level` without a level shows what applies. The environment variable `HWCOCKPIT_LOG` in the service configuration takes precedence over the setting.

**Warnings are written at once, details a moment later** (ADR-0235). Warnings, errors, the report of a panic and the audit are written by the thread that says them, so they are on disk before the service stops for whatever reason. Lines at "Info" and "Ausführlich" ("Verbose") wait in a queue of 1,024 lines that a thread of its own writes, so that a disk that stalls does not hold up the control loop. Two consequences when reading a file: a warning can stand a few lines above an "Info" line that was said before it – the time at the start of each line is the order –, and where the disk did not keep up and the queue was full, a warning "lines of detail were dropped" says with `dropped` how many are missing and with `since` from when. A clean stop waits at most half a second for what is still queued; a stop after a panic or a hang does not wait, so the last details before it can be missing (`QUEUE_LINES`, `DRAIN_DEADLINE`, `Queue` and `Logging::drain` in `crates/hwcockpitd/src/logging.rs`; tests `a_line_at_info_reaches_the_file_through_the_thread`, `a_warning_is_in_the_file_when_the_call_returns`, `a_full_queue_drops_and_the_next_line_says_how_many` and `the_queued_detail_counts_against_the_day` in the same file).

**A source that answers late says so** (ADR-0140). "source is still inside a read - its values are going stale" names a source - `backend="cpu/0"`, or a part of one, `backend="cpu/0 (cores)"` - whose read has run for more than three intervals; it is written once for as long as that lasts. When the read comes back, "a read took longer than its values keep" says in `took_ms` how long it took. Both are warnings and stand in the file at the default level. A read longer than its interval and shorter than that is "a read took longer than its interval", at the level "Info" (`crates/hwcockpitd/src/control.rs`, `Word::say`).

**A daily file takes at most 50 MiB of details** (ADR-0030). Once it is full, only warnings and errors go into it for the rest of the day; a line in the log says where that happened. Whoever is searching at "Ausführlich" ("Verbose") should therefore search on the same day. At 100 MiB the day's file takes nothing more, warnings included, and its last line says so (ADR-0202; `DAY_CLOSE` and `CLOSED` in `crates/hwcockpit-platform/src/logsize.rs`).

**A refusal is written once a minute** (ADR-0202). A request refused, a connection refused or one closed for flooding, for sending more than 8 MiB in a second, or for an oversized message is written the first time with its time; the same again from the same account in the following minute is only counted. The next line of it, or a line "refused again in the last minute", gives the count in `held_back` (`Throttle` in `crates/hwcockpitd/src/logging.rs`, `Refusals` in `crates/hwcockpitd/src/ipc.rs`). That line comes within ten seconds of the minute's end even when no client is connected any more, and a stop of the service says what is still counted (`say_until_stopped`, tests `a_count_is_said_after_its_minute_without_a_client` and `a_stop_says_the_count_of_a_minute_not_yet_over`).

**Every line says what it belongs to**. What is written in the control loop begins with `cycle{n=…}`, the number of the pass since start-up. What belongs to a connection begins with `connection{session=…}`, from setup to teardown; which account a session is, says the audit only, in its line "client connected" (ADR-0203; it said `user="…"` here until 2026-10-25). This way the lines of one pass or of one client can be gathered together. Both are also in front of the line at the default level "Warnung" ("Warning"), because they are created at level `warn` for that purpose (`crates/hwcockpitd/src/control.rs`, `cycle_span`; `crates/hwcockpitd/src/ipc/transport.rs`, `connection_span`; test `a_warning_names_its_pass_and_its_connection` in `crates/hwcockpitd/src/logging.rs`). The UI's log page (`log.tail`) does not show this prefix, only the file does.

**The audit** – who made which writing request and with what result, at level "Ausführlich" also every other request with the account – is in a file of its own, `%ProgramData%\HardwareCockpit\audit\hwcockpitd-audit.<date>.log`, which only SYSTEM and administrators may read (ADR-0084). A diagnostic report does not contain it. Evidence: `crates/hwcockpitd/src/logging.rs`, `audit_layer`, and `crates/hwcockpitd/src/folders.rs`.

**The Windows event log** is off by default (ADR-0031) – except for a few events that are written whatever `general.event_log` says, because each is a fan that may stand where nobody chose or a report needed after the fact: the panic report (`panic_report`), a bus another program holds and its end (`bus_held`, `bus_free`), a data folder the service could not secure (`data_directory_unsafe`), an output given up on and its return (`control_undriveable`, `control_driven_again`), every output with its firmware for want of the emergency rule's source and the takeover after it (`lost_source_handback`, `lost_source_takeover`), an unreadable state file (`state_unreadable`), a second run that found another holding the hardware (`already_running`), and a start that did not reach its control loop in time with outputs an earlier run left driven (`start_stalled`, ADR-0256). Evidence: `ALWAYS` in `crates/hwcockpitd/src/eventlog.rs`, which `Events::on_event` there lets through whatever the setting. When switched on, the service writes besides them the few events that an administrator needs to know – service not started, emergency rule on and off where it moves an output (ADR-0139), handback failed, rescue after a crash, configuration unreadable, hanging control loop, panic – all under the source `HardwareCockpit` into *Windows Logs > Application*. Switch it on in a command prompt as administrator with `hwcockpit event-log on` (back with `hwcockpit event-log off`); without an argument the command shows how it stands. Everything else is still only in the log file.

| Level | What is added |
|---|---|
| Fehler (Error) | errors only – and the audit |
| Warnung (default) | what went wrong and was survived; an error that recurs every cycle, once at its start and at every change |
| Info | what the service does: configuration taken over, duty changed and why, output handed back, clients, end of a persisting error |
| Ausführlich | one line per control cycle with all readings, duties and the duration (`cycle`); every write access (`duty written`); every request with duration (`request`); every calibration step; the raw bytes of every control output of the mainboard chip – mode, target and actual value – at detection and whenever one changes (`fan output registers`); every register that a takeover or handback writes, with old and new byte (`register written`); the repetitions of persisting errors |

"Ausführlich" writes several lines per second – with a fully populated mainboard roughly one to two kilobytes, so 100 to 200 MB a day and, over seven retained days, more than a gigabyte. Switch it on for troubleshooting and set it back afterwards. Folders named `…untrusted-<time>-<hex>` next to `state`, `backups` or `logs` were set aside by the service because they belonged to another account or shut the service out (ADR-0260) (`02-architecture/security-model.md`, T15). They belong in a bug report if nobody knows where they come from.

**The UI's log** is per user in `%LOCALAPPDATA%\HardwareCockpit\logs\ui.<date>.log`, one file per day, the last seven (ADR-0017). It contains errors from the notification area, at autostart and when opening the window, which cannot be seen anywhere else, and a panic of the window's process with its thread, place and backtrace
- the only trace of a window that simply disappeared (`crates/hwcockpit-ui/src/logging.rs`, `report_panics`; test `a_panic_is_written_to_the_log_and_recorded_for_the_next_start`). It writes more if the UI is started with the variable `HWCOCKPIT_LOG=info` (or `debug`) set. Passed on by hand, it should lose account names and user paths first; the diagnostic bundle does that by itself.

A panic of the window, or a run in which no renderer could draw it - not even the processor through WARP - is also recorded beside the log, as `ui.panicked` or `ui.undrawn`, and the next start of the window says it once in a notification that points at the log; the file is removed once the notification was handed over (`crates/hwcockpit-ui/src/last_run.rs`; tests `what_the_last_run_left_is_said_once_at_the_next_start`, `what_could_not_be_said_is_kept_for_the_start_after`). Within one run, a renderer that failed is not tried again: once none is left, a notification says at once that the window cannot be shown until HardwareCockpit is started anew, and every later press on the tray icon says it again rather than trying again (`Renderers`, `undrawn` and `undrawable` in `crates/hwcockpit-ui/src/app.rs`; tests `a_renderer_that_failed_is_not_tried_again`, `a_press_on_the_tray_says_the_window_cannot_be_drawn`, `a_window_no_renderer_draws_is_said_at_once_and_recorded_for_the_next_start`). An error the renderer reports while it draws is a line in the log, "the renderer reported an error", and the window carries on; a renderer whose device the graphics driver lost - a reset of the driver, a driver installed meanwhile - is a line as well, and a new renderer takes its place for the same window: the page, a curve draft not stored, an open dialog, a window minimised or maximised and where it stands all stay, and the start screen does not come again. The new renderer is looked for as at opening, the lost one first, and is sent the window's textures - the font atlas and the icons - again; where none draws any more, the window goes as one that opens without a renderer does (decided on 2026-11-14; `watch_device`, `swaps`, `App::swap_renderer` and `send_textures_again` in `crates/hwcockpit-ui/src/app.rs`; tests `a_renderer_s_errors_are_said_and_its_loss_wakes_the_loop`, `a_lost_renderer_is_replaced_while_it_draws_the_window`, `a_new_renderer_is_given_every_texture_the_window_draws_with`). That the swap keeps the window and its state follows from the code - it touches nothing but the renderer - and no test drives it: a real window and a real loss of a device take an event loop and a graphics driver. A window run against the made-up service (`--mock`) keeps its log and these records in `%TEMP%\HardwareCockpit-mock\logs\` instead (`own_folder` in `crates/hwcockpit-ui/src/mock.rs`).

**The command line's log** lies beside it, as `%LOCALAPPDATA%\HardwareCockpit\logs\cli.<date>.log` - one file per day, the last seven, `warn` unless `HWCOCKPIT_LOG` says otherwise, the rules of the UI's log (`crates/hwcockpit-platform/src/userlog.rs`; test `the_command_line_writes_a_file_of_its_own`). It holds a command that did not succeed, by its name and exit code and without its arguments (`log_the_end` in `crates/hwcockpit/src/main.rs`; test `a_command_that_failed_is_a_line_of_the_log`), and a panic with its place and backtrace. That matters for the runs the window starts elevated, whose error output nobody sees. The folder is that of the account the command runs as: a run elevated with another account's credentials writes to that account's profile. The diagnostic bundle collects the last two days of it, from the folder of the account the window runs as, under "Command-line log" and cleaned as the other logs are (`log_sections` in `crates/hwcockpit-ui/src/bundle.rs`; test `the_command_line_s_log_is_collected_and_cleaned`).

### Reading a backtrace

A panic in the service is written to its log with the place and a backtrace (`crates/hwcockpitd/src/panic.rs`, `install`), and one in the window to the UI's log in the same form (`crates/hwcockpit-ui/src/logging.rs`, `report_panics`); the command line writes it to its error output and to its log (`crates/hwcockpit/src/main.rs`, `report_panics`). The place, `at=`, is compiled into the program and needs nothing else: a file of the working tree as `crates\…`, one of a dependency as `cargo\registry\src\…`, because the build rewrites the paths (ADR-0196, `scripts/build-paths.ps1`).

The frames of the backtrace are named by the program at the moment it takes the backtrace, from the PDB that lies beside it. The package carries no PDB, so a backtrace from an installation as shipped is a column of `<unknown>` - with no addresses either, nothing a PDB could be applied to afterwards. To read the next one:

1. Take the symbol archive of exactly the release that is installed (`07-operations/release-process.md`, section 2) and compare it with its `.sha256`. A PDB from another build, even of the same version, is not taken: the frames stay `<unknown>`.
2. Put each PDB, under the name it has in the archive, into the installation folder beside its program: `hwcockpitd.pdb` beside `hwcockpit-service.exe`, `hwcockpit.pdb` beside `hwcockpit-cli.exe`, `hwcockpit_ui.pdb` beside `hwcockpit-ui.exe`. Renamed after the program, it is not found.
3. Restart the program and let the fault happen again. Its backtrace names functions, files and lines: the project's files as `hwcockpit\crates\…`, its dependencies' as `cargo\registry\src\…`, the standard library's as `/rustc/<hash>/library\…`.

Tried on 2026-10-24 with a test program built with the release profile's `debug = "line-tables-only"`: with the PDB beside it, without it, with the PDB of another build and with the program renamed.
