// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Proving on a machine that a chip is written as its map says (ADR-0173,
//! S4).
//!
//! What the first proof did by hand on the test machine (ADR-0100), done by
//! the service for one output with a fan and a speed sensor, in four parts:
//!
//! 1. **Watched** while the board regulates it: where the speed stands, and
//!    how far it wobbles by itself.
//! 2. **Driven** to a duty well away from where it stands: the speed has to
//!    change by clearly more than that wobble, and in the direction the duty
//!    went.
//! 3. **Handed back**, and every byte the hand-back puts back checked - by
//!    the caller, who holds the hardware ([`Step::HandBack`]).
//! 4. **Watched again**: the board has it, and the speed returns to where it
//!    stood.
//!
//! # This module writes nothing
//!
//! As with [`crate::calibration`] and [`crate::identify`]: each tick it is
//! given the readings and answers with what to do. Whoever calls it writes,
//! hands back and checks (AGENTS.md, rule 1).
//!
//! # Seconds, not cycles
//!
//! Every part is held for a time, and every call is told how long the one
//! before it lasted.
//!
//! # The thresholds
//!
//! Decided on 2026-10-18. A change counts where it is at least 150 rpm and
//! 15 % of the speed it started from - the thresholds of the identification
//! (ADR-0016) - and more than three times the wobble watched before; the
//! factor three is chosen, not measured. The speed has returned where it
//! stays within 10 % of where it started, 100 rpm at least, for
//! [`Settings::returned_for`], within [`Settings::return_within`] of the
//! hand-back.

use std::time::Duration;

use crate::backend::Readings;
use crate::model::{Duty, SensorId, SensorValue, Step as Elapsed};

/// How a proof is run.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// How long the speed is watched before anything is written.
    pub watch: Duration,
    /// How long the driven duty is held before it is measured.
    pub settle: Duration,
    /// How long the driven speed is measured over, averaged.
    pub measure: Duration,
    /// Smallest change, in rpm, that counts.
    pub min_change_rpm: f64,
    /// Smallest change as a share of the speed it started from.
    pub min_change_share: f64,
    /// How many times the watched wobble a change has to exceed.
    pub wobble_factor: f64,
    /// How long after the hand-back the speed may take to return.
    pub return_within: Duration,
    /// How long it has to stay where it started to count as returned.
    pub returned_for: Duration,
    /// How far from where it started counts as there, as a share...
    pub return_share: f64,
    /// ... and in rpm at least.
    pub return_rpm: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            watch: Duration::from_secs(10),
            settle: Duration::from_secs(8),
            measure: Duration::from_secs(5),
            min_change_rpm: 150.0,
            min_change_share: 0.15,
            wobble_factor: 3.0,
            return_within: Duration::from_secs(30),
            returned_for: Duration::from_secs(3),
            return_share: 0.10,
            return_rpm: 100.0,
        }
    }
}

/// The duty an output standing at or below this is driven up from; above it,
/// down (decided on 2026-10-18).
const UP_TO: f32 = 60.0;

/// Where an output is driven when it is driven up.
const HIGH: f32 = 100.0;

/// Where an output is driven when it is driven down - never below what the
/// fan needs.
const LOW: f32 = 40.0;

/// How far a graphics card's cooler is driven from where its card holds it,
/// in points, at least (ADR-0188).
const AWAY_POINTS: f32 = 30.0;

/// Where a graphics card's cooler is driven otherwise (ADR-0188).
const AWAY_TO: f32 = 80.0;

/// The level to drive a graphics card's cooler to, from the level its card
/// holds it at (decided on 2026-10-21, ADR-0188): 80 %, or that level plus
/// 30 points, whichever is further from it - each held to the range the
/// card takes, `lowest` to `highest`; on a tie the higher.
///
/// Measured on the GTX 1650: found at 43 %, so 80 %, 37 points up.
#[expect(
    clippy::disallowed_methods,
    reason = "a card's levels are whole percentages it reports (`card_duty` in the service), never `NaN`"
)]
pub fn away_from(standing: f32, (lowest, highest): (f32, f32)) -> Duty {
    let within = |level: f32| level.max(lowest).min(highest.max(lowest));
    let eighty = within(AWAY_TO);
    let further = within(standing + AWAY_POINTS);
    if (eighty - standing).abs() > (further - standing).abs() {
        Duty::new(eighty)
    } else {
        Duty::new(further)
    }
}

/// Why a proof cannot be run on an output at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    /// A pump that already runs high: driving it down is the one thing a
    /// pump must not have done to it, and up there is no room to show a
    /// change. Another output proves the chip as well.
    #[error("a pump already running high cannot be driven far enough")]
    PumpRunsHigh,
}

/// The duty to drive an output to, from where it stands (decided on
/// 2026-10-18): up to full from 60 % or below, or where nothing says where it
/// stands; down to 40 % from above, never below `floor` - the fan's stored
/// minimum or start. A pump only up.
///
/// # Errors
///
/// [`Refusal::PumpRunsHigh`] for a pump standing above 60 %.
#[expect(
    clippy::disallowed_methods,
    reason = "a floor that is not a number gives way to `LOW`, where the proof drives a fan without a floor as well"
)]
pub fn target(standing: Option<f32>, floor: Option<f32>, pump: bool) -> Result<Duty, Refusal> {
    match standing {
        Some(percent) if percent > UP_TO => {
            if pump {
                return Err(Refusal::PumpRunsHigh);
            }
            Ok(Duty::new(floor.map_or(LOW, |floor| floor.max(LOW))))
        }
        _ => Ok(Duty::new(HIGH)),
    }
}

/// What a proof that passed measured.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// The duty the output was driven to.
    pub duty: Duty,
    /// The speed while the board had it, averaged.
    pub before_rpm: f64,
    /// How far it wobbled by itself meanwhile, highest less lowest.
    pub wobble_rpm: f64,
    /// The speed at the driven duty, averaged.
    pub driven_rpm: f64,
    /// The speed once the board had it again, averaged.
    pub after_rpm: f64,
}

/// Why a proof stopped without passing.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Abort {
    /// The emergency rule took hold.
    #[error("the emergency rule is in force")]
    Emergency,
    /// The speed sensor gave nothing to measure.
    #[error("the speed sensor gave no reading")]
    NoSpeed,
    /// The speed did not change clearly, or changed the wrong way.
    #[error("the speed did not follow the duty: {before:.0} rpm before, {driven:.0} driven")]
    DidNotMove {
        /// The speed while the board had it.
        before: f64,
        /// The speed at the driven duty.
        driven: f64,
    },
    /// After the hand-back the output did not hold what was saved.
    #[error("the output did not hold its saved bytes after the hand-back")]
    NotAsFound,
    /// The speed did not return to where it stood.
    #[error("the speed did not return: {before:.0} rpm before, {after:.0} after")]
    DidNotReturn {
        /// The speed while the board had it.
        before: f64,
        /// The last speed read after the hand-back, nought where none was.
        after: f64,
    },
}

/// What the caller should do next.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Write nothing; the board regulates. Call again next cycle.
    Watch,
    /// Apply this duty, then call again next cycle.
    Apply(Duty),
    /// Hand the output back, check it with the saved state, and say how
    /// that went with [`Proof::handed_back`].
    HandBack,
    /// Passed.
    Done(Outcome),
    /// Stop. Where the output is still taken over, hand it back.
    Abort(Abort),
}

/// Which part is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Before,
    Driven,
    HandingBack,
    Returning,
}

/// Lowest, highest, sum and count of the speeds read so far.
#[derive(Debug, Clone, Copy, Default)]
struct Spread {
    low: f64,
    high: f64,
    sum: f64,
    count: u32,
}

impl Spread {
    fn add(&mut self, rpm: f64) {
        if self.count == 0 {
            self.low = rpm;
            self.high = rpm;
        } else {
            self.low = self.low.min(rpm);
            self.high = self.high.max(rpm);
        }
        self.sum += rpm;
        self.count += 1;
    }

    fn average(&self) -> Option<f64> {
        (self.count > 0).then(|| self.sum / f64::from(self.count))
    }
}

/// A proof in progress.
#[derive(Debug, Clone)]
pub struct Proof {
    tachometer: SensorId,
    duty: Duty,
    /// Whether the duty drives the output up, so that the speed has to
    /// rise, or down.
    up: bool,
    settings: Settings,
    part: Part,
    /// Whether a step has been handed out yet: the first call stands for no
    /// time at all.
    begun: bool,
    /// How long the current part has run, in seconds.
    held_s: f32,
    before: Spread,
    driven: Spread,
    /// Whether the hand-back held, once the caller has said.
    as_found: Option<bool>,
    /// How long the speed has stayed where it started, in seconds.
    home_s: f32,
    home: Spread,
    last_rpm: Option<f64>,
}

impl Proof {
    /// Starts a proof that drives the output to `duty` - see [`target`] -
    /// and measures it by `tachometer`: up where the duty is full, down
    /// otherwise, as [`target`] chooses.
    pub fn start(tachometer: SensorId, duty: Duty, settings: Settings) -> Self {
        Self::start_from(tachometer, duty, None, settings)
    }

    /// [`Proof::start`], for an output known to stand at `standing`: the
    /// speed has to rise where the duty is above it, and fall where it is
    /// below - a graphics card's cooler driven to 80 % from 43 % is driven up
    /// (ADR-0188, [`away_from`]). Without a standing, as [`Proof::start`].
    pub fn start_from(
        tachometer: SensorId,
        duty: Duty,
        standing: Option<f32>,
        settings: Settings,
    ) -> Self {
        let up = standing.map_or(duty.percent() >= HIGH, |standing| duty.percent() > standing);
        Self {
            tachometer,
            duty,
            up,
            settings,
            part: Part::Before,
            begun: false,
            held_s: 0.0,
            before: Spread::default(),
            driven: Spread::default(),
            as_found: None,
            home_s: 0.0,
            home: Spread::default(),
            last_rpm: None,
        }
    }

    /// The duty the output is driven to.
    pub fn duty(&self) -> Duty {
        self.duty
    }

    /// Whether the output is taken over at this point - for a caller that
    /// has to decide whether stopping means handing it back.
    pub fn holds_the_output(&self) -> bool {
        matches!(self.part, Part::Driven | Part::HandingBack)
    }

    /// The caller says how the hand-back went: whether the output held what
    /// was saved.
    pub fn handed_back(&mut self, as_found: bool) {
        self.as_found = Some(as_found);
    }

    /// One cycle, `elapsed` after the one before.
    pub fn tick(&mut self, readings: &Readings, emergency: bool, elapsed: Elapsed) -> Step {
        if emergency {
            return Step::Abort(Abort::Emergency);
        }
        let rpm = readings
            .get(&self.tachometer)
            .and_then(SensorValue::as_valid);
        if let Some(rpm) = rpm {
            self.last_rpm = Some(rpm);
        }
        // The first call has nothing behind it to measure.
        if !self.begun {
            self.begun = true;
            return Step::Watch;
        }
        self.held_s += elapsed.seconds();
        match self.part {
            Part::Before => self.before(rpm),
            Part::Driven => self.driven(rpm),
            Part::HandingBack => self.handing_back(),
            Part::Returning => self.returning(rpm, elapsed),
        }
    }

    fn before(&mut self, rpm: Option<f64>) -> Step {
        if let Some(rpm) = rpm {
            self.before.add(rpm);
        }
        if self.held_s < self.settings.watch.as_secs_f32() {
            return Step::Watch;
        }
        if self.before.average().is_none() {
            return Step::Abort(Abort::NoSpeed);
        }
        self.part = Part::Driven;
        self.held_s = 0.0;
        Step::Apply(self.duty)
    }

    fn driven(&mut self, rpm: Option<f64>) -> Step {
        if self.held_s > self.settings.settle.as_secs_f32()
            && let Some(rpm) = rpm
        {
            self.driven.add(rpm);
        }
        let until = self.settings.settle.saturating_add(self.settings.measure);
        if self.held_s < until.as_secs_f32() {
            return Step::Apply(self.duty);
        }
        let (Some(before), Some(driven)) = (self.before.average(), self.driven.average()) else {
            return Step::Abort(Abort::NoSpeed);
        };
        if !self.moved(before, driven) {
            return Step::Abort(Abort::DidNotMove { before, driven });
        }
        self.part = Part::HandingBack;
        self.held_s = 0.0;
        Step::HandBack
    }

    /// Whether the speed changed clearly, and the way the duty went.
    fn moved(&self, before: f64, driven: f64) -> bool {
        let change = if self.up {
            driven - before
        } else {
            before - driven
        };
        let wobble = self.before.high - self.before.low;
        change >= self.settings.min_change_rpm
            && change >= self.settings.min_change_share * before
            && change > self.settings.wobble_factor * wobble
    }

    /// Waits for the caller to say how the hand-back went - at once for a
    /// chip, a few rounds later for a graphics card, whose writer confirms
    /// when the card reports what it was found with (ADR-0176) - but no
    /// longer than [`Settings::return_within`]: a hand-back that is never
    /// confirmed is one that did not hold.
    fn handing_back(&mut self) -> Step {
        match self.as_found {
            None if self.held_s >= self.settings.return_within.as_secs_f32() => {
                Step::Abort(Abort::NotAsFound)
            }
            None => Step::HandBack,
            Some(false) => Step::Abort(Abort::NotAsFound),
            Some(true) => {
                self.part = Part::Returning;
                self.held_s = 0.0;
                Step::Watch
            }
        }
    }

    fn returning(&mut self, rpm: Option<f64>, elapsed: Elapsed) -> Step {
        let before = self.before.average().unwrap_or(0.0);
        let near = (before * self.settings.return_share).max(self.settings.return_rpm);
        match rpm {
            Some(rpm) if (rpm - before).abs() <= near => {
                self.home_s += elapsed.seconds();
                self.home.add(rpm);
            }
            _ => {
                self.home_s = 0.0;
                self.home = Spread::default();
            }
        }
        if self.home_s >= self.settings.returned_for.as_secs_f32()
            && let Some(after) = self.home.average()
        {
            return Step::Done(Outcome {
                duty: self.duty,
                before_rpm: before,
                wobble_rpm: self.before.high - self.before.low,
                driven_rpm: self.driven.average().unwrap_or(0.0),
                after_rpm: after,
            });
        }
        if self.held_s >= self.settings.return_within.as_secs_f32() {
            return Step::Abort(Abort::DidNotReturn {
                before,
                after: self.last_rpm.unwrap_or(0.0),
            });
        }
        Step::Watch
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sensor() -> SensorId {
        SensorId::new("mock/board/fan/1").expect("identifier")
    }

    /// Runs a proof against a fan that answers `speed(driven, handed_back,
    /// tick)`, given whether the duty is on it and whether it has been handed
    /// back, with the hand-back answered `as_found`.
    fn run(
        duty: Duty,
        speed: impl Fn(bool, bool, u32) -> Option<f64>,
        as_found: bool,
    ) -> (Step, Vec<Step>) {
        let mut proof = Proof::start(sensor(), duty, Settings::default());
        let mut readings = Readings::new();
        let mut back = false;
        let mut steps = Vec::new();
        for tick in 0..200 {
            let step = proof.tick(&readings, false, Elapsed::of_seconds(1.0));
            let driven = match &step {
                Step::Watch => false,
                Step::Apply(_) => true,
                Step::HandBack => {
                    back = true;
                    proof.handed_back(as_found);
                    false
                }
                Step::Done(_) | Step::Abort(_) => return (step, steps),
            };
            steps.push(step);
            readings = Readings::new();
            if let Some(rpm) = speed(driven, back, tick) {
                readings.set(sensor(), SensorValue::valid(rpm));
            }
        }
        panic!("the proof should have ended");
    }

    /// A fan at 800 rpm under the board, wobbling by 20, at 1800 driven.
    fn fan(driven: bool, tick: u32) -> f64 {
        if driven {
            1800.0
        } else {
            800.0 + f64::from(tick % 3) * 10.0
        }
    }

    #[test]
    fn a_fan_that_moves_and_comes_back_passes() {
        let (step, steps) = run(Duty::new(100.0), |d, _, t| Some(fan(d, t)), true);
        let Step::Done(outcome) = step else {
            panic!("{step:?}");
        };
        assert!((outcome.before_rpm - 810.0).abs() < 5.0, "{outcome:?}");
        assert!((outcome.wobble_rpm - 20.0).abs() < 0.01);
        assert!((outcome.driven_rpm - 1800.0).abs() < 0.01);
        assert!((outcome.after_rpm - 810.0).abs() < 15.0);
        // Watched before anything was written, then driven, then one
        // hand-back, then watched.
        assert_eq!(steps.first(), Some(&Step::Watch));
        assert_eq!(
            steps.iter().filter(|step| **step == Step::HandBack).count(),
            1
        );
        let first_write = steps.iter().position(|step| matches!(step, Step::Apply(_)));
        assert_eq!(first_write, Some(10), "ten seconds watched first");
    }

    #[test]
    fn a_fan_that_does_not_move_fails_and_is_handed_back_by_the_caller() {
        let (step, _) = run(Duty::new(100.0), |_, _, _| Some(800.0), true);
        assert!(
            matches!(step, Step::Abort(Abort::DidNotMove { .. })),
            "{step:?}"
        );
    }

    /// Driven up and slower: the wrong way round, an inverted scale.
    #[test]
    fn a_fan_that_moves_the_wrong_way_fails() {
        let (step, _) = run(
            Duty::new(100.0),
            |driven, _, _| Some(if driven { 400.0 } else { 800.0 }),
            true,
        );
        assert!(
            matches!(step, Step::Abort(Abort::DidNotMove { .. })),
            "{step:?}"
        );
    }

    /// A change within three times the wobble is the fan's own noise.
    #[test]
    fn a_change_within_the_wobble_does_not_count() {
        let (step, _) = run(
            Duty::new(100.0),
            |driven, _, tick| {
                Some(if driven {
                    1100.0
                } else {
                    800.0 + f64::from(tick % 2) * 120.0
                })
            },
            true,
        );
        assert!(
            matches!(step, Step::Abort(Abort::DidNotMove { .. })),
            "{step:?}"
        );
    }

    #[test]
    fn a_hand_back_that_left_bytes_behind_fails() {
        let (step, _) = run(Duty::new(100.0), |d, _, t| Some(fan(d, t)), false);
        assert_eq!(step, Step::Abort(Abort::NotAsFound));
    }

    /// The board does not take it back: the fan stays where it was driven.
    #[test]
    fn a_speed_that_does_not_return_fails() {
        let (step, _) = run(
            Duty::new(100.0),
            |driven, back, _| Some(if driven || back { 1800.0 } else { 800.0 }),
            true,
        );
        assert!(
            matches!(step, Step::Abort(Abort::DidNotReturn { .. })),
            "{step:?}"
        );
    }

    #[test]
    fn no_reading_is_no_proof() {
        let (step, _) = run(Duty::new(100.0), |_, _, _| None, true);
        assert_eq!(step, Step::Abort(Abort::NoSpeed));
    }

    /// Driven down from where it stood high, the speed has to fall.
    #[test]
    fn a_fan_driven_down_has_to_slow() {
        let (step, _) = run(
            Duty::new(40.0),
            |driven, _, _| Some(if driven { 900.0 } else { 1800.0 }),
            true,
        );
        assert!(matches!(step, Step::Done(_)), "{step:?}");
    }

    #[test]
    fn the_emergency_rule_stops_it() {
        let mut proof = Proof::start(sensor(), Duty::new(100.0), Settings::default());
        assert_eq!(
            proof.tick(&Readings::new(), true, Elapsed::of_seconds(1.0)),
            Step::Abort(Abort::Emergency)
        );
    }

    /// ADR-0188: 80 %, or the found level plus 30 points, whichever is
    /// further from it, within the card's range.
    #[test]
    fn a_card_s_cooler_is_driven_well_away_from_where_its_card_holds_it() {
        let range = (41.0, 100.0);
        let percent = |standing| away_from(standing, range).percent();
        assert!((percent(43.0) - 80.0).abs() < f32::EPSILON, "the GTX 1650");
        assert!((percent(60.0) - 90.0).abs() < f32::EPSILON, "plus thirty");
        assert!((percent(75.0) - 100.0).abs() < f32::EPSILON, "to its top");
        assert!(
            (percent(95.0) - 80.0).abs() < f32::EPSILON,
            "down, where up is no room"
        );
        assert!(
            (away_from(43.0, (41.0, 70.0)).percent() - 70.0).abs() < f32::EPSILON,
            "never past what the card takes"
        );
    }

    /// Driven up to 80 % from 43 %, the speed has to rise; falling is the
    /// wrong way round.
    #[test]
    fn a_duty_above_where_it_stands_has_to_raise_the_speed() {
        let run_from = |speed: fn(bool) -> f64| {
            let mut proof =
                Proof::start_from(sensor(), Duty::new(80.0), Some(43.0), Settings::default());
            let mut readings = Readings::new();
            for _ in 0..200 {
                let step = proof.tick(&readings, false, Elapsed::of_seconds(1.0));
                let driven = match &step {
                    Step::Apply(_) => true,
                    Step::HandBack => {
                        proof.handed_back(true);
                        false
                    }
                    Step::Watch => false,
                    Step::Done(_) | Step::Abort(_) => return step,
                };
                readings = Readings::new();
                readings.set(sensor(), SensorValue::valid(speed(driven)));
            }
            panic!("the proof should have ended");
        };
        assert!(matches!(
            run_from(|driven| if driven { 3470.0 } else { 1990.0 }),
            Step::Done(_)
        ));
        assert!(matches!(
            run_from(|driven| if driven { 1000.0 } else { 1990.0 }),
            Step::Abort(Abort::DidNotMove { .. })
        ));
    }

    /// A hand-back the caller never confirms is not waited for longer than
    /// the speed may take to return: it did not hold.
    #[test]
    fn a_hand_back_never_confirmed_fails() {
        let mut proof = Proof::start(sensor(), Duty::new(100.0), Settings::default());
        let mut readings = Readings::new();
        let mut last = Step::Watch;
        for _ in 0..200 {
            last = proof.tick(&readings, false, Elapsed::of_seconds(1.0));
            let driven = matches!(last, Step::Apply(_));
            if matches!(last, Step::Done(_) | Step::Abort(_)) {
                break;
            }
            readings = Readings::new();
            readings.set(sensor(), SensorValue::valid(fan(driven, 0)));
        }
        assert_eq!(last, Step::Abort(Abort::NotAsFound));
    }

    #[test]
    fn the_target_follows_where_the_output_stands() {
        let percent = |standing, floor, pump| target(standing, floor, pump).map(Duty::percent);
        assert_eq!(percent(Some(35.0), None, false), Ok(100.0));
        assert_eq!(percent(Some(60.0), None, false), Ok(100.0));
        assert_eq!(percent(None, None, false), Ok(100.0), "nothing said: up");
        assert_eq!(percent(Some(80.0), None, false), Ok(40.0));
        assert_eq!(
            percent(Some(80.0), Some(55.0), false),
            Ok(55.0),
            "the floor"
        );
        assert_eq!(percent(Some(40.0), None, true), Ok(100.0), "a pump up");
        assert_eq!(percent(Some(80.0), None, true), Err(Refusal::PumpRunsHigh));
    }
}
