// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The memory as a backend (F-035, ADR-0032).
//!
//! Seven sensors and no controls: there is nothing to set on memory. What
//! Windows says about itself is in `hwcockpit_hw::memory`; this turns it into
//! what the engine expects.
//!
//! # Two pairs that look alike
//!
//! **Physical** is the memory in the machine. **Commit** is what Windows has
//! promised altogether - memory and page file together - and it is the
//! number that says whether a machine is swapping. They are named apart
//! here, and the interface says which is which in words.
//!
//! # Standby, not "the cache"
//!
//! The seventh sensor is the standby list (ADR-0158): memory Windows keeps
//! with old contents and hands out at once, part of what is available. Until
//! 2026-10-16 it was `data/cache`, "System Cache", which the window took to be
//! part of what is used - wrongly, see the head of `hwcockpit_hw::memory`. The
//! counters are opened once with the backend; where they cannot be, the
//! reading falls back as that module says, and the log says so once.
//!
//! Needs no driver and no rights, so it reads in the read-only mode as well
//! (F-046).
//!
//! # The modules' temperatures (ADR-0180)
//!
//! Apart from the seven: one source per module whose temperature can be read,
//! `memory/dimm-<n>/temp/module` with `n` the module's place on the bus - a
//! source each, because an identifier belongs to the source whose prefix it
//! carries, and `memory/0` is the system's own. [`open_module_temperatures`]
//! scans the bus once at start, only where the firmware's table names DDR3,
//! DDR4 or DDR5, and says in `system.info` what answered and why each other
//! module is not read. These need the driver; a machine without it, without a
//! controller or without the SMBus lock has no module temperatures and every
//! other reading as before, and the log says why once. Never a source of the
//! emergency rule, which knows the processor and the graphics (ADR-0020).
//!
//! # The processor's telemetry (ADR-0184)
//!
//! Under `memory/0` as well, after the seven, where the processor's
//! telemetry is read (`telemetry.rs`): the DRAM's temperature
//! (`memory/0/temp/dram` - on soldered memory, which has no module sensor on
//! the bus, the only one) and the memory's and the I/O's read and write
//! throughput (`memory/0/throughput/read`, `write`, `io-read`, `io-write`),
//! each where the processor's description has it. Not a source of the
//! emergency rule either.

use std::sync::{Arc, Mutex, PoisonError};

use hwcockpit_engine::backend::{
    BackendError, Inventory, Readings, SensorDescriptor, SensorSource,
};
use hwcockpit_engine::model::{SensorId, SensorKind, SensorValue};
use hwcockpit_hw::HwError;
use hwcockpit_hw::memory::Usage;
use hwcockpit_hw::memory::spd::{self, Found, Generation, Slot, Thermometers, Unscanned};
use hwcockpit_hw::memory::standby::Counters;
use hwcockpit_hw::motherboard::bus_lock::DEFAULT_TIMEOUT;
use tracing::{info, warn};

/// Prefix of this backend's identifiers.
const PREFIX: &str = "memory/0";

/// What this backend offers, in frame order: the identifier's last part, the
/// kind, and the name a window shows.
const SENSORS: [(&str, SensorKind, &str); 7] = [
    ("data/used", SensorKind::Data, "Memory Used"),
    ("data/total", SensorKind::Data, "Memory Total"),
    ("load/used", SensorKind::Load, "Memory Load"),
    ("data/commit-used", SensorKind::Data, "Commit Used"),
    ("data/commit-total", SensorKind::Data, "Commit Total"),
    ("load/commit", SensorKind::Load, "Commit Load"),
    ("data/standby", SensorKind::Data, "Memory Standby"),
];

/// The memory of this machine.
pub(crate) struct MemoryBackend {
    /// The identifiers, made once: a reading a second is no reason to build
    /// the same seven strings a second.
    ids: Vec<SensorId>,
    /// The performance counters of the standby list, opened once (ADR-0158);
    /// nothing where they could not be.
    counters: Option<Counters>,
    /// Whether the last reading's standby list was counted - to log a change
    /// of source once, not every second.
    counted: Option<bool>,
    /// The processor's telemetry under this prefix (ADR-0184): the DRAM's
    /// temperature and the memory's and the I/O's throughput, where read.
    telemetry: Option<crate::telemetry::Share>,
}

impl MemoryBackend {
    /// The backend, or why its identifiers could not be made - which would
    /// be a mistake in [`SENSORS`], not something a machine can cause.
    pub(crate) fn open() -> Result<Self, HwError> {
        let ids = SENSORS
            .iter()
            .map(|(name, _, _)| {
                let text = format!("{PREFIX}/{name}");
                SensorId::new(text.clone())
                    .map_err(|error| HwError::Access(format!("identifier {text}: {error}")))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            ids,
            counters: Counters::open(),
            counted: None,
            telemetry: None,
        })
    }

    /// With the processor's telemetry under this prefix (ADR-0184), where it
    /// is read.
    pub(crate) fn with_telemetry(mut self, share: Option<crate::telemetry::Share>) -> Self {
        self.telemetry = share;
        self
    }

    /// The values of one reading, in the order of [`SENSORS`].
    ///
    /// A share without a whole behind it - a machine that reports no memory
    /// at all - has no value rather than a nought.
    fn values(usage: &Usage) -> [Option<f64>; 7] {
        #[expect(
            clippy::cast_precision_loss,
            reason = "a double holds every byte count a machine can have to the exact integer"
        )]
        let bytes = |count: u64| Some(count as f64);
        [
            bytes(usage.physical_used),
            bytes(usage.physical_total),
            usage.physical_load(),
            bytes(usage.commit_used),
            bytes(usage.commit_total),
            usage.commit_load(),
            bytes(usage.standby),
        ]
    }
}

impl SensorSource for MemoryBackend {
    fn id(&self) -> &str {
        PREFIX
    }

    fn enumerate(&mut self) -> Result<Inventory, BackendError> {
        let mut sensors: Vec<SensorDescriptor> = self
            .ids
            .iter()
            .zip(SENSORS)
            .map(|(id, (_, kind, name))| SensorDescriptor {
                wiring: None,
                id: id.clone(),
                kind,
                name: name.to_owned(),
            })
            .collect();
        // The telemetry's, after Windows' own (ADR-0184).
        if let Some(telemetry) = &self.telemetry {
            sensors.extend(telemetry.descriptors());
        }
        Ok(Inventory {
            sensors,
            controls: Vec::new(),
        })
    }

    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
        // The telemetry first, by itself: Windows' answer below has nothing
        // to do with it, and a failure there leaves these alone.
        if let Some(telemetry) = &mut self.telemetry {
            telemetry.read(out);
        }
        let usage = match hwcockpit_hw::memory::read(self.counters.as_mut()) {
            Ok(usage) => usage,
            Err(error) => {
                // Every one of them, so that a window shows a gap rather
                // than the value of a minute ago.
                for id in &self.ids {
                    out.set(id.clone(), SensorValue::unavailable());
                }
                return Err(BackendError::Access(error.to_string()));
            }
        };

        if self.counted != Some(usage.standby_counted) {
            self.counted = Some(usage.standby_counted);
            if usage.standby_counted {
                info!("the memory's standby list is read from the performance counters");
            } else {
                warn!(
                    "the memory's standby list is approximated - the performance counters gave no answer (ADR-0158)"
                );
            }
        }

        for (id, value) in self.ids.iter().zip(Self::values(&usage)) {
            let reading = value
                .filter(|number| number.is_finite())
                .map_or_else(SensorValue::unavailable, SensorValue::valid);
            out.set(id.clone(), reading);
        }
        Ok(())
    }
}

/// The prefix of the module at `slot`: `memory/dimm-2`.
fn module_prefix(slot: Slot) -> String {
    format!("memory/dimm-{}", slot.number())
}

/// The identifier of the module's temperature: `memory/dimm-2/temp/module`
/// (ADR-0180).
pub(crate) fn module_sensor(slot: Slot) -> String {
    format!("{}/temp/module", module_prefix(slot))
}

/// What the scan at start came to: what `system.info` says, a source for
/// each module that can be read, and how the scan went.
pub(crate) struct ModuleTemperatures {
    /// For `system.info`; `None` where the firmware names no DDR3, DDR4 or
    /// DDR5 and the bus was not touched.
    pub(crate) facts: Option<hwcockpit_ipc::ModuleTemperatures>,
    /// One source per module whose temperature is read, in slot order.
    pub(crate) sources: Vec<ModuleSensor>,
    /// What the start did on the bus, call by call, for the diagnostic
    /// report (ADR-0160).
    pub(crate) scanned: BusScan,
}

/// What a look at the SMBus did (ADR-0180), kept for the diagnostic report
/// (ADR-0160): the kinds it went by, and whether and how it scanned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BusScan {
    /// The kinds the firmware's table named, as it named them.
    pub(crate) kinds: Vec<String>,
    /// What came of them.
    pub(crate) done: Done,
}

/// Whether the bus was scanned, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Done {
    /// None of the kinds is DDR3, DDR4 or DDR5: the bus was not touched.
    Untouched,
    /// The driver was not usable: nothing was loaded, the bus not touched.
    NoDriver,
    /// The scan ran: the controller chosen for the processor's vendor, and
    /// what came of it.
    Scanned {
        /// The controller the processor's vendor calls for; `None` for a
        /// vendor neither module serves.
        chosen: Option<spd::Controller>,
        /// The scan's record, its calls among it.
        record: spd::ScanRecord,
    },
}

/// Looks at the SMBus once for the modules of the generations `kinds` name
/// (ADR-0180), as the start does: the bus only where one of them is DDR3, DDR4
/// or DDR5, the driver only where it is usable, and then `spd::scan` - the
/// controller's module, the SMBus lock, the closed calls. What it did, and the
/// bus where a module can be read.
///
/// The start keeps the bus; the diagnostic report of a run without the
/// service (`hwcockpitd --diagnose`) drops it - one scan, the same calls.
pub(crate) fn scan_bus(driver_usable: bool, kinds: Vec<String>) -> (BusScan, Option<Thermometers>) {
    let generations = Generation::of_all(kinds.iter().map(String::as_str));
    if generations.is_empty() {
        info!("the firmware names no DDR3, DDR4 or DDR5 - the SMBus is not touched (ADR-0180)");
        let done = Done::Untouched;
        return (BusScan { kinds, done }, None);
    }
    let library = if driver_usable {
        hwcockpit_hw::pawnio::Library::shared().ok()
    } else {
        None
    };
    let Some(library) = library else {
        info!("the memory modules' temperatures need the driver, which is not usable");
        let done = Done::NoDriver;
        return (BusScan { kinds, done }, None);
    };

    let vendor = hwcockpit_hw::cpu::Processor::this_one().vendor;
    let scan = spd::scan(library, vendor, &generations);
    report_scan(&scan.record);
    let done = Done::Scanned {
        chosen: spd::Controller::for_vendor(vendor),
        record: scan.record,
    };
    (BusScan { kinds, done }, scan.thermometers)
}

/// Scans the SMBus for the modules' temperatures, once (ADR-0180).
///
/// `kinds` are the kinds the firmware's table names (ADR-0154): the bus is
/// touched only where one of them is DDR3, DDR4 or DDR5. Without the driver, a
/// controller or the lock, nothing is read; the reason goes to `system.info`
/// and once into the log, and nothing else of the service depends on it.
pub(crate) fn open_module_temperatures<'a>(
    driver_usable: bool,
    kinds: impl IntoIterator<Item = &'a str>,
) -> ModuleTemperatures {
    let kinds: Vec<String> = kinds.into_iter().map(str::to_owned).collect();
    let (scanned, thermometers) = scan_bus(driver_usable, kinds);
    let facts = match &scanned.done {
        Done::Untouched => None,
        Done::NoDriver => Some(hwcockpit_ipc::ModuleTemperatures {
            reason: Some("no_driver".to_owned()),
            ..hwcockpit_ipc::ModuleTemperatures::default()
        }),
        Done::Scanned { record, .. } => Some(describe(record.controller, &record.outcome)),
    };
    let sources = thermometers.map_or_else(Vec::new, |thermometers| {
        let slots: Vec<Slot> = thermometers
            .readable()
            .iter()
            .map(|(slot, _)| *slot)
            .collect();
        let shared = Arc::new(Mutex::new(thermometers));
        slots
            .into_iter()
            .filter_map(|slot| ModuleSensor::new(slot, Arc::clone(&shared)))
            .collect()
    });
    ModuleTemperatures {
        facts,
        sources,
        scanned,
    }
}

/// Says once in the log what the scan found.
fn report_scan(scan: &spd::ScanRecord) {
    let controller = scan.controller.map(spd::Controller::code);
    match &scan.outcome {
        Ok(found) => {
            let readable = found
                .iter()
                .filter(|module| module.temperature.is_ok())
                .count();
            info!(
                controller,
                spd_write_disabled = scan.spd_write_disabled,
                port = scan.port,
                modules = found.len(),
                readable,
                "the SMBus was scanned for the memory modules' temperatures (ADR-0180)"
            );
            for module in found {
                if let Err(why) = module.temperature {
                    info!(
                        slot = module.slot.number(),
                        reason = why.code(),
                        "a memory module's temperature is not read"
                    );
                }
            }
        }
        Err(why) => warn!(
            controller,
            reason = why.code(),
            port = scan.port,
            problem = scan.problem.as_deref(),
            "the SMBus was not scanned - no memory module temperatures (ADR-0180)"
        ),
    }
}

/// What `system.info` says of a scan (ADR-0180): the controller, why the bus
/// was not scanned, or each module that answered with its sensor or its
/// reason.
pub(crate) fn describe(
    controller: Option<spd::Controller>,
    outcome: &Result<Vec<Found>, Unscanned>,
) -> hwcockpit_ipc::ModuleTemperatures {
    let controller = controller.map(|controller| controller.code().to_owned());
    match outcome {
        Err(why) => hwcockpit_ipc::ModuleTemperatures {
            controller,
            reason: Some(why.code().to_owned()),
            modules: Vec::new(),
        },
        Ok(found) => hwcockpit_ipc::ModuleTemperatures {
            controller,
            reason: None,
            modules: found
                .iter()
                .map(|module| match module.temperature {
                    Ok(thermometer) => hwcockpit_ipc::ModuleTemperature {
                        slot: module.slot.number(),
                        device: Some(thermometer.code().to_owned()),
                        sensor: Some(module_sensor(module.slot)),
                        reason: None,
                    },
                    Err(why) => hwcockpit_ipc::ModuleTemperature {
                        slot: module.slot.number(),
                        device: None,
                        sensor: None,
                        reason: Some(why.code().to_owned()),
                    },
                })
                .collect(),
        },
    }
}

/// The temperature of one module, as a source of its own (ADR-0180).
pub(crate) struct ModuleSensor {
    /// `memory/dimm-2`.
    prefix: String,
    /// `memory/dimm-2/temp/module`.
    id: SensorId,
    /// Its place on the bus.
    slot: Slot,
    /// The bus, shared with the other modules' sources: one executor, and a
    /// read at a time.
    thermometers: Arc<Mutex<Thermometers>>,
    /// Whether the last reading failed - to log a change once, not every
    /// second.
    failing: bool,
}

impl ModuleSensor {
    /// The source of the module at `slot`, or `None` where its identifier
    /// could not be made - which would be a mistake here, not the machine's.
    fn new(slot: Slot, thermometers: Arc<Mutex<Thermometers>>) -> Option<Self> {
        let id = SensorId::new(module_sensor(slot)).ok()?;
        Some(Self {
            prefix: module_prefix(slot),
            id,
            slot,
            thermometers,
            failing: false,
        })
    }
}

impl SensorSource for ModuleSensor {
    fn id(&self) -> &str {
        &self.prefix
    }

    fn enumerate(&mut self) -> Result<Inventory, BackendError> {
        Ok(Inventory {
            sensors: vec![SensorDescriptor {
                wiring: None,
                id: self.id.clone(),
                kind: SensorKind::Temperature,
                name: format!("DIMM #{}", self.slot.number()),
            }],
            controls: Vec::new(),
        })
    }

    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
        let reading = self
            .thermometers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .read(self.slot, DEFAULT_TIMEOUT);
        match reading {
            Ok(celsius) if celsius.is_finite() => {
                if self.failing {
                    self.failing = false;
                    info!(
                        slot = self.slot.number(),
                        "a memory module's temperature is read again"
                    );
                }
                out.set(self.id.clone(), SensorValue::valid(celsius));
                Ok(())
            }
            outcome => {
                out.set(self.id.clone(), SensorValue::unavailable());
                let error = outcome.err();
                if !self.failing {
                    self.failing = true;
                    warn!(
                        slot = self.slot.number(),
                        problem = error.as_ref().map(ToString::to_string),
                        "a memory module's temperature could not be read"
                    );
                }
                Err(match error {
                    Some(HwError::BusBusy { mutex, waited_ms }) => {
                        BackendError::Busy(format!("{mutex} held for {waited_ms} ms"))
                    }
                    Some(error) => BackendError::Access(error.to_string()),
                    None => BackendError::Access("the temperature was not a number".to_owned()),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage() -> Usage {
        Usage {
            physical_total: 16 * 1024 * 1024 * 1024,
            physical_used: 4 * 1024 * 1024 * 1024,
            commit_total: 32 * 1024 * 1024 * 1024,
            commit_used: 8 * 1024 * 1024 * 1024,
            standby: 1024 * 1024 * 1024,
            standby_counted: true,
        }
    }

    #[test]
    fn every_sensor_has_an_identifier_and_a_value_in_the_same_order() {
        let backend = MemoryBackend::open().expect("the identifiers");
        assert_eq!(backend.ids.len(), SENSORS.len());
        assert_eq!(backend.ids[0].as_str(), "memory/0/data/used");
        assert_eq!(backend.ids[2].as_str(), "memory/0/load/used");

        let values = MemoryBackend::values(&usage());
        assert_eq!(values.len(), SENSORS.len());
        assert_eq!(values[0], Some(4.0 * 1024.0 * 1024.0 * 1024.0));
        assert_eq!(values[2], Some(25.0), "four of sixteen");
        assert_eq!(values[5], Some(25.0), "eight of thirty-two");
    }

    #[test]
    fn a_machine_without_memory_reports_no_share() {
        let empty = Usage {
            physical_total: 0,
            physical_used: 0,
            commit_total: 0,
            commit_used: 0,
            standby: 0,
            standby_counted: false,
        };

        let values = MemoryBackend::values(&empty);

        assert_eq!(values[1], Some(0.0), "the byte counts are still counts");
        assert_eq!(values[2], None, "but a share of nothing is nothing");
        assert_eq!(values[5], None);
    }

    fn slot(number: u8) -> Slot {
        Slot::new(number).expect("a slot")
    }

    /// By the place on the bus, and apart from `memory/0`.
    #[test]
    fn a_module_is_named_by_its_place_on_the_bus() {
        assert_eq!(module_sensor(slot(2)), "memory/dimm-2/temp/module");
        assert_eq!(module_prefix(slot(0)), "memory/dimm-0");
        assert!(SensorId::new(module_sensor(slot(7))).is_ok());
        assert!(!module_sensor(slot(0)).starts_with(PREFIX));
    }

    /// What `system.info` says of a scan: a sensor for each module that is
    /// read, a reason for each that is not, and a reason alone where the
    /// bus was not scanned.
    #[test]
    fn the_window_learns_each_module_and_each_reason() {
        let found = vec![
            Found {
                slot: slot(0),
                temperature: Ok(spd::Thermometer::Jc42),
            },
            Found {
                slot: slot(3),
                temperature: Err(spd::Unreadable::RegistersHidden),
            },
        ];
        let said = describe(Some(spd::Controller::I801), &Ok(found));
        assert_eq!(said.controller.as_deref(), Some("i801"));
        assert_eq!(said.reason, None);
        assert_eq!(
            said.modules,
            vec![
                hwcockpit_ipc::ModuleTemperature {
                    slot: 0,
                    device: Some("jc42".to_owned()),
                    sensor: Some("memory/dimm-0/temp/module".to_owned()),
                    reason: None,
                },
                hwcockpit_ipc::ModuleTemperature {
                    slot: 3,
                    device: None,
                    sensor: None,
                    reason: Some("registers_hidden".to_owned()),
                },
            ]
        );

        let busy = describe(Some(spd::Controller::Piix4), &Err(Unscanned::BusBusy));
        assert_eq!(busy.reason.as_deref(), Some("bus_busy"));
        assert_eq!(busy.modules, [] as [hwcockpit_ipc::ModuleTemperature; 0]);
    }

    /// Soldered memory, or no table, and the bus is not touched - nothing is
    /// said either, and no driver is asked for.
    #[test]
    fn soldered_memory_leaves_the_bus_alone() {
        let opened = open_module_temperatures(true, ["LPDDR5", "LPDDR5"]);
        assert!(opened.facts.is_none());
        assert!(opened.sources.is_empty());
        // And the report is told so, with the kinds it went by.
        assert_eq!(
            opened.scanned,
            BusScan {
                kinds: vec!["LPDDR5".to_owned(), "LPDDR5".to_owned()],
                done: Done::Untouched,
            }
        );

        let none = open_module_temperatures(true, []);
        assert!(none.facts.is_none());
        assert_eq!(none.scanned.done, Done::Untouched);
    }

    /// Without the driver the reason is said, and nothing is read.
    #[test]
    fn without_the_driver_the_modules_say_so() {
        let opened = open_module_temperatures(false, ["DDR4"]);
        let facts = opened.facts.expect("the modules are named");
        assert_eq!(facts.reason.as_deref(), Some("no_driver"));
        assert!(opened.sources.is_empty());
        assert_eq!(opened.scanned.done, Done::NoDriver);
    }

    #[test]
    fn the_machine_itself_answers() {
        let mut backend = MemoryBackend::open().expect("the identifiers");
        assert!(backend.telemetry.is_none(), "none unless handed in");
        let inventory = backend.enumerate().expect("seven sensors");
        assert_eq!(inventory.sensors.len(), SENSORS.len());
        assert!(inventory.controls.is_empty(), "nothing to set on memory");

        let mut readings = Readings::new();
        backend.read(&mut readings).expect("Windows answers");
        let total = readings
            .get(&backend.ids[1])
            .and_then(SensorValue::as_valid)
            .expect("a machine with memory");
        assert!(total > 0.0, "{total}");
    }

    /// ADR-0184: the processor's telemetry under `memory/0` - the DRAM's
    /// temperature and the four throughputs - after Windows' seven, read
    /// with them.
    #[test]
    fn the_telemetry_is_offered_after_the_seven() {
        let (opened, device) = crate::telemetry::made::opened(1);
        let mut backend = MemoryBackend::open()
            .expect("the identifiers")
            .with_telemetry(opened.memory);
        let ids: Vec<String> = backend
            .enumerate()
            .expect("an inventory")
            .sensors
            .iter()
            .map(|sensor| sensor.id.as_str().to_owned())
            .collect();
        assert_eq!(ids.len(), SENSORS.len() + 5);
        assert_eq!(
            ids[SENSORS.len()..],
            [
                "memory/0/temp/dram",
                "memory/0/throughput/io-read",
                "memory/0/throughput/io-write",
                "memory/0/throughput/write",
                "memory/0/throughput/read",
            ]
        );
        let _ = backend.read(&mut Readings::new());
        *device.lock().expect("not poisoned") = Box::new(crate::telemetry::made::image(2));
        let mut readings = Readings::new();
        let _ = backend.read(&mut readings);
        let dram = SensorId::new("memory/0/temp/dram").expect("an id");
        assert_eq!(
            readings.get(&dram).and_then(SensorValue::as_valid),
            Some(62.0)
        );
    }
}
