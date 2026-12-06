// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reading the hardware away from the loop that regulates it.
//!
//! Every source that only reads gets a thread of its own. It reads at its own
//! pace into a small shared record, and the control loop copies that record at
//! the top of each pass. Nothing the loop does waits for a device to answer
//! (ADR-0060).
//!
//! # Why threads and not deadlines
//!
//! A deadline around a read looks like the smaller answer and is not one. The
//! calls that hang here are `DeviceIoControl` on a drive that is spinning up
//! and vendor libraries that return when they please, and **a timeout does not
//! abort either of them**. The thread stays inside the call; a deadline only
//! stops somebody waiting on it. So that is the shape used here on purpose:
//! nobody waits, and the thread that is stuck is stuck alone.
//!
//! The price is stated rather than hidden. A source that never returns holds
//! its thread until the process ends, and [`Sampling::stop`] does not join -
//! joining is precisely the wait this module exists to remove.
//!
//! # What the loop sees instead
//!
//! A reading and the moment it was taken. Anything older than [`PATIENCE`]
//! passes comes through as [`SensorStatus::Stale`], which is how a device that
//! stopped answering reaches the error behaviour of ADR-0025 instead of
//! looking like a value that stopped changing.
//!
//! # A source in two parts
//!
//! Some sources have a reading somebody waits for and readings that may
//! take long - the processor's package temperature, which the emergency
//! rule watches, beside a sweep over every core (ADR-0140). Such a source
//! hands out its slow part ([`SensorSource::slow_part`]), and the part gets
//! a thread, a record and a report of its own. A pass of the source is then
//! as old as its quick readings took, and the slow ones are as old as they
//! are: one goes stale without the other.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::backend::{BackendError, Inventory, Readings, SensorSource, SlowPart};
use crate::backends::{CompositionError, belongs_to, prefixes_collide};
use crate::model::{SensorId, SensorStatus, SensorValue};

/// How many missed passes make a reading stale.
///
/// One missed pass is a device that was busy; three in a row is a device that
/// has stopped answering. Chosen to sit below the watchdog's patience of five
/// cycles, so that a hanging source turns into a stale reading - which the
/// error behaviour of ADR-0025 handles - before anything decides the service
/// itself is stuck.
pub const PATIENCE: u32 = 3;

/// How long [`Sampling::start`] waits for the first inventories.
///
/// Long enough that an ordinary machine starts with every sensor already
/// present, short enough that one slow device does not delay the first pass of
/// the control loop. Whatever has not answered by then arrives later and is
/// picked up through [`Sampling::generation`], the same way a device plugged in
/// while the service runs would be.
const FIRST_LOOK: Duration = Duration::from_millis(2000);

/// How often the wait for the first inventories looks again.
const FIRST_LOOK_STEP: Duration = Duration::from_millis(20);

/// What a sampler calls on the thread of a source whose reading is waited
/// for, before its first pass, with the source's prefix
/// ([`SensorSource::waited_for`], ADR-0141).
///
/// Handed in, because what it does is the platform's - raising the thread's
/// priority - and the engine knows no platform (ADR-0002). Whoever hands it
/// in also says in the log whether it was granted.
pub type ComesFirst = Arc<dyn Fn(&str) + Send + Sync>;

/// What a sampler calls first on every thread it starts, its slow parts'
/// included (ADR-0201).
///
/// Handed in for the same reason as [`ComesFirst`]: the service marks the
/// thread as one whose panic ends its source and nothing else, which its
/// panic hook has to know, and the engine knows no hook.
pub type OnEachThread = Arc<dyn Fn() + Send + Sync>;

/// A reading and the moment it was taken.
#[derive(Debug, Clone, Copy)]
struct Sample {
    value: SensorValue,
    taken: Instant,
}

/// What one source has most recently said.
struct Latest {
    /// The source's stable prefix, for reports about it.
    prefix: String,
    /// The name of the part this record belongs to, where it is the record
    /// of a source's slow part and not of the source (ADR-0140).
    part: Option<String>,
    /// What it last offered, and how many times that has changed.
    inventory: Inventory,
    /// Counts completed enumerations, so the control loop can tell that the
    /// set of sensors is not the one its plan was built for.
    generation: u64,
    /// The last value of every sensor, with its age.
    readings: HashMap<SensorId, Sample>,
    /// Counts completed reads, so a start can tell "nothing yet" from
    /// "nothing to report".
    passes: u64,
    /// Why the last completed pass failed, if it did.
    problem: Option<BackendError>,
    /// When the pass that is running now began. `None` between passes.
    began: Option<Instant>,
    /// The longest pass that ended since anybody last looked, where it took
    /// longer than its interval.
    slow: Option<Duration>,
    /// Whether the source should enumerate before its next read.
    enumerate_again: bool,
}

impl Latest {
    fn new(prefix: String, part: Option<String>) -> Self {
        // A part enumerates nothing: its sensors are its source's.
        let enumerate_again = part.is_none();
        Self {
            prefix,
            part,
            inventory: Inventory::default(),
            generation: 0,
            readings: HashMap::new(),
            passes: 0,
            problem: None,
            began: None,
            slow: None,
            // The first pass enumerates: until it has, the source offers
            // nothing and there is nothing to read.
            enumerate_again,
        }
    }
}

/// What one source is doing, as of the last look.
#[derive(Debug)]
pub struct Report {
    /// The source's stable prefix.
    pub prefix: String,
    /// The part of the source this report is about, where the source is read
    /// in two (ADR-0140). `None` for the source itself.
    pub part: Option<String>,
    /// Why its last completed pass failed, if it did.
    pub problem: Option<BackendError>,
    /// How long the pass running right now has been running, when it has
    /// already outlived [`PATIENCE`] intervals.
    ///
    /// `None` while everything answers in time. This is the only way a device
    /// that never returns announces itself: its readings go stale on their own,
    /// but a stale reading does not say whose fault it is.
    pub stuck_for: Option<Duration>,
    /// The longest pass that ended since the last look, where it took longer
    /// than its interval (ADR-0140).
    ///
    /// Said once: the look that reports it takes it away. It is the only
    /// measure there is of how long a read took - `stuck_for` says that a
    /// read is late, never by how much it was in the end.
    pub slow: Option<Duration>,
}

impl Report {
    /// Who this report is about, as one name: the source, or the source and
    /// its part.
    #[must_use]
    pub fn who(&self) -> String {
        match &self.part {
            Some(part) => format!("{} ({part})", self.prefix),
            None => self.prefix.clone(),
        }
    }
}

/// A stop signal and the pauses waiting on it.
///
/// The engine knows no platform, so it does not use the service's `Stopping`.
/// Same shape, and one less crate the engine depends on (ADR-0002).
struct Halt {
    asked: Mutex<bool>,
    changed: Condvar,
}

impl Halt {
    fn new() -> Self {
        Self {
            asked: Mutex::new(false),
            changed: Condvar::new(),
        }
    }

    fn ask(&self) {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        *asked = true;
        self.changed.notify_all();
    }

    fn asked(&self) -> bool {
        *self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits up to `pause`, returning `true` when a stop was asked for.
    fn wait(&self, pause: Duration) -> bool {
        let asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        if *asked {
            return true;
        }
        let (asked, _) = self
            .changed
            .wait_timeout(asked, pause)
            .unwrap_or_else(PoisonError::into_inner);
        *asked
    }
}

/// Sources of readings, each on a thread of its own.
pub struct Sampling {
    sources: Vec<Arc<Mutex<Latest>>>,
    halt: Arc<Halt>,
    /// How long a reading may be before it is stale.
    patience: Duration,
}

impl std::fmt::Debug for Sampling {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Sampling")
            .field("sources", &self.sources.len())
            .field("patience", &self.patience)
            .finish_non_exhaustive()
    }
}

impl Sampling {
    /// Starts a thread per source.
    ///
    /// `claimed` names the prefixes the writable backends already hold, so a
    /// source cannot offer identifiers another part of the service would
    /// claim. The same rule [`crate::Backends::add`] enforces on its own side,
    /// and for the same reason.
    ///
    /// One exception (ADR-0175): a source that says its controls are
    /// written apart ([`SensorSource::controls_written_apart`]) may have its
    /// own prefix, exactly, in `claimed` - its writer's. Its sensors are read
    /// here and its controls are dropped from what it offers: the writer is
    /// the one that offers them. A claim that is not exactly its prefix - one
    /// above or below it - is refused as before, and so is a second source
    /// under the same prefix.
    ///
    /// `interval` is how often each source is read. A source slower than its
    /// interval simply reads as often as it can; it is never asked twice at
    /// once.
    ///
    /// # Errors
    ///
    /// [`CompositionError::OverlappingPrefix`] for a source whose prefix
    /// collides with one in `claimed` or with another source.
    pub fn start(
        sources: Vec<Box<dyn SensorSource>>,
        claimed: &[&str],
        interval: Duration,
    ) -> Result<Self, CompositionError> {
        let nobody: ComesFirst = Arc::new(|_| {});
        Self::start_with(sources, claimed, interval, &nobody)
    }

    /// As [`Sampling::start`], with what is to be done on the thread of a
    /// source whose reading is waited for (ADR-0141).
    ///
    /// `first` is called once, on that source's own thread and before its
    /// first pass, with its prefix. Not on the thread of its slow part, and
    /// not for a source that does not say [`SensorSource::waited_for`].
    ///
    /// # Errors
    ///
    /// As [`Sampling::start`].
    pub fn start_with(
        sources: Vec<Box<dyn SensorSource>>,
        claimed: &[&str],
        interval: Duration,
        first: &ComesFirst,
    ) -> Result<Self, CompositionError> {
        let nothing: OnEachThread = Arc::new(|| {});
        Self::start_contained(sources, claimed, interval, first, &nothing)
    }

    /// As [`Sampling::start_with`], with what is to be done first on every
    /// thread it starts ([`OnEachThread`], ADR-0201).
    ///
    /// A source whose thread panics is switched off, and only it: what it
    /// had read goes stale, its record says why, and every other source and
    /// the caller go on. A source here only reads - its controls, where it
    /// has any, are written elsewhere - so nothing of the hardware is left in
    /// a state its end would have to undo.
    ///
    /// # Errors
    ///
    /// As [`Sampling::start`].
    pub fn start_contained(
        sources: Vec<Box<dyn SensorSource>>,
        claimed: &[&str],
        interval: Duration,
        first: &ComesFirst,
        each: &OnEachThread,
    ) -> Result<Self, CompositionError> {
        let halt = Arc::new(Halt::new());
        let mut held: Vec<String> = claimed.iter().map(|prefix| (*prefix).to_owned()).collect();
        let mut started = Vec::with_capacity(sources.len());

        for mut source in sources {
            let prefix = source.id().to_owned();
            let written_apart = source.controls_written_apart();
            // The claims come first in `held`; only one of those, and only
            // exactly this prefix, may be shared - with the writer of this
            // source's own controls.
            let shared = |at: usize, existing: &str| {
                written_apart && at < claimed.len() && existing == prefix
            };
            if let Some((_, existing)) = held.iter().enumerate().find(|(at, existing)| {
                prefixes_collide(existing, &prefix) && !shared(*at, existing)
            }) {
                return Err(CompositionError::OverlappingPrefix {
                    new: prefix,
                    existing: existing.clone(),
                });
            }
            held.push(prefix.clone());

            // Asked here, before the source goes to its thread: what the
            // part reads is from now on not the source's to speak for
            // (ADR-0140). Only what lies under the source's own prefix, as
            // for the inventory - an identifier nobody could route back is
            // dropped rather than read.
            let part = source.slow_part();
            let apart: Vec<SensorId> = part
                .as_ref()
                .map(|part| part.sensors())
                .unwrap_or_default()
                .into_iter()
                .filter(|id| belongs_to(&prefix, id.as_str()))
                .collect();

            let latest = Arc::new(Mutex::new(Latest::new(prefix.clone(), None)));
            let mine = Arc::clone(&latest);
            let halting = Arc::clone(&halt);
            let others = apart.clone();
            // Asked here and done there: what comes first is the thread, so
            // it is the thread that has to ask for it.
            let urgent = source
                .waited_for()
                .then(|| (Arc::clone(first), prefix.clone()));
            // Named so a stack in a crash dump says which device it was
            // waiting for. A thread that never returns is the expected end of
            // this module, and an unnamed one would be unreadable.
            let on_it = Arc::clone(each);
            on_a_thread(format!("sample {prefix}"), &latest, move || {
                on_it();
                if let Some((first, prefix)) = urgent {
                    first(&prefix);
                }
                switched_off_if_it_panics(&mine, || {
                    sample(source, &others, written_apart, &mine, &halting, interval);
                });
            });
            started.push(latest);

            if let Some(part) = part {
                let name = part.name().to_owned();
                let latest = Arc::new(Mutex::new(Latest::new(prefix.clone(), Some(name.clone()))));
                let mine = Arc::clone(&latest);
                let halting = Arc::clone(&halt);
                let on_it = Arc::clone(each);
                on_a_thread(format!("sample {prefix} {name}"), &latest, move || {
                    on_it();
                    switched_off_if_it_panics(&mine, || {
                        sample_part(part, &apart, &mine, &halting, interval);
                    });
                });
                started.push(latest);
            }
        }

        let sampling = Self {
            sources: started,
            halt,
            patience: interval.saturating_mul(PATIENCE),
        };
        sampling.wait_for_the_first_look();
        Ok(sampling)
    }

    /// Waits a little for every source to have read once.
    ///
    /// Only so that an ordinary start shows a complete list of sensors with
    /// values in it, rather than a list that fills in over the next few
    /// seconds. It is a courtesy and not a requirement: what has not answered
    /// by the end of it is picked up later through [`Sampling::generation`].
    fn wait_for_the_first_look(&self) {
        let deadline = Instant::now() + FIRST_LOOK;
        while Instant::now() < deadline {
            if self.sources.iter().all(|source| lock(source).passes > 0) {
                return;
            }
            if self.halt.wait(FIRST_LOOK_STEP) {
                return;
            }
        }
    }

    /// Everything the sources offer, in the order they were given.
    ///
    /// The order is the layout the interface draws and the history keeps its
    /// columns in, so it follows the order of the sources and never the order
    /// in which they happened to answer.
    pub fn inventory(&self) -> Inventory {
        let mut inventory = Inventory::default();
        for source in &self.sources {
            let record = lock(source);
            inventory.sensors.extend(record.inventory.sensors.clone());
            inventory.controls.extend(record.inventory.controls.clone());
        }
        inventory
    }

    /// How many enumerations have completed across all sources.
    ///
    /// The control loop keeps the number it last built its plan from. A change
    /// means a source has offered a different set of sensors - one that was
    /// slow to start, or a device that came or went - and the plan is made
    /// afresh.
    pub fn generation(&self) -> u64 {
        self.sources
            .iter()
            .map(|source| lock(source).generation)
            .sum()
    }

    /// Has every source enumerate again before its next read.
    ///
    /// What a wake or a rescan asks for. It does not wait: each source picks
    /// it up when its current pass ends, and the new inventory arrives through
    /// [`Sampling::generation`] like any other.
    pub fn rescan(&self) {
        for source in &self.sources {
            let mut record = lock(source);
            // A part enumerates nothing; its source does it for both.
            if record.part.is_none() {
                record.enumerate_again = true;
            }
        }
    }

    /// How old a reading may be before it is stale.
    ///
    /// For whoever says something about a pass that took long
    /// ([`Report::slow`]): longer than this, and what it read was stale
    /// before it arrived.
    #[must_use]
    pub fn patience(&self) -> Duration {
        self.patience
    }

    /// The machine slept for `asleep` somewhere before `woke`: every reading
    /// taken before `woke`, and every pass begun before it, is made that much
    /// younger - and never younger than `woke`.
    ///
    /// A reading's age is how long its source has had to read again. While
    /// the machine slept no source had a pass to make, so none missed one,
    /// and [`PATIENCE`] counts missed passes. Measured by the clock alone,
    /// four minutes asleep made every sampled reading stale on the first pass
    /// after the wake - before any source had been given the chance to read -
    /// and the emergency rule reported its source lost for that one pass
    /// (`docs/02-architecture/security-model.md`, section 2.2, "Waking from
    /// S3 or S4").
    ///
    /// The age goes on from where it stood: a source that does not read
    /// after the wake is stale once its time awake reaches the patience,
    /// exactly as if the machine had not slept. The same reasoning as the
    /// bound on [`crate::model::Step`], which keeps a sleep out of the grace
    /// periods.
    ///
    /// The caller says how long the machine slept, because the engine reads
    /// no clock of its own and cannot tell a sleep from a long wait.
    pub fn slept(&self, woke: Instant, asleep: Duration) {
        if asleep.is_zero() {
            return;
        }
        // Younger by the time asleep, and no younger than the wake: a moment
        // after it would make a reading the caller has not seen yet.
        let younger = |moment: Instant| -> Instant {
            if moment >= woke {
                return moment;
            }
            moment
                .checked_add(asleep)
                .map_or(woke, |later| later.min(woke))
        };
        for source in &self.sources {
            let mut record = lock(source);
            for sample in record.readings.values_mut() {
                sample.taken = younger(sample.taken);
            }
            record.began = record.began.map(younger);
        }
    }

    /// Copies the latest readings in and says what each source is doing.
    ///
    /// A reading older than [`PATIENCE`] intervals arrives as
    /// [`SensorStatus::Stale`]: the value is still there, because a fan
    /// following a temperature that is one second late should not be told the
    /// temperature does not exist, but it no longer counts as valid and the
    /// error behaviour of ADR-0025 takes over. The age leaves out a sleep the
    /// caller has told of ([`Sampling::slept`]).
    pub fn collect(&self, out: &mut Readings, now: Instant) -> Vec<Report> {
        let mut reports = Vec::with_capacity(self.sources.len());
        for source in &self.sources {
            let mut record = lock(source);
            for (id, sample) in &record.readings {
                let value = if sample.value.status == SensorStatus::Valid
                    && now.saturating_duration_since(sample.taken) > self.patience
                {
                    SensorValue {
                        value: sample.value.value,
                        status: SensorStatus::Stale,
                    }
                } else {
                    sample.value
                };
                out.set(id.clone(), value);
            }
            let stuck_for = record.began.and_then(|began| {
                let waiting = now.saturating_duration_since(began);
                (waiting > self.patience).then_some(waiting)
            });
            let slow = record.slow.take();
            reports.push(Report {
                prefix: record.prefix.clone(),
                part: record.part.clone(),
                problem: record.problem.clone(),
                stuck_for,
                slow,
            });
        }
        reports
    }

    /// Asks every source to finish after its current pass.
    ///
    /// Deliberately does not join. A source inside a call that never returns
    /// would make this wait forever, which is the wait this whole module
    /// exists to remove - see the module documentation.
    pub fn stop(&self) {
        self.halt.ask();
    }
}

impl Drop for Sampling {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Takes a record's lock, poisoned or not.
///
/// A sampler thread that panicked poisoned it, and the reaction to that is to
/// read what it had managed to write, not to stop reading altogether.
fn lock(source: &Arc<Mutex<Latest>>) -> MutexGuard<'_, Latest> {
    source.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `work` on a thread called `name`.
///
/// Nothing is joined on the way out anyway, so a source that could not be
/// given a thread is simply a source the machine does without - written into
/// its record and said by the caller, not fatal.
fn on_a_thread(name: String, latest: &Arc<Mutex<Latest>>, work: impl FnOnce() + Send + 'static) {
    if let Err(problem) = std::thread::Builder::new().name(name).spawn(work) {
        lock(latest).problem = Some(BackendError::Access(problem.to_string()));
    }
}

/// Runs a source's thread, and ends only that source where it panics
/// (ADR-0201): its record says so, and its readings go stale as those of a
/// source that stopped answering do.
fn switched_off_if_it_panics(latest: &Arc<Mutex<Latest>>, work: impl FnOnce()) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).is_err() {
        lock(latest).problem = Some(BackendError::Access(
            "the source panicked and was switched off".to_owned(),
        ));
    }
}

/// A pass's length, where it is worth saying: longer than its interval.
fn overrun(began: Instant, ended: Instant, interval: Duration) -> Option<Duration> {
    let took = ended.saturating_duration_since(began);
    (took > interval).then_some(took)
}

/// One source's thread: enumerate when asked, read, publish, wait.
///
/// `apart` are the sensors its slow part reads (ADR-0140). They stay in the
/// inventory and out of what this thread publishes: a pass that marked them
/// unavailable for not being in its readings would wipe what the part wrote
/// a moment ago.
///
/// `written_apart` drops the controls the source offers: their writer
/// offers them (ADR-0175; [`SensorSource::controls_written_apart`]).
fn sample(
    mut source: Box<dyn SensorSource>,
    apart: &[SensorId],
    written_apart: bool,
    latest: &Arc<Mutex<Latest>>,
    halt: &Halt,
    interval: Duration,
) {
    let mut readings = Readings::new();
    // The sensors of the last enumeration, so a failed read can mark exactly
    // those unavailable - a value that silently stops arriving looks to the
    // engine like a value that stopped changing.
    let mut known: Vec<SensorId> = Vec::new();

    while !halt.asked() {
        let began = Instant::now();
        let asked = {
            let mut record = lock(latest);
            record.began = Some(began);
            std::mem::replace(&mut record.enumerate_again, false)
        };
        // Asked of the source outside the lock: it may look at the file
        // system, and the loop collects under the same lock.
        let enumerating = source.changed() || asked;

        if enumerating {
            match source.enumerate() {
                Ok(offered) => {
                    let prefix = source.id().to_owned();
                    let (mut inventory, strays) = without_strays(&prefix, offered);
                    if written_apart {
                        inventory.controls.clear();
                    }
                    known = inventory
                        .sensors
                        .iter()
                        .map(|sensor| sensor.id.clone())
                        .filter(|id| !apart.contains(id))
                        .collect();
                    let mut record = lock(latest);
                    record.inventory = inventory;
                    record.generation = record.generation.saturating_add(1);
                    record.problem = strays;
                    drop(record);
                }
                Err(error) => {
                    known.clear();
                    let mut record = lock(latest);
                    record.inventory = Inventory::default();
                    // Counted all the same: a source that used to offer
                    // sensors and now offers none has changed the layout, and
                    // the plan has to be made afresh either way.
                    record.generation = record.generation.saturating_add(1);
                    record.problem = Some(error);
                    drop(record);
                }
            }
        }

        readings.clear();
        let outcome = source.read(&mut readings);
        let taken = Instant::now();
        let slow = overrun(began, taken, interval);
        publish(latest, &readings, &known, outcome, taken, slow);

        if halt.wait(interval.saturating_sub(began.elapsed())) {
            break;
        }
    }

    lock(latest).began = None;
}

/// The thread of a source's slow part: read, publish, wait (ADR-0140).
///
/// The same pace as its source and the same record to write into, with one
/// difference: `known` is settled, because a part enumerates nothing.
fn sample_part(
    mut part: Box<dyn SlowPart>,
    known: &[SensorId],
    latest: &Arc<Mutex<Latest>>,
    halt: &Halt,
    interval: Duration,
) {
    let mut readings = Readings::new();

    while !halt.asked() {
        let began = Instant::now();
        lock(latest).began = Some(began);

        readings.clear();
        let outcome = part.read(&mut readings);
        let taken = Instant::now();
        let slow = overrun(began, taken, interval);
        publish(latest, &readings, known, outcome, taken, slow);

        if halt.wait(interval.saturating_sub(began.elapsed())) {
            break;
        }
    }

    lock(latest).began = None;
}

/// Drops identifiers a source offered outside its own prefix.
///
/// They could never be routed back to their owner, and a sensor nobody can
/// place is worse than a sensor that is missing. Returns what is left and, if
/// anything was dropped, why.
fn without_strays(prefix: &str, offered: Inventory) -> (Inventory, Option<BackendError>) {
    let (sensors, stray_sensors): (Vec<_>, Vec<_>) = offered
        .sensors
        .into_iter()
        .partition(|sensor| belongs_to(prefix, sensor.id.as_str()));
    let (controls, stray_controls): (Vec<_>, Vec<_>) = offered
        .controls
        .into_iter()
        .partition(|control| belongs_to(prefix, control.id.as_str()));

    let strays = stray_sensors
        .first()
        .map(|sensor| sensor.id.as_str().to_owned())
        .or_else(|| {
            stray_controls
                .first()
                .map(|control| control.id.as_str().to_owned())
        })
        .map(|id| {
            BackendError::Unknown(
                CompositionError::StrayIdentifier {
                    prefix: prefix.to_owned(),
                    id,
                }
                .to_string(),
            )
        });

    (Inventory { sensors, controls }, strays)
}

/// Writes one pass's result into the shared record.
fn publish(
    latest: &Arc<Mutex<Latest>>,
    readings: &Readings,
    known: &[SensorId],
    outcome: Result<(), BackendError>,
    taken: Instant,
    slow: Option<Duration>,
) {
    let mut record = lock(latest);
    record.began = None;
    record.passes = record.passes.saturating_add(1);
    if let Some(took) = slow {
        // The longest since the last look: two slow passes between two looks
        // are one line, and the worse one is the one worth it.
        record.slow = Some(record.slow.map_or(took, |before| before.max(took)));
    }
    match outcome {
        Ok(()) => {
            for id in known {
                let value = readings.get(id).unwrap_or_else(SensorValue::unavailable);
                record.readings.insert(id.clone(), Sample { value, taken });
            }
            record.problem = None;
        }
        Err(error) => {
            for id in known {
                record.readings.insert(
                    id.clone(),
                    Sample {
                        value: SensorValue::unavailable(),
                        taken,
                    },
                );
            }
            record.problem = Some(error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PATIENCE, Report, Sampling, overrun};
    use crate::backend::mock::MockBackend;
    use crate::backend::{
        BackendError, ControlDescriptor, Inventory, Readings, SensorDescriptor, SensorSource,
        SlowPart,
    };
    use crate::model::{ControlId, Duty, SensorId, SensorKind, SensorStatus, SensorValue};
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};

    /// A source that stops answering when it is told to.
    ///
    /// The point of the whole module in one type: `read` blocks until it is
    /// let go, so a test can hold a source inside a read for as long as it
    /// likes and watch what everything else does meanwhile.
    struct Wedge {
        inner: MockBackend,
        /// Set while the source should stay inside its read.
        stuck: Arc<(Mutex<bool>, Condvar)>,
        /// How many reads have completed.
        passes: Arc<AtomicU32>,
        /// Set once a read has actually entered the block.
        entered: Arc<AtomicBool>,
    }

    impl SensorSource for Wedge {
        fn id(&self) -> &str {
            self.inner.id()
        }

        fn enumerate(&mut self) -> Result<Inventory, BackendError> {
            self.inner.enumerate()
        }

        fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
            let (lock, changed) = &*self.stuck;
            let mut stuck = lock.lock().unwrap();
            while *stuck {
                self.entered.store(true, Ordering::SeqCst);
                stuck = changed.wait(stuck).unwrap();
            }
            drop(stuck);
            self.inner.read(out)?;
            self.passes.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    /// A short interval, so a test that waits three of them is still quick.
    const QUICK: Duration = Duration::from_millis(20);

    /// Waits for a condition, or gives up after a second.
    ///
    /// A fixed sleep would be either flaky or slow; this is neither.
    fn until(mut what: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < deadline {
            if what() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        what()
    }

    /// A wedge and the three handles a test steers it by.
    struct Handles {
        stuck: Arc<(Mutex<bool>, Condvar)>,
        passes: Arc<AtomicU32>,
        entered: Arc<AtomicBool>,
    }

    fn a_wedge() -> (Wedge, Handles) {
        let handles = Handles {
            stuck: Arc::new((Mutex::new(false), Condvar::new())),
            passes: Arc::new(AtomicU32::new(0)),
            entered: Arc::new(AtomicBool::new(false)),
        };
        let wedge = Wedge {
            inner: MockBackend::new(),
            stuck: Arc::clone(&handles.stuck),
            passes: Arc::clone(&handles.passes),
            entered: Arc::clone(&handles.entered),
        };
        (wedge, handles)
    }

    fn wedge_it(stuck: &Arc<(Mutex<bool>, Condvar)>, held: bool) {
        let (lock, changed) = &**stuck;
        *lock.lock().unwrap() = held;
        changed.notify_all();
    }

    #[test]
    fn a_source_is_read_without_anybody_waiting_for_it() {
        let (wedge, handles) = a_wedge();
        let (stuck, passes) = (handles.stuck, handles.passes);
        let sampling = Sampling::start(vec![Box::new(wedge)], &[], QUICK).unwrap();

        assert!(
            until(|| passes.load(Ordering::SeqCst) >= 2),
            "the sampler should read on its own"
        );
        let mut readings = Readings::new();
        let reports = sampling.collect(&mut readings, Instant::now());
        assert_eq!(reports.len(), 1);
        assert!(reports[0].problem.is_none());
        assert_eq!(
            readings
                .get(&MockBackend::tachometer_id())
                .map(|value| value.status),
            Some(SensorStatus::Valid)
        );
        wedge_it(&stuck, false);
    }

    #[test]
    fn a_source_that_hangs_goes_stale_and_says_who_it_was() {
        // The case in one test: a read that never returns must not stop
        // anything, and it must not pass for a value that stopped changing.
        let (wedge, handles) = a_wedge();
        let (stuck, entered) = (handles.stuck, handles.entered);
        let sampling = Sampling::start(vec![Box::new(wedge)], &[], QUICK).unwrap();

        let mut readings = Readings::new();
        assert!(!sampling.collect(&mut readings, Instant::now()).is_empty());

        wedge_it(&stuck, true);
        assert!(
            until(|| entered.load(Ordering::SeqCst)),
            "the source should be inside its read"
        );

        // Far enough past the patience that the reading is old, asked for
        // without sleeping: the clock is an argument here precisely so a test
        // does not have to wait for it.
        let later = Instant::now() + QUICK * (PATIENCE + 4);
        readings.clear();
        let reports = sampling.collect(&mut readings, later);

        assert_eq!(
            readings
                .get(&MockBackend::tachometer_id())
                .map(|value| value.status),
            Some(SensorStatus::Stale),
            "a reading nobody has refreshed is stale, not valid"
        );
        let stuck_report: &Report = &reports[0];
        assert!(
            stuck_report.stuck_for.is_some(),
            "and the source that is inside a read says so"
        );

        wedge_it(&stuck, false);
    }

    /// A sleep is no time a source had to read in (`Sampling::slept`; found
    /// on 2026-10-19). The wedge held inside its read stands for the
    /// machine asleep: no pass, so no fresh value - and a pass begun before
    /// the sleep that has not come back.
    #[test]
    fn a_sleep_does_not_age_a_reading() {
        // Longer than `QUICK`, so that a test thread kept waiting under load
        // does not make the reading old on its own.
        let interval = Duration::from_millis(200);
        let (wedge, handles) = a_wedge();
        let (stuck, entered) = (handles.stuck, handles.entered);
        let sampling = Sampling::start(vec![Box::new(wedge)], &[], interval).unwrap();
        wedge_it(&stuck, true);
        assert!(
            until(|| entered.load(Ordering::SeqCst)),
            "the source should be inside its read"
        );
        let looked = Instant::now();
        let look = |now: Instant| {
            let mut readings = Readings::new();
            let reports = sampling.collect(&mut readings, now);
            (
                readings
                    .get(&MockBackend::tachometer_id())
                    .map(|value| value.status),
                reports[0].stuck_for.is_some(),
            )
        };
        assert_eq!(look(looked), (Some(SensorStatus::Valid), false));

        // Four minutes asleep, and the first look after the wake. By the
        // clock alone the reading is four minutes old, and the source has
        // been inside one read for as long - which is what the emergency
        // rule took for a lost source.
        let asleep = Duration::from_secs(240);
        let woke = looked + asleep;
        assert_eq!(look(woke), (Some(SensorStatus::Stale), true));

        // Told of the sleep, it is as old as it was when the machine went.
        sampling.slept(woke, asleep);
        assert_eq!(
            look(woke),
            (Some(SensorStatus::Valid), false),
            "the sleep is not counted"
        );

        // And a source that still does not answer is stale after its
        // patience awake, as if the machine had not slept: the loss is still
        // said, and no later than it would have been.
        assert_eq!(
            look(woke + interval * PATIENCE),
            (Some(SensorStatus::Stale), true),
            "a source silent after the wake is lost as before"
        );

        wedge_it(&stuck, false);
    }

    #[test]
    fn one_source_hanging_leaves_the_others_alone() {
        // Why this is a thread per source and not one sampler thread.
        let (wedge, handles) = a_wedge();
        let (stuck, entered) = (handles.stuck, handles.entered);
        let (second, second_handles) = a_wedge();
        let second_passes = second_handles.passes;
        let second = Renamed {
            inner: second,
            prefix: "mock/second".to_owned(),
        };

        let sampling =
            Sampling::start(vec![Box::new(wedge), Box::new(second)], &[], QUICK).unwrap();

        wedge_it(&stuck, true);
        assert!(until(|| entered.load(Ordering::SeqCst)));

        let before = second_passes.load(Ordering::SeqCst);
        assert!(
            until(|| second_passes.load(Ordering::SeqCst) > before + 1),
            "the second source should keep reading while the first is stuck"
        );

        let _ = sampling.generation();
        wedge_it(&stuck, false);
    }

    /// A source whose read panics once it has read once.
    struct Breaking {
        inner: MockBackend,
        reads: u32,
    }

    impl SensorSource for Breaking {
        fn id(&self) -> &'static str {
            "mock/breaking"
        }

        fn enumerate(&mut self) -> Result<Inventory, BackendError> {
            self.inner.enumerate()
        }

        fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
            self.reads += 1;
            assert!(self.reads < 2, "a reader's mistake, on purpose");
            self.inner.read(out)
        }
    }

    /// ADR-0201: a source whose thread panics is switched off - its record
    /// says why and its readings go stale - and the other sources, and the
    /// caller, go on. Every thread is handed to `each` first.
    #[test]
    fn a_source_that_panics_is_switched_off_and_the_others_go_on() {
        let (wedge, handles) = a_wedge();
        let passes = handles.passes;
        let marked = Arc::new(AtomicU32::new(0));
        let counting = Arc::clone(&marked);
        let each: super::OnEachThread = Arc::new(move || {
            counting.fetch_add(1, Ordering::SeqCst);
        });
        let nobody: super::ComesFirst = Arc::new(|_| {});
        let breaking = Breaking {
            inner: MockBackend::new(),
            reads: 0,
        };
        let renamed = Renamed {
            inner: wedge,
            prefix: "mock/second".to_owned(),
        };
        let sampling = Sampling::start_contained(
            vec![Box::new(breaking), Box::new(renamed)],
            &[],
            QUICK,
            &nobody,
            &each,
        )
        .unwrap();

        assert!(
            until(|| marked.load(Ordering::SeqCst) == 2),
            "every thread is marked"
        );
        let mut readings = Readings::new();
        assert!(until(|| {
            sampling
                .collect(&mut readings, Instant::now())
                .iter()
                .any(|report| report.prefix == "mock/breaking" && report.problem.is_some())
        }));
        let before = passes.load(Ordering::SeqCst);
        assert!(
            until(|| passes.load(Ordering::SeqCst) > before + 1),
            "the other reads on"
        );
    }

    /// A source with somebody else's prefix, so two can be held at once.
    struct Renamed {
        inner: Wedge,
        prefix: String,
    }

    impl SensorSource for Renamed {
        fn id(&self) -> &str {
            &self.prefix
        }

        fn enumerate(&mut self) -> Result<Inventory, BackendError> {
            // Everything it offers is the other source's, so all of it is a
            // stray under this prefix - which is the point: it must not end
            // up in the inventory, and the other source must keep working.
            self.inner.enumerate()
        }

        fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
            self.inner.read(out)
        }
    }

    /// A source whose sensors come and go by themselves (ADR-0009): one,
    /// then two, as files put into a folder.
    struct Growing {
        count: Arc<AtomicU32>,
        changed: Arc<AtomicBool>,
    }

    impl SensorSource for Growing {
        fn id(&self) -> &'static str {
            "grow"
        }

        fn enumerate(&mut self) -> Result<Inventory, BackendError> {
            let sensors = (0..self.count.load(Ordering::SeqCst))
                .map(|n| SensorDescriptor {
                    id: SensorId::new(format!("grow/{n}")).unwrap(),
                    kind: SensorKind::Temperature,
                    name: format!("Grow {n}"),
                    wiring: None,
                })
                .collect();
            Ok(Inventory {
                sensors,
                controls: Vec::new(),
            })
        }

        fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
            for n in 0..self.count.load(Ordering::SeqCst) {
                out.set(
                    SensorId::new(format!("grow/{n}")).unwrap(),
                    SensorValue::valid(30.0),
                );
            }
            Ok(())
        }

        fn changed(&mut self) -> bool {
            self.changed.swap(false, Ordering::SeqCst)
        }
    }

    /// A source that says its sensors changed is enumerated again without a
    /// rescan, and the generation moves, so the loop takes in the new layout
    /// without handing a fan back.
    #[test]
    fn a_source_that_says_it_changed_is_enumerated_again() {
        let count = Arc::new(AtomicU32::new(1));
        let changed = Arc::new(AtomicBool::new(false));
        let source = Growing {
            count: Arc::clone(&count),
            changed: Arc::clone(&changed),
        };
        let sampling = Sampling::start(vec![Box::new(source)], &[], QUICK).unwrap();
        assert!(until(|| sampling.inventory().sensors.len() == 1));
        let before = sampling.generation();

        count.store(2, Ordering::SeqCst);
        std::thread::sleep(QUICK * 3);
        assert_eq!(
            sampling.inventory().sensors.len(),
            1,
            "not without saying so"
        );

        changed.store(true, Ordering::SeqCst);
        assert!(until(|| sampling.inventory().sensors.len() == 2));
        assert!(sampling.generation() > before);
        sampling.stop();
    }

    #[test]
    fn a_prefix_another_backend_already_holds_is_refused() {
        let (wedge, _handles) = a_wedge();
        let refused = Sampling::start(vec![Box::new(wedge)], &["mock/board"], QUICK);
        assert!(
            refused.is_err(),
            "two claims on one prefix cannot be routed"
        );
    }

    /// A card, as a source: one sensor and one control under its prefix,
    /// and whether it says its controls are written apart (ADR-0175).
    struct Card {
        apart: bool,
    }

    impl SensorSource for Card {
        fn id(&self) -> &'static str {
            "card"
        }

        fn enumerate(&mut self) -> Result<Inventory, BackendError> {
            Ok(Inventory {
                sensors: vec![SensorDescriptor {
                    wiring: None,
                    id: SensorId::new("card/temp/core").unwrap(),
                    kind: SensorKind::Temperature,
                    name: "Core".to_owned(),
                }],
                controls: vec![ControlDescriptor {
                    id: ControlId::new("card/cooler/0").unwrap(),
                    name: "Cooler".to_owned(),
                    min_duty: Duty::new(30.0),
                    supports_zero: false,
                    stopping_needs_release: true,
                    automatic_of_its_own: true,
                    no_firmware_automatic: false,
                    calibrate_first: false,
                    consent_first: false,
                    prove_first: false,
                    consented: false,
                    writable: false,
                    tachometer: None,
                }],
            })
        }

        fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
            out.set(
                SensorId::new("card/temp/core").unwrap(),
                SensorValue::valid(40.0),
            );
            Ok(())
        }

        fn controls_written_apart(&self) -> bool {
            self.apart
        }
    }

    /// A source whose controls are written apart shares its prefix with
    /// their writer, and only with it: its sensors are read, the controls
    /// it offers are not passed on.
    #[test]
    fn a_source_written_apart_shares_its_prefix_with_its_writer() {
        let sampling =
            Sampling::start(vec![Box::new(Card { apart: true })], &["card"], QUICK).unwrap();
        assert!(until(|| sampling.inventory().sensors.len() == 1));
        let inventory = sampling.inventory();
        assert_eq!(inventory.sensors[0].id.as_str(), "card/temp/core");
        assert!(
            inventory.controls.is_empty(),
            "the writer offers the controls, not the sampled side"
        );
        sampling.stop();
    }

    /// Without its writer's claim the controls are dropped all the same:
    /// the source said they are written elsewhere.
    #[test]
    fn controls_written_apart_are_dropped_without_a_claim() {
        let sampling = Sampling::start(vec![Box::new(Card { apart: true })], &[], QUICK).unwrap();
        assert!(until(|| sampling.inventory().sensors.len() == 1));
        assert_eq!(sampling.inventory().controls, [] as [ControlDescriptor; 0]);
        sampling.stop();

        let whole = Sampling::start(vec![Box::new(Card { apart: false })], &[], QUICK).unwrap();
        assert!(until(|| whole.inventory().sensors.len() == 1));
        assert_eq!(whole.inventory().controls.len(), 1, "read whole, as before");
        whole.stop();
    }

    /// Without the declaration a claim on the source's prefix is refused as
    /// before; with it, a claim that is not exactly the prefix is refused,
    /// and so is a second source under it.
    #[test]
    fn a_shared_prefix_is_accepted_only_where_it_is_declared() {
        assert!(
            Sampling::start(vec![Box::new(Card { apart: false })], &["card"], QUICK).is_err(),
            "not declared"
        );
        assert!(
            Sampling::start(
                vec![Box::new(Card { apart: true })],
                &["card/cooler"],
                QUICK
            )
            .is_err(),
            "a claim below the prefix"
        );
        // `car` is another prefix altogether, not one above it.
        Sampling::start(vec![Box::new(Card { apart: true })], &["car"], QUICK)
            .unwrap()
            .stop();
        assert!(
            Sampling::start(
                vec![
                    Box::new(Card { apart: true }),
                    Box::new(Card { apart: true })
                ],
                &["card"],
                QUICK,
            )
            .is_err(),
            "two sources under one prefix"
        );
    }

    #[test]
    fn a_reading_that_keeps_arriving_stays_valid() {
        // The other half of the staleness rule: patience is not a deadline on
        // the value's age at rest, it is a deadline on it being refreshed.
        let (wedge, handles) = a_wedge();
        let (stuck, passes) = (handles.stuck, handles.passes);
        let sampling = Sampling::start(vec![Box::new(wedge)], &[], QUICK).unwrap();
        assert!(until(|| passes.load(Ordering::SeqCst) >= 3));

        let mut readings = Readings::new();
        sampling.collect(&mut readings, Instant::now());
        assert_eq!(
            readings
                .get(&MockBackend::tachometer_id())
                .map(|value| value.status),
            Some(SensorStatus::Valid)
        );
        assert_eq!(
            readings.get(&MockBackend::tachometer_id()).map(|v| v.value),
            Some(SensorValue::valid(0.0).value),
            "and it is the value the source read, not a placeholder"
        );
        wedge_it(&stuck, false);
    }

    /// A source in two parts (ADR-0140): `two/quick`, which it reads itself,
    /// and `two/slow`, which it hands out.
    struct Two {
        /// The part, until the sampler takes it.
        part: Option<Slow>,
        /// How many times the source itself has read.
        passes: Arc<AtomicU32>,
        /// How long its next read dawdles, once.
        dawdle: Arc<Mutex<Option<Duration>>>,
    }

    /// The part of [`Two`] that can be held inside its read.
    struct Slow {
        stuck: Arc<(Mutex<bool>, Condvar)>,
        entered: Arc<AtomicBool>,
    }

    fn quick() -> SensorId {
        SensorId::new("two/quick").unwrap()
    }

    fn slow() -> SensorId {
        SensorId::new("two/slow").unwrap()
    }

    impl SensorSource for Two {
        fn id(&self) -> &'static str {
            "two"
        }

        fn enumerate(&mut self) -> Result<Inventory, BackendError> {
            let sensor = |id: SensorId, name: &str| SensorDescriptor {
                wiring: None,
                id,
                kind: SensorKind::Temperature,
                name: name.to_owned(),
            };
            Ok(Inventory {
                sensors: vec![sensor(quick(), "Quick"), sensor(slow(), "Slow")],
                controls: Vec::new(),
            })
        }

        fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
            if let Some(pause) = self.dawdle.lock().unwrap().take() {
                std::thread::sleep(pause);
            }
            out.set(quick(), SensorValue::valid(1.0));
            self.passes.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }

        fn slow_part(&mut self) -> Option<Box<dyn SlowPart>> {
            self.part
                .take()
                .map(|part| Box::new(part) as Box<dyn SlowPart>)
        }
    }

    impl SlowPart for Slow {
        fn name(&self) -> &'static str {
            "slow"
        }

        fn sensors(&self) -> Vec<SensorId> {
            vec![slow()]
        }

        fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
            let (lock, changed) = &*self.stuck;
            let mut stuck = lock.lock().unwrap();
            while *stuck {
                self.entered.store(true, Ordering::SeqCst);
                stuck = changed.wait(stuck).unwrap();
            }
            drop(stuck);
            out.set(slow(), SensorValue::valid(2.0));
            Ok(())
        }
    }

    /// What a test steers a [`Two`] by.
    struct TwoHandles {
        stuck: Arc<(Mutex<bool>, Condvar)>,
        entered: Arc<AtomicBool>,
        passes: Arc<AtomicU32>,
        dawdle: Arc<Mutex<Option<Duration>>>,
    }

    fn a_two() -> (Two, TwoHandles) {
        let handles = TwoHandles {
            stuck: Arc::new((Mutex::new(false), Condvar::new())),
            entered: Arc::new(AtomicBool::new(false)),
            passes: Arc::new(AtomicU32::new(0)),
            dawdle: Arc::new(Mutex::new(None)),
        };
        let two = Two {
            part: Some(Slow {
                stuck: Arc::clone(&handles.stuck),
                entered: Arc::clone(&handles.entered),
            }),
            passes: Arc::clone(&handles.passes),
            dawdle: Arc::clone(&handles.dawdle),
        };
        (two, handles)
    }

    fn status_of(readings: &Readings, id: &SensorId) -> Option<SensorStatus> {
        readings.get(id).map(|value| value.status)
    }

    /// ADR-0140 in one test: the part is inside a read for as long as it
    /// likes, and what the source reads itself arrives on time all the same.
    #[test]
    fn a_part_inside_a_read_leaves_its_source_fresh() {
        let (two, handles) = a_two();
        let sampling = Sampling::start(vec![Box::new(two)], &[], QUICK).unwrap();

        let mut readings = Readings::new();
        sampling.collect(&mut readings, Instant::now());
        assert_eq!(status_of(&readings, &quick()), Some(SensorStatus::Valid));
        assert_eq!(status_of(&readings, &slow()), Some(SensorStatus::Valid));

        wedge_it(&handles.stuck, true);
        assert!(
            until(|| handles.entered.load(Ordering::SeqCst)),
            "the part should be inside its read"
        );

        // In real time, because the point is that one of the two keeps being
        // read while the other does not: a clock moved by hand would age
        // both. Waited for until the part says it is late, which comes an
        // interval after its reading went stale: the reading is as old as
        // the last pass that ended, the lateness as old as the one that
        // began.
        let mut reports = Vec::new();
        assert!(
            until(|| {
                readings.clear();
                reports = sampling.collect(&mut readings, Instant::now());
                reports
                    .iter()
                    .any(|report| report.part.is_some() && report.stuck_for.is_some())
            }),
            "the part says it is inside a read"
        );
        assert_eq!(
            status_of(&readings, &slow()),
            Some(SensorStatus::Stale),
            "what the part read is stale"
        );
        assert_eq!(
            status_of(&readings, &quick()),
            Some(SensorStatus::Valid),
            "and what the source reads itself does not"
        );

        assert_eq!(reports.len(), 2, "the source and its part report apart");
        let source = reports.iter().find(|report| report.part.is_none()).unwrap();
        let part = reports.iter().find(|report| report.part.is_some()).unwrap();
        assert!(source.stuck_for.is_none());
        assert!(part.stuck_for.is_some(), "it is the part that is late");
        assert_eq!(source.who(), "two");
        assert_eq!(part.who(), "two (slow)");

        wedge_it(&handles.stuck, false);
    }

    /// The source enumerates the part's sensors and does not read them. Were
    /// its pass to speak for them, it would mark them unavailable - they are
    /// not among what it read - and wipe what the part wrote a moment ago.
    #[test]
    fn a_source_does_not_speak_for_the_sensors_of_its_part() {
        let (two, handles) = a_two();
        let sampling = Sampling::start(vec![Box::new(two)], &[], QUICK).unwrap();
        assert!(
            sampling
                .inventory()
                .sensors
                .iter()
                .any(|sensor| sensor.id == slow())
        );

        // Many passes of the source, each of which could have overwritten it.
        let before = handles.passes.load(Ordering::SeqCst);
        assert!(until(|| handles.passes.load(Ordering::SeqCst) >= before + 5));

        let mut readings = Readings::new();
        sampling.collect(&mut readings, Instant::now());
        assert_eq!(
            readings.get(&slow()),
            Some(SensorValue::valid(2.0)),
            "the part's reading stands"
        );
    }

    /// A pass that outlived its interval is said, with how long it took, and
    /// said once.
    #[test]
    fn a_pass_longer_than_its_interval_is_said_once() {
        let (two, handles) = a_two();
        let sampling = Sampling::start(vec![Box::new(two)], &[], QUICK).unwrap();
        let mut readings = Readings::new();
        // Whatever the start left behind: a first pass on a busy machine may
        // have been slow by itself.
        sampling.collect(&mut readings, Instant::now());

        let pause = QUICK * 3;
        *handles.dawdle.lock().unwrap() = Some(pause);
        let mut took = None;
        assert!(
            until(|| {
                let reports = sampling.collect(&mut readings, Instant::now());
                took = reports
                    .iter()
                    .find(|report| report.part.is_none())
                    .and_then(|report| report.slow);
                took.is_some_and(|took| took >= pause)
            }),
            "the pass that dawdled is reported"
        );
    }

    /// And a pass inside its interval is not worth a word.
    #[test]
    fn a_pass_inside_its_interval_is_not_slow() {
        let began = Instant::now();
        assert_eq!(overrun(began, began + QUICK, QUICK), None);
        assert_eq!(overrun(began, began + QUICK / 2, QUICK), None);
        assert_eq!(overrun(began, began + QUICK * 2, QUICK), Some(QUICK * 2));
    }

    /// The patience the service is told is the one the readings go by.
    #[test]
    fn the_patience_is_three_intervals() {
        let sampling = Sampling::start(Vec::new(), &[], QUICK).unwrap();
        assert_eq!(sampling.patience(), QUICK * PATIENCE);
    }

    /// A source whose reading is waited for, and one whose is not.
    struct Asked {
        prefix: &'static str,
        waited_for: bool,
        part: bool,
    }

    /// A part that reads nothing; only that it has a thread matters here.
    struct Idle;

    impl SlowPart for Idle {
        fn name(&self) -> &'static str {
            "idle"
        }

        fn sensors(&self) -> Vec<SensorId> {
            Vec::new()
        }

        fn read(&mut self, _out: &mut Readings) -> Result<(), BackendError> {
            Ok(())
        }
    }

    impl SensorSource for Asked {
        fn id(&self) -> &str {
            self.prefix
        }

        fn enumerate(&mut self) -> Result<Inventory, BackendError> {
            Ok(Inventory::default())
        }

        fn read(&mut self, _out: &mut Readings) -> Result<(), BackendError> {
            Ok(())
        }

        fn slow_part(&mut self) -> Option<Box<dyn SlowPart>> {
            self.part.then(|| Box::new(Idle) as Box<dyn SlowPart>)
        }

        fn waited_for(&self) -> bool {
            self.waited_for
        }
    }

    /// ADR-0141: what comes first is done once, on the thread of the source
    /// whose reading is waited for - not on its part's, and not for a source
    /// that does not ask.
    #[test]
    fn only_the_thread_of_a_source_that_is_waited_for_comes_first() {
        let called: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let heard = Arc::clone(&called);
        let first: super::ComesFirst = Arc::new(move |prefix| {
            let thread = std::thread::current().name().unwrap_or_default().to_owned();
            heard.lock().unwrap().push((prefix.to_owned(), thread));
        });

        let sampling = Sampling::start_with(
            vec![
                Box::new(Asked {
                    prefix: "rule",
                    waited_for: true,
                    part: true,
                }),
                Box::new(Asked {
                    prefix: "monitor",
                    waited_for: false,
                    part: false,
                }),
            ],
            &[],
            QUICK,
            &first,
        )
        .unwrap();

        // Every thread has made a pass by now, the part's among them
        // (`wait_for_the_first_look`), and several more are let through.
        std::thread::sleep(QUICK * 4);
        let mut readings = Readings::new();
        assert_eq!(sampling.collect(&mut readings, Instant::now()).len(), 3);

        assert_eq!(
            *called.lock().unwrap(),
            [("rule".to_owned(), "sample rule".to_owned())],
            "once, by the source's own thread"
        );
    }

    /// And without anything handed in, a start is what it was.
    #[test]
    fn a_start_without_it_raises_nobody() {
        let sampling = Sampling::start(
            vec![Box::new(Asked {
                prefix: "rule",
                waited_for: true,
                part: false,
            })],
            &[],
            QUICK,
        )
        .unwrap();
        let mut readings = Readings::new();
        assert_eq!(sampling.collect(&mut readings, Instant::now()).len(), 1);
    }
}
