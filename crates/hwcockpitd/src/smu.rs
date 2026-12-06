// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The power table of an AMD processor's system management unit, as
//! readings beside the processor's (ADR-0183).
//!
//! On a processor whose code name one of the four known table layouts is for
//! (`hwcockpit_hw::cpu::smu::CodeName::of`), and there only while the setting
//! `general.smu_table` is on: TDC and EDC (`cpu/0/current/tdc`, `edc`), the
//! fabric, uncore and memory clocks (`cpu/0/clock/fabric`, `uncore`,
//! `memory`) and the SoC's temperature (`cpu/0/temp/soc`), each where the
//! table's layout has it. Switched off, the module is not loaded and nothing
//! is sent.
//!
//! # Where it is read
//!
//! The sensors are the processor's, under its prefix `cpu/0`, so they are
//! offered by the processor's source (`cpu.rs`) and read by the part of it
//! that sweeps the cores, on that part's thread (ADR-0140): never on the
//! thread of the emergency rule's source, which an SMU command must not
//! hold up, and never the rule's source itself (ADR-0020). The part is
//! [`Part`]; what the source offers and what `system.info` says are in
//! [`Shared`], which the part fills.
//!
//! # The switch
//!
//! Read from the configuration in force before every pass of the part:
//! switched on, the next pass loads the module, confirms the code name and
//! resolves the table; a version none of the layouts is for ends it there
//! (`unknown_version`). Otherwise the first table read is held to the check
//! of ADR-0183 - its memory clock half the speed the firmware names for the
//! modules (ADR-0154) - and only a table that passes is offered: the
//! processor's source enumerates again and carries its sensors from then on.
//! One that fails is `implausible` and nothing more is sent. Switched off,
//! the module is dropped, the sensors leave the inventory, and a curve on
//! one of them falls to its output's failure behaviour (ADR-0025). Changing
//! it takes the right to manage (`ONLY_MANAGE_MAY` in
//! `crates/hwcockpitd/src/ipc/handlers/config.rs`).
//!
//! A reading that fails - the lock aside - leaves its values missing and has
//! the table resolved again before the next, so that no table is read from
//! an address taken on trust; five in a row stop the reading for the run
//! (`stopped`, `no_table`), until the switch is turned off and on again.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use hwcockpit_engine::backend::{Readings, SensorDescriptor};
use hwcockpit_engine::model::{SensorId, SensorKind, SensorValue};
use hwcockpit_hw::cpu::Processor;
use hwcockpit_hw::cpu::smu::{self, CodeName, Layout, Quantity, SmuError, Table, Unit};
use hwcockpit_ipc::{MemoryModule, SmuTable};
use tracing::{info, warn};

use crate::settings::Settings;

/// The prefix of the processor's sensors, which these are among.
const PREFIX: &str = "cpu/0";

/// How many failed readings in a row stop the reading for the run.
const FAILURES_TO_STOP: u32 = 5;

/// The identifier of a quantity: `cpu/0/current/tdc`.
pub(crate) fn sensor_id(quantity: Quantity) -> Option<SensorId> {
    SensorId::new(format!("{PREFIX}/{}", quantity.slug())).ok()
}

/// The kind the engine knows for a quantity's unit.
fn kind_of(quantity: Quantity) -> SensorKind {
    match quantity.unit() {
        Unit::Current => SensorKind::Current,
        Unit::Clock => SensorKind::Clock,
        Unit::Temperature => SensorKind::Temperature,
    }
}

/// What the part found, shared with the processor's source and the
/// protocol: what `system.info` says, and which quantities are offered.
#[derive(Debug, Clone, Default)]
pub(crate) struct Shared {
    said: Arc<RwLock<Option<SmuTable>>>,
    offered: Arc<RwLock<Vec<Quantity>>>,
    /// Counts the changes of what is said, for `system.changed`.
    changes: Arc<AtomicU64>,
    /// Counts the changes of what is offered, for the source's inventory.
    offers: Arc<AtomicU64>,
}

impl Shared {
    /// As `system.info` says it; `None` on a processor that is not AMD's.
    pub(crate) fn get(&self) -> Option<SmuTable> {
        self.said
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// How many times what is said changed since the start.
    pub(crate) fn changes(&self) -> u64 {
        self.changes.load(Ordering::Acquire)
    }

    /// How many times what is offered changed since the start.
    pub(crate) fn offers(&self) -> u64 {
        self.offers.load(Ordering::Acquire)
    }

    /// The quantities offered now, in the order they are offered.
    pub(crate) fn offered(&self) -> Vec<Quantity> {
        self.offered
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The sensors offered now, as the processor's source describes them.
    pub(crate) fn descriptors(&self) -> Vec<SensorDescriptor> {
        self.offered()
            .into_iter()
            .filter_map(|quantity| {
                sensor_id(quantity).map(|id| SensorDescriptor {
                    wiring: None,
                    id,
                    kind: kind_of(quantity),
                    name: quantity.name().to_owned(),
                })
            })
            .collect()
    }

    fn say(&self, said: SmuTable) {
        let mut kept = self.said.write().unwrap_or_else(PoisonError::into_inner);
        if kept.as_ref() != Some(&said) {
            *kept = Some(said);
            self.changes.fetch_add(1, Ordering::AcqRel);
        }
    }

    fn offer(&self, quantities: Vec<Quantity>) {
        let mut kept = self.offered.write().unwrap_or_else(PoisonError::into_inner);
        if *kept != quantities {
            *kept = quantities;
            self.offers.fetch_add(1, Ordering::AcqRel);
        }
    }
}

/// What is said of the table, built up by its parts.
#[derive(Debug, Clone)]
struct Said {
    offered: bool,
    code_name: Option<CodeName>,
    version: Option<u32>,
}

impl Said {
    fn state(&self, state: &str, reason: Option<&str>) -> SmuTable {
        SmuTable {
            offered: self.offered,
            state: state.to_owned(),
            code_name: self.code_name.map(|name| name.slug().to_owned()),
            version: self.version,
            reason: reason.map(str::to_owned),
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

    /// `reading`, with the sensor of each quantity offered.
    fn reading(&self, offered: &[Quantity]) -> SmuTable {
        let mut said = self.state("reading", None);
        for quantity in offered {
            let id = sensor_id(*quantity).map(|id| id.as_str().to_owned());
            match quantity {
                Quantity::Tdc => said.tdc = id,
                Quantity::Edc => said.edc = id,
                Quantity::FabricClock => said.fabric_clock = id,
                Quantity::UncoreClock => said.uncore_clock = id,
                Quantity::MemoryClock => said.memory_clock = id,
                Quantity::SocTemperature => said.soc_temperature = id,
            }
        }
        said
    }
}

/// The table as the part reads it: [`Table`], or a constructed one in a
/// test.
pub(crate) trait Reader: Send {
    /// The version the opening's resolve gave.
    fn version(&self) -> u32;
    /// The layout of that version, where one is known.
    fn layout(&self) -> Option<&'static Layout>;
    /// One reading: the table copied, read and decoded.
    fn read(&mut self) -> Result<Vec<(Quantity, Option<f32>)>, SmuError>;
    /// The table resolved again, at the opening's version.
    fn resolve(&mut self) -> Result<(), SmuError>;
}

impl Reader for Table {
    fn version(&self) -> u32 {
        Table::version(self)
    }

    fn layout(&self) -> Option<&'static Layout> {
        Table::layout(self)
    }

    fn read(&mut self) -> Result<Vec<(Quantity, Option<f32>)>, SmuError> {
        Table::read(self, smu::READING_PATIENCE)
    }

    fn resolve(&mut self) -> Result<(), SmuError> {
        Table::resolve(self, smu::READING_PATIENCE)
    }
}

/// Opens the table: loads the module, confirms the code name, resolves.
pub(crate) type Opener = Box<dyn FnMut(CodeName) -> Result<Box<dyn Reader>, SmuError> + Send>;

/// The switch, as the configuration in force says it.
pub(crate) type Switch = Box<dyn FnMut() -> bool + Send>;

/// What the start found: what is shared, and the part where the switch is
/// offered.
pub(crate) struct Opened {
    pub(crate) shared: Shared,
    pub(crate) part: Option<Part>,
}

/// The one speed the firmware names for the modules that are fitted, in
/// MT/s (ADR-0154): `None` where it names none, or more than one.
pub(crate) fn configured_speed(modules: &[MemoryModule]) -> Option<u32> {
    let mut speeds: Vec<u32> = modules
        .iter()
        .filter(|module| module.bytes.is_some_and(|bytes| bytes > 0))
        .filter_map(|module| module.configured)
        .collect();
    speeds.sort_unstable();
    speeds.dedup();
    match speeds.as_slice() {
        [one] => Some(*one),
        _ => None,
    }
}

/// Looks the processor up (ADR-0183). Touches no hardware: on a processor
/// the switch is offered for, the part is built and loads the module only
/// once the switch is on; on an AMD processor no layout is for, there is no
/// part; on any other, nothing is said at all.
pub(crate) fn open(
    processor: &Processor,
    driver_usable: bool,
    modules: &[MemoryModule],
    settings: &Settings,
) -> Opened {
    let shared = Shared::default();
    if processor.vendor != hwcockpit_hw::cpu::Vendor::Amd {
        return Opened { shared, part: None };
    }
    let Some(code_name) = CodeName::of(processor) else {
        info!(
            family = format!("0x{:X}", processor.family),
            model = format!("0x{:X}", processor.model),
            "no SMU table layout is known for this processor - the SMU is never asked (ADR-0183)"
        );
        shared.say(
            Said {
                offered: false,
                code_name: None,
                version: None,
            }
            .state("unlisted", None),
        );
        return Opened { shared, part: None };
    };
    let said = Said {
        offered: driver_usable,
        code_name: Some(code_name),
        version: None,
    };
    if !driver_usable {
        shared.say(said.state("no_driver", None));
        return Opened { shared, part: None };
    }
    info!(
        code_name = code_name.slug(),
        on = settings.current().general.smu_table,
        "the SMU's table can be read on this processor; read only while switched on (ADR-0183)"
    );
    let open: Opener = Box::new(|code_name: CodeName| {
        let library = hwcockpit_hw::pawnio::Library::shared().map_err(SmuError::NoDriver)?;
        smu::open(library, code_name, smu::READING_PATIENCE)
            .map(|table| Box::new(table) as Box<dyn Reader>)
    });
    let part = Part::new(
        (code_name, configured_speed(modules)),
        following(settings.clone()),
        open,
        shared.clone(),
    );
    Opened {
        shared,
        part: Some(part),
    }
}

/// The switch of the configuration in force, looked at again only when its
/// revision moved.
fn following(settings: Settings) -> Switch {
    let mut seen: Option<(u64, bool)> = None;
    Box::new(move || {
        let revision = settings.revision();
        match seen {
            Some((at, on)) if at == revision => on,
            _ => {
                let on = settings.current().general.smu_table;
                seen = Some((revision, on));
                on
            }
        }
    })
}

/// Where the part stands, pass to pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Switched off at the last pass, or not asked yet.
    Off,
    /// Switched on, and the table not open: opened at the next pass.
    Opening,
    /// Open, and its first table not checked yet: nothing offered.
    Checking,
    /// Checked, offered and read.
    Reading,
    /// Nothing more is sent in this run until the switch is turned off and
    /// on again: an unknown version, a failed check, a stop.
    Finished,
}

/// The reading of the table, on the thread of the processor's cores.
pub(crate) struct Part {
    code_name: CodeName,
    /// The one speed the firmware names for the modules, in MT/s.
    memory_mts: Option<u32>,
    switch: Switch,
    open: Opener,
    /// The table, while it is open: in [`Phase::Checking`] and
    /// [`Phase::Reading`].
    reader: Option<Box<dyn Reader>>,
    shared: Shared,
    said: Said,
    phase: Phase,
    /// Failed readings in a row.
    failures: u32,
    /// Whether the table is resolved again before the next reading.
    resolve_next: bool,
}

impl Part {
    pub(crate) fn new(
        (code_name, memory_mts): (CodeName, Option<u32>),
        switch: Switch,
        open: Opener,
        shared: Shared,
    ) -> Self {
        let said = Said {
            offered: true,
            code_name: Some(code_name),
            version: None,
        };
        shared.say(said.state("off", None));
        Self {
            code_name,
            memory_mts,
            switch,
            open,
            reader: None,
            shared,
            said,
            phase: Phase::Off,
            failures: 0,
            resolve_next: false,
        }
    }

    /// Every sensor the part can write, whether offered now or not: the
    /// sampler settles them once, when the part is taken (ADR-0140).
    pub(crate) fn sensors() -> Vec<SensorId> {
        Quantity::ALL.into_iter().filter_map(sensor_id).collect()
    }

    /// Ends the reading for this run, with what is said.
    fn finish(&mut self, said: SmuTable) {
        self.reader = None;
        self.phase = Phase::Finished;
        self.shared.offer(Vec::new());
        self.shared.say(said);
    }

    /// One pass: follows the switch, opens or checks the table, writes the
    /// values into `out`. A value not written is marked missing by whoever
    /// publishes the pass.
    pub(crate) fn pass(&mut self, out: &mut Readings) {
        if !(self.switch)() {
            if self.phase != Phase::Off {
                info!("the SMU's table is switched off - no longer read (ADR-0183)");
            }
            self.phase = Phase::Off;
            self.reader = None;
            self.failures = 0;
            self.resolve_next = false;
            self.shared.offer(Vec::new());
            self.shared.say(self.said.state("off", None));
            return;
        }
        match self.phase {
            Phase::Finished => return,
            Phase::Off | Phase::Opening => {
                self.phase = Phase::Opening;
                if !self.opened() {
                    return;
                }
            }
            Phase::Checking | Phase::Reading => {}
        }
        if self.resolve_next && !self.resolved() {
            return;
        }
        let Some(reader) = self.reader.as_mut() else {
            return;
        };
        match reader.read() {
            Ok(values) => {
                self.failures = 0;
                if self.phase == Phase::Checking && !self.check(&values) {
                    return;
                }
                for (quantity, value) in values {
                    if let Some(id) = sensor_id(quantity) {
                        let value = value.map_or_else(SensorValue::unavailable, |value| {
                            SensorValue::valid(f64::from(value))
                        });
                        out.set(id, value);
                    }
                }
            }
            // Somebody else holds the lock: this reading is missing, and
            // nothing was sent.
            Err(SmuError::Lock(_)) => {}
            Err(error) => self.failed(&error),
        }
    }

    /// Opens the table; whether there is one to read now.
    fn opened(&mut self) -> bool {
        let reader = match (self.open)(self.code_name) {
            Ok(reader) => reader,
            // Somebody else holds the lock: tried again next pass.
            Err(SmuError::Lock(error)) => {
                info!(problem = %error, "the SMU's table could not be opened yet");
                return false;
            }
            Err(SmuError::NoDriver(error)) => {
                warn!(problem = %error, "the SMU's table is switched on and cannot be read");
                self.finish(self.said.state("no_driver", None));
                return false;
            }
            Err(error @ SmuError::CodeNameDiffers { .. }) => {
                warn!(problem = %error, "the SMU's module took the processor for another one - nothing more is sent");
                self.finish(self.said.state("stopped", Some("code_name")));
                return false;
            }
            Err(error) => {
                warn!(problem = %error, "the SMU's table could not be resolved - nothing more is sent");
                self.finish(self.said.state("stopped", Some("no_table")));
                return false;
            }
        };
        let version = reader.version();
        self.said.version = Some(version);
        let Some(layout) = reader.layout() else {
            warn!(
                code_name = self.code_name.slug(),
                version = format!("{version:#010x}"),
                "the SMU's table has a version no known layout is for - nothing more is sent (ADR-0183)"
            );
            self.finish(self.said.state("unknown_version", None));
            return false;
        };
        info!(
            code_name = self.code_name.slug(),
            version = format!("{version:#010x}"),
            words = layout.words.len(),
            "the SMU's table is switched on and resolved - checked before it is offered (ADR-0183)"
        );
        self.reader = Some(reader);
        self.phase = Phase::Checking;
        self.failures = 0;
        self.resolve_next = false;
        true
    }

    /// Resolves the table again; whether it can be read now.
    fn resolved(&mut self) -> bool {
        let Some(reader) = self.reader.as_mut() else {
            return false;
        };
        match reader.resolve() {
            Ok(()) => {
                self.resolve_next = false;
                true
            }
            Err(SmuError::Lock(_)) => false,
            Err(error @ SmuError::VersionMoved { .. }) => {
                warn!(problem = %error, "the SMU's table changed its version - nothing more is sent");
                self.finish(self.said.state("stopped", Some("version_moved")));
                false
            }
            Err(error) => {
                self.failed(&error);
                false
            }
        }
    }

    /// A reading or a resolve that failed: resolved again before the next,
    /// and after five in a row, no more.
    fn failed(&mut self, error: &SmuError) {
        self.failures += 1;
        self.resolve_next = true;
        if self.failures == 1 {
            warn!(problem = %error, "the SMU's table could not be read");
        }
        if self.failures >= FAILURES_TO_STOP {
            warn!(
                failures = self.failures,
                "the SMU's table failed again and again - not read any more in this run (ADR-0183)"
            );
            self.finish(self.said.state("stopped", Some("no_table")));
        }
    }

    /// Holds the first table to the firmware's memory speed (ADR-0183,
    /// ADR-0154); offers its quantities where it passes. Whether it passed.
    fn check(&mut self, values: &[(Quantity, Option<f32>)]) -> bool {
        let found = values
            .iter()
            .find(|(quantity, _)| *quantity == Quantity::MemoryClock)
            .and_then(|(_, value)| *value);
        let Some(mts) = self.memory_mts else {
            warn!(
                "the firmware names no single memory speed - the SMU's table cannot be checked and is not offered"
            );
            self.finish(self.said.state("implausible", Some("memory_speed_unknown")));
            return false;
        };
        if !smu::memory_clock_matches(found, mts) {
            let expected = smu::expected_memory_clock(mts);
            warn!(
                found_mhz = found,
                expected_mhz = expected,
                "the SMU's table shows another memory clock than the firmware's speed - its layout is not the template's, nothing is offered"
            );
            let mut said = self.said.state("implausible", Some("memory_clock"));
            said.found_mhz = found;
            said.expected_mhz = Some(expected);
            self.finish(said);
            return false;
        }
        let offered: Vec<Quantity> = values.iter().map(|(quantity, _)| *quantity).collect();
        info!(
            offered = ?offered.iter().map(|quantity| quantity.slug()).collect::<Vec<_>>(),
            "the SMU's table passed the check of its memory clock - read from now on"
        );
        self.phase = Phase::Reading;
        self.shared.say(self.said.reading(&offered));
        self.shared.offer(offered);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Mutex;
    use std::sync::atomic::AtomicBool;

    /// One answer of the constructed table to a reading.
    type Answer = Result<Vec<(Quantity, Option<f32>)>, SmuError>;

    /// What the constructed table is asked, and what it answers.
    #[derive(Default)]
    struct Script {
        opened: u32,
        reads: u32,
        resolves: u32,
        version: u32,
        answers: Vec<Answer>,
        open_error: Option<SmuError>,
        moved: bool,
    }

    struct Scripted(Arc<Mutex<Script>>);

    impl Reader for Scripted {
        fn version(&self) -> u32 {
            self.0.lock().expect("not poisoned").version
        }

        fn layout(&self) -> Option<&'static Layout> {
            smu::layout(CodeName::Matisse, self.version())
        }

        fn read(&mut self) -> Answer {
            let mut script = self.0.lock().expect("not poisoned");
            script.reads += 1;
            if script.answers.is_empty() {
                return Err(SmuError::Empty);
            }
            script.answers.remove(0)
        }

        fn resolve(&mut self) -> Result<(), SmuError> {
            let mut script = self.0.lock().expect("not poisoned");
            script.resolves += 1;
            if script.moved {
                return Err(SmuError::VersionMoved {
                    before: script.version,
                    after: 0x0024_0803,
                });
            }
            Ok(())
        }
    }

    /// A Ryzen 5 3600's table: DDR4-3200, so a memory clock of 1600 MHz.
    fn matisse(memory: f32) -> Vec<(Quantity, Option<f32>)> {
        vec![
            (Quantity::Tdc, Some(21.5)),
            (Quantity::Edc, Some(48.25)),
            (Quantity::FabricClock, Some(1600.0)),
            (Quantity::UncoreClock, Some(1600.0)),
            (Quantity::MemoryClock, Some(memory)),
            (Quantity::SocTemperature, Some(41.75)),
        ]
    }

    fn part(
        on: &Arc<AtomicBool>,
        script: &Arc<Mutex<Script>>,
        memory_mts: Option<u32>,
    ) -> (Part, Shared) {
        let shared = Shared::default();
        let switch_on = Arc::clone(on);
        let switch: Switch = Box::new(move || switch_on.load(Ordering::SeqCst));
        let kept = Arc::clone(script);
        let open: Opener = Box::new(move |_code_name: CodeName| {
            let mut script = kept.lock().expect("not poisoned");
            script.opened += 1;
            if let Some(error) = script.open_error.take() {
                return Err(error);
            }
            Ok(Box::new(Scripted(Arc::clone(&kept))) as Box<dyn Reader>)
        });
        (
            Part::new(
                (CodeName::Matisse, memory_mts),
                switch,
                open,
                shared.clone(),
            ),
            shared,
        )
    }

    fn script(version: u32) -> Arc<Mutex<Script>> {
        Arc::new(Mutex::new(Script {
            version,
            ..Script::default()
        }))
    }

    fn id(text: &str) -> SensorId {
        SensorId::new(text).expect("an id")
    }

    /// The identifiers by what is measured, under the processor's prefix.
    #[test]
    fn the_sensors_are_the_processor_s() {
        let ids: Vec<String> = Part::sensors()
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect();
        assert_eq!(
            ids,
            [
                "cpu/0/current/tdc",
                "cpu/0/current/edc",
                "cpu/0/clock/fabric",
                "cpu/0/clock/uncore",
                "cpu/0/clock/memory",
                "cpu/0/temp/soc",
            ]
        );
        // None under `cpu/0/load/`, which the emergency rule's check of its
        // source reads as the processor's load.
        assert!(ids.iter().all(|id| !id.starts_with("cpu/0/load/")));
        assert_ne!(ids[5], "cpu/0/temp/tctl");
    }

    /// Switched off, nothing is opened, offered or read; switched on, the
    /// first table is checked and then offered and read; off again, it lets
    /// go and offers nothing.
    #[test]
    fn the_switch_decides_whether_the_smu_is_asked() {
        let on = Arc::new(AtomicBool::new(false));
        let script = script(0x0024_0903);
        let (mut part, shared) = part(&on, &script, Some(3200));
        let said = shared.get().expect("said");
        assert!(said.offered);
        assert_eq!(said.state, "off");
        assert_eq!(said.code_name.as_deref(), Some("matisse"));

        part.pass(&mut Readings::new());
        assert_eq!(script.lock().expect("not poisoned").opened, 0);
        assert_eq!(shared.offered(), [] as [Quantity; 0]);

        on.store(true, Ordering::SeqCst);
        {
            let mut script = script.lock().expect("not poisoned");
            script.answers.push(Ok(matisse(1600.0)));
            script.answers.push(Ok(matisse(1600.0)));
        }
        let offers = shared.offers();
        part.pass(&mut Readings::new());
        assert!(shared.offers() > offers, "the source enumerates again");
        assert_eq!(shared.offered(), Quantity::ALL);
        let said = shared.get().expect("said");
        assert_eq!(said.state, "reading");
        assert_eq!(said.version, Some(0x0024_0903));
        assert_eq!(said.tdc.as_deref(), Some("cpu/0/current/tdc"));
        assert_eq!(said.soc_temperature.as_deref(), Some("cpu/0/temp/soc"));
        assert_eq!(shared.descriptors().len(), 6);

        let mut out = Readings::new();
        part.pass(&mut out);
        assert_eq!(
            out.get(&id("cpu/0/current/edc"))
                .and_then(SensorValue::as_valid),
            Some(48.25)
        );
        assert_eq!(
            out.get(&id("cpu/0/temp/soc"))
                .and_then(SensorValue::as_valid),
            Some(41.75)
        );

        let changes = shared.changes();
        on.store(false, Ordering::SeqCst);
        part.pass(&mut Readings::new());
        assert_eq!(shared.offered(), [] as [Quantity; 0]);
        assert_eq!(shared.get().expect("said").state, "off");
        assert!(shared.changes() > changes, "system.changed is said");
        let script = script.lock().expect("not poisoned");
        assert_eq!(script.opened, 1);
        assert_eq!(script.reads, 2, "nothing read once off");
    }

    /// A version none of the layouts is for is said, and nothing more is
    /// read until the switch is turned off and on again.
    #[test]
    fn an_unknown_version_is_said_and_read_no_further() {
        let on = Arc::new(AtomicBool::new(true));
        let script = script(0x0024_0902);
        let (mut part, shared) = part(&on, &script, Some(3200));
        part.pass(&mut Readings::new());
        part.pass(&mut Readings::new());
        let said = shared.get().expect("said");
        assert_eq!(said.state, "unknown_version");
        assert_eq!(said.version, Some(0x0024_0902));
        assert_eq!(shared.offered(), [] as [Quantity; 0]);
        let script = script.lock().expect("not poisoned");
        assert_eq!((script.opened, script.reads), (1, 0));
    }

    /// A memory clock that is not half the firmware's speed: the layout is
    /// not what the template thinks, and nothing is offered.
    #[test]
    fn a_memory_clock_off_the_firmware_s_speed_offers_nothing() {
        let on = Arc::new(AtomicBool::new(true));
        let script = script(0x0024_0903);
        script
            .lock()
            .expect("not poisoned")
            .answers
            .push(Ok(matisse(1200.0)));
        let (mut part, shared) = part(&on, &script, Some(3200));
        let mut out = Readings::new();
        part.pass(&mut out);
        part.pass(&mut out);
        let said = shared.get().expect("said");
        assert_eq!(said.state, "implausible");
        assert_eq!(said.reason.as_deref(), Some("memory_clock"));
        assert_eq!(said.found_mhz, Some(1200.0));
        assert_eq!(said.expected_mhz, Some(1600.0));
        assert_eq!(shared.offered(), [] as [Quantity; 0]);
        assert!(out.is_empty(), "no value of a table that failed");
        assert_eq!(script.lock().expect("not poisoned").reads, 1);
    }

    /// Without a single speed from the firmware, there is nothing to check
    /// against: nothing is offered.
    #[test]
    fn without_the_firmware_s_speed_nothing_is_offered() {
        let on = Arc::new(AtomicBool::new(true));
        let script = script(0x0024_0903);
        script
            .lock()
            .expect("not poisoned")
            .answers
            .push(Ok(matisse(1600.0)));
        let (mut part, shared) = part(&on, &script, None);
        part.pass(&mut Readings::new());
        let said = shared.get().expect("said");
        assert_eq!(said.state, "implausible");
        assert_eq!(said.reason.as_deref(), Some("memory_speed_unknown"));
        assert_eq!(shared.offered(), [] as [Quantity; 0]);
    }

    /// A failed reading is missing and has the table resolved before the
    /// next; five in a row stop it for the run.
    #[test]
    fn failed_readings_resolve_again_and_then_stop() {
        let on = Arc::new(AtomicBool::new(true));
        let script = script(0x0024_0903);
        script
            .lock()
            .expect("not poisoned")
            .answers
            .push(Ok(matisse(1600.0)));
        let (mut part, shared) = part(&on, &script, Some(3200));
        part.pass(&mut Readings::new());
        assert_eq!(shared.get().expect("said").state, "reading");

        let mut out = Readings::new();
        part.pass(&mut out);
        assert!(out.is_empty(), "missing, not the last value");
        assert_eq!(script.lock().expect("not poisoned").resolves, 0);
        part.pass(&mut Readings::new());
        assert_eq!(
            script.lock().expect("not poisoned").resolves,
            1,
            "resolved before the next reading"
        );
        for _ in 0..3 {
            part.pass(&mut Readings::new());
        }
        let said = shared.get().expect("said");
        assert_eq!(said.state, "stopped");
        assert_eq!(said.reason.as_deref(), Some("no_table"));
        assert_eq!(shared.offered(), [] as [Quantity; 0]);
        let reads = script.lock().expect("not poisoned").reads;
        part.pass(&mut Readings::new());
        assert_eq!(script.lock().expect("not poisoned").reads, reads);

        // Off and on again starts afresh.
        on.store(false, Ordering::SeqCst);
        part.pass(&mut Readings::new());
        on.store(true, Ordering::SeqCst);
        part.pass(&mut Readings::new());
        assert_eq!(script.lock().expect("not poisoned").opened, 2);
    }

    /// A version that moved during the run stops the reading.
    #[test]
    fn a_version_that_moved_stops_it() {
        let on = Arc::new(AtomicBool::new(true));
        let script = script(0x0024_0903);
        script
            .lock()
            .expect("not poisoned")
            .answers
            .push(Ok(matisse(1600.0)));
        let (mut part, shared) = part(&on, &script, Some(3200));
        part.pass(&mut Readings::new());
        part.pass(&mut Readings::new());
        script.lock().expect("not poisoned").moved = true;
        part.pass(&mut Readings::new());
        let said = shared.get().expect("said");
        assert_eq!(said.state, "stopped");
        assert_eq!(said.reason.as_deref(), Some("version_moved"));
    }

    /// A module that cannot be loaded is said; a lock that is busy at the
    /// opening is tried again.
    #[test]
    fn without_the_driver_it_is_said_and_a_busy_lock_is_tried_again() {
        let on = Arc::new(AtomicBool::new(true));
        let script = script(0x0024_0903);
        script.lock().expect("not poisoned").open_error =
            Some(SmuError::Lock(hwcockpit_hw::HwError::BusBusy {
                mutex: "Global\\Access_PCI",
                waited_ms: 200,
            }));
        let (mut part, shared) = part(&on, &script, Some(3200));
        part.pass(&mut Readings::new());
        assert_eq!(shared.get().expect("said").state, "off", "not yet");
        script.lock().expect("not poisoned").open_error = Some(SmuError::NoDriver(
            hwcockpit_hw::HwError::DriverUnavailable("gone".to_owned()),
        ));
        part.pass(&mut Readings::new());
        assert_eq!(shared.get().expect("said").state, "no_driver");
        assert_eq!(script.lock().expect("not poisoned").opened, 2);
    }

    /// The firmware's speed is the one of the fitted modules, where they
    /// agree.
    #[test]
    fn the_firmware_s_speed_is_the_fitted_modules_one() {
        let module = |bytes: Option<u64>, configured: Option<u32>| MemoryModule {
            place: None,
            bank: None,
            bytes,
            form: None,
            kind: Some("DDR4".to_owned()),
            speed: Some(3200),
            configured,
            maker: None,
            maker_code: None,
            maker_from_part: false,
            part: None,
        };
        let gib = Some(8 << 30);
        assert_eq!(
            configured_speed(&[module(gib, Some(3200)), module(Some(0), Some(2133))]),
            Some(3200)
        );
        assert_eq!(
            configured_speed(&[module(gib, Some(3200)), module(gib, Some(2666))]),
            None
        );
        assert_eq!(configured_speed(&[module(gib, None)]), None);
        assert_eq!(configured_speed(&[]), None);
    }

    /// An Intel processor says nothing; an AMD one no layout is for is
    /// `unlisted` and has no part; without the driver the switch is not
    /// offered.
    #[test]
    fn only_a_listed_processor_has_a_part() {
        let scratch = crate::testing::Scratch::new();
        let settings = Settings::new(
            crate::settings::Store::at(scratch.path()),
            hwcockpit_config::Config::default(),
        );
        let processor = |vendor, family, model| Processor {
            vendor,
            family,
            model,
            package_thermal: false,
            brand: String::new(),
        };
        let intel = open(
            &processor(hwcockpit_hw::cpu::Vendor::Intel, 6, 0xAA),
            true,
            &[],
            &settings,
        );
        assert!(intel.part.is_none());
        assert!(intel.shared.get().is_none());

        let rembrandt = open(
            &processor(hwcockpit_hw::cpu::Vendor::Amd, 0x19, 0x44),
            true,
            &[],
            &settings,
        );
        assert!(rembrandt.part.is_none());
        let said = rembrandt.shared.get().expect("said");
        assert!(!said.offered);
        assert_eq!(said.state, "unlisted");
    }

    /// The switch follows the configuration in force.
    #[test]
    fn the_switch_follows_the_configuration() {
        let scratch = crate::testing::Scratch::new();
        let settings = Settings::new(
            crate::settings::Store::at(scratch.path()),
            hwcockpit_config::Config::default(),
        );
        let mut switch = following(settings.clone());
        assert!(!switch());
        settings
            .writable()
            .expect("writable")
            .amend("test", |config| config.general.smu_table = true)
            .expect("stored");
        assert!(switch());
    }
}
