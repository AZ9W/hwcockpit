// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A curve evaluated: what it asks for at a temperature, before any shaping.
//!
//! The duty of a graph between its points, of a line between its ends, the
//! two branches of a trigger and the line of a fixed curve, as the plot
//! draws them; the way between a speed and a duty through a fan's
//! calibration; and the unit a curve's numbers are counted in. What a
//! control then does with the duty is `shape.rs`.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use hwcockpit_config::{Calibration, CurveDef, Output, Point};

use super::{Pair, pair};

/// Keeps a number inside a range, whatever order it arrives in (`clamp`).
pub(crate) fn clamp(value: f64, low: f64, high: f64) -> f64 {
    high.min(low.max(value))
}

/// The points of a graph in order of temperature, as the engine reads them:
/// a stable sort, so two points at one temperature keep their
/// order.
pub(crate) fn in_order(points: &[Pair]) -> Vec<Pair> {
    let mut sorted = points.to_vec();
    sorted.sort_by(|a, b| a[0].total_cmp(&b[0]));
    sorted
}

/// The duty a list of points asks for at a temperature: linear
/// between the points and flat beyond either end; nothing without points.
pub(crate) fn graph_at(given: &[Pair], celsius: f64) -> Option<f64> {
    let points = in_order(given);
    let first = points.first()?;
    let last = points.last()?;
    if celsius <= first[0] {
        return Some(first[1]);
    }
    if celsius >= last[0] {
        return Some(last[1]);
    }
    for pair in points.windows(2) {
        let (before, after) = (pair[0], pair[1]);
        if celsius <= after[0] {
            let span = after[0] - before[0];
            return Some(before[1] + (after[1] - before[1]) * (celsius - before[0]) / span);
        }
    }
    Some(last[1])
}

/// A graph's stored points, as the window reckons with them.
pub(crate) fn pairs(points: &[Point]) -> Vec<Pair> {
    points.iter().copied().map(pair).collect()
}

/// The duty a curve asks for at a temperature, before any shaping:
/// nothing for a mix, a trigger, a sync and an auto curve,
/// whose duty no temperature alone says.
pub(crate) fn output_at(curve: &CurveDef, celsius: f64) -> Option<f64> {
    match curve {
        CurveDef::Graph { points, .. } => graph_at(&pairs(points), celsius),
        CurveDef::Linear {
            min_celsius,
            max_celsius,
            min_percent,
            max_percent,
            ..
        } => {
            let (low, high) = (f64::from(*min_celsius), f64::from(*max_celsius));
            let (from, to) = (f64::from(*min_percent), f64::from(*max_percent));
            if celsius <= low {
                return Some(from);
            }
            if celsius >= high {
                return Some(to);
            }
            Some(from + (to - from) * (celsius - low) / (high - low))
        }
        CurveDef::Flat { percent, .. } => Some(f64::from(*percent)),
        CurveDef::Mix { .. }
        | CurveDef::Trigger { .. }
        | CurveDef::Sync { .. }
        | CurveDef::Auto { .. } => None,
    }
}

/// The ends the two branches of a trigger and a fixed line are drawn to
/// (`BRANCH_COLD`, `BRANCH_WARM`): the span the plot opens its axis on.
const BRANCH_COLD: f64 = 20.0;
const BRANCH_WARM: f64 = 95.0;

/// The two ends, widened to whatever the thresholds need.
fn branch_ends(idle: f64, load: f64) -> (f64, f64) {
    (
        BRANCH_COLD.min(idle).min(load),
        BRANCH_WARM.max(idle).max(load),
    )
}

/// The rising branch of a trigger: the idle duty up to the
/// load temperature, the load duty from there; nothing for another kind.
pub(crate) fn rising_branch(curve: &CurveDef) -> Vec<Pair> {
    let CurveDef::Trigger {
        idle_celsius,
        load_celsius,
        idle_percent,
        load_percent,
        ..
    } = curve
    else {
        return Vec::new();
    };
    let (idle, load) = (f64::from(*idle_celsius), f64::from(*load_celsius));
    let (low, high) = (f64::from(*idle_percent), f64::from(*load_percent));
    let (cold, warm) = branch_ends(idle, load);
    vec![[cold, low], [load, low], [load, high], [warm, high]]
}

/// The falling branch: its step at the idle temperature.
pub(crate) fn falling_branch(curve: &CurveDef) -> Vec<Pair> {
    let CurveDef::Trigger {
        idle_celsius,
        load_celsius,
        idle_percent,
        load_percent,
        ..
    } = curve
    else {
        return Vec::new();
    };
    let (idle, load) = (f64::from(*idle_celsius), f64::from(*load_celsius));
    let (low, high) = (f64::from(*idle_percent), f64::from(*load_percent));
    let (cold, warm) = branch_ends(idle, load);
    vec![[cold, low], [idle, low], [idle, high], [warm, high]]
}

/// A fixed curve as two points, so that it can be drawn.
pub(crate) fn flat_line(curve: &CurveDef) -> Vec<Pair> {
    let CurveDef::Flat { percent, .. } = curve else {
        return Vec::new();
    };
    let value = f64::from(*percent);
    vec![[BRANCH_COLD, value], [BRANCH_WARM, value]]
}

/// The duty that produces roughly this speed on that fan (as
/// `Profile::duty_for_rpm` in `crates/hwcockpit-engine/src/calibration.rs`).
pub(crate) fn duty_for_rpm(rpm: f64, measured: &Calibration) -> Option<f64> {
    let table = &measured.table;
    let first = table.first()?;
    let last = table.last()?;
    let wanted = rpm.round().max(0.0);
    if wanted <= f64::from(first.1) {
        return Some(clamp(f64::from(first.0), 0.0, 100.0));
    }
    if wanted >= f64::from(last.1) {
        return Some(clamp(f64::from(last.0), 0.0, 100.0));
    }
    let upper = table
        .iter()
        .position(|(_, speed)| f64::from(*speed) >= wanted)?;
    let right = table.get(upper)?;
    let left = table.get(upper.checked_sub(1)?)?;
    if right.1 == left.1 {
        return Some(clamp(f64::from(left.0), 0.0, 100.0));
    }
    let share = (wanted - f64::from(left.1)) / (f64::from(right.1) - f64::from(left.1));
    Some(clamp(
        f64::from(left.0) + share * f64::from(right.0 - left.0),
        0.0,
        100.0,
    ))
}

/// The speed a duty produces, roughly, rounded to a whole
/// speed.
pub(crate) fn rpm_for_duty(duty: f64, measured: &Calibration) -> Option<f64> {
    let table = &measured.table;
    let first = table.first()?;
    let last = table.last()?;
    if duty <= f64::from(first.0) {
        return Some(f64::from(first.1));
    }
    if duty >= f64::from(last.0) {
        return Some(f64::from(last.1));
    }
    let upper = table.iter().position(|(at, _)| f64::from(*at) >= duty)?;
    let right = table.get(upper)?;
    let left = table.get(upper.checked_sub(1)?)?;
    if right.0 <= left.0 {
        return Some(f64::from(left.1));
    }
    let share = (duty - f64::from(left.0)) / f64::from(right.0 - left.0);
    Some((f64::from(left.1) + share * (f64::from(right.1) - f64::from(left.1))).round())
}

/// Whether a curve's numbers are speeds.
pub(crate) fn in_rpm(curve: Option<&CurveDef>) -> bool {
    curve.is_some_and(|curve| curve.output() == Output::Rpm)
}

/// The same curve with its numbers counted in the other unit (F-017):
/// converted through the fan's measurement where there is one, left standing
/// where there is none. Nothing for a sync or a mix, which have no unit of
/// their own; nothing is written then.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a duty or a speed, stored as the configuration's f32"
)]
pub(crate) fn curve_in(
    curve: &CurveDef,
    next: Output,
    measured: Option<&Calibration>,
) -> Option<CurveDef> {
    let convert = |value: f32| -> f32 {
        let Some(measured) = measured else {
            return value;
        };
        let turned = if next == Output::Rpm {
            rpm_for_duty(f64::from(value), measured)
        } else {
            duty_for_rpm(f64::from(value), measured)
        };
        turned.map_or(value, |turned| turned.round() as f32)
    };
    let mut turned = curve.clone();
    match &mut turned {
        CurveDef::Graph { points, output, .. } => {
            for point in points.iter_mut() {
                point.percent = convert(point.percent);
            }
            *output = next;
        }
        CurveDef::Linear {
            min_percent,
            max_percent,
            output,
            ..
        }
        | CurveDef::Auto {
            min_percent,
            max_percent,
            output,
            ..
        } => {
            *min_percent = convert(*min_percent);
            *max_percent = convert(*max_percent);
            *output = next;
        }
        CurveDef::Flat {
            percent, output, ..
        } => {
            *percent = convert(*percent);
            *output = next;
        }
        CurveDef::Trigger {
            idle_percent,
            load_percent,
            output,
            ..
        } => {
            *idle_percent = convert(*idle_percent);
            *load_percent = convert(*load_percent);
            *output = next;
        }
        CurveDef::Sync { .. } | CurveDef::Mix { .. } => return None,
    }
    Some(turned)
}

/// The kind of a curve, as the documents write it (its `type`).
pub(crate) fn kind_of(curve: &CurveDef) -> &'static str {
    match curve {
        CurveDef::Graph { .. } => "graph",
        CurveDef::Linear { .. } => "linear",
        CurveDef::Flat { .. } => "flat",
        CurveDef::Trigger { .. } => "trigger",
        CurveDef::Auto { .. } => "auto",
        CurveDef::Sync { .. } => "sync",
        CurveDef::Mix { .. } => "mix",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curves::fixtures::a_calibration;

    fn measured() -> Calibration {
        Calibration {
            start: 20.0,
            stop: 10.0,
            rpm_min: 400,
            rpm_max: 2000,
            table: vec![(20.0, 400), (60.0, 1200), (100.0, 2000)],
        }
    }

    /// Linear between the points and flat
    /// beyond either end, read in order of temperature.
    #[test]
    fn a_graph_is_read_between_its_points_and_flat_beyond_them() {
        let points = [[60.0, 80.0], [30.0, 20.0]];
        assert_eq!(graph_at(&points, 20.0), Some(20.0));
        assert_eq!(graph_at(&points, 45.0), Some(50.0));
        assert_eq!(graph_at(&points, 90.0), Some(80.0));
        assert_eq!(graph_at(&[], 45.0), None);
    }

    #[test]
    fn a_speed_goes_through_the_calibration_both_ways() {
        let table = measured();
        assert_eq!(duty_for_rpm(800.0, &table), Some(40.0));
        assert_eq!(duty_for_rpm(100.0, &table), Some(20.0));
        assert_eq!(rpm_for_duty(40.0, &table), Some(800.0));
        assert_eq!(rpm_for_duty(100.0, &table), Some(2000.0));
    }

    #[test]
    fn a_trigger_has_two_branches_and_a_fixed_curve_a_line() {
        let trigger: CurveDef = serde_json::from_value(serde_json::json!({
            "type": "trigger", "id": "t", "name": "T", "profile": "p", "sensor": "s",
            "idle_celsius": 45, "load_celsius": 65, "idle_percent": 25,
            "load_percent": 80, "hold_s": 20
        }))
        .expect("a trigger");
        assert_eq!(
            rising_branch(&trigger),
            vec![[20.0, 25.0], [65.0, 25.0], [65.0, 80.0], [95.0, 80.0]]
        );
        assert_eq!(
            falling_branch(&trigger),
            vec![[20.0, 25.0], [45.0, 25.0], [45.0, 80.0], [95.0, 80.0]]
        );
        assert_eq!(output_at(&trigger, 50.0), None);
    }

    /// A curve in another unit: every number carried across
    /// through the measurement, the unit written as the service writes it;
    /// left standing without one; nothing for a sync or a mix.
    #[test]
    fn a_curve_is_counted_in_the_other_unit() {
        let linear: CurveDef = serde_json::from_value(serde_json::json!({
            "type": "linear", "id": "l", "name": "L", "profile": "p",
            "sensor": "cpu/0/temp/package", "min_celsius": 40, "max_celsius": 80,
            "min_percent": 20, "max_percent": 60
        }))
        .expect("a linear curve");
        let turned = curve_in(&linear, Output::Rpm, Some(&measured())).expect("turned");
        let CurveDef::Linear {
            min_percent,
            max_percent,
            output,
            ..
        } = &turned
        else {
            panic!("still linear");
        };
        assert_eq!(
            (*min_percent, *max_percent, *output),
            (400.0, 1200.0, Output::Rpm)
        );
        let back = curve_in(&turned, Output::Percent, Some(&measured())).expect("back");
        assert_eq!(back, linear);
        // The unit leaves the document again as it was: absent.
        assert!(
            serde_json::to_value(&back)
                .expect("json")
                .get("output")
                .is_none()
        );
        let unmeasured = curve_in(&linear, Output::Rpm, None).expect("turned");
        assert_eq!(unmeasured.output(), Output::Rpm);
        let CurveDef::Linear { min_percent, .. } = unmeasured else {
            panic!("still linear");
        };
        assert_eq!(min_percent, 20.0);
        let mix: CurveDef = serde_json::from_value(serde_json::json!({
            "type": "mix", "id": "m", "name": "M", "profile": "p",
            "operation": "max", "curves": []
        }))
        .expect("a mix");
        assert_eq!(curve_in(&mix, Output::Rpm, None), None);
        assert_eq!(mix.output(), Output::Percent);
    }

    fn a_curve(curve: serde_json::Value) -> CurveDef {
        serde_json::from_value(curve).expect("a curve")
    }

    /// A line from 20 % at 40 °C to 100 % at 80 °C, or back to front.
    fn linear(min_celsius: f64, max_celsius: f64) -> CurveDef {
        a_curve(serde_json::json!({
            "type": "linear", "id": "c", "name": "c", "profile": "p1", "sensor": "temp/0",
            "min_celsius": min_celsius, "max_celsius": max_celsius,
            "min_percent": 20, "max_percent": 100,
            "hysteresis": { "celsius": 0, "ignore_at_limits": true }
        }))
    }

    fn trigger(idle_celsius: f64, load_celsius: f64) -> CurveDef {
        a_curve(serde_json::json!({
            "type": "trigger", "id": "c", "name": "c", "profile": "p1", "sensor": "temp/0",
            "idle_celsius": idle_celsius, "load_celsius": load_celsius,
            "idle_percent": 30, "load_percent": 80, "hold_s": 10
        }))
    }

    fn flat() -> CurveDef {
        a_curve(serde_json::json!({
            "type": "flat", "id": "c", "name": "c", "profile": "p1", "percent": 40
        }))
    }

    /// "Answers at a doubled temperature with
    /// the segment that ends there": the first of the two, and no division
    /// by the nothing between them.
    #[test]
    fn a_doubled_temperature_is_answered_by_the_segment_that_ends_there() {
        let doubled = [[30.0, 20.0], [50.0, 40.0], [50.0, 80.0], [70.0, 100.0]];
        assert_eq!(graph_at(&doubled, 50.0), Some(40.0));
    }

    /// "is a straight ramp between the ends of a linear curve".
    #[test]
    fn a_linear_curve_is_a_straight_ramp_between_its_ends() {
        let ramp = linear(40.0, 80.0);
        assert_eq!(output_at(&ramp, 30.0), Some(20.0));
        assert_eq!(output_at(&ramp, 60.0), Some(60.0));
        assert_eq!(output_at(&ramp, 90.0), Some(100.0));
    }

    /// "draws a linear curve back to front as two flats, not as infinity".
    #[test]
    fn a_linear_curve_back_to_front_is_two_flats() {
        let inverted = linear(80.0, 40.0);
        assert_eq!(output_at(&inverted, 60.0), Some(20.0));
        assert_eq!(output_at(&inverted, 90.0), Some(100.0));
    }

    /// "widen to whatever the thresholds need": a threshold outside the drawn
    /// span would double the polyline back on itself.
    #[test]
    fn the_branches_of_a_trigger_widen_to_its_thresholds() {
        let wide = trigger(5.0, 120.0);
        for branch in [rising_branch(&wide), falling_branch(&wide)] {
            assert_eq!(branch.first().map(|point| point[0]), Some(5.0));
            assert_eq!(branch.last().map(|point| point[0]), Some(120.0));
        }
        assert_eq!(rising_branch(&trigger(40.0, 60.0)).len(), 4);
    }

    /// "are nothing for a curve that is not a loop".
    #[test]
    fn a_curve_that_is_no_loop_has_no_branches() {
        assert_eq!(rising_branch(&flat()), Vec::<Pair>::new());
        assert_eq!(falling_branch(&flat()), Vec::<Pair>::new());
    }

    /// "is horizontal across the span the plot opens on" and "is nothing for
    /// any other kind".
    #[test]
    fn a_fixed_curve_is_a_horizontal_line_and_nothing_else_is() {
        assert_eq!(flat_line(&flat()), vec![[20.0, 40.0], [95.0, 40.0]]);
        let graph = a_curve(serde_json::json!({
            "type": "graph", "id": "c", "name": "c", "profile": "p1", "sensor": "temp/0",
            "points": [[30, 20], [50, 50], [70, 100]],
            "hysteresis": { "celsius": 0, "ignore_at_limits": true }
        }));
        assert_eq!(flat_line(&graph), Vec::<Pair>::new());
    }

    /// "rounds and floors the speed first, as the service does".
    #[test]
    fn a_speed_is_rounded_and_floored_first() {
        let measured = a_calibration(serde_json::json!({}));
        assert_eq!(duty_for_rpm(749.6, &measured), Some(40.0));
        assert_eq!(duty_for_rpm(-500.0, &measured), Some(20.0));
    }

    /// "takes the lower duty where a fan sits at one speed over a range".
    #[test]
    fn a_flat_spot_answers_with_its_lower_duty() {
        let flat_spot = a_calibration(serde_json::json!({
            "table": [[20, 500], [40, 800], [60, 800], [100, 1500]]
        }));
        assert_eq!(duty_for_rpm(800.0, &flat_spot), Some(40.0));
    }

    /// "answers nothing for a table with nothing in it": a guess would be a
    /// duty presented as a measurement.
    #[test]
    fn an_empty_table_answers_nothing() {
        let empty = a_calibration(serde_json::json!({ "table": [] }));
        assert_eq!(duty_for_rpm(1000.0, &empty), None);
        assert_eq!(rpm_for_duty(50.0, &empty), None);
    }

    /// "Changes every number of the curve and not
    /// just the first": both ends of a line, both duties of a trigger, both
    /// bounds of an auto curve and the one number of a fixed curve.
    #[test]
    fn every_number_of_a_curve_is_counted_in_the_other_unit() {
        let measured = a_calibration(serde_json::json!({}));
        let in_rpm =
            |curve: &CurveDef| curve_in(curve, Output::Rpm, Some(&measured)).expect("turned");
        let mut wanted = linear(40.0, 80.0);
        if let CurveDef::Linear {
            min_percent,
            max_percent,
            output,
            ..
        } = &mut wanted
        {
            (*min_percent, *max_percent, *output) = (500.0, 1500.0, Output::Rpm);
        }
        assert_eq!(in_rpm(&linear(40.0, 80.0)), wanted);

        let trigger = a_curve(serde_json::json!({
            "type": "trigger", "id": "c", "name": "c", "profile": "p1",
            "sensor": "cpu/0/temp/package", "idle_celsius": 45, "load_celsius": 65,
            "idle_percent": 25, "load_percent": 80, "hold_s": 20
        }));
        let CurveDef::Trigger {
            idle_percent,
            load_percent,
            output,
            ..
        } = in_rpm(&trigger)
        else {
            panic!("still a trigger");
        };
        assert_eq!(
            (idle_percent, load_percent, output),
            (563.0, 1250.0, Output::Rpm)
        );

        let auto = a_curve(serde_json::json!({
            "type": "auto", "id": "c", "name": "c", "profile": "p1",
            "sensor": "cpu/0/temp/package", "target_celsius": 40, "deadband": 2,
            "step_per_s": 2, "min_percent": 20, "max_percent": 100
        }));
        let CurveDef::Auto {
            min_percent,
            max_percent,
            output,
            ..
        } = in_rpm(&auto)
        else {
            panic!("still an auto curve");
        };
        assert_eq!(
            (min_percent, max_percent, output),
            (500.0, 1500.0, Output::Rpm)
        );

        let CurveDef::Flat {
            percent, output, ..
        } = in_rpm(&flat())
        else {
            panic!("still a fixed curve");
        };
        assert_eq!((percent, output), (750.0, Output::Rpm));
    }
}
