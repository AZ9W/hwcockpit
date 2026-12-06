// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Standalone hardware report for machines the developer cannot reach.
//!
//! Started with `hwcockpitd --diagnose`. It detects the Super I/O chips, reads
//! their hardware monitor registers and writes everything into one text file
//! that can be sent back. Nothing else runs: no service, no control loop, no
//! IPC.
//!
//! # What it does to the machine
//!
//! Reads. Detection puts the chip into configuration mode and leaves it again,
//! and reading a register writes its address first - both are described in
//! `hwcockpit_hw::motherboard::superio` and `hwcockpit_hw::motherboard::hwm`. No fan register, no control
//! mode and no chip configuration is written, so there is nothing to restore
//! afterwards and no fan changes its speed.
//!
//! The board's embedded controller (ADR-0181) only where the board is listed
//! and the configuration has it switched on: its registers of banks 0 and 1
//! are read as a cycle reads them - the bank register read, switched for
//! bank 1 and put back (`hwcockpit_hw::motherboard::asus_ec`).
//!
//! The processor's power facts and, on AMD, each core's registers and the
//! regulator's words are read as the service reads them
//! (`hwcockpit_hw::cpu::CpuReadings`, `hwcockpit_hw::rapl::LimitedTime`).
//!
//! The memory modules' SMBus (ADR-0180) only where the firmware names DDR3,
//! DDR4 or DDR5, and without the service only: the service's report shows
//! the scan the service made at its start. The scan is the service's own
//! (`crate::memory::scan_bus`): the controller's module, the SMBus lock, and
//! the closed set of reads in `hwcockpit_hw::memory::spd`.
//!
//! The SMU's power table (ADR-0183) only where the configuration has
//! `general.smu_table` switched on: then its resolve and its copy are sent
//! as the service sends them (`hwcockpit_hw::cpu::smu`). Switched off, no
//! command goes to the SMU.
//!
//! The batteries (ADR-0186) through Windows' battery class on a handle that
//! can only read, with the closed set of queries in
//! `hwcockpit_hw::battery::Query`: never the serial number, the unique ID or
//! the manufacture date.
//!
//! An ASUS notebook's fans (ADR-0185) through the firmware's status query,
//! for the fixed IDs the service asks (`hwcockpit_hw::acpi::asus::asked`): on
//! a listed model its row's fans and the fan mode, on another ASUS model
//! only with `general.asus_firmware_fans` on, the closed set of three fans.
//! On another maker's machine WMI is not touched.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// Runs the report and writes it next to the executable.
///
/// Returns the path of the file that was written.
pub(crate) fn run() -> Result<PathBuf> {
    let report = build(&Asked::stored());
    let path = report_path(&report.token)?;
    // A file of its own, never one that is there already, as the detailed
    // report's (`measure.rs`): this runs elevated, beside a program that may
    // lie in a folder its user may change, and a link put at the name would
    // have had the write follow it.
    let mut file = hwcockpit_platform::folder::create_new_where_asked(&path)
        .with_context(|| format!("creating the report at {}", path.display()))?;
    std::io::Write::write_all(&mut file, report.text.as_bytes())
        .with_context(|| format!("writing the report to {}", path.display()))?;
    Ok(path)
}

/// What a report is built with besides the hardware: the switches of the
/// configuration in force, and what the running service keeps.
pub(crate) struct Asked {
    /// The switch `general.embedded_controller` (ADR-0181): only with it on
    /// are the EC's registers read, and only on a listed board.
    pub(crate) embedded_controller: bool,
    /// The switch `general.smu_table` (ADR-0183): only with it on is the
    /// SMU sent a command and its table read.
    pub(crate) smu_table: bool,
    /// The switch `general.asus_firmware_fans` (ADR-0185): only with it on
    /// is the firmware of an ASUS model not listed asked for its fans; a
    /// listed model is asked without it.
    pub(crate) asus_firmware_fans: bool,
    /// Why the stored configuration was not read, for the standalone run;
    /// `None` where it was, or where the running service hands over its
    /// own. The switches above then count as off, and the report says why
    /// ([`write_configuration`]).
    pub(crate) unread: Option<Unread>,
    /// What the running service keeps; `None` for `hwcockpitd --diagnose`,
    /// which looks for itself.
    pub(crate) running: Option<Running>,
}

/// Why the standalone run did not read the stored configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unread {
    /// The run is not elevated: since ADR-0265 only the system and the
    /// administrators may open `config.json`, so a run without the rights
    /// is refused it - not a damaged file, and not one that is missing.
    NotElevated,
    /// The run is elevated and the file was refused all the same: what the
    /// store said.
    Refused(String),
}

/// What the running service found and keeps, for its report.
pub(crate) struct Running {
    /// What the service's scan of the SMBus did at its start (ADR-0180):
    /// shown rather than scanned again. `None` where it did not look.
    pub(crate) module_scan: Option<crate::memory::BusScan>,
    /// What the service's reading of the SMU's table says of itself
    /// (ADR-0183), as `system.info` carries it.
    pub(crate) smu: Option<hwcockpit_ipc::SmuTable>,
    /// What the service's source of the notebook's fans says of itself and
    /// keeps of its calls (ADR-0185); `None` where there is none.
    pub(crate) notebook_fans: Option<(hwcockpit_ipc::NotebookFans, crate::notebook_fans::Record)>,
}

impl Asked {
    /// The switches of the stored configuration, for the standalone run:
    /// off where there is none or it cannot be read - nothing is read from
    /// the EC, and nothing sent to the SMU, that nobody switched on.
    pub(crate) fn stored() -> Self {
        Self::from_loaded(
            crate::settings::Store::open().and_then(|store| store.load()),
            hwcockpit_platform::is_elevated().unwrap_or(false),
        )
    }

    /// [`Asked::stored`] from what the store answered and whether the run
    /// is elevated. A file that could not be read is said, not passed over
    /// as switched off: without elevation as a file only an administrator
    /// may open (ADR-0265), elevated with what the store said.
    fn from_loaded(
        loaded: Result<crate::settings::Loaded, crate::settings::StoreError>,
        elevated: bool,
    ) -> Self {
        let (general, unread) = match loaded {
            // A file to convert is read converted and not written back: the
            // service does that, and this run is not the service.
            Ok(
                crate::settings::Loaded::Stored(config)
                | crate::settings::Loaded::Converted(config, _)
                | crate::settings::Loaded::Fresh(config),
            ) => (Some(config.general), None),
            Err(_) if !elevated => (None, Some(Unread::NotElevated)),
            Err(problem) => (None, Some(Unread::Refused(problem.to_string()))),
        };
        Self {
            embedded_controller: general
                .as_ref()
                .is_some_and(|general| general.embedded_controller),
            smu_table: general.as_ref().is_some_and(|general| general.smu_table),
            asus_firmware_fans: general
                .as_ref()
                .is_some_and(|general| general.asus_firmware_fans),
            unread,
            running: None,
        }
    }
}

/// A diagnostic report, built in memory: its text and what it calls itself.
pub(crate) struct Report {
    /// The report itself.
    pub(crate) text: String,
    /// What it calls itself, for the file name.
    ///
    /// The same token the header carries, so a file and its contents can be
    /// matched without either naming the machine.
    pub(crate) token: String,
}

/// Builds the report and hands it back as text.
///
/// Split out so the running service can answer `diagnostics.report` with the
/// same report the standalone run writes to a file - one report, one format,
/// one thing to read. It detects and reads afresh rather than using what the
/// service holds: a report whose point is to show what the hardware says must
/// not be filtered through the interpretation it is meant to check.
///
/// Inside the service this holds the bus lock for the length of a register
/// block, and asks every drive on the machine what it is. Since ADR-0060 the
/// control loop no longer waits for either: it reads the mainboard chip itself
/// and copies a snapshot for everything else. What can still wait is the
/// connection that asked - so only one report is built at a time, and a second
/// asker is told `busy` (ADR-0068, `ipc::Reports`).
///
/// One thing the running service's report does not read afresh: the
/// memory modules' SMBus. The service scanned it once at its start and
/// keeps every call it made (`Running::module_scan`); a second scan from
/// the report would load the controller's module a second time beside the
/// service's, for calls the first has recorded already. `hwcockpitd
/// --diagnose`, with no service, scans as the service's start does.
///
/// `asked` carries the switches of the configuration in force: the EC's
/// registers only with `embedded_controller` on (ADR-0181), the SMU's table
/// only with `smu_table` on (ADR-0183).
pub(crate) fn build(asked: &Asked) -> Report {
    // Without a salt nothing that names a machine or a device is written at
    // all: see `Pseudonyms`. A report missing its serial numbers is still
    // worth reading; one that pretends to hide them is not.
    let names = Pseudonyms::draw();
    let mut report = String::with_capacity(16 * 1024);
    write_header(&mut report, names.as_ref());
    write_windows(&mut report, &hwcockpit_platform::os::read());

    let elevated = hwcockpit_platform::is_elevated().unwrap_or(false);
    let _ = writeln!(
        report,
        "Elevated:     {}",
        if elevated { "yes" } else { "NO" }
    );
    write_configuration(&mut report, asked.unread.as_ref());

    let driver = hwcockpit_hw::driver_status();
    write_driver(&mut report, &driver);
    write_module(&mut report);
    // Before anything takes a lock: from then on this process keeps its own
    // handle (ADR-0101), and the watch would find its own object.
    write_bus_mutexes(&mut report);

    if !elevated {
        // Stopping here is the honest outcome. Without elevation the driver
        // refuses access, and the run would look exactly like a machine with no
        // supported chip - the one result that must never be guessed at.
        let _ = writeln!(report);
        let _ = writeln!(
            report,
            "STOPPED: no administrator rights. Detection needs them; without them a"
        );
        let _ = writeln!(
            report,
            "machine with a perfectly good chip looks like a machine without one."
        );
        let _ = writeln!(report, "Start the tool again as administrator.");
    } else if driver.is_usable() {
        write_survey(&mut report);
        write_processor(&mut report);
    } else {
        let _ = writeln!(report);
        let _ = writeln!(
            report,
            "STOPPED: PawnIO is not available, so no chip can be reached."
        );
        let _ = writeln!(report, "{}", remedy(&driver));
    }

    let reachable = elevated && driver.is_usable();
    write_controllers(&mut report, names.as_ref());
    write_graphics_sections(&mut report);
    write_drives(&mut report, names.as_ref());
    write_memory(&mut report);
    write_memory_bus(&mut report, asked.running.as_ref(), reachable);
    write_wireless(&mut report);
    write_battery(&mut report);
    write_embedded_controller(&mut report, asked.embedded_controller, reachable);
    write_notebook_fans(
        &mut report,
        asked.asus_firmware_fans,
        elevated,
        asked
            .running
            .as_ref()
            .and_then(|running| running.notebook_fans.as_ref()),
    );
    write_smu(
        &mut report,
        asked.smu_table,
        reachable,
        asked
            .running
            .as_ref()
            .and_then(|running| running.smu.as_ref()),
    );

    // A run that dies halfway through would otherwise leave a file that looks
    // complete. This marker is what makes truncation visible.
    let _ = writeln!(report);
    let _ = writeln!(report, "-- end of report --");

    Report {
        text: report,
        token: names.map_or_else(|| "unnamed".to_owned(), |names| names.token),
    }
}

/// Writes why the stored configuration was not read, under the line that
/// says whether the run is elevated; nothing where it was read. Its three
/// switches - the EC's registers, the SMU's table, an unlisted notebook's
/// fans - then count as off, and the sections below say "off" for them: this
/// line says that "off" was not read from a file.
fn write_configuration(report: &mut String, unread: Option<&Unread>) {
    match unread {
        None => {}
        Some(Unread::NotElevated) => {
            let _ = writeln!(
                report,
                "Configuration: not read - only an administrator may open it (ADR-0265); its switches count as off below."
            );
        }
        Some(Unread::Refused(problem)) => {
            let _ = writeln!(
                report,
                "Configuration: not read ({problem}); its switches count as off below."
            );
        }
    }
}

/// The processor's particulars as `system.info` says them (ADR-0285): the
/// stepping, the threads, the socket where the firmware names one, each
/// kind of cache on a line and the instruction sets.
fn write_particulars(report: &mut String, said: &hwcockpit_ipc::ProcessorParticulars) {
    let _ = writeln!(report, "Stepping:     {}", said.stepping);
    if let Some(threads) = said.threads {
        let _ = writeln!(report, "Threads:      {threads}");
    }
    let _ = writeln!(
        report,
        "Socket:       {}",
        said.socket
            .as_deref()
            .unwrap_or("not named by the firmware")
    );
    for cache in &said.caches {
        let ways = match (cache.ways, cache.fully_associative) {
            (_, true) => ", fully associative".to_owned(),
            (Some(ways), false) => format!(", {ways}-way"),
            (None, false) => String::new(),
        };
        let _ = writeln!(
            report,
            "Cache:        L{} {}: {} x {} KiB{ways}",
            cache.level,
            cache.kind,
            cache.count,
            cache.bytes / 1024
        );
    }
    let _ = writeln!(
        report,
        "Instructions: {}",
        if said.instruction_sets.is_empty() {
            "none named".to_owned()
        } else {
            said.instruction_sets.join(" ")
        }
    );
}

/// Writes what the processor says about itself (ADR-0020, F-050).
///
/// It was missing, and the gap had a price. A report from the validation
/// machine on 2026-09-26 listed no processor at all, while the readings
/// recorded on the same machine hold four core temperatures and a `TjMax` of
/// 105, so the two could not be held against each other.
///
/// Read afresh like everything else here, through a module of its own: the
/// point of the report is to show what the hardware says, not what the
/// service made of it.
fn write_processor(report: &mut String) {
    let _ = writeln!(report);
    let _ = writeln!(report, "Processor");
    let _ = writeln!(report, "---------");

    // The one the running service holds, or the first of this process: a report
    // asked for every few minutes used to load and leak a copy each time.
    let library = match hwcockpit_hw::pawnio::Library::shared() {
        Ok(library) => library,
        Err(problem) => {
            let _ = writeln!(report, "FAILED: {problem}");
            return;
        }
    };
    let mut temperature = match hwcockpit_hw::cpu::CpuReadings::open(library) {
        Ok(Some(temperature)) => temperature,
        Ok(None) => {
            let _ = writeln!(
                report,
                "This build reads no temperature from this processor."
            );
            let _ = writeln!(
                report,
                "Not a fault of the machine - the emergency rule then has no source"
            );
            let _ = writeln!(report, "and nothing is taken over (ADR-0020).");
            return;
        }
        Err(problem) => {
            let _ = writeln!(report, "FAILED: {problem}");
            return;
        }
    };

    let processor = temperature.processor();
    let _ = writeln!(report, "Brand:        {}", processor.brand);
    let _ = writeln!(
        report,
        "Family:       0x{:X}  Model: 0x{:X}",
        processor.family, processor.model
    );
    write_particulars(report, &crate::cpu::particulars());
    let _ = writeln!(report, "Module:       {}", temperature.module());
    let _ = writeln!(report, "Reading:      {}", temperature.reading().name());

    match temperature.tj_max() {
        Some(celsius) => {
            let _ = writeln!(report, "TjMax:        {celsius} degC");
        }
        None => {
            let _ = writeln!(report, "TjMax:        not reported by this processor");
        }
    }
    match temperature.limit() {
        hwcockpit_hw::cpu::Limit::Throttle(celsius) => {
            let _ = writeln!(report, "Throttles at: {celsius} degC (reported)");
        }
        hwcockpit_hw::cpu::Limit::Stated(celsius) => {
            // No register names it, but AMD states it for this part, and the
            // service takes that figure, in Tctl (ADR-0172).
            let _ = writeln!(
                report,
                "Throttles at: no register reports it - AMD states {celsius} degC Tctl"
            );
            let _ = writeln!(report, "              for this part (ADR-0172)");
        }
        hwcockpit_hw::cpu::Limit::Unreported => {
            // On Zen no register names it, so the service assumes one
            // (ADR-0020). Saying which is the whole point of a report.
            let _ = writeln!(
                report,
                "Throttles at: no register reports it - the service assumes 95 degC"
            );
            let _ = writeln!(report, "              (ADR-0020)");
        }
    }

    match temperature.read() {
        Ok(Some(celsius)) => {
            let _ = writeln!(report, "Now:          {celsius} degC");
        }
        Ok(None) => {
            let _ = writeln!(report, "Now:          - (said nothing this time)");
        }
        Err(problem) => {
            let _ = writeln!(report, "Now:          FAILED: {problem}");
        }
    }

    write_parts(report, &temperature);

    write_package_power(report, library, &temperature);

    if processor.vendor == hwcockpit_hw::cpu::Vendor::Intel {
        write_telemetry(report, library);
    }

    write_power(report, library, &temperature);
    write_amd_cores(report, &mut temperature);
}

/// The processor's telemetry (ADR-0184): the discovery table as the service
/// walks it, each region's GUID, where it lies, and whether the service
/// reads it or why not - so that a machine whose GUIDs the table lacks
/// brings them in its report. No sample is read here.
fn write_telemetry(report: &mut String, library: &'static hwcockpit_hw::pawnio::Library) {
    use hwcockpit_hw::cpu::telemetry::{self, TelemetryError};
    let device = match telemetry::open(library) {
        Ok(device) => device,
        Err(TelemetryError::NotLoaded(problem)) => {
            let _ = writeln!(
                report,
                "Telemetry:    the module does not load here ({problem})"
            );
            return;
        }
        Err(problem) => {
            let _ = writeln!(report, "Telemetry:    FAILED: {problem}");
            return;
        }
    };
    let identity = device.identity();
    let _ = writeln!(
        report,
        "Telemetry:    {:04X}:{:04X} at {:02x}:{:02x}.{:x}, {:#x} bytes of BAR0 mapped",
        identity.vendor,
        identity.device,
        identity.place.0,
        identity.place.1,
        identity.place.2,
        identity.mapped
    );
    let found = match device.discover() {
        Ok(found) => found,
        Err(problem) => {
            let _ = writeln!(report, "              discovery FAILED: {problem}");
            return;
        }
    };
    if let Some(problem) = found.problem {
        let _ = writeln!(report, "              table not walked: {problem}");
    }
    for region in &found.regions {
        let verdict = region.not_read.map_or_else(
            || "read".to_owned(),
            |why| format!("not read: {}", why.code()),
        );
        let _ = writeln!(
            report,
            "  GUID {:#010x} at {:#07x}, access type {}, {} ({verdict})",
            region.entry.guid,
            region.entry.offset,
            region.entry.access,
            region
                .layout
                .map_or("not in the table", |layout| layout.file),
        );
    }
}

/// The temperature and voltage of each core, or the temperature of each
/// chiplet.
///
/// Per core on Intel, per chiplet on AMD, and never both: they are not the same
/// thing and are not called the same thing (ADR-0045). A chiplet holds up to
/// eight cores, so two of them announced as cores would stand for sixteen.
///
/// The voltage stands beside the temperature because the two together are
/// what readings recorded on the same machine can be laid against. That
/// comparison is how the voltage came to be read per core at all: one
/// unpinned read returned nought on that machine, and only the second
/// source, with fourteen different voltages core by core, showed that the
/// cores do not share a rail (`per_core_voltage` in `hwcockpit-hw`).
///
/// The clock and the load are not here, and cannot be: both are differences
/// over a stretch of time, and a report is one moment (ADR-0049). A line says
/// so rather than leaving a reader to wonder which of the four is missing.
fn write_parts(report: &mut String, temperature: &hwcockpit_hw::cpu::CpuReadings) {
    let say = |celsius: &Option<f32>| match celsius {
        Some(degrees) => format!("{degrees} degC"),
        None => "- (said nothing)".to_owned(),
    };

    let cores = temperature.per_core();
    if cores.is_empty() {
        let _ = writeln!(report, "Cores:        none read");
    } else {
        let volts = temperature.per_core_voltage();
        let _ = writeln!(report, "Cores:        {}", cores.len());
        for (index, celsius) in cores.iter().enumerate() {
            // A core with no voltage is not an error: on the Core Ultra 7
            // 155H the last two cores report none, which is worth seeing in
            // the column rather than hiding. The service offers no voltage
            // sensor for them (`voltage_cores` in `cpu.rs`); the report
            // shows every core.
            let volt = match volts.get(index) {
                Some(Some(one)) => format!("{one:8.3} V"),
                Some(None) => "       - V".to_owned(),
                None => String::new(),
            };
            let _ = writeln!(
                report,
                "  Core #{:<3} {:<18} {}",
                index + 1,
                say(celsius),
                volt
            );
        }
        if volts.is_empty() {
            let _ = writeln!(report, "              (no voltage read on this processor)");
        }
        // On AMD the clock is shown after all, from two sweeps a moment
        // apart, with the voltage asked for and the power that come of the
        // same sweep ("Processor cores (AMD)").
        let _ = writeln!(
            report,
            "{}",
            if temperature.processor().vendor == hwcockpit_hw::cpu::Vendor::Amd {
                "              (load is a difference over time - not in a one-shot report; the clock is under \"Processor cores (AMD)\")"
            } else {
                "              (clock and load are differences over time - not in a one-shot report)"
            }
        );
    }

    let chiplets = temperature.per_ccd();
    if !chiplets.is_empty() {
        let _ = writeln!(
            report,
            "Chiplets:     {} (Tdie, not the same reference as the package)",
            chiplets.len()
        );
        for (at, celsius) in temperature.ccd_indices().iter().zip(&chiplets) {
            let _ = writeln!(report, "  CCD {:<5} {}", u16::from(*at) + 1, say(celsius));
        }
    }
}

/// The package's power, where the processor counts its energy.
fn write_package_power(
    report: &mut String,
    library: &'static hwcockpit_hw::pawnio::Library,
    temperature: &hwcockpit_hw::cpu::CpuReadings,
) {
    let counter = hwcockpit_hw::rapl::EnergyCounter::open(
        library,
        temperature.processor(),
        hwcockpit_hw::rapl::Domain::Package,
    );
    match counter {
        Ok(Some(mut counter)) => {
            // One reading is no reading: the counter measures energy, and a
            // power needs two moments to divide between. The first answer is
            // therefore always nothing, and saying so beats a dash that looks
            // like a failure.
            let _ = counter.read();
            std::thread::sleep(std::time::Duration::from_millis(200));
            match counter.read() {
                Some(watts) => {
                    let _ = writeln!(report, "Power:        {watts:.1} W");
                }
                None => {
                    let _ = writeln!(report, "Power:        - (two readings needed)");
                }
            }
        }
        Ok(None) => {
            let _ = writeln!(
                report,
                "Power:        no energy counter this module can read"
            );
        }
        Err(problem) => {
            let _ = writeln!(report, "Power:        FAILED: {problem}");
        }
    }
}

/// The domains whose time held back by power is counted, in the order the
/// report names them (`rapl::LimitedTime`).
const LIMITED: [(hwcockpit_hw::rapl::Domain, &str); 3] = [
    (hwcockpit_hw::rapl::Domain::Package, "package"),
    (hwcockpit_hw::rapl::Domain::Cores, "cores"),
    (hwcockpit_hw::rapl::Domain::Memory, "memory"),
];

/// What the processor states of its power (Intel; what the example
/// `probe-cpu` found out on 2026-10-20, folded in as ADR-0160 decided):
/// the two package limits, the power information, the turbo steps, and
/// which of the three counters of time held back by power answer. Each
/// register read once, as the service reads it
/// (`CpuReadings::power_facts`, `LimitedTime::open`); none written.
fn write_power(
    report: &mut String,
    library: &'static hwcockpit_hw::pawnio::Library,
    temperature: &hwcockpit_hw::cpu::CpuReadings,
) {
    let processor = temperature.processor();
    let intel = processor.vendor == hwcockpit_hw::cpu::Vendor::Intel;
    // Only asked of an Intel processor: on another, nothing is loaded.
    let limited: Vec<(&str, Result<bool, String>)> = LIMITED
        .iter()
        .filter(|_| intel)
        .map(|(domain, name)| {
            let answer = match hwcockpit_hw::rapl::LimitedTime::open(library, processor, *domain) {
                Ok(counter) => Ok(counter.is_some()),
                Err(problem) => Err(problem.to_string()),
            };
            (*name, answer)
        })
        .collect();
    write_power_with(
        report,
        processor.vendor,
        &temperature.power_facts(),
        &limited,
    );
}

/// [`write_power`], with what was read handed in, so that a test writes it
/// from constructed registers. `limited` is per domain whether its counter
/// answers (`Ok(true)`), is not on this processor (`Ok(false)`) or was
/// refused, with the error.
fn write_power_with(
    report: &mut String,
    vendor: hwcockpit_hw::cpu::Vendor,
    facts: &hwcockpit_hw::cpu::PowerFacts,
    limited: &[(&str, Result<bool, String>)],
) {
    let _ = writeln!(report);
    let _ = writeln!(report, "Processor power (Intel)");
    let _ = writeln!(report, "-----------------------");
    if vendor != hwcockpit_hw::cpu::Vendor::Intel {
        // One line for the whole section: eight lines that each said the
        // same on the Ryzen machine (seen on 2026-10-21).
        let _ = writeln!(
            report,
            "Not read:     not an Intel processor - its power limits, power information, turbo ratios and limited-time counters are Intel's"
        );
        return;
    }

    let refused = "not read - the register is refused or absent, or no power units";
    let limit = |limit: Option<hwcockpit_hw::rapl::PowerLimit>| {
        limit.map_or_else(
            || "nought in the register - no limit".to_owned(),
            |limit| {
                format!(
                    "{:.3} W over {:.6} s, enabled {}, clamped {}",
                    limit.watts,
                    limit.window_s,
                    yes(limit.enabled),
                    yes(limit.clamped)
                )
            },
        )
    };
    let (first, second, locked) = facts.limits.as_ref().map_or_else(
        || (refused.to_owned(), refused.to_owned(), refused.to_owned()),
        |limits| {
            (
                limit(limits.first),
                limit(limits.second),
                yes(limits.locked).to_owned(),
            )
        },
    );
    let _ = writeln!(report, "PL1:          {first}");
    let _ = writeln!(report, "PL2:          {second}");
    let _ = writeln!(report, "Locked:       {locked}");
    let figure = |value: Option<f64>, unit: &str| {
        value.map_or_else(|| "-".to_owned(), |value| format!("{value:.3} {unit}"))
    };
    match &facts.info {
        Some(info) => {
            let _ = writeln!(
                report,
                "Power info:   TDP {}, minimum {}, maximum {}, longest window {}",
                figure(info.design_watts, "W"),
                figure(info.minimum_watts, "W"),
                figure(info.maximum_watts, "W"),
                figure(info.maximum_window_s, "s")
            );
        }
        None => {
            let _ = writeln!(report, "Power info:   {refused}");
        }
    }
    if facts.turbo_mhz.is_empty() {
        let _ = writeln!(
            report,
            "Turbo:        not read - the register is refused or absent"
        );
    } else {
        let steps: Vec<String> = facts
            .turbo_mhz
            .iter()
            .map(|mhz| format!("{mhz:.0}"))
            .collect();
        let _ = writeln!(report, "Turbo:        {} MHz", steps.join(" "));
    }
    for (name, answer) in limited {
        let said = match answer {
            Ok(true) => "answers".to_owned(),
            Ok(false) => "not on this processor - nothing asked".to_owned(),
            Err(problem) => format!("refused: {problem}"),
        };
        let _ = writeln!(report, "Limited {name:<8}{said}");
    }
}

/// `yes` or `no`.
fn yes(flag: bool) -> &'static str {
    if flag { "yes" } else { "no" }
}

/// How long the report waits between the two sweeps of an AMD processor's
/// cores: a clock and a power are differences, and the first sweep only
/// sets the counters they are taken against.
const SWEEP_APART: std::time::Duration = std::time::Duration::from_millis(200);

/// Each core of an AMD processor as the service sweeps it - its clock while
/// awake, the one the window shows, its effective clock (measured here,
/// not offered as a sensor; both here, to compare), the voltage it
/// asks for and its power - and the regulator's words with the
/// voltages made of them (ADR-0183; what the example `probe-cpu` found out,
/// folded in as ADR-0160 decided). Read afresh, as the rest of the
/// processor: two sweeps [`SWEEP_APART`], the second shown.
fn write_amd_cores(report: &mut String, temperature: &mut hwcockpit_hw::cpu::CpuReadings) {
    if temperature.processor().vendor != hwcockpit_hw::cpu::Vendor::Amd {
        write_amd_cores_with(report, None);
        return;
    }
    let _ = temperature.per_core_sweep();
    std::thread::sleep(SWEEP_APART);
    let sweep = temperature.per_core_sweep();
    let words = temperature.regulator_words();
    let processor = temperature.processor();
    write_amd_cores_with(
        report,
        Some((&sweep, words, (processor.family, processor.model))),
    );
}

/// What one AMD processor's sweep and regulator gave: the cores, the
/// regulator's words where its model's are known, and the family and model.
type AmdRead<'a> = (
    &'a [hwcockpit_hw::cpu::CoreReading],
    Option<hwcockpit_hw::cpu::RegulatorWords>,
    (u32, u32),
);

/// [`write_amd_cores`], with what was read handed in; `None` for a
/// processor that is not AMD's.
fn write_amd_cores_with(report: &mut String, read: Option<AmdRead<'_>>) {
    let _ = writeln!(report);
    let _ = writeln!(report, "Processor cores (AMD)");
    let _ = writeln!(report, "---------------------");
    let Some((sweep, words, (family, model))) = read else {
        let _ = writeln!(
            report,
            "Not an AMD processor - nothing of this section is read."
        );
        return;
    };
    let _ = writeln!(
        report,
        "Each core at the second of two sweeps {} ms apart: its clock while awake, its",
        SWEEP_APART.as_millis()
    );
    let _ = writeln!(
        report,
        "effective clock (the stretch averaged, sleep included; measured, not a sensor),"
    );
    let _ = writeln!(
        report,
        "the voltage it asks for (VID - a request, not a measurement) and its power."
    );
    if sweep.is_empty() {
        let _ = writeln!(report, "  no core answered");
    }
    let shown = |value: Option<f32>, decimals: usize, unit: &str| {
        value.map_or_else(
            || format!("{:>9} {unit}", "-"),
            |value| format!("{value:>9.decimals$} {unit}"),
        )
    };
    for (index, core) in sweep.iter().enumerate() {
        let _ = writeln!(
            report,
            "  Core #{:<3} {}  effective {}  {}  {}",
            index + 1,
            shown(core.mhz, 1, "MHz"),
            shown(core.effective_mhz, 1, "MHz"),
            shown(core.volts, 3, "V"),
            shown(core.watts, 2, "W")
        );
    }
    let Some(words) = words else {
        let _ = writeln!(
            report,
            "Regulator (SVI2): no words known for family 0x{family:X} model 0x{model:X} - not read."
        );
        return;
    };
    let _ = writeln!(
        report,
        "Regulator (SVI2), its words on the management network:"
    );
    let word = |(at, word): (u32, Option<u32>)| {
        word.map_or_else(
            || format!("0x{at:08X} = not read"),
            |word| format!("0x{at:08X} = 0x{word:08X}"),
        )
    };
    let volts = |volts: Option<f32>| {
        volts.map_or_else(
            || "no voltage (the plane does not report)".to_owned(),
            |volts| format!("{volts:.3} V"),
        )
    };
    let _ = writeln!(report, "  telemetry {}", word(words.telemetry));
    let _ = writeln!(
        report,
        "  core      {}  -> {}",
        word(words.core),
        volts(words.decoded.core_volts)
    );
    let _ = writeln!(
        report,
        "  SoC       {}  -> {}",
        word(words.soc),
        volts(words.decoded.soc_volts)
    );
}

/// Writes how a drive is divided, and what sits on each part (ADR-0042).
///
/// An empty list is not an empty drive: the partition table wants a handle
/// with read access, and a run without rights gets none. Said as such, so
/// nobody reads it as a drive with nothing on it.
fn write_partitions(report: &mut String, drive: &hwcockpit_hw::storage::Drive) {
    let Some(style) = drive.style else {
        let _ = writeln!(report, "  Partitions:  - (no read access to the table)");
        return;
    };
    let _ = writeln!(
        report,
        "  Partitions:  {} ({style:?})",
        drive.partitions.len()
    );
    for partition in &drive.partitions {
        let letter = partition
            .letter
            .map_or_else(|| "-".to_owned(), |letter| format!("{letter}:"));
        let free = partition
            .free
            .map_or_else(|| "- free".to_owned(), |bytes| format!("{bytes} free"));
        let _ = writeln!(
            report,
            "    #{:<3} {:<3} at {:>15}  {:>15} bytes  {:<9} {}",
            partition.number,
            letter,
            partition.offset,
            partition.bytes,
            format!("{:?}", partition.kind),
            free
        );
    }
}

/// Writes the report's graphics: each graphics class's section, in the
/// classes' order (`crate::graphics::CLASSES`, ADR-0178) - NVAPI's, then
/// ADL's. The graphics in a processor have none of their own.
fn write_graphics_sections(report: &mut String) {
    let sections: Vec<fn(&mut String)> = crate::graphics::CLASSES
        .iter()
        .filter_map(|class| class.report())
        .collect();
    write_graphics_sections_with(report, &sections);
}

/// [`write_graphics_sections`], with the sections handed in, so that their
/// order can be written in a test without a driver.
fn write_graphics_sections_with(report: &mut String, sections: &[fn(&mut String)]) {
    for section in sections {
        section(report);
    }
}

/// NVAPI's section of the report ([`write_graphics_with`]), the NVIDIA
/// class's (`crates/hwcockpitd/src/nvidia.rs`).
pub(crate) fn write_graphics(report: &mut String) {
    write_graphics_with(
        report,
        hwcockpit_hw::gpu::nvapi::probe,
        write_graphics_further,
    );
}

/// ADL's section of the report ([`write_graphics_amd_with`]), the AMD
/// class's (`crates/hwcockpitd/src/amd.rs`).
pub(crate) fn write_graphics_amd(report: &mut String) {
    write_graphics_amd_with(report, hwcockpit_hw::gpu::amd::probe, || {
        hwcockpit_hw::gpu::Adapter::of_vendor(0x1002).unwrap_or_default()
    });
}

/// Writes what NVAPI says about the graphics cards of this machine.
///
/// Outside the elevation gate: NVAPI is a user mode interface and needs no
/// rights of its own. The point of having it here **and** in the service's
/// log is to compare the two - ADR-0041 puts that comparison before any
/// write path, because an interface that answers an administrator in a
/// console and stays silent in session 0 would otherwise be found by the
/// first attempt to take a fan over.
///
/// The probe and the further readings are handed in ([`write_graphics`]),
/// so that a test writes it without a driver.
fn write_graphics_with(
    report: &mut String,
    probe: impl FnOnce() -> Result<Option<hwcockpit_hw::gpu::nvapi::Probe>, hwcockpit_hw::HwError>,
    further: impl FnOnce(&mut String),
) {
    let _ = writeln!(report);
    let _ = writeln!(report, "Graphics (NVAPI)");
    let _ = writeln!(report, "----------------");

    match probe() {
        Ok(None) => {
            let _ = writeln!(
                report,
                "No NVIDIA driver on this machine (nvapi64.dll absent)."
            );
        }
        Ok(Some(probe)) => {
            let _ = writeln!(report, "Interface:    {}", probe.interface);
            let _ = writeln!(report, "Cards:        {}", probe.cards.len());
            for (index, card) in probe.cards.iter().enumerate() {
                let _ = writeln!(report);
                let _ = writeln!(report, " [{index}] {}", card.name);
                for line in &card.sensors {
                    let _ = writeln!(report, "      {line}");
                }
                for line in &card.coolers {
                    let _ = writeln!(report, "      {line}");
                }
                let _ = writeln!(report, "      tachometer: {}", card.tachometer);
                // The newer coolers' interface, read only (2026-10-21): the
                // raw answer per cooler, or the status it was refused with.
                for line in card.fan_coolers.iter().chain(&card.fan_controls) {
                    let _ = writeln!(report, "      {line}");
                }
            }
            further(report);
        }
        Err(problem) => {
            let _ = writeln!(report, "NVAPI did not answer: {problem}");
        }
    }
}

/// What an NVIDIA card answers beyond its temperature and coolers, each
/// question with its answer or the status it was refused with, and what the
/// graphics kernel counts of every NVIDIA adapter (ADR-0161; what the example
/// `probe-nvapi` found out on 2026-10-17, folded in as ADR-0160 decided for
/// the probes).
fn write_graphics_further(report: &mut String) {
    use hwcockpit_hw::gpu::nvapi;

    // NVAPI's part inside the driver's gate as one, waiting at most its
    // patience for it: this runs on a request's thread, which must not hang
    // behind a call of the sampler's that does not come back (ADR-0175).
    if let Err(problem) = nvapi::within(nvapi::PATIENCE, || write_nvapi_further(report)) {
        let _ = writeln!(report, "      further: {problem}");
    }

    // The kernel's count, which the backend matches to the card
    // (`crates/hwcockpitd/src/nvidia.rs`, `matched`): engines, their load
    // over a second, memory resident.
    let mut adapters = hwcockpit_hw::gpu::Adapter::of_vendor(0x10DE).unwrap_or_default();
    for adapter in &mut adapters {
        let first = adapter.read();
        std::thread::sleep(std::time::Duration::from_secs(1));
        let second = adapter.read();
        let description = adapter.description();
        let _ = writeln!(report);
        let _ = writeln!(
            report,
            " kernel adapter DEV_{:04X}, dedicated {}, engines {}",
            description.device_id.unwrap_or(0),
            description.dedicated,
            adapter
                .engines()
                .iter()
                .map(|engine| engine.slug.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        );
        match (first, second) {
            (Ok(_), Ok(load)) => {
                let _ = writeln!(report, "      load over a second: {:?}", load.engines);
                let _ = writeln!(
                    report,
                    "      memory: dedicated used {:?}, shared used {}, shared limit {:?}",
                    load.dedicated_used, load.shared_used, load.shared_total
                );
            }
            (Err(problem), _) | (_, Err(problem)) => {
                let _ = writeln!(report, "      statistics: {problem}");
            }
        }
    }
}

/// NVAPI's further readings of every card, and its PCI identifiers; run with
/// the driver's gate held.
fn write_nvapi_further(report: &mut String) {
    use hwcockpit_hw::gpu::nvapi::Nvidia;

    let nvidia = match Nvidia::open() {
        Ok(Some(nvidia)) => nvidia,
        Ok(None) => return,
        Err(problem) => {
            let _ = writeln!(report, "      further: {problem}");
            return;
        }
    };
    for index in 0..nvidia.card_count() {
        let _ = writeln!(report);
        let _ = writeln!(report, " [{index}] further readings");
        match nvidia.readings(index) {
            Ok(readings) => {
                let _ = writeln!(report, "      clocks: {:?}", readings.clocks);
                let _ = writeln!(report, "      pstates: {:?}", readings.pstates);
                let _ = writeln!(report, "      usages: {:?}", readings.usages);
                let _ = writeln!(report, "      memory: {:?}", readings.memory);
                let _ = writeln!(report, "      power topology: {:?}", readings.power);
                let _ = writeln!(
                    report,
                    "      core voltage (uV): {:?}",
                    readings.core_microvolts
                );
                let _ = writeln!(
                    report,
                    "      thermal sensors: {:?}",
                    readings.thermal_sensors
                );
            }
            Err(problem) => {
                let _ = writeln!(report, "      {problem}");
            }
        }
        match nvidia.identifiers(index) {
            Ok((device, subsystem)) => {
                let _ = writeln!(report, "      PCI device: {device:08X}");
                let _ = writeln!(report, "      PCI subsystem: {subsystem:08X}");
            }
            Err(problem) => {
                let _ = writeln!(report, "      PCI identifiers: {problem}");
            }
        }
    }
}

/// Writes what ADL says about the AMD graphics cards of this machine
/// (ADR-0118): every adapter it lists, and for each card read what every
/// call answered - the porting source's report (`AmdGpu.GetReport`) - and
/// the graphics kernel's AMD adapters the backend matches the cards to.
///
/// Outside the elevation gate, as NVAPI's: ADL is a user mode interface.
/// Inside the library's gate, waiting at most its patience, as this runs on
/// a request's thread. It starts no performance log, so that it never puts
/// a second one beside the service's on the same card.
///
/// The probe and the kernel's adapters are handed in
/// ([`write_graphics_amd`]), so that a test writes it against a made-up
/// library.
fn write_graphics_amd_with(
    report: &mut String,
    probe: impl FnOnce() -> Result<Option<hwcockpit_hw::gpu::amd::Probe>, hwcockpit_hw::HwError>,
    kernel: impl FnOnce() -> Vec<hwcockpit_hw::gpu::Adapter>,
) {
    let _ = writeln!(report);
    let _ = writeln!(report, "Graphics (ADL)");
    let _ = writeln!(report, "--------------");

    match probe() {
        Ok(None) => {
            let _ = writeln!(
                report,
                "No AMD display library on this machine (atiadlxx.dll absent)."
            );
            return;
        }
        Ok(Some(probe)) => {
            for line in &probe.adapters {
                let _ = writeln!(report, "{line}");
            }
            for (index, card) in probe.cards.iter().enumerate() {
                let _ = writeln!(report);
                let _ = writeln!(report, " [{index}] {}", card.name);
                for line in &card.lines {
                    let _ = writeln!(report, "      {line}");
                }
            }
        }
        Err(problem) => {
            let _ = writeln!(report, "ADL did not answer: {problem}");
        }
    }

    for adapter in kernel() {
        let description = adapter.description();
        let _ = writeln!(
            report,
            " kernel adapter {}, integrated {}, dedicated {}, engines {}",
            description.instance,
            description.integrated,
            description.dedicated,
            adapter
                .engines()
                .iter()
                .map(|engine| engine.slug.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
}

/// The shared bus mutexes as other processes leave them, watched for a
/// second before this report takes either (ADR-0101; what the example
/// `watch-bus-lock` found out on 2026-10-06, folded in as ADR-0160 decided).
/// Another process's narrower descriptor shows as "use only"; one that
/// refuses even waiting as "closed", which is a bus HardwareCockpit cannot share.
fn write_bus_mutexes(report: &mut String) {
    let _ = writeln!(report);
    let _ = writeln!(report, "Bus mutexes (one second, every 20 ms)");
    let _ = writeln!(report, "-------------------------------------");
    for one in hwcockpit_hw::motherboard::bus_lock::watch(50, std::time::Duration::from_millis(20))
    {
        let _ = writeln!(
            report,
            "{:36} absent {:2}  all access {:2}  use only {:2}  closed {:2}  of {}",
            one.name, one.absent, one.all_access, one.use_only, one.closed, one.samples
        );
        if let Some(message) = one.unexpected {
            let _ = writeln!(report, "{:36} unexpected: {message}", "");
        }
    }
}

/// What the memory says of itself, both ways the service can read it
/// (ADR-0158; what the example `probe-memory` found out, folded in as
/// ADR-0160 decided): with the performance counters for the standby list,
/// and without them, where the standby list is the system cache capped at
/// what is available.
fn write_memory(report: &mut String) {
    use hwcockpit_hw::memory;

    let _ = writeln!(report);
    let _ = writeln!(report, "Memory");
    let _ = writeln!(report, "------");

    let mut counters = memory::standby::Counters::open();
    let _ = writeln!(
        report,
        "Performance counters: {}",
        if counters.is_some() {
            "open"
        } else {
            "NOT open"
        }
    );
    for (label, usage) in [
        ("with the counters", memory::read(counters.as_mut())),
        ("without them", memory::read(None)),
    ] {
        match usage {
            Ok(usage) => {
                let _ = writeln!(
                    report,
                    "{label:18}: total {} used {} standby {} (counted: {}) commit {} of {}",
                    usage.physical_total,
                    usage.physical_used,
                    usage.standby,
                    usage.standby_counted,
                    usage.commit_used,
                    usage.commit_total
                );
            }
            Err(problem) => {
                let _ = writeln!(report, "{label:18}: {problem}");
            }
        }
    }

    // The memory devices the firmware names (ADR-0154), with the maker as
    // the service names it and the JEDEC code it came from (ADR-0168): the
    // one place the code a firmware wrote can be seen beside its name.
    match memory::firmware::read() {
        Ok(modules) => {
            let _ = writeln!(report, "Memory devices (SMBIOS type 17): {}", modules.len());
            for module in modules {
                let _ = writeln!(
                    report,
                    "  {} | {} | {} bytes | {} | maker {} | part {}",
                    module.place.as_deref().unwrap_or("-"),
                    module.bank.as_deref().unwrap_or("-"),
                    module
                        .bytes
                        .map_or_else(|| "-".to_owned(), |bytes| bytes.to_string()),
                    module.kind.unwrap_or("-"),
                    module_maker(&module),
                    module.part.as_deref().unwrap_or("-"),
                );
            }
        }
        Err(problem) => {
            let _ = writeln!(report, "Memory devices (SMBIOS type 17): {problem}");
        }
    }
}

/// A memory device's maker as its report line says it, with where the
/// service has it from: the JEDEC code the firmware wrote (ADR-0168) -
/// "G.Skill (code 04CD)" -, the part number's prefix where the firmware
/// named none - "Corsair (from the part number)" -, or the firmware's name
/// as it stands; "-" for none.
fn module_maker(module: &hwcockpit_hw::memory::firmware::Module) -> String {
    match (&module.maker, &module.maker_code) {
        (None, _) => "-".to_owned(),
        (Some(maker), _) if module.maker_from_part => format!("{maker} (from the part number)"),
        (Some(maker), Some(code)) => format!("{maker} (code {code})"),
        (Some(maker), None) => maker.clone(),
    }
}

/// The memory modules' SMBus (ADR-0180; what the example `probe-spd` found
/// out on 2026-10-20, folded in as ADR-0160 decided): the kinds the
/// firmware names, and where one is DDR3, DDR4 or DDR5 the scan - the
/// controller, the lock, the write disable or the port, every call with its
/// answer, and each place's verdict.
///
/// The running service's report shows the scan the service made at its
/// start (`Running::module_scan`) and does not touch the bus. Without the
/// service it scans as the service's start does (`memory::scan_bus`), with
/// the rights and the driver this run has.
fn write_memory_bus(report: &mut String, running: Option<&Running>, reachable: bool) {
    let (origin, scanned) = match running {
        Some(running) => (
            "the scan the service made at its start - not repeated for this report",
            running.module_scan.clone().ok_or_else(|| {
                "the service did not look at the bus at its start".to_owned()
            }),
        ),
        None => (
            "scanned for this report, as the service's start scans",
            hwcockpit_hw::memory::firmware::read()
                .map(|modules| {
                    modules
                        .iter()
                        .filter_map(|module| module.kind.map(str::to_owned))
                        .collect()
                })
                .map(|kinds| crate::memory::scan_bus(reachable, kinds).0)
                .map_err(|problem| {
                    format!(
                        "the firmware's table could not be read ({problem}) - the bus was not touched"
                    )
                }),
        ),
    };
    write_memory_bus_with(report, origin, scanned.as_ref());
}

/// [`write_memory_bus`], with the scan handed in, so that a test writes it
/// from a constructed record: `Err` says why there is none.
fn write_memory_bus_with(
    report: &mut String,
    origin: &str,
    scanned: Result<&crate::memory::BusScan, &String>,
) {
    use crate::memory::Done;

    let _ = writeln!(report);
    let _ = writeln!(report, "Memory modules on the SMBus (ADR-0180)");
    let _ = writeln!(report, "--------------------------------------");
    let scanned = match scanned {
        Ok(scanned) => scanned,
        Err(why) => {
            let _ = writeln!(report, "Not scanned:  {why}.");
            return;
        }
    };
    let _ = writeln!(report, "Source:       {origin}");
    let _ = writeln!(
        report,
        "SMBIOS kinds: {}",
        if scanned.kinds.is_empty() {
            "none named".to_owned()
        } else {
            scanned.kinds.join(", ")
        }
    );
    let (chosen, record) = match &scanned.done {
        Done::Untouched => {
            let _ = writeln!(
                report,
                "Not scanned:  none of them is DDR3, DDR4 or DDR5 - the bus was not touched."
            );
            return;
        }
        Done::NoDriver => {
            let _ = writeln!(
                report,
                "Not scanned:  no administrator rights or no driver - the bus was not touched."
            );
            return;
        }
        Done::Scanned { chosen, record } => (chosen, record),
    };
    let generations =
        hwcockpit_hw::memory::spd::Generation::of_all(scanned.kinds.iter().map(String::as_str));
    let _ = writeln!(report, "Looked for:   {generations:?}");
    write_bus_controller(report, *chosen, record);
    write_bus_calls(report, record);
}

/// The controller of a scan, its lock, and what the controller said of
/// itself.
fn write_bus_controller(
    report: &mut String,
    chosen: Option<hwcockpit_hw::memory::spd::Controller>,
    record: &hwcockpit_hw::memory::spd::ScanRecord,
) {
    use hwcockpit_hw::memory::spd::Controller;

    let problem = record
        .problem
        .as_deref()
        .map_or_else(String::new, |problem| format!(": {problem}"));
    match (chosen, record.controller) {
        (None, _) => {
            let _ = writeln!(
                report,
                "Controller:   none for this processor's vendor - the bus was not touched"
            );
            return;
        }
        (Some(chosen), None) => {
            let _ = writeln!(
                report,
                "Controller:   {} chosen; its module {} did not load{problem}",
                chosen.code(),
                chosen.module().name
            );
            return;
        }
        (Some(_), Some(loaded)) => {
            let _ = writeln!(
                report,
                "Controller:   {}, its module {} loaded",
                loaded.code(),
                loaded.module().name
            );
        }
    }
    if record.lock_taken {
        let _ = writeln!(
            report,
            "SMBus lock:   taken{}",
            if record.lock_abandoned {
                " (its last holder died holding it)"
            } else {
                ""
            }
        );
    } else {
        let code = record.outcome.as_ref().err().map_or("-", |why| why.code());
        let _ = writeln!(
            report,
            "SMBus lock:   not taken ({code}){problem} - nothing was read"
        );
        return;
    }
    match record.controller {
        Some(Controller::I801) => {
            let _ = writeln!(
                report,
                "SPD write disable: {}",
                match record.spd_write_disabled {
                    Some(true) => "set by the firmware",
                    Some(false) =>
                        "NOT set - nothing in the chipset stops a write to the modules' EEPROMs",
                    None => "no answer",
                }
            );
        }
        Some(Controller::Piix4) => {
            let _ = writeln!(
                report,
                "Port:         {}",
                record.port.map_or_else(
                    || "no answer".to_owned(),
                    |port| format!("{port}, asked with -1 - not moved")
                )
            );
        }
        None => {}
    }
}

/// Every call a scan made under the lock, as `probe-spd` prints them, and
/// what it came to at each place.
fn write_bus_calls(report: &mut String, record: &hwcockpit_hw::memory::spd::ScanRecord) {
    use hwcockpit_hw::memory::spd::{Call, Unscanned};

    if !record.lock_taken {
        return;
    }
    let _ = writeln!(report, "Calls:        {}", record.calls.len());
    for logged in &record.calls {
        let said = match (&logged.answer, logged.call) {
            (Ok(cell), _) => format!("0x{cell:04X}"),
            // An empty place answers no read; that is the scan's finding,
            // not a fault, and its words would fill the section.
            (Err(_), Call::Transfer(_)) => "no answer".to_owned(),
            (Err(problem), _) => format!("no answer ({problem})"),
        };
        match logged.call {
            Call::Transfer(read) => {
                let _ = writeln!(
                    report,
                    "  read 0x{:02X} register 0x{:02X} {:?}: {said}",
                    read.device().address(),
                    read.register(),
                    read.width()
                );
            }
            other => {
                let _ = writeln!(report, "  {other:?}: {said}");
            }
        }
    }
    match &record.outcome {
        Ok(found) if found.is_empty() => {
            let _ = writeln!(report, "Places:       no module answered");
        }
        Ok(found) => {
            let _ = writeln!(report, "Places:");
            for module in found {
                let _ = match module.temperature {
                    Ok(thermometer) => writeln!(
                        report,
                        "  place {}: {} - read",
                        module.slot.number(),
                        thermometer.code()
                    ),
                    Err(why) => writeln!(
                        report,
                        "  place {}: not readable, {}",
                        module.slot.number(),
                        why.code()
                    ),
                };
            }
        }
        Err(why) => {
            let _ = writeln!(
                report,
                "Not scanned:  {}{}{}",
                why.code(),
                record
                    .problem
                    .as_deref()
                    .map_or_else(String::new, |problem| format!(" ({problem})")),
                if *why == Unscanned::OtherPort {
                    " - the port is not moved (ADR-0180)"
                } else {
                    ""
                }
            );
        }
    }
}

/// The board's embedded controller (ADR-0181): whether the board is listed,
/// and on a listed board with the switch on the registers of banks 0 and 1 -
/// the first record of such a board. Nothing is touched otherwise.
fn write_embedded_controller(report: &mut String, switched_on: bool, reachable: bool) {
    use hwcockpit_hw::motherboard::asus_ec;

    let _ = writeln!(report);
    let _ = writeln!(report, "Embedded controller (ADR-0181)");
    let _ = writeln!(report, "------------------------------");
    let board = hwcockpit_hw::memory::firmware::read_board().ok().flatten();
    let listed = board
        .as_ref()
        .and_then(|board| asus_ec::listed(board.maker.as_deref(), board.product.as_deref()));
    let Some(listed) = listed else {
        let _ = writeln!(report, "Board listed: no - its ports are not touched.");
        return;
    };
    let _ = writeln!(
        report,
        "Board listed: yes, {} (family {}), {} sensors",
        listed.model(),
        listed.family().code(),
        listed.sensors().len()
    );
    if !switched_on {
        let _ = writeln!(report, "Switch: off - its ports are not touched.");
        return;
    }
    if !reachable {
        let _ = writeln!(
            report,
            "Switch: on; not read - no administrator rights or no driver."
        );
        return;
    }
    let dump = hwcockpit_hw::pawnio::Library::shared()
        .and_then(|library| asus_ec::Ec::open(library, listed))
        .map_err(|error| error.to_string())
        .and_then(|mut ec| {
            ec.dump(hwcockpit_hw::motherboard::bus_lock::DEFAULT_TIMEOUT)
                .map_err(|error| error.to_string())
        });
    match dump {
        Ok(bytes) => {
            let _ = writeln!(
                report,
                "Switch: on; banks 0 and 1, register FF is the bank:"
            );
            for (bank, registers) in bytes.chunks(0xFF).enumerate() {
                let _ = writeln!(report, "Bank {bank}");
                let _ = writeln!(
                    report,
                    "      00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F"
                );
                for (row, line) in registers.chunks(16).enumerate() {
                    let mut cells: Vec<String> =
                        line.iter().map(|byte| format!("{byte:02X}")).collect();
                    if cells.len() < 16 {
                        cells.push("--".to_owned());
                    }
                    let _ = writeln!(report, "  {:02X}  {}", row * 16, cells.join(" "));
                }
            }
        }
        Err(problem) => {
            let _ = writeln!(report, "Switch: on; not read: {problem}");
        }
    }
}

/// An ASUS notebook's fans through the firmware's status query (ADR-0185):
/// the model, whether it is listed, the firmware; on a machine whose fans
/// are asked, the interface's instance and each fixed ID's raw answer with
/// what it decodes to and how long the call took - the fan mode's raw word
/// among them on a listed model (the reports alone).
/// On a model not listed with the switch off one line says that nothing
/// was asked; on another maker's machine WMI is not touched.
fn write_notebook_fans(
    report: &mut String,
    switched_on: bool,
    elevated: bool,
    running: Option<&(hwcockpit_ipc::NotebookFans, crate::notebook_fans::Record)>,
) {
    let (board, firmware) =
        hwcockpit_hw::memory::firmware::read_board_and_firmware().unwrap_or_default();
    let board = board.unwrap_or_default();
    write_notebook_fans_with(
        report,
        &NotebookAsked {
            maker: board.maker.as_deref(),
            product: board.product.as_deref(),
            firmware: firmware.as_deref(),
            switched_on,
            elevated,
            running,
        },
        || Box::new(crate::notebook_fans::Wmi::default()),
    );
}

/// What the notebook's section is written from.
struct NotebookAsked<'a> {
    maker: Option<&'a str>,
    product: Option<&'a str>,
    firmware: Option<&'a str>,
    switched_on: bool,
    elevated: bool,
    running: Option<&'a (hwcockpit_ipc::NotebookFans, crate::notebook_fans::Record)>,
}

fn write_notebook_fans_with(
    report: &mut String,
    asked: &NotebookAsked<'_>,
    open: impl FnOnce() -> Box<dyn crate::notebook_fans::Firmware>,
) {
    use hwcockpit_hw::acpi::asus::{self, Gate};

    let _ = writeln!(report);
    let _ = writeln!(report, "Notebook fans through the firmware (ADR-0185)");
    let _ = writeln!(report, "---------------------------------------------");
    let _ = writeln!(
        report,
        "Model:        {} / {}, firmware {}",
        asked.maker.unwrap_or("(no maker)"),
        asked.product.unwrap_or("(no product)"),
        asked.firmware.unwrap_or("(no version)")
    );
    let gate = asus::gate(asked.maker, asked.product, asked.firmware);
    match gate {
        Gate::Other => {
            let _ = writeln!(
                report,
                "Listed:       no - not an ASUS machine; the firmware is never asked."
            );
            return;
        }
        Gate::Listed {
            model,
            same_firmware,
        } => {
            let _ = writeln!(
                report,
                "Listed:       yes - its tables were read on {}, {}",
                model.firmware_read,
                if same_firmware {
                    "the firmware running"
                } else {
                    "not the firmware running: a branch may have changed unseen"
                }
            );
        }
        Gate::Unlisted => {
            let _ = writeln!(
                report,
                "Listed:       no - nobody here has read this firmware's status query; switch {}",
                if asked.switched_on { "on" } else { "off" }
            );
        }
    }
    let ids = asus::asked(&gate, asked.switched_on);
    if !ids.any() {
        let _ = writeln!(report, "Nothing was asked: the switch is off.");
        return;
    }
    if let Some((said, record)) = asked.running {
        write_notebook_record(report, said, record);
        if said.state == "stopped" {
            let _ = writeln!(
                report,
                "Not asked now: the service stopped asking, and the report does not ask behind it."
            );
            return;
        }
    }
    if !asked.elevated {
        let _ = writeln!(report, "Not asked: no administrator rights.");
        return;
    }
    let mut firmware = open();
    let instance = match firmware.open() {
        Ok(instance) => instance,
        Err(error) => {
            let _ = writeln!(report, "Interface:    not opened - {error}");
            return;
        }
    };
    let _ = writeln!(
        report,
        "Interface:    {instance} ({} in {})",
        asus::CLASS,
        asus::NAMESPACE
    );
    let devices: Vec<asus::Device> = ids.fans.iter().copied().chain(ids.mode).collect();
    let _ = writeln!(
        report,
        "Asked now ({}, one call each, at most {} s):",
        asus::METHOD,
        crate::notebook_fans::TIMEOUT.as_secs()
    );
    for answer in firmware.ask(&devices) {
        let _ = writeln!(
            report,
            "  {:#010x} {:<4}  {:<42} {:>8.2} ms",
            answer.device.id(),
            answer.device.key(),
            notebook_outcome(answer.device, &answer.outcome),
            answer.took.as_secs_f64() * 1000.0
        );
    }
    let _ = writeln!(report, "Nothing was set.");
}

/// What the running service's source says, and keeps of its calls.
fn write_notebook_record(
    report: &mut String,
    said: &hwcockpit_ipc::NotebookFans,
    record: &crate::notebook_fans::Record,
) {
    let _ = writeln!(
        report,
        "Service:      {}{}; fans {}",
        said.state,
        said.reason
            .as_deref()
            .map(|reason| format!(" ({reason})"))
            .unwrap_or_default(),
        if said.sensors.is_empty() {
            "none".to_owned()
        } else {
            said.sensors.join(", ")
        }
    );
    if let Some(instance) = &record.instance {
        let _ = writeln!(report, "              instance {instance}");
    }
    let _ = writeln!(
        report,
        "              {} calls answered, {} not; slowest {}",
        record.answered,
        record.unanswered,
        record.slowest.map_or_else(
            || "-".to_owned(),
            |slowest| format!("{:.2} ms", slowest.as_secs_f64() * 1000.0)
        )
    );
    if !record.last.is_empty() {
        let last: Vec<String> = record
            .last
            .iter()
            .map(|(device, took)| format!("{} {:.2} ms", device.key(), took.as_secs_f64() * 1000.0))
            .collect();
        let _ = writeln!(report, "              last pass: {}", last.join(", "));
    }
    for (device, outcome) in &record.at_start {
        let _ = writeln!(
            report,
            "  at start {:#010x} {:<4}  {}",
            device.id(),
            device.key(),
            notebook_outcome(*device, outcome)
        );
    }
}

/// A call's raw answer and what it decodes to.
fn notebook_outcome(
    device: hwcockpit_hw::acpi::asus::Device,
    outcome: &crate::notebook_fans::Outcome,
) -> String {
    use crate::notebook_fans::Outcome;
    use hwcockpit_hw::acpi::asus::{self, Fan, Mode};

    let raw = match outcome {
        Outcome::Answered(raw) => *raw,
        Outcome::TimedOut => return "no answer in time".to_owned(),
        Outcome::Busy => return "not sent: an earlier call has not answered".to_owned(),
        Outcome::Failed(problem) => return format!("failed: {problem}"),
    };
    let decoded = if device.is_fan() {
        match asus::fan(raw) {
            Fan::Present {
                hundreds,
                rpm,
                flag_19,
            } => format!(
                "{}{}",
                rpm.map_or_else(
                    || format!("{hundreds} hundreds, out of bounds"),
                    |rpm| format!("{rpm} rpm")
                ),
                if flag_19 { ", bit 19" } else { "" }
            ),
            Fan::Absent => "absent (bit 16 clear)".to_owned(),
            Fan::Unsupported => "unsupported".to_owned(),
            Fan::Unexpected => "unexpected bits".to_owned(),
        }
    } else {
        match asus::mode(raw) {
            Mode::Word {
                value,
                flags,
                as_read,
            } => {
                if as_read {
                    format!("value {value}, flags as read")
                } else {
                    format!("value {value}, flags {flags:#010x} not as read")
                }
            }
            Mode::Unsupported => "unsupported".to_owned(),
        }
    };
    format!("{raw:#010x}  {decoded}")
}

/// How many words either side of a word a table layout reads are shown.
const SMU_AROUND: usize = 2;

/// What the report asks of the SMU's table, besides the table itself.
struct SmuAsked {
    /// The processor's vendor, family and model.
    processor: (hwcockpit_hw::cpu::Vendor, u32, u32),
    /// Its code name, where a table layout is known for it.
    code_name: Option<hwcockpit_hw::cpu::smu::CodeName>,
    /// The switch `general.smu_table`.
    switched_on: bool,
    /// Whether this run has the rights and the driver.
    reachable: bool,
    /// What the running service's reading says of itself; `None` without
    /// the service.
    service: Option<hwcockpit_ipc::SmuTable>,
}

/// What the report read of the SMU's table: the version and the address
/// the resolve gave, and the table's cells - `None` for a version of no
/// known size, which is neither copied nor read.
struct SmuRead {
    version: u32,
    address: u64,
    cells: Option<Result<Vec<u64>, String>>,
}

/// The SMU's power table (ADR-0183; what the example `probe-smu` was built
/// to find out, folded in as ADR-0160 decided): the code name and, only
/// where `general.smu_table` is on, the table as the service reads it -
/// version, address, size, the raw words around each word a layout reads,
/// the decoded values and the memory clock's check. Switched off, the SMU is
/// sent nothing.
fn write_smu(
    report: &mut String,
    switched_on: bool,
    reachable: bool,
    service: Option<&hwcockpit_ipc::SmuTable>,
) {
    let processor = hwcockpit_hw::cpu::Processor::this_one();
    let asked = SmuAsked {
        processor: (processor.vendor, processor.family, processor.model),
        code_name: hwcockpit_hw::cpu::smu::CodeName::of(&processor),
        switched_on,
        reachable,
        service: service.cloned(),
    };
    write_smu_with(report, &asked, |code_name| {
        // The firmware's speed for the check, read where the table is.
        let speed = crate::smu::configured_speed(&crate::startup::memory_modules());
        (read_smu(code_name), speed)
    });
}

/// Opens the table as the service does and reads it once: the module's
/// code name (no command), the resolve ("table version", "table address"),
/// and for a version of known size the copy ("copy the table to memory")
/// and the read. Nothing else can be sent (`hwcockpit_hw::cpu::smu`).
fn read_smu(code_name: hwcockpit_hw::cpu::smu::CodeName) -> Result<SmuRead, String> {
    use hwcockpit_hw::cpu::smu;

    let library = hwcockpit_hw::pawnio::Library::shared().map_err(|error| error.to_string())?;
    let mut table =
        smu::open(library, code_name, smu::READING_PATIENCE).map_err(|error| error.to_string())?;
    let cells = code_name.table_bytes(table.version()).map(|_| {
        table
            .cells(smu::READING_PATIENCE)
            .map_err(|error| error.to_string())
    });
    Ok(SmuRead {
        version: table.version(),
        address: table.address(),
        cells,
    })
}

/// [`write_smu`], with the reading handed in, so that a test writes it from
/// constructed cells - and sees that it is not called with the switch off.
/// `read` gives the table and the one speed the firmware names for the
/// modules, in MT/s.
fn write_smu_with(
    report: &mut String,
    asked: &SmuAsked,
    read: impl FnOnce(hwcockpit_hw::cpu::smu::CodeName) -> (Result<SmuRead, String>, Option<u32>),
) {
    let _ = writeln!(report);
    let _ = writeln!(report, "SMU table (ADR-0183)");
    let _ = writeln!(report, "--------------------");
    let (vendor, family, model) = asked.processor;
    if vendor != hwcockpit_hw::cpu::Vendor::Amd {
        let _ = writeln!(report, "Not an AMD processor - the SMU is not asked.");
        return;
    }
    let Some(code_name) = asked.code_name else {
        let _ = writeln!(
            report,
            "No table layout is known for family 0x{family:X} model 0x{model:X} - the SMU is never asked."
        );
        return;
    };
    let _ = writeln!(
        report,
        "Code name:    {} (the module's number {})",
        code_name.slug(),
        code_name.number()
    );
    if let Some(service) = &asked.service {
        let _ = writeln!(
            report,
            "Service:      {}{}{}",
            service.state,
            service
                .reason
                .as_deref()
                .map_or_else(String::new, |reason| format!(" ({reason})")),
            service
                .version
                .map_or_else(String::new, |version| format!(", version {version:#010x}"))
        );
    }
    if !asked.switched_on {
        let _ = writeln!(
            report,
            "Switch:       off - the table is not read and no command is sent to the SMU."
        );
        return;
    }
    if !asked.reachable {
        let _ = writeln!(
            report,
            "Switch:       on; not read - no administrator rights or no driver."
        );
        return;
    }
    let _ = writeln!(report, "Switch:       on - read once for this report");
    let (table, speed) = read(code_name);
    let table = match table {
        Ok(table) => table,
        Err(problem) => {
            let _ = writeln!(report, "Not read:     {problem}");
            return;
        }
    };
    let _ = writeln!(report, "Version:      {:#010x}", table.version);
    let _ = writeln!(report, "Address:      {:#x}", table.address);
    let Some(cells) = table.cells else {
        let _ = writeln!(
            report,
            "Size:         not known for this version - nothing is copied or read"
        );
        return;
    };
    if let Some(bytes) = code_name.table_bytes(table.version) {
        let _ = writeln!(
            report,
            "Size:         {bytes:#x} bytes, as the template knows it"
        );
    }
    let cells = match cells {
        Ok(cells) => cells,
        Err(problem) => {
            let _ = writeln!(report, "Not read:     {problem}");
            return;
        }
    };
    let _ = writeln!(report, "Cells read:   {}", cells.len());
    write_smu_words(report, code_name, &cells);
    write_smu_values(report, code_name, table.version, &cells, speed);
}

/// The raw words two either side of each word a layout of this code name
/// reads - on a version without a layout they show where the same
/// quantities would be had the layout stayed.
fn write_smu_words(
    report: &mut String,
    code_name: hwcockpit_hw::cpu::smu::CodeName,
    cells: &[u64],
) {
    use hwcockpit_hw::cpu::smu;

    let mut indices: Vec<(usize, String)> = smu::LAYOUTS
        .iter()
        .filter(|known| known.code_names.contains(&code_name))
        .flat_map(|known| {
            known.words.iter().map(|(quantity, index)| {
                (
                    *index,
                    format!("{} in {:#010x}", quantity.slug(), known.version),
                )
            })
        })
        .collect();
    indices.sort_by_key(|(index, _)| *index);
    let _ = writeln!(
        report,
        "  index  offset  bits        float          word of"
    );
    let mut printed = std::collections::BTreeSet::new();
    for (index, label) in &indices {
        for at in index.saturating_sub(SMU_AROUND)..=index + SMU_AROUND {
            if !printed.insert(at) {
                continue;
            }
            let Some(value) = smu::word(cells, at) else {
                continue;
            };
            let mark = if at == *index { label.as_str() } else { "" };
            let _ = writeln!(
                report,
                "  {at:5}  {:#06x}  {:#010x}  {:<13}  {mark}",
                at * 4,
                value.to_bits(),
                value.to_string()
            );
        }
    }
}

/// The values of the table's layout, and the check the service makes of
/// its memory clock before it offers anything (ADR-0183, ADR-0154).
fn write_smu_values(
    report: &mut String,
    code_name: hwcockpit_hw::cpu::smu::CodeName,
    version: u32,
    cells: &[u64],
    speed: Option<u32>,
) {
    use hwcockpit_hw::cpu::smu;

    let Some(layout) = smu::layout(code_name, version) else {
        let _ = writeln!(
            report,
            "Layout:       not known for this version - the service reads nothing of it"
        );
        return;
    };
    let values = smu::decode(layout, cells);
    let _ = writeln!(
        report,
        "Layout:       known ({} quantities)",
        layout.words.len()
    );
    for (quantity, value) in &values {
        let _ = match value {
            Some(value) => writeln!(report, "  {:<14}  {value}", quantity.name()),
            None => writeln!(report, "  {:<14}  none (nought)", quantity.name()),
        };
    }
    let found = values
        .iter()
        .find(|(quantity, _)| *quantity == smu::Quantity::MemoryClock)
        .and_then(|(_, value)| *value);
    let found_text = found.map_or_else(|| "none".to_owned(), |mhz| format!("{mhz} MHz"));
    match speed {
        Some(mts) => {
            let _ = writeln!(
                report,
                "Memory clock: {found_text} in the table, {} MHz expected - {}",
                smu::expected_memory_clock(mts),
                if smu::memory_clock_matches(found, mts) {
                    "the check passes"
                } else {
                    "the check fails: the service would offer nothing"
                }
            );
        }
        None => {
            let _ = writeln!(
                report,
                "Memory clock: {found_text} in the table; the firmware names no single speed - the service would offer nothing"
            );
        }
    }
}

/// What the battery class answers, query by query (ADR-0186): the proof the
/// ADR asks for on the notebook, repeated from wherever this runs - from the
/// service as LocalSystem, or from a console. Outside the elevation gate: a
/// battery answers a handle opened for reading, without rights.
///
/// The serial number, the unique ID and the manufacture date are not in it,
/// because they are never asked (`hwcockpit_hw::battery::Level`).
fn write_battery(report: &mut String) {
    let power = hwcockpit_hw::battery::system_power();
    let found = hwcockpit_hw::battery::find().map_err(|error| error.to_string());
    write_battery_with(report, power, found);
}

fn write_battery_with<L: hwcockpit_hw::battery::Link>(
    report: &mut String,
    power: Option<hwcockpit_hw::battery::SystemPower>,
    found: Result<Vec<hwcockpit_hw::battery::Found<L>>, String>,
) {
    let _ = writeln!(report);
    let _ = writeln!(report, "Battery");
    let _ = writeln!(report, "-------");

    match power {
        Some(power) => {
            let seconds = |value: u32| {
                if value == u32::MAX {
                    "-1".to_owned()
                } else {
                    value.to_string()
                }
            };
            let _ = writeln!(
                report,
                "GetSystemPowerStatus: ac line {}  flag {}{}  percent {}  saver {}  life {}  full life {}",
                power.ac_line,
                power.flag,
                if power.no_system_battery() {
                    " (no system battery)"
                } else {
                    ""
                },
                power.percent,
                if power.saver() { "on" } else { "off" },
                seconds(power.life_time),
                seconds(power.full_life_time)
            );
        }
        None => {
            let _ = writeln!(report, "GetSystemPowerStatus: failed");
        }
    }

    let batteries = match found {
        Ok(batteries) => batteries,
        Err(problem) => {
            let _ = writeln!(report, "The battery interfaces cannot be listed: {problem}");
            return;
        }
    };
    if batteries.is_empty() {
        let _ = writeln!(report, "No battery interface - no battery.");
    }
    for one in batteries {
        let index = one.index;
        let mut battery = match one.battery {
            Ok(battery) => battery,
            Err(problem) => {
                let _ = writeln!(report, " [{index}] not read: {problem}");
                continue;
            }
        };
        write_one_battery(report, index, &mut battery);
    }
    let _ = writeln!(
        report,
        "Never asked: the serial number, the unique ID, the manufacture date (ADR-0186)."
    );
}

fn write_one_battery<L: hwcockpit_hw::battery::Link>(
    report: &mut String,
    index: u32,
    battery: &mut hwcockpit_hw::battery::Battery<L>,
) {
    let described = battery.described().clone();
    let information = described.information;
    let kind = if described.counts() {
        "a system battery, shown"
    } else if described.short_term() {
        "short-term (a UPS), left out"
    } else {
        "not a system battery, left out"
    };
    let unit = if described.relative() {
        "relative"
    } else {
        "mWh"
    };
    let _ = writeln!(
        report,
        " [{index}] {kind}  capabilities {:#010x}  units {unit}  tag {}",
        information.capabilities,
        battery.tag()
    );
    let _ = writeln!(
        report,
        "     technology {}  chemistry \"{}\" ({})",
        information.technology,
        described.chemistry_bytes(),
        described
            .chemistry()
            .map_or("in none of Microsoft's abbreviations", |chemistry| {
                chemistry.code()
            })
    );
    let capacity = |value: u32| {
        if value == hwcockpit_hw::battery::UNKNOWN_CAPACITY {
            "unknown".to_owned()
        } else {
            format!("{value} {unit}")
        }
    };
    let _ = writeln!(
        report,
        "     design {}  full {}  full of design {}  cycles {}",
        capacity(information.designed_capacity),
        capacity(information.full_charged_capacity),
        described
            .full_share()
            .map_or_else(|| "-".to_owned(), |share| format!("{share:.2} %")),
        described.cycles().map_or_else(
            || "not reported (0)".to_owned(),
            |cycles| cycles.to_string()
        )
    );
    let _ = writeln!(
        report,
        "     name {}  maker {}  temperature {}",
        described.name.as_deref().unwrap_or("(not answered)"),
        described.maker.as_deref().unwrap_or("(not answered)"),
        if described.reports_temperature {
            "answered"
        } else {
            "not reported"
        }
    );
    write_battery_pass(report, battery, &capacity);
}

/// One pass of a battery for the report: the raw status, the time and the
/// temperature, and the readings as the service makes them.
fn write_battery_pass<L: hwcockpit_hw::battery::Link>(
    report: &mut String,
    battery: &mut hwcockpit_hw::battery::Battery<L>,
    capacity: &dyn Fn(u32) -> String,
) {
    let relative = battery.described().relative();
    match battery.read() {
        Ok(pass) => {
            let status = pass.status;
            let raw = status.raw;
            let _ = writeln!(
                report,
                "     status: power state {:#x}  capacity {}  voltage {} mV  rate {} {}",
                raw.power_state,
                capacity(raw.capacity),
                raw.voltage,
                raw.rate,
                if relative { "relative/h" } else { "mW" }
            );
            let _ = writeln!(
                report,
                "     estimated time {}  temperature {}",
                status
                    .estimated_time
                    .map_or_else(|| "unknown".to_owned(), |seconds| format!("{seconds} s")),
                status
                    .temperature
                    .map_or_else(|| "-".to_owned(), |tenths| format!("{tenths} dK"))
            );
            let reading = status.reading(battery.described());
            let shown = |value: Option<f64>, unit: &str, places: usize| {
                value.map_or_else(
                    || "-".to_owned(),
                    |value| format!("{value:.places$} {unit}"),
                )
            };
            let _ = writeln!(
                report,
                "     read as: level {}  remaining {}  rate {}  voltage {}  time {}  temperature {}",
                shown(reading.level, "%", 1),
                shown(reading.remaining_wh, "Wh", 3),
                shown(reading.rate_w, "W", 3),
                shown(reading.voltage_v, "V", 3),
                shown(reading.remaining_s, "s", 0),
                shown(reading.temperature_c, "°C", 1)
            );
        }
        Err(problem) => {
            let _ = writeln!(report, "     status: not read - {problem}");
        }
    }
}

/// What the WLAN service answers of each wireless interface to the two
/// questions that need no location consent (ADR-0157; what the example
/// `probe-wlan` found out, folded in as ADR-0160 decided). The standard
/// would need that consent and is not asked: a report that made Windows ask
/// a stranger for their location would be a report nobody runs twice.
fn write_wireless(report: &mut String) {
    use hwcockpit_hw::network::wireless::Wireless;

    let _ = writeln!(report);
    let _ = writeln!(report, "Wireless");
    let _ = writeln!(report, "--------");

    let Some(wireless) = Wireless::open() else {
        let _ = writeln!(
            report,
            "No WLAN service (wlanapi.dll absent, or no handle to it)."
        );
        return;
    };
    let answers = wireless.answers();
    if answers.is_empty() {
        let _ = writeln!(report, "No wireless interface.");
    }
    let said = |answer: Option<Result<i32, u32>>| match answer {
        None => "not asked".to_owned(),
        Some(Ok(value)) => value.to_string(),
        Some(Err(code)) => format!("refused, code {code}"),
    };
    for (index, answer) in answers.iter().enumerate() {
        let _ = writeln!(
            report,
            " [{index}] connected {}  rssi {}  channel {}",
            answer.connected,
            said(answer.rssi),
            said(answer.channel)
        );
    }
    let _ = writeln!(
        report,
        "The standard is not asked: Windows ties it to the location consent."
    );
}

/// Writes which drives the machine has and what each says about itself.
///
/// Outside the elevation gate above on purpose: a drive names itself and
/// gives its temperature on a handle opened for nothing at all, and its
/// health page only to a handle for reading and writing. Which of the two a
/// run got is exactly what this section shows (F-034, ADR-0033).
fn write_drives(report: &mut String, names: Option<&Pseudonyms>) {
    use hwcockpit_hw::storage;

    let _ = writeln!(report);
    let _ = writeln!(report, "Drives");
    let _ = writeln!(report, "------");

    let drives = storage::list();
    if drives.is_empty() {
        let _ = writeln!(report, "No drive answered.");
        return;
    }

    for drive in &drives {
        let _ = writeln!(report);
        let _ = writeln!(
            report,
            "PhysicalDrive{}  {:?}  {}",
            drive.number, drive.bus, drive.model
        );
        // Salted, not the plain digest: `fingerprint` is an unsalted SHA-256,
        // and a drive serial has far too little in it to resist being guessed
        // at from one.
        let _ = writeln!(
            report,
            "  Serial:      {}",
            said(names, &drive.serial, "- (none reported)")
        );
        if !drive.firmware.is_empty() {
            let _ = writeln!(report, "  Firmware:    {}", drive.firmware);
        }
        match drive.bytes {
            Some(bytes) => {
                let _ = writeln!(report, "  Size:        {bytes} bytes");
            }
            None => {
                let _ = writeln!(report, "  Size:        - (the handle had no read access)");
            }
        }
        write_partitions(report, drive);
        match drive.medium {
            Some(true) => {
                let _ = writeln!(report, "  Medium:      in the drive");
            }
            Some(false) => {
                let _ = writeln!(report, "  Medium:      none (the drive is not ready)");
            }
            None if drive.removable => {
                let _ = writeln!(report, "  Medium:      - (the drive did not say)");
            }
            None => {}
        }
        match storage::temperature(drive) {
            Some(celsius) => {
                let _ = writeln!(report, "  Temperature: {celsius} C (storage stack)");
            }
            None => {
                let _ = writeln!(report, "  Temperature: - (the storage stack said nothing)");
            }
        }

        match storage::health(drive) {
            Ok(health) => {
                let _ = writeln!(report, "  Health:      read");
                let _ = writeln!(report, "    temperature: {:?}", health.temperature);
                let _ = writeln!(report, "    others:      {:?}", health.others);
                let _ = writeln!(report, "    warning:     {:?}", health.warning);
                let _ = writeln!(report, "    critical:    {:?}", health.critical);
                let _ = writeln!(report, "    life left:   {:?} %", health.life_left);
                let _ = writeln!(report, "    spare left:  {:?} %", health.spare);
                let _ = writeln!(report, "    written:     {:?} bytes", health.written_bytes);
                let _ = writeln!(report, "    read:        {:?} bytes", health.read_bytes);
                let _ = writeln!(report, "    power on:    {:?} h", health.power_on_hours);
                let _ = writeln!(report, "    power cycles:{:?}", health.power_cycles);
                let _ = writeln!(report, "    errors:      {:?}", health.errors);
                let _ = writeln!(report, "    table:");
                for attribute in &health.attributes {
                    let _ = writeln!(
                        report,
                        "      {:<28} {:>20} {:?}",
                        attribute.key, attribute.raw, attribute.quantity
                    );
                }
            }
            Err(why) => {
                let _ = writeln!(report, "  Health:      none ({why})");
            }
        }
    }
}

/// Writes what USB devices of the vendors HardwareCockpit knows are attached, and
/// what they report (ADR-0015, ADR-0182).
///
/// Separate from the mainboard section on purpose: these are a different kind
/// of device on a different bus, and their readings carry a different weight:
/// every family is decoded from tables and measured on nothing but the
/// Aquaero. Every interface of every device of a known vendor is named, with
/// what HardwareCockpit makes of it: read, known and not read, or not a device
/// it knows. A device that only pushes or hands over its reports is read once
/// here and shown with its raw report, so its numbers can be held against
/// the device's own display; one that has to be asked is not asked a second
/// time - its service asks it every cycle, and two askers can interleave.
fn write_controllers(report: &mut String, names: Option<&Pseudonyms>) {
    use hwcockpit_hw::controller;

    let _ = writeln!(report);
    let _ = writeln!(report, "USB Devices");
    let _ = writeln!(report, "-----------");

    let bus = match hwcockpit_hw::hid::Bus::open() {
        Ok(bus) => bus,
        Err(error) => {
            let _ = writeln!(report, "HID unavailable: {error}");
            return;
        }
    };

    let mut devices = Vec::new();
    for (vendor, _) in controller::VENDORS {
        devices.extend(bus.devices_of(*vendor));
    }
    if devices.is_empty() {
        let _ = writeln!(
            report,
            "No device of a vendor HardwareCockpit knows is attached ({}).",
            controller::VENDORS
                .iter()
                .map(|(id, maker)| format!("{maker} {id:04X}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        return;
    }
    let chosen = controller::found(&devices);

    let _ = writeln!(
        report,
        "{} interface(s) of known vendors. One physical device can present several,",
        devices.len()
    );
    let _ = writeln!(report, "and only one of them carries its readings.");

    // Vendor defined pages first: a controller's own data does not live on the
    // pages that keyboards and system controls use.
    let mut ordered: Vec<&hwcockpit_hw::hid::DeviceInfo> = devices.iter().collect();
    ordered.sort_by_key(|device| !device.is_vendor_defined());

    for device in ordered {
        write_usb_device(report, names, &bus, device, &chosen);
    }
}

/// How long the report waits for a Kraken X's answer to the firmware
/// question: as long as the service does when it lists the cooler
/// (`crate::usb::outputs`, `firmware_wait`).
const KRAKEN_X_FIRMWARE_WAIT: std::time::Duration = std::time::Duration::from_millis(1500);

/// The firmware version of a Kraken X42 to X72, asked as the service asks
/// it, and whether the cooler is written at it (ADR-0288).
fn write_kraken_x_firmware(report: &mut String, link: &dyn hwcockpit_hw::controller::Link) {
    use hwcockpit_hw::controller::nzxt::{KrakenXFirmware, read_kraken_x_firmware};

    let _ = match read_kraken_x_firmware(link, KRAKEN_X_FIRMWARE_WAIT) {
        Ok(Some(version)) if version.written() => writeln!(
            report,
            "Firmware:     {version} - the version the write is known for (ADR-0288)"
        ),
        Ok(Some(version)) => writeln!(
            report,
            "Firmware:     {version} - not {}, so the cooler is read and not written (ADR-0288)",
            KrakenXFirmware::SUPPORTED
        ),
        Ok(None) => writeln!(
            report,
            "Firmware:     not said - the cooler is read and not written (ADR-0288)"
        ),
        Err(error) => writeln!(report, "Firmware:     cannot be asked - {error}"),
    };
}

/// Writes one interface of a device of a known vendor, and its readings
/// where it carries them and is only listened to.
fn write_usb_device(
    report: &mut String,
    names: Option<&Pseudonyms>,
    bus: &hwcockpit_hw::hid::Bus,
    device: &hwcockpit_hw::hid::DeviceInfo,
    chosen: &[hwcockpit_hw::controller::Found],
) {
    use hwcockpit_hw::controller;

    let _ = writeln!(report);
    let _ = writeln!(report, "Device:       {}", device.describe());
    let _ = writeln!(
        report,
        "Interface:    {}, usage page 0x{:04X}, usage 0x{:04X}{}",
        device.interface,
        device.usage_page,
        device.usage,
        if device.is_vendor_defined() {
            " (vendor defined)"
        } else {
            ""
        }
    );
    // Never in the clear: this one was, and it names one device and through it
    // one person.
    let _ = writeln!(
        report,
        "Serial:       {}",
        said(names, device.serial.as_deref().unwrap_or(""), "-")
    );

    let Some(model) = controller::model(device.vendor_id, device.product_id) else {
        let _ = writeln!(report, "Status:       not a device HardwareCockpit knows");
        return;
    };
    let Some(family) = model.family else {
        let _ = writeln!(
            report,
            "Status:       {} - known, not read by HardwareCockpit (ADR-0182)",
            model.title()
        );
        return;
    };
    let Some(found) = chosen.iter().find(|found| found.device == *device) else {
        let _ = writeln!(
            report,
            "Status:       {} - another interface carries its readings",
            model.title()
        );
        return;
    };
    let _ = writeln!(
        report,
        "Status:       {}, read as {}",
        model.title(),
        found.prefix()
    );
    let _ = writeln!(
        report,
        "Confidence:   {}",
        if matches!(family, controller::Family::Aquaero) {
            "decoded from a single source, P = U x I proven on a recorded report"
        } else {
            "from tables, measured on no device of its kind"
        }
    );
    if !family.only_listened_to() {
        let _ = writeln!(
            report,
            "Readings:     asked by the service every cycle; not asked again here"
        );
        return;
    }

    let handle = match bus.open_device(device) {
        Ok(handle) => handle,
        Err(error) => {
            // The vendor's own software holds its devices. That is not a
            // defect; the device is present and named and HardwareCockpit leaves
            // it alone.
            let _ = writeln!(report, "Readings:     cannot be opened - {error}");
            return;
        }
    };
    if matches!(family, controller::Family::KrakenX) {
        write_kraken_x_firmware(report, &handle);
    }
    let mut reader = controller::Reader::new(handle, family);
    let mut values = vec![None; reader.sensors().len()];
    if let Err(error) = reader.read(&mut values) {
        let _ = writeln!(report, "Readings:     cannot be read - {error}");
        return;
    }
    if reader.report().is_empty() {
        let _ = writeln!(
            report,
            "Readings:     nothing within the wait - probably not the interface that"
        );
        let _ = writeln!(report, "              carries its readings");
        return;
    }
    let _ = writeln!(report, "Report:       {} bytes", reader.report().len());
    write_controller_readings(report, reader.sensors(), &values);
    if family.checks_itself() {
        let _ = writeln!(
            report,
            "Self-check:   {}",
            match controller::self_check(reader.sensors(), &values) {
                Some(true) => "P = U x I holds in every channel that draws current",
                Some(false) => "P = U x I does NOT hold - the map is wrong (ADR-0043)",
                None => "no channel draws current - nothing to check",
            }
        );
    }
    write_raw_report(report, reader.report());
}

/// Writes the readings decoded from a device, one per line.
fn write_controller_readings(
    report: &mut String,
    sensors: &[hwcockpit_hw::controller::Sensor],
    values: &[Option<f32>],
) {
    use hwcockpit_hw::controller::Quantity;

    let _ = writeln!(report);
    for (sensor, value) in sensors.iter().zip(values) {
        let Some(value) = value else {
            continue;
        };
        let shown = match sensor.quantity {
            Quantity::Temperature => format!("{value:8.2} C"),
            Quantity::Speed => format!("{value:8.0} rpm"),
            Quantity::Duty => format!("{value:8.2} %"),
            Quantity::Flow => format!("{value:8.1} l/h"),
            Quantity::Voltage => format!("{value:8.2} V"),
            Quantity::Current => format!("{value:8.3} A"),
            Quantity::Power => format!("{value:8.2} W"),
        };
        let _ = writeln!(report, "  {:<20} {:<14} {shown}", sensor.key, sensor.name);
    }
}

/// Writes the whole report as hex.
///
/// The decoded values above rest on offsets taken from one source and on the
/// assumption that the report id byte is included. This makes both checkable
/// afterwards without the machine, the same way the register dumps do.
fn write_raw_report(report: &mut String, buffer: &[u8]) {
    let _ = writeln!(report);
    let _ = writeln!(report, "Raw report");
    let _ = writeln!(report);
    for (index, row) in buffer.chunks(16).enumerate() {
        let _ = write!(report, " {:04X}  ", index * 16);
        for byte in row {
            let _ = write!(report, " {byte:02X}");
        }
        let _ = writeln!(report);
    }
}

/// Tells the person at the keyboard where the file ended up.
///
/// Plain stdout on purpose. This is a tool handed to someone who is not
/// reading a log, and the one thing they must not miss is the path.
#[expect(
    clippy::print_stdout,
    reason = "diagnostic tool talking to the person running it; not the service path"
)]
pub(crate) fn announce(path: &Path) {
    println!();
    println!("Report written to: {}", path.display());
    println!("Please send this file back.");
}

/// What stands in this report for anything that names a person or a machine.
///
/// A report is written to be sent, and they end up in issues. The machine's
/// name and the serial number of a drive or a controller identify whoever sent
/// it; a plain SHA-256 of a short serial identifies it too, because a serial
/// has far too little in it to resist being guessed at.
///
/// So: a salt drawn afresh for every report. Two serials are the same
/// pseudonym **inside one report**, which is what a reader needs - "this
/// drive, again" - and nothing across two, which is what a reader does not
/// need and a stranger should not have.
///
/// The price is stated rather than hidden: the pseudonym here is not the
/// `fingerprint` that `config.json` anchors a drive's place by, so a report
/// cannot be matched against a configuration. The configuration is not shared;
/// the report is.
struct Pseudonyms {
    salt: [u8; 16],
    /// How this report calls itself, for its header and its file name.
    token: String,
}

impl Pseudonyms {
    /// Draws a salt, or says there is none.
    ///
    /// Without one nothing is pseudonymised - it is left out entirely. A salt
    /// that quietly became a constant would look like protection and be none.
    fn draw() -> Option<Self> {
        let salt: [u8; 16] = hwcockpit_platform::random_bytes()?;
        let token = hex(&salt[..4]);
        Some(Self { salt, token })
    }

    /// What this report calls that identifier.
    fn of(&self, identifier: &str) -> String {
        use sha2::{Digest, Sha256};

        if identifier.is_empty() {
            return "-".to_owned();
        }
        let mut digest = Sha256::new();
        digest.update(self.salt);
        digest.update(identifier.as_bytes());
        // A digest of 32 bytes, of which the first eight are shown.
        hex(digest.finalize().get(..8).unwrap_or_default())
    }
}

/// What a report may say about an identifier.
///
/// With a salt, its pseudonym. Without one, that it was left out - because a
/// serial number written in the clear is the finding this exists for, and a
/// report with a gap in it is honest where one with a reversible digest is
/// not.
fn said(names: Option<&Pseudonyms>, identifier: &str, absent: &str) -> String {
    if identifier.is_empty() {
        return absent.to_owned();
    }
    names.map_or_else(
        || "- (left out: no salt)".to_owned(),
        |names| names.of(identifier),
    )
}

/// A token for a report that has no quick report to take it from - the detailed
/// one with `--only` (`measure.rs`): drawn at random as the quick report's is,
/// "unnamed" without a salt.
pub(crate) fn fresh_token() -> String {
    Pseudonyms::draw().map_or_else(|| "unnamed".to_owned(), |names| names.token)
}

/// Bytes as lower-case hexadecimal.
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// The file name `--diagnose` writes under.
///
/// It used to be `COMPUTERNAME`, in the header and in the file name both - and
/// a report is written to be sent. A machine's name identifies whoever sent it
/// as surely as an address does, and an issue tracker keeps it forever.
///
/// So the report names itself instead, with a token drawn at random. It tells
/// two reports apart, which is all the name was doing that anybody needed, and
/// it says nothing about the machine.
pub(crate) fn report_name(token: &str) -> String {
    format!("hwcockpit-report-{token}")
}

/// Writes what identifies this run.
fn write_header(report: &mut String, names: Option<&Pseudonyms>) {
    let _ = writeln!(report, "HardwareCockpit hardware report");
    let _ = writeln!(report, "========================");
    let _ = writeln!(report);
    let _ = writeln!(
        report,
        "Tool:         hwcockpitd {}",
        env!("CARGO_PKG_VERSION")
    );
    let _ = writeln!(
        report,
        "Build:        {}",
        if cfg!(debug_assertions) {
            "debug (overflow checks on)"
        } else {
            "release"
        }
    );
    // No machine name. The token is what a reader needs: it is on the file, it
    // is in here, and two reports in one issue can be told apart by it -
    // without saying whose machine either came from.
    let _ = writeln!(
        report,
        "Report:       {}",
        names.map_or_else(|| "- (no salt)".to_owned(), |names| names.token.clone())
    );
    let _ = writeln!(
        report,
        "Uptime:       {} s",
        hwcockpit_platform::system_uptime().as_secs()
    );
}

/// Writes what Windows says about itself (ADR-0210), under the header: the
/// first question of every report, and the settings that decide whether a
/// kernel driver loads.
fn write_windows(report: &mut String, os: &hwcockpit_platform::os::Os) {
    for line in windows_lines(os) {
        let _ = writeln!(report, "{line}");
    }
}

/// The lines of [`write_windows`], in the header's shape.
fn windows_lines(os: &hwcockpit_platform::os::Os) -> Vec<String> {
    let said = |state: Option<bool>| match state {
        Some(true) => "on",
        Some(false) => "off",
        None => "not said",
    };
    let (major, minor, build) = os.version;
    let revision = os
        .revision
        .map_or_else(String::new, |revision| format!(".{revision}"));
    let update = os
        .display_version
        .as_deref()
        .map_or_else(String::new, |update| format!(" {update}"));
    vec![
        format!(
            "Windows:      {}{update}, {major}.{minor}.{build}{revision}",
            os.name
        ),
        format!(
            "Firmware:     {}, Secure Boot {}",
            os.firmware.code(),
            said(os.secure_boot)
        ),
        format!(
            "Integrity:    memory integrity {}, driver blocklist {}",
            said(os.memory_integrity),
            said(os.driver_blocklist)
        ),
    ]
}

/// Writes the state of the PawnIO installation.
fn write_driver(report: &mut String, driver: &hwcockpit_hw::DriverStatus) {
    let _ = writeln!(report);
    let _ = writeln!(report, "PawnIO");
    let _ = writeln!(report, "------");
    let _ = writeln!(
        report,
        "Installed:    {}",
        driver.installed_version.as_deref().unwrap_or("not found")
    );
    let _ = writeln!(
        report,
        "Location:     {}",
        driver
            .install_location
            .as_ref()
            .map_or_else(|| "-".to_owned(), |path| path.display().to_string())
    );
    // The library reports the interface version (2.0.0), which is not the
    // package version from the registry (2.2.0.0). Both are printed because
    // mixing them up has already cost one debugging session.
    let _ = writeln!(
        report,
        "Interface:    {}",
        driver.library_version.as_deref().unwrap_or("not loaded")
    );
    if driver.revocation_unchecked {
        // Loaded all the same (ADR-0238); the report says what was not
        // checked, as the service's log does.
        let _ = writeln!(
            report,
            "Signature:    PawnIO's publisher's; revocation not checked (no cached data)"
        );
    }
    if let Some(refusal) = driver.refusal {
        // Which of the three kinds the refusal is, by what helps (ADR-0269);
        // the problem under it names each part that did not match.
        let _ = writeln!(report, "Refused:      {}", refused_as(refusal));
    }
    if let Some(problem) = &driver.problem {
        let _ = writeln!(report, "Problem:      {problem}");
    }
}

/// What a refused PawnIOLib is, and what helps, in the report's words
/// (ADR-0269): the split the window and the command line say as three
/// warnings.
fn refused_as(refusal: hwcockpit_hw::pawnio::Refusal) -> &'static str {
    use hwcockpit_hw::pawnio::Refusal;

    match refusal {
        Refusal::Replaced => {
            "not PawnIO's publisher's file - replaced or damaged; installing PawnIO again puts it back"
        }
        Refusal::CertificateNew => {
            "PawnIO's publisher's, with a certificate this build does not know yet - an update of HardwareCockpit helps, installing PawnIO again does not"
        }
        Refusal::LibraryOutdated => {
            "an older PawnIOLib than this build loads - installing the PawnIO HardwareCockpit carries puts the right one back"
        }
    }
}

/// What helps a run that stopped for want of a usable driver: installing
/// PawnIO, but for a library signed with a certificate of its publisher
/// this build does not know yet, which takes an update of HardwareCockpit
/// (ADR-0269).
fn remedy(driver: &hwcockpit_hw::DriverStatus) -> &'static str {
    if driver.refusal == Some(hwcockpit_hw::pawnio::Refusal::CertificateNew) {
        "Update HardwareCockpit and run the tool again."
    } else {
        "Install PawnIO and run the tool again."
    }
}

/// Writes which module blob is in use.
fn write_module(report: &mut String) {
    use hwcockpit_hw::modules::{self, ModuleSource};

    let _ = writeln!(report);
    let _ = writeln!(report, "Module");
    let _ = writeln!(report, "------");
    let _ = writeln!(report, "Release:      {}", modules::MODULE_RELEASE);
    let _ = writeln!(report, "Name:         {}", modules::LPC_IO.name);
    match modules::LPC_IO.resolve() {
        Ok((_, ModuleSource::Embedded)) => {
            let _ = writeln!(report, "Source:       embedded");
        }
        Ok((_, ModuleSource::File { path, sha256 })) => {
            // The digest, not just the path. A report that names a file says
            // which file; it has to say which bytes, because that is what ran
            // in the kernel on the machine this report is about.
            let _ = writeln!(
                report,
                "Source:       {} (overrides embedded)",
                path.display()
            );
            let _ = writeln!(report, "SHA-256:      {sha256}");
        }
        Err(error) => {
            let _ = writeln!(report, "Source:       unusable - {error}");
        }
    }
}

/// Runs detection plus register dumps and writes the result.
fn write_survey(report: &mut String) {
    let _ = writeln!(report);
    let _ = writeln!(report, "Detection");
    let _ = writeln!(report, "---------");

    let survey = match hwcockpit_hw::survey() {
        Ok(survey) => survey,
        Err(error) => {
            let _ = writeln!(report, "FAILED: {error}");
            return;
        }
    };

    if survey.detected.chips.is_empty() && survey.detected.unrecognised.is_empty() {
        let _ = writeln!(report, "Both slots were empty.");
    }

    for chip in &survey.detected.chips {
        let _ = writeln!(report);
        let _ = writeln!(report, "Chip:         {}", chip.model);
        let _ = writeln!(report, "Id:           0x{:04X}", chip.id);
        let _ = writeln!(
            report,
            "Slot:         {} (index port 0x{:02X})",
            chip.slot,
            if chip.slot == 0 { 0x2E } else { 0x4E }
        );
        let _ = writeln!(
            report,
            "Base address: {}",
            chip.base_address
                .map_or_else(|| "-".to_owned(), |base| format!("0x{base:04X}"))
        );
        let _ = writeln!(
            report,
            "Access:       {}",
            chip.access
                .map_or("not implemented for this chip", |scheme| scheme.name())
        );
        let _ = writeln!(report, "Verified:     {}", chip.verification.name());
        let _ = writeln!(report, "Writable:     {}", chip.writable);
        if let Some(problem) = &chip.problem {
            let _ = writeln!(report, "Problem:      {problem}");
        }
    }

    for raw in &survey.detected.unrecognised {
        let _ = writeln!(report);
        let _ = writeln!(
            report,
            "A slot answered with 0x{raw:04X}, which matches no known family."
        );
        let _ = writeln!(
            report,
            "The Winbond/Nuvoton/Fintek and ITE entry sequences were both tried; SMSC"
        );
        let _ = writeln!(
            report,
            "is not implemented yet. A chip that answers neither never enters"
        );
        let _ = writeln!(
            report,
            "configuration mode, so its registers return whatever was on the bus."
        );
    }

    for problem in &survey.dump_problems {
        let _ = writeln!(report);
        let _ = writeln!(report, "No register dump: {problem}");
    }

    for dump in &survey.detected.config_dumps {
        write_config_dump(report, dump);
    }

    write_verdict(report, &survey);

    // The board's names, once, for the board table (ADR-0159).
    let firmware = hwcockpit_hw::memory::firmware::read_board().ok().flatten();
    for dump in &survey.dumps {
        let _ = writeln!(report);
        let _ = writeln!(report, "Register Dump");
        let _ = writeln!(report, "-------------");
        let _ = writeln!(report);
        report.push_str(&dump.to_text());
        write_sensors(report, dump);
        write_board_table(report, dump, firmware.as_ref());
    }
}

/// Writes what the board table makes of the chip's inputs (ADR-0159): which
/// row, and per input the board's name, a divider of the table's, or that the
/// table leaves it unconnected - beside the chip's own name, so that a wrong
/// row is seen at once.
fn write_board_table(
    report: &mut String,
    dump: &hwcockpit_hw::motherboard::hwm::RegisterDump,
    firmware: Option<&hwcockpit_hw::memory::firmware::Board>,
) {
    let Some(sensors) = hwcockpit_hw::sensors::read(dump.layout_id, dump) else {
        return;
    };
    let maker = firmware.and_then(|board| board.maker.as_deref());
    let product = firmware.and_then(|board| board.product.as_deref());
    let Some(wiring) = hwcockpit_hw::motherboard::board::Wiring::for_layout(
        dump.layout_id,
        false,
        maker,
        product,
        &sensors,
    ) else {
        return;
    };
    let (known_maker, known_model) = wiring.recognised();

    let _ = writeln!(report);
    let _ = writeln!(report, "Board table");
    let _ = writeln!(report, "-----------");
    let _ = writeln!(report);
    let _ = writeln!(
        report,
        "Firmware names the board \"{}\" / \"{}\": maker {}, model {}.",
        maker.unwrap_or(""),
        product.unwrap_or(""),
        known_maker.unwrap_or("not in the table"),
        known_model.unwrap_or("not in the table")
    );
    let _ = writeln!(report, "Row used: {}.", wiring.row());
    let _ = writeln!(report);
    for voltage in &sensors.voltages {
        let pin = voltage.name.unwrap_or("-");
        let line = match wiring.voltage(voltage) {
            Some(rail) if rail.unconnected => "unconnected per table".to_owned(),
            Some(rail) => format!(
                "{:22} {:6.3} V{}",
                rail.name.unwrap_or(pin),
                rail.volts,
                if rail.divided {
                    "   divider from the table"
                } else {
                    ""
                }
            ),
            None => "not in the row".to_owned(),
        };
        let _ = writeln!(report, "  V{:<2} {pin:6} {line}", voltage.index);
    }
    for temperature in &sensors.temperatures {
        if let Some(name) = wiring.temperature(temperature) {
            let _ = writeln!(
                report,
                "  T{:<2} {:6} {name}",
                temperature.index, temperature.name
            );
        }
    }
    for fan in &sensors.fans {
        if let Some(name) = wiring.fan(fan.index) {
            let _ = writeln!(report, "  F{:<2} {name}", fan.index);
        }
    }
    for control in &sensors.controls {
        if let Some(name) = wiring.control(control.index) {
            let _ = writeln!(report, "  P{:<2} {name}", control.index);
        }
    }
}

/// Writes where every reading comes from, and the settings that decide what
/// is read. For a family ported from the tables this is what a report has to
/// confirm (ADR-0014); for a confirmed one it says where a value that looks
/// wrong came from. Nothing for a chip without a sensor map.
fn write_register_map(report: &mut String, dump: &hwcockpit_hw::motherboard::hwm::RegisterDump) {
    let Some(map) = hwcockpit_hw::sensors::register_map(dump.layout_id, dump) else {
        return;
    };
    let _ = writeln!(report);
    let _ = writeln!(report, "Register map");
    let _ = writeln!(report, "------------");
    let _ = writeln!(report);
    let _ = writeln!(
        report,
        "Where every reading above comes from, and the settings that decide what is"
    );
    let _ = writeln!(
        report,
        "read. How far this map is confirmed on hardware is under \"Verified\" in the"
    );
    let _ = writeln!(
        report,
        "detection above. A reading that does not match what the BIOS shows"
    );
    let _ = writeln!(report, "points at the line to look at.");
    let _ = writeln!(report);
    for line in &map {
        let _ = writeln!(report, "  {line}");
    }
}

/// Writes what the registers of a dump actually mean, where that is known.
///
/// The hex table is what a developer needs; this is what tells the person
/// running the tool whether the numbers are plausible for their machine.
fn write_sensors(report: &mut String, dump: &hwcockpit_hw::motherboard::hwm::RegisterDump) {
    // `layout_id` and not `id`: the first is the table entry, the second is
    // the chip's own answer, and for an entry with a mask they differ. A
    // NCT6779D answers 0xC562 where its entry is 0xC560, and asking with the
    // raw number said "no layout" about a chip the service was reading at
    // that very moment.
    if !hwcockpit_hw::sensors::supports(dump.layout_id) {
        let _ = writeln!(report);
        let _ = writeln!(
            report,
            "No sensor layout implemented for this chip yet - the register table"
        );
        let _ = writeln!(report, "above is still the useful part.");
        return;
    }

    // `layout_id` here too. The guard above was corrected and this was not,
    // so on a masked entry the guard let the chip through and the reading
    // three lines later found no map - and returned without a word, which
    // is how a whole section came to be missing from a report of a machine
    // that was being read correctly at the time.
    let Some(sensors) = hwcockpit_hw::sensors::read(dump.layout_id, dump) else {
        let _ = writeln!(report);
        let _ = writeln!(
            report,
            "The layout for this chip is implemented but refused this dump."
        );
        let _ = writeln!(
            report,
            "That is a fault in HardwareCockpit, not in the machine - please send this file."
        );
        return;
    };

    let _ = writeln!(report);
    let _ = writeln!(report, "Sensors");
    let _ = writeln!(report, "-------");
    let _ = writeln!(report);
    let _ = writeln!(
        report,
        "Voltages are measured at the chip pin. Mainboards put dividers in front"
    );
    let _ = writeln!(
        report,
        "of some rails, so a value may be half of what the rail really carries."
    );
    let _ = writeln!(report);
    for voltage in &sensors.voltages {
        let _ = writeln!(report, "  V{:<2} {:6.3} V", voltage.index, voltage.volts);
    }

    let _ = writeln!(report);
    for temperature in &sensors.temperatures {
        let Some(celsius) = temperature.celsius else {
            continue;
        };
        let origin = match temperature.origin {
            hwcockpit_hw::sensors::Origin::Input => "labelled by the chip".to_owned(),
            hwcockpit_hw::sensors::Origin::FanChannel { follows, .. } => {
                format!("follows {}", follows.unwrap_or("an unnamed source"))
            }
        };
        let _ = writeln!(
            report,
            "  T{:<2} {:22} {celsius:6.1} C   {origin}",
            temperature.index, temperature.name
        );
    }

    let _ = writeln!(report);
    for control in &sensors.controls {
        let duty = control
            .duty_percent
            .map_or_else(|| "    -".to_owned(), |percent| format!("{percent:5.1}"));
        let _ = writeln!(
            report,
            "  P{:<2} {duty} %   {:3}   {}",
            control.index,
            if control.dc_output { "DC" } else { "PWM" },
            control.mode.name()
        );
    }

    // The same outputs as raw bytes: what a takeover would save and put back
    // (ADR-0014). Worth the lines for a family nobody here has seen on
    // hardware - they are the evidence its output map is waiting for.
    if let Some(outputs) = hwcockpit_hw::sensors::read_outputs(dump.layout_id, dump) {
        let _ = writeln!(report);
        let _ = writeln!(
            report,
            "Fan output registers, as a takeover would save them:"
        );
        for output in &outputs {
            let _ = writeln!(report, "  P{:<2} {output}", output.index);
        }
    }

    let _ = writeln!(report);
    for fan in &sensors.fans {
        match fan.rpm {
            Some(0) => {
                let _ = writeln!(
                    report,
                    "  F{:<2} no pulses - empty header or a fan that is not turning",
                    fan.index
                );
            }
            Some(rpm) => {
                let _ = writeln!(report, "  F{:<2} {rpm:5} rpm", fan.index);
            }
            None => {
                let _ = writeln!(report, "  F{:<2} counter out of range", fan.index);
            }
        }
    }

    // After everything it explains.
    write_register_map(report, dump);
}

/// Writes the configuration space of a slot that could not be attributed.
///
/// This is the part that can save a second visit to the machine: a chip that
/// entered configuration mode and merely carries an id HardwareCockpit does not know
/// yet can be identified from these bytes.
fn write_config_dump(report: &mut String, dump: &hwcockpit_hw::ConfigDump) {
    let _ = writeln!(report);
    let _ = writeln!(report, "Configuration Space");
    let _ = writeln!(report, "-------------------");
    let _ = writeln!(report, "Slot:         {}", dump.slot);
    let _ = writeln!(report, "After probe:  {}", dump.probe);
    let _ = writeln!(report, "Response:     0x{:04X}", dump.response);
    let _ = writeln!(report);
    let _ = writeln!(
        report,
        "        00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F"
    );
    let _ = writeln!(report);
    for (index, row) in dump.bytes.chunks(16).enumerate() {
        let _ = write!(report, " {:04X}  ", index * 16);
        for byte in row {
            let _ = write!(report, " {byte:02X}");
        }
        let _ = writeln!(report);
    }
}

/// Writes the one paragraph somebody reads first.
///
/// A report that has to be interpreted to find out whether the run succeeded
/// is a report that gets misread. This says it outright.
fn write_verdict(report: &mut String, survey: &hwcockpit_hw::Survey) {
    let _ = writeln!(report);
    let _ = writeln!(report, "Result");
    let _ = writeln!(report, "------");
    let _ = writeln!(
        report,
        "Recognised chips:   {}",
        survey.detected.chips.len()
    );
    let _ = writeln!(report, "Register dumps:     {}", survey.dumps.len());
    let _ = writeln!(
        report,
        "Unattributable:     {}",
        survey.detected.unrecognised.len()
    );
    let _ = writeln!(report);

    if !survey.dumps.is_empty() {
        let _ = writeln!(
            report,
            "SUCCESS: a chip was recognised and its registers were read. This report"
        );
        let _ = writeln!(report, "contains everything that was needed.");
    } else if survey.detected.chips.is_empty() {
        let _ = writeln!(
            report,
            "NOTHING USABLE FOUND. Either this machine has no Super I/O chip HardwareCockpit"
        );
        let _ = writeln!(
            report,
            "can speak to, or it has one whose entry sequence is not implemented yet"
        );
        let _ = writeln!(
            report,
            "(SMSC is missing). On a notebook this is the normal outcome:"
        );
        let _ = writeln!(report, "there the embedded controller drives the fans.");
        if !survey.detected.config_dumps.is_empty() {
            let _ = writeln!(report);
            let _ = writeln!(
                report,
                "The configuration space above was captured all the same. If the chip"
            );
            let _ = writeln!(
                report,
                "answered one of the sequences and only its id is new, it can be"
            );
            let _ = writeln!(
                report,
                "identified from those bytes without visiting this machine again."
            );
        }
    } else {
        let _ = writeln!(
            report,
            "PARTIAL: a chip was recognised, but its registers could not be read."
        );
        let _ = writeln!(report, "The reason is printed above.");
    }
}

/// Picks where the report goes: next to the executable, or the working
/// directory when that is not writable.
fn report_path(token: &str) -> Result<PathBuf> {
    // Named after the report and not after the machine: a file called
    // `hwcockpit-report-OFFICE-PC.txt` says whose it is before anybody opens it.
    report_place(&format!("{}.txt", report_name(token)))
}

/// Where a report file called `name` goes: next to the executable, or the
/// working directory when that is not writable - for the quick report and
/// the detailed one alike (`measure.rs`).
pub(crate) fn report_place(name: &str) -> Result<PathBuf> {
    let beside_exe = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .map(|dir| dir.join(name));

    if let Some(path) = beside_exe {
        // Probing beats guessing: a folder under Program Files or a read-only
        // stick would fail at the end of the run, after all the work. The probe
        // is a new file of its own, never one that is there - a link at the
        // name is not followed - and it goes again at once, so that the report
        // can be created new in its place. It used to be written and left, and
        // the detailed report, created new, then found its own probe in the
        // way.
        if let Ok(probe) = hwcockpit_platform::folder::create_new_where_asked(&path) {
            drop(probe);
            let _ = std::fs::remove_file(&path);
            return Ok(path);
        }
    }

    Ok(std::env::current_dir()
        .context("finding a place for the report")?
        .join(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hwcockpit_hw::motherboard::hwm::{AccessScheme, DumpRow, RegisterDump};

    /// ADR-0210: the report says which Windows, which firmware, and the two
    /// settings a kernel driver depends on - what Windows does not say as
    /// such, not as off.
    #[test]
    fn the_report_names_the_windows_it_ran_on() {
        let os = hwcockpit_platform::os::Os {
            name: "Windows 11 Pro".to_owned(),
            display_version: Some("24H2".to_owned()),
            version: (10, 0, 26_100),
            revision: Some(6899),
            firmware: hwcockpit_platform::os::Firmware::Uefi,
            secure_boot: Some(true),
            memory_integrity: Some(false),
            driver_blocklist: None,
            up_for: std::time::Duration::from_secs(3600),
        };
        assert_eq!(
            windows_lines(&os),
            [
                "Windows:      Windows 11 Pro 24H2, 10.0.26100.6899",
                "Firmware:     uefi, Secure Boot on",
                "Integrity:    memory integrity off, driver blocklist not said",
            ]
        );
    }

    /// ADR-0269: the report says which of the three kinds a refused library is
    /// and what helps, above the problem that names each part; a run stopped for
    /// want of the driver is sent to an update of HardwareCockpit for a
    /// certificate this build does not know, and to PawnIO otherwise.
    #[test]
    fn the_report_says_which_kind_a_refused_library_is_and_what_helps() {
        use hwcockpit_hw::pawnio::Refusal;

        let refused = |refusal| hwcockpit_hw::DriverStatus {
            install_location: None,
            installed_version: Some(hwcockpit_hw::MINIMUM_PAWNIO.to_owned()),
            library_version: None,
            problem: Some("the reason".to_owned()),
            refusal,
            revocation_unchecked: false,
            too_new: false,
        };
        let lines = |status: &hwcockpit_hw::DriverStatus| {
            let mut report = String::new();
            write_driver(&mut report, status);
            report
                .lines()
                .filter(|line| line.starts_with("Refused:") || line.starts_with("Problem:"))
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        for (refusal, said, helps) in [
            (
                Refusal::Replaced,
                "Refused:      not PawnIO's publisher's file - replaced or damaged; installing PawnIO again puts it back",
                "Install PawnIO and run the tool again.",
            ),
            (
                Refusal::CertificateNew,
                "Refused:      PawnIO's publisher's, with a certificate this build does not know yet - an update of HardwareCockpit helps, installing PawnIO again does not",
                "Update HardwareCockpit and run the tool again.",
            ),
            (
                Refusal::LibraryOutdated,
                "Refused:      an older PawnIOLib than this build loads - installing the PawnIO HardwareCockpit carries puts the right one back",
                "Install PawnIO and run the tool again.",
            ),
        ] {
            let status = refused(Some(refusal));
            assert_eq!(
                lines(&status),
                [said, "Problem:      the reason"],
                "{refusal:?}"
            );
            assert_eq!(remedy(&status), helps, "{refusal:?}");
        }
        // A driver that is missing says no kind, and is installed.
        let missing = refused(None);
        assert_eq!(lines(&missing), ["Problem:      the reason"]);
        assert_eq!(remedy(&missing), "Install PawnIO and run the tool again.");
    }

    /// A refusal of `config.json` as the store words it.
    fn refused() -> crate::settings::StoreError {
        crate::settings::StoreError::Untrusted {
            path: "config.json".to_owned(),
            why: "it cannot be checked: access is denied".to_owned(),
        }
    }

    /// ADR-0265: without elevation the file is one only an administrator may
    /// open, and the report says so rather than give its switches as read.
    #[test]
    fn an_unelevated_run_says_the_configuration_is_an_administrator_s_to_read() {
        let asked = Asked::from_loaded(Err(refused()), false);
        assert_eq!(asked.unread, Some(Unread::NotElevated));
        assert!(!asked.embedded_controller && !asked.smu_table && !asked.asus_firmware_fans);
        let mut report = String::new();
        write_configuration(&mut report, asked.unread.as_ref());
        assert_eq!(
            report,
            "Configuration: not read - only an administrator may open it (ADR-0265); its switches count as off below.\n"
        );
    }

    /// Elevated, a refused file is said with what the store said: that is
    /// not the rights, and the reason is the one to read.
    #[test]
    fn an_elevated_run_says_why_the_configuration_was_refused() {
        let asked = Asked::from_loaded(Err(refused()), true);
        assert_eq!(asked.unread, Some(Unread::Refused(refused().to_string())));
        let mut report = String::new();
        write_configuration(&mut report, asked.unread.as_ref());
        assert_eq!(
            report,
            format!(
                "Configuration: not read ({}); its switches count as off below.\n",
                refused()
            )
        );
    }

    /// A file that was read - or none at all, the defaults - takes its
    /// switches from it, and the report adds no line.
    #[test]
    fn a_configuration_read_gives_its_switches_and_no_line() {
        let mut config = hwcockpit_config::Config::default();
        config.general.embedded_controller = true;
        config.general.smu_table = true;
        for elevated in [false, true] {
            let asked = Asked::from_loaded(
                Ok(crate::settings::Loaded::Stored(config.clone())),
                elevated,
            );
            assert_eq!(asked.unread, None);
            assert!(asked.embedded_controller && asked.smu_table && !asked.asus_firmware_fans);
            let fresh = Asked::from_loaded(
                Ok(crate::settings::Loaded::Fresh(
                    hwcockpit_config::Config::default(),
                )),
                elevated,
            );
            assert_eq!(fresh.unread, None);
        }
        let mut report = String::new();
        write_configuration(&mut report, None);
        assert_eq!(report, "");
    }

    /// The report says where a module's maker came from: the code, the
    /// part number, or the firmware's name as it stands.
    #[test]
    fn a_module_s_maker_says_where_it_came_from() {
        let module = |maker: Option<&str>, code: Option<&str>, from_part: bool| {
            hwcockpit_hw::memory::firmware::Module {
                place: None,
                bank: None,
                bytes: None,
                form: None,
                kind: None,
                speed: None,
                configured: None,
                maker: maker.map(str::to_owned),
                maker_code: code.map(str::to_owned),
                maker_from_part: from_part,
                part: None,
            }
        };
        assert_eq!(
            module_maker(&module(Some("Corsair"), None, true)),
            "Corsair (from the part number)"
        );
        assert_eq!(
            module_maker(&module(Some("G.Skill"), Some("04CD"), false)),
            "G.Skill (code 04CD)"
        );
        assert_eq!(
            module_maker(&module(Some("Kingston"), None, false)),
            "Kingston"
        );
        assert_eq!(module_maker(&module(None, None, false)), "-");
    }

    /// A dump of an IT8688E with its first fan output under board control.
    fn ite_dump() -> RegisterDump {
        let row = |address: u16, set: &[(usize, u8)]| {
            let mut bytes = [0u8; 16];
            for &(offset, value) in set {
                bytes[offset] = value;
            }
            DumpRow {
                address,
                bytes,
                valid: [true; 16],
            }
        };
        RegisterDump {
            chip: "ITE IT8688E".to_owned(),
            id: 0x8688,
            layout_id: 0x8688,
            revision: 0x88,
            base_address: 0x0A40,
            scheme: AccessScheme::IteIndexed,
            rows: vec![
                row(0x10, &[(0x3, 0x77), (0x5, 0x80)]),
                row(0x60, &[(0x3, 0x7F)]),
            ],
            note: None,
        }
    }

    /// A chip whose entry carries a mask is still decoded.
    ///
    /// The identifier a chip answers with and the identifier its table entry
    /// has are two numbers, and for an entry with a mask they are not the
    /// same one: an NCT6779D says 0xC562 where its entry is 0xC560. Asking
    /// with the raw number said "no layout implemented" about a chip the
    /// service was reading at that very moment - found in a report from the
    /// validation machine on 2026-09-26, the sixth place that had to be
    /// changed and the one that was missed.
    ///
    /// The fixture above cannot catch it: its two numbers are equal, as
    /// every chip's were until the first masked entry.
    #[test]
    fn a_chip_whose_entry_is_masked_is_still_read() {
        let dump = RegisterDump {
            chip: "Nuvoton NCT6779D".to_owned(),
            id: 0xC562,
            layout_id: 0xC560,
            revision: 0x62,
            base_address: 0x0290,
            scheme: AccessScheme::Banked,
            rows: Vec::new(),
            note: None,
        };

        let mut report = String::new();
        write_sensors(&mut report, &dump);

        assert!(
            !report.contains("No sensor layout implemented"),
            "the entry 0xC560 has a layout; the answer 0xC562 is the same chip"
        );
        // The guard was not the only place. Three lines below it the reading
        // asked with the raw number again and returned without a word, so
        // the whole section vanished from a report of a machine that was
        // being read correctly at that very moment. Found by holding the
        // catalogues against the chips' register maps, after the first fix
        // was announced as the last one.
        assert!(
            !report.contains("refused this dump"),
            "and the reading must ask with the entry as well"
        );
        assert!(report.contains("Sensors"), "so the section is there");
    }

    /// The raw bytes of every output go into the report - for a family never
    /// seen on hardware, they are the evidence its map is waiting for.
    #[test]
    fn the_report_shows_the_fan_output_registers() {
        let mut report = String::new();
        write_sensors(&mut report, &ite_dump());

        assert!(
            report.contains("Fan output registers, as a takeover would save them:"),
            "{report}"
        );
        assert!(
            report.contains(
                "  P0  board automatic: mode 0x0015=0x80 setpoint 0x0063=0x7F enable 0x0013=0x77"
            ),
            "{report}"
        );
        // Five outputs on this chip, one line each.
        assert_eq!(report.matches("setpoint 0x").count(), 5, "{report}");
    }

    /// A Nuvoton chip gets its register map too: the settings first, then
    /// every reading with the register it comes from.
    #[test]
    fn the_report_shows_the_register_map_of_a_nuvoton_chip() {
        let mut bytes = [0u8; 16];
        bytes[0] = 0x64;
        let dump = RegisterDump {
            chip: "Nuvoton NCT6791D".to_owned(),
            id: 0xC803,
            layout_id: 0xC803,
            revision: 0x03,
            base_address: 0x0290,
            scheme: AccessScheme::Banked,
            rows: vec![DumpRow {
                address: 0x480,
                bytes,
                valid: [true; 16],
            }],
            note: None,
        };
        let mut report = String::new();
        write_sensors(&mut report, &dump);

        assert!(report.contains("Register map"), "{report}");
        assert!(report.contains("  vbat mon     0x005D=--"), "{report}");
        assert!(
            report.contains("  V0           0x0480=0x64                         0.800 V"),
            "{report}"
        );
        assert!(report.contains("  T1 CPUTIN    0x0491=--"), "{report}");
    }

    /// The board table's row and what it makes of each input stand in the
    /// report, beside the chip's own names (ADR-0159).
    #[test]
    fn the_report_names_the_board_table_s_row() {
        let mut bytes = [0u8; 16];
        bytes[0] = 0x64;
        bytes[1] = 0x10;
        let dump = RegisterDump {
            chip: "Nuvoton NCT6791D".to_owned(),
            id: 0xC803,
            layout_id: 0xC803,
            revision: 0x03,
            base_address: 0x0290,
            scheme: AccessScheme::Banked,
            rows: vec![DumpRow {
                address: 0x480,
                bytes,
                valid: [true; 16],
            }],
            note: None,
        };
        let firmware = hwcockpit_hw::memory::firmware::Board {
            maker: Some("ASUSTeK COMPUTER INC.".to_owned()),
            product: Some("P8Z77-V".to_owned()),
        };
        let mut report = String::new();
        write_board_table(&mut report, &dump, Some(&firmware));

        assert!(report.contains("maker ASUS, model P8Z77_V."), "{report}");
        assert!(report.contains("Row used: ASUS P8Z77_V."), "{report}");
        assert!(report.contains("  V0  CPUVC  Vcore"), "{report}");
        assert!(
            report.contains("  V1  VIN1   unconnected per table"),
            "{report}"
        );
    }

    /// An ITE chip gets its register map in the report: the settings first,
    /// then every reading with the register it comes from.
    #[test]
    fn the_report_shows_the_register_map_of_an_ite_chip() {
        let mut report = String::new();
        write_sensors(&mut report, &ite_dump());

        assert!(report.contains("Register map"), "{report}");
        assert!(report.contains("  main ctrl    0x0013=0x77"), "{report}");
        assert!(report.contains("  shared       0x0077="), "{report}");
        assert!(report.contains("  T0 TMPIN0    0x0029="), "{report}");
    }

    // The report's graphics sections, pinned before the graphics classes are
    // cut along one trait (ADR-0178). Written through their seams, with the
    // probe handed in: `build` itself asks the real libraries.

    /// A kernel adapter of AMD's, as Windows would describe it.
    fn amd_adapter() -> hwcockpit_hw::gpu::Adapter {
        hwcockpit_hw::gpu::Adapter::new(hwcockpit_hw::gpu::d3dkmt::Description {
            interface: r"\\?\PCI#VEN_1002&DEV_73BF".to_owned(),
            instance: r"PCI\VEN_1002&DEV_73BF&SUBSYS_0E3A1002&REV_C1\6&2B0B8C8F&0&00000019"
                .to_owned(),
            vendor_id: Some(0x1002),
            device_id: Some(0x73BF),
            integrated: false,
            engines: Vec::new(),
            dedicated: true,
            limits: hwcockpit_hw::gpu::d3dkmt::Limits::default(),
            bus: None,
        })
    }

    /// The report's graphics are NVAPI's section, then ADL's, and nothing
    /// else - none for the graphics in a processor.
    #[test]
    fn the_graphics_sections_are_nvapi_then_adl() {
        let mut report = String::new();
        write_graphics_sections_with(
            &mut report,
            &[
                |report| write_graphics_with(report, || Ok(None), |_| {}),
                |report| write_graphics_amd_with(report, || Ok(None), Vec::new),
            ],
        );
        assert_eq!(
            report,
            "\nGraphics (NVAPI)\n----------------\n\
             No NVIDIA driver on this machine (nvapi64.dll absent).\n\
             \nGraphics (ADL)\n--------------\n\
             No AMD display library on this machine (atiadlxx.dll absent).\n"
        );
    }

    /// No NVIDIA driver: the heading and one line, and nothing further asked.
    #[test]
    fn the_nvapi_section_of_a_machine_without_the_driver() {
        let mut report = String::new();
        write_graphics_with(
            &mut report,
            || Ok(None),
            |_| panic!("nothing further without a driver"),
        );
        assert_eq!(
            report,
            "\nGraphics (NVAPI)\n----------------\n\
             No NVIDIA driver on this machine (nvapi64.dll absent).\n"
        );
    }

    /// A card: its name, its sensors, its coolers and its tachometer, what
    /// the newer coolers' interface answered, then the further readings.
    #[test]
    fn the_nvapi_section_lists_each_card_then_the_further_readings() {
        let mut report = String::new();
        write_graphics_with(
            &mut report,
            || {
                Ok(Some(hwcockpit_hw::gpu::nvapi::Probe {
                    interface: "NVidia Complete Version 1.10".to_owned(),
                    cards: vec![hwcockpit_hw::gpu::nvapi::Card {
                        name: "NVIDIA GeForce GT 1030".to_owned(),
                        sensors: vec!["sensor line".to_owned()],
                        coolers: vec!["cooler line".to_owned()],
                        tachometer: "none".to_owned(),
                        fan_coolers: vec!["fan cooler line".to_owned()],
                        fan_controls: vec!["fan control line".to_owned()],
                    }],
                }))
            },
            |report| report.push_str("further\n"),
        );
        assert_eq!(
            report,
            "\nGraphics (NVAPI)\n----------------\n\
             Interface:    NVidia Complete Version 1.10\n\
             Cards:        1\n\
             \n [0] NVIDIA GeForce GT 1030\n\
             \x20     sensor line\n\
             \x20     cooler line\n\
             \x20     tachometer: none\n\
             \x20     fan cooler line\n\
             \x20     fan control line\n\
             further\n"
        );
    }

    /// A card that refuses the cooler settings and answers the newer
    /// coolers' interface - the GTX 1650's case: the refusal stays, and each
    /// cooler of the newer interface is a line of its own beneath it.
    #[test]
    fn the_nvapi_section_says_the_newer_coolers_beside_a_refusal() {
        use hwcockpit_hw::gpu::nvapi::{FanControl, FanCooler, say_fan_controls, say_fan_coolers};
        let mut report = String::new();
        write_graphics_with(
            &mut report,
            || {
                Ok(Some(hwcockpit_hw::gpu::nvapi::Probe {
                    interface: "NVidia Complete Version 1.10".to_owned(),
                    cards: vec![hwcockpit_hw::gpu::nvapi::Card {
                        name: "NVIDIA GeForce GTX 1650".to_owned(),
                        sensors: Vec::new(),
                        coolers: vec!["cooler settings refused (status -104)".to_owned()],
                        tachometer: "none - this card measures no speed".to_owned(),
                        fan_coolers: say_fan_coolers(&Ok(vec![FanCooler {
                            id: 1,
                            rpm: 1180,
                            level: 33,
                            lowest: 0,
                            highest: 100,
                        }])),
                        fan_controls: say_fan_controls(&Ok(vec![FanControl {
                            id: 1,
                            level: 33,
                            mode: 0,
                        }])),
                    }],
                }))
            },
            |_| {},
        );
        assert!(report.ends_with(
            "      cooler settings refused (status -104)\n\
             \x20     tachometer: none - this card measures no speed\n\
             \x20     fan cooler[0] id=1 rpm=1180 level=33 % range=0..100 %\n\
             \x20     fan control[0] id=1 level=33 % mode=0 (auto)\n"
        ));
    }

    /// An NVAPI that refuses is said, and nothing further is asked.
    #[test]
    fn the_nvapi_section_says_a_refusal() {
        let problem = hwcockpit_hw::HwError::Denied("refused".to_owned());
        let expected =
            format!("\nGraphics (NVAPI)\n----------------\nNVAPI did not answer: {problem}\n");
        let mut report = String::new();
        write_graphics_with(
            &mut report,
            || Err(problem),
            |_| panic!("nothing further after a refusal"),
        );
        assert_eq!(report, expected);
    }

    /// No AMD library: the heading and one line - and the kernel's AMD
    /// adapters are not listed either.
    #[test]
    fn the_adl_section_of_a_machine_without_the_library() {
        let mut report = String::new();
        write_graphics_amd_with(
            &mut report,
            || Ok(None),
            || panic!("no kernel adapters without the library"),
        );
        assert_eq!(
            report,
            "\nGraphics (ADL)\n--------------\n\
             No AMD display library on this machine (atiadlxx.dll absent).\n"
        );
    }

    /// The made-up card: what ADL lists, then the card with every call's
    /// answer indented under it, then the kernel's AMD adapters.
    #[test]
    fn the_adl_section_lists_the_adapters_the_card_and_the_kernel_s_adapters() {
        let mut report = String::new();
        write_graphics_amd_with(
            &mut report,
            || hwcockpit_hw::gpu::amd::probe_with(Box::new(crate::testing::FakeAdl::overdrive_n())),
            || vec![amd_adapter()],
        );
        assert!(
            report.starts_with("\nGraphics (ADL)\n--------------\nadapters: 1\n"),
            "{report}"
        );
        let card = report.find("\n [0] AMD Radeon RX 6800\n").expect(&report);
        let kernel = report
            .find(concat!(
                r" kernel adapter PCI\VEN_1002&DEV_73BF&SUBSYS_0E3A1002&REV_C1\6&2B0B8C8F&0&00000019,",
                " integrated false, dedicated true, engines \n",
            ))
            .expect(&report);
        assert!(card < kernel, "the card before the kernel's adapters");
        let under_the_card = report
            .get(card + "\n [0] AMD Radeon RX 6800\n".len()..kernel)
            .expect("between the two");
        assert_ne!(under_the_card, "");
        assert!(
            under_the_card
                .lines()
                .all(|line| line.starts_with("      ")),
            "{under_the_card}"
        );
        assert!(report.ends_with("engines \n"), "the kernel's adapters last");
    }

    /// An ADL that refuses is said - and the kernel's AMD adapters are
    /// listed all the same, unlike a machine without the library.
    #[test]
    fn the_adl_section_says_a_refusal_and_still_lists_the_kernel_s_adapters() {
        let problem = hwcockpit_hw::HwError::Denied("refused".to_owned());
        let said = format!("ADL did not answer: {problem}\n");
        let mut report = String::new();
        write_graphics_amd_with(&mut report, || Err(problem), || vec![amd_adapter()]);
        assert!(
            report.starts_with(&format!("\nGraphics (ADL)\n--------------\n{said}")),
            "{report}"
        );
        assert!(report.contains(r" kernel adapter PCI\VEN_1002"), "{report}");
    }

    // The three sections of ADR-0160's probes, written through their seams
    // from constructed inputs: `build` itself asks the real hardware.

    /// The test machine's limits as `probe-cpu` read them on 2026-10-20,
    /// with each of the three counters answering differently.
    #[test]
    fn the_power_section_says_each_fact_and_each_counter() {
        use hwcockpit_hw::rapl::{PackageInfo, PackageLimits, PowerLimit};

        let facts = hwcockpit_hw::cpu::PowerFacts {
            limits: Some(PackageLimits {
                first: Some(PowerLimit {
                    watts: 255.0,
                    window_s: 1.0,
                    enabled: true,
                    clamped: false,
                }),
                second: None,
                locked: true,
            }),
            info: Some(PackageInfo {
                design_watts: Some(77.0),
                minimum_watts: Some(60.0),
                maximum_watts: None,
                maximum_window_s: None,
            }),
            turbo_mhz: vec![3900.0, 3900.0, 3900.0, 3900.0],
        };
        let mut report = String::new();
        write_power_with(
            &mut report,
            hwcockpit_hw::cpu::Vendor::Intel,
            &facts,
            &[
                ("package", Ok(true)),
                ("cores", Err("the read was refused (0xC0000096)".to_owned())),
                ("memory", Ok(false)),
            ],
        );
        assert_eq!(
            report,
            "\nProcessor power (Intel)\n-----------------------\n\
             PL1:          255.000 W over 1.000000 s, enabled yes, clamped no\n\
             PL2:          nought in the register - no limit\n\
             Locked:       yes\n\
             Power info:   TDP 77.000 W, minimum 60.000 W, maximum -, longest window -\n\
             Turbo:        3900 3900 3900 3900 MHz\n\
             Limited package answers\n\
             Limited cores   refused: the read was refused (0xC0000096)\n\
             Limited memory  not on this processor - nothing asked\n"
        );
    }

    /// A register refused costs its own lines; a processor that is not
    /// Intel's has every line say so.
    #[test]
    fn the_power_section_says_what_was_not_read_per_line() {
        let mut refused = String::new();
        write_power_with(
            &mut refused,
            hwcockpit_hw::cpu::Vendor::Intel,
            &hwcockpit_hw::cpu::PowerFacts::default(),
            &[],
        );
        for label in ["PL1:", "PL2:", "Locked:", "Power info:"] {
            assert!(
                refused.contains(&format!(
                    "{label:14}not read - the register is refused or absent, or no power units\n"
                )),
                "{label}: {refused}"
            );
        }
        assert!(
            refused.contains("Turbo:        not read - the register is refused or absent\n"),
            "{refused}"
        );

        let mut amd = String::new();
        write_power_with(
            &mut amd,
            hwcockpit_hw::cpu::Vendor::Amd,
            &hwcockpit_hw::cpu::PowerFacts::default(),
            &[],
        );
        assert_eq!(amd.matches("not an Intel processor").count(), 1, "{amd}");
        assert!(
            amd.contains("Not read:     not an Intel processor - "),
            "{amd}"
        );
        assert!(!amd.contains("PL1"), "{amd}");
    }

    /// Each core's clock, effective clock, requested voltage and power, then
    /// the regulator's three words with the voltages made of them.
    #[test]
    fn the_amd_section_shows_each_core_and_the_regulator_s_words() {
        use hwcockpit_hw::cpu::{CoreReading, Regulator, RegulatorWords};

        let sweep = [
            CoreReading {
                celsius: None,
                volts: Some(1.1),
                mhz: Some(3600.0),
                watts: Some(4.2),
                effective_mhz: Some(212.5),
            },
            CoreReading::default(),
        ];
        let words = RegulatorWords {
            telemetry: (0x0005_A008, Some(0)),
            core: (0x0005_A010, Some(0x48 << 16)),
            soc: (0x0005_A00C, None),
            decoded: Regulator {
                core_volts: Some(1.1),
                soc_volts: None,
            },
        };
        let mut report = String::new();
        write_amd_cores_with(&mut report, Some((&sweep, Some(words), (0x17, 0x71))));
        assert!(
            report.contains(
                "  Core #1      3600.0 MHz  effective     212.5 MHz      1.100 V       4.20 W\n"
            ),
            "{report}"
        );
        assert!(
            report.contains(
                "  Core #2           - MHz  effective         - MHz          - V          - W\n"
            ),
            "{report}"
        );
        assert!(
            report.ends_with(
                "Regulator (SVI2), its words on the management network:\n\
                 \x20 telemetry 0x0005A008 = 0x00000000\n\
                 \x20 core      0x0005A010 = 0x00480000  -> 1.100 V\n\
                 \x20 SoC       0x0005A00C = not read  -> no voltage (the plane does not report)\n"
            ),
            "{report}"
        );

        let mut unknown = String::new();
        write_amd_cores_with(&mut unknown, Some((&sweep, None, (0x19, 0x61))));
        assert!(
            unknown.ends_with(
                "Regulator (SVI2): no words known for family 0x19 model 0x61 - not read.\n"
            ),
            "{unknown}"
        );

        let mut intel = String::new();
        write_amd_cores_with(&mut intel, None);
        assert_eq!(
            intel,
            "\nProcessor cores (AMD)\n---------------------\n\
             Not an AMD processor - nothing of this section is read.\n"
        );
    }

    /// The test machine's scan, shortened: the write disable, each call with
    /// its answer as `probe-spd` prints it, and each place's verdict.
    #[test]
    fn the_smbus_section_shows_the_scan_call_by_call() {
        use hwcockpit_hw::memory::spd::{
            Call, Controller, Device, Found, Logged, Read, ScanRecord, Slot, Unreadable,
        };

        let slot = |number| Slot::new(number).expect("a slot");
        let scanned = crate::memory::BusScan {
            kinds: vec!["DDR3".to_owned(), "DDR3".to_owned()],
            done: crate::memory::Done::Scanned {
                chosen: Some(Controller::I801),
                record: ScanRecord {
                    controller: Some(Controller::I801),
                    lock_taken: true,
                    lock_abandoned: false,
                    spd_write_disabled: Some(false),
                    port: None,
                    outcome: Ok(vec![Found {
                        slot: slot(0),
                        temperature: Err(Unreadable::NoSensor),
                    }]),
                    problem: None,
                    calls: vec![
                        Logged {
                            call: Call::WriteProtection,
                            answer: Ok(0),
                        },
                        Logged {
                            call: Call::Transfer(Read::byte(Device::Spd(slot(0)), 0x00)),
                            answer: Ok(0x92),
                        },
                        Logged {
                            call: Call::Transfer(Read::word(Device::Sensor(slot(0)), 0x00)),
                            answer: Err("the module refused".to_owned()),
                        },
                    ],
                },
            },
        };
        let mut report = String::new();
        write_memory_bus_with(&mut report, "the scan at start", Ok(&scanned));
        assert_eq!(
            report,
            "\nMemory modules on the SMBus (ADR-0180)\n\
             --------------------------------------\n\
             Source:       the scan at start\n\
             SMBIOS kinds: DDR3, DDR3\n\
             Looked for:   [Ddr3]\n\
             Controller:   i801, its module SmbusI801 loaded\n\
             SMBus lock:   taken\n\
             SPD write disable: NOT set - nothing in the chipset stops a write to the modules' EEPROMs\n\
             Calls:        3\n\
             \x20 WriteProtection: 0x0000\n\
             \x20 read 0x50 register 0x00 Byte: 0x0092\n\
             \x20 read 0x18 register 0x00 Word: no answer\n\
             Places:\n\
             \x20 place 0: not readable, no_sensor\n"
        );
    }

    /// AMD's port, a lock not taken and a port not moved, each said.
    #[test]
    fn the_smbus_section_says_the_port_and_why_it_stopped() {
        use hwcockpit_hw::memory::spd::{Call, Controller, Logged, ScanRecord, Unscanned};

        let record =
            |lock_taken, outcome, problem: Option<&str>, port, calls| crate::memory::BusScan {
                kinds: vec!["DDR4".to_owned()],
                done: crate::memory::Done::Scanned {
                    chosen: Some(Controller::Piix4),
                    record: ScanRecord {
                        controller: Some(Controller::Piix4),
                        lock_taken,
                        lock_abandoned: false,
                        spd_write_disabled: None,
                        port,
                        outcome,
                        problem: problem.map(str::to_owned),
                        calls,
                    },
                },
            };
        let elsewhere = record(
            true,
            Err(Unscanned::OtherPort),
            None,
            Some(2),
            vec![Logged {
                call: Call::CurrentPort,
                answer: Ok(2),
            }],
        );
        let mut report = String::new();
        write_memory_bus_with(&mut report, "here", Ok(&elsewhere));
        assert!(
            report.contains("Port:         2, asked with -1 - not moved\n"),
            "{report}"
        );
        assert!(report.contains("  CurrentPort: 0x0002\n"), "{report}");
        assert!(
            report.ends_with("Not scanned:  other_port - the port is not moved (ADR-0180)\n"),
            "{report}"
        );

        let busy = record(
            false,
            Err(Unscanned::BusBusy),
            Some("held for 5000 ms"),
            None,
            Vec::new(),
        );
        let mut report = String::new();
        write_memory_bus_with(&mut report, "here", Ok(&busy));
        assert!(
            report.ends_with(
                "SMBus lock:   not taken (bus_busy): held for 5000 ms - nothing was read\n"
            ),
            "{report}"
        );
        assert!(!report.contains("Calls:"), "{report}");
    }

    /// Without DDR3, DDR4 or DDR5 among the kinds - or without the driver - the
    /// scan the report asks for never reaches the bus: no controller, no lock,
    /// no call (ADR-0180).
    #[test]
    fn the_smbus_section_does_not_touch_the_bus_without_ddr_kinds() {
        let (soldered, bus) = crate::memory::scan_bus(true, vec!["LPDDR5".to_owned()]);
        assert!(bus.is_none());
        assert_eq!(soldered.done, crate::memory::Done::Untouched);
        let mut report = String::new();
        write_memory_bus_with(&mut report, "here", Ok(&soldered));
        assert!(
            report.ends_with(
                "SMBIOS kinds: LPDDR5\n\
                 Not scanned:  none of them is DDR3, DDR4 or DDR5 - the bus was not touched.\n"
            ),
            "{report}"
        );

        let (nothing, _) = crate::memory::scan_bus(true, Vec::new());
        assert_eq!(nothing.done, crate::memory::Done::Untouched);

        let (unreachable, bus) = crate::memory::scan_bus(false, vec!["DDR4".to_owned()]);
        assert!(bus.is_none());
        assert_eq!(unreachable.done, crate::memory::Done::NoDriver);

        let mut none = String::new();
        write_memory_bus_with(&mut none, "here", Err(&"no table".to_owned()));
        assert!(none.ends_with("Not scanned:  no table.\n"), "{none}");
    }

    /// What the service's reading says of itself, in the running service.
    fn reading_state() -> hwcockpit_ipc::SmuTable {
        hwcockpit_ipc::SmuTable {
            offered: true,
            state: "off".to_owned(),
            code_name: Some("matisse".to_owned()),
            version: None,
            reason: None,
            found_mhz: None,
            expected_mhz: None,
            tdc: None,
            edc: None,
            fabric_clock: None,
            uncore_clock: None,
            memory_clock: None,
            soc_temperature: None,
        }
    }

    /// What the report asks on the Ryzen machine's processor.
    fn matisse(switched_on: bool, reachable: bool) -> SmuAsked {
        SmuAsked {
            processor: (hwcockpit_hw::cpu::Vendor::Amd, 0x17, 0x71),
            code_name: Some(hwcockpit_hw::cpu::smu::CodeName::Matisse),
            switched_on,
            reachable,
            service: Some(reading_state()),
        }
    }

    /// Switched off - or without the rights - the SMU is asked nothing: the
    /// reading is never called, and the log of its calls stays empty.
    #[test]
    fn the_smu_section_sends_nothing_with_the_switch_off() {
        for (switched_on, reachable, said) in [
            (
                false,
                true,
                "Switch:       off - the table is not read and no command is sent to the SMU.\n",
            ),
            (
                false,
                false,
                "Switch:       off - the table is not read and no command is sent to the SMU.\n",
            ),
            (
                true,
                false,
                "Switch:       on; not read - no administrator rights or no driver.\n",
            ),
        ] {
            let mut calls: Vec<hwcockpit_hw::cpu::smu::CodeName> = Vec::new();
            let mut report = String::new();
            write_smu_with(&mut report, &matisse(switched_on, reachable), |code_name| {
                calls.push(code_name);
                (Err("asked".to_owned()), None)
            });
            assert!(calls.is_empty(), "nothing is sent: {calls:?}");
            assert_eq!(
                report,
                format!(
                    "\nSMU table (ADR-0183)\n--------------------\n\
                     Code name:    matisse (the module's number {})\n\
                     Service:      off\n\
                     {said}",
                    hwcockpit_hw::cpu::smu::CodeName::Matisse.number()
                )
            );
        }

        // Nor on a processor that is not AMD's, or whose table is unknown.
        for (asked, said) in [
            (
                SmuAsked {
                    processor: (hwcockpit_hw::cpu::Vendor::Intel, 6, 0x3A),
                    code_name: None,
                    ..matisse(true, true)
                },
                "Not an AMD processor - the SMU is not asked.\n",
            ),
            (
                SmuAsked {
                    processor: (hwcockpit_hw::cpu::Vendor::Amd, 0x17, 0x60),
                    code_name: None,
                    ..matisse(true, true)
                },
                "No table layout is known for family 0x17 model 0x60 - the SMU is never asked.\n",
            ),
        ] {
            let mut report = String::new();
            write_smu_with(&mut report, &asked, |_| {
                panic!("nothing is sent to an SMU without a known table")
            });
            assert!(report.ends_with(said), "{report}");
        }
    }

    /// Switched on: read once, its version, address and size, the raw
    /// words around each word a layout reads, the decoded values and the
    /// memory clock's check.
    #[test]
    fn the_smu_section_shows_the_table_with_the_switch_on() {
        use hwcockpit_hw::cpu::smu::CodeName;

        // Zen 2's layout (version 0x00240903): TDC at 15, EDC at 21, the
        // clocks at 48, 50 and 51, the SoC at 115; 0x518 bytes.
        let mut table = vec![0u64; 0x518 / 8 + 1];
        let mut set = |index: usize, value: f32| {
            let bits = u64::from(value.to_bits());
            let cell = &mut table[index / 2];
            *cell |= if index.is_multiple_of(2) {
                bits
            } else {
                bits << 32
            };
        };
        set(0, 1.0);
        set(15, 95.0);
        set(51, 1600.0);
        set(115, 45.5);
        let mut asked = Vec::new();
        let mut report = String::new();
        write_smu_with(&mut report, &matisse(true, true), |code_name| {
            asked.push(code_name);
            (
                Ok(SmuRead {
                    version: 0x0024_0903,
                    address: 0xDC20_0000,
                    cells: Some(Ok(table)),
                }),
                Some(3200),
            )
        });
        assert_eq!(asked, [CodeName::Matisse], "read once");
        for line in [
            "Switch:       on - read once for this report\n",
            "Version:      0x00240903\n",
            "Address:      0xdc200000\n",
            "Size:         0x518 bytes, as the template knows it\n",
            "Cells read:   164\n",
            "  index  offset  bits        float          word of\n",
            "     15  0x003c  0x42be0000  95             current/tdc in 0x00240903\n",
            "     13  0x0034  0x00000000  0              \n",
            "    115  0x01cc  0x42360000  45.5           temp/soc in 0x00240903\n",
            "Layout:       known (6 quantities)\n",
            "  CPU TDC         95\n",
            "  CPU EDC         none (nought)\n",
            "  Memory          1600\n",
            "Memory clock: 1600 MHz in the table, 1600 MHz expected - the check passes\n",
        ] {
            assert!(report.contains(line), "{line:?} in {report}");
        }
    }

    /// A version of no known size is resolved and not copied; a version
    /// with no layout is shown raw and not decoded.
    #[test]
    fn the_smu_section_reads_no_table_of_an_unknown_size() {
        let mut report = String::new();
        write_smu_with(&mut report, &matisse(true, true), |_| {
            (
                Ok(SmuRead {
                    version: 0x0024_0999,
                    address: 0x1000,
                    cells: None,
                }),
                None,
            )
        });
        assert!(
            report.ends_with(
                "Version:      0x00240999\nAddress:      0x1000\n\
                 Size:         not known for this version - nothing is copied or read\n"
            ),
            "{report}"
        );

        let mut report = String::new();
        write_smu_with(&mut report, &matisse(true, true), |_| {
            (
                Ok(SmuRead {
                    version: 0x0024_0902,
                    address: 0x1000,
                    cells: Some(Ok(vec![1; 0x514 / 8 + 1])),
                }),
                Some(3200),
            )
        });
        assert!(
            report.ends_with(
                "Layout:       not known for this version - the service reads nothing of it\n"
            ),
            "{report}"
        );
    }
}

#[cfg(test)]
mod battery_tests {
    use hwcockpit_hw::battery::{
        Battery, Found, Information, Level, Link, POWER_ON_LINE, Query, Refusal, SYSTEM_BATTERY,
        SystemPower,
    };

    use super::write_battery_with;

    /// The notebook's battery as measured (ADR-0186).
    struct Notebook;

    impl Link for Notebook {
        fn ask(&mut self, query: Query, answer: &mut [u8]) -> Result<usize, Refusal> {
            let bytes: Vec<u8> = match query {
                Query::Tag => 1_u32.to_le_bytes().to_vec(),
                Query::Status { .. } => [
                    POWER_ON_LINE.to_le_bytes(),
                    59_665_u32.to_le_bytes(),
                    16_526_u32.to_le_bytes(),
                    0_u32.to_le_bytes(),
                ]
                .concat(),
                Query::Information {
                    level: Level::Information,
                    ..
                } => {
                    let information = Information {
                        capabilities: SYSTEM_BATTERY,
                        technology: 1,
                        chemistry: *b"OTI0",
                        designed_capacity: 75_002,
                        full_charged_capacity: 75_034,
                        cycle_count: 0,
                    };
                    let mut bytes = vec![0; 36];
                    bytes[0..4].copy_from_slice(&information.capabilities.to_le_bytes());
                    bytes[4] = information.technology;
                    bytes[8..12].copy_from_slice(&information.chemistry);
                    bytes[12..16].copy_from_slice(&information.designed_capacity.to_le_bytes());
                    bytes[16..20].copy_from_slice(&information.full_charged_capacity.to_le_bytes());
                    bytes
                }
                Query::Information {
                    level: Level::EstimatedTime,
                    ..
                } => u32::MAX.to_le_bytes().to_vec(),
                Query::Information { .. } => return Err(Refusal::Unsupported),
            };
            answer[..bytes.len()].copy_from_slice(&bytes);
            Ok(bytes.len())
        }
    }

    fn mains() -> SystemPower {
        SystemPower {
            ac_line: 1,
            flag: 1,
            percent: 80,
            status: 0,
            life_time: u32::MAX,
            full_life_time: u32::MAX,
        }
    }

    #[test]
    fn the_report_names_what_each_query_answered() {
        let mut report = String::new();
        let battery = Battery::open(Notebook).expect("opens");
        write_battery_with(
            &mut report,
            Some(mains()),
            Ok(vec![Found {
                index: 0,
                battery: Ok(battery),
            }]),
        );
        for said in [
            "GetSystemPowerStatus: ac line 1  flag 1  percent 80  saver off  life -1  full life -1",
            " [0] a system battery, shown  capabilities 0x80000000  units mWh  tag 1",
            "chemistry \"OTI0\" (in none of Microsoft's abbreviations)",
            "design 75002 mWh  full 75034 mWh  full of design 100.04 %  cycles not reported (0)",
            "temperature not reported",
            "power state 0x1  capacity 59665 mWh  voltage 16526 mV  rate 0 mW",
            "estimated time unknown",
            "read as: level 79.5 %  remaining 59.665 Wh  rate 0.000 W  voltage 16.526 V",
            "Never asked: the serial number",
        ] {
            assert!(report.contains(said), "{said}\n{report}");
        }
    }

    #[test]
    fn a_desktop_s_report_says_no_battery() {
        let mut report = String::new();
        let desktop = SystemPower {
            flag: 128,
            percent: 255,
            ..mains()
        };
        write_battery_with::<Notebook>(&mut report, Some(desktop), Ok(Vec::new()));
        assert!(report.contains("flag 128 (no system battery)"), "{report}");
        assert!(
            report.contains("No battery interface - no battery."),
            "{report}"
        );
    }
}

#[cfg(test)]
mod privacy_tests {
    use super::{Pseudonyms, report_name, said};

    /// A report is sent, and it used to name the sender.
    #[test]
    fn a_report_names_neither_the_machine_nor_a_serial_number() {
        let names = Pseudonyms::draw().expect("the system gives random bytes");
        let serial = "WD-WCC4N1234567";

        let pseudonym = said(Some(&names), serial, "-");
        assert_ne!(pseudonym, serial, "the serial itself must not be in there");
        assert!(
            !pseudonym.contains("1234567"),
            "nor any part of it: {pseudonym}"
        );

        // The same drive twice in one report is the same drive to a reader.
        assert_eq!(pseudonym, said(Some(&names), serial, "-"));

        // And a different report says something else about it, so two reports
        // in one issue cannot be tied together.
        let other = Pseudonyms::draw().expect("random bytes");
        assert_ne!(
            pseudonym,
            said(Some(&other), serial, "-"),
            "the salt is what makes a short serial unguessable"
        );

        // The file is named after the report, not after the machine.
        assert_eq!(
            report_name(&names.token),
            format!("hwcockpit-report-{}", names.token)
        );
        assert_ne!(names.token, "");
    }

    /// Without a salt, nothing is written rather than something reversible.
    ///
    /// A digest of a fifteen-character serial with no salt is a serial: the
    /// space is small enough to walk. A gap says what it is; a reversible
    /// digest says it is protected.
    #[test]
    fn nothing_is_pseudonymised_without_a_salt() {
        let said_without = said(None, "WD-WCC4N1234567", "-");
        assert!(said_without.contains("no salt"), "{said_without}");
        assert!(!said_without.contains("1234567"));

        // And an identifier the machine never reported stays plainly absent.
        assert_eq!(said(None, "", "- (none reported)"), "- (none reported)");
    }
}

#[cfg(test)]
mod notebook_fan_tests {
    use std::time::Duration;

    use hwcockpit_hw::acpi::asus::{AtkError, Device};

    use super::{NotebookAsked, write_notebook_fans_with};
    use crate::notebook_fans::{Answer, Firmware, Outcome, Record};

    /// The notebook's firmware as the probe read it: two fans and the mode.
    struct Notebook {
        asked: std::sync::Arc<std::sync::Mutex<Vec<Device>>>,
    }

    impl Firmware for Notebook {
        fn open(&mut self) -> Result<String, AtkError> {
            Ok(r"ACPI\PNP0C14\ATK_0".to_owned())
        }

        fn ask(&mut self, devices: &[Device]) -> Vec<Answer> {
            self.asked
                .lock()
                .expect("not poisoned")
                .extend_from_slice(devices);
            devices
                .iter()
                .map(|device| Answer {
                    device: *device,
                    outcome: Outcome::Answered(match device {
                        Device::CpuFan => 0x0001_0024,
                        Device::SecondFan => 0x0001_0023,
                        Device::MidFan => hwcockpit_hw::acpi::asus::UNSUPPORTED,
                        Device::FanMode => 0x0A07_0000,
                    }),
                    took: Duration::from_micros(6_200),
                })
                .collect()
        }
    }

    fn asked<'a>(
        product: &'a str,
        switched_on: bool,
        running: Option<&'a (hwcockpit_ipc::NotebookFans, Record)>,
    ) -> NotebookAsked<'a> {
        NotebookAsked {
            maker: Some("ASUSTeK COMPUTER INC."),
            product: Some(product),
            firmware: Some("S5606MA.318"),
            switched_on,
            elevated: true,
            running,
        }
    }

    /// The notebook's section: listed, the instance, each fixed ID's raw
    /// answer decoded and timed, the fan mode's raw word - never the middle
    /// fan.
    #[test]
    fn the_notebook_s_answers_are_recorded_raw() {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let shared = std::sync::Arc::clone(&calls);
        let mut report = String::new();
        write_notebook_fans_with(&mut report, &asked("S5606MA", false, None), move || {
            Box::new(Notebook { asked: shared })
        });
        assert!(report.contains("S5606MA, firmware S5606MA.318"), "{report}");
        assert!(report.contains("Listed:       yes"), "{report}");
        assert!(report.contains(r"ACPI\PNP0C14\ATK_0"), "{report}");
        assert!(
            report.contains("0x00110013 cpu   0x00010024  3600 rpm"),
            "{report}"
        );
        assert!(
            report.contains("0x00110014 gpu   0x00010023  3500 rpm"),
            "{report}"
        );
        assert!(
            report.contains("0x00110019 mode  0x0a070000  value 0, flags as read"),
            "{report}"
        );
        assert!(report.contains("6.20 ms"), "{report}");
        assert!(report.contains("Nothing was set."), "{report}");
        assert_eq!(
            *calls.lock().expect("not poisoned"),
            [Device::CpuFan, Device::SecondFan, Device::FanMode]
        );
    }

    /// Another ASUS model with the switch off: one line, nothing asked, the
    /// interface not even opened.
    #[test]
    fn an_unlisted_model_switched_off_is_not_asked() {
        let mut report = String::new();
        write_notebook_fans_with(&mut report, &asked("UX3405MA", false, None), || {
            panic!("nothing is opened with the switch off")
        });
        assert!(report.contains("Listed:       no"), "{report}");
        assert!(
            report.contains("Nothing was asked: the switch is off."),
            "{report}"
        );
    }

    /// Switched on, the closed set of three fans is asked, and no mode.
    #[test]
    fn an_unlisted_model_switched_on_is_asked_three_fans() {
        let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let shared = std::sync::Arc::clone(&calls);
        let mut report = String::new();
        write_notebook_fans_with(&mut report, &asked("UX3405MA", true, None), move || {
            Box::new(Notebook { asked: shared })
        });
        assert!(report.contains("0x00110031 mid "), "{report}");
        assert!(report.contains("unsupported"), "{report}");
        assert_eq!(
            *calls.lock().expect("not poisoned"),
            [Device::CpuFan, Device::SecondFan, Device::MidFan]
        );
    }

    /// A source that stopped is not asked behind; what it kept is shown.
    #[test]
    fn a_stopped_source_is_not_asked_behind() {
        let said = hwcockpit_ipc::NotebookFans {
            maker: None,
            model: Some("S5606MA".to_owned()),
            listed: true,
            firmware: None,
            same_firmware: Some(true),
            state: "stopped".to_owned(),
            reason: Some("no_answer".to_owned()),
            sensors: vec!["acpi/asus/fan/cpu".to_owned()],
        };
        let record = Record {
            instance: Some(r"ACPI\PNP0C14\ATK_0".to_owned()),
            at_start: vec![(Device::CpuFan, Outcome::Answered(0x0001_0024))],
            answered: 12,
            unanswered: 6,
            slowest: Some(Duration::from_millis(151)),
            last: vec![(Device::CpuFan, Duration::from_secs(2))],
        };
        let running = (said, record);
        let mut report = String::new();
        write_notebook_fans_with(
            &mut report,
            &asked("S5606MA", false, Some(&running)),
            || panic!("a stopped source is not asked behind"),
        );
        assert!(
            report.contains("Service:      stopped (no_answer)"),
            "{report}"
        );
        assert!(
            report.contains("12 calls answered, 6 not; slowest 151.00 ms"),
            "{report}"
        );
        assert!(
            report.contains("at start 0x00110013 cpu   0x00010024  3600 rpm"),
            "{report}"
        );
        assert!(report.contains("Not asked now"), "{report}");
    }

    /// Another maker's machine: WMI is not touched.
    #[test]
    fn another_maker_s_machine_is_not_asked() {
        let mut report = String::new();
        let mut other = asked("S5606MA", true, None);
        other.maker = Some("Micro-Star International Co., Ltd.");
        write_notebook_fans_with(&mut report, &other, || panic!("never opened"));
        assert!(report.contains("not an ASUS machine"), "{report}");
    }

    /// The place of a report is probed with a file of its own that goes again
    /// at once, so that the report - created new, never written over a name
    /// that is there - finds the place free.
    #[test]
    fn the_place_of_a_report_is_probed_without_leaving_a_file() {
        let name = format!("hwcockpit-report-probe-{}.txt", std::process::id());
        let place = crate::diagnose::report_place(&name).expect("a place");
        assert!(!place.exists(), "the probe stayed at {}", place.display());
        let created = hwcockpit_platform::folder::create_new_where_asked(&place)
            .expect("created new where the probe was");
        drop(created);
        std::fs::remove_file(&place).expect("cleaned up");
    }
}

/// The diagnostic bundle's own files and the script that builds it
/// (`docs/07-operations/support.md`, "Building the diagnostic bundle").
#[cfg(test)]
mod bundle_tests {
    use crate::diagnose::report_name;

    /// The bundle's script, as the repository keeps it and the build copies it.
    const BUNDLE_SCRIPT: &[u8] = include_bytes!("../diagnostic/Bericht erstellen.cmd");

    /// The bundle's readme.
    const BUNDLE_README: &[u8] = include_bytes!("../diagnostic/LIESMICH.txt");

    /// The script that builds the bundle.
    const BUNDLE_BUILD: &str = include_str!("../../../scripts/build-diagnostic.ps1");

    /// Whether every line break in `bytes` is CRLF, none a bare LF.
    fn crlf_only(bytes: &[u8]) -> bool {
        bytes.first() != Some(&b'\n')
            && bytes
                .windows(2)
                .filter(|pair| pair.get(1) == Some(&b'\n'))
                .all(|pair| pair.first() == Some(&b'\r'))
    }

    /// The bundle's script asks Windows for administrator rights for
    /// `hwcockpitd.exe` itself - so that the prompt names the signed program
    /// and its publisher, not the script or the command processor -, beside the
    /// script whatever the working directory, waits for it, and lists the
    /// report under the name the program gives it. CRLF, and no BOM, which
    /// would spoil the first line; the code page set before the first word.
    #[test]
    fn the_bundle_s_script_asks_windows_for_the_program_itself() {
        assert!(
            BUNDLE_SCRIPT.starts_with(b"@echo off\r\n"),
            "no BOM, and a command as the first line"
        );
        assert!(crlf_only(BUNDLE_SCRIPT), "a bare LF in the script");
        let script = std::str::from_utf8(BUNDLE_SCRIPT).expect("UTF-8");
        let lines: Vec<&str> = script.lines().map(str::trim).collect();
        let at = |text: &str| {
            lines
                .iter()
                .position(|line| line.contains(text))
                .unwrap_or_else(|| panic!("the script has no line `{text}`"))
        };
        let code_page = at("chcp 65001");
        let first_word = lines
            .iter()
            .position(|line| line.starts_with("echo "))
            .expect("words");
        assert!(code_page < first_word, "the code page after the first word");
        let here = at("set \"HWCOCKPIT_HERE=%~dp0\"");
        let started =
            at("Start-Process -FilePath (Join-Path $env:HWCOCKPIT_HERE 'hwcockpitd.exe')");
        assert!(here < started);
        let start = lines.get(started).expect("the line");
        assert!(start.starts_with("powershell.exe -NoProfile "), "{start}");
        for part in [
            "-ArgumentList '--diagnose'",
            "-WorkingDirectory $env:HWCOCKPIT_HERE",
            "-Verb RunAs",
            "-Wait",
        ] {
            assert!(start.contains(part), "{part} missing from {start}");
        }
        assert!(started < at(&format!("\"%HWCOCKPIT_HERE%{}.txt\"", report_name("*"))));
    }

    /// The readme names every file the build puts into the bundle, in German
    /// and in English, with the way to check the program and the report's name;
    /// UTF-8 with a BOM and CRLF, as Notepad shows it.
    #[test]
    fn the_bundle_s_readme_names_every_file_of_the_bundle() {
        assert!(BUNDLE_README.starts_with(&[0xEF, 0xBB, 0xBF]), "no BOM");
        assert!(crlf_only(BUNDLE_README), "a bare LF in the readme");
        let readme = std::str::from_utf8(BUNDLE_README).expect("UTF-8");
        let (german, english) = readme
            .split_once("HardwareCockpit - hardware report")
            .expect("German, then English");
        let report = format!("{}.txt", report_name("..."));
        let files = [
            "hwcockpitd.exe",
            "Bericht erstellen.cmd",
            "LIESMICH.txt",
            "PawnIO_setup.exe",
            // The licences, under the names an installation gives them:
            // the program is passed on, and what is built into it with it.
            "LICENSE.txt",
            "THIRD-PARTY-NOTICES.txt",
            "LICENSE-LGPL-2.1.txt",
            "DEPENDENCY-LICENSES.txt",
        ];
        for part in [german, english] {
            for named in files.iter().copied().chain([
                "SHA256SUMS",
                "Get-FileHash .\\hwcockpitd.exe",
                &report,
            ]) {
                assert!(part.contains(named), "{named} missing");
            }
        }
        for file in files {
            assert!(
                BUNDLE_BUILD.contains(&format!("Name = '{file}'")),
                "the build does not put {file} into the bundle"
            );
        }
        // The source of the modules in the program (ADR-0291): the readme
        // names the archive of the modules' release, and the build takes
        // the one archive beside the modules, under its own name.
        let source = hwcockpit_hw::modules::MODULE_SOURCE_ARCHIVE;
        for part in [german, english] {
            assert!(part.contains(source), "{source} missing");
        }
        for line in [
            "-Filter 'PawnIO.Modules-*-source.zip' -File)",
            "if ($source.Count -ne 1) {",
            "@{ From = $source[0].FullName; Name = $source[0].Name }",
        ] {
            assert!(
                BUNDLE_BUILD.lines().any(|each| each.trim().ends_with(line)),
                "build-diagnostic.ps1 has no line `{line}`"
            );
        }
    }

    /// ADR-0274: a bundle for others is refused before the build on a working
    /// tree with changes, and built without a certificate rather than refused;
    /// the program is signed after the check of its paths where a certificate
    /// is named, its signature then checked in a release, and SHA256SUMS
    /// written from the copies last.
    #[test]
    fn a_diagnostic_release_is_signed_and_checked_before_its_sums() {
        let lines: Vec<&str> = BUNDLE_BUILD.lines().collect();
        let at = |text: &str| {
            lines
                .iter()
                .position(|line| line.contains(text))
                .unwrap_or_else(|| panic!("build-diagnostic.ps1 has no line `{text}`"))
        };
        // A block at the top level closes with a `}` at the start of a line.
        let inside = |line: usize, block: &str| {
            let before = lines.get(..line).expect("lines before");
            let opened = before
                .iter()
                .rposition(|each| *each == block)
                .unwrap_or_else(|| panic!("no `{block}` before line {line}"));
            assert!(
                !before.get(opened..).expect("the block").contains(&"}"),
                "`{}` is not inside `{block}`",
                lines.get(line).copied().unwrap_or_default().trim()
            );
        };
        let changed = at("& git -C $root status --porcelain");
        let built = at("& cargo build --release --locked");
        let paths = at("Assert-BuildOutput -Program $program");
        let signed = at("Set-Signature $program");
        let verified = at("Assert-Signature $program");
        let copied = at("Copy-Item -LiteralPath $file.From");
        let summed = at("'SHA256SUMS'");
        inside(changed, "if ($Release) {");
        inside(verified, "if ($Release -and $Thumbprint) {");
        assert!(changed < built, "refused after the build");
        assert!(
            !BUNDLE_BUILD.contains("nur signiert gebaut"),
            "a release still refuses without a certificate"
        );
        assert!(
            built < paths && paths < signed && signed < verified,
            "signed before its paths were checked, or checked before it was signed"
        );
        assert!(
            verified < copied && copied < summed,
            "summed before the copies"
        );
        assert!(at(". (Join-Path $PSScriptRoot 'signing.ps1')") < signed);
    }
}
