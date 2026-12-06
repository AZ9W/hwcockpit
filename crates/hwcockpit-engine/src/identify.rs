// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Finding out which speed sensor a fan output drives (F-003, ADR-0016).
//!
//! On a mainboard the cable decides which fan hangs on which header, and a
//! Y-cable or a header without a tachometer signal breaks any fixed rule. So
//! the output is asked: held at two duties in turn, it is watched for which
//! speed sensors follow.
//!
//! # Two duties the procedure sets itself
//!
//! Not one jump from wherever the output was. Where the board keeps a header
//! is not something every backend can say, and a fan the firmware already
//! runs at full speed would show no jump at all. So the output goes to
//! [`Settings::high`], then to [`Settings::low`], and each sensor is compared
//! with itself between the two. The duty it started at does not matter.
//!
//! # This module writes nothing
//!
//! As with [`crate::calibration`]: each tick it is given the readings and
//! answers with the duty to apply, with the result, or with a reason to stop.
//! Whoever calls it does the writing and the restoring (AGENTS.md, rule 1).
//!
//! # Seconds, not cycles
//!
//! Each duty is held for a time, and every call is told how long the one before
//! it lasted: a fan spins down in seconds whatever the cycle of the loop.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::backend::Readings;
use crate::model::{ControlId, Duty, SensorId, SensorValue, Step as Elapsed};

/// How an identification is run (ADR-0016, "Ausführung").
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// The first duty: full speed.
    pub high: Duty,
    /// The second duty: clearly below it, never below what the fan needs.
    pub low: Duty,
    /// How long each duty is held before anything is measured - long enough
    /// for a fan to spin up or run down.
    pub settle: Duration,
    /// How long each duty is measured over after that, averaged.
    pub measure: Duration,
    /// Smallest drop, in rpm, that counts as following.
    pub min_drop_rpm: f64,
    /// Smallest drop as a share of the speed at the high duty.
    pub min_drop_share: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            high: Duty::new(100.0),
            low: Duty::new(60.0),
            // Five and three cycles of a second, as they were counted before.
            settle: Duration::from_secs(5),
            measure: Duration::from_secs(3),
            min_drop_rpm: 150.0,
            min_drop_share: 0.15,
        }
    }
}

impl Settings {
    /// The low duty for a control that needs at least `floor` to turn - its
    /// stored minimum or start - with room above it: ten points over the
    /// floor when that is above sixty, at most eighty (ADR-0016).
    #[must_use]
    #[expect(
        clippy::disallowed_methods,
        reason = "the comparison below is false for a floor that is not a number, so the one it lets through is a number"
    )]
    pub fn with_floor(mut self, floor: Option<f32>) -> Self {
        if let Some(floor) = floor
            && floor + 10.0 > self.low.percent()
        {
            self.low = Duty::new((floor + 10.0).min(80.0));
        }
        self
    }
}

/// A speed sensor that followed the output, and how far.
#[derive(Debug, Clone, PartialEq)]
pub struct Follower {
    /// The sensor.
    pub sensor: SensorId,
    /// Its average speed while the output was at the high duty.
    pub high_rpm: f64,
    /// Its average speed while the output was at the low duty.
    pub low_rpm: f64,
}

impl Follower {
    /// How far it dropped between the two duties.
    pub fn drop_rpm(&self) -> f64 {
        self.high_rpm - self.low_rpm
    }
}

/// Why an identification stopped without a result.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Abort {
    /// The emergency rule took hold: a machine at its limit is no place to
    /// hold a fan at a lower duty, even for seconds.
    #[error("the emergency rule is in force")]
    Emergency,
}

/// What the caller should do next.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Apply this duty, then call again next cycle.
    Apply(Duty),
    /// Done: every sensor that followed, the clearest first. Empty when none
    /// did - no fan on the header, or one without a tachometer signal.
    Done(Vec<Follower>),
    /// Stop and restore the control.
    Abort(Abort),
}

/// Sums of valid readings per sensor.
type Sums = BTreeMap<SensorId, (f64, u32)>;

/// Which duty is being held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    High,
    Low,
}

/// An identification in progress.
#[derive(Debug, Clone)]
pub struct Identification {
    control: ControlId,
    sensors: Vec<SensorId>,
    settings: Settings,
    phase: Phase,
    /// Whether a duty has been handed out yet: the first call stands for no
    /// time at all, because nothing was held before it.
    applied: bool,
    /// How long the current duty has been held, in seconds.
    held_s: f32,
    high: Sums,
    low: Sums,
}

impl Identification {
    /// Starts identifying which of `sensors` the control drives.
    pub fn start(control: ControlId, sensors: Vec<SensorId>, settings: Settings) -> Self {
        Self {
            control,
            sensors,
            settings,
            phase: Phase::High,
            applied: false,
            held_s: 0.0,
            high: Sums::new(),
            low: Sums::new(),
        }
    }

    /// The control being identified.
    pub fn control(&self) -> &ControlId {
        &self.control
    }

    /// The duty in force for the current cycle - for a caller reporting
    /// progress.
    pub fn duty(&self) -> Duty {
        match self.phase {
            Phase::High => self.settings.high,
            Phase::Low => self.settings.low,
        }
    }

    /// One cycle, `elapsed` after the one before: given what the sensors read
    /// after the last duty, the next.
    ///
    /// The first call has no duty behind it yet and measures nothing.
    pub fn tick(&mut self, readings: &Readings, emergency: bool, elapsed: Elapsed) -> Step {
        if emergency {
            return Step::Abort(Abort::Emergency);
        }
        // The readings of this call belong to the duty applied last time,
        // held for `elapsed` more.
        if self.applied {
            self.held_s += elapsed.seconds();
            if self.held_s > self.settings.settle.as_secs_f32() {
                let sums = match self.phase {
                    Phase::High => &mut self.high,
                    Phase::Low => &mut self.low,
                };
                for sensor in &self.sensors {
                    if let Some(rpm) = readings.get(sensor).and_then(SensorValue::as_valid) {
                        let entry = sums.entry(sensor.clone()).or_insert((0.0, 0));
                        entry.0 += rpm;
                        entry.1 += 1;
                    }
                }
            }
            if self.held_s
                >= self
                    .settings
                    .settle
                    .saturating_add(self.settings.measure)
                    .as_secs_f32()
            {
                match self.phase {
                    Phase::High => {
                        self.phase = Phase::Low;
                        self.held_s = 0.0;
                    }
                    Phase::Low => return Step::Done(self.followers()),
                }
            }
        }
        self.applied = true;
        Step::Apply(self.duty())
    }

    /// Every sensor that followed, the clearest first.
    fn followers(&self) -> Vec<Follower> {
        let average = |sums: &Sums, sensor: &SensorId| {
            sums.get(sensor)
                .filter(|(_, count)| *count > 0)
                .map(|(sum, count)| sum / f64::from(*count))
        };
        let mut followers: Vec<Follower> = self
            .sensors
            .iter()
            .filter_map(|sensor| {
                let high_rpm = average(&self.high, sensor)?;
                let low_rpm = average(&self.low, sensor)?;
                let drop = high_rpm - low_rpm;
                let clear = high_rpm > 0.0
                    && drop >= self.settings.min_drop_rpm
                    && drop >= self.settings.min_drop_share * high_rpm;
                clear.then(|| Follower {
                    sensor: sensor.clone(),
                    high_rpm,
                    low_rpm,
                })
            })
            .collect();
        followers.sort_by(|a, b| b.drop_rpm().total_cmp(&a.drop_rpm()));
        followers
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sensor(id: &str) -> SensorId {
        SensorId::new(id).expect("identifier")
    }

    /// Runs an identification against fans that answer the duty the way the
    /// closure says, per sensor.
    fn run(
        sensors: &[&str],
        answer: impl Fn(&str, f32) -> Option<f64>,
        settings: Settings,
    ) -> Step {
        let ids: Vec<SensorId> = sensors.iter().map(|id| sensor(id)).collect();
        let mut identification = Identification::start(
            ControlId::new("mock/board/control/1").expect("identifier"),
            ids.clone(),
            settings,
        );
        let mut readings = Readings::new();
        for _ in 0..100 {
            match identification.tick(&readings, false, Elapsed::of_seconds(1.0)) {
                Step::Apply(duty) => {
                    readings = Readings::new();
                    for id in &ids {
                        if let Some(rpm) = answer(id.as_str(), duty.percent()) {
                            readings.set(id.clone(), SensorValue::valid(rpm));
                        }
                    }
                }
                other => return other,
            }
        }
        panic!("the identification should have ended");
    }

    /// A fan that turns 300 rpm plus 15 per per cent.
    fn fan(duty: f32) -> f64 {
        300.0 + 15.0 * f64::from(duty)
    }

    #[test]
    fn the_one_fan_that_follows_is_named() {
        let step = run(
            &["fan/1", "fan/2", "fan/3"],
            |id, duty| match id {
                "fan/2" => Some(fan(duty)),
                // Driven by something else: steady whatever this output does.
                "fan/1" => Some(1100.0),
                _ => Some(0.0),
            },
            Settings::default(),
        );
        let Step::Done(followers) = step else {
            panic!("{step:?}");
        };
        assert_eq!(followers.len(), 1, "{followers:?}");
        assert_eq!(followers[0].sensor, sensor("fan/2"));
        assert!((followers[0].high_rpm - 1800.0).abs() < 0.01);
        assert!((followers[0].low_rpm - 1200.0).abs() < 0.01);
    }

    /// A fan the board already ran at full speed shows the same drop: the
    /// comparison is between the two duties set here, not with the start.
    #[test]
    fn a_fan_already_at_full_speed_is_found_all_the_same() {
        let step = run(&["fan/1"], |_, duty| Some(fan(duty)), Settings::default());
        assert!(matches!(step, Step::Done(followers) if followers.len() == 1));
    }

    /// A Y-cable: two sensors follow, both are named, the clearer first.
    #[test]
    fn two_fans_on_one_output_are_both_named() {
        let step = run(
            &["fan/1", "fan/2"],
            |id, duty| match id {
                "fan/1" => Some(fan(duty)),
                _ => Some(fan(duty) * 0.8),
            },
            Settings::default(),
        );
        let Step::Done(followers) = step else {
            panic!("{step:?}");
        };
        let named: Vec<&str> = followers.iter().map(|f| f.sensor.as_str()).collect();
        assert_eq!(named, vec!["fan/1", "fan/2"]);
    }

    /// Nothing on the header, or a fan without a tachometer signal: an empty
    /// answer rather than a guess.
    #[test]
    fn nothing_that_follows_is_an_empty_answer() {
        let step = run(
            &["fan/1", "fan/2"],
            |id, _| (id == "fan/1").then_some(900.0),
            Settings::default(),
        );
        assert_eq!(step, Step::Done(Vec::new()));
    }

    /// Wobble is not following: a drop below the thresholds does not count.
    #[test]
    fn a_small_wobble_does_not_count_as_following() {
        let step = run(
            &["fan/1"],
            |_, duty| Some(if duty > 90.0 { 1000.0 } else { 920.0 }),
            Settings::default(),
        );
        assert_eq!(step, Step::Done(Vec::new()));
    }

    /// Nothing is measured while a duty settles: a fan still spinning down
    /// must not be averaged as if it were already there.
    #[test]
    fn readings_while_settling_are_not_measured() {
        let settings = Settings {
            settle: Duration::from_secs(2),
            measure: Duration::from_secs(1),
            ..Settings::default()
        };
        let mut identification = Identification::start(
            ControlId::new("mock/board/control/1").expect("identifier"),
            vec![sensor("fan/1")],
            settings,
        );
        let mut duties = Vec::new();
        let mut readings = Readings::new();
        loop {
            match identification.tick(&readings, false, Elapsed::of_seconds(1.0)) {
                Step::Apply(duty) => {
                    duties.push(duty.percent());
                    readings = Readings::new();
                    // Wildly off while settling, exact once settled.
                    let settled = duties.len() % 3 == 0;
                    let rpm = if settled { fan(duty.percent()) } else { 5000.0 };
                    readings.set(sensor("fan/1"), SensorValue::valid(rpm));
                }
                Step::Done(followers) => {
                    assert_eq!(duties, vec![100.0, 100.0, 100.0, 60.0, 60.0, 60.0]);
                    assert_eq!(followers.len(), 1);
                    assert!((followers[0].high_rpm - 1800.0).abs() < 0.01);
                    assert!((followers[0].low_rpm - 1200.0).abs() < 0.01);
                    return;
                }
                Step::Abort(abort) => panic!("{abort}"),
            }
        }
    }

    #[test]
    fn the_emergency_rule_stops_it() {
        let mut identification = Identification::start(
            ControlId::new("mock/board/control/1").expect("identifier"),
            vec![sensor("fan/1")],
            Settings::default(),
        );
        assert_eq!(
            identification.tick(&Readings::new(), true, Elapsed::of_seconds(1.0)),
            Step::Abort(Abort::Emergency)
        );
    }

    /// The same hold at a loop ten times as fast: each duty for the same
    /// seconds, so ten times as many passes.
    #[test]
    fn a_shorter_cycle_holds_each_duty_just_as_long() {
        let passes = |cycle: f32| {
            let mut identification = Identification::start(
                ControlId::new("mock/board/control/1").expect("identifier"),
                vec![sensor("fan/1")],
                Settings::default(),
            );
            let mut count = 0_u32;
            while let Step::Apply(_) =
                identification.tick(&Readings::new(), false, Elapsed::of_seconds(cycle))
            {
                count += 1;
                assert!(count < 1000, "it should end");
            }
            count
        };
        assert_eq!(passes(1.0), 16);
        let fast = passes(0.1);
        assert!((158..=162).contains(&fast), "{fast} passes");
    }

    /// The low duty keeps its distance from what the fan needs to turn.
    #[test]
    fn the_low_duty_stays_above_the_fans_floor() {
        let low = |floor| Settings::default().with_floor(floor).low.percent();
        assert!((low(None) - 60.0).abs() < 0.01);
        assert!((low(Some(35.0)) - 60.0).abs() < 0.01);
        assert!((low(Some(55.0)) - 65.0).abs() < 0.01);
        assert!((low(Some(75.0)) - 80.0).abs() < 0.01);
    }
}
