// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Source:  LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>)
//          LibreHardwareMonitorLib/Hardware/Storage/StorageDevice.cs
//            - UpdatePerformanceSensors(), lines 397-448: the activity as
//              100 % less the idle time's share, the rates from the bytes
//            - PerformanceValue, lines 500-522: a share above 100 % cut to
//              100
//          (ADR-0216; [`rates`])

//! The drives as a backend (F-034, ADR-0033).
//!
//! Sensors per drive and no controls: there is nothing to set on a drive,
//! and this service would not set it if there were. Which sensors, and in
//! which order, is [`SENSORS`].
//!
//! # What a drive is doing (ADR-0216)
//!
//! Three more sensors per drive, read every cycle: its activity in percent
//! and its read and write rates in bytes a second. They are the difference
//! of two of Windows' counters (`hwcockpit_hw::storage::counters`), so the
//! first cycle has none, and a reading where a counter went backwards has
//! none either. A hard disk is counted only while Windows says it runs, as
//! it is read; asleep, its three have no value. Not a curve source: the
//! curve editor offers temperatures alone (ADR-0022).
//!
//! # Two speeds
//!
//! The temperature is read every cycle - it is the one number that changes
//! in seconds, and a curve may follow it. Everything else, the health page
//! with the life and the counters, is read once a minute: operating hours
//! do not change between two cycles, and a health read is the heavier call
//! (ADR-0033).
//!
//! # What the protocol gets
//!
//! Beside the sensors every drive keeps a table of what it said about
//! itself. That table is no sensor - it is thirty rows read once a minute -
//! so it is published here for `storage.list` to hand out, rather than sent
//! in every frame. The letters that sit on a drive and how full they are go
//! the same way and at the same beat (ADR-0149): read again once a minute,
//! published with the table, and no sensor - a card's figure, nothing a
//! curve can follow (ADR-0042).
//!
//! # A hard disk is not woken (ADR-0166)
//!
//! Before a hard disk is read - in full once a minute, its temperature every
//! cycle - Windows is asked whether it is running (`storage::awake`). Only
//! where it says so is the disk read. Asleep, it keeps the table and the
//! readings of the last time it ran, `asleep_since` says since when, and its
//! temperature is not valid. Where Windows cannot say, it is not read at all
//! and its page says why (`asleep_protected`). A drive that does not spin is
//! not asked.
//!
//! A hard disk asleep when the service starts offers no sensors until the
//! drives are looked at again: which sensors a drive has is found by reading
//! it, and that is what it is spared.
//!
//! # Drives that come and go
//!
//! The drives are looked at when the source is enumerated - at the start,
//! after a wake, at a rescan - and in between whenever the set of disks
//! changed: [`SensorSource::changed`] asks Windows every [`LOOK_EVERY`] for
//! the disk interfaces present (`hwcockpit_hw::storage::present`), which opens
//! no drive, and asks for an enumeration when one came or went, the way the
//! USB devices do (`crate::usb`). A drive that stays keeps its place and its
//! identifiers ([`crate::slots::Slots`]); one that went leaves the layout and
//! `storage.list`; one that came is offered from the next pass. A rescan,
//! which hands every fan back first, is not needed for it.
//!
//! Such a look looks at the drives that stayed as well. A hard disk among them
//! that sleeps is not opened for it: it is handed back as it was, with the
//! table and the readings of the last time it ran
//! (`hwcockpit_hw::storage::list_sparing`, ADR-0166).
//!
//! # A card put in or taken out
//!
//! A card put into a reader, or taken out, leaves the disk's interface as it
//! was, so the set of disks does not show it. At the same beat, therefore,
//! every drive whose descriptor says its medium can be taken out, and whose
//! last look said whether a medium is in it, is asked again
//! (`hwcockpit_hw::storage::medium_now`) - on a handle opened for queries
//! alone, and not where it counts as a hard disk that Windows does not say
//! runs (ADR-0166). An answer other than the one the look kept is a change,
//! and the look that follows reads the drive afresh: its partitions and
//! letters with the card, its "no medium" without. A drive that is not
//! removable is never asked, and an answer that says neither is no news.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use hwcockpit_config::Anchor;
use hwcockpit_engine::backend::{
    BackendError, Inventory, Readings, SensorDescriptor, SensorSource,
};
use hwcockpit_engine::model::{SensorId, SensorKind, SensorValue};
use hwcockpit_hw::HwError;
use hwcockpit_hw::storage::{
    self, Awake, Bus, Counters, Drive, Health, Kind, Listed, Mounted, Quantity, Style, Unreadable,
};
use hwcockpit_ipc::{DriveAttribute, DriveInfo, DriveJudged, DrivePartition, DriveVolume};
use tracing::{debug, info, warn};

use crate::slots::{Anchors, Slots};

/// How often the health of a drive is read in full.
const FULL_EVERY: Duration = Duration::from_secs(60);

/// How often the set of disks is asked for between enumerations.
///
/// As often as the USB devices are listed (`crate::usb::LOOK_EVERY`), and for
/// the same reason: a stick plugged in is seen within this. The question opens
/// no drive and takes the Plug and Play manager a moment, so nothing speaks
/// for asking less often. A card put into a reader is seen within the same:
/// the readers are asked about their medium at this beat as well, which
/// opens a handle for queries alone on each of them and on nothing else.
pub(crate) const LOOK_EVERY: Duration = Duration::from_secs(5);

/// Seconds in an hour, for the power-on time.
const HOUR: f64 = 3600.0;

/// What this backend offers per drive, in frame order: the identifier's last
/// part, the kind, and what it is called.
///
/// The eight sensors an NVMe drive may keep beside its composite follow,
/// each under the number the drive gives it, and are offered where the drive
/// reports them: every cycle where the storage stack's query answers for the
/// composite, which answers for them in the same breath, and otherwise with
/// the health page, once a minute ([`FULL_EVERY`]). The three of what the
/// drive is doing come last, from [`ACTIVITY`] on (ADR-0216).
const SENSORS: [(&str, SensorKind, &str); 19] = [
    ("temp/composite", SensorKind::Temperature, "Temperature"),
    ("load/life", SensorKind::Load, "Life Left"),
    ("load/spare", SensorKind::Load, "Spare Left"),
    ("data/written", SensorKind::Data, "Data Written"),
    ("data/read", SensorKind::Data, "Data Read"),
    ("duration/power-on", SensorKind::Duration, "Power On Time"),
    ("count/power-cycles", SensorKind::Count, "Power Cycles"),
    ("count/errors", SensorKind::Count, "Errors"),
    (
        "temp/sensor-1",
        SensorKind::Temperature,
        "Temperature Sensor 1",
    ),
    (
        "temp/sensor-2",
        SensorKind::Temperature,
        "Temperature Sensor 2",
    ),
    (
        "temp/sensor-3",
        SensorKind::Temperature,
        "Temperature Sensor 3",
    ),
    (
        "temp/sensor-4",
        SensorKind::Temperature,
        "Temperature Sensor 4",
    ),
    (
        "temp/sensor-5",
        SensorKind::Temperature,
        "Temperature Sensor 5",
    ),
    (
        "temp/sensor-6",
        SensorKind::Temperature,
        "Temperature Sensor 6",
    ),
    (
        "temp/sensor-7",
        SensorKind::Temperature,
        "Temperature Sensor 7",
    ),
    (
        "temp/sensor-8",
        SensorKind::Temperature,
        "Temperature Sensor 8",
    ),
    ("load/activity", SensorKind::Load, "Activity"),
    ("throughput/read", SensorKind::Throughput, "Read Rate"),
    ("throughput/write", SensorKind::Throughput, "Write Rate"),
];

/// Where the numbered sensors begin in [`SENSORS`]: sensor one's place.
const NUMBERED: usize = 8;

/// Where the three of what the drive is doing begin in [`SENSORS`]: the
/// activity, then the read and the write rate (ADR-0216). Everything before
/// it is read from the drive itself.
const ACTIVITY: usize = 16;

/// Which of [`SENSORS`] the quick reading fills.
const TEMPERATURE: usize = 0;

/// Where this backend's identifiers begin.
const PREFIX: &str = "storage";

/// What the drives last said about themselves, for the protocol to read.
///
/// Written by the control loop once a minute, read by whichever connection
/// asks. Cloning it is cheap: it is a handle to the one list.
#[derive(Debug, Clone, Default)]
pub(crate) struct Drives(Arc<Mutex<Vec<DriveInfo>>>);

impl Drives {
    /// The drives, as the protocol describes them.
    pub(crate) fn list(&self) -> Vec<DriveInfo> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// What `look` makes of the drives as they stand, without a copy of
    /// them: for the control loop, which asks every pass where the drives'
    /// emergency rules lie (`crate::emergency::Devices`, ADR-0253).
    pub(crate) fn with<R>(&self, look: impl FnOnce(&[DriveInfo]) -> R) -> R {
        look(&self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Drives as a reading would have published them, for the tests of
    /// what the protocol makes of them.
    #[cfg(test)]
    pub(crate) fn holding(drives: Vec<DriveInfo>) -> Self {
        let held = Self::default();
        held.publish(drives);
        held
    }

    /// Publishes what a reading found.
    fn publish(&self, drives: Vec<DriveInfo>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = drives;
    }
}

/// What the service keeps about its drives, in one value.
///
/// Two handles and what the configuration had written down when the
/// service started: the backend takes them at its start, and the loop and
/// the protocol read from them afterwards.
#[derive(Debug, Clone, Default)]
pub(crate) struct Kept {
    /// What the drives last said about themselves, for `storage.list`.
    pub(crate) drives: Drives,
    /// The places they hold, for the configuration to keep (ADR-0033).
    pub(crate) anchors: Anchors,
    /// The places a previous run wrote down, as the configuration has them.
    pub(crate) stored: Vec<Anchor>,
}

impl Kept {
    /// What a previous run wrote down about the drives, with the handle
    /// this one publishes its places through.
    pub(crate) fn following(kept: &crate::places::KeptPlaces, anchors: Anchors) -> Self {
        Self {
            stored: kept.places().drives,
            anchors,
            ..Self::default()
        }
    }
}

/// The way to the drives: Windows, or made-up drives in a test.
///
/// Everything this source asks of a drive goes through here, so a test can
/// say which of it opened one.
pub(crate) trait Disks: Send {
    /// The disks present, by the path of each one's device interface. Opens
    /// no drive (`hwcockpit_hw::storage::present`).
    fn present(&mut self) -> Result<Vec<String>, HwError>;
    /// The drives, sparing the sleeping hard disks among `known`
    /// (`hwcockpit_hw::storage::list_sparing`).
    fn list(&mut self, known: &[Drive]) -> Vec<Listed>;
    /// Whether one may be read now without waking it.
    fn awake(&self, drive: &Drive) -> Awake;
    /// Whether a medium is in it now, for a drive whose medium can be taken
    /// out (`hwcockpit_hw::storage::medium_now`).
    fn medium(&self, drive: &Drive) -> Option<bool>;
    /// Its health, read in full.
    fn health(&self, drive: &Drive) -> Result<Health, Unreadable>;
    /// Its temperature, with the sensors beside the composite.
    fn temperatures(&self, drive: &Drive) -> Option<(f64, Vec<(u8, f64)>)>;
    /// Its counters since it appeared (`hwcockpit_hw::storage::counters`).
    fn counters(&self, drive: &Drive) -> Option<Counters>;
    /// Every letter of the machine, sparing the drives in `sparing`.
    fn mounted(&self, sparing: &[u32]) -> Vec<Mounted>;
}

/// Windows' drives.
struct Machine;

impl Disks for Machine {
    fn present(&mut self) -> Result<Vec<String>, HwError> {
        storage::present()
    }

    fn list(&mut self, known: &[Drive]) -> Vec<Listed> {
        storage::list_sparing(known)
    }

    fn awake(&self, drive: &Drive) -> Awake {
        storage::awake(drive)
    }

    fn medium(&self, drive: &Drive) -> Option<bool> {
        storage::medium_now(drive)
    }

    fn health(&self, drive: &Drive) -> Result<Health, Unreadable> {
        storage::health(drive)
    }

    fn temperatures(&self, drive: &Drive) -> Option<(f64, Vec<(u8, f64)>)> {
        storage::temperatures(drive)
    }

    fn counters(&self, drive: &Drive) -> Option<Counters> {
        storage::counters(drive)
    }

    fn mounted(&self, sparing: &[u32]) -> Vec<Mounted> {
        storage::mounted(sparing)
    }
}

/// The drives of this machine.
pub(crate) struct StorageBackend {
    /// The way to them.
    disks: Box<dyn Disks>,
    /// One per drive, in the order Windows numbers them.
    drives: Vec<Tracked>,
    /// Which drive holds which place in the identifiers, by the digest of its
    /// serial number (ADR-0033; `crate::slots`).
    slots: Slots,
    /// Where the tables go for the protocol.
    published: Drives,
    /// Where the places go, for the configuration to keep.
    anchors: Anchors,
    /// When the health was last read in full; `None` before the first time.
    full_at: Option<Instant>,
    /// The disk interfaces at the last look, sorted, to notice one coming or
    /// going; `None` where Windows did not list them.
    seen: Option<Vec<String>>,
    /// When the set of disks was last asked for.
    looked: Instant,
    /// How often it is asked for: [`LOOK_EVERY`], shorter in a test.
    look_every: Duration,
}

/// One drive, and what is known about it.
struct Tracked {
    /// The drive itself.
    drive: Drive,
    /// The place it holds in the identifiers ([`crate::slots::Slots`]).
    slot: u32,
    /// The sensors offered for it: which of [`SENSORS`], and its identifier.
    offered: Vec<(usize, SensorId)>,
    /// The last value of each of [`SENSORS`], whether offered or not.
    values: [Option<f64>; SENSORS.len()],
    /// Whether the storage stack answers about the temperature by itself.
    /// Where it does not, the temperature comes with the slow reading.
    quick: bool,
    /// Whether Windows counts what the drive does: its three sensors from
    /// [`ACTIVITY`] are offered where it does (ADR-0216).
    counting: bool,
    /// The counters of the last cycle, for the next one to take the
    /// difference from; `None` before the first and after a sleep.
    counted: Option<Counters>,
    /// What the protocol says about this drive.
    info: DriveInfo,
}

impl StorageBackend {
    /// The backend, or nothing where the machine has no drive to read.
    ///
    /// A machine always has a drive; one that answers nothing about any of
    /// them is a machine where this backend has no work, and saying so is
    /// better than adding an empty one.
    pub(crate) fn open(kept: Kept) -> Option<Self> {
        Self::over(Box::new(Machine), kept, LOOK_EVERY)
    }

    /// The backend over any drives, asking for the set of disks every
    /// `look_every`; nothing where none answers.
    pub(crate) fn over(disks: Box<dyn Disks>, kept: Kept, look_every: Duration) -> Option<Self> {
        let mut backend = Self {
            disks,
            drives: Vec::new(),
            slots: Slots::seeded(&kept.stored),
            published: kept.drives,
            anchors: kept.anchors,
            full_at: None,
            seen: None,
            looked: Instant::now(),
            look_every,
        };
        backend.look();
        (!backend.drives.is_empty()).then_some(backend)
    }

    /// Looks at the machine again: which drives there are, and what each of
    /// them answers.
    ///
    /// A drive keeps the place it held ([`Slots::of`]), so a drive that
    /// stayed keeps its identifiers whatever came or went beside it. A hard
    /// disk that sleeps is not looked at again: the look hands it back as it
    /// was, and it keeps what it had - its table, its last readings, its
    /// sensors (ADR-0166).
    fn look(&mut self) {
        self.looked = Instant::now();
        // Before the drives are listed: a disk that arrives between the two
        // is a change the next question sees, rather than one it misses.
        self.seen = self.disks.present().ok().map(sorted);
        let known: Vec<Drive> = self
            .drives
            .iter()
            .map(|tracked| tracked.drive.clone())
            .collect();
        let mut before = std::mem::take(&mut self.drives);
        let mut taken = Vec::new();
        let mut drives = Vec::new();
        for Listed { drive, spared } in self.disks.list(&known) {
            let slot = self
                .slots
                .of(drive.number, drive.fingerprint().as_deref(), &mut taken);
            let kept = spared
                .then(|| {
                    before
                        .iter()
                        .position(|tracked| tracked.drive == drive && tracked.slot == slot)
                })
                .flatten()
                .map(|at| before.swap_remove(at));
            drives.push(kept.unwrap_or_else(|| Tracked::of(drive, slot, &*self.disks)));
        }
        self.drives = drives;
        self.full_at = Some(Instant::now());
        self.publish();
    }

    /// Hands the tables to the protocol and the places to the loop.
    fn publish(&self) {
        self.published.publish(
            self.drives
                .iter()
                .map(|tracked| tracked.info.clone())
                .collect(),
        );
        self.anchors.publish(self.slots.table());
    }
}

impl Tracked {
    /// One drive, read once so that its sensors are known.
    ///
    /// A drive that says nothing at all - no temperature, no health - keeps
    /// no sensors. It is still published, with the reason it is silent:
    /// a drive nobody can read is a fact worth showing (ADR-0026).
    fn of(drive: Drive, slot: u32, disks: &dyn Disks) -> Self {
        let mut tracked = Self {
            info: describe(&drive, slot),
            offered: Vec::new(),
            values: [None; SENSORS.len()],
            quick: false,
            counting: false,
            counted: None,
            slot,
            drive,
        };
        tracked.refresh(disks);
        if tracked.running(disks) {
            let read = disks.temperatures(&tracked.drive);
            tracked.quick = read.is_some();
            if let Some((composite, _)) = read {
                tracked.values[TEMPERATURE] = Some(composite);
            }
            tracked.counted = disks.counters(&tracked.drive);
            tracked.counting = tracked.counted.is_some();
        }

        for (index, (name, _, _)) in SENSORS.iter().enumerate() {
            // The three of what the drive does have no value before a second
            // reading; they are offered wherever Windows counts.
            let offered = if index >= ACTIVITY {
                tracked.counting
            } else {
                tracked.values.get(index).is_some_and(Option::is_some)
            };
            if !offered {
                continue;
            }
            let text = format!("{}/{name}", tracked.info.prefix);
            match SensorId::new(text.clone()) {
                Ok(id) => tracked.offered.push((index, id)),
                Err(problem) => warn!(id = %text, problem = %problem, "a drive sensor was skipped"),
            }
        }
        tracked
    }

    /// Whether the drive may be read now, and what the protocol says about
    /// it where it may not (ADR-0166, which supersedes ADR-0055).
    ///
    /// Asleep, a hard disk keeps the table of the last time it ran and says
    /// since when it sleeps. Where Windows cannot name its power state, it is
    /// not read and the reason is the one ADR-0055 named,
    /// `asleep_protected` - a wrong answer has to err towards "not read".
    fn running(&mut self, disks: &dyn Disks) -> bool {
        match disks.awake(&self.drive) {
            Awake::Running => {
                self.info.asleep_since = None;
                true
            }
            Awake::Asleep => {
                self.info.asleep_since.get_or_insert_with(now);
                self.values[TEMPERATURE] = None;
                self.uncount();
                false
            }
            Awake::Unknown => {
                self.info.asleep_since = None;
                self.values[TEMPERATURE] = None;
                self.uncount();
                if self.info.attributes.is_empty() {
                    self.info.why = Some(ASLEEP_PROTECTED.to_owned());
                }
                false
            }
        }
    }

    /// Reads the health in full and remembers what it said - where the drive
    /// may be read without waking it ([`Self::running`]).
    fn refresh(&mut self, disks: &dyn Disks) {
        if !self.running(disks) {
            return;
        }
        match disks.health(&self.drive) {
            Ok(health) => {
                let values = values(&health);
                // Not the three of what the drive does: the health has none
                // of them, and the cycle keeps them.
                for (slot, value) in self.values[..ACTIVITY].iter_mut().zip(values) {
                    *slot = value;
                }
                self.info.warning = health.warning;
                self.info.critical = health.critical;
                self.info.why = None;
                self.info.read_at = Some(now());
                self.info.attributes = health.attributes.iter().map(row).collect();
                self.info.profile = health.derived.map(|derived| hwcockpit_ipc::DriveProfile {
                    name: derived.profile.to_owned(),
                    life: derived.life,
                    written: derived.written,
                    read: derived.read,
                });
                self.info.judged = health.judged.map(|judged| DriveJudged {
                    verdict: judged.verdict.code().to_owned(),
                    attribute: judged.attribute,
                });
            }
            Err(why) => {
                debug!(drive = self.drive.number, why = %why, "no health from this drive");
                for slot in &mut self.values[1..ACTIVITY] {
                    *slot = None;
                }
                self.info.why = Some(why.to_string());
                self.info.attributes.clear();
                self.info.profile = None;
                self.info.judged = None;
            }
        }
    }

    /// Puts the letters as they stand now on the drive, with how full each
    /// is, for the protocol to hand out (ADR-0149) - and on its partitions,
    /// whose letters are the same answer.
    fn remount(&mut self, mounted: &[Mounted]) {
        self.drive.remount(mounted);
        self.info.volumes = volumes(&self.drive);
        self.info.partitions = partitions(&self.drive);
    }

    /// Reads what changes between two cycles: the composite, the sensors
    /// beside it where the same query answers for them, and what the drive
    /// is doing (ADR-0216).
    fn tick(&mut self, disks: &dyn Disks) {
        // Asked once for both: a hard disk that sleeps is read for neither.
        if !(self.quick || self.counting) || !self.running(disks) {
            return;
        }
        if self.quick {
            let read = disks.temperatures(&self.drive);
            self.values[TEMPERATURE] = read.as_ref().map(|(composite, _)| *composite);
            if let Some((_, others)) = read {
                for &(sensor, celsius) in &others {
                    if let Some(slot) = numbered_slot(sensor).and_then(|at| self.values.get_mut(at))
                    {
                        *slot = Some(celsius);
                    }
                }
            }
        }
        if self.counting {
            let now = disks.counters(&self.drive);
            let rates = self
                .counted
                .zip(now)
                .and_then(|(then, now)| rates(&then, &now));
            self.values[ACTIVITY..]
                .copy_from_slice(&rates.map_or([None; 3], |rates| rates.map(Some)));
            self.counted = now;
        }
    }

    /// Forgets the counters: the three of what the drive does have no value,
    /// and the next reading starts afresh rather than over a sleep.
    fn uncount(&mut self) {
        self.counted = None;
        self.values
            .iter_mut()
            .skip(ACTIVITY)
            .for_each(|value| *value = None);
    }

    /// Writes the readings into the frame.
    fn report(&self, out: &mut Readings) {
        for (index, id) in &self.offered {
            let reading = self
                .values
                .get(*index)
                .copied()
                .flatten()
                .filter(|number| number.is_finite())
                .map_or_else(SensorValue::unavailable, SensorValue::valid);
            out.set(id.clone(), reading);
        }
    }
}

impl SensorSource for StorageBackend {
    fn id(&self) -> &str {
        PREFIX
    }

    fn enumerate(&mut self) -> Result<Inventory, BackendError> {
        self.look();
        Ok(Inventory {
            sensors: self
                .drives
                .iter()
                .flat_map(|tracked| {
                    // Every index offered is one of the table's.
                    tracked.offered.iter().filter_map(|(index, id)| {
                        let (_, kind, name) = SENSORS.get(*index)?;
                        Some(SensorDescriptor {
                            wiring: None,
                            id: id.clone(),
                            kind: *kind,
                            name: format!("Drive {} {name}", tracked.slot),
                        })
                    })
                })
                .collect(),
            controls: Vec::new(),
        })
    }

    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
        let now = Instant::now();
        let full = self
            .full_at
            .is_none_or(|at| now.duration_since(at) >= FULL_EVERY);
        if full {
            self.full_at = Some(now);
        }

        // A hard disk that sleeps is spared its letters too (ADR-0166): they
        // are not asked how full they are, and the drive keeps the ones it
        // had, as it keeps the rest of its last reading.
        let sparing: Vec<u32> = if full {
            self.drives
                .iter_mut()
                .filter_map(|tracked| {
                    (!tracked.running(&*self.disks)).then_some(tracked.drive.number)
                })
                .collect()
        } else {
            Vec::new()
        };
        // Once for all drives: a letter knows its drive, a drive does not
        // know its letters (`hwcockpit_hw::storage::mounted`).
        let mounted = full.then(|| self.disks.mounted(&sparing));

        for tracked in &mut self.drives {
            if let Some(mounted) = &mounted {
                tracked.refresh(&*self.disks);
                if !sparing.contains(&tracked.drive.number) {
                    tracked.remount(mounted);
                }
            }
            tracked.tick(&*self.disks);
            tracked.report(out);
        }

        if full {
            self.publish();
        }
        Ok(())
    }

    /// Whether a disk came or went, or a card was put in or taken out, since
    /// the last look - asked every [`LOOK_EVERY`].
    ///
    /// First the disk interfaces Windows lists now against those it listed
    /// then, for which no drive is opened. Then, where they are the same, the
    /// medium of every drive whose descriptor says it can be taken out, against
    /// what the look kept (`Drive::medium`). The template watches the same
    /// drives the same way, in a loop of its own, and looks at its drives again
    /// where an answer differs from the one before (DiskInfoToolkit,
    /// `Storage.cs`, `MediaWatchLoop()`, lines 980-1002, and
    /// `CheckForRemovableMediaStateChangesCore()`, lines 1012-1043). It counts
    /// an answer that says neither as an answer of its own (lines 1112-1143);
    /// HardwareCockpit counts it as no news, both now and at the look: a drive whose
    /// look said neither is not asked, and one that says neither now is no
    /// change - a reader that answered each time otherwise would be looked at
    /// every [`LOOK_EVERY`], and every drive with it. A question Windows does
    /// not answer is no change either.
    fn changed(&mut self) -> bool {
        if self.looked.elapsed() < self.look_every {
            return false;
        }
        self.looked = Instant::now();
        if let Ok(present) = self.disks.present()
            && Some(sorted(present)) != self.seen
        {
            info!("a disk came or went - the drives are looked at again");
            return true;
        }
        let disks = &*self.disks;
        let swapped = self.drives.iter().find(|tracked| {
            let drive = &tracked.drive;
            drive.removable
                && drive
                    .medium
                    .is_some_and(|kept| disks.medium(drive).is_some_and(|now| now != kept))
        });
        if let Some(tracked) = swapped {
            info!(
                drive = tracked.drive.number,
                "a medium was put in or taken out - the drives are looked at again"
            );
        }
        swapped.is_some()
    }
}

/// The interface paths in one order, so that two lists of the same disks
/// compare equal whatever order Windows gave them in.
fn sorted(mut paths: Vec<String>) -> Vec<String> {
    paths.sort();
    paths
}

/// What the protocol says about a drive before anything was read from it.
///
/// `prefix` carries the place the drive holds, `number` the number Windows
/// gave it this time. The two are the same on a machine nobody rebuilds,
/// and they part where a drive was taken out (see [`crate::slots::Slots`]).
fn describe(drive: &Drive, slot: u32) -> DriveInfo {
    DriveInfo {
        prefix: format!("{PREFIX}/{slot}"),
        number: drive.number,
        model: drive.model.clone(),
        serial: (!drive.serial.is_empty()).then(|| drive.serial.clone()),
        bus: bus_name(drive.bus).to_owned(),
        bytes: drive.bytes,
        removable: drive.removable,
        medium: drive.medium,
        warning: None,
        critical: None,
        why: None,
        read_at: None,
        attributes: Vec::new(),
        profile: None,
        volumes: volumes(drive),
        firmware: (!drive.firmware.is_empty()).then(|| drive.firmware.clone()),
        partition_style: drive.style.map(|style| style_name(style).to_owned()),
        partitions: partitions(drive),
        spins: drive.spins,
        asleep_since: None,
        judged: None,
    }
}

/// The letters on a drive as the protocol names them, in the order of the
/// alphabet.
///
/// Only what has a letter: a partition without one is what the card works
/// out for itself, from the drive's size and what its letters take
/// (ADR-0149).
fn volumes(drive: &Drive) -> Vec<DriveVolume> {
    let mut volumes: Vec<DriveVolume> = drive
        .partitions
        .iter()
        .filter_map(|partition| {
            Some(DriveVolume {
                letter: partition.letter?.to_string(),
                total: partition.usable,
                free: partition.free,
            })
        })
        .collect();
    volumes.sort_by(|left, right| left.letter.cmp(&right.letter));
    volumes
}

/// The partitions of a drive as the protocol names them, in the order its
/// table keeps them, each with the letter that begins on it (ADR-0042).
///
/// Number, size, kind and letter and nothing else: where a partition begins
/// is what pairs it with a letter here, and the window has no use for it.
fn partitions(drive: &Drive) -> Vec<DrivePartition> {
    drive
        .partitions
        .iter()
        .map(|partition| DrivePartition {
            number: partition.number,
            bytes: partition.bytes,
            kind: kind_name(partition.kind).to_owned(),
            letter: partition.letter.map(|letter| letter.to_string()),
        })
        .collect()
}

/// The style of a drive's table on the wire.
fn style_name(style: Style) -> &'static str {
    match style {
        Style::Mbr => "mbr",
        Style::Gpt => "gpt",
        Style::Raw => "raw",
    }
}

/// What a partition is for, on the wire - a code the window translates.
fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Data => "data",
        Kind::Efi => "efi",
        Kind::Reserved => "reserved",
        Kind::Recovery => "recovery",
        Kind::Dynamic => "dynamic",
        Kind::Extended => "extended",
        Kind::Other => "other",
    }
}

/// The values of one health reading, in the order of [`SENSORS`].
fn values(health: &Health) -> [Option<f64>; SENSORS.len()] {
    #[expect(
        clippy::cast_precision_loss,
        reason = "a double holds every count and byte count a drive can have to the exact integer"
    )]
    let number = |count: Option<u64>| count.map(|count| count as f64);
    let mut values = [None; SENSORS.len()];
    values[..NUMBERED].copy_from_slice(&[
        health.temperature,
        health.life_left,
        health.spare,
        number(health.written_bytes),
        number(health.read_bytes),
        // Seconds, whatever the span: the interface writes them as hours or
        // days (ADR-0033).
        number(health.power_on_hours).map(|hours| hours * HOUR),
        number(health.power_cycles),
        number(health.errors),
    ]);
    // Each numbered sensor in its own place, so that a drive keeping sensors
    // one and three has nothing in the second.
    for &(sensor, celsius) in &health.others {
        if let Some(slot) = numbered_slot(sensor).and_then(|at| values.get_mut(at)) {
            *slot = Some(celsius);
        }
    }
    values
}

/// Where sensor `number` - one to eight - stands in [`SENSORS`].
fn numbered_slot(number: u8) -> Option<usize> {
    usize::from(number)
        .checked_sub(1)
        .map(|index| NUMBERED + index)
        .filter(|&at| at < ACTIVITY)
}

/// What a drive did between two of its counters: its activity in percent,
/// and the bytes it read and wrote a second (ADR-0216).
///
/// The activity is 100 % less the share of the time it was idle, as the
/// template takes it (`StorageDevice.cs`, lines 421-422), and cut to 0 to
/// 100 % - the template cuts a share above 100 % (`PerformanceValue`, lines
/// 517-520), which the idle time can reach where the two counters are not
/// taken at quite the same moment. The rates are over the counters' own
/// clock, `QueryTime`, rather than the cycle's. Nothing where no time
/// passed or a counter went backwards: the drive was reset or replaced in
/// between, and a difference over that is no reading.
fn rates(then: &Counters, now: &Counters) -> Option<[f64; 3]> {
    let elapsed = now.at.checked_sub(then.at).filter(|&ticks| ticks > 0)?;
    let read = now
        .read
        .checked_sub(then.read)
        .filter(|&bytes| bytes >= 0)?;
    let written = now
        .written
        .checked_sub(then.written)
        .filter(|&bytes| bytes >= 0)?;
    let idle = now
        .idle
        .checked_sub(then.idle)
        .filter(|&ticks| ticks >= 0)?;
    #[expect(
        clippy::cast_precision_loss,
        reason = "byte counts and 100 ns ticks of a second or so, far inside what a double holds exactly"
    )]
    let (elapsed, read, written, idle) = (elapsed as f64, read as f64, written as f64, idle as f64);
    let seconds = elapsed / TICKS_PER_SECOND;
    let activity = (100.0 - 100.0 * idle / elapsed).clamp(0.0, 100.0);
    Some([activity, read / seconds, written / seconds])
}

/// `QueryTime` and `IdleTime` count in 100 nanoseconds.
const TICKS_PER_SECOND: f64 = 10_000_000.0;

/// One row of a drive's table on the wire.
fn row(attribute: &storage::Attribute) -> DriveAttribute {
    DriveAttribute {
        key: attribute.key.clone(),
        number: attribute.number,
        quantity: quantity_name(attribute.quantity).to_owned(),
        raw: attribute.raw,
        current: attribute.current,
        worst: attribute.worst,
        threshold: attribute.threshold,
    }
}

/// Name of a bus on the wire.
fn bus_name(bus: Bus) -> &'static str {
    match bus {
        Bus::Nvme => "nvme",
        Bus::Ata => "ata",
        Bus::Usb => "usb",
        Bus::Other => "other",
    }
}

/// Name of a quantity on the wire.
fn quantity_name(quantity: Quantity) -> &'static str {
    match quantity {
        Quantity::Flags => "flags",
        Quantity::Kelvin => "kelvin",
        Quantity::Percent => "percent",
        Quantity::Count => "count",
        Quantity::Hours => "hours",
        Quantity::Minutes => "minutes",
        Quantity::Seconds => "seconds",
        Quantity::Bytes => "bytes",
    }
}

/// Now, in milliseconds since the Unix epoch.
/// Why a hard disk is not read: Windows cannot say whether it is running
/// (ADR-0166; the code ADR-0055 named, which the interface translates).
const ASLEEP_PROTECTED: &str = "asleep_protected";

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::made::{Made, Plugged, health, plugged, reader, ssd, stick};
    use super::*;

    #[test]
    fn every_sensor_has_a_value_in_the_same_order() {
        let values = values(&health());

        assert_eq!(values.len(), SENSORS.len());
        assert_eq!(values[TEMPERATURE], Some(41.0));
        assert_eq!(values[1], Some(93.0), "life left");
        assert_eq!(values[3], Some(35_840_000_000.0), "written");
        assert_eq!(values[7], Some(0.0), "no errors is a reading, not a gap");
    }

    /// The sensors beside the composite stand at their numbers: sensor one
    /// and three, and nothing at two.
    #[test]
    fn the_numbered_sensors_stand_at_their_numbers() {
        let values = values(&health());
        assert_eq!(SENSORS[NUMBERED].0, "temp/sensor-1");
        assert_eq!(values[NUMBERED], Some(39.0));
        assert_eq!(values[NUMBERED + 1], None);
        assert_eq!(values[NUMBERED + 2], Some(52.0));
        assert!(values[NUMBERED + 3..].iter().all(Option::is_none));
    }

    #[test]
    fn a_power_on_time_is_seconds_however_long_it_is() {
        let values = values(&health());
        assert_eq!(values[5], Some(5_123.0 * 3600.0));
    }

    #[test]
    fn a_drive_that_keeps_no_counters_reports_gaps_rather_than_noughts() {
        let values = values(&Health {
            temperature: Some(30.0),
            ..Health::default()
        });

        assert_eq!(values[TEMPERATURE], Some(30.0));
        assert!(
            values[1..].iter().all(Option::is_none),
            "{values:?}: a drive without a life counter is not a drive at its end"
        );
    }

    #[test]
    fn a_drive_reaches_the_protocol_as_it_named_itself() {
        let info = describe(
            &Drive {
                number: 2,
                model: "WD PC SN560".to_owned(),
                serial: String::new(),
                bus: Bus::Nvme,
                bytes: Some(1_024_209_543_168),
                firmware: String::new(),
                removable: false,
                partitions: Vec::new(),
                style: None,
                spins: Some(false),
                medium: None,
            },
            2,
        );

        assert_eq!(info.prefix, "storage/2");
        assert_eq!(info.bus, "nvme");
        assert_eq!(
            info.serial, None,
            "an empty serial number is no serial number"
        );
        assert_eq!(info.attributes, Vec::new());
        assert_eq!(info.medium, None, "a fixed drive is not asked");
    }

    /// A card reader with no card in it reaches the protocol as such, for
    /// the interface to say "no medium" rather than show empty readings.
    #[test]
    fn a_card_reader_without_a_card_reaches_the_protocol_without_a_medium() {
        let info = describe(
            &Drive {
                number: 1,
                model: "Generic Mass-Storage".to_owned(),
                serial: String::new(),
                bus: Bus::Usb,
                bytes: None,
                firmware: String::new(),
                removable: true,
                partitions: Vec::new(),
                style: None,
                spins: None,
                medium: Some(false),
            },
            1,
        );

        assert!(info.removable);
        assert_eq!(info.medium, Some(false));
        assert_eq!(info.partition_style, None, "no table was read");
        assert_eq!(info.partitions, [] as [DrivePartition; 0]);
    }

    /// ADR-0042: the firmware, the table's style and every partition reach
    /// the protocol - number, size, kind and the letter that begins on it, in
    /// the order the table keeps them, and one without a letter as well. The
    /// serial number stays where it was, in `serial` for the machine's own
    /// screen, and is in none of the new fields.
    #[test]
    fn the_firmware_and_the_partitions_reach_the_protocol() {
        use hwcockpit_hw::storage::{Mounted, Partition};

        let partition = |number: u32, offset: u64, bytes: u64, kind: Kind| Partition {
            number,
            offset,
            bytes,
            kind,
            ..Partition::default()
        };
        let mut drive = Drive {
            number: 0,
            model: "WD PC SN560".to_owned(),
            serial: "5A3C_9E17_D402_0001".to_owned(),
            bus: Bus::Nvme,
            bytes: Some(1_024_209_543_168),
            firmware: "74115000".to_owned(),
            removable: false,
            partitions: vec![
                partition(1, 1 << 20, 100 << 20, Kind::Efi),
                partition(2, 101 << 20, 16 << 20, Kind::Reserved),
                partition(3, 117 << 20, 900 << 30, Kind::Data),
                partition(4, 901 << 30, 700 << 20, Kind::Recovery),
            ],
            style: Some(Style::Gpt),
            spins: Some(false),
            medium: None,
        };
        drive.remount(&[Mounted {
            letter: 'C',
            drive: 0,
            offset: 117 << 20,
            free: Some(1 << 30),
            total: Some(899 << 30),
        }]);
        let info = describe(&drive, 0);

        assert_eq!(info.firmware.as_deref(), Some("74115000"));
        assert_eq!(info.partition_style.as_deref(), Some("gpt"));
        let part = |number: u32, bytes: u64, kind: &str, letter: Option<&str>| DrivePartition {
            number,
            bytes,
            kind: kind.to_owned(),
            letter: letter.map(str::to_owned),
        };
        assert_eq!(
            info.partitions,
            [
                part(1, 100 << 20, "efi", None),
                part(2, 16 << 20, "reserved", None),
                part(3, 900 << 30, "data", Some("C")),
                part(4, 700 << 20, "recovery", None),
            ]
        );

        let mut sent = serde_json::to_value(&info).expect("a drive serialises");
        assert_eq!(
            sent["serial"], "5A3C_9E17_D402_0001",
            "as before, for the screen"
        );
        if let Some(fields) = sent.as_object_mut() {
            fields.remove("serial");
        }
        assert!(
            !sent.to_string().contains("5A3C_9E17"),
            "the serial number is in no other field: {sent}"
        );
    }

    /// A drive that names no firmware has none on the wire, and a disk with
    /// no table says so with the style and no partitions.
    #[test]
    fn no_firmware_and_no_table_are_said_as_such() {
        let info = describe(
            &Drive {
                number: 3,
                model: "Fresh disk".to_owned(),
                serial: String::new(),
                bus: Bus::Ata,
                bytes: Some(1_000),
                firmware: String::new(),
                removable: false,
                partitions: Vec::new(),
                style: Some(Style::Raw),
                spins: Some(true),
                medium: None,
            },
            3,
        );
        assert_eq!(info.firmware, None, "an empty revision is no revision");
        assert_eq!(info.partition_style.as_deref(), Some("raw"));
        assert_eq!(info.partitions, [] as [DrivePartition; 0]);
    }

    /// Every kind has its own code on the wire, and every style.
    #[test]
    fn every_kind_and_style_has_a_code_of_its_own() {
        let kinds = [
            Kind::Data,
            Kind::Efi,
            Kind::Reserved,
            Kind::Recovery,
            Kind::Dynamic,
            Kind::Extended,
            Kind::Other,
        ]
        .map(kind_name);
        let mut unique = kinds.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), kinds.len(), "{kinds:?}");
        assert_eq!(
            [Style::Mbr, Style::Gpt, Style::Raw].map(style_name),
            ["mbr", "gpt", "raw"]
        );
    }

    /// ADR-0149: the letters reach the protocol in the order of the
    /// alphabet, each with what its file system said - and a partition
    /// without a letter is not one of them.
    #[test]
    fn the_letters_on_a_drive_reach_the_protocol_with_how_full_they_are() {
        use hwcockpit_hw::storage::{Mounted, Partition};

        let partition = |number: u32, offset: u64| Partition {
            number,
            offset,
            bytes: 500,
            ..Partition::default()
        };
        let mut drive = Drive {
            number: 0,
            model: "WD PC SN560".to_owned(),
            serial: String::new(),
            bus: Bus::Nvme,
            bytes: Some(1_000),
            firmware: String::new(),
            removable: false,
            partitions: vec![partition(1, 0), partition(2, 100), partition(3, 600)],
            style: None,
            spins: Some(false),
            medium: None,
        };
        assert!(describe(&drive, 0).volumes.is_empty(), "no letter yet");

        drive.remount(&[
            Mounted {
                letter: 'D',
                drive: 0,
                offset: 600,
                free: None,
                total: None,
            },
            Mounted {
                letter: 'C',
                drive: 0,
                offset: 100,
                free: Some(120),
                total: Some(480),
            },
        ]);

        assert_eq!(
            describe(&drive, 0).volumes,
            [
                DriveVolume {
                    letter: "C".to_owned(),
                    total: Some(480),
                    free: Some(120),
                },
                DriveVolume {
                    letter: "D".to_owned(),
                    total: None,
                    free: None,
                },
            ]
        );
    }

    #[test]
    fn the_names_on_the_wire_stay_as_the_protocol_has_them() {
        assert_eq!(bus_name(Bus::Ata), "ata");
        assert_eq!(bus_name(Bus::Other), "other");
        assert_eq!(quantity_name(Quantity::Kelvin), "kelvin");
        assert_eq!(quantity_name(Quantity::Bytes), "bytes");
    }

    #[test]
    fn a_table_row_keeps_what_the_drive_said() {
        let rows: Vec<_> = health().attributes.iter().map(row).collect();

        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].key, "power-on-hours");
        assert_eq!(rows[0].quantity, "hours");
        assert_eq!(rows[0].raw, 5_123);
    }

    #[test]
    fn nothing_is_published_before_a_reading() {
        let drives = Drives::default();
        assert_eq!(drives.list(), [] as [DriveInfo; 0]);

        drives.publish(vec![DriveInfo {
            prefix: "storage/0".to_owned(),
            ..DriveInfo::default()
        }]);
        assert_eq!(drives.list().len(), 1);
    }

    /// The source over `made`, and what it publishes for `storage.list`.
    fn source(made: &Made) -> (StorageBackend, Drives) {
        let kept = Kept::default();
        let drives = kept.drives.clone();
        let backend = StorageBackend::over(Box::new(made.clone()), kept, LOOK_EVERY)
            .expect("a drive answers");
        (backend, drives)
    }

    /// Makes the next question about the set of disks due.
    fn due(backend: &mut StorageBackend) {
        backend.looked = Instant::now()
            .checked_sub(LOOK_EVERY)
            .expect("the machine has been up a while");
    }

    fn ids(inventory: &Inventory) -> Vec<String> {
        inventory
            .sensors
            .iter()
            .map(|sensor| sensor.id.as_str().to_owned())
            .collect()
    }

    fn prefixes(drives: &Drives) -> Vec<String> {
        drives
            .list()
            .into_iter()
            .map(|drive| drive.prefix)
            .collect()
    }

    /// The stick that stayed on the drives page after it was pulled out
    /// on 2026-10-21 (`docs/03-hardware/storage-memory-network.md`,
    /// section "Drives that come and go"): its sensors leave the layout,
    /// it leaves `storage.list`, and the drive that stayed keeps its
    /// identifiers.
    #[test]
    fn a_drive_pulled_out_leaves_the_layout_and_the_list() {
        let made = Made::default();
        made.plug(ssd(0, "A"));
        made.plug(Plugged {
            celsius: Some(35.0),
            ..stick(1, "S")
        });
        let (mut backend, drives) = source(&made);
        let before = backend.enumerate().expect("enumerates");
        assert!(ids(&before).contains(&"storage/1/temp/composite".to_owned()));
        assert_eq!(prefixes(&drives), ["storage/0", "storage/1"]);

        made.pull(1);
        assert!(!backend.changed(), "not asked again before its time");
        due(&mut backend);
        assert!(backend.changed(), "a disk went");
        let after = backend.enumerate().expect("enumerates");

        let stayed: Vec<String> = ids(&before)
            .into_iter()
            .filter(|id| id.starts_with("storage/0/"))
            .collect();
        assert_eq!(
            ids(&after),
            stayed,
            "the drive that stayed keeps its identifiers"
        );
        assert_eq!(prefixes(&drives), ["storage/0"]);
    }

    /// A drive plugged in after the start is offered from the next look -
    /// a stick that answers nothing is listed all the same. And a place stays
    /// with the drive that held it: another drive at the stick's number is
    /// not the stick.
    #[test]
    fn a_drive_plugged_in_after_the_start_is_offered_from_the_next_look() {
        let made = Made::default();
        made.plug(ssd(0, "A"));
        let (mut backend, drives) = source(&made);
        let first = backend.enumerate().expect("enumerates");
        assert_eq!(prefixes(&drives), ["storage/0"]);

        made.plug(stick(1, "S"));
        due(&mut backend);
        assert!(backend.changed(), "a disk came");
        let second = backend.enumerate().expect("enumerates");
        assert_eq!(
            ids(&second),
            ids(&first),
            "a stick that says nothing has no sensors"
        );
        let listed = drives.list();
        assert_eq!(prefixes(&drives), ["storage/0", "storage/1"]);
        assert_eq!(listed[1].bus, "usb");
        assert_eq!(listed[1].why.as_deref(), Some("drive_silent"));

        made.pull(1);
        made.plug(ssd(1, "B"));
        due(&mut backend);
        assert!(backend.changed(), "one went and another came");
        let third = backend.enumerate().expect("enumerates");
        assert!(ids(&third).contains(&"storage/2/temp/composite".to_owned()));
        assert!(ids(&third).contains(&"storage/0/temp/composite".to_owned()));
        assert_eq!(prefixes(&drives), ["storage/0", "storage/2"]);
    }

    /// The same disks, in whatever order Windows lists them, ask for no
    /// enumeration - and a change is not asked about before its time.
    #[test]
    fn the_same_disks_ask_for_no_look() {
        let made = Made::default();
        made.plug(ssd(0, "A"));
        made.plug(stick(1, "S"));
        let (mut backend, _drives) = source(&made);

        due(&mut backend);
        assert!(!backend.changed(), "the same disks");
        made.attached.lock().expect("lock").reverse();
        due(&mut backend);
        assert!(!backend.changed(), "the same disks in another order");

        made.pull(1);
        assert!(!backend.changed(), "asked again only every LOOK_EVERY");
        due(&mut backend);
        assert!(backend.changed());
    }

    /// Noticing a change opens no fixed drive: the question is the disk
    /// interfaces Windows lists (`Disks::present` takes no drive and hands
    /// back paths), and none of the questions that open one is asked for it.
    /// Only a drive whose medium can be taken out is asked about its medium
    /// (`a_fixed_drive_is_never_asked_about_its_medium`).
    #[test]
    fn noticing_a_change_opens_no_drive() {
        let made = Made::default();
        made.plug(ssd(0, "A"));
        let (mut backend, _drives) = source(&made);
        let opened = made.opened();

        for _ in 0..3 {
            due(&mut backend);
            assert!(!backend.changed());
        }
        made.plug(stick(1, "S"));
        due(&mut backend);
        assert!(backend.changed());

        assert_eq!(made.opened(), opened, "no drive was opened to notice it");
    }

    /// ADR-0166 through a look after a change: a hard disk that sleeps is
    /// handed back as it was - its health is not read, and it keeps its
    /// sensors and its table.
    #[test]
    fn a_sleeping_hard_disk_is_not_read_by_a_look_and_keeps_what_it_had() {
        let made = Made::default();
        made.plug(plugged(0, "H", Bus::Ata, Some(true)));
        let (mut backend, drives) = source(&made);
        let before = backend.enumerate().expect("enumerates");
        assert!(!ids(&before).is_empty(), "read while it ran");

        made.sleep(0);
        made.plug(stick(1, "S"));
        due(&mut backend);
        assert!(backend.changed());
        let reads = made.reads(0);
        let after = backend.enumerate().expect("enumerates");

        assert_eq!(made.reads(0), reads, "the sleeping disk was not read");
        assert!(ids(&before).iter().all(|id| ids(&after).contains(id)));
        let listed = drives.list();
        assert_eq!(prefixes(&drives), ["storage/0", "storage/1"]);
        assert!(
            !listed[0].attributes.is_empty(),
            "the table of the last time it ran"
        );
    }

    /// Counters a reading after `then`: the notebook's NVMe drive over the
    /// second measured on 2026-10-27
    /// (`docs/03-hardware/storage-memory-network.md`, section "Rights").
    fn a_second_later(then: Counters) -> Counters {
        Counters {
            read: then.read + 143_360,
            written: then.written + 20_480,
            idle: then.idle + 10_047_347,
            at: then.at + 10_085_763,
        }
    }

    fn counters() -> Counters {
        Counters {
            read: 423_742_563_328,
            written: 50_770_281_984,
            idle: 169_588_380_787,
            at: 134_375_713_234_042_455,
        }
    }

    /// ADR-0216: the activity is the share of the time the drive was not
    /// idle, the rates are bytes over the counters' own clock - the
    /// notebook's 0.4 % and 140 kB/s.
    #[test]
    fn what_a_drive_did_is_its_busy_share_and_its_bytes_a_second() {
        let [activity, read, written] =
            rates(&counters(), &a_second_later(counters())).expect("time passed");
        assert!((activity - 0.381).abs() < 0.001, "{activity}");
        assert!((read - 142_141.0).abs() < 1.0, "{read}");
        assert!((written - 20_306.0).abs() < 1.0, "{written}");
    }

    /// Where the idle time grew by more than the time that passed - the two
    /// counters not taken at quite the same moment - the drive was at rest,
    /// not below nought; a drive never idle is at 100 %.
    #[test]
    fn the_activity_stays_between_nought_and_a_hundred() {
        let then = counters();
        let idle_too_long = Counters {
            idle: then.idle + 11_000_000,
            ..a_second_later(then)
        };
        assert_eq!(
            rates(&then, &idle_too_long).map(|rates| rates[0]),
            Some(0.0)
        );
        let never_idle = Counters {
            idle: then.idle,
            ..a_second_later(then)
        };
        assert_eq!(rates(&then, &never_idle).map(|rates| rates[0]), Some(100.0));
    }

    /// No time passed, or a counter went backwards - the drive was reset or
    /// replaced in between: no reading rather than a nonsense one.
    #[test]
    fn a_counter_that_went_backwards_or_no_time_is_no_reading() {
        let then = counters();
        assert_eq!(rates(&then, &then), None, "no time passed");
        for backwards in [
            Counters {
                read: then.read - 1,
                ..a_second_later(then)
            },
            Counters {
                written: then.written - 1,
                ..a_second_later(then)
            },
            Counters {
                idle: then.idle - 1,
                ..a_second_later(then)
            },
            Counters {
                at: then.at - 1,
                ..then
            },
        ] {
            assert_eq!(rates(&then, &backwards), None, "{backwards:?}");
        }
    }

    fn reading(backend: &mut StorageBackend, id: &str) -> Option<f64> {
        let mut readings = Readings::new();
        backend.read(&mut readings).expect("reads");
        readings
            .get(&SensorId::new(id.to_owned()).expect("an identifier"))
            .and_then(SensorValue::as_valid)
    }

    /// ADR-0216: a drive Windows counts offers its three sensors at once,
    /// and they read from the second reading on - the first has nothing to
    /// take a difference from.
    #[test]
    fn a_drive_that_counts_offers_what_it_does_from_the_second_reading() {
        let made = Made::default();
        made.plug(ssd(0, "A"));
        made.count(0, counters());
        let (mut backend, _) = source(&made);
        let offered = ids(&backend.enumerate().expect("enumerates"));
        for id in [
            "storage/0/load/activity",
            "storage/0/throughput/read",
            "storage/0/throughput/write",
        ] {
            assert!(offered.contains(&id.to_owned()), "{id} in {offered:?}");
        }

        assert_eq!(
            reading(&mut backend, "storage/0/load/activity"),
            None,
            "the counters stood still"
        );
        made.count(0, a_second_later(counters()));
        let activity = reading(&mut backend, "storage/0/load/activity").expect("a second reading");
        assert!((activity - 0.381).abs() < 0.001, "{activity}");
    }

    /// A drive Windows does not count offers none of the three, and keeps
    /// the sensors it had.
    #[test]
    fn a_drive_that_does_not_count_offers_nothing_of_what_it_does() {
        let made = Made::default();
        made.plug(ssd(0, "A"));
        let (mut backend, _) = source(&made);
        let offered = ids(&backend.enumerate().expect("enumerates"));
        assert!(offered.contains(&"storage/0/temp/composite".to_owned()));
        assert!(
            !offered
                .iter()
                .any(|id| id.ends_with("/load/activity") || id.contains("/throughput/")),
            "{offered:?}"
        );
    }

    /// ADR-0216: a hard disk that sleeps is not asked for its counters, and its
    /// three have no value; awake again, it starts afresh.
    #[test]
    fn a_sleeping_hard_disk_is_not_counted() {
        let made = Made::default();
        made.plug(plugged(0, "H", Bus::Ata, Some(true)));
        made.count(0, counters());
        let (mut backend, _) = source(&made);
        made.count(0, a_second_later(counters()));
        assert!(
            reading(&mut backend, "storage/0/load/activity").is_some(),
            "it runs"
        );

        made.sleep(0);
        let asked = made.counted(0);
        assert_eq!(reading(&mut backend, "storage/0/load/activity"), None);
        assert_eq!(made.counted(0), asked, "the sleeping disk was not asked");
    }

    /// A card put into the reader after the start: the disk's interface
    /// stays, the reader's answer changes, and the look that follows hands
    /// `storage.list` the reader with its card. Once looked at, the same
    /// answer is no change any more.
    #[test]
    fn a_card_put_in_asks_for_a_look() {
        let made = Made::default();
        made.plug(ssd(0, "A"));
        made.plug(reader(1, "R", Some(false)));
        let (mut backend, drives) = source(&made);
        backend.enumerate().expect("enumerates");
        assert_eq!(drives.list()[1].medium, Some(false));

        made.put_in(1, Some(true));
        due(&mut backend);
        assert!(backend.changed(), "a card was put in");
        backend.enumerate().expect("enumerates");
        assert_eq!(drives.list()[1].medium, Some(true));

        due(&mut backend);
        assert!(!backend.changed(), "the card is still in");
    }

    /// The card taken out again is a change as well.
    #[test]
    fn a_card_taken_out_asks_for_a_look() {
        let made = Made::default();
        made.plug(reader(1, "R", Some(true)));
        let (mut backend, drives) = source(&made);

        made.put_in(1, Some(false));
        due(&mut backend);
        assert!(backend.changed(), "the card was taken out");
        backend.enumerate().expect("enumerates");
        assert_eq!(drives.list()[0].medium, Some(false));
    }

    /// A reader asked again with no card put in is no change, however often
    /// it is asked - and it is asked only every `LOOK_EVERY`.
    #[test]
    fn a_reader_that_stays_empty_asks_for_no_look() {
        let made = Made::default();
        made.plug(reader(1, "R", Some(false)));
        let (mut backend, _drives) = source(&made);

        for _ in 0..3 {
            due(&mut backend);
            assert!(!backend.changed(), "still no card");
        }
        assert_eq!(made.asked(), [1, 1, 1], "asked once at each beat");
        assert!(!backend.changed(), "not asked again before its time");
        assert_eq!(made.asked().len(), 3);
    }

    /// An answer that says neither is no news: not where the reader says
    /// neither now, and not where its look said neither - such a reader is
    /// not asked at all, so that a reader whose answers come and go is not
    /// looked at every `LOOK_EVERY`.
    #[test]
    fn an_answer_that_says_neither_is_no_news() {
        let made = Made::default();
        made.plug(reader(1, "R", Some(false)));
        made.plug(reader(2, "U", None));
        let (mut backend, _drives) = source(&made);

        made.put_in(1, None);
        made.put_in(2, Some(true));
        due(&mut backend);
        assert!(!backend.changed(), "neither answer is news");
        assert_eq!(
            made.asked(),
            [1],
            "the reader whose look said neither is not asked"
        );
    }

    /// Only a drive whose medium can be taken out is asked about it: an NVMe
    /// drive and a hard disk beside a reader are never asked, neither at
    /// the beat nor when the set of disks changed.
    #[test]
    fn a_fixed_drive_is_never_asked_about_its_medium() {
        let made = Made::default();
        made.plug(ssd(0, "A"));
        made.plug(plugged(2, "H", Bus::Ata, Some(true)));
        made.plug(reader(1, "R", Some(false)));
        let (mut backend, _drives) = source(&made);

        due(&mut backend);
        assert!(!backend.changed());
        made.plug(stick(3, "S"));
        due(&mut backend);
        assert!(backend.changed(), "a disk came");
        backend.enumerate().expect("enumerates");
        due(&mut backend);
        assert!(!backend.changed());

        assert_eq!(made.asked(), [1, 1], "the reader alone, at each beat");
    }
}

/// Made-up drives, for the tests of this source and of the loop that
/// writes down the places they hold.
#[cfg(test)]
pub(crate) mod made {
    use super::*;

    /// A health reading with every field, as an NVMe drive gives it.
    pub(crate) fn health() -> Health {
        Health {
            temperature: Some(41.0),
            warning: Some(80.0),
            critical: Some(85.0),
            others: vec![(1, 39.0), (3, 52.0)],
            life_left: Some(93.0),
            spare: Some(100.0),
            read_bytes: Some(25_600_000_000),
            written_bytes: Some(35_840_000_000),
            power_on_hours: Some(5_123),
            power_cycles: Some(842),
            errors: Some(0),
            attributes: vec![storage::Attribute {
                key: "power-on-hours".to_owned(),
                number: None,
                quantity: Quantity::Hours,
                raw: 5_123,
                current: None,
                worst: None,
                threshold: None,
            }],
            derived: None,
            judged: None,
        }
    }

    /// One made-up drive: the path of its disk interface, the drive, and
    /// what it answers.
    #[derive(Clone)]
    pub(crate) struct Plugged {
        pub(crate) path: String,
        pub(crate) drive: Drive,
        pub(crate) celsius: Option<f64>,
        pub(crate) health: Option<Health>,
        pub(crate) asleep: bool,
        /// What Windows counts of it now; nothing for a drive it does not
        /// count, which is every made-up drive unless a test says otherwise.
        pub(crate) counters: Option<Counters>,
    }

    /// Made-up drives, with a count of every question that opens one.
    #[derive(Clone, Default)]
    pub(crate) struct Made {
        pub(crate) attached: Arc<Mutex<Vec<Plugged>>>,
        /// Questions that open a drive in the real thing: everything but
        /// [`Disks::present`].
        opened: Arc<std::sync::atomic::AtomicUsize>,
        /// The drives whose health was read, by number, in order.
        read: Arc<Mutex<Vec<u32>>>,
        /// The drives asked about their medium, by number, in order.
        media: Arc<Mutex<Vec<u32>>>,
        /// The drives asked for their counters, by number, in order.
        counts: Arc<Mutex<Vec<u32>>>,
    }

    impl Made {
        pub(crate) fn plug(&self, plugged: Plugged) {
            self.attached.lock().expect("lock").push(plugged);
        }

        pub(crate) fn pull(&self, number: u32) {
            self.attached
                .lock()
                .expect("lock")
                .retain(|plugged| plugged.drive.number != number);
        }

        pub(crate) fn sleep(&self, number: u32) {
            for plugged in self.attached.lock().expect("lock").iter_mut() {
                if plugged.drive.number == number {
                    plugged.asleep = true;
                }
            }
        }

        /// Puts a card into drive `number`, or takes it out: what the drive
        /// answers about its medium from now on, `None` for an answer that
        /// says neither.
        pub(crate) fn put_in(&self, number: u32, medium: Option<bool>) {
            for plugged in self.attached.lock().expect("lock").iter_mut() {
                if plugged.drive.number == number {
                    plugged.drive.medium = medium;
                }
            }
        }

        /// Lets drive `number` count: what it has done from now on is
        /// `counters`.
        pub(crate) fn count(&self, number: u32, counters: Counters) {
            for plugged in self.attached.lock().expect("lock").iter_mut() {
                if plugged.drive.number == number {
                    plugged.counters = Some(counters);
                }
            }
        }

        /// How often drive `number`'s counters were asked for.
        pub(crate) fn counted(&self, number: u32) -> usize {
            self.counts
                .lock()
                .expect("lock")
                .iter()
                .filter(|asked| **asked == number)
                .count()
        }

        /// The drives asked about their medium, by number, in order.
        pub(crate) fn asked(&self) -> Vec<u32> {
            self.media.lock().expect("lock").clone()
        }

        pub(crate) fn opened(&self) -> usize {
            self.opened.load(std::sync::atomic::Ordering::SeqCst)
        }

        /// How often drive `number`'s health was read.
        pub(crate) fn reads(&self, number: u32) -> usize {
            self.read
                .lock()
                .expect("lock")
                .iter()
                .filter(|read| **read == number)
                .count()
        }

        /// The drive behind `drive`, counted as one opened.
        fn open(&self, drive: &Drive) -> Option<Plugged> {
            self.opened
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.attached
                .lock()
                .expect("lock")
                .iter()
                .find(|plugged| {
                    plugged.drive.number == drive.number && plugged.drive.serial == drive.serial
                })
                .cloned()
        }
    }

    impl Disks for Made {
        fn present(&mut self) -> Result<Vec<String>, HwError> {
            Ok(self
                .attached
                .lock()
                .expect("lock")
                .iter()
                .map(|plugged| plugged.path.clone())
                .collect())
        }

        /// As `list_sparing` does: a known hard disk that sleeps comes back
        /// as it was.
        fn list(&mut self, known: &[Drive]) -> Vec<Listed> {
            self.opened
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.attached
                .lock()
                .expect("lock")
                .iter()
                .map(|plugged| Listed {
                    drive: plugged.drive.clone(),
                    spared: plugged.asleep
                        && plugged.drive.hard_disk()
                        && known.contains(&plugged.drive),
                })
                .collect()
        }

        fn awake(&self, drive: &Drive) -> Awake {
            match self.open(drive) {
                Some(plugged) if plugged.asleep && drive.hard_disk() => Awake::Asleep,
                Some(_) => Awake::Running,
                None => Awake::Unknown,
            }
        }

        /// What the drive answers now. Asked of any drive, as the real
        /// question would be: which drives are asked is the source's choice,
        /// and that is what the tests look at.
        fn medium(&self, drive: &Drive) -> Option<bool> {
            self.media.lock().expect("lock").push(drive.number);
            self.open(drive).and_then(|plugged| plugged.drive.medium)
        }

        fn health(&self, drive: &Drive) -> Result<Health, Unreadable> {
            self.read.lock().expect("lock").push(drive.number);
            self.open(drive)
                .and_then(|plugged| plugged.health)
                .ok_or(Unreadable::Silent)
        }

        fn temperatures(&self, drive: &Drive) -> Option<(f64, Vec<(u8, f64)>)> {
            self.open(drive)
                .and_then(|plugged| plugged.celsius)
                .map(|celsius| (celsius, Vec::new()))
        }

        fn counters(&self, drive: &Drive) -> Option<Counters> {
            self.counts.lock().expect("lock").push(drive.number);
            self.open(drive).and_then(|plugged| plugged.counters)
        }

        fn mounted(&self, _sparing: &[u32]) -> Vec<Mounted> {
            self.opened
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Vec::new()
        }
    }

    pub(crate) fn plugged(number: u32, serial: &str, bus: Bus, spins: Option<bool>) -> Plugged {
        Plugged {
            path: format!("disk#{serial}"),
            drive: Drive {
                number,
                model: format!("Drive {serial}"),
                serial: serial.to_owned(),
                bus,
                bytes: Some(1_000),
                firmware: String::new(),
                removable: bus == Bus::Usb,
                partitions: Vec::new(),
                style: None,
                spins,
                medium: None,
            },
            celsius: Some(41.0),
            health: Some(health()),
            asleep: false,
            counters: None,
        }
    }

    /// An NVMe drive that answers everything.
    pub(crate) fn ssd(number: u32, serial: &str) -> Plugged {
        plugged(number, serial, Bus::Nvme, Some(false))
    }

    /// A USB stick that answers nothing: listed, with no sensors.
    pub(crate) fn stick(number: u32, serial: &str) -> Plugged {
        Plugged {
            celsius: None,
            health: None,
            ..plugged(number, serial, Bus::Usb, Some(false))
        }
    }

    /// A USB card reader, with a card in it where `medium` says so. It names
    /// no seek penalty, as the notebook's reader names none, and so counts
    /// as a hard disk that runs.
    pub(crate) fn reader(number: u32, serial: &str, medium: Option<bool>) -> Plugged {
        let stick = stick(number, serial);
        Plugged {
            drive: Drive {
                spins: None,
                medium,
                ..stick.drive
            },
            ..stick
        }
    }
}
