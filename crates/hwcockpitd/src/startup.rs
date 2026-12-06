// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Opening the machine, and saying what was found.
//!
//! Everything the service does once, before the loop starts: the driver, the
//! chip, the processor, the graphics; which of them may be driven and which
//! are only read; and the facts a diagnostic report is built
//! from. Cut out of `main.rs` by ADR-0070.
//!
//! Nothing here regulates and nothing here answers a client. What it produces
//! is handed to the loop and to the protocol, and from then on it is theirs.

use std::time::{Duration, Instant};

use anyhow::Result;
use hwcockpit_engine::backend::mock::MockBackend;
use hwcockpit_engine::backend::{Inventory, SensorSource};
use hwcockpit_engine::model::SensorValue;
use hwcockpit_engine::{Backends, Readings};
use tracing::{debug, error, info, warn};

use hwcockpit_engine::Sampling;

use crate::eventlog::{Event, report};
use crate::graphics::{self, Found};
use crate::ipc::Facts;
use crate::machine::{Machine, Shared};
use crate::restore::{Driver, Start, Store};
use crate::{
    battery, cpu, embedded, emergency, hardware, memory, network, notebook_fans, nvidia, slots,
    storage, usb,
};

/// The devices this machine turned out to have.
pub(crate) struct Devices {
    /// Every Super I/O chip with a map, in the order detection found them
    /// (ADR-0228); none on a machine without one.
    hardware: Vec<hardware::LpcBackend>,
    processor: Option<cpu::CpuBackend>,
    /// What each graphics class found, in the classes' order
    /// (`graphics::CLASSES`, ADR-0178); a class that found nothing is not
    /// in it.
    graphics: Vec<Box<dyn Found>>,
    /// The NVIDIA cards' coolers without their readings: what a recovery
    /// run opens beside the mainboard ([`Devices::with_coolers`]). The
    /// service's come from the NVIDIA class's [`Found::written`].
    coolers: Option<nvidia::NvidiaCoolers>,
    /// The memory modules' temperatures, one source per module that can be
    /// read (ADR-0180); none in a recovery run.
    module_temperatures: Vec<memory::ModuleSensor>,
    /// The list the USB devices' source keeps for `system.info`
    /// (ADR-0182); `None` where they are not read - a recovery run, which
    /// hands back and reads nothing it does not hand back.
    usb: Option<usb::Found>,
    /// The list the batteries' source keeps for `system.info` (ADR-0186);
    /// `None` where the machine has no battery interface - a desktop pays
    /// nothing - and in a recovery run.
    battery: Option<battery::Found>,
    /// The board's embedded controller, where the board is listed
    /// (ADR-0181); `None` everywhere else, and in a recovery run.
    embedded: Option<embedded::EmbeddedSource>,
    /// An ASUS machine's fans read through its firmware (ADR-0185); `None`
    /// on any other machine, and in a recovery run.
    notebook_fans: Option<notebook_fans::NotebookFanSource>,
    /// The outputs of the USB devices ADR-0182 writes, on the
    /// writable side: the service's share `usb`'s list and the proofs; a
    /// recovery run's are by themselves ([`Devices::with_usb_outputs`]).
    usb_outputs: Option<usb::outputs::UsbOutputs>,
    /// The processor's telemetry under the memory's prefix (ADR-0184), for
    /// the memory's source when it is made; `None` everywhere else.
    memory_telemetry: Option<crate::telemetry::Share>,
    /// The sensors programs deliver themselves (ADR-0214), read from what
    /// the pipe fills in; `None` in a recovery run, which has no pipe.
    external: Option<crate::external::ExternalSensors>,
}

impl Devices {
    /// The mainboard chip and nothing else.
    ///
    /// What a recovery run opens, with the cards' coolers beside it
    /// ([`Devices::with_coolers`]): it hands back what a service run left
    /// driven.
    pub(crate) fn only(hardware: Vec<hardware::LpcBackend>) -> Self {
        Self {
            hardware,
            processor: None,
            graphics: Vec::new(),
            coolers: None,
            module_temperatures: Vec::new(),
            usb: None,
            battery: None,
            embedded: None,
            notebook_fans: None,
            usb_outputs: None,
            memory_telemetry: None,
            external: None,
        }
    }

    /// With the source of the board's embedded controller, where the board
    /// is listed (ADR-0181): built once the configuration is known, since
    /// its switch is there.
    pub(crate) fn with_embedded(mut self, source: Option<embedded::EmbeddedSource>) -> Self {
        self.embedded = source;
        self
    }

    /// With the source of the sensors programs deliver themselves
    /// (ADR-0214): built once the configuration is known, since its layout
    /// is the approvals there.
    pub(crate) fn with_external(mut self, source: crate::external::ExternalSensors) -> Self {
        self.external = Some(source);
        self
    }

    /// With the source of the notebook's fans, on an ASUS machine (ADR-0185):
    /// built once the configuration is known, since the switch for a model
    /// not listed is there.
    pub(crate) fn with_notebook_fans(
        mut self,
        source: Option<notebook_fans::NotebookFanSource>,
    ) -> Self {
        self.notebook_fans = source;
        self
    }

    /// With the SMU's power table on the processor, where it is offered
    /// (ADR-0183): built once the configuration with its switch is
    /// known, and the firmware's memory speed its check needs. Touches no
    /// hardware. What it says is shared with `system.info`; on a machine
    /// without a processor read, nothing is said.
    pub(crate) fn with_smu(
        mut self,
        driver_usable: bool,
        modules: &[hwcockpit_ipc::MemoryModule],
        settings: &crate::settings::Settings,
    ) -> (Self, crate::smu::Shared) {
        let Some(processor) = self.processor.as_mut() else {
            return (self, crate::smu::Shared::default());
        };
        let opened = crate::smu::open(
            processor.temperature().processor(),
            driver_usable,
            modules,
            settings,
        );
        processor.with_smu(opened.shared.clone(), opened.part);
        (self, opened.shared)
    }

    /// With the processor's telemetry (ADR-0184): opened here, where the
    /// processor, its energy unit and the graphics in it are known; each
    /// share handed to the source whose prefix it reads under. On a machine
    /// without a processor read, or one the module does not load on, nothing
    /// is opened and nothing said. What `system.info` says goes into
    /// `facts.processor.telemetry`.
    pub(crate) fn with_telemetry(mut self, facts: &mut Facts) -> Self {
        let Some(processor) = self.processor.as_mut() else {
            return self;
        };
        let graphics = self
            .graphics
            .iter()
            .find_map(|found| found.processor_graphics());
        let opened = crate::telemetry::open(
            processor.temperature().processor(),
            facts.driver.usable,
            processor.package_energy_unit(),
            graphics.as_deref(),
        );
        if let Some(share) = opened.processor {
            processor.with_telemetry(share);
        }
        if let Some(mut share) = opened.graphics {
            for found in &mut self.graphics {
                match found.with_telemetry(share) {
                    Some(back) => share = back,
                    None => break,
                }
            }
        }
        self.memory_telemetry = opened.memory;
        if let Some(said) = facts.processor.as_mut() {
            said.telemetry = opened.facts;
        }
        self
    }

    /// With the processor's NPU (ADR-0215): found through Windows'
    /// graphics kernel, its load offered under the processor's prefix. On a
    /// machine without a processor read, or without such a unit, nothing is
    /// offered and nothing said. Its sensor goes into `facts.processor.npu`.
    pub(crate) fn with_npu(mut self, facts: &mut Facts) -> Self {
        let Some(processor) = self.processor.as_mut() else {
            return self;
        };
        let Some(part) = crate::npu::open(processor.temperature().processor().vendor) else {
            return self;
        };
        if let Some(said) = facts.processor.as_mut() {
            said.npu = Some(part.id().as_str().to_owned());
        }
        processor.with_npu(part);
        self
    }

    /// With the outputs of the written USB devices, by themselves - for a
    /// recovery run, which hands back what the state file names of them
    /// (ADR-0182).
    pub(crate) fn with_usb_outputs(mut self, outputs: Option<usb::outputs::UsbOutputs>) -> Self {
        self.usb_outputs = outputs;
        self
    }

    /// With the NVIDIA cards' coolers, opened by themselves
    /// ([`open_coolers_alone`]) - for a recovery run, which hands back what
    /// the state file names of them (ADR-0175).
    pub(crate) fn with_coolers(mut self, coolers: Option<nvidia::NvidiaCoolers>) -> Self {
        self.coolers = coolers;
        self
    }

    /// With what one more graphics class found, after those already given -
    /// in a test, made-up adapters, given in the classes' order
    /// (`with_graphics`, `with_nvidia` and `with_amd` in `crate::testing`).
    #[cfg(test)]
    pub(crate) fn with_found(mut self, found: Option<Box<dyn Found>>) -> Self {
        self.graphics.extend(found);
        self
    }
}

/// The devices, and what was worked out about them on the way.
pub(crate) struct Opened {
    pub(crate) devices: Devices,
    /// The emergency rule as this machine gives it, or `None` when nothing
    /// can be its source (ADR-0020). What it runs with is this or what
    /// the configuration sets (`emergency::in_force`, ADR-0142).
    pub(crate) emergency: Option<emergency::Given>,
    /// What the report and `system.info` say about all of it.
    pub(crate) facts: Facts,
}

/// Opens every device and says what was found.
///
/// The driver's state is reported first, before anything tries to use it:
/// without it the mainboard sensors are missing, and a machine that looks
/// bare should say why rather than just look bare. Touches no hardware itself
/// and needs no elevation (F-046).
pub(crate) fn open_devices(anchored: &slots::Anchored) -> Opened {
    let driver = hwcockpit_hw::driver_status();
    report_driver(&driver);

    let devices = Devices {
        hardware: open_mainboard(driver.is_usable()),
        processor: open_processor(driver.is_usable()),
        // Each graphics class at the places it keeps, in their order
        // (ADR-0178); each says itself what it found, or why nothing.
        graphics: graphics::CLASSES
            .iter()
            .filter_map(|class| class.open(driver.is_usable(), class.anchors(anchored)))
            .collect(),
        coolers: None,
        module_temperatures: Vec::new(),
        // Listed by their source when it first enumerates, on its own
        // thread: opening and reading a device is no business of the start.
        usb: Some(usb::Found::default()),
        // Read by their source on its own thread, every five seconds
        // (ADR-0186); opened only where the class lists a battery
        // interface at all.
        battery: battery::present().then(battery::Found::default),
        embedded: None,
        notebook_fans: None,
        // Made below, once the registry of proofs is open.
        usb_outputs: None,
        // Opened once the processor and the graphics are (`with_telemetry`).
        memory_telemetry: None,
        // Made once the configuration is known (`with_external`).
        external: None,
    };
    for class in graphics::CLASSES {
        class.report_at_start();
    }
    let emergency = emergency_for(devices.processor.as_ref());

    // Gathered while everything is still in scope: the backends move into
    // their sets a moment later.
    let found: Vec<&dyn Found> = devices.graphics.iter().map(AsRef::as_ref).collect();
    let chips: Vec<&hwcockpit_hw::ChipInfo> = devices
        .hardware
        .iter()
        .map(hardware::LpcBackend::chip)
        .collect();
    let facts = facts_about(
        &chips,
        &driver,
        (devices.processor.as_ref(), &found),
        emergency.as_ref(),
    );
    // One registry for the backend and the window's marks (ADR-0173).
    let mut facts = facts;
    let mut devices = devices;
    // The modules' temperatures, on the kinds the firmware's table named a
    // moment ago (ADR-0180): only DDR3, DDR4 and DDR5 touch the bus.
    let modules = memory::open_module_temperatures(
        driver.is_usable(),
        facts
            .memory_modules
            .iter()
            .filter_map(|module| module.kind.as_deref()),
    );
    facts.module_temperatures = modules.facts;
    facts.module_scan = Some(modules.scanned);
    devices.module_temperatures = modules.sources;
    facts.proven = crate::proven::Proven::open();
    keep_board(&anchored.kept, &mut facts);
    // The NVIDIA cards' coolers wait for a proof on their card's model, and
    // the proof run is the one writer before it (ADR-0177, ADR-0188).
    for found in &mut devices.graphics {
        found.remember(&facts.proven);
    }
    if let Some(found) = devices.usb.as_ref() {
        facts.usb = found.clone();
        // The written USB devices' outputs (ADR-0182): sharing the
        // list, so the window's marks follow what they offer, and the
        // registry, so a proof that passes opens them without a restart.
        devices.usb_outputs = Some(usb::outputs::UsbOutputs::open(
            found.clone(),
            facts.proven.clone(),
        ));
    }
    if let Some(found) = devices.battery.as_ref() {
        facts.batteries = found.clone();
    }
    for hardware in &mut devices.hardware {
        hardware.remember(facts.proven.clone());
    }
    // The processor's telemetry (ADR-0184): only read, no switch, opened
    // once the processor and the graphics are.
    let devices = devices.with_telemetry(&mut facts);
    // The processor's NPU (ADR-0215): only read, from Windows' graphics
    // kernel, no switch.
    let devices = devices.with_npu(&mut facts);

    Opened {
        devices,
        emergency,
        facts,
    }
}

/// Keeps the board the firmware names, where it names one, with the places -
/// an import from another board asks first (ADR-0228) - and hands the
/// places to the protocol, for that check and for an export.
fn keep_board(kept: &crate::places::KeptPlaces, facts: &mut Facts) {
    facts.places = kept.clone();
    let board = facts.board.as_ref();
    let board = hwcockpit_config::Board {
        maker: board
            .and_then(|board| board.maker.clone())
            .unwrap_or_default(),
        product: board
            .and_then(|board| board.product.clone())
            .unwrap_or_default(),
    };
    if let Err(problem) = kept.keep_board(board) {
        warn!(problem = %problem, "the board could not be kept with the places");
    }
}

/// Puts the backends together, opens the saved state and starts the threads
/// that read.
///
/// The one place the split is made: what can be written goes
/// behind the hardware lock, and what can only be read goes onto a thread of
/// its own, so that a drive spinning up delays nothing but itself (ADR-0060).
///
/// Hands back the machine, the samplers and how many sources there were in
/// all - the last only so the first line of the log can say it.
pub(crate) fn start_hardware(
    devices: Devices,
    (drives, interfaces): (&storage::Kept, &network::Kept),
    rehearsing: bool,
    cycle_ms: u32,
) -> Result<(Shared, Sampling, usize)> {
    let Hardware {
        mut writable,
        sampled,
    } = backends_with(devices, drives, interfaces, rehearsing)?;

    let state = open_state(&mut writable)?;

    let count = writable.len() + sampled.len();
    // Taken before the backends move: the samplers refuse a prefix the
    // writable side already claims, so that no identifier could be routed two
    // ways.
    let claimed: Vec<String> = writable.prefixes().into_iter().map(str::to_owned).collect();

    // From here on the hardware that can be written is reached through one
    // lock. The power manager calls on a thread of its own, and what it asks
    // for - every fan back before the machine sleeps - is the same work the
    // control loop does (`docs/02-architecture/security-model.md`, 2.2).
    let machine = Shared::new(Machine::new(writable, state));
    // Every sampler thread marked as a source's: its panic switches that
    // source off and leaves the service running (ADR-0201).
    let sampling = Sampling::start_contained(
        sampled,
        &claimed.iter().map(String::as_str).collect::<Vec<_>>(),
        Duration::from_millis(u64::from(cycle_ms)),
        &(std::sync::Arc::new(rule_source_comes_first) as hwcockpit_engine::sampling::ComesFirst),
        &(std::sync::Arc::new(crate::panic::as_a_source)
            as hwcockpit_engine::sampling::OnEachThread),
    )?;
    Ok((machine, sampling, count))
}

/// Raises the thread it is called on - the one that reads the emergency
/// rule's source - to the control loop's priority, and says whether that
/// was granted (ADR-0141).
///
/// Said once, like the loop's own line: a machine whose rule loses its
/// source under load is a machine whose log should show which of the two
/// this thread got.
fn rule_source_comes_first(backend: &str) {
    let first = hwcockpit_platform::pace::rule_source_thread_comes_first();
    info!(
        backend,
        priority = if first { "above_normal" } else { "normal" },
        "the emergency rule's source is read on a thread of its own"
    );
}

pub(crate) fn backends_with(
    devices: Devices,
    drives: &storage::Kept,
    interfaces: &network::Kept,
    rehearsing: bool,
) -> Result<Hardware> {
    let Devices {
        hardware,
        processor,
        graphics,
        coolers,
        module_temperatures,
        usb,
        battery,
        embedded,
        notebook_fans,
        usb_outputs,
        memory_telemetry,
        external,
    } = devices;
    let mut writable = Backends::new();
    let mut sampled: Vec<Box<dyn SensorSource>> = Vec::new();
    // Every chip, each under its own prefix (ADR-0228).
    let found_a_chip = !hardware.is_empty();
    for backend in hardware {
        writable.add(Box::new(backend))?;
    }
    // Nothing at all where no chip was found: the other sources below are
    // what this machine has, and that is what it gets.
    if !found_a_chip && rehearsing {
        writable.add(Box::new(MockBackend::new()))?;
    }
    // What the graphics classes write, after the mainboard's outputs and in
    // the classes' order: the NVIDIA cards' coolers (`Found::written` in
    // `crates/hwcockpitd/src/nvidia.rs`). A recovery run opens no class and
    // hands those coolers in alone; they stand where no class gave anything.
    let mut written: Vec<Box<dyn hwcockpit_engine::backend::Backend>> = graphics
        .iter()
        .filter_map(|found| found.written())
        .collect();
    if written.is_empty() {
        written.extend(
            coolers.map(|coolers| Box::new(coolers) as Box<dyn hwcockpit_engine::backend::Backend>),
        );
    }
    for backend in written {
        writable.add(backend)?;
    }
    // The outputs of the USB devices ADR-0182 writes, after the graphics'
    // outputs. Under the prefix their source reads, which says so
    // (`controls_written_apart` in `crates/hwcockpitd/src/usb.rs`).
    if let Some(outputs) = usb_outputs {
        writable.add(Box::new(outputs))?;
    }
    // Everything from here on implements `SensorSource` and not `Backend`,
    // so "read only" is a fact of the type rather than a comment - and that
    // is exactly what lets these go onto sampler threads (ADR-0060).
    if let Some(processor) = processor {
        sampled.push(Box::new(processor));
    }
    // The graphics classes' sources, in the classes' order (ADR-0178): one
    // per Intel adapter, one for all NVIDIA cards, one for all AMD cards.
    for found in graphics {
        sampled.extend(found.sampled());
    }
    // The memory needs no driver and no rights, so it is there whatever else
    // is missing (F-046, ADR-0032). Its failure to be built would be a
    // mistake in its own table, not a machine's doing - said and skipped,
    // because a machine without its memory sensors still regulates fans.
    match memory::MemoryBackend::open() {
        Ok(backend) => sampled.push(Box::new(backend.with_telemetry(memory_telemetry))),
        Err(problem) => warn!(problem = %problem, "the memory sensors are missing"),
    }
    // The modules' temperatures, each a source of its own on its own place
    // on the bus (ADR-0180). Read only: nothing here writes.
    for module in module_temperatures {
        sampled.push(Box::new(module));
    }
    // The drives likewise need no driver: their temperature answers without
    // rights, their health with the ones the service has (F-046, ADR-0033).
    // The textbook case of a read that hangs - a drive spinning up - and the
    // reason this list has threads under it at all.
    if let Some(backend) = storage::StorageBackend::open(drives.clone()) {
        sampled.push(Box::new(backend));
    } else {
        warn!("no drive answered - the drive sensors are missing");
    }
    // And the network interfaces: one documented call, no driver, no rights
    // (F-036, ADR-0035).
    if let Some(backend) = network::NetworkBackend::open(interfaces.clone()) {
        sampled.push(Box::new(backend));
    } else {
        warn!("no network interface was found - the network sensors are missing");
    }
    // The USB devices HardwareCockpit knows (ADR-0182): read and never written,
    // so a source like the drives, on a thread of its own. Their opening is
    // their source's first enumeration; one that comes later is found by
    // the same source.
    if let Some(found) = usb {
        sampled.push(Box::new(usb::UsbBackend::open(found)));
    }
    // The batteries (ADR-0186): read through Windows' own battery class on a
    // handle that cannot write, on a thread of their own like every source
    // that only reads.
    if let Some(found) = battery {
        sampled.push(Box::new(battery::BatteryBackend::open(found)));
    }
    // The board's embedded controller (ADR-0181): read only, on a thread of
    // its own, and only while its switch is on - off, it offers nothing and
    // touches nothing.
    if let Some(source) = embedded {
        sampled.push(Box::new(source));
    }
    // An ASUS notebook's fans (ADR-0185): read only, through the firmware's
    // status query on a thread of the source's own, never an output and
    // never the emergency rule's source.
    if let Some(source) = notebook_fans {
        sampled.push(Box::new(source));
    }
    // The sensors programs deliver themselves (ADR-0214): read from memory
    // the pipe fills in, never an output and never the emergency rule's
    // source.
    if let Some(source) = external {
        sampled.push(Box::new(source));
    }
    Ok(Hardware { writable, sampled })
}

/// The two halves of what a machine offers.
///
/// The split is made in one type. What can be written stays behind
/// the hardware lock, because a write has to be serialised against every other
/// write and against the hand-back. What can only be read does not, because
/// nothing it does can change what a fan is doing - and reading is what hangs.
pub(crate) struct Hardware {
    /// Backends the service may drive. Read under the lock, in the loop.
    pub(crate) writable: Backends,
    /// Sources that are only read. Each gets a thread of its own.
    pub(crate) sampled: Vec<Box<dyn SensorSource>>,
}

/// What the service can tell a client about itself, once.
pub(crate) fn facts_about(
    chips: &[&hwcockpit_hw::ChipInfo],
    driver: &hwcockpit_hw::DriverStatus,
    (processor, graphics): (Option<&cpu::CpuBackend>, &[&dyn Found]),
    emergency: Option<&emergency::Given>,
) -> Facts {
    let mut warnings = Vec::new();
    // An older package is a driver that is there and not used (ADR-0013):
    // a warning of its own, because what helps is another installation and
    // not a first one.
    // A library refused for its signature, its signer or its version is
    // there and not loaded (ADR-0234, ADR-0266): a warning of its own as
    // well, one of three by what helps (ADR-0269) - a file that is not
    // PawnIO's publisher's is put back by installing PawnIO again, a
    // certificate of the publisher this build does not know yet takes an
    // update of HardwareCockpit, and an older library the PawnIO HardwareCockpit
    // carries.
    // And one that speaks a newer interface than this build (decided on
    // 2026-11-14): there and not loaded, and
    // what helps is a newer HardwareCockpit, not another driver.
    if driver.outdated() {
        warnings.push("driver_outdated".to_owned());
    } else if let Some(refusal) = driver.refusal {
        warnings.push(
            match refusal {
                hwcockpit_hw::pawnio::Refusal::Replaced => "driver_untrusted",
                hwcockpit_hw::pawnio::Refusal::CertificateNew => "driver_certificate_new",
                hwcockpit_hw::pawnio::Refusal::LibraryOutdated => "driver_library_outdated",
            }
            .to_owned(),
        );
    } else if driver.too_new {
        warnings.push("driver_too_new".to_owned());
    } else if !driver.is_usable() {
        warnings.push("driver_unavailable".to_owned());
    }
    if chips.is_empty() {
        warnings.push("no_mainboard_chip".to_owned());
    }
    // Named as the backends name them, a further chip of a model with its
    // number (ADR-0228).
    let prefixes = hardware::prefixes_of(chips.iter().map(|chip| chip.model.as_str()));
    if emergency.is_none() {
        warnings.push("emergency_unarmed".to_owned());
    }

    Facts {
        service: env!("CARGO_PKG_VERSION").to_owned(),
        driver: hwcockpit_ipc::DriverInfo {
            usable: driver.is_usable(),
            version: driver.library_version.clone(),
            problem: driver.problem.clone(),
            installed: driver.installed_version.clone(),
            minimum: Some(hwcockpit_hw::MINIMUM_PAWNIO.to_owned()),
        },
        chips: chips
            .iter()
            .zip(prefixes)
            .map(|(chip, prefix)| hwcockpit_ipc::ChipInfo {
                model: chip.model.clone(),
                // Through the same function the backend names its sensors
                // with. It was built here a second way - the whole model
                // name, lower cased, spaces to dashes - which produced
                // `lpc/nuvoton-nct6779d` while every sensor of that chip is
                // called `lpc/nct6779d/...`. A prefix that matches nothing is
                // worse than none: whoever groups by it finds an empty chip.
                prefix,
                trust: chip.verification.code().to_owned(),
                writing: Some(chip.writing.code().to_owned()),
                // Asked for on a chip behind an EC window (ADR-0173, point
                // 1); `system.info` says `given` once somebody agreed.
                consent: (chip.access
                    == Some(hwcockpit_hw::motherboard::hwm::AccessScheme::EcSpace)
                    && chip.writable)
                    .then(|| "awaiting".to_owned()),
                writable: chip.writable,
            })
            .collect(),
        warnings,
        // Until the start says otherwise: the safeguards are started after
        // the devices are opened, and the start records one that failed
        // (ADR-0082).
        guarded: true,
        secured: true,
        readable: true,
        processor: processor.map(|backend| {
            // What the processor is, looked up once (ADR-0285): beside the
            // backend's description, since none of it is read through it.
            let mut said = backend.describe();
            said.particulars = Some(cpu::particulars());
            said
        }),
        emergency: emergency.cloned(),
        // In the order the service opened them (`graphics::CLASSES`): the
        // graphics in the processor first, then the cards on the bus, so
        // the overview draws them in an order that does not move between
        // starts.
        graphics: graphics.iter().flat_map(|found| found.describe()).collect(),
        graphics_trust: graphics.iter().flat_map(|found| found.trust()).collect(),
        cards: graphics
            .iter()
            .find_map(|found| found.models())
            .unwrap_or_default(),
        memory_modules: memory_modules(),
        // Filled in by `open_devices` once the kinds above are known.
        module_temperatures: None,
        module_scan: None,
        board: board(),
        windows: Some(windows_info(
            &hwcockpit_platform::os::read(),
            std::time::SystemTime::now(),
        )),
        // Followed from the run, once the watch is made (`power_plan::follow`).
        power_plan: crate::power_plan::Shared::default(),
        proven: crate::proven::Proven::default(),
        places: crate::places::KeptPlaces::default(),
        unassigned: graphics
            .iter()
            .flat_map(|found| found.unassigned())
            .collect(),
        external: crate::external::Deliveries::default(),
        usb: usb::Found::default(),
        batteries: battery::Found::default(),
        embedded_controller: embedded::Status::default(),
        notebook_fans: notebook_fans::Status::default(),
        smu: crate::smu::Shared::default(),
    }
}

/// The Windows the service runs on, as the protocol says it (ADR-0210), its
/// start reckoned back from `now`.
pub(crate) fn windows_info(
    os: &hwcockpit_platform::os::Os,
    now: std::time::SystemTime,
) -> hwcockpit_ipc::WindowsInfo {
    let (major, minor, build) = os.version;
    let booted = now
        .checked_sub(os.up_for)
        .and_then(|booted| booted.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|since| since.as_secs());
    info!(
        name = os.name.as_str(),
        build,
        revision = os.revision.unwrap_or_default(),
        "the Windows this runs on, read"
    );
    hwcockpit_ipc::WindowsInfo {
        name: os.name.clone(),
        display_version: os.display_version.clone(),
        version: format!("{major}.{minor}.{build}"),
        build,
        revision: os.revision,
        firmware: os.firmware.code().to_owned(),
        secure_boot: os.secure_boot,
        memory_integrity: os.memory_integrity,
        driver_blocklist: os.driver_blocklist,
        booted,
    }
}

/// The board the firmware names (ADR-0159), read once, as the
/// memory devices are. A table that cannot be read, or one that names no
/// board, leaves it absent - the system state then names the chip alone.
fn board() -> Option<hwcockpit_ipc::BoardInfo> {
    match hwcockpit_hw::memory::firmware::read_board() {
        Ok(Some(board)) => {
            info!(
                maker = board.maker.as_deref().unwrap_or(""),
                product = board.product.as_deref().unwrap_or(""),
                "the board the firmware names, read"
            );
            Some(hwcockpit_ipc::BoardInfo {
                maker: board.maker,
                product: board.product,
            })
        }
        Ok(None) => {
            info!("the firmware names no board");
            None
        }
        Err(problem) => {
            warn!(%problem, "the board the firmware names could not be read");
            None
        }
    }
}

/// The memory devices the firmware names (ADR-0154), read once: a table the
/// firmware wrote at boot, no bus and no driver. A table that cannot be read
/// is said in the log and leaves the list empty - the page then says nothing
/// about modules, as before.
pub(crate) fn memory_modules() -> Vec<hwcockpit_ipc::MemoryModule> {
    match hwcockpit_hw::memory::firmware::read() {
        Ok(found) => {
            info!(
                entries = found.len(),
                "the memory devices the firmware names, read"
            );
            found
                .into_iter()
                .map(|module| hwcockpit_ipc::MemoryModule {
                    place: module.place,
                    bank: module.bank,
                    bytes: module.bytes,
                    form: module.form.map(str::to_owned),
                    kind: module.kind.map(str::to_owned),
                    speed: module.speed,
                    configured: module.configured,
                    maker: module.maker,
                    maker_code: module.maker_code,
                    maker_from_part: module.maker_from_part,
                    part: module.part,
                })
                .collect()
        }
        Err(problem) => {
            warn!(%problem, "the memory devices the firmware names could not be read");
            Vec::new()
        }
    }
}

/// Opens the processor's temperature, the emergency rule's source (ADR-0020).
///
/// `None` - said in the log - for a processor this build cannot read, or when
/// the driver cannot be reached. With a real chip that leaves the rule
/// without a source, and then nothing is taken over.
fn open_processor(driver_usable: bool) -> Option<cpu::CpuBackend> {
    if !driver_usable {
        return None;
    }
    match cpu::CpuBackend::open() {
        Ok(Some(backend)) => {
            let temperature = backend.temperature();
            let processor = temperature.processor();
            info!(
                processor = processor.brand,
                family = format!("0x{:X}", processor.family),
                model = format!("0x{:X}", processor.model),
                sensor = backend.sensor().as_str(),
                power = backend
                    .power_sensor()
                    .map(hwcockpit_engine::model::SensorId::as_str),
                tj_max = temperature.tj_max().map(|celsius| format!("{celsius:.0}")),
                "processor temperature bound"
            );
            Some(backend)
        }
        Ok(None) => {
            let processor = hwcockpit_hw::cpu::Processor::this_one();
            warn!(
                processor = processor.brand,
                family = format!("0x{:X}", processor.family),
                model = format!("0x{:X}", processor.model),
                "this processor's temperature cannot be read"
            );
            None
        }
        Err(error) => {
            warn!(problem = %error, "the processor's temperature could not be opened");
            None
        }
    }
}

/// How long a recovery run waits for NVAPI to open and to say which model
/// each card is.
///
/// Opening asks the driver to initialise and to enumerate, which a driver in
/// a bad state may not answer; a recovery run has to end all the same
/// (ADR-0060). Longer than the hand-back's own budget, because a driver
/// starting at boot takes its time, and short enough that an installer
/// waiting for the run does not give up on it.
const OPEN_COOLERS_PATIENCE: Duration = Duration::from_secs(5);

/// The NVIDIA cards' coolers by themselves, for a recovery run
/// (`--restore-only`): no readings, no sampler, nothing offered - only the
/// hand-back of what the state file names (ADR-0175).
///
/// `None` where there is no driver or no card, said at `debug` as at the
/// service's start; or where NVAPI did not answer within
/// [`OPEN_COOLERS_PATIENCE`], said as a warning - whatever the file names of
/// a card is then refused, kept, and the run reports itself incomplete.
pub(crate) fn open_coolers_alone() -> Option<nvidia::NvidiaCoolers> {
    let cycle = Duration::from_millis(u64::from(hwcockpit_config::DEFAULT_CYCLE_MS));
    nvidia::NvidiaCoolers::alone_within(OPEN_COOLERS_PATIENCE, cycle, || {
        match hwcockpit_hw::gpu::nvapi::Nvidia::open() {
            Ok(Some(cards)) => {
                let cards: std::sync::Arc<dyn hwcockpit_hw::gpu::nvapi::Coolers> =
                    std::sync::Arc::new(cards);
                Some(cards)
            }
            Ok(None) => {
                debug!("no NVIDIA driver on this machine");
                None
            }
            Err(problem) => {
                warn!(problem = %problem, "NVAPI is there and would not answer");
                None
            }
        }
    })
}

/// Binds every mainboard chip with a map (ADR-0228), or says why none
/// could be.
///
/// Reading them needs administrator rights and briefly puts each into
/// configuration mode. A failure means "no mainboard sensors", never a reason
/// to stop (F-046).
pub(crate) fn open_mainboard(driver_usable: bool) -> Vec<hardware::LpcBackend> {
    if !driver_usable {
        return Vec::new();
    }

    match hardware::LpcBackend::open() {
        // No suitable chip is a result, not a failure - and the reason is
        // worth a second scan, because "nothing on this board" and "a chip
        // that cannot be read yet" are different answers for whoever reads
        // this.
        Ok(backends) if backends.is_empty() => {
            report_why_no_chip();
            backends
        }
        Ok(backends) => {
            for backend in &backends {
                let chip = backend.chip();
                info!(
                    model = chip.model,
                    prefix = backend.prefix(),
                    id = format!("0x{:04X}", chip.id),
                    slot = chip.slot,
                    base = chip
                        .base_address
                        .map_or_else(String::new, |base| format!("0x{base:04X}")),
                    writable = chip.writable,
                    "Super I/O bound"
                );
            }
            backends
        }
        // A failure already carries its reason; scanning again would only
        // print it a second time.
        Err(error) => {
            warn!(problem = %error, "hardware unavailable - continuing without it");
            Vec::new()
        }
    }
}

/// The emergency rule, or `None` when it has no source (ADR-0020) - said in
/// the log either way.
///
/// With a processor to read, it watches that. Without one there is no rule,
/// and then nothing is taken over at all - not even where the simulator
/// is running under `--rehearse`. It used to arm on the simulator's
/// temperature against a limit that temperature never reached: a rule that
/// could not fire, which looks like protection and is none (ADR-0044).
///
/// What is said here is the rule **by itself**: where it enters when nobody
/// has set anything, and the highest entry anybody may set (ADR-0142). What
/// it runs with is said by the loop when it arms it, every time it does.
fn emergency_for(processor: Option<&cpu::CpuBackend>) -> Option<emergency::Given> {
    let given = processor.map(|processor| {
        let given = emergency::for_processor(
            processor.sensor().clone(),
            processor.limit(),
            processor.temperature().tj_max(),
        );
        // Reckoned again wherever the throttling point moves (ADR-0151).
        match processor.followed() {
            Some(followed) => given.following(followed),
            None => given,
        }
    });
    if let Some(given) = &given {
        info!(
            sources = given
                .rule
                .sources
                .iter()
                .map(hwcockpit_engine::model::SensorId::as_str)
                .collect::<Vec<_>>()
                .join(" "),
            enter_celsius = given.rule.enter_celsius,
            exit_celsius = given.rule.exit_celsius,
            hold_s = given.rule.hold_s,
            basis = given.basis.code(),
            highest_entry_celsius = given.ceiling,
            "the emergency rule has a source - by itself it runs with these"
        );
    } else {
        warn!("the emergency rule has no source - no fan is taken over (ADR-0020)");
    }
    given
}

/// Opens the saved hardware state and settles what this run may do.
///
/// Runs before anything else touches a control. A machine whose service
/// crashed while driving a fan still has that fan in manual mode, and its
/// registers must not now be read as the original state
/// (`docs/02-architecture/security-model.md`, 2.1).
///
/// A state directory that cannot even be located stops the service. Every
/// other failure is handled inside [`Driver`], which then refuses to write -
/// but without a place for the file there is nothing to refuse from.
pub(crate) fn open_state(backends: &mut Backends) -> Result<Driver> {
    let store = Store::open().inspect_err(|error| {
        error!(problem = %error, "the saved hardware state is unreachable");
    })?;
    let (driver, start) = Driver::start(store, backends);
    info!(file = %driver.path().display(), "saved hardware state");
    report_start(&start);
    Ok(driver)
}

/// Says whether PawnIO can be used, and if not, why (F-046).
fn report_driver(driver: &hwcockpit_hw::DriverStatus) {
    if driver.is_usable() {
        info!(
            version = driver.library_version.as_deref().unwrap_or("?"),
            installed = driver.installed_version.as_deref().unwrap_or("?"),
            "PawnIO ready"
        );
        if driver.revocation_unchecked {
            // Loaded, and the one question left open said (ADR-0238): the
            // signature is PawnIO's publisher's and holds in every other
            // respect, but with revocation looked up in the cache alone,
            // Windows could not say whether its certificate was withdrawn.
            warn!(
                publisher = hwcockpit_hw::pawnio::PAWNIO_PUBLISHER.name,
                "PawnIOLib.dll loaded although Windows could not check whether its certificate was revoked - no cached revocation data, and the service goes to no network"
            );
        }
    } else if driver.outdated() {
        warn!(
            installed = driver.installed_version.as_deref().unwrap_or("?"),
            minimum = hwcockpit_hw::MINIMUM_PAWNIO,
            "PawnIO older than this build uses - continuing without mainboard sensors"
        );
    } else if driver.refusal.is_some() {
        // Refused, not missing (ADR-0234): the file is there and was not
        // loaded, because Windows did not confirm its signature, or its
        // signer's subject, issuer or key, or its version, is not what is
        // pinned (ADR-0266) - the path and the reason, which names each of
        // the four that did not match, for whoever looks.
        warn!(
            path = %driver
                .install_location
                .as_ref()
                .map(|folder| folder.join("PawnIOLib.dll").display().to_string())
                .unwrap_or_default(),
            problem = driver.problem.as_deref().unwrap_or("unknown"),
            publisher = hwcockpit_hw::pawnio::PAWNIO_PUBLISHER.name,
            "PawnIOLib.dll was not loaded - its signature does not hold, or its signer or version is not the one pinned; continuing without mainboard sensors"
        );
    } else if driver.too_new {
        // Refused, not missing: the library answered with an
        // interface of a newer major than the one this build calls - the
        // version is in the problem.
        warn!(
            problem = driver.problem.as_deref().unwrap_or("unknown"),
            installed = driver.installed_version.as_deref().unwrap_or("?"),
            spoken = hwcockpit_hw::pawnio::INTERFACE_MAJOR,
            "PawnIOLib.dll speaks a newer interface than this build and was not loaded - continuing without mainboard sensors until HardwareCockpit is updated"
        );
    } else {
        warn!(
            problem = driver.problem.as_deref().unwrap_or("unknown"),
            "PawnIO unavailable - continuing without mainboard sensors"
        );
    }
}

/// Says which privileges this process has, and which of them are on.
///
/// Says at once when this run has no elevated token, and what that costs.
///
/// Before the privileges and before anything is opened, because it conditions
/// all of it. As a service the answer is always yes - the control manager runs
/// it as LocalSystem - so this only ever speaks up for a `--console` run from
/// an ordinary window, which is the case it was written for.
///
/// Every one of the four things named below already fails loudly somewhere.
/// What none of them says is why, and on 2026-10-07 the four together were
/// read as "the whole window has gone backwards": the processor page was
/// missing, most readings were missing, the drive said nothing about its
/// health, and there was no log file to look in. The pipe is the one worth
/// spelling out, because its failure arrives last and somewhere else: the
/// first instance is created by a process that needs no access to a pipe that
/// does not exist yet, and every further one needs `FILE_CREATE_PIPE_INSTANCE`
/// on the pipe now standing. `PIPE_SDDL` in `hwcockpit-platform` grants that
/// through `GA` to SYSTEM and to Administrators, and an unelevated token holds
/// the administrators group only as deny-only - so the interactive-user entry
/// is what applies, and it does not carry the right. One client connects, and
/// the accept loop then fails with access denied.
///
/// A warning and not a refusal. The run can still be useful - a client does
/// connect, and the sensors Windows gives without rights are read - and the
/// point of this is to make the situation legible, not to move the dead end
/// one step earlier.
///
/// Takes the answer rather than asking for it, so that all three outcomes can
/// be put to it in a test. Asking inside would leave the only interesting one -
/// that an answer which failed must *not* produce the occasion - checkable
/// solely by running the tests as an ordinary user and as an administrator and
/// comparing, which is no check at all.
pub(crate) fn report_elevation(answer: Result<bool, hwcockpit_platform::PlatformError>) {
    match answer {
        Ok(true) => {}
        Ok(false) => report!(
            Event::NotElevated,
            "not started elevated - no mainboard, no processor temperature and \
             so no emergency rule, no drive health, no file in the log folder, \
             and the pipe takes one client and refuses the next"
        ),
        // Not knowing is not the same as knowing it is a normal user, and an
        // occasion that may be wrong is worse than none: this one is read as
        // "that is why nothing works", and a machine where everything works
        // must never carry it.
        Err(problem) => warn!(problem = %problem, "whether this run is elevated could not be read"),
    }
}

/// Read, not assumed: as a service the list is what the service control
/// manager left after the registration's own (ADR-0029), and a path that
/// fails for want of one is found by comparing against this line. `+` is
/// switched on, `-` held but off.
pub(crate) fn report_privileges() {
    match hwcockpit_platform::privileges() {
        Ok(privileges) => {
            let line = privileges
                .iter()
                .map(|privilege| {
                    format!(
                        "{}{}",
                        if privilege.enabled { '+' } else { '-' },
                        privilege.name
                    )
                })
                .collect::<Vec<_>>()
                .join(" ");
            info!(
                count = privileges.len(),
                privileges = line,
                "token privileges"
            );
        }
        Err(problem) => warn!(problem = %problem, "the token's privileges could not be read"),
    }
}

/// Says why there are no mainboard sensors, as precisely as possible.
///
/// The difference between "no chip on this board", "a chip that cannot be
/// placed" and "a known chip that cannot be read yet" matters to whoever reads
/// the log, so it costs a second scan to report it properly.
pub(crate) fn report_why_no_chip() {
    match hwcockpit_hw::detect() {
        Ok(detected) => {
            for chip in &detected.chips {
                warn!(
                    model = chip.model,
                    id = format!("0x{:04X}", chip.id),
                    problem = chip
                        .problem
                        .as_deref()
                        .unwrap_or("no sensor layout implemented for this chip"),
                    "Super I/O found but not usable"
                );
            }
            for raw in &detected.unrecognised {
                info!(
                    response = format!("0x{raw:04X}"),
                    probes = "Winbond/Nuvoton/Fintek, ITE",
                    "slot answered, but no known chip family"
                );
            }
            info!(
                chips = detected.chips.len(),
                unrecognised = detected.unrecognised.len(),
                "no mainboard sensors available"
            );
        }
        Err(error) => warn!(problem = %error, "detection failed"),
    }
}

/// Reads every backend once and says what the machine turned out to be.
///
/// The line a support request starts from: how many backends answered, how
/// many sensors and controls they brought, and how many of those had a
/// value at the first attempt. A backend that could not be read has its
/// sensors marked unavailable already; this says why, once, rather than
/// every cycle.
pub(crate) fn report_first_reading(
    machine: &Shared,
    sampling: &Sampling,
    inventory: &Inventory,
    backends: usize,
) {
    let mut readings = Readings::new();
    for (prefix, error) in machine.lock().read(&mut readings) {
        warn!(backend = prefix, problem = %error, "backend could not be read");
    }
    for report in sampling.collect(&mut readings, Instant::now()) {
        if let Some(error) = report.problem {
            warn!(backend = report.prefix, problem = %error, "source could not be read");
        }
    }
    info!(
        backends,
        sensors = inventory.sensors.len(),
        controls = inventory.controls.len(),
        readings = readings.len(),
        "backends ready"
    );
    report_sensors(inventory, &readings);
}

/// Says what the state file held, in the words that matter to whoever reads
/// the log after a machine came back with its fans in the wrong place.
pub(crate) fn report_start(start: &Start) {
    match start {
        Start::Fresh => info!("no hardware was left driven - starting clean"),
        Start::Adopted { controls, refused } => {
            // Not a warning for its own sake: this is the trace of a service
            // that did not stop cleanly, and the fans it left behind.
            warn!(
                controls = controls.len(),
                "an earlier run of this boot left controls driven - taking them back over"
            );
            for control in controls {
                info!(control = control.as_str(), "original state adopted");
            }
            for (control, problem) in refused {
                error!(
                    control = control.as_str(),
                    problem = problem.as_str(),
                    "saved state refused - this control cannot be handed back by this build"
                );
            }
        }
        Start::LeftStale { boot_id } => {
            info!(
                boot_id = *boot_id,
                "the saved state is from an earlier boot and stays where it is unread - this run may not write there"
            );
        }
        Start::LeftUnvouched => {
            warn!(
                "a saved state lies in a data directory that is not the service's own - it is not believed, stays where it is unread, and nothing is handed back from it"
            );
        }
        Start::SetAside { boot_id, kept } => {
            info!(
                boot_id = *boot_id,
                kept = kept.as_deref().unwrap_or("-"),
                "the saved state is from an earlier boot and was set aside unread"
            );
        }
        // A warning of its own (ADR-0239): a damaged file is a fault, even
        // where it no longer matters - but not the event of a blocked run,
        // since nothing of this boot stands behind it.
        Start::DamagedSetAside { problem, kept } => {
            warn!(
                problem = problem.as_str(),
                kept = kept.as_deref().unwrap_or("-"),
                "the saved state is damaged and was last written before this boot began - set aside, and the start goes on"
            );
        }
        Start::LeftDamaged { problem } => {
            warn!(
                problem = problem.as_str(),
                "the saved state is damaged and was last written before this boot began - it stays where it is, as this run may not write there"
            );
        }
        Start::Blocked(reason) => {
            // The one case where the service keeps running but writes nothing.
            // Driving a fan without proof that it can be handed back is the
            // failure this whole file exists to prevent.
            //
            // An event, written whatever the setting says (ADR-0223;
            // `eventlog::ALWAYS`): a file of this boot exists only because an
            // earlier run took outputs over and did not end cleanly, and
            // those may stand in manual mode until the machine restarts.
            report!(
                Event::StateUnreadable,
                problem = reason.as_str(),
                "the saved hardware state cannot be read - nothing will be written this run, and \
                 what an earlier run of this boot took over stays where it left it until the \
                 machine restarts or every fan is run at full on request"
            );
        }
    }
}

/// Writes one line per sensor, with its current value.
///
/// A missing value prints as a dash rather than as a number: everything below
/// this point in the project is built on not dressing up an absent reading.
pub(crate) fn report_sensors(inventory: &Inventory, readings: &Readings) {
    for sensor in &inventory.sensors {
        info!(
            id = sensor.id.as_str(),
            name = sensor.name,
            value = readings
                .get(&sensor.id)
                .and_then(SensorValue::as_valid)
                .map_or_else(|| "-".to_owned(), |value| format!("{value:.2}")),
            unit = sensor.kind.unit(),
            "sensor"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR-0210: the protocol's Windows, its start reckoned back from the
    /// moment it was asked.
    #[test]
    fn windows_is_described_with_when_it_started() {
        let os = hwcockpit_platform::os::Os {
            name: "Windows 11 Pro".to_owned(),
            display_version: Some("24H2".to_owned()),
            version: (10, 0, 26_100),
            revision: Some(6899),
            firmware: hwcockpit_platform::os::Firmware::Uefi,
            secure_boot: Some(true),
            memory_integrity: None,
            driver_blocklist: Some(true),
            up_for: Duration::from_secs(3600),
        };
        let now = std::time::UNIX_EPOCH + Duration::from_hours(500_000);
        let info = windows_info(&os, now);
        assert_eq!(info.version, "10.0.26100");
        assert_eq!((info.build, info.revision), (26_100, Some(6899)));
        assert_eq!(info.firmware, "uefi");
        assert_eq!(info.booted, Some(1_800_000_000 - 3600));
        assert_eq!(info.memory_integrity, None);
    }
    // The openings moved into their classes (ADR-0178); what is pinned here
    // calls them by the names they had in this file.
    use crate::amd;
    use crate::amd::opened_with as open_amd_with;
    use crate::gpu::opened_with as open_graphics_with;
    use crate::nvidia::opened_with as open_nvidia_with;
    use crate::testing::FakeAdl;
    use hwcockpit_config::LogLevel;
    use tracing_subscriber::layer::SubscriberExt as _;
    use tracing_subscriber::registry::Registry;

    /// A machine without `atiadlxx.dll` gets no AMD backend, no warning and
    /// one line, at `debug` (ADR-0118; AGENTS.md, rule 8).
    #[test]
    fn no_amd_library_registers_nothing_and_says_one_line() {
        let buffer = crate::logbuffer::Buffer::default();
        buffer.keep_from(LogLevel::Debug);
        let anchors = slots::Anchors::default();
        let opened =
            tracing::subscriber::with_default(Registry::default().with(buffer.clone()), || {
                open_amd_with(&anchors, |_| Ok(None))
            });
        assert!(opened.is_none());
        let said = buffer.tail(tracing::Level::DEBUG, 10, true);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            buffer.tail(tracing::Level::WARN, 10, true).is_empty(),
            "a machine without an AMD card is nothing to warn about"
        );

        // And without it the read-only half has no AMD source.
        let anchored = slots::Anchored::default();
        let drives = storage::Kept::following(&anchored.kept, anchored.drives.clone());
        let interfaces = network::Kept::following(&anchored.kept, anchored.networks.clone());
        let hardware = backends_with(
            Devices::only(Vec::new()).with_amd(opened),
            &drives,
            &interfaces,
            false,
        )
        .expect("the sets should be built");
        assert!(
            !hardware
                .sampled
                .iter()
                .any(|source| source.id() == "gpu/amd"),
            "no AMD source without the library"
        );
    }

    /// A library that is there and refuses is a warning, and still no
    /// backend.
    #[test]
    fn a_library_that_refuses_is_a_warning() {
        let buffer = crate::logbuffer::Buffer::default();
        buffer.keep_from(LogLevel::Debug);
        let anchors = slots::Anchors::default();
        let opened =
            tracing::subscriber::with_default(Registry::default().with(buffer.clone()), || {
                open_amd_with(&anchors, |_| {
                    Err(hwcockpit_hw::HwError::Refused {
                        what: "ADL2_Main_Control_Create",
                        status: -1,
                    })
                })
            });
        assert!(opened.is_none());
        assert_eq!(buffer.tail(tracing::Level::WARN, 10, true).len(), 1);
    }

    /// AMD cards go onto the read-only half, never behind the hardware
    /// lock: ADL is bound read only (ADR-0118).
    #[test]
    fn amd_cards_are_only_read() {
        let anchored = slots::Anchored::default();
        let drives = storage::Kept::following(&anchored.kept, anchored.drives.clone());
        let interfaces = network::Kept::following(&anchored.kept, anchored.networks.clone());
        let fake = FakeAdl::overdrive_n();
        let cards = open_amd_with(&anchored.gpu_amd, |anchors| {
            amd::AmdBackend::open_with(
                anchors,
                move || {
                    hwcockpit_hw::gpu::amd::Amd::open_with(
                        Box::new(fake),
                        hwcockpit_hw::gpu::amd::Logs::Start,
                    )
                },
                || Ok(Vec::new()),
            )
        });
        assert!(cards.is_some());
        let hardware = backends_with(
            Devices::only(Vec::new()).with_amd(cards),
            &drives,
            &interfaces,
            false,
        )
        .expect("the sets should be built");
        assert!(
            hardware.writable.is_empty(),
            "{:?}",
            hardware.writable.prefixes()
        );
        assert!(
            hardware
                .sampled
                .iter()
                .any(|source| source.id() == "gpu/amd"),
            "the AMD cards are a sampled source"
        );
        assert_eq!(
            anchored.gpu_amd.taken().len(),
            1,
            "the card's place is published"
        );
    }

    /// `system.info` lists the AMD cards after the others.
    #[test]
    fn the_amd_cards_are_described() {
        let fake = FakeAdl::overdrive_n();
        let cards = amd::AmdBackend::open_with(
            &slots::Anchors::default(),
            move || {
                hwcockpit_hw::gpu::amd::Amd::open_with(
                    Box::new(fake),
                    hwcockpit_hw::gpu::amd::Logs::Start,
                )
            },
            || Ok(Vec::new()),
        )
        .expect("opens");
        let driver = hwcockpit_hw::DriverStatus {
            install_location: None,
            installed_version: None,
            library_version: None,
            problem: Some("not installed".to_owned()),
            refusal: None,
            revocation_unchecked: false,
            too_new: false,
        };
        let found: Vec<&dyn Found> = cards.iter().map(|cards| cards as &dyn Found).collect();
        let facts = facts_about(&[], &driver, (None, &found), None);
        assert_eq!(facts.graphics.len(), 1);
        assert_eq!(facts.graphics[0].vendor, "amd");
    }

    // The graphics as the start puts them together today, pinned before the
    // graphics classes are cut along one trait (ADR-0178; ADR-0070: what
    // guards a cut has to be there beforehand). What can be opened in a test
    // is opened through `crate::testing`, so that the cut changes the
    // opening there and not what is asserted here. The Intel adapters and the
    // NVIDIA cards' readings cannot be opened without their drivers; what is
    // pinned of them is what their opening does with the answer it gets.

    /// What a start logged at `debug` and above while `act` ran.
    fn said_while<T>(act: impl FnOnce() -> T) -> (T, Vec<hwcockpit_ipc::LogEntry>) {
        let buffer = crate::logbuffer::Buffer::default();
        buffer.keep_from(LogLevel::Debug);
        let done = tracing::subscriber::with_default(Registry::default().with(buffer.clone()), act);
        (done, buffer.tail(tracing::Level::DEBUG, 50, true))
    }

    /// The read-only half and the writable half of a machine with these
    /// devices, built as the start builds them.
    fn halves(devices: Devices, rehearsing: bool) -> Hardware {
        let anchored = slots::Anchored::default();
        let drives = storage::Kept::following(&anchored.kept, anchored.drives.clone());
        let interfaces = network::Kept::following(&anchored.kept, anchored.networks.clone());
        backends_with(devices, &drives, &interfaces, rehearsing).expect("the sets should be built")
    }

    /// No NVIDIA driver: no backend, and not a word from the opening - the
    /// one line a machine without the driver gets is `report_nvapi`'s, at
    /// `debug`.
    #[test]
    fn no_nvidia_driver_registers_nothing_and_the_opening_says_nothing() {
        let anchors = slots::Anchors::default();
        let (opened, said) = said_while(|| open_nvidia_with(&anchors, |_| Ok(None)));
        assert!(opened.is_none());
        assert!(said.is_empty(), "{said:?}");
        assert!(anchors.taken().is_empty(), "no place handed out");
    }

    /// An NVIDIA driver that is there and refuses: one warning, no backend.
    #[test]
    fn an_nvidia_driver_that_refuses_is_one_warning() {
        let anchors = slots::Anchors::default();
        let (opened, said) = said_while(|| {
            open_nvidia_with(&anchors, |_| {
                Err(hwcockpit_hw::HwError::Denied(
                    "NvAPI_Initialize refused with status -1".to_owned(),
                ))
            })
        });
        assert!(opened.is_none());
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(said[0].level, "warn");
        assert_eq!(said[0].message, "NVAPI is there and would not answer");
    }

    /// Graphics in the processor that cannot be read at all: one warning and
    /// none. Without a usable driver the opening is handed no PawnIO - the
    /// power is left out, the rest read all the same (ADR-0024).
    #[test]
    fn graphics_that_cannot_be_read_are_one_warning_and_none() {
        let anchors = slots::Anchors::default();
        let (opened, said) = said_while(|| {
            open_graphics_with(false, &anchors, |library, _| {
                assert!(library.is_none(), "no PawnIO without the driver");
                Err(hwcockpit_hw::HwError::Access(
                    "D3DKMT unreachable".to_owned(),
                ))
            })
        });
        assert!(opened.is_empty());
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(said[0].level, "warn");
        assert_eq!(said[0].message, "the graphics could not be read");
    }

    /// A processor without Intel graphics in it - `IntelGraphics::find`
    /// answers an empty list - is said nowhere.
    #[test]
    fn no_intel_graphics_says_nothing() {
        let anchors = slots::Anchors::default();
        let (opened, said) =
            said_while(|| open_graphics_with(false, &anchors, |_, _| Ok(Vec::new())));
        assert!(opened.is_empty());
        assert!(said.is_empty(), "{said:?}");
    }

    /// ADR-0269: whatever kind a refusal is, the log says it
    /// in the one line it said before the kinds, with the reason that names
    /// each part that did not match.
    #[test]
    fn a_refused_library_is_logged_with_each_part_whatever_its_kind() {
        use hwcockpit_hw::pawnio::Refusal;

        let problem = "PawnIOLib at C:\\Program Files\\PawnIO\\PawnIOLib.dll was refused: \
                       it is not PawnIO's library as pinned - issuer \"CN=Another CA\", not \"CN=Pinned CA\"; \
                       key \"00\", not \"01\"; version 2.1.0.0, older than 2.2.0.0";
        for refusal in [
            Refusal::Replaced,
            Refusal::CertificateNew,
            Refusal::LibraryOutdated,
        ] {
            let driver = hwcockpit_hw::DriverStatus {
                install_location: Some(std::path::PathBuf::from(r"C:\Program Files\PawnIO")),
                installed_version: Some(hwcockpit_hw::MINIMUM_PAWNIO.to_owned()),
                library_version: None,
                problem: Some(problem.to_owned()),
                refusal: Some(refusal),
                revocation_unchecked: false,
                too_new: false,
            };
            let ((), said) = said_while(|| report_driver(&driver));
            assert_eq!(said.len(), 1, "{refusal:?}: {said:?}");
            assert_eq!(said[0].level, "warn");
            assert_eq!(
                said[0].message,
                "PawnIOLib.dll was not loaded - its signature does not hold, or its signer or version is not the one pinned; continuing without mainboard sensors"
            );
            for part in [
                "issuer \\\"CN=Another CA\\\"",
                "key \\\"00\\\"",
                "version 2.1.0.0",
            ] {
                assert!(
                    said[0].fields.contains(part),
                    "{refusal:?}: {part} in {}",
                    said[0].fields
                );
            }
        }
    }

    /// No AMD library: the one line is at `debug`, and it says what it says.
    #[test]
    fn no_amd_library_is_one_line_at_debug() {
        let anchors = slots::Anchors::default();
        let (_, said) = said_while(|| open_amd_with(&anchors, |_| Ok(None)));
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(said[0].level, "debug");
        assert_eq!(
            said[0].message,
            "no AMD graphics on this machine (no atiadlxx.dll, or no AMD adapter in it)"
        );
        assert!(anchors.taken().is_empty(), "no place handed out");
    }

    /// Where each graphics class goes: the NVIDIA cards' coolers on the
    /// writable side, after the mainboard's outputs (since 2026-10-19,
    /// ADR-0175); the AMD cards on the read-only side, before the
    /// memory, the drives and the network.
    ///
    /// The coolers here come the way a recovery run hands them in
    /// (`Devices::with_coolers`); a service run takes them from the NVIDIA
    /// backend (`NvidiaBackend::coolers`), which cannot be opened without
    /// the driver. Both reach the same line of `backends_with`.
    #[test]
    fn the_nvidia_coolers_are_written_and_the_amd_cards_read() {
        let anchors = slots::Anchors::default();
        let hardware = halves(
            crate::testing::graphics_devices(
                Some(crate::testing::nvidia_coolers(vec![
                    crate::testing::FakeCard::new(),
                ])),
                crate::testing::amd_cards(&FakeAdl::overdrive_n(), &anchors),
            ),
            true,
        );

        assert_eq!(
            hardware.writable.prefixes(),
            vec!["mock/board", "gpu/nvidia"],
            "the mainboard (here the simulator) first, then the coolers"
        );
        let read: Vec<&str> = hardware.sampled.iter().map(|source| source.id()).collect();
        let graphics: Vec<&str> = read
            .iter()
            .copied()
            .filter(|id| id.starts_with("gpu/"))
            .collect();
        assert_eq!(graphics, vec!["gpu/amd"], "{read:?}");
        let amd = read.iter().position(|id| *id == "gpu/amd");
        let memory = read.iter().position(|id| id.starts_with("memory"));
        assert!(
            amd < memory,
            "the graphics come before the memory: {read:?}"
        );
    }

    /// Without any graphics the halves name none, and the writable side of a
    /// service run without a chip stays empty: a cooler is never added for
    /// a card that is not there.
    #[test]
    fn no_graphics_is_no_graphics_prefix_on_either_side() {
        let hardware = halves(crate::testing::graphics_devices(None, None), false);
        assert!(
            hardware.writable.is_empty(),
            "{:?}",
            hardware.writable.prefixes()
        );
        assert!(
            !hardware
                .sampled
                .iter()
                .any(|source| source.id().starts_with("gpu/")),
            "{:?}",
            hardware
                .sampled
                .iter()
                .map(|source| source.id().to_owned())
                .collect::<Vec<_>>()
        );
    }

    /// The layout the window draws and the history keeps its columns in
    /// (`control::merged`): what is written first, then what is only read,
    /// each in the order the start gave it - the NVIDIA cards' coolers after
    /// the simulator's outputs, the AMD card's cooler after them, and the AMD
    /// card's sensors in this order.
    #[test]
    fn the_layout_puts_the_written_side_first_and_the_graphics_in_their_order() {
        let anchors = slots::Anchors::default();
        let Hardware {
            mut writable,
            sampled,
        } = halves(
            crate::testing::graphics_devices(
                Some(crate::testing::nvidia_coolers(vec![
                    crate::testing::FakeCard::new(),
                ])),
                crate::testing::amd_cards(&FakeAdl::overdrive_n(), &anchors),
            ),
            true,
        );
        let claimed: Vec<String> = writable.prefixes().into_iter().map(str::to_owned).collect();
        // The graphics alone go onto threads: the memory, the drives and the
        // network of the machine running the test are not what is pinned.
        let graphics: Vec<Box<dyn SensorSource>> = sampled
            .into_iter()
            .filter(|source| source.id().starts_with("gpu/"))
            .collect();
        let sampling = Sampling::start(
            graphics,
            &claimed.iter().map(String::as_str).collect::<Vec<_>>(),
            Duration::from_millis(5),
        )
        .expect("no prefix collides");
        let (offered, problems) = writable.enumerate();
        assert!(problems.is_empty(), "{problems:?}");

        let layout = crate::control::merged(&offered, &sampling);
        sampling.stop();

        let controls: Vec<&str> = layout.controls.iter().map(|c| c.id.as_str()).collect();
        let first_nvidia = controls
            .iter()
            .position(|id| id.starts_with("gpu/"))
            .expect("a graphics control");
        assert!(
            controls[..first_nvidia]
                .iter()
                .all(|id| id.starts_with("mock/board/")),
            "{controls:?}"
        );
        assert_eq!(
            controls[first_nvidia..],
            ["gpu/nvidia/0/cooler/0", "gpu/amd/0/cooler/0"],
            "{controls:?}"
        );
        let writable_flags: Vec<bool> = layout
            .controls
            .iter()
            .filter(|c| c.id.as_str().starts_with("gpu/"))
            .map(|c| c.writable)
            .collect();
        assert_eq!(writable_flags, vec![false, false], "both offered shut");

        let sensors: Vec<&str> = layout
            .sensors
            .iter()
            .map(|s| s.id.as_str())
            .filter(|id| id.starts_with("gpu/"))
            .collect();
        assert_eq!(sensors, AMD_SENSORS, "{sensors:?}");
        let first_gpu = layout
            .sensors
            .iter()
            .position(|s| s.id.as_str().starts_with("gpu/"))
            .expect("a graphics sensor");
        assert!(
            layout.sensors[..first_gpu]
                .iter()
                .all(|s| s.id.as_str().starts_with("mock/board/")),
            "the simulator's sensors come first"
        );
    }

    /// Every graphics class at once: two Intel adapters, one NVIDIA card,
    /// one AMD card.
    fn every_class() -> crate::testing::Graphics {
        crate::testing::Graphics {
            intel: crate::testing::intel_graphics(
                vec![
                    crate::testing::FakeIntel::arc().at(1),
                    crate::testing::FakeIntel::arc().at(2),
                ],
                &slots::Anchors::default(),
            ),
            nvidia: crate::testing::nvidia_cards(
                vec![crate::testing::FakeCard::new()],
                vec![crate::testing::nvidia_instance(8)],
                Vec::new(),
                &slots::Anchors::default(),
            ),
            amd: crate::testing::amd_cards(&FakeAdl::overdrive_n(), &slots::Anchors::default()),
        }
    }

    /// `system.info` lists the graphics in the processor first, then the
    /// NVIDIA cards, then the AMD cards - the order the start opened them in.
    #[test]
    fn the_graphics_are_described_intel_then_nvidia_then_amd() {
        let facts = every_class().facts();
        let listed: Vec<(&str, &str)> = facts
            .graphics
            .iter()
            .map(|adapter| (adapter.vendor.as_str(), adapter.prefix.as_str()))
            .collect();
        assert_eq!(
            listed,
            [
                ("intel", "gpu/intel/0"),
                ("intel", "gpu/intel/1"),
                ("nvidia", "gpu/nvidia/0"),
                ("amd", "gpu/amd/0"),
            ]
        );
    }

    /// Every class where the start puts it, end to end: on the writable side
    /// the NVIDIA coolers - taken from the readings' backend - after the
    /// mainboard's outputs; on the read-only side one source per Intel
    /// adapter, then one for every NVIDIA card, then one for every AMD card.
    /// The samplers take the NVIDIA prefix beside the coolers' claim, and the
    /// layout follows that order.
    #[test]
    fn every_graphics_class_lands_on_its_side_in_its_order() {
        let Hardware {
            mut writable,
            sampled,
        } = halves(every_class().devices(), true);

        assert_eq!(writable.prefixes(), vec!["mock/board", "gpu/nvidia"]);
        let read: Vec<&str> = sampled
            .iter()
            .map(|source| source.id())
            .filter(|id| id.starts_with("gpu/"))
            .collect();
        assert_eq!(
            read,
            ["gpu/intel/0", "gpu/intel/1", "gpu/nvidia", "gpu/amd"]
        );

        let claimed: Vec<String> = writable.prefixes().into_iter().map(str::to_owned).collect();
        let graphics: Vec<Box<dyn SensorSource>> = sampled
            .into_iter()
            .filter(|source| source.id().starts_with("gpu/"))
            .collect();
        let sampling = Sampling::start(
            graphics,
            &claimed.iter().map(String::as_str).collect::<Vec<_>>(),
            Duration::from_millis(5),
        )
        .expect("the NVIDIA readings share their prefix with the coolers");
        let (offered, problems) = writable.enumerate();
        assert!(problems.is_empty(), "{problems:?}");
        let layout = crate::control::merged(&offered, &sampling);
        sampling.stop();

        let controls: Vec<&str> = layout
            .controls
            .iter()
            .map(|c| c.id.as_str())
            .filter(|id| id.starts_with("gpu/"))
            .collect();
        assert_eq!(controls, ["gpu/nvidia/0/cooler/0", "gpu/amd/0/cooler/0"]);

        // The adapters the sensors belong to, in the order they come.
        let mut adapters: Vec<String> = Vec::new();
        for sensor in &layout.sensors {
            let id = sensor.id.as_str();
            if !id.starts_with("gpu/") {
                continue;
            }
            let adapter = id.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
            if adapters.last() != Some(&adapter) {
                adapters.push(adapter);
            }
        }
        assert_eq!(
            adapters,
            ["gpu/intel/0", "gpu/intel/1", "gpu/nvidia/0", "gpu/amd/0"],
            "each adapter's sensors together, in this order"
        );
    }

    /// The made-up AMD card's sensors, in the order it offers them.
    const AMD_SENSORS: [&str; 11] = [
        "gpu/amd/0/temp/edge",
        "gpu/amd/0/temp/hotspot",
        "gpu/amd/0/clock/core",
        "gpu/amd/0/clock/memory",
        "gpu/amd/0/fan/0",
        "gpu/amd/0/pwm/0",
        "gpu/amd/0/volt/core",
        "gpu/amd/0/load/core",
        "gpu/amd/0/power/total",
        "gpu/amd/0/data/dedicated-used",
        "gpu/amd/0/data/dedicated-total",
    ];
}
