// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Measuring what a fan actually does (F-004).
//!
//! Start duty, stop duty, the speeds at either end and the curve between them
//! are not properties anybody can look up - they belong to one fan in one
//! machine with one cable. Calibration finds them by trying.
//!
//! # This module writes nothing
//!
//! It is a state machine: each tick it is given the current readings and
//! answers with the duty to apply next, or with a result, or with a reason to
//! stop. Whoever calls it does the writing, and is therefore the one bound by
//! rule 1 - a saved original state and a proven restoration. Keeping the
//! procedure separate from the writing is what lets an hour of ramping be
//! tested in a millisecond, and what keeps this crate free of hardware.
//!
//! # Why the order is down and then up
//!
//! A turning fan keeps turning below the duty it would need to start from
//! standstill - that is the fan's own hysteresis, and it is the reason the two
//! numbers differ at all. Ramping down finds where it gives up; only then, from
//! a genuine standstill, does ramping up find what it takes to get going. Doing
//! it the other way round measures the same number twice and calls it two.
//!
//! # When it stops early
//!
//! A calibration that goes wrong leaves a fan somewhere arbitrary, possibly
//! stopped. So it gives up rather than continue whenever it cannot see what it
//! is doing: no speed reading, the emergency rule in force, or a fan that will
//! not answer within the time it was given. Every one of those ends in
//! [`Step::Abort`], and the caller restores.
//!
//! # Seconds, not cycles
//!
//! How long a fan needs to reach a new speed is a property of the fan, not of
//! how often the loop runs. Counted in cycles, a loop at 100 ms gave it 0.4 s -
//! a stop duty measured before the fan had run down, and later regulated below
//! the duty at which it really stops - and a loop at ten seconds took up to 100
//! minutes for a run. So every call is told how long the duty before it was
//! held.

use std::time::Duration;

use crate::backend::Readings;
use crate::model::{ControlId, Duty, SensorId, SensorValue, Step as Elapsed};

/// How a calibration is run.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// How far the duty moves between measurements.
    ///
    /// Smaller is more precise and slower. Five per cent over a hundred is
    /// twenty steps, each of which has to settle.
    pub step_percent: f32,
    /// How long a duty is held before its speed is believed.
    ///
    /// A fan takes seconds to reach a new speed. Reading too early measures
    /// the previous duty and attributes it to the new one, which produces a
    /// curve that is wrong in a way that looks plausible.
    pub settle: Duration,
    /// Longest the whole run may take.
    ///
    /// A fan that never stops, or a tachometer that always reads zero, would
    /// otherwise ramp for ever.
    pub budget: Duration,
}

impl Default for Settings {
    /// What the cycle counts of before gave at the default cycle of a second:
    /// a duty held five seconds before it is read, ten minutes for the run.
    fn default() -> Self {
        Self {
            step_percent: 5.0,
            settle: Duration::from_secs(5),
            budget: Duration::from_secs(600),
        }
    }
}

/// What was measured.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    /// Lowest duty that gets the fan turning from standstill.
    pub start_percent: f32,
    /// Duty at which a turning fan gives up.
    ///
    /// Lower than [`Profile::start_percent`] on essentially every fan.
    pub stop_percent: f32,
    /// Speed at the lowest duty at which it still turned.
    pub min_rpm: u32,
    /// Speed at full duty.
    pub max_rpm: u32,
    /// Duty and speed at each measured point, from low to high.
    pub points: Vec<(f32, u32)>,
}

impl Profile {
    /// The duty that produces roughly this speed (F-017).
    ///
    /// Interpolates between measured points and stops at the ends: a speed
    /// below the slowest measured one is not reachable by asking for less
    /// duty, it is reachable only by stopping.
    pub fn duty_for_rpm(&self, rpm: u32) -> Option<Duty> {
        let first = self.points.first()?;
        let last = self.points.last()?;
        if rpm <= first.1 {
            return Some(Duty::new(first.0));
        }
        if rpm >= last.1 {
            return Some(Duty::new(last.0));
        }

        let upper = self.points.iter().position(|(_, speed)| *speed >= rpm)?;
        let (right_duty, right_rpm) = *self.points.get(upper)?;
        let (left_duty, left_rpm) = *self.points.get(upper.checked_sub(1)?)?;
        if right_rpm == left_rpm {
            return Some(Duty::new(left_duty));
        }

        #[expect(
            clippy::cast_precision_loss,
            reason = "fan speeds are a few thousand, exact in f32"
        )]
        let share = (rpm - left_rpm) as f32 / (right_rpm - left_rpm) as f32;
        Some(Duty::new(left_duty + share * (right_duty - left_duty)))
    }
}

impl Profile {
    /// The speed this duty produces, roughly (F-017).
    ///
    /// The other direction of [`Profile::duty_for_rpm`], and it exists for a
    /// different job: this one is for showing rather than for driving. An
    /// editor working in rpm has to draw a fan's floor and its ceiling
    /// somewhere, and both of those are duties.
    pub fn rpm_for_duty(&self, duty: Duty) -> Option<u32> {
        let percent = duty.percent();
        let first = self.points.first()?;
        let last = self.points.last()?;
        if percent <= first.0 {
            return Some(first.1);
        }
        if percent >= last.0 {
            return Some(last.1);
        }

        let upper = self.points.iter().position(|(at, _)| *at >= percent)?;
        let (right_duty, right_rpm) = *self.points.get(upper)?;
        let (left_duty, left_rpm) = *self.points.get(upper.checked_sub(1)?)?;
        if right_duty <= left_duty {
            return Some(left_rpm);
        }

        let share = (percent - left_duty) / (right_duty - left_duty);
        #[expect(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "fan speeds are a few thousand; the share is between 0 and 1"
        )]
        // In f32, not as a difference of the two counts: the speeds are ordered
        // by duty here, not by speed, and a fan measured a little slower at the
        // higher duty - noise, a fan settling - made it a subtraction below
        // nought. The result is clamped by the cast.
        let rpm = (left_rpm as f32 + share * (right_rpm as f32 - left_rpm as f32)).round() as u32;
        Some(rpm)
    }
}

/// Why a calibration stopped without a result.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Abort {
    /// The tachometer stopped reporting.
    #[error("no speed reading - calibrating a fan nobody can see is guessing")]
    NoSpeedReading,
    /// The fan never turned, even at full duty.
    #[error("the fan did not turn at full duty - nothing to calibrate")]
    NeverTurned,
    /// The emergency rule took hold.
    ///
    /// `security-model.md`: a calibration deliberately runs fans slowly and
    /// sometimes stops them, which is the last thing a hot machine needs.
    #[error("the emergency rule is in force")]
    Emergency,
    /// The speed did not follow the duty: barely faster at full than at the
    /// lowest duty it turned at, or slower (ADR-0173).
    ///
    /// What a wrong register map looks like from the outside - the duty went
    /// somewhere, the fan stayed where the board had it - and what an output
    /// that drives its fan the wrong way round looks like. Either way nothing
    /// that relies on the duty can work.
    #[error("the speed did not follow the duty: {slowest} rpm at the lowest, {fastest} at full")]
    DoesNotFollow {
        /// The speed at the lowest duty it still turned at.
        slowest: u32,
        /// The speed at full duty.
        fastest: u32,
    },
    /// The run took longer than it was allowed to.
    #[error("the run exceeded its budget of {budget_s} s")]
    OutOfBudget {
        /// The budget that was exceeded, in seconds.
        budget_s: u64,
    },
}

/// What the caller should do next.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Apply this duty, then call again next cycle.
    Apply(Duty),
    /// The measurement is complete.
    Done(Box<Profile>),
    /// Stop and restore the control.
    Abort(Abort),
}

/// Which part of the run is under way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// At full duty, establishing that the fan turns and how fast.
    Full,
    /// Stepping down until it gives up.
    Down,
    /// Stepping up from standstill until it starts.
    Up,
}

/// A calibration in progress.
#[derive(Debug, Clone)]
pub struct Calibration {
    control: ControlId,
    tachometer: SensorId,
    settings: Settings,
    phase: Phase,
    duty: f32,
    /// Whether a duty has been handed out yet: the first call stands for no
    /// time at all, because nothing was held before it.
    ticked: bool,
    /// How long the current duty has been held, in seconds.
    held_s: f32,
    /// How long the run has taken so far, in seconds.
    spent_s: f32,
    max_rpm: u32,
    stop_percent: Option<f32>,
    last_turning: Option<(f32, u32)>,
    points: Vec<(f32, u32)>,
}

impl Calibration {
    /// Starts measuring one control against one tachometer.
    pub fn start(control: ControlId, tachometer: SensorId, settings: Settings) -> Self {
        Self {
            control,
            tachometer,
            settings,
            phase: Phase::Full,
            duty: 100.0,
            ticked: false,
            held_s: 0.0,
            spent_s: 0.0,
            max_rpm: 0,
            stop_percent: None,
            last_turning: None,
            points: Vec::new(),
        }
    }

    /// The control being measured.
    pub fn control(&self) -> &ControlId {
        &self.control
    }

    /// The duty currently applied.
    pub fn duty(&self) -> Duty {
        Duty::new(self.duty)
    }

    /// Advances by one cycle, `elapsed` after the one before.
    ///
    /// `emergency` comes from the regulator, because a calibration that runs
    /// fans slowly while a machine overheats is exactly the wrong thing to be
    /// doing.
    pub fn tick(&mut self, readings: &Readings, emergency: bool, elapsed: Elapsed) -> Step {
        if emergency {
            return Step::Abort(Abort::Emergency);
        }

        if self.ticked {
            self.held_s += elapsed.seconds();
            self.spent_s += elapsed.seconds();
        }
        self.ticked = true;
        if self.spent_s > self.settings.budget.as_secs_f32() {
            return Step::Abort(Abort::OutOfBudget {
                budget_s: self.settings.budget.as_secs(),
            });
        }

        let Some(rpm) = readings
            .get(&self.tachometer)
            .and_then(SensorValue::as_valid)
        else {
            return Step::Abort(Abort::NoSpeedReading);
        };
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a speed below zero is not a speed, and no fan reaches four billion"
        )]
        let rpm = rpm.max(0.0) as u32;

        // Let the fan reach the duty before believing what it reads.
        if self.held_s < self.settings.settle.as_secs_f32() {
            return Step::Apply(self.duty());
        }

        self.measure(rpm)
    }

    /// Records a settled measurement and decides where to go next.
    fn measure(&mut self, rpm: u32) -> Step {
        match self.phase {
            Phase::Full => {
                if rpm == 0 {
                    return Step::Abort(Abort::NeverTurned);
                }
                self.max_rpm = rpm;
                self.points.push((self.duty, rpm));
                self.last_turning = Some((self.duty, rpm));
                self.phase = Phase::Down;
                self.move_to(self.duty - self.settings.step_percent)
            }
            Phase::Down => {
                if rpm > 0 {
                    self.points.push((self.duty, rpm));
                    self.last_turning = Some((self.duty, rpm));
                    if self.duty <= 0.0 {
                        // It still turns at nought, so it cannot be stopped by
                        // duty at all. That is a real answer, not a failure.
                        self.stop_percent = Some(0.0);
                        return self.finish();
                    }
                    return self.move_to(self.duty - self.settings.step_percent);
                }

                // It gave up here.
                self.stop_percent = Some(self.duty);
                self.phase = Phase::Up;
                // Start from a standstill, which is the whole point of the
                // second pass, and climb from there.
                self.move_to(self.duty + self.settings.step_percent)
            }
            Phase::Up => {
                if rpm > 0 {
                    return self.finish_with_start(self.duty);
                }
                if self.duty >= 100.0 {
                    // It turned at full duty a moment ago and will not start
                    // now. Rather than report an impossible profile, say so.
                    return Step::Abort(Abort::NeverTurned);
                }
                self.move_to(self.duty + self.settings.step_percent)
            }
        }
    }

    /// Applies a new duty and begins settling again.
    fn move_to(&mut self, duty: f32) -> Step {
        self.duty = duty.clamp(0.0, 100.0);
        self.held_s = 0.0;
        Step::Apply(self.duty())
    }

    /// Completes a run whose start duty is known.
    fn finish_with_start(&mut self, start_percent: f32) -> Step {
        let stop_percent = self.stop_percent.unwrap_or(start_percent);
        self.points.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.points
            .dedup_by(|a, b| (a.0 - b.0).abs() < f32::EPSILON);

        // The slowest speed at which it was still turning, which is what a
        // user needs to know before asking for anything below it.
        let min_rpm = self.last_turning.map_or(0, |(_, rpm)| rpm);

        // And whether the speed followed the duty at all (ADR-0173): a fan that
        // turned as fast at the lowest duty as at full, or faster, was not
        // driven by what was written.
        if !follows(min_rpm, self.max_rpm) {
            return Step::Abort(Abort::DoesNotFollow {
                slowest: min_rpm,
                fastest: self.max_rpm,
            });
        }

        Step::Done(Box::new(Profile {
            start_percent,
            stop_percent,
            min_rpm,
            max_rpm: self.max_rpm,
            points: self.points.clone(),
        }))
    }

    /// Completes a run of a fan that never stopped.
    fn finish(&mut self) -> Step {
        // It turns at every duty, so the duty that starts it is the lowest
        // there is. Reporting anything else would invent a threshold.
        self.finish_with_start(0.0)
    }
}

/// How much faster a fan has to turn at full duty than at the lowest duty
/// it still turns at, to count as following its output: a seventh more, and
/// a hundred revolutions a minute at least.
///
/// Chosen, not measured: a PWM fan spans two or three times its slowest speed
/// (the first proof, 2026-10-06: 1089 to 2428 rpm), a fan that holds its speed
/// whatever is written spans its own wobble (62 rpm there). The margin sits
/// between the two, wide enough for a fan that can only be slowed a little.
const FOLLOWS_BY_SHARE: f32 = 1.15;
const FOLLOWS_BY_RPM: u32 = 100;

/// Whether the speed at full duty is clearly above the slowest.
fn follows(slowest: u32, fastest: u32) -> bool {
    #[expect(
        clippy::cast_precision_loss,
        reason = "speeds of a few thousand revolutions a minute"
    )]
    let enough = fastest as f32 >= slowest as f32 * FOLLOWS_BY_SHARE;
    enough && fastest >= slowest.saturating_add(FOLLOWS_BY_RPM)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control() -> ControlId {
        ControlId::new("mock/board/control/1").expect("id")
    }

    fn tachometer() -> SensorId {
        SensorId::new("mock/board/fan/1").expect("id")
    }

    /// A fan with the behaviour real fans have: it keeps turning below the
    /// duty it needs to start, and its speed follows the duty above that.
    struct Fan {
        start: f32,
        stop: f32,
        turning: bool,
    }

    impl Fan {
        fn new(start: f32, stop: f32) -> Self {
            Self {
                start,
                stop,
                turning: false,
            }
        }

        fn rpm_at(&mut self, duty: f32) -> u32 {
            if self.turning {
                if duty < self.stop {
                    self.turning = false;
                }
            } else if duty >= self.start {
                self.turning = true;
            }

            if self.turning {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "a simulated speed, small and positive"
                )]
                let rpm = (300.0 + duty * 15.0) as u32;
                rpm
            } else {
                0
            }
        }
    }

    /// One second, which is what every pass of these tests stands for.
    fn second() -> Elapsed {
        Elapsed::of_seconds(1.0)
    }

    /// Runs a calibration to completion against a simulated fan.
    fn run(mut fan: Fan, settings: &Settings) -> Result<Profile, Abort> {
        let mut calibration = Calibration::start(control(), tachometer(), settings.clone());
        let mut duty = 100.0;

        for _ in 0..settings.budget.as_secs() + 10 {
            let mut readings = Readings::new();
            readings.set(
                tachometer(),
                SensorValue::valid(f64::from(fan.rpm_at(duty))),
            );

            match calibration.tick(&readings, false, second()) {
                Step::Apply(next) => duty = next.percent(),
                Step::Done(profile) => return Ok(*profile),
                Step::Abort(reason) => return Err(reason),
            }
        }
        panic!("the calibration never finished");
    }

    /// Runs a calibration against a fan whose speed is a function of the duty.
    fn run_with(speed: impl Fn(f32) -> u32, settings: &Settings) -> Result<Profile, Abort> {
        let mut calibration = Calibration::start(control(), tachometer(), settings.clone());
        let mut duty = 100.0;
        for _ in 0..settings.budget.as_secs() + 10 {
            let mut readings = Readings::new();
            readings.set(tachometer(), SensorValue::valid(f64::from(speed(duty))));
            match calibration.tick(&readings, false, second()) {
                Step::Apply(next) => duty = next.percent(),
                Step::Done(profile) => return Ok(*profile),
                Step::Abort(reason) => return Err(reason),
            }
        }
        panic!("the calibration never finished");
    }

    /// ADR-0173: a fan the output does not drive - it turns where the board has
    /// it, whatever is written - and one driven the wrong way round both end
    /// the run, and nothing is stored.
    #[test]
    fn a_fan_that_does_not_follow_ends_the_run() {
        let held = run_with(|_| 1200, &Settings::default());
        assert!(
            matches!(
                held,
                Err(Abort::DoesNotFollow {
                    slowest: 1200,
                    fastest: 1200
                })
            ),
            "{held:?}"
        );
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a simulated speed, small and positive"
        )]
        let backwards = run_with(|duty| (2400.0 - duty * 10.0) as u32, &Settings::default());
        assert!(
            matches!(backwards, Err(Abort::DoesNotFollow { .. })),
            "{backwards:?}"
        );
        // A fan that spans little, but clearly, still follows.
        assert!(follows(1000, 1200));
        assert!(!follows(1000, 1080));
    }

    #[test]
    fn a_fan_reports_a_higher_start_than_stop_duty() {
        // The property that makes two numbers necessary rather than one. A
        // turning fan keeps turning below the duty it needs to get going, and
        // a calibration that measured only one direction would never see it.
        let profile = run(Fan::new(35.0, 20.0), &Settings::default()).expect("profile");
        assert!(
            profile.start_percent > profile.stop_percent,
            "start {} %, stop {} %",
            profile.start_percent,
            profile.stop_percent
        );
        assert!((profile.start_percent - 35.0).abs() <= 5.0);
        assert!((profile.stop_percent - 20.0).abs() <= 5.0);
    }

    #[test]
    fn the_measured_points_climb_and_cover_the_range() {
        let profile = run(Fan::new(35.0, 20.0), &Settings::default()).expect("profile");
        assert!(profile.points.len() > 5, "{:?}", profile.points);
        for pair in profile.points.windows(2) {
            assert!(pair[0].0 < pair[1].0, "duties must climb: {pair:?}");
        }
        assert!(profile.max_rpm > profile.min_rpm);
    }

    /// A speed measured a little lower at the higher duty - noise, a fan still
    /// settling - is read between its neighbours, not wrapped below nought. It
    /// panicked in a debug build and gave four billion rpm in a release one.
    #[test]
    fn a_speed_that_dips_between_two_duties_is_read_between_them() {
        let profile = Profile {
            start_percent: 20.0,
            stop_percent: 15.0,
            min_rpm: 800,
            max_rpm: 900,
            points: vec![(20.0, 900), (40.0, 800)],
        };
        assert_eq!(profile.rpm_for_duty(Duty::new(30.0)), Some(850));
    }

    #[test]
    fn a_speed_can_be_turned_back_into_a_duty() {
        // F-017: a curve may work in revolutions once this exists.
        let profile = run(Fan::new(35.0, 20.0), &Settings::default()).expect("profile");
        let middle = u32::midpoint(profile.min_rpm, profile.max_rpm);
        let duty = profile.duty_for_rpm(middle).expect("duty");
        assert!(
            duty.percent() > 0.0 && duty.percent() <= 100.0,
            "{duty:?} for {middle} rpm"
        );

        // Beyond either end it stops rather than extrapolating.
        let fastest = profile.duty_for_rpm(profile.max_rpm + 5_000).expect("fast");
        assert!((fastest.percent() - 100.0).abs() < 0.001);
    }

    #[test]
    fn a_fan_that_never_turns_is_reported_rather_than_measured() {
        let mut calibration = Calibration::start(control(), tachometer(), Settings::default());
        let mut readings = Readings::new();
        readings.set(tachometer(), SensorValue::valid(0.0));

        let mut last = None;
        for _ in 0..20 {
            last = Some(calibration.tick(&readings, false, second()));
        }
        assert_eq!(last, Some(Step::Abort(Abort::NeverTurned)));
    }

    #[test]
    fn a_tachometer_that_goes_quiet_stops_the_run() {
        // Calibrating a fan nobody can see is guessing, and the guess would be
        // written into a profile and trusted afterwards.
        let mut calibration = Calibration::start(control(), tachometer(), Settings::default());
        assert_eq!(
            calibration.tick(&Readings::new(), false, second()),
            Step::Abort(Abort::NoSpeedReading)
        );
    }

    #[test]
    fn the_emergency_rule_stops_a_run_immediately() {
        // A calibration runs fans slowly and sometimes stops them, which is
        // the last thing a machine at its thermal limit needs.
        let mut calibration = Calibration::start(control(), tachometer(), Settings::default());
        let mut readings = Readings::new();
        readings.set(tachometer(), SensorValue::valid(1200.0));
        assert_eq!(
            calibration.tick(&readings, true, second()),
            Step::Abort(Abort::Emergency)
        );
    }

    #[test]
    fn a_run_that_will_not_finish_gives_up() {
        // A fan that never stops however low the duty goes would otherwise
        // ramp for ever.
        let settings = Settings {
            budget: Duration::from_secs(12),
            settle: Duration::from_secs(10),
            ..Settings::default()
        };
        let mut calibration = Calibration::start(control(), tachometer(), settings);
        let mut readings = Readings::new();
        readings.set(tachometer(), SensorValue::valid(1200.0));

        let mut last = None;
        for _ in 0..20 {
            last = Some(calibration.tick(&readings, false, second()));
        }
        assert!(
            matches!(last, Some(Step::Abort(Abort::OutOfBudget { .. }))),
            "{last:?}"
        );
    }

    /// The same settle time, two loops ten times apart: the duty is held for the same
    /// seconds. Counted in cycles, the fast loop read each step after a tenth of the
    /// time.
    #[test]
    fn a_shorter_cycle_waits_just_as_long() {
        let held_for = |cycle: f32| {
            let mut calibration = Calibration::start(control(), tachometer(), Settings::default());
            let mut readings = Readings::new();
            readings.set(tachometer(), SensorValue::valid(1800.0));
            let mut waited = 0.0;
            loop {
                match calibration.tick(&readings, false, Elapsed::of_seconds(cycle)) {
                    Step::Apply(duty) if (duty.percent() - 100.0).abs() < 0.01 => waited += cycle,
                    _ => return waited,
                }
            }
        };
        let slow = held_for(1.0);
        let fast = held_for(0.1);
        assert!((slow - 5.0).abs() < 0.01, "{slow} s");
        assert!((fast - slow).abs() < 0.15, "{fast} s against {slow} s");
    }

    #[test]
    fn a_fan_that_cannot_be_stopped_by_duty_is_a_result_not_a_failure() {
        // Plenty of fans keep turning at nought per cent. That is worth
        // knowing and recording, not worth refusing.
        let profile = run(Fan::new(0.0, 0.0), &Settings::default()).expect("profile");
        assert!((profile.stop_percent).abs() < 0.001);
        assert!((profile.start_percent).abs() < 0.001);
        assert!(profile.min_rpm > 0, "it was still turning at the bottom");
    }

    #[test]
    fn settling_is_waited_out_before_anything_is_believed() {
        // Reading too early measures the previous duty and attributes it to
        // the new one - a curve that is wrong in a way that looks right.
        let settings = Settings {
            settle: Duration::from_secs(3),
            ..Settings::default()
        };
        let mut calibration = Calibration::start(control(), tachometer(), settings);
        let mut readings = Readings::new();
        readings.set(tachometer(), SensorValue::valid(1800.0));

        // The first three ticks hold the duty steady.
        for _ in 0..3 {
            assert_eq!(
                calibration.tick(&readings, false, second()),
                Step::Apply(Duty::new(100.0))
            );
        }
        // Only the fourth, three seconds in, acts on what it read.
        assert_ne!(
            calibration.tick(&readings, false, second()),
            Step::Apply(Duty::new(100.0))
        );
    }
}
