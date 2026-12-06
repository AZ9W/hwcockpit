// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Whether the source of the emergency rule can be believed (ADR-0081).
//!
//! The rule watches the processor's temperature, and the only failure it used
//! to notice was a value that stopped arriving: [`crate::sampling`] marks one
//! stale after three missed intervals. Two others pass that test, and both
//! leave a rule that shows itself armed and can never take hold - while the
//! curves on the same sensor settle at their lowest:
//!
//! - **A number no processor reports.** An AMD `Tctl` word of nought reads as 0
//!   °C, and nothing on the way questions it (that a failed read looks like
//!   this is an assumption, not a measurement).
//! - **A number that no longer moves.** The source answers on time, with the
//!   same value, however hard the processor works.
//!
//! A source that fails either is treated as one that went stale: its reading
//! is no longer valid, the rule says its source is lost, and every curve on it
//! goes to its error behaviour (ADR-0025). The check sits here, where the
//! readings are gathered, and not in the driver: what range a temperature
//! can be in is a statement about processors, not about a chip.
//!
//! # Frozen is not the same as steady
//!
//! An idle notebook can sit at 45 °C for ten minutes, and an Intel processor
//! reports whole degrees, so a value that stays exactly the same is not on its
//! own a fault. It is one when the processor's load swung meanwhile: work
//! moves a real temperature, at least by the one degree it takes to show.

use std::collections::HashMap;
use std::ops::RangeInclusive;

use crate::backend::Readings;
use crate::model::{SensorId, SensorKind, SensorStatus, SensorValue, Step};

/// The temperatures a processor can report, in degrees Celsius (ADR-0081).
///
/// Below five degrees is colder than any room a running computer sits in;
/// above 130 is past the point at which every current processor has shut
/// itself down. A value outside is a read that went wrong.
pub const PLAUSIBLE_CELSIUS: RangeInclusive<f64> = 5.0..=130.0;

/// The temperatures any sensor can report that a curve follows, in degrees
/// Celsius (ADR-0206).
///
/// Wider than [`PLAUSIBLE_CELSIUS`], which is the processor's: a curve may
/// follow water, air or a drive, colder than a room or below freezing. What
/// lies outside is what an input with nothing on it reads - 127 °C, or a
/// sentinel far below - and not a temperature.
pub const CURVE_CELSIUS: RangeInclusive<f64> = -40.0..=125.0;

/// What a sensor of `kind` can report, where its kind bounds it (ADR-0206):
/// temperatures to [`CURVE_CELSIUS`], loads to a percentage. Other kinds are
/// not bounded here.
pub fn plausible_for(kind: SensorKind) -> Option<RangeInclusive<f64>> {
    match kind {
        SensorKind::Temperature => Some(CURVE_CELSIUS),
        SensorKind::Load => Some(0.0..=100.0),
        _ => None,
    }
}

/// Screens the sources of the curves for the range of their kind, pass by
/// pass (ADR-0206).
///
/// Only the range: a reading that stands still is shown, not doubted here -
/// a steady water temperature is no fault. What is outside its range loses
/// its validity before any curve reads it, so the outputs it drives go to
/// their error behaviour (ADR-0025), as for a sensor that failed.
#[derive(Debug, Clone, Default)]
pub struct CurveScreen {
    ranges: HashMap<SensorId, RangeInclusive<f64>>,
}

impl CurveScreen {
    /// A screen over these sources, each with its kind; a kind with no range
    /// is left out.
    pub fn new(sources: impl IntoIterator<Item = (SensorId, SensorKind)>) -> Self {
        Self {
            ranges: sources
                .into_iter()
                .filter_map(|(id, kind)| plausible_for(kind).map(|range| (id, range)))
                .collect(),
        }
    }

    /// Takes the validity from every source outside its range, and returns
    /// them with what they read.
    pub fn screen(&self, readings: &mut Readings) -> Vec<(SensorId, f64)> {
        let mut doubted = Vec::new();
        for (id, range) in &self.ranges {
            let Some(value) = readings.get(id).and_then(SensorValue::as_valid) else {
                continue;
            };
            if !range.contains(&value) {
                readings.set(
                    id.clone(),
                    SensorValue {
                        value,
                        status: SensorStatus::Unavailable,
                    },
                );
                doubted.push((id.clone(), value));
            }
        }
        doubted.sort_by(|left, right| left.0.cmp(&right.0));
        doubted
    }
}

/// How long the source may report exactly the same value before it is
/// looked at as frozen, in seconds (ADR-0081): ten minutes.
pub const FROZEN_AFTER_S: f32 = 600.0;

/// How far the processor's load must have swung, between its lowest and its
/// highest, while the source stood still, in percentage points (ADR-0081).
///
/// The load is the mean of every core's (ADR-0049). Twenty points is a program
/// starting or an update running - enough work to move a real temperature by
/// the one degree it takes to show, and more than the background of an idle
/// system. Decided on 2026-10-03 from three proposals (10, 20, 40):
/// lower catches a frozen source sooner and risks taking a steady one for it,
/// higher is never wrong and may never notice.
pub const LOAD_SWING: f64 = 20.0;

/// Why a source of the emergency rule is not believed this pass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Doubt {
    /// Outside [`PLAUSIBLE_CELSIUS`].
    OutOfRange {
        /// What it reported.
        celsius: f64,
    },
    /// The same value for [`FROZEN_AFTER_S`] while the load swung by at least
    /// [`LOAD_SWING`].
    Frozen {
        /// The value it stands at.
        celsius: f64,
        /// How far the load swung meanwhile, in percentage points.
        load_swing: f64,
    },
}

impl Doubt {
    /// A language-neutral code, the same for every pass the doubt lasts.
    pub fn code(self) -> &'static str {
        match self {
            Self::OutOfRange { .. } => "out_of_range",
            Self::Frozen { .. } => "frozen",
        }
    }
}

/// What has been seen of one source since its value last changed.
#[derive(Debug, Clone, Copy)]
struct Watch {
    /// The value, compared exactly: a change of a tenth is a change.
    celsius: f64,
    /// How long it has stood there, in seconds.
    for_s: f32,
    /// The lowest and the highest load meanwhile, once there was one.
    load: Option<(f64, f64)>,
}

impl Watch {
    fn new(celsius: f64, load: Option<f64>) -> Self {
        Self {
            celsius,
            for_s: 0.0,
            load: load.map(|load| (load, load)),
        }
    }

    fn swing(&self) -> f64 {
        self.load.map_or(0.0, |(lowest, highest)| highest - lowest)
    }
}

/// Screens the sources of the emergency rule, pass by pass.
#[derive(Debug, Clone, Default)]
pub struct SourceScreen {
    sources: Vec<SensorId>,
    /// The load of each core, whose mean is the processor's load.
    load: Vec<SensorId>,
    watches: HashMap<SensorId, Watch>,
}

impl SourceScreen {
    /// A screen over these sources, with no load to judge a frozen value by
    /// until [`Self::follow_load`] names one.
    pub fn new(sources: Vec<SensorId>) -> Self {
        Self {
            sources,
            ..Self::default()
        }
    }

    /// The sensors whose mean is the processor's load (ADR-0049).
    ///
    /// Without any, a frozen value cannot be told from a steady one, and is
    /// not called frozen: the range is still checked.
    pub fn follow_load(&mut self, load: Vec<SensorId>) {
        self.load = load;
    }

    /// Checks every source in `readings`, standing for `elapsed`, and takes
    /// the validity from each one it does not believe.
    ///
    /// Returns those, with why - every pass for as long as it lasts, so that
    /// whoever says it can say it once.
    pub fn screen(&mut self, readings: &mut Readings, elapsed: Step) -> Vec<(SensorId, Doubt)> {
        let load = self.load(readings);
        let mut doubts = Vec::new();
        for source in &self.sources {
            let Some(celsius) = readings.get(source).and_then(SensorValue::as_valid) else {
                // A gap is a change: whatever arrives next starts afresh.
                self.watches.remove(source);
                continue;
            };
            if !PLAUSIBLE_CELSIUS.contains(&celsius) {
                self.watches.remove(source);
                readings.set(source.clone(), SensorValue::unavailable());
                doubts.push((source.clone(), Doubt::OutOfRange { celsius }));
                continue;
            }

            if let Some(load_swing) =
                stands_still(&mut self.watches, source, celsius, load, elapsed)
            {
                // Stale and not unavailable: there is a value, and it is the
                // one a source that stopped arriving would have left.
                readings.set(
                    source.clone(),
                    SensorValue {
                        value: celsius,
                        status: SensorStatus::Stale,
                    },
                );
                doubts.push((
                    source.clone(),
                    Doubt::Frozen {
                        celsius,
                        load_swing,
                    },
                ));
            }
        }
        doubts
    }

    /// The processor's load this pass: the mean of the cores that have one.
    fn load(&self, readings: &Readings) -> Option<f64> {
        mean_load(&self.load, readings)
    }
}

/// The processor's load in `readings`: the mean of the cores that have one.
fn mean_load(cores: &[SensorId], readings: &Readings) -> Option<f64> {
    let loads: Vec<f64> = cores
        .iter()
        .filter_map(|core| readings.get(core).and_then(SensorValue::as_valid))
        .collect();
    #[expect(
        clippy::cast_precision_loss,
        reason = "a count of cores, far below where a float loses whole numbers"
    )]
    let count = loads.len() as f64;
    (!loads.is_empty()).then(|| loads.iter().sum::<f64>() / count)
}

/// Notes one pass of `source` at `celsius`, and answers how far the load
/// swung if the value now counts as frozen: the same for
/// [`FROZEN_AFTER_S`] while the load swung by at least [`LOAD_SWING`]
/// (ADR-0081). Any change starts the watch again.
fn stands_still(
    watches: &mut HashMap<SensorId, Watch>,
    source: &SensorId,
    celsius: f64,
    load: Option<f64>,
    elapsed: Step,
) -> Option<f64> {
    let watch = watches
        .entry(source.clone())
        .or_insert_with(|| Watch::new(celsius, load));
    if watch.celsius.to_bits() != celsius.to_bits() {
        *watch = Watch::new(celsius, load);
        return None;
    }
    watch.for_s += elapsed.seconds();
    if let Some(now) = load {
        watch.load = Some(watch.load.map_or((now, now), |(lowest, highest)| {
            (lowest.min(now), highest.max(now))
        }));
    }
    (watch.for_s >= FROZEN_AFTER_S && watch.swing() >= LOAD_SWING).then(|| watch.swing())
}

/// Watches the temperatures the curves follow for a value that no longer
/// moves (ADR-0212).
///
/// The emergency rule's measure - [`FROZEN_AFTER_S`] unchanged while the
/// load swung by [`LOAD_SWING`] - and nothing taken away: the reading stays
/// valid and the curve goes on following it (ADR-0206). A temperature in
/// whole degrees can stand that still without anything being wrong with it,
/// so what is found is said and marked, not acted on.
#[derive(Debug, Clone, Default)]
pub struct StillWatch {
    sources: Vec<SensorId>,
    /// The load of each core, whose mean is the processor's load.
    load: Vec<SensorId>,
    watches: HashMap<SensorId, Watch>,
}

impl StillWatch {
    /// A watch over these sources, each with its kind; only temperatures
    /// are kept. Nothing is called frozen until [`Self::follow_load`] names
    /// the load to judge by.
    pub fn new(sources: impl IntoIterator<Item = (SensorId, SensorKind)>) -> Self {
        let mut watch = Self::default();
        watch.watch_over(sources);
        watch
    }

    /// Watches these sources from now on, each with its kind; only
    /// temperatures are kept. A source watched before goes on where it
    /// stood - a new plan does not start its ten minutes again - and one
    /// left out is forgotten.
    pub fn watch_over(&mut self, sources: impl IntoIterator<Item = (SensorId, SensorKind)>) {
        let mut sources: Vec<SensorId> = sources
            .into_iter()
            .filter(|(_, kind)| *kind == SensorKind::Temperature)
            .map(|(id, _)| id)
            .collect();
        sources.sort();
        sources.dedup();
        self.watches.retain(|source, _| sources.contains(source));
        self.sources = sources;
    }

    /// Whether `source` is one of those watched.
    pub fn watches(&self, source: &SensorId) -> bool {
        self.sources.contains(source)
    }

    /// The sensors whose mean is the processor's load (ADR-0049).
    pub fn follow_load(&mut self, load: Vec<SensorId>) {
        self.load = load;
    }

    /// Notes this pass's readings, standing for `elapsed`, and returns every
    /// source that stands still, with its value - every pass for as long as
    /// it lasts, in the order of the sources.
    pub fn watch(&mut self, readings: &Readings, elapsed: Step) -> Vec<(SensorId, f64)> {
        let load = mean_load(&self.load, readings);
        let mut still = Vec::new();
        for source in &self.sources {
            let Some(celsius) = readings.get(source).and_then(SensorValue::as_valid) else {
                // A gap is a change: whatever arrives next starts afresh.
                self.watches.remove(source);
                continue;
            };
            if stands_still(&mut self.watches, source, celsius, load, elapsed).is_some() {
                still.push((source.clone(), celsius));
            }
        }
        still
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR-0206: a curve's source outside the range of its kind is not
    /// believed; inside it, and of a kind without a range, it is left alone.
    #[test]
    fn a_curve_s_source_outside_its_kind_s_range_is_not_believed() {
        let board = SensorId::new("lpc/nct6798d/temp/3").expect("id");
        let water = SensorId::new("ext/wasser-bruecke/wasser-ein").expect("id");
        let fan = SensorId::new("lpc/nct6798d/fan/0").expect("id");
        let screen = CurveScreen::new([
            (board.clone(), SensorKind::Temperature),
            (water.clone(), SensorKind::Temperature),
            (fan.clone(), SensorKind::Speed),
        ]);
        let mut readings = Readings::new();
        readings.set(board.clone(), SensorValue::valid(127.0));
        readings.set(water.clone(), SensorValue::valid(-5.0));
        readings.set(fan.clone(), SensorValue::valid(20_000.0));

        assert_eq!(screen.screen(&mut readings), vec![(board.clone(), 127.0)]);
        assert_eq!(
            readings.get(&board).map(|value| value.status),
            Some(SensorStatus::Unavailable)
        );
        assert!(
            readings
                .get(&water)
                .and_then(SensorValue::as_valid)
                .is_some()
        );
        assert!(readings.get(&fan).and_then(SensorValue::as_valid).is_some());
    }

    fn source() -> SensorId {
        SensorId::new("cpu/0/temp/tctl").expect("id")
    }

    fn core(index: usize) -> SensorId {
        SensorId::new(format!("cpu/0/load/core-{index}")).expect("id")
    }

    fn screen() -> SourceScreen {
        let mut screen = SourceScreen::new(vec![source()]);
        screen.follow_load(vec![core(0), core(1)]);
        screen
    }

    fn readings(celsius: f64, load: f64) -> Readings {
        let mut readings = Readings::new();
        readings.set(source(), SensorValue::valid(celsius));
        readings.set(core(0), SensorValue::valid(load));
        readings.set(core(1), SensorValue::valid(load));
        readings
    }

    const SECOND: f32 = 1.0;

    /// Runs `passes` seconds of readings from `at`, and gives back the last
    /// pass's readings and doubts.
    fn run(
        screen: &mut SourceScreen,
        passes: u32,
        at: impl Fn(u32) -> (f64, f64),
    ) -> (Readings, Vec<(SensorId, Doubt)>) {
        let mut last = (Readings::new(), Vec::new());
        for pass in 0..passes {
            let (celsius, load) = at(pass);
            let mut readings = readings(celsius, load);
            let doubts = screen.screen(&mut readings, Step::of_seconds(SECOND));
            last = (readings, doubts);
        }
        last
    }

    /// [`FROZEN_AFTER_S`] in passes of a second.
    const TEN_MINUTES: u32 = 600;

    #[test]
    fn ten_minutes_are_the_frozen_measure() {
        assert!((f64::from(FROZEN_AFTER_S) - f64::from(TEN_MINUTES)).abs() < f64::EPSILON);
    }

    /// A watch over a board's temperature and a fan, following the cores'
    /// load, as the loop builds one for its curves (ADR-0212).
    fn still_watch() -> StillWatch {
        let mut watch = StillWatch::new([
            (source(), SensorKind::Temperature),
            (
                SensorId::new("lpc/nct6798d/fan/0").expect("id"),
                SensorKind::Speed,
            ),
        ]);
        watch.follow_load(vec![core(0), core(1)]);
        watch
    }

    /// Runs `passes` seconds of readings through a still watch, and gives
    /// back the last pass's readings and what it found.
    fn watched_for(
        watch: &mut StillWatch,
        passes: u32,
        at: impl Fn(u32) -> (f64, f64),
    ) -> (Readings, Vec<(SensorId, f64)>) {
        let mut last = (Readings::new(), Vec::new());
        for pass in 0..passes {
            let (celsius, load) = at(pass);
            let readings = readings(celsius, load);
            let still = watch.watch(&readings, Step::of_seconds(SECOND));
            last = (readings, still);
        }
        last
    }

    /// ADR-0212: a curve's temperature that stands ten minutes while the
    /// load swings is found - and left valid, for the curve to follow.
    #[test]
    fn a_curve_s_temperature_that_stands_while_the_load_swings_is_found_and_kept() {
        let ten_minutes = TEN_MINUTES;
        let swinging = |pass: u32| (52.0, if pass.is_multiple_of(2) { 5.0 } else { 80.0 });

        let mut watch = still_watch();
        let (_, before) = watched_for(&mut watch, ten_minutes - 10, swinging);
        assert!(before.is_empty(), "not before the ten minutes are full");

        let mut watch = still_watch();
        let (readings, still) = watched_for(&mut watch, ten_minutes + 2, swinging);
        assert_eq!(still, vec![(source(), 52.0)]);
        assert_eq!(
            readings.get(&source()).and_then(SensorValue::as_valid),
            Some(52.0),
            "the reading stays valid"
        );
    }

    /// A value that stands while nothing happens is steady, and one that
    /// moves by a tenth is not frozen; a source without a load to judge by
    /// is never called frozen.
    #[test]
    fn a_curve_s_steady_or_moving_temperature_is_not_found() {
        let longer = TEN_MINUTES + 60;
        let (_, still) = watched_for(&mut still_watch(), longer, |_| (52.0, 10.0));
        assert!(still.is_empty(), "steady while idle");

        let (_, still) = watched_for(&mut still_watch(), longer, |pass| {
            (
                if pass % 300 == 299 { 52.1 } else { 52.0 },
                if pass.is_multiple_of(2) { 5.0 } else { 80.0 },
            )
        });
        assert!(still.is_empty(), "a change starts the ten minutes again");

        let mut blind = StillWatch::new([(source(), SensorKind::Temperature)]);
        let (_, still) = watched_for(&mut blind, longer, |pass| {
            (52.0, if pass.is_multiple_of(2) { 5.0 } else { 80.0 })
        });
        assert!(still.is_empty(), "no load followed, nothing called frozen");
    }

    /// A nought from a read that went wrong is not a cold processor.
    #[test]
    fn nought_degrees_is_not_believed() {
        let mut readings = readings(0.0, 10.0);
        let doubts = screen().screen(&mut readings, Step::of_seconds(SECOND));
        assert_eq!(doubts, vec![(source(), Doubt::OutOfRange { celsius: 0.0 })]);
        assert_eq!(
            readings.get(&source()).and_then(SensorValue::as_valid),
            None
        );
    }

    #[test]
    fn two_hundred_degrees_is_not_believed() {
        let mut readings = readings(200.0, 10.0);
        let doubts = screen().screen(&mut readings, Step::of_seconds(SECOND));
        assert_eq!(doubts[0].1.code(), "out_of_range");
        assert_eq!(
            readings.get(&source()).and_then(SensorValue::as_valid),
            None
        );
    }

    /// Both ends belong to the range, and an ordinary value passes untouched.
    #[test]
    fn a_plausible_value_is_left_alone() {
        for celsius in [5.0, 45.0, 130.0] {
            let mut readings = readings(celsius, 10.0);
            assert_eq!(
                screen().screen(&mut readings, Step::of_seconds(SECOND)),
                [] as [(SensorId, Doubt); 0]
            );
            assert_eq!(
                readings.get(&source()).and_then(SensorValue::as_valid),
                Some(celsius)
            );
        }
    }

    /// Ten minutes at exactly the same value while the load went from idle
    /// to busy and back: that is not a processor, and the value goes stale.
    #[test]
    fn a_value_frozen_while_the_load_swings_is_not_believed() {
        let mut screen = screen();
        let swinging = |pass: u32| (52.0, if pass % 60 < 30 { 5.0 } else { 60.0 });

        let (_, early) = run(&mut screen, 590, swinging);
        assert!(early.is_empty(), "not before ten minutes: {early:?}");

        let (readings, doubts) = run(&mut screen, 20, swinging);
        assert_eq!(doubts.len(), 1, "{doubts:?}");
        assert_eq!(doubts[0].1.code(), "frozen");
        let value = readings.get(&source()).expect("still there");
        assert_eq!(value.status, SensorStatus::Stale);
        assert_eq!(value.as_valid(), None);
    }

    /// The other half of ADR-0081: an idle machine whose temperature sits
    /// still while nothing happens is steady, not frozen.
    #[test]
    fn a_value_steady_while_the_load_rests_is_believed() {
        let mut screen = screen();
        let resting = |pass: u32| {
            (
                45.0,
                if pass % 60 < 30 {
                    2.0
                } else {
                    2.0 + LOAD_SWING - 1.0
                },
            )
        };

        let (readings, doubts) = run(&mut screen, 1200, resting);
        assert!(doubts.is_empty(), "{doubts:?}");
        assert_eq!(
            readings.get(&source()).and_then(SensorValue::as_valid),
            Some(45.0)
        );
    }

    /// Any change starts the ten minutes again, and a frozen source that moves
    /// is believed again at once - the curves on it then take their own time to
    /// come back (ADR-0025).
    #[test]
    fn a_change_starts_the_count_again() {
        let mut screen = screen();
        let swinging = |pass: u32| if pass % 60 < 30 { 5.0 } else { 60.0 };

        let (_, doubts) = run(&mut screen, 700, |pass| (52.0, swinging(pass)));
        assert_eq!(doubts.len(), 1);

        let (readings, doubts) = run(&mut screen, 1, |_| (53.0, 5.0));
        assert_eq!(doubts, [] as [(SensorId, Doubt); 0]);
        assert_eq!(
            readings.get(&source()).and_then(SensorValue::as_valid),
            Some(53.0)
        );

        let (_, doubts) = run(&mut screen, 590, |pass| (53.0, swinging(pass)));
        assert!(doubts.is_empty(), "the count started again: {doubts:?}");
    }

    /// Without a load to judge by, nothing is called frozen - the range is
    /// still checked.
    #[test]
    fn without_a_load_nothing_is_called_frozen() {
        let mut screen = SourceScreen::new(vec![source()]);
        let (_, doubts) = run(&mut screen, 1200, |_| (52.0, 0.0));
        assert_eq!(doubts, [] as [(SensorId, Doubt); 0]);

        let mut readings = readings(0.0, 0.0);
        assert_eq!(
            screen.screen(&mut readings, Step::of_seconds(SECOND)).len(),
            1
        );
    }
}
