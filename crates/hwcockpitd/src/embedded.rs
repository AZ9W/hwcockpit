// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The ASUS boards' embedded controller as a source of sensors (ADR-0181).
//!
//! On a board whose EC map the service has
//! (`hwcockpit_hw::motherboard::asus_ec::listed`), and there only while the
//! setting `general.embedded_controller` is on: the chipset's, the VRM's and
//! the water's temperatures, the extra headers' speeds, the flow, the
//! processor's current and voltage, under `ec/asus/<kind>/<what>`. On every
//! other board there is no source at all, and on a listed board with the
//! switch off the source offers nothing and has no module loaded - the EC's
//! ports `0x62` and `0x66` are not touched either way.
//!
//! # The switch
//!
//! Read from the configuration in force before every pass
//! ([`SensorSource::changed`]): switched on, the next pass loads the module
//! and offers the sensors; switched off, it drops the module and offers
//! none, so a curve on one of them falls to its output's failure behaviour
//! (ADR-0025). Changing it takes the right to manage
//! (`ONLY_MANAGE_MAY` in `crates/hwcockpitd/src/ipc/handlers/config.rs`).
//!
//! # What is said
//!
//! `system.info` carries [`Status`]: listed or not, and what the source does
//! now - `unlisted`, `off`, `reading`, `no_driver`, `stopped` with its
//! reason. A change makes the service say `system.changed`.
//!
//! # Read only, and never the emergency rule's source
//!
//! This implements `SensorSource` and not `Backend`: nothing here drives a
//! fan. The emergency rule's source is the processor's own (ADR-0020); the
//! EC's processor temperature is a second one beside it, and `waited_for`
//! stays at its default.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use hwcockpit_engine::backend::{
    BackendError, Inventory, Readings, SensorDescriptor, SensorSource,
};
use hwcockpit_engine::model::{SensorId, SensorKind, SensorValue};
use hwcockpit_hw::HwError;
use hwcockpit_hw::motherboard::asus_ec::{self, Board, Ec, EcError, Kind, Stop, Values};
use hwcockpit_hw::motherboard::bus_lock::DEFAULT_TIMEOUT;
use hwcockpit_ipc::EmbeddedController;
use tracing::{info, warn};

use crate::settings::Settings;

/// Prefix of this source's identifiers.
pub(crate) const PREFIX: &str = "ec/asus";

/// What `system.info` says of the EC, shared between the source and the
/// protocol.
#[derive(Debug, Clone, Default)]
pub(crate) struct Status {
    inner: Arc<RwLock<Option<EmbeddedController>>>,
    /// Counts the changes since the start, so that a connection can tell its
    /// window that `system.info` says something new.
    changes: Arc<AtomicU64>,
}

impl Status {
    /// As `system.info` says it; `None` in a recovery run.
    pub(crate) fn get(&self) -> Option<EmbeddedController> {
        self.inner
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// How many times it changed since the start.
    pub(crate) fn changes(&self) -> u64 {
        self.changes.load(Ordering::Acquire)
    }

    fn set(&self, said: EmbeddedController) {
        let mut kept = self.inner.write().unwrap_or_else(PoisonError::into_inner);
        if kept.as_ref() != Some(&said) {
            *kept = Some(said);
            self.changes.fetch_add(1, Ordering::AcqRel);
        }
    }

    fn unlisted(&self) {
        self.set(EmbeddedController {
            listed: false,
            model: None,
            state: "unlisted".to_owned(),
            reason: None,
            prefix: None,
        });
    }

    fn listed(&self, board: &Board, state: &str, reason: Option<&str>) {
        self.set(EmbeddedController {
            listed: true,
            model: Some(board.model().to_owned()),
            state: state.to_owned(),
            reason: reason.map(str::to_owned),
            prefix: Some(PREFIX.to_owned()),
        });
    }
}

/// An EC as this source reads it: [`Ec`], or a constructed one in a test.
pub(crate) trait Reader: Send {
    /// One cycle.
    fn read(&mut self) -> Result<Values, EcError>;
    /// Why it is not read any more, where it is not.
    fn stopped(&self) -> Option<Stop>;
}

impl Reader for Ec {
    fn read(&mut self) -> Result<Values, EcError> {
        Ec::read(self, DEFAULT_TIMEOUT)
    }

    fn stopped(&self) -> Option<Stop> {
        Ec::stopped(self)
    }
}

/// Opens the EC of a listed board: loads the module, sends nothing.
pub(crate) type Opener = Box<dyn FnMut(&Board) -> Result<Box<dyn Reader>, String> + Send>;

/// The switch, as the configuration in force says it.
pub(crate) type Switch = Box<dyn FnMut() -> bool + Send>;

/// What the start found: what `system.info` says, and the source where the
/// board is listed.
pub(crate) struct Opened {
    pub(crate) status: Status,
    pub(crate) source: Option<EmbeddedSource>,
}

/// Looks the board up in the EC table (ADR-0181). Touches no hardware: on a
/// listed board the source is built and loads the module only once the
/// switch is on; on any other board there is no source.
pub(crate) fn open(
    board: Option<&hwcockpit_ipc::BoardInfo>,
    driver_usable: bool,
    settings: &Settings,
) -> Opened {
    let status = Status::default();
    let maker = board.and_then(|board| board.maker.as_deref());
    let product = board.and_then(|board| board.product.as_deref());
    let Some(listed) = asus_ec::listed(maker, product) else {
        info!("the board has no embedded controller map - its ports are never touched (ADR-0181)");
        status.unlisted();
        return Opened {
            status,
            source: None,
        };
    };
    info!(
        model = listed.model(),
        family = listed.family().code(),
        sensors = listed.sensors().len(),
        on = settings.current().general.embedded_controller,
        "the board's embedded controller is mapped; read only while switched on (ADR-0181)"
    );
    let switch = following(settings.clone());
    let open: Opener = Box::new(move |board: &Board| {
        if !driver_usable {
            return Err("the driver is not usable".to_owned());
        }
        let library = hwcockpit_hw::pawnio::Library::shared().map_err(|error| error.to_string())?;
        Ec::open(library, board.clone())
            .map(|ec| Box::new(ec) as Box<dyn Reader>)
            .map_err(|error| error.to_string())
    });
    let source = EmbeddedSource::new(listed, switch, open, status.clone());
    Opened {
        status,
        source: Some(source),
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
                let on = settings.current().general.embedded_controller;
                seen = Some((revision, on));
                on
            }
        }
    })
}

/// The kind the engine knows for one of the EC's.
fn kind_of(kind: Kind) -> SensorKind {
    match kind {
        Kind::Temperature => SensorKind::Temperature,
        Kind::Speed => SensorKind::Speed,
        Kind::Voltage => SensorKind::Voltage,
        Kind::Current => SensorKind::Current,
        Kind::Flow => SensorKind::Flow,
        Kind::Count => SensorKind::Count,
    }
}

/// The identifier of a sensor: `ec/asus/temp/vrm`.
pub(crate) fn sensor_id(key: &str) -> String {
    format!("{PREFIX}/{key}")
}

/// The EC of a listed board, as a source of its own (ADR-0181).
pub(crate) struct EmbeddedSource {
    board: Board,
    /// The board's sensors with their identifiers, in the order the EC's
    /// values come.
    sensors: Vec<(SensorId, asus_ec::Sensor)>,
    switch: Switch,
    open: Opener,
    reader: Option<Box<dyn Reader>>,
    /// The switch as the last enumeration found it.
    enumerated: Option<bool>,
    status: Status,
    /// Whether the last pass failed - to log a change once, not every pass.
    failing: bool,
    /// Whether a bank other than 0 was said already.
    told_bank: bool,
}

impl EmbeddedSource {
    pub(crate) fn new(board: Board, switch: Switch, open: Opener, status: Status) -> Self {
        let sensors = board
            .sensors()
            .into_iter()
            .filter_map(|sensor| {
                SensorId::new(sensor_id(sensor.key))
                    .ok()
                    .map(|id| (id, sensor))
            })
            .collect();
        status.listed(&board, "off", None);
        Self {
            board,
            sensors,
            switch,
            open,
            reader: None,
            enumerated: None,
            status,
            failing: false,
            told_bank: false,
        }
    }

    fn say_stopped(&self, stop: Stop) {
        self.status
            .listed(&self.board, "stopped", Some(stop.code()));
    }
}

impl SensorSource for EmbeddedSource {
    fn id(&self) -> &str {
        PREFIX
    }

    fn changed(&mut self) -> bool {
        let on = (self.switch)();
        self.enumerated != Some(on)
    }

    fn enumerate(&mut self) -> Result<Inventory, BackendError> {
        let on = (self.switch)();
        let switched = self.enumerated.is_some_and(|before| before != on);
        self.enumerated = Some(on);
        if !on {
            if self.reader.take().is_some() || switched {
                info!("the embedded controller is switched off - no longer read (ADR-0181)");
            }
            self.status.listed(&self.board, "off", None);
            return Ok(Inventory::default());
        }
        if self.reader.is_none() {
            match (self.open)(&self.board) {
                Ok(reader) => {
                    info!(
                        model = self.board.model(),
                        "the embedded controller is switched on - read from now on (ADR-0181)"
                    );
                    self.failing = false;
                    self.told_bank = false;
                    self.reader = Some(reader);
                }
                Err(problem) => {
                    warn!(
                        problem,
                        "the embedded controller is switched on and cannot be read"
                    );
                    self.status.listed(&self.board, "no_driver", None);
                    return Ok(Inventory::default());
                }
            }
        }
        match self.reader.as_ref().and_then(|reader| reader.stopped()) {
            Some(stop) => self.say_stopped(stop),
            None => self.status.listed(&self.board, "reading", None),
        }
        Ok(Inventory {
            sensors: self
                .sensors
                .iter()
                .map(|(id, sensor)| SensorDescriptor {
                    id: id.clone(),
                    kind: kind_of(sensor.kind),
                    name: sensor.name.to_owned(),
                    wiring: None,
                })
                .collect(),
            controls: Vec::new(),
        })
    }

    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
        let Some(reader) = self.reader.as_mut() else {
            return Ok(());
        };
        let outcome = reader.read();
        let stopped = reader.stopped();
        match outcome {
            Ok(values) => {
                if self.failing {
                    self.failing = false;
                    info!("the embedded controller is read again");
                }
                if values.found_bank != 0 && !self.told_bank {
                    self.told_bank = true;
                    warn!(
                        bank = values.found_bank,
                        "the embedded controller was found on another bank - somebody else \
                         was using it, and a race with the firmware is possible (ADR-0181)"
                    );
                }
                for ((id, _), value) in self.sensors.iter().zip(values.values) {
                    let value = value.map_or_else(SensorValue::unavailable, SensorValue::valid);
                    out.set(id.clone(), value);
                }
                Ok(())
            }
            Err(EcError::Lock(error)) => Err(match error {
                HwError::BusBusy { mutex, waited_ms } => {
                    BackendError::Busy(format!("{mutex} held for {waited_ms} ms"))
                }
                other => BackendError::Access(other.to_string()),
            }),
            Err(error) => {
                if !self.failing {
                    self.failing = true;
                    warn!(problem = %error, "the embedded controller could not be read");
                }
                if let Some(stop) = stopped
                    && !matches!(error, EcError::Stopped(_))
                {
                    warn!(
                        reason = stop.code(),
                        "the embedded controller is not read any more in this run (ADR-0181)"
                    );
                    self.say_stopped(stop);
                }
                Err(BackendError::Access(error.to_string()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Mutex;
    use std::sync::atomic::AtomicBool;

    use hwcockpit_hw::motherboard::asus_ec::Fault;

    fn hero() -> Board {
        asus_ec::listed(
            Some("ASUSTeK COMPUTER INC."),
            Some("ROG CROSSHAIR VIII HERO"),
        )
        .expect("listed")
    }

    /// What the constructed reader is asked, and what it answers.
    #[derive(Default)]
    struct Script {
        opened: u32,
        reads: u32,
        answers: Vec<Result<Values, EcError>>,
        stop: Option<Stop>,
    }

    struct Scripted(Arc<Mutex<Script>>);

    impl Reader for Scripted {
        fn read(&mut self) -> Result<Values, EcError> {
            let mut script = self.0.lock().expect("not poisoned");
            script.reads += 1;
            if script.answers.is_empty() {
                return Err(EcError::Failed(Fault::NoAnswer(asus_ec::Stage::Output)));
            }
            script.answers.remove(0)
        }

        fn stopped(&self) -> Option<Stop> {
            self.0.lock().expect("not poisoned").stop
        }
    }

    fn source(on: &Arc<AtomicBool>, script: &Arc<Mutex<Script>>) -> (EmbeddedSource, Status) {
        let status = Status::default();
        let switch_on = Arc::clone(on);
        let switch: Switch = Box::new(move || switch_on.load(Ordering::SeqCst));
        let shared = Arc::clone(script);
        let open: Opener = Box::new(move |_board: &Board| {
            shared.lock().expect("not poisoned").opened += 1;
            Ok(Box::new(Scripted(Arc::clone(&shared))) as Box<dyn Reader>)
        });
        (
            EmbeddedSource::new(hero(), switch, open, status.clone()),
            status,
        )
    }

    fn twelve(value: f64) -> Values {
        Values {
            values: vec![Some(value); 12],
            found_bank: 0,
        }
    }

    /// The identifiers by what is measured, under `ec/asus`.
    #[test]
    fn the_sensors_are_named_by_what_they_measure() {
        assert_eq!(sensor_id("temp/vrm"), "ec/asus/temp/vrm");
        let on = Arc::new(AtomicBool::new(true));
        let script = Arc::new(Mutex::new(Script::default()));
        let (mut source, _) = source(&on, &script);
        let inventory = source.enumerate().expect("an inventory");
        let ids: Vec<&str> = inventory
            .sensors
            .iter()
            .map(|sensor| sensor.id.as_str())
            .collect();
        assert!(ids.contains(&"ec/asus/temp/water-in"));
        assert!(ids.contains(&"ec/asus/flow/water"));
        assert!(ids.contains(&"ec/asus/current/cpu"));
        assert!(ids.iter().all(|id| id.starts_with("ec/asus/")));
        assert!(!ids.iter().any(|id| id.starts_with("cpu/")));
        let flow = inventory
            .sensors
            .iter()
            .find(|sensor| sensor.id.as_str() == "ec/asus/flow/water")
            .expect("a flow");
        assert_eq!(flow.kind, SensorKind::Flow);
        assert!(!source.waited_for(), "never the emergency rule's source");
    }

    /// Switched off, nothing is opened, offered or read; switched on, the
    /// next pass opens it and offers the sensors; off again, it lets go.
    #[test]
    fn the_switch_decides_whether_the_ec_is_touched() {
        let on = Arc::new(AtomicBool::new(false));
        let script = Arc::new(Mutex::new(Script::default()));
        let (mut source, status) = source(&on, &script);
        assert_eq!(status.get().expect("said").state, "off");

        assert!(source.changed(), "never enumerated");
        assert_eq!(
            source.enumerate().expect("nothing").sensors,
            [] as [SensorDescriptor; 0]
        );
        let mut out = Readings::new();
        source.read(&mut out).expect("nothing to read");
        assert!(!source.changed());
        {
            let script = script.lock().expect("not poisoned");
            assert_eq!(script.opened, 0, "the module is not loaded while off");
            assert_eq!(script.reads, 0);
        }
        let said = status.get().expect("said");
        assert!(said.listed);
        assert_eq!(said.model.as_deref(), Some("ROG_CROSSHAIR_VIII_HERO"));
        assert_eq!(said.prefix.as_deref(), Some("ec/asus"));

        on.store(true, Ordering::SeqCst);
        script
            .lock()
            .expect("not poisoned")
            .answers
            .push(Ok(twelve(40.0)));
        assert!(source.changed());
        assert_eq!(source.enumerate().expect("sensors").sensors.len(), 12);
        assert_eq!(status.get().expect("said").state, "reading");
        let mut out = Readings::new();
        source.read(&mut out).expect("a reading");
        let vrm = SensorId::new("ec/asus/temp/vrm").expect("an id");
        assert_eq!(out.get(&vrm).and_then(SensorValue::as_valid), Some(40.0));

        let changes = status.changes();
        on.store(false, Ordering::SeqCst);
        assert!(source.changed());
        assert_eq!(
            source.enumerate().expect("nothing").sensors,
            [] as [SensorDescriptor; 0]
        );
        assert_eq!(status.get().expect("said").state, "off");
        assert!(status.changes() > changes, "system.changed is said");
        source.read(&mut Readings::new()).expect("nothing to read");
        let script = script.lock().expect("not poisoned");
        assert_eq!(script.opened, 1);
        assert_eq!(script.reads, 1, "nothing read once off");
    }

    /// A failed cycle is a missing reading, not the last value; a reader
    /// that stopped says so in `system.info`.
    #[test]
    fn a_failed_cycle_is_missing_and_a_stop_is_said() {
        let on = Arc::new(AtomicBool::new(true));
        let script = Arc::new(Mutex::new(Script::default()));
        let (mut source, status) = source(&on, &script);
        source.enumerate().expect("sensors");
        script
            .lock()
            .expect("not poisoned")
            .answers
            .push(Ok(twelve(40.0)));
        source.read(&mut Readings::new()).expect("a reading");

        let mut out = Readings::new();
        assert!(source.read(&mut out).is_err());
        let vrm = SensorId::new("ec/asus/temp/vrm").expect("an id");
        assert_eq!(
            out.get(&vrm),
            None,
            "nothing set: the sampler marks it missing"
        );

        script.lock().expect("not poisoned").stop = Some(Stop::NoAnswer);
        assert!(source.read(&mut Readings::new()).is_err());
        let said = status.get().expect("said");
        assert_eq!(said.state, "stopped");
        assert_eq!(said.reason.as_deref(), Some("no_answer"));
    }

    /// A blank value is a missing reading.
    #[test]
    fn a_blank_value_is_missing() {
        let on = Arc::new(AtomicBool::new(true));
        let script = Arc::new(Mutex::new(Script::default()));
        let (mut source, _) = source(&on, &script);
        source.enumerate().expect("sensors");
        let mut values = twelve(30.0);
        values.values[3] = None;
        script
            .lock()
            .expect("not poisoned")
            .answers
            .push(Ok(values));
        let mut out = Readings::new();
        source.read(&mut out).expect("a reading");
        let t_sensor = SensorId::new("ec/asus/temp/t-sensor").expect("an id");
        assert_eq!(
            out.get(&t_sensor).map(|value| value.status),
            Some(hwcockpit_engine::model::SensorStatus::Unavailable)
        );
    }

    /// A module that cannot be loaded leaves nothing offered, and says why.
    #[test]
    fn without_the_driver_nothing_is_offered() {
        let status = Status::default();
        let switch: Switch = Box::new(|| true);
        let open: Opener = Box::new(|_board: &Board| Err("no driver".to_owned()));
        let mut source = EmbeddedSource::new(hero(), switch, open, status.clone());
        assert_eq!(
            source.enumerate().expect("nothing").sensors,
            [] as [SensorDescriptor; 0]
        );
        assert_eq!(status.get().expect("said").state, "no_driver");
    }

    /// An unlisted board has no source, and the window learns it is not
    /// listed - whatever the switch says.
    #[test]
    fn an_unlisted_board_has_no_source() {
        let scratch = crate::testing::Scratch::new();
        let mut config = hwcockpit_config::Config::default();
        config.general.embedded_controller = true;
        let settings = Settings::new(crate::settings::Store::at(scratch.path()), config);
        let board = hwcockpit_ipc::BoardInfo {
            maker: Some("ASUSTeK COMPUTER INC.".to_owned()),
            product: Some("P8Z77-I DELUXE".to_owned()),
        };
        let opened = open(Some(&board), true, &settings);
        assert!(opened.source.is_none());
        let said = opened.status.get().expect("said");
        assert!(!said.listed);
        assert_eq!(said.state, "unlisted");
        assert!(said.prefix.is_none());

        let none = open(None, true, &settings);
        assert!(none.source.is_none());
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
            .amend("test", |config| config.general.embedded_controller = true)
            .expect("stored");
        assert!(switch());
    }
}
