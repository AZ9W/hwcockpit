// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What holds for every input, not just the ones somebody thought of.
//!
//! The example tests beside the engine say "this reading gives that duty", and
//! they are the ones that catch a wrong number. These say "no reading gives a
//! duty outside the range", and they catch the reading nobody thought of - the
//! sensor that reports -273, the graph whose points are all at the same
//! temperature, the curve asked for a duty a thousand times a second.
//!
//! The test strategy has named `proptest` since it was written and nothing used
//! it. What it asks for is here: the output stays in range, a
//! rising curve never falls, a control never goes under its minimum while it
//! runs, and the emergency rule wins against everything.
//!
//! # How to read a failure
//!
//! `proptest` shrinks: the case it prints is the smallest one it could still
//! make fail, not the random one it found. It also writes
//! `properties.proptest-regressions` beside this file, so a case that once
//! failed is tried first for ever after - **that file belongs in the
//! repository**, and there is none today because nothing has failed here since
//! the properties were written.
//!
//! # What is deliberately not generated
//!
//! `NaN`. A reading is `f64` and a duty `f32`, and both types allow it, but the
//! engine's answer to it is decided elsewhere and tested there:
//!
//! - `Duty::new` maps it to full rather than to nought.
//! - `SensorValue::valid` makes a value that is not finite a missing one
//!   (`a_value_that_is_not_finite_is_missing` in `model.rs`).
//! - `drive` takes a curve's non-finite answer for none
//!   (`a_curve_that_answers_with_no_number_has_not_answered` in
//!   `regulation.rs`).
//!
//! Generating it here would test those again through a long pipe.
//!
//! Until 2026-10-03 this note said the second of those was already true, and
//! it was not: `valid` took any number, and a `NaN` reading became the
//! control's minimum on its way through `f32::max`. A
//! property skipped because something else covers it is only as good as that
//! something, which is why each one is named here with its test.
//!
//! # Two allowances
//!
//! `clippy.toml` permits `expect` in tests, and means code inside a
//! `#[cfg(test)]` module by it. A file under `tests/` is its own crate
//! compiled as ordinary code, so that allowance does not reach here - and
//! rule 5 is about the service path, not about a test. Said once here rather
//! than at every helper.
//!
//! The casts are the other one: temperatures are generated as `f64` because
//! that is what a reading is, and the curves take `f32`. A degree losing its
//! last bit on the way is still a degree.
#![allow(
    clippy::expect_used,
    clippy::cast_possible_truncation,
    reason = "a test; see the note above"
)]

use hwcockpit_engine::Readings;
use hwcockpit_engine::curve::{Curve, CurveState, Mix, Point, SyncOffset};
use hwcockpit_engine::model::{
    ControlId, Driving, Duty, Percent, PercentPerSecond, Seconds, SensorId, SensorValue, Step,
};
use hwcockpit_engine::regulation::{
    Assignment, ControlParameters, Emergency, Origin, Output, Regulator,
};
use proptest::prelude::*;

/// What a curve asks for, in percent: its number read the way an assignment
/// in percent reads it (`Output::read`), which leaves it as it stands.
fn asked(
    curve: &Curve,
    readings: &Readings,
    driving: &Driving,
    state: &mut CurveState,
) -> Option<f32> {
    curve
        .value(readings, driving, Step::of_seconds(1.0), state)
        .and_then(|value| Output::Percent.read(value))
        .map(Percent::get)
}

fn sensor() -> SensorId {
    SensorId::new("mock/board/temp/1").expect("identifier")
}

fn control() -> ControlId {
    ControlId::new("mock/board/control/1").expect("identifier")
}

fn readings_at(celsius: f64) -> Readings {
    let mut readings = Readings::new();
    readings.set(sensor(), SensorValue::valid(celsius));
    readings
}

/// Temperatures a sensor could plausibly report, and a few it should not.
///
/// The wide end is the point: a chip that answers with its register unread
/// reports -128 or 255, and neither is a temperature.
fn a_temperature() -> impl Strategy<Value = f64> {
    -300.0f64..400.0
}

/// A duty as somebody might write into a file, including out of range.
///
/// `hwcockpit_config`'s validation refuses these before they reach the engine
/// (`validate.rs`, `percent`), so a curve carrying one is a configuration the
/// service would not have accepted. It is generated all the same, for the
/// properties about what reaches a fan: those hold whatever is in the file,
/// and that is worth knowing rather than assuming.
fn a_percent() -> std::ops::Range<f32> {
    -50.0f32..150.0
}

/// A duty the validation would let through.
fn a_sound_percent() -> std::ops::RangeInclusive<f32> {
    0.0f32..=100.0
}

/// Any of the curves that follow a sensor.
///
/// The mix and sync kinds are left out: they need other curves or other
/// controls to follow, and what they do with them is the question, not what
/// they do with a reading.
fn a_curve() -> impl Strategy<Value = Curve> {
    curves_asking_for(a_percent())
}

/// The same curves, built from duties the validation would accept.
fn a_sound_curve() -> impl Strategy<Value = Curve> {
    curves_asking_for(a_sound_percent())
}

/// Any of the curves that follow a sensor, with the duties it may hold.
fn curves_asking_for(
    a_percent: impl Strategy<Value = f32> + Clone + 'static,
) -> impl Strategy<Value = Curve> {
    let (flat, line, graph, trigger) = (
        a_percent.clone(),
        a_percent.clone(),
        a_percent.clone(),
        a_percent,
    );
    prop_oneof![
        flat.prop_map(|percent| Curve::Flat { percent }),
        (
            a_temperature(),
            a_temperature(),
            line.clone(),
            line,
            0.0f32..10.0,
            any::<bool>(),
        )
            .prop_map(
                |(min_celsius, max_celsius, min_percent, max_percent, hysteresis, free_at_ends)| {
                    Curve::Linear {
                        source: sensor(),
                        min_celsius: min_celsius as f32,
                        max_celsius: max_celsius as f32,
                        min_percent,
                        max_percent,
                        hysteresis,
                        free_at_ends,
                    }
                }
            ),
        (
            proptest::collection::vec((a_temperature(), graph), 1..8),
            0.0f32..10.0,
            any::<bool>(),
        )
            .prop_map(|(points, hysteresis, free_at_ends)| {
                Curve::graph(
                    sensor(),
                    points
                        .into_iter()
                        .map(|(celsius, percent)| Point {
                            celsius: celsius as f32,
                            percent,
                        })
                        .collect(),
                    hysteresis,
                    free_at_ends,
                )
            }),
        (
            a_temperature(),
            a_temperature(),
            trigger.clone(),
            trigger,
            0.0f32..30.0,
        )
            .prop_map(
                |(idle_celsius, load_celsius, idle_percent, load_percent, hold_s)| {
                    Curve::Trigger {
                        source: sensor(),
                        idle_celsius: idle_celsius as f32,
                        load_celsius: load_celsius as f32,
                        idle_percent,
                        load_percent,
                        hold_s,
                    }
                }
            ),
    ]
}

/// Readings as a sensor could hand them over, the ones that are no
/// temperature included.
///
/// A chip answering with its register unread gives -128 or 255; arithmetic
/// that went wrong gives a NaN, and a counter that ran away gives an infinity.
/// `SensorValue::valid` is where the last two are meant to stop, and
/// `a_reading_that_is_no_number_is_no_reading` is what says so rather than
/// assumes it. Weighted, because a generator that drew a NaN a third of the
/// time would spend a third of every other property on the same case.
fn a_reading() -> impl Strategy<Value = f64> {
    prop_oneof![
        8 => a_temperature(),
        1 => Just(f64::NAN),
        1 => Just(f64::INFINITY),
        1 => Just(f64::NEG_INFINITY),
    ]
}

/// Readings holding one value for the one sensor these curves follow.
fn readings_of(celsius: f64) -> Readings {
    readings_at(celsius)
}

/// A curve that works towards a temperature (F-016).
fn an_auto_curve() -> impl Strategy<Value = Curve> {
    (
        a_temperature(),
        0.0f32..5.0,
        0.1f32..20.0,
        a_sound_percent(),
        a_sound_percent(),
    )
        .prop_map(
            |(target_celsius, deadband, step_per_s, min_percent, max_percent)| Curve::Auto {
                source: sensor(),
                target_celsius: target_celsius as f32,
                deadband,
                step_per_s,
                min_percent,
                max_percent,
            },
        )
}

/// A curve that follows another control (F-015).
fn a_sync_curve() -> impl Strategy<Value = Curve> {
    prop_oneof![
        (-50.0f32..50.0).prop_map(|by| Curve::Sync {
            source: control(),
            offset: SyncOffset::Absolute(by),
        }),
        (0.0f32..2.0).prop_map(|by| Curve::Sync {
            source: control(),
            offset: SyncOffset::Proportional(by),
        }),
    ]
}

/// How several curves are combined (F-012).
fn an_operation() -> impl Strategy<Value = Mix> {
    prop_oneof![
        Just(Mix::Max),
        Just(Mix::Min),
        Just(Mix::Average),
        Just(Mix::Sum),
        Just(Mix::Subtract),
    ]
}

/// One of the three that read against one another rather than adding up.
fn a_bounded_operation() -> impl Strategy<Value = Mix> {
    prop_oneof![Just(Mix::Max), Just(Mix::Min), Just(Mix::Average)]
}

/// Every kind of curve there is, mixes included - which is what makes it
/// recursive.
///
/// The three kinds the older generators leave out are the three that need
/// something besides a reading: the auto curve its own state from cycle to
/// cycle, the sync curve another control's duty, and a mix other curves. They
/// were left out while the properties were about what a reading does to a
/// curve; what they are here for is the properties that hold whatever the
/// curve is.
///
/// Three deep and four wide at most: `MAX_MIX_DEPTH` is what a configuration
/// may hold (`hwcockpit_config`), and a generator that went deeper would be
/// testing a file the service refuses.
fn any_curve() -> impl Strategy<Value = Curve> {
    prop_oneof![a_sound_curve(), an_auto_curve(), a_sync_curve()].prop_recursive(
        3,
        16,
        4,
        |inner| {
            (an_operation(), proptest::collection::vec(inner, 1..4))
                .prop_map(|(operation, inputs)| Curve::Mix { operation, inputs })
        },
    )
}

/// What another control was told to do this cycle, for the sync curves.
fn driving_at(percent: f32) -> Driving {
    let mut driving = Driving::new();
    driving.set(control(), Duty::new(percent));
    driving
}

/// Parameters as a person could set them, sound or not.
fn some_parameters() -> impl Strategy<Value = ControlParameters> {
    (
        a_percent(),
        -50.0f32..50.0,
        proptest::option::of(0.0f32..200.0),
        proptest::option::of(0.0f32..200.0),
        proptest::option::of(a_percent()),
        proptest::option::of(a_percent()),
        any::<bool>(),
    )
        .prop_map(
            |(minimum, offset, step_up, step_down, start, stop, may_stop)| ControlParameters {
                minimum: Percent::new(minimum),
                offset: Percent::new(offset),
                step_up: step_up.map(PercentPerSecond::new),
                step_down: step_down.map(PercentPerSecond::new),
                start: start.map(Percent::new),
                stop: stop.map(Percent::new),
                may_stop,
                ..ControlParameters::default()
            },
        )
}

fn regulating(curve: Curve, parameters: ControlParameters) -> Regulator {
    let mut regulator = Regulator::new();
    regulator.assign(Assignment {
        control: control(),
        origin: Origin::Curve,
        curve,
        parameters,
        output: Output::default(),
    });
    regulator
}

proptest! {
    /// A duty is a percentage, whatever went in.
    ///
    /// The one the whole thing rests on: a curve reads a number off hardware
    /// and a number out of a file, and neither is checked by the time it gets
    /// here. What comes out is written to a fan.
    #[test]
    fn a_duty_is_always_a_percentage(
        curve in a_curve(),
        parameters in some_parameters(),
        temperatures in proptest::collection::vec(a_temperature(), 1..12),
    ) {
        let mut regulator = regulating(curve, parameters);
        for celsius in temperatures {
            let outcome = regulator.tick(&readings_at(celsius), Step::of_seconds(1.0));
            for decision in outcome.decisions {
                if let Some(duty) = decision.duty {
                    let percent = duty.percent();
                    prop_assert!(
                        (0.0..=100.0).contains(&percent),
                        "a fan was told {percent} at {celsius} degrees"
                    );
                }
            }
        }
    }

    /// A curve built from a configuration the service would accept never asks
    /// for more than full.
    ///
    /// Stated over sound configurations on purpose, and the first run said
    /// why: a graph holding a point of -12.9 % hands -12.9 % straight back.
    /// That is not a defect - `validate.rs` refuses such a file, and a `Duty`
    /// clamps whatever still arrives - but it does mean the
    /// curve itself makes no promise about its range, and a property that
    /// claimed otherwise would be claiming it for the wrong layer. What holds
    /// for *any* file, sound or not, is the property above: what reaches a fan
    /// is a percentage.
    #[test]
    fn a_curve_never_asks_for_more_than_full(
        curve in a_sound_curve(),
        temperatures in proptest::collection::vec(a_temperature(), 1..12),
    ) {
        let mut state = CurveState::default();
        for celsius in temperatures {
            let answer = asked(&curve, &readings_at(celsius), &Driving::default(), &mut state);
            if let Some(percent) = answer {
                prop_assert!(
                    (0.0..=100.0).contains(&percent),
                    "a curve asked for {percent} at {celsius} degrees"
                );
            }
        }
    }

    /// A graph whose points rise never falls.
    ///
    /// The property the test strategy names first, and the one a table of
    /// examples covers worst: it holds between the points as well as at them,
    /// and only an arbitrary pair of temperatures says so.
    #[test]
    fn a_rising_graph_never_falls(
        percents in proptest::collection::vec(0.0f32..100.0, 2..8),
        cooler in a_temperature(),
        step in 0.0f64..200.0,
    ) {
        // Points every ten degrees, with the duties sorted so the curve rises.
        let mut rising = percents;
        rising.sort_by(f32::total_cmp);
        let points: Vec<Point> = rising
            .iter()
            .enumerate()
            .map(|(at, percent)| Point {
                celsius: 20.0 + f32::from(u8::try_from(at).unwrap_or(0)) * 10.0,
                percent: *percent,
            })
            .collect();
        let curve = Curve::graph(sensor(), points, 0.0, false);

        let warmer = cooler + step;
        let mut state = CurveState::default();
        let low = asked(&curve, &readings_at(cooler), &Driving::default(), &mut state);
        // A state of its own, or the hysteresis of the first reading would be
        // answering the second.
        let mut state = CurveState::default();
        let high = asked(&curve, &readings_at(warmer), &Driving::default(), &mut state);

        if let (Some(low), Some(high)) = (low, high) {
            prop_assert!(
                high >= low - f32::EPSILON,
                "{cooler} degrees asked for {low}, {warmer} for {high}"
            );
        }
    }

    /// A running fan is never put below its minimum.
    ///
    /// Except where it may stand still, which is the one exception the
    /// requirements make (F-031, F-032) - so the property is stated with it
    /// rather than around it.
    #[test]
    fn a_running_fan_stays_at_or_above_its_minimum(
        curve in a_curve(),
        // The edges as often as the inside: a minimum of nought is where a
        // fan that may not stand still was written nought, and a range of
        // floats almost never draws it.
        minimum in prop_oneof![Just(0.0f32), Just(100.0f32), 0.0f32..100.0],
        may_stop in any::<bool>(),
        temperatures in proptest::collection::vec(a_temperature(), 1..12),
    ) {
        // As the planner hands a fan that may not stand still to the
        // regulator: never with a floor of nought (ADR-0198).
        let minimum = if may_stop {
            minimum
        } else {
            hwcockpit_config::running_floor(minimum, None)
        };
        let parameters = ControlParameters {
            minimum: Percent::new(minimum),
            may_stop,
            // No limits and no thresholds: this is about the floor alone.
            step_up: None,
            step_down: None,
            start: None,
            stop: None,
            ..ControlParameters::default()
        };
        let mut regulator = regulating(curve, parameters);
        for celsius in temperatures {
            let outcome = regulator.tick(&readings_at(celsius), Step::of_seconds(1.0));
            for decision in outcome.decisions {
                let Some(duty) = decision.duty else { continue };
                let percent = duty.percent();
                if percent <= 0.0 {
                    prop_assert!(
                        may_stop,
                        "a fan that may not stand still was stopped at {celsius} degrees"
                    );
                    continue;
                }
                prop_assert!(
                    percent >= minimum - f32::EPSILON,
                    "a running fan was told {percent} with a minimum of {minimum}"
                );
            }
        }
    }

    /// A hold time holds both ways (ADR-0205): a fan that started runs at
    /// least that long before it is stopped, and one that stopped stands at
    /// least that long before it starts - whatever its minimum and its
    /// thresholds - unless its curve asks for `CLEAR_REQUEST` or more, when
    /// it starts at once and never stands (ADR-0257).
    ///
    /// The properties above all run without a hold. With a minimum of
    /// nought, a curve at nought stopped a fan one second after it had
    /// started, while the regulator still counted it as running.
    #[test]
    fn a_hold_time_holds_both_ways(
        minimum in prop_oneof![Just(0.0f32), 0.0f32..60.0],
        stop in proptest::option::of(1.0f32..60.0),
        start in proptest::option::of(1.0f32..80.0),
        hold in 1u8..6,
        temperatures in proptest::collection::vec(0.0f64..100.0, 2..40),
    ) {
        let hold_s = f32::from(hold);
        // Nought below 30 degrees, so that the curve asks for standing still
        // as often as for running.
        let curve = Curve::Linear {
            source: sensor(),
            min_celsius: 30.0,
            max_celsius: 70.0,
            min_percent: 0.0,
            max_percent: 100.0,
            hysteresis: 0.0,
            free_at_ends: false,
        };
        let parameters = ControlParameters {
            minimum: Percent::new(minimum),
            stop: stop.map(Percent::new),
            start: start.map(Percent::new),
            may_stop: true,
            hold_s: Seconds::new(hold_s),
            ..ControlParameters::default()
        };
        let mut regulator = regulating(curve.clone(), parameters);
        // From standstill, which counts as standing long enough to start.
        let mut running = false;
        let mut since = f32::INFINITY;
        for celsius in temperatures {
            let readings = readings_at(celsius);
            // What the curve asks for and what the fan is to run at, worked
            // out as `drive` works them out: the curve's answer held to the
            // percentages, and that lifted to the minimum. The margin is the
            // curve's (ADR-0257) - a minimum lifts a fan, it asks for
            // nothing. Asked to run is above nought - nought is standing
            // still - and not under the stop threshold, where it stalls.
            let mut state = CurveState::default();
            let asked_for = Percent::new(
                asked(&curve, &readings, &Driving::default(), &mut state).unwrap_or(0.0),
            )
            .bounded();
            let wanted = asked_for.max(Percent::new(minimum)).bounded();
            let clear = asked_for >= Percent::new(hwcockpit_config::CLEAR_REQUEST);
            let to_run =
                asked_for > Percent::ZERO && stop.is_none_or(|stop| wanted >= Percent::new(stop));
            let (asked_for, wanted) = (asked_for.get(), wanted.get());

            let outcome = regulator.tick(&readings, Step::of_seconds(1.0));
            for decision in outcome.decisions {
                let Some(duty) = decision.duty else {
                    return Err(TestCaseError::fail(format!(
                        "handed back at {celsius} degrees with a reading"
                    )));
                };
                let turning = duty.percent() > 0.0;
                if turning == running {
                    prop_assert!(
                        running || !(to_run && clear),
                        "stood {since} s into a hold of {hold_s} s, the curve asking for \
                         {asked_for} ({wanted} with the minimum) at {celsius} degrees"
                    );
                    since += 1.0;
                    continue;
                }
                prop_assert!(
                    since >= hold_s || (turning && clear),
                    "{} after {since} s of a hold of {hold_s} s, the curve asking for \
                     {asked_for} ({wanted} with the minimum) at {celsius} degrees",
                    if turning { "started" } else { "stopped" }
                );
                running = turning;
                since = 0.0;
            }
        }
    }

    /// Past its limit, the emergency rule wins against everything.
    ///
    /// Whatever the curve asks for, whatever the step limit allows, whatever
    /// the fan was doing a moment ago: full. This is the one safeguard for
    /// "set it and walk away", and a property is the right shape for it -
    /// there is no configuration that may beat it.
    #[test]
    fn the_emergency_rule_beats_every_configuration(
        curve in a_curve(),
        parameters in some_parameters(),
        limit in 50.0f64..95.0,
        over in 0.1f64..100.0,
    ) {
        let mut regulator = regulating(curve, parameters);
        regulator.set_emergency(Emergency {
            sources: vec![sensor()],
            enter_celsius: limit as f32,
            // Well below the entry, so a reading above the limit cannot also
            // be below the exit - which would be a rule that lets go in the
            // same breath it takes hold.
            exit_celsius: limit as f32 - 10.0,
            hold_s: 0.0,
        });

        let hot = readings_at(limit + over);
        // The rule waits for a few readings in a row before it fires, so it
        // is given them - what is asserted is what happens once it has.
        let mut outcome = regulator.tick(&hot, Step::of_seconds(1.0));
        for _ in 0..6 {
            outcome = regulator.tick(&hot, Step::of_seconds(1.0));
        }

        prop_assert!(outcome.emergency, "the rule did not fire at {} degrees", limit + over);
        for decision in outcome.decisions {
            prop_assert_eq!(
                decision.duty.map(Duty::percent),
                Some(100.0),
                "the emergency rule left a fan at something other than full"
            );
        }
    }
}

/// Not a property: the strategies above have to be able to build what they
/// claim to, and a `prop_map` that panics would look like a failing property.
#[test]
fn the_generators_produce_what_they_say() {
    use proptest::strategy::ValueTree;

    let mut runner = proptest::test_runner::TestRunner::deterministic();
    for _ in 0..32 {
        let curve = a_curve().new_tree(&mut runner).expect("a curve").current();
        assert!(
            !curve.sources().is_empty() || matches!(curve, Curve::Flat { .. }),
            "a curve that follows nothing and is not flat: {curve:?}"
        );
    }
}

// The properties that hold for every kind of curve, and for readings that are
// no temperature at all.
//
// The older block above is about what a reading does to a curve that follows
// one. These are about the three kinds that follow something else - a
// temperature worked towards, another control's duty, several curves at once -
// and about the two readings a sensor can give that are not numbers.
proptest! {
    /// A reading that is not a number is no reading.
    ///
    /// A NaN or an infinity must stop at `SensorValue::valid`, and the
    /// way to say that without reaching into it is this: the curve cannot tell
    /// such a reading from a sensor that said nothing at all. If one ever got
    /// through, a comparison against it would be false whichever way it was
    /// written, and a curve would quietly hold its last duty for ever.
    #[test]
    fn a_reading_that_is_no_number_is_no_reading(
        curve in any_curve(),
        not_a_number in prop_oneof![
            Just(f64::NAN),
            Just(f64::INFINITY),
            Just(f64::NEG_INFINITY),
        ],
        following in a_sound_percent(),
    ) {
        let driving = driving_at(following);
        let mut with = CurveState::default();
        let mut without = CurveState::default();
        let answered = curve.value(
            &readings_of(not_a_number),
            &driving,
            Step::of_seconds(1.0),
            &mut with,
        );
        let silent = curve.value(
            &Readings::new(),
            &driving,
            Step::of_seconds(1.0),
            &mut without,
        );
        prop_assert_eq!(
            answered,
            silent,
            "a reading of {} was not treated as no reading",
            not_a_number
        );
    }

    /// Whatever the curve is, what reaches a fan is a percentage.
    ///
    /// The same property the block above states for the curves that follow a
    /// sensor, over the three kinds it leaves out and over the mixes that hold
    /// them. `Sum` of four curves asks for four hundred per cent and must
    /// still arrive as a hundred.
    #[test]
    fn every_kind_of_curve_reaches_a_fan_as_a_percentage(
        curve in any_curve(),
        parameters in some_parameters(),
        readings in proptest::collection::vec(a_reading(), 1..8),
    ) {
        let mut regulator = regulating(curve, parameters);
        for celsius in readings {
            let outcome = regulator.tick(&readings_of(celsius), Step::of_seconds(1.0));
            for decision in outcome.decisions {
                if let Some(duty) = decision.duty {
                    let percent = duty.percent();
                    prop_assert!(
                        (0.0..=100.0).contains(&percent),
                        "a fan was told {percent} at {celsius} degrees"
                    );
                }
            }
        }
    }

    /// A mix that reads its inputs against one another stays between them.
    ///
    /// True of the highest, the lowest and the mean, and of no other: `Sum`
    /// and `Subtract` are arithmetic on the inputs and may leave their range
    /// by design, which is why they are not in this one. A mix outside its
    /// inputs would be a fan told something none of its curves asked for.
    #[test]
    fn a_mix_that_compares_stays_between_its_inputs(
        operation in a_bounded_operation(),
        inputs in proptest::collection::vec(a_sound_curve(), 1..5),
        celsius in a_temperature(),
    ) {
        let driving = Driving::default();
        let mut apart: Vec<f32> = Vec::new();
        for input in &inputs {
            let mut state = CurveState::default();
            if let Some(percent) = asked(input, &readings_of(celsius), &driving, &mut state) {
                apart.push(percent);
            }
        }
        let mixed = Curve::Mix { operation, inputs };
        let mut state = CurveState::default();
        let together = asked(&mixed, &readings_of(celsius), &driving, &mut state);

        match (together, apart.is_empty()) {
            (Some(percent), false) => {
                #[expect(
                    clippy::disallowed_methods,
                    reason = "the mix answered, so every input answered a finite number"
                )]
                let low = apart.iter().copied().fold(f32::INFINITY, f32::min);
                #[expect(
                    clippy::disallowed_methods,
                    reason = "the mix answered, so every input answered a finite number"
                )]
                let high = apart.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                prop_assert!(
                    percent >= low - 0.001 && percent <= high + 0.001,
                    "the mix asked for {percent}, its inputs for {low} to {high}"
                );
            }
            (None, _) => {}
            (Some(percent), true) => {
                prop_assert!(false, "a mix of blind inputs asked for {percent}");
            }
        }
    }
}
