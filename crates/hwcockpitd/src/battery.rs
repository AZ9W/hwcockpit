// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The batteries as a source of sensors (ADR-0186).
//!
//! Every battery Windows' battery class lists that can run the system and is
//! not short-term (`hwcockpit_hw::battery::Described::counts`) offers its
//! readings under `battery/<n>`, `<n>` its place in the order the class lists
//! interfaces in, and is described in `system.info` (`batteries`). A short-term
//! battery - a UPS - is named in the log and left out. Nothing is written: this
//! implements `SensorSource` and not `Backend`, and the handle under it can
//! only read (`hwcockpit_hw::battery::ACCESS`).
//!
//! # Pace
//!
//! The battery is asked every [`READ_EVERY`], not in every pass of its
//! sampler: its values move slowly, and each status may become a call into
//! the firmware's battery methods, whose cost no document gives. In the
//! passes between, the last answers are offered again - they are the
//! battery's latest, as a drive's health between two full reads is - so
//! that they do not go stale while nobody asked. A pass that outlives its
//! interval is said by the sampler, as for every source.
//!
//! # What changes
//!
//! A new tag reads what is static again (`hwcockpit_hw::battery::Battery::read`);
//! where that changes the sensors a battery offers - its temperature, or
//! relative units -, [`SensorSource::changed`] asks for an enumeration. What
//! `system.info` says of the batteries is kept in [`Found`], and a change -
//! the new capacities, the mains plugged or pulled, battery saver switched -
//! makes the service say `system.changed`.
//!
//! No alarm of its own and nothing for the emergency rule: the readings are
//! sensors like any other.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use hwcockpit_engine::backend::{
    BackendError, Inventory, Readings, SensorDescriptor, SensorSource,
};
use hwcockpit_engine::model::{SensorId, SensorKind, SensorValue};
use hwcockpit_hw::battery::{Battery, Described, Link, Reading, Status};
use hwcockpit_ipc::BatteryInfo;
use tracing::{info, warn};

/// Prefix of this source's identifiers.
const PREFIX: &str = "battery";

/// How often the battery is asked (ADR-0186).
pub(crate) const READ_EVERY: Duration = Duration::from_secs(5);

/// One battery read through the boxed link a [`Machine`] hands out.
type Opened = Battery<Box<dyn Link + Send>>;

/// What a battery may offer, in frame order: the identifier's last two parts,
/// the kind, and what it is called (ADR-0186).
///
/// The rate is one sensor whatever its sign - positive charging, negative
/// discharging - and is never renamed by its value.
const SENSORS: [(&str, SensorKind, &str); 7] = [
    ("level/charge", SensorKind::Level, "Charge Level"),
    ("energy/remaining", SensorKind::Energy, "Remaining Energy"),
    ("energy/full", SensorKind::Energy, "Full Charge Energy"),
    ("power/rate", SensorKind::Power, "Charge Rate"),
    ("volt/terminal", SensorKind::Voltage, "Voltage"),
    ("duration/remaining", SensorKind::Duration, "Remaining Time"),
    ("temp/battery", SensorKind::Temperature, "Temperature"),
];

/// Which of [`SENSORS`] a battery offers: no watt-hours and no rate for a
/// relative battery, the temperature only where it answered once.
fn offered(described: &Described) -> [bool; 7] {
    let absolute = !described.relative();
    [
        true,
        absolute,
        absolute,
        absolute,
        true,
        true,
        described.reports_temperature,
    ]
}

/// One reading in [`SENSORS`] order.
fn values(reading: &Reading) -> [Option<f64>; 7] {
    [
        reading.level,
        reading.remaining_wh,
        reading.full_wh,
        reading.rate_w,
        reading.voltage_v,
        reading.remaining_s,
        reading.temperature_c,
    ]
}

/// The batteries as `system.info` says them, shared between the source and
/// the protocol.
#[derive(Debug, Clone, Default)]
pub(crate) struct Found {
    inner: Arc<RwLock<Vec<BatteryInfo>>>,
    /// Counts the changes since the start, so that a connection can tell its
    /// window that `system.info` says something new.
    changes: Arc<AtomicU64>,
}

impl Found {
    /// The batteries, as `system.info` lists them.
    pub(crate) fn batteries(&self) -> Vec<BatteryInfo> {
        self.inner
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// How many times the list changed since the start.
    pub(crate) fn changes(&self) -> u64 {
        self.changes.load(Ordering::Acquire)
    }

    fn set(&self, batteries: Vec<BatteryInfo>) {
        let mut kept = self.inner.write().unwrap_or_else(PoisonError::into_inner);
        if *kept != batteries {
            *kept = batteries;
            self.changes.fetch_add(1, Ordering::AcqRel);
        }
    }
}

/// The way to the batteries: Windows' battery class, or a made-up one in a
/// test.
pub(crate) trait Machine: Send {
    /// Every battery interface, each opened for reading and described.
    fn find(&mut self) -> Vec<hwcockpit_hw::battery::Found<Box<dyn Link + Send>>>;
    /// Whether Windows' battery saver is on; `None` where it does not say.
    fn saver(&self) -> Option<bool>;
}

/// Windows' battery class.
#[derive(Debug, Default)]
pub(crate) struct Windows;

impl Machine for Windows {
    fn find(&mut self) -> Vec<hwcockpit_hw::battery::Found<Box<dyn Link + Send>>> {
        match hwcockpit_hw::battery::find() {
            Ok(found) => found
                .into_iter()
                .map(|one| hwcockpit_hw::battery::Found {
                    index: one.index,
                    battery: one.battery.map(Battery::boxed),
                })
                .collect(),
            Err(problem) => {
                warn!(%problem, "the batteries cannot be listed");
                Vec::new()
            }
        }
    }

    fn saver(&self) -> Option<bool> {
        hwcockpit_hw::battery::system_power().map(|power| power.saver())
    }
}

/// Whether this machine has a battery interface at all, asked once at the
/// start: a desktop's class lists none - its mains adapter has no battery
/// interface - and then the source is not even opened (a desktop pays
/// nothing, ADR-0186).
pub(crate) fn present() -> bool {
    hwcockpit_hw::battery::interfaces().is_ok_and(|interfaces| !interfaces.is_empty())
}

/// One battery read.
struct Tracked {
    prefix: String,
    battery: Opened,
    /// The identifier of each of [`SENSORS`] it offers.
    ids: [Option<SensorId>; 7],
    /// What the last pass gave; `None` where it failed.
    last: Option<Status>,
    /// Whether the last pass failed, to say a change once.
    failing: bool,
}

impl Tracked {
    fn new(index: u32, battery: Opened) -> Self {
        let prefix = format!("{PREFIX}/{index}");
        let ids = ids_of(&prefix, battery.described());
        Self {
            prefix,
            battery,
            ids,
            last: None,
            failing: false,
        }
    }

    /// What `system.info` says of it now.
    fn info(&self, saver: Option<bool>) -> BatteryInfo {
        describe(
            &self.prefix,
            self.battery.described(),
            self.last.as_ref(),
            saver,
        )
    }
}

/// The identifiers a battery offers, under its prefix.
fn ids_of(prefix: &str, described: &Described) -> [Option<SensorId>; 7] {
    let offered = offered(described);
    // Both tables have the seven places the array has.
    std::array::from_fn(|at| {
        let (name, _, _) = SENSORS.get(at)?;
        offered
            .get(at)
            .copied()
            .unwrap_or(false)
            .then(|| SensorId::new(format!("{prefix}/{name}")).ok())
            .flatten()
    })
}

/// What `system.info` says of one battery (ADR-0186): what is static, what it
/// does now, and battery saver.
pub(crate) fn describe(
    prefix: &str,
    described: &Described,
    status: Option<&Status>,
    saver: Option<bool>,
) -> BatteryInfo {
    let state = match status {
        Some(status) if status.charging() => "charging",
        Some(status) if status.discharging() => "discharging",
        Some(status) if status.on_mains() => "idle",
        _ => "unknown",
    };
    BatteryInfo {
        prefix: prefix.to_owned(),
        name: described.name.clone(),
        maker: described.maker.clone(),
        chemistry: described
            .chemistry()
            .map(|chemistry| chemistry.code().to_owned()),
        relative: described.relative(),
        design_wh: described.design_wh(),
        full_wh: described.full_wh(),
        full_percent: described.full_share(),
        cycles: described.cycles(),
        state: state.to_owned(),
        on_mains: status.is_some_and(Status::on_mains),
        critical: status.is_some_and(Status::critical),
        saver,
    }
}

/// The batteries, as one source.
pub(crate) struct BatteryBackend {
    machine: Box<dyn Machine>,
    found: Found,
    batteries: Vec<Tracked>,
    /// When the batteries were last asked; `None` before the first pass.
    asked: Option<Instant>,
    /// Whether a new tag changed what a battery offers.
    again: bool,
}

impl std::fmt::Debug for BatteryBackend {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BatteryBackend")
            .field("batteries", &self.batteries.len())
            .finish_non_exhaustive()
    }
}

impl BatteryBackend {
    /// The source over Windows' battery class, sharing `found` with the
    /// protocol.
    pub(crate) fn open(found: Found) -> Self {
        Self::over(Box::new(Windows), found)
    }

    /// The source over any machine.
    pub(crate) fn over(machine: Box<dyn Machine>, found: Found) -> Self {
        Self {
            machine,
            found,
            batteries: Vec::new(),
            asked: None,
            again: false,
        }
    }

    /// Asks every battery once, and says what changed.
    fn ask(&mut self) {
        let saver = self.machine.saver();
        for tracked in &mut self.batteries {
            let before = offered(tracked.battery.described());
            match tracked.battery.read() {
                Ok(pass) => {
                    if tracked.failing {
                        info!(prefix = %tracked.prefix, "a battery answers again");
                    }
                    tracked.failing = false;
                    if pass.renewed {
                        info!(
                            prefix = %tracked.prefix,
                            "a battery's tag changed - what is static was read again"
                        );
                        if offered(tracked.battery.described()) != before {
                            self.again = true;
                        }
                    }
                    tracked.last = Some(pass.status);
                }
                Err(problem) => {
                    if !tracked.failing {
                        warn!(prefix = %tracked.prefix, %problem, "a battery stopped answering");
                    }
                    tracked.failing = true;
                    tracked.last = None;
                }
            }
        }
        self.found.set(
            self.batteries
                .iter()
                .map(|tracked| tracked.info(saver))
                .collect(),
        );
    }
}

impl SensorSource for BatteryBackend {
    fn id(&self) -> &str {
        PREFIX
    }

    fn enumerate(&mut self) -> Result<Inventory, BackendError> {
        self.batteries.clear();
        self.asked = None;
        self.again = false;
        for found in self.machine.find() {
            match found.battery {
                Ok(battery) if battery.described().counts() => {
                    let tracked = Tracked::new(found.index, battery);
                    info!(
                        prefix = %tracked.prefix,
                        relative = tracked.battery.described().relative(),
                        temperature = tracked.battery.described().reports_temperature,
                        "a battery is read (ADR-0186)"
                    );
                    self.batteries.push(tracked);
                }
                Ok(battery) => {
                    info!(
                        index = found.index,
                        short_term = battery.described().short_term(),
                        system = battery.described().system(),
                        "a battery that is short-term or cannot run the system is left out (ADR-0186)"
                    );
                }
                Err(problem) => {
                    warn!(index = found.index, %problem, "a battery interface cannot be read");
                }
            }
        }
        let saver = self.machine.saver();
        self.found.set(
            self.batteries
                .iter()
                .map(|tracked| tracked.info(saver))
                .collect(),
        );

        let sensors = self
            .batteries
            .iter()
            .flat_map(|tracked| {
                SENSORS
                    .iter()
                    .zip(&tracked.ids)
                    .filter_map(|((_, kind, name), id)| {
                        Some(SensorDescriptor {
                            id: id.clone()?,
                            kind: *kind,
                            name: (*name).to_owned(),
                            wiring: None,
                        })
                    })
            })
            .collect();
        Ok(Inventory {
            sensors,
            controls: Vec::new(),
        })
    }

    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
        let due = self.asked.is_none_or(|asked| asked.elapsed() >= READ_EVERY);
        if due {
            self.asked = Some(Instant::now());
            self.ask();
        }
        for tracked in &self.batteries {
            let reading = tracked
                .last
                .map(|status| status.reading(tracked.battery.described()));
            let read = reading.as_ref().map(values).unwrap_or_default();
            for (id, value) in tracked.ids.iter().zip(read) {
                let Some(id) = id else { continue };
                let value = value
                    .filter(|number| number.is_finite())
                    .map_or_else(SensorValue::unavailable, SensorValue::valid);
                out.set(id.clone(), value);
            }
        }
        Ok(())
    }

    fn changed(&mut self) -> bool {
        std::mem::take(&mut self.again)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use hwcockpit_hw::battery::{
        CAPACITY_RELATIVE, CHARGING, DISCHARGING, Information, Level, POWER_ON_LINE, Query,
        RawStatus, Refusal, SHORT_TERM, SYSTEM_BATTERY,
    };

    use super::*;

    /// What a made-up battery answers, shared with the test.
    #[derive(Debug, Clone)]
    struct State {
        tag: u32,
        information: Information,
        status: RawStatus,
        temperature: Option<u32>,
        asked: u32,
    }

    fn notebook() -> State {
        State {
            tag: 1,
            information: Information {
                capabilities: SYSTEM_BATTERY,
                technology: 1,
                chemistry: *b"OTI0",
                designed_capacity: 75_002,
                full_charged_capacity: 75_034,
                cycle_count: 0,
            },
            status: RawStatus {
                power_state: POWER_ON_LINE,
                capacity: 59_665,
                voltage: 16_526,
                rate: 0,
            },
            temperature: None,
            asked: 0,
        }
    }

    struct MadeLink(Arc<Mutex<State>>);

    impl Link for MadeLink {
        fn ask(&mut self, query: Query, answer: &mut [u8]) -> Result<usize, Refusal> {
            let mut state = self.0.lock().expect("lock");
            let bytes: Vec<u8> = match query {
                Query::Tag => state.tag.to_le_bytes().to_vec(),
                Query::Status { .. } => {
                    state.asked += 1;
                    let status = state.status;
                    [
                        status.power_state.to_le_bytes(),
                        status.capacity.to_le_bytes(),
                        status.voltage.to_le_bytes(),
                        status.rate.to_le_bytes(),
                    ]
                    .concat()
                }
                Query::Information { level, .. } => match level {
                    Level::Information => {
                        let information = state.information;
                        let mut bytes = vec![0; 36];
                        bytes[0..4].copy_from_slice(&information.capabilities.to_le_bytes());
                        bytes[4] = information.technology;
                        bytes[8..12].copy_from_slice(&information.chemistry);
                        bytes[12..16].copy_from_slice(&information.designed_capacity.to_le_bytes());
                        bytes[16..20]
                            .copy_from_slice(&information.full_charged_capacity.to_le_bytes());
                        bytes[32..36].copy_from_slice(&information.cycle_count.to_le_bytes());
                        bytes
                    }
                    Level::Temperature => match state.temperature {
                        Some(value) => value.to_le_bytes().to_vec(),
                        None => return Err(Refusal::Unsupported),
                    },
                    Level::EstimatedTime => 19_800_u32.to_le_bytes().to_vec(),
                    Level::DeviceName | Level::ManufactureName => {
                        return Err(Refusal::Unsupported);
                    }
                },
            };
            answer[..bytes.len()].copy_from_slice(&bytes);
            Ok(bytes.len())
        }
    }

    /// A made-up machine: the batteries it has and battery saver.
    #[derive(Default)]
    struct Made {
        batteries: Vec<Arc<Mutex<State>>>,
    }

    impl Machine for Made {
        fn find(&mut self) -> Vec<hwcockpit_hw::battery::Found<Box<dyn Link + Send>>> {
            self.batteries
                .iter()
                .zip(0..)
                .map(|(state, index)| hwcockpit_hw::battery::Found {
                    index,
                    battery: Battery::open(
                        Box::new(MadeLink(Arc::clone(state))) as Box<dyn Link + Send>
                    ),
                })
                .collect()
        }

        fn saver(&self) -> Option<bool> {
            Some(false)
        }
    }

    fn backend(states: &[Arc<Mutex<State>>]) -> (BatteryBackend, Found) {
        let found = Found::default();
        let made = Made {
            batteries: states.to_vec(),
        };
        (BatteryBackend::over(Box::new(made), found.clone()), found)
    }

    fn valid(readings: &Readings, id: &str) -> Option<f64> {
        readings
            .get(&SensorId::new(id).expect("an id"))
            .and_then(SensorValue::as_valid)
    }

    #[test]
    fn the_notebook_s_battery_offers_its_sensors_under_its_place() {
        let state = Arc::new(Mutex::new(notebook()));
        let (mut backend, found) = backend(&[Arc::clone(&state)]);
        let inventory = backend.enumerate().expect("enumerates");
        assert!(inventory.controls.is_empty(), "read only");
        let ids: Vec<&str> = inventory
            .sensors
            .iter()
            .map(|sensor| sensor.id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec![
                "battery/0/level/charge",
                "battery/0/energy/remaining",
                "battery/0/energy/full",
                "battery/0/power/rate",
                "battery/0/volt/terminal",
                "battery/0/duration/remaining",
            ],
            "no temperature where it never answered"
        );
        assert_eq!(inventory.sensors[0].kind, SensorKind::Level);
        assert_eq!(inventory.sensors[1].kind, SensorKind::Energy);
        assert_eq!(inventory.sensors[3].kind, SensorKind::Power);

        let mut readings = Readings::new();
        backend.read(&mut readings).expect("reads");
        let level = valid(&readings, "battery/0/level/charge").expect("a level");
        assert!((level - 79.517).abs() < 1e-3, "{level}");
        assert_eq!(valid(&readings, "battery/0/energy/remaining"), Some(59.665));
        assert_eq!(valid(&readings, "battery/0/energy/full"), Some(75.034));
        assert_eq!(valid(&readings, "battery/0/volt/terminal"), Some(16.526));
        assert_eq!(valid(&readings, "battery/0/power/rate"), Some(0.0));

        let info = found.batteries();
        assert_eq!(info.len(), 1);
        let battery = &info[0];
        assert_eq!(battery.prefix, "battery/0");
        assert_eq!(battery.design_wh, Some(75.002));
        assert_eq!(battery.full_wh, Some(75.034));
        let share = battery.full_percent.expect("a share");
        assert!(share > 100.0, "unclamped: {share}");
        assert_eq!(battery.cycles, None, "nought is not reported");
        assert_eq!(battery.chemistry, None, "OTI0 is in no list");
        assert_eq!(battery.state, "idle");
        assert!(battery.on_mains);
        assert_eq!(battery.saver, Some(false));
    }

    #[test]
    fn the_battery_is_asked_every_five_seconds_and_its_answers_offered_between() {
        let state = Arc::new(Mutex::new(notebook()));
        let (mut backend, _) = backend(&[Arc::clone(&state)]);
        backend.enumerate().expect("enumerates");
        let mut readings = Readings::new();
        backend.read(&mut readings).expect("reads");
        backend.read(&mut readings).expect("reads");
        backend.read(&mut readings).expect("reads");
        assert_eq!(state.lock().expect("lock").asked, 1, "asked once");
        assert!(
            valid(&readings, "battery/0/level/charge").is_some(),
            "offered again"
        );

        backend.asked = Instant::now().checked_sub(READ_EVERY);
        backend.read(&mut readings).expect("reads");
        assert_eq!(
            state.lock().expect("lock").asked,
            2,
            "asked again at its time"
        );
    }

    #[test]
    fn the_rate_keeps_its_sign_under_one_identifier_and_the_state_follows() {
        let state = Arc::new(Mutex::new(notebook()));
        let (mut backend, found) = backend(&[Arc::clone(&state)]);
        backend.enumerate().expect("enumerates");
        let mut readings = Readings::new();
        backend.read(&mut readings).expect("reads");
        let before = found.changes();

        {
            let mut state = state.lock().expect("lock");
            state.status.power_state = DISCHARGING;
            state.status.rate = -9_120;
        }
        backend.asked = Instant::now().checked_sub(READ_EVERY);
        backend.read(&mut readings).expect("reads");
        assert_eq!(valid(&readings, "battery/0/power/rate"), Some(-9.12));
        assert_eq!(
            valid(&readings, "battery/0/duration/remaining"),
            Some(19_800.0)
        );
        assert_eq!(found.batteries()[0].state, "discharging");
        assert!(!found.batteries()[0].on_mains);
        assert!(found.changes() > before, "system.info says something new");

        {
            let mut state = state.lock().expect("lock");
            state.status.power_state = POWER_ON_LINE | CHARGING;
            state.status.rate = 23_400;
        }
        backend.asked = Instant::now().checked_sub(READ_EVERY);
        backend.read(&mut readings).expect("reads");
        assert_eq!(valid(&readings, "battery/0/power/rate"), Some(23.4));
        assert_eq!(found.batteries()[0].state, "charging");
    }

    #[test]
    fn a_relative_battery_offers_no_watt_hours_and_no_rate() {
        let mut relative = notebook();
        relative.information.capabilities = SYSTEM_BATTERY | CAPACITY_RELATIVE;
        relative.information.designed_capacity = 1000;
        relative.information.full_charged_capacity = 870;
        relative.status.capacity = 435;
        let (mut backend, found) = backend(&[Arc::new(Mutex::new(relative))]);
        let inventory = backend.enumerate().expect("enumerates");
        let ids: Vec<&str> = inventory
            .sensors
            .iter()
            .map(|sensor| sensor.id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec![
                "battery/0/level/charge",
                "battery/0/volt/terminal",
                "battery/0/duration/remaining",
            ]
        );
        let info = &found.batteries()[0];
        assert!(info.relative);
        assert_eq!(info.design_wh, None);
        assert_eq!(info.full_wh, None);
        assert!((info.full_percent.expect("a share") - 87.0).abs() < 1e-9);
        let mut readings = Readings::new();
        backend.read(&mut readings).expect("reads");
        assert_eq!(valid(&readings, "battery/0/level/charge"), Some(50.0));
    }

    #[test]
    fn a_short_term_battery_is_left_out() {
        let mut ups = notebook();
        ups.information.capabilities = SYSTEM_BATTERY | SHORT_TERM;
        let (mut backend, found) =
            backend(&[Arc::new(Mutex::new(ups)), Arc::new(Mutex::new(notebook()))]);
        let inventory = backend.enumerate().expect("enumerates");
        assert!(
            inventory
                .sensors
                .iter()
                .all(|sensor| sensor.id.as_str().starts_with("battery/1/")),
            "the UPS at place 0 offers nothing"
        );
        let info = found.batteries();
        assert_eq!(info.len(), 1);
        assert_eq!(info[0].prefix, "battery/1");
    }

    #[test]
    fn a_desktop_has_nothing() {
        let (mut backend, found) = backend(&[]);
        let inventory = backend.enumerate().expect("enumerates");
        assert_eq!(inventory.sensors, [] as [SensorDescriptor; 0]);
        assert_eq!(found.batteries(), [] as [BatteryInfo; 0]);
        let mut readings = Readings::new();
        backend.read(&mut readings).expect("reads");
        assert!(readings.is_empty());
    }

    #[test]
    fn a_temperature_reported_is_a_sensor_and_out_of_bounds_is_missing() {
        let mut warm = notebook();
        warm.temperature = Some(3032);
        let state = Arc::new(Mutex::new(warm));
        let (mut backend, _) = backend(&[Arc::clone(&state)]);
        let inventory = backend.enumerate().expect("enumerates");
        assert!(
            inventory
                .sensors
                .iter()
                .any(|sensor| sensor.id.as_str() == "battery/0/temp/battery")
        );
        let mut readings = Readings::new();
        backend.read(&mut readings).expect("reads");
        let celsius = valid(&readings, "battery/0/temp/battery").expect("a temperature");
        assert!((celsius - 30.05).abs() < 1e-9);

        state.lock().expect("lock").temperature = Some(0);
        backend.asked = Instant::now().checked_sub(READ_EVERY);
        backend.read(&mut readings).expect("reads");
        assert_eq!(
            valid(&readings, "battery/0/temp/battery"),
            None,
            "-273 °C is no reading"
        );
    }

    #[test]
    fn a_new_tag_that_changes_the_sensors_asks_for_an_enumeration() {
        let state = Arc::new(Mutex::new(notebook()));
        let (mut backend, _) = backend(&[Arc::clone(&state)]);
        backend.enumerate().expect("enumerates");
        let mut readings = Readings::new();
        backend.read(&mut readings).expect("reads");
        assert!(!backend.changed());

        {
            let mut state = state.lock().expect("lock");
            state.tag = 2;
            state.temperature = Some(3000);
        }
        backend.asked = Instant::now().checked_sub(READ_EVERY);
        backend.read(&mut readings).expect("reads");
        assert!(backend.changed(), "the temperature came with the new tag");
        assert!(!backend.changed(), "said once");
    }

    #[test]
    fn a_battery_that_stops_answering_reads_missing() {
        let state = Arc::new(Mutex::new(notebook()));
        let (mut backend, _) = backend(&[Arc::clone(&state)]);
        backend.enumerate().expect("enumerates");
        let mut readings = Readings::new();
        backend.read(&mut readings).expect("reads");
        state.lock().expect("lock").tag = hwcockpit_hw::battery::TAG_INVALID;
        backend.asked = Instant::now().checked_sub(READ_EVERY);
        backend.read(&mut readings).expect("reads");
        let level = readings
            .get(&SensorId::new("battery/0/level/charge").expect("an id"))
            .expect("still in the layout");
        assert!(level.as_valid().is_none(), "missing, not nought");
    }
}
