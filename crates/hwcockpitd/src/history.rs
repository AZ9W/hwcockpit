// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the sensors read, for the last hour, in memory only.
//!
//! The interface is closed to the tray most of the time (ADR-0218), so a
//! window that opened would otherwise start with an empty chart and fill it a
//! pixel per second. The buffer is what makes a chart worth opening: an hour
//! is already there when the window appears (F-052).
//!
//! # One column of timestamps, one row per sensor
//!
//! Every sensor is read in the same cycle, so they share their timestamps -
//! storing one per sensor would be storing the same number two hundred times.
//! Each series is exactly as long as the timestamps, which is what lets a
//! chart pair them without looking anything up.
//!
//! # A reading that is not there is `NaN`, not a gap
//!
//! Leaving a value out would break the alignment that makes the shared
//! timestamps work. `NaN` keeps the position and carries the fact, and on the
//! wire it becomes `null` - the same thing a frame says
//! (`docs/02-architecture/ipc.md`). It also halves what this costs: at 200
//! sensors and an hour at one cycle a second, four bytes a value is the three
//! megabytes the data model budgets for, and an `Option<f32>` would be eight.
//!
//! # Two tiers (ADR-0056)
//!
//! The recent past at every reading - the fine tier, at most an hour and at
//! most [`MEMORY_BUDGET`] - and everything before it, up to the setting
//! `history_minutes`, a minute at a time: mean, lowest and highest of the
//! valid readings of that minute (D1). A reading leaves the fine tier into
//! the minute it was taken in; a minute without a valid reading is a gap, not
//! a nought, and a peak keeps its height as the minute's highest (D4). A day
//! of 512 series costs about 9 MB this way (D3).
//!
//! # Nothing here reaches a disk
//!
//! It is a measurement of what the machine was doing, and it is gone when the
//! service stops. Writing it down would be a second thing to keep, to migrate,
//! and to explain to whoever wonders what the service keeps about them.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hwcockpit_engine::Readings;
use hwcockpit_engine::backend::Inventory;
use hwcockpit_engine::model::{SensorId, SensorValue};

/// How many series are kept at most.
///
/// Two hundred sensors is the figure the data model budgets for; this leaves
/// room above it and still bounds what a backend that invented identifiers
/// could cost.
const MAX_SERIES: usize = 512;

/// How much memory the history may take, in bytes.
///
/// NF-004 gives the whole service fewer than 50 MB. The history was bounded
/// only by what somebody typed: `history_minutes` up to a day and `cycle_ms`
/// down to 100 ms is 864 000 samples a series, and at 512 series that is about
/// 1,8 GB - thirty times the budget for the service, from a configuration the
/// check accepts. Sixteen megabytes leaves the rest of NF-004's budget for
/// everything else and still holds an hour of two hundred sensors at 1 Hz
/// several times over.
///
/// Counted against the worst case and not the present one: the series a
/// machine has appear as they are first read, so a buffer sized for the
/// sensors that exist today would have to be resized the moment a drive is
/// plugged in - and a limit that only holds until then is not a limit.
const MEMORY_BUDGET: usize = 16 * 1024 * 1024;

/// How far the fine tier reaches back at most, in minutes (ADR-0056).
const FINE_MINUTES: u32 = 60;

/// How far the coarse tier reaches back at most, in minutes: the longest
/// history the configuration allows (`validate.rs`, `general`).
const COARSE_MINUTES: u32 = 24 * 60;

/// One minute of one series: mean, lowest and highest of its valid readings,
/// `NaN` three times where there was none (ADR-0056).
pub(crate) type Minute = [f32; 3];

/// What one moment of the history costs, in bytes: a value for every series
/// and the one timestamp they share.
///
/// `VecDeque` allocates in powers of two, so the real figure is up to twice
/// this; the budget is a bound on what is asked for, which is the number a
/// configuration can be checked against.
///
/// It used to be counted per sample of one series, as the value plus the
/// timestamp's share, `size_of::<u64>() / MAX_SERIES` - which in integers is
/// nought, so the timestamps were left out of the budget.
const PER_MOMENT: usize = MAX_SERIES * size_of::<f32>() + size_of::<u64>();

/// The readings of the recent past.
#[derive(Debug)]
pub(crate) struct History {
    /// How many samples are kept.
    capacity: usize,
    /// Milliseconds since the Unix epoch, oldest first.
    times: VecDeque<u64>,
    /// One value per timestamp, per sensor. `NaN` means there was no reading.
    series: HashMap<SensorId, VecDeque<f32>>,
    /// How many minutes the coarse tier keeps; nought keeps none.
    coarse_capacity: usize,
    /// The start of each kept minute, in milliseconds, oldest first.
    minutes: VecDeque<u64>,
    /// One [`Minute`] per kept minute, per sensor.
    coarse: HashMap<SensorId, VecDeque<Minute>>,
    /// The minute being folded: its start, and what each series gave it so
    /// far.
    folding: Option<(u64, HashMap<SensorId, Fold>)>,
}

/// What a minute of one series has gathered so far.
#[derive(Debug, Clone, Copy, Default)]
struct Fold {
    sum: f64,
    count: u32,
    low: f32,
    high: f32,
}

impl Fold {
    /// Takes one reading in; one that was not there changes nothing.
    fn add(&mut self, value: f32) {
        if value.is_nan() {
            return;
        }
        if self.count == 0 {
            self.low = value;
            self.high = value;
        } else {
            self.low = self.low.min(value);
            self.high = self.high.max(value);
        }
        self.sum += f64::from(value);
        self.count += 1;
    }

    /// The minute it makes: a gap where it had no valid reading (D1).
    fn minute(&self) -> Minute {
        if self.count == 0 {
            return [f32::NAN; 3];
        }
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the mean of f32 readings fits an f32"
        )]
        let mean = (self.sum / f64::from(self.count)) as f32;
        [mean, self.low, self.high]
    }
}

impl History {
    /// A buffer holding `capacity` samples and no minutes.
    #[cfg(test)]
    fn new(capacity: usize) -> Self {
        Self::tiered(capacity, 0)
    }

    /// A buffer holding `capacity` samples, and `minutes` minutes before them.
    fn tiered(capacity: usize, minutes: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            times: VecDeque::new(),
            series: HashMap::new(),
            coarse_capacity: minutes,
            minutes: VecDeque::new(),
            coarse: HashMap::new(),
            folding: None,
        }
    }

    /// Adds one cycle.
    ///
    /// A sensor that appears for the first time gets a series back-filled with
    /// `NaN`, so it lines up with the timestamps that were recorded before it
    /// existed. A sensor that has stopped reporting keeps its series and
    /// collects `NaN` - it may come back after a wake, and the gap in the
    /// chart is the truth about that hour.
    ///
    /// Returns the moment it was recorded under, which is `at` - or the last
    /// moment recorded, when the clock was set back in between. The timestamps
    /// are searched as a sorted list (`range`), and a wall clock that a time
    /// server corrects backwards would otherwise put a cycle in front of the
    /// ones it came after. A few cycles share a moment instead, until the clock
    /// has caught up.
    fn record(&mut self, at: u64, inventory: &Inventory, readings: &Readings) -> u64 {
        let at = self.times.back().map_or(at, |&last| at.max(last));
        self.times.push_back(at);
        let length = self.times.len();

        for sensor in &inventory.sensors {
            if !self.series.contains_key(&sensor.id) && self.series.len() >= MAX_SERIES {
                continue;
            }
            // Looked up first, and the identifier cloned only for a series that
            // is new: once per sensor and not once per sensor and cycle.
            let values = if let Some(values) = self.series.get_mut(&sensor.id) {
                values
            } else {
                self.series
                    .entry(sensor.id.clone())
                    .or_insert_with(|| VecDeque::with_capacity(length))
            };
            // Back-filled for a sensor that was not there before.
            while values.len() + 1 < length {
                values.push_back(f32::NAN);
            }
            // Narrowed on purpose: the data model budgets four bytes a
            // value, and a temperature or a speed has nothing like seven
            // significant digits to lose (`data-model.md`, section 8).
            #[expect(
                clippy::cast_possible_truncation,
                reason = "readings are stored as f32 by design; the precision lost is far below what any sensor has"
            )]
            values.push_back(
                readings
                    .get(&sensor.id)
                    .and_then(SensorValue::as_valid)
                    .map_or(f32::NAN, |value| value as f32),
            );
        }

        // Anything the inventory no longer offers still needs its place.
        for values in self.series.values_mut() {
            while values.len() < length {
                values.push_back(f32::NAN);
            }
        }

        while self.times.len() > self.capacity {
            let Some(leaving) = self.times.pop_front() else {
                break;
            };
            self.fold(leaving);
        }
        at
    }

    /// Takes the oldest reading of every series out of the fine tier and into
    /// the minute it was taken in.
    fn fold(&mut self, at: u64) {
        let minute = at - at % 60_000;
        if self
            .folding
            .as_ref()
            .is_some_and(|(folding, _)| *folding != minute)
        {
            self.close();
        }
        let keep = self.coarse_capacity > 0;
        let (_, folds) = self.folding.get_or_insert_with(|| (minute, HashMap::new()));
        for (id, values) in &mut self.series {
            let Some(value) = values.pop_front() else {
                continue;
            };
            if !keep {
                continue;
            }
            // Cloned only for a series new to this minute.
            if let Some(fold) = folds.get_mut(id) {
                fold.add(value);
            } else {
                let mut fold = Fold::default();
                fold.add(value);
                folds.insert(id.clone(), fold);
            }
        }
    }

    /// Closes the minute being folded: one [`Minute`] for every series, a gap
    /// for one that gave it nothing, and the oldest minute dropped where there
    /// are more than are kept.
    fn close(&mut self) {
        let Some((minute, folds)) = self.folding.take() else {
            return;
        };
        if self.coarse_capacity == 0 {
            return;
        }
        self.minutes.push_back(minute);
        let length = self.minutes.len();
        for (id, fold) in folds {
            if !self.coarse.contains_key(&id) && self.coarse.len() >= MAX_SERIES {
                continue;
            }
            let kept = self
                .coarse
                .entry(id)
                .or_insert_with(|| VecDeque::with_capacity(length));
            while kept.len() + 1 < length {
                kept.push_back([f32::NAN; 3]);
            }
            kept.push_back(fold.minute());
        }
        for kept in self.coarse.values_mut() {
            while kept.len() < length {
                kept.push_back([f32::NAN; 3]);
            }
        }
        while self.minutes.len() > self.coarse_capacity {
            self.minutes.pop_front();
            for kept in self.coarse.values_mut() {
                kept.pop_front();
            }
        }
    }

    /// Everything known about `ids` between `from` and `to`, inclusive.
    ///
    /// An identifier that has never been seen comes back as an empty series
    /// rather than being left out: a chart that asked for four lines should
    /// get four answers, and "nothing recorded" is one of them.
    fn read(&self, ids: &[SensorId], from: Option<u64>, to: Option<u64>) -> Slice {
        let (start, end) = self.range(from, to);
        let times: Vec<u64> = self.times.range(start..end).copied().collect();

        let series = ids
            .iter()
            .map(|id| {
                let values = self.series.get(id).map_or_else(Vec::new, |values| {
                    values
                        .range(start.min(values.len())..end.min(values.len()))
                        .copied()
                        .collect()
                });
                (id.clone(), values)
            })
            .collect();

        // The minutes that reach into the range, and the one being folded,
        // which joins the coarse tier to the fine one without a hole.
        let reaches = |minute: u64| {
            from.is_none_or(|from| minute + 60_000 > from) && to.is_none_or(|to| minute <= to)
        };
        let mut minutes: Vec<u64> = self
            .minutes
            .iter()
            .copied()
            .filter(|m| reaches(*m))
            .collect();
        let first = self.minutes.iter().position(|m| reaches(*m)).unwrap_or(0);
        let folding = self
            .folding
            .as_ref()
            .filter(|(minute, _)| self.coarse_capacity > 0 && reaches(*minute));
        if let Some((minute, _)) = folding {
            minutes.push(*minute);
        }
        let closed = minutes.len() - usize::from(folding.is_some());
        let coarse = ids
            .iter()
            .map(|id| {
                let mut kept: Vec<Minute> = self.coarse.get(id).map_or_else(
                    || vec![[f32::NAN; 3]; closed],
                    |kept| kept.iter().skip(first).take(closed).copied().collect(),
                );
                if let Some((_, folds)) = folding {
                    kept.push(folds.get(id).map_or([f32::NAN; 3], Fold::minute));
                }
                (id.clone(), kept)
            })
            .collect();

        Slice {
            times,
            series,
            minutes,
            coarse,
        }
    }

    /// The half-open range of samples that falls inside `from` and `to`.
    fn range(&self, from: Option<u64>, to: Option<u64>) -> (usize, usize) {
        // The timestamps only ever grow, so a search beats a scan even at an
        // hour's worth - and this runs while a client is waiting. On the queue
        // itself: it used to copy every timestamp into a vector first, an hour
        // of them per question.
        let start = from.map_or(0, |from| self.times.partition_point(|at| *at < from));
        let end = to.map_or(self.times.len(), |to| {
            self.times.partition_point(|at| *at <= to)
        });
        (start, end.max(start))
    }
}

/// A piece of the history, ready to be sent.
#[derive(Debug)]
pub(crate) struct Slice {
    /// Timestamps in milliseconds, oldest first.
    pub(crate) times: Vec<u64>,
    /// One series per identifier asked for, in the order they were asked for.
    pub(crate) series: Vec<(SensorId, Vec<f32>)>,
    /// The start of each minute of the coarse tier in the range, oldest
    /// first; empty where none is kept (ADR-0056).
    pub(crate) minutes: Vec<u64>,
    /// One [`Minute`] per minute, per identifier asked for, in that order.
    pub(crate) coarse: Vec<(SensorId, Vec<Minute>)>,
}

/// The history, shared between the control loop and the clients.
///
/// A lock of its own rather than a corner of the board: a client asking for an
/// hour of four sensors must not make the next cycle wait for it.
#[derive(Debug, Clone)]
pub(crate) struct Recorder(Arc<Mutex<History>>);

impl Recorder {
    /// A recorder for `minutes` of history at one sample per `cycle_ms`.
    ///
    /// Or for as much of that as [`MEMORY_BUDGET`] allows. What somebody asks
    /// for is a length of time; what the machine can give is a number of bytes,
    /// and where the two disagree the bytes win. The reader is told: a chart
    /// that shows forty minutes where the setting says a day is better than a
    /// service that fails NF-004 by thirty times.
    ///
    /// The fine tier holds at most an hour of that (ADR-0056); the rest is kept
    /// a minute at a time (D3).
    pub(crate) fn new(minutes: u32, cycle_ms: u32) -> Self {
        let samples = Self::samples_for(minutes.min(FINE_MINUTES), cycle_ms);
        let fine = Self::minutes_of(samples, cycle_ms);
        let coarse = minutes.min(COARSE_MINUTES).saturating_sub(fine);
        Self(Arc::new(Mutex::new(History::tiered(
            samples,
            usize::try_from(coarse).unwrap_or(0),
        ))))
    }

    /// How many samples fit both the asked-for span and the budget.
    fn samples_for(minutes: u32, cycle_ms: u32) -> usize {
        let per_minute = 60_000_u64 / u64::from(cycle_ms.max(1));
        let wanted = u64::from(minutes).saturating_mul(per_minute);
        let wanted = usize::try_from(wanted).unwrap_or(usize::MAX);
        let affordable = MEMORY_BUDGET / PER_MOMENT.max(1);
        wanted.min(affordable).max(1)
    }

    /// How many whole minutes `samples` at one per `cycle_ms` are.
    fn minutes_of(samples: usize, cycle_ms: u32) -> u32 {
        let per_minute = (60_000_u64 / u64::from(cycle_ms.max(1))).max(1);
        let samples = u64::try_from(samples).unwrap_or(u64::MAX);
        u32::try_from(samples / per_minute).unwrap_or(u32::MAX)
    }

    /// How long the history really reaches back, in minutes: both tiers.
    pub(crate) fn minutes_kept(&self, cycle_ms: u32) -> u32 {
        let history = self.hold();
        Self::minutes_of(history.capacity, cycle_ms)
            .saturating_add(u32::try_from(history.coarse_capacity).unwrap_or(u32::MAX))
    }

    /// How long the fine tier reaches back, in minutes: every reading there,
    /// a minute at a time before it.
    ///
    /// For the line that says so at the start: a fine tier the budget cut
    /// below the hour has to be visible, or somebody will read a chart as if
    /// it had seconds where it has minutes.
    pub(crate) fn fine_minutes(&self, cycle_ms: u32) -> u32 {
        Self::minutes_of(self.hold().capacity, cycle_ms)
    }

    /// Records one cycle, and says under which moment (see the inner
    /// `record`): the frame of the same cycle is stamped with it.
    pub(crate) fn record(&self, at: u64, inventory: &Inventory, readings: &Readings) -> u64 {
        self.hold().record(at, inventory, readings)
    }

    /// Reads a piece of the history.
    pub(crate) fn read(&self, ids: &[SensorId], from: Option<u64>, to: Option<u64>) -> Slice {
        self.hold().read(ids, from, to)
    }

    fn hold(&self) -> MutexGuard<'_, History> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hwcockpit_engine::backend::SensorDescriptor;
    use hwcockpit_engine::model::SensorKind;

    /// A day of history at a tenth of a second is a configuration the check
    /// accepts, and it used to mean about 1,8 GB across the series this holds
    /// - thirty times what NF-004 gives the whole service.
    #[test]
    fn a_configuration_nobody_refused_cannot_spend_two_gigabytes() {
        let worst = Recorder::samples_for(24 * 60, 100);
        // Spelled out rather than taken from `PER_MOMENT`, so that the test
        // does not share a mistake with the constant: a value a series, and
        // a timestamp a moment.
        let bytes = worst * (MAX_SERIES * size_of::<f32>() + size_of::<u64>());
        assert!(
            bytes <= MEMORY_BUDGET,
            "{bytes} bytes for a configuration the check accepts"
        );

        // What it used to be, so the test says what it is guarding against
        // rather than only that some number is small enough.
        let unbounded = 24 * 60 * (60_000 / 100);
        assert!(
            unbounded * PER_MOMENT > 1_000_000_000,
            "the case this exists for"
        );
    }

    /// The budget only ever takes away, and only when it has to.
    #[test]
    fn an_ordinary_setting_is_left_alone() {
        // An hour at a second: the default, and nowhere near the budget.
        let ordinary = Recorder::samples_for(60, 1000);
        assert_eq!(ordinary, 3_600, "an hour of seconds is an hour of seconds");

        let recorder = Recorder::new(60, 1000);
        assert_eq!(recorder.minutes_kept(1000), 60);

        // And a setting that does not fit keeps its day all the same, the fine
        // tier cut and the rest a minute at a time (ADR-0056).
        let cut = Recorder::new(24 * 60, 100);
        assert!(
            cut.fine_minutes(100) < 60,
            "a tenth of a second for an hour does not fit"
        );
        assert!(
            cut.fine_minutes(100) > 0,
            "but something is kept at every reading"
        );
        assert_eq!(cut.minutes_kept(100), 24 * 60, "and the day is kept");
    }

    /// Both tiers together stay below 25 MB in the least favourable valid case
    /// (ADR-0056).
    #[test]
    fn both_tiers_together_stay_below_twenty_five_megabytes() {
        let recorder = Recorder::new(24 * 60, 100);
        let history = recorder.hold();
        let fine = history.capacity * PER_MOMENT;
        let coarse =
            history.coarse_capacity * (MAX_SERIES * size_of::<Minute>() + size_of::<u64>());
        assert!(fine + coarse < 25 * 1024 * 1024, "{fine} + {coarse} bytes");
    }

    /// What leaves the fine tier is folded a minute at a time: a peak keeps its
    /// height as the minute's highest, a minute without a reading is a gap, and
    /// the minute being folded is answered too (ADR-0056).
    #[test]
    fn a_peak_survives_the_folding_and_an_empty_minute_is_a_gap() {
        let inventory = inventory(&["a/temp/0"]);
        // Two readings of fine tier, an hour of minutes.
        let mut history = History::tiered(2, 60);
        let mut record = |at: u64, value: Option<f64>| {
            history.record(at, &inventory, &readings(&[("a/temp/0", value)]));
        };
        // Minute 1: 40, a peak of 90, 41.
        record(60_000, Some(40.0));
        record(70_000, Some(90.0));
        record(80_000, Some(41.0));
        // Minute 2: nothing valid.
        record(120_000, None);
        record(130_000, None);
        // Minute 3: what pushes the rest out.
        record(180_000, Some(50.0));
        record(190_000, Some(51.0));
        record(200_000, Some(52.0));

        let slice = history.read(&[id("a/temp/0")], None, None);
        assert_eq!(slice.times, vec![190_000, 200_000], "the fine tier");
        assert_eq!(slice.minutes, vec![60_000, 120_000, 180_000]);
        let minutes = &slice.coarse[0].1;
        assert_eq!(minutes[0][2], 90.0, "the peak is the minute's highest");
        assert_eq!(minutes[0][1], 40.0);
        assert!((minutes[0][0] - 57.0).abs() < 0.01, "the mean");
        assert!(minutes[1].iter().all(|value| value.is_nan()), "a gap");
        assert_eq!(minutes[2], [50.0, 50.0, 50.0], "the minute being folded");
    }

    /// The coarse tier keeps as many minutes as it was given, the oldest
    /// falling off, and a range picks the minutes that reach into it.
    #[test]
    fn the_minutes_fall_off_the_front_and_a_range_picks_them() {
        let inventory = inventory(&["a/temp/0"]);
        let mut history = History::tiered(1, 2);
        for minute in 1..=5u32 {
            history.record(
                u64::from(minute) * 60_000,
                &inventory,
                &readings(&[("a/temp/0", Some(f64::from(minute)))]),
            );
        }
        // Minutes 1 to 3 left the fine tier; two are kept, the third is
        // being folded.
        let slice = history.read(&[id("a/temp/0")], None, None);
        assert_eq!(slice.minutes, vec![120_000, 180_000, 240_000]);

        let picked = history.read(&[id("a/temp/0")], Some(200_000), None);
        assert_eq!(picked.minutes, vec![180_000, 240_000]);
        assert_eq!(picked.coarse[0].1[0][0], 3.0);
        assert_eq!(picked.coarse[0].1[1][0], 4.0);
    }

    fn inventory(ids: &[&str]) -> Inventory {
        Inventory {
            sensors: ids
                .iter()
                .map(|id| SensorDescriptor {
                    wiring: None,
                    id: SensorId::new(*id).expect("identifier"),
                    kind: SensorKind::Temperature,
                    name: "Sensor".to_owned(),
                })
                .collect(),
            controls: Vec::new(),
        }
    }

    fn readings(values: &[(&str, Option<f64>)]) -> Readings {
        let mut readings = Readings::new();
        for (id, value) in values {
            let id = SensorId::new(*id).expect("identifier");
            match value {
                Some(value) => readings.set(id, SensorValue::valid(*value)),
                None => readings.set(id, SensorValue::unavailable()),
            }
        }
        readings
    }

    fn id(text: &str) -> SensorId {
        SensorId::new(text).expect("identifier")
    }

    #[test]
    fn one_column_of_timestamps_is_shared_by_every_series() {
        // The whole shape of this buffer: the sensors are read in one cycle,
        // so they share the moment. Storing it per sensor would store the same
        // number two hundred times.
        let mut history = History::new(10);
        let inventory = inventory(&["a/temp/0", "a/temp/1"]);

        history.record(
            1000,
            &inventory,
            &readings(&[("a/temp/0", Some(40.0)), ("a/temp/1", Some(50.0))]),
        );
        history.record(
            2000,
            &inventory,
            &readings(&[("a/temp/0", Some(41.0)), ("a/temp/1", Some(51.0))]),
        );

        let slice = history.read(&[id("a/temp/0"), id("a/temp/1")], None, None);
        assert_eq!(slice.times, vec![1000, 2000]);
        assert_eq!(slice.series[0].1, vec![40.0, 41.0]);
        assert_eq!(slice.series[1].1, vec![50.0, 51.0]);
    }

    #[test]
    fn a_reading_that_was_not_there_keeps_its_place() {
        // Leaving it out would shift every later value under the wrong moment.
        let mut history = History::new(10);
        let inventory = inventory(&["a/temp/0"]);

        history.record(1000, &inventory, &readings(&[("a/temp/0", Some(40.0))]));
        history.record(2000, &inventory, &readings(&[("a/temp/0", None)]));
        history.record(3000, &inventory, &readings(&[("a/temp/0", Some(42.0))]));

        let slice = history.read(&[id("a/temp/0")], None, None);
        assert_eq!(slice.times.len(), 3);
        assert_eq!(slice.series[0].1.len(), 3);
        assert!(slice.series[0].1[1].is_nan(), "the gap has to stay a gap");
        assert_eq!(slice.series[0].1[2], 42.0);
    }

    #[test]
    fn a_sensor_that_appears_later_is_filled_in_behind_it() {
        // After a wake the hardware is enumerated again and something new can
        // appear. Its series still has to line up with the timestamps that
        // were recorded before it existed.
        let mut history = History::new(10);
        history.record(
            1000,
            &inventory(&["a/temp/0"]),
            &readings(&[("a/temp/0", Some(40.0))]),
        );
        history.record(
            2000,
            &inventory(&["a/temp/0", "b/temp/0"]),
            &readings(&[("a/temp/0", Some(41.0)), ("b/temp/0", Some(60.0))]),
        );

        let slice = history.read(&[id("b/temp/0")], None, None);
        assert_eq!(slice.times.len(), 2);
        assert_eq!(slice.series[0].1.len(), 2, "as long as the timestamps");
        assert!(slice.series[0].1[0].is_nan(), "it did not exist then");
        assert_eq!(slice.series[0].1[1], 60.0);
    }

    #[test]
    fn a_sensor_that_disappears_keeps_its_line_and_collects_gaps() {
        // A controller that was unplugged. The gap in the chart is the truth
        // about that hour, and it may be plugged back in.
        let mut history = History::new(10);
        history.record(
            1000,
            &inventory(&["a/temp/0", "usb/x/temp/0"]),
            &readings(&[("a/temp/0", Some(40.0)), ("usb/x/temp/0", Some(30.0))]),
        );
        history.record(
            2000,
            &inventory(&["a/temp/0"]),
            &readings(&[("a/temp/0", Some(41.0))]),
        );

        let slice = history.read(&[id("usb/x/temp/0")], None, None);
        assert_eq!(slice.series[0].1.len(), 2);
        assert_eq!(slice.series[0].1[0], 30.0);
        assert!(slice.series[0].1[1].is_nan());
    }

    #[test]
    fn the_oldest_samples_fall_off_the_front() {
        // It is an hour, not a log. Running for a week must cost the same.
        let mut history = History::new(3);
        let inventory = inventory(&["a/temp/0"]);
        for step in 1..=5u32 {
            history.record(
                u64::from(step) * 1000,
                &inventory,
                &readings(&[("a/temp/0", Some(f64::from(step)))]),
            );
        }

        let slice = history.read(&[id("a/temp/0")], None, None);
        assert_eq!(slice.times, vec![3000, 4000, 5000]);
        assert_eq!(slice.series[0].1, vec![3.0, 4.0, 5.0]);
    }

    #[test]
    fn a_range_cuts_at_both_ends() {
        let mut history = History::new(10);
        let inventory = inventory(&["a/temp/0"]);
        for step in 1..=5u32 {
            history.record(
                u64::from(step) * 1000,
                &inventory,
                &readings(&[("a/temp/0", Some(f64::from(step)))]),
            );
        }

        let slice = history.read(&[id("a/temp/0")], Some(2000), Some(4000));
        assert_eq!(slice.times, vec![2000, 3000, 4000]);
        assert_eq!(slice.series[0].1, vec![2.0, 3.0, 4.0]);
    }

    #[test]
    fn a_range_with_nothing_in_it_is_empty_rather_than_wrong() {
        let mut history = History::new(10);
        history.record(
            1000,
            &inventory(&["a/temp/0"]),
            &readings(&[("a/temp/0", Some(40.0))]),
        );

        let slice = history.read(&[id("a/temp/0")], Some(5000), Some(6000));
        assert_eq!(slice.times, [] as [u64; 0]);
        assert_eq!(slice.series[0].1, [] as [f32; 0]);
    }

    #[test]
    fn an_identifier_nobody_has_heard_of_answers_with_nothing() {
        // A chart that asked for four lines gets four answers, and "nothing
        // recorded" is one of them. Leaving it out would shift the rest.
        let mut history = History::new(10);
        history.record(
            1000,
            &inventory(&["a/temp/0"]),
            &readings(&[("a/temp/0", Some(40.0))]),
        );

        let slice = history.read(&[id("a/temp/0"), id("nowhere/temp/9")], None, None);
        assert_eq!(slice.series.len(), 2);
        assert_eq!(slice.series[1].0, id("nowhere/temp/9"));
        assert_eq!(slice.series[1].1, [] as [f32; 0]);
    }

    #[test]
    fn the_number_of_series_is_bounded() {
        // A backend that invented an identifier every cycle would otherwise
        // cost memory without end.
        let mut history = History::new(5);
        for step in 0..(MAX_SERIES + 20) {
            let id = format!("made/up/temp/{step}");
            history.record(1000, &inventory(&[&id]), &readings(&[(&id, Some(1.0))]));
        }
        assert_eq!(history.series.len(), MAX_SERIES);
    }

    #[test]
    fn an_hour_at_one_second_is_the_capacity_the_data_model_says() {
        let recorder = Recorder::new(60, 1000);
        assert_eq!(recorder.hold().capacity, 3600);
    }

    #[test]
    fn a_cycle_of_zero_does_not_divide_by_it() {
        // From a configuration that says something impossible. A buffer of
        // some size beats a service that stops.
        let recorder = Recorder::new(60, 0);
        assert!(recorder.hold().capacity > 0);
    }

    /// A clock set back does not put a cycle in front of the ones before it.
    #[test]
    fn a_clock_set_back_does_not_reorder_the_record() {
        let inventory = inventory(&["a/temp/0"]);
        let mut history = History::new(60);
        assert_eq!(
            history.record(5000, &inventory, &readings(&[("a/temp/0", Some(40.0))])),
            5000
        );
        // A time server corrects the clock by four seconds.
        assert_eq!(
            history.record(1000, &inventory, &readings(&[("a/temp/0", Some(41.0))])),
            5000,
            "the cycle takes the last moment, not one before it"
        );
        assert_eq!(
            history.record(6000, &inventory, &readings(&[("a/temp/0", Some(42.0))])),
            6000
        );

        let slice = history.read(&[id("a/temp/0")], Some(4500), None);
        assert_eq!(slice.times, vec![5000, 5000, 6000], "all three, in order");
    }
}
