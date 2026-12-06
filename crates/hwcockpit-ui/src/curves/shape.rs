// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a control does with the duty a curve asks for (F-005).
//!
//! The offset, the minimum, the stop threshold and the start duty applied as
//! the engine applies them (`drive()` in
//! `crates/hwcockpit-engine/src/regulation.rs`): the effective duty, the start
//! kick, and the shaped line drawn exactly over a graph's points; one pass
//! after another from standstill (`step_from`, `STANDSTILL`, both for the
//! tests alone); and the floor of a fixed duty an output falls back to
//! ([`fallback_floor`], [`fixed_fallback`]). Beside them the shaping itself -
//! what the controls following a curve, or one output it is previewed
//! against, do with it.
//!
//! Held against the engine by the shared vectors
//! (`crates/hwcockpit-engine/tests/vectors/effective-duty.json`), run here
//! and in the engine by `tests/effective_duty.rs`.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use std::collections::BTreeMap;

// The floors and the hold the planner gives an output, taken from the
// configuration where the planner takes them too rather than written out
// again here: a pump's floor (ADR-0079), the floor of a fan that may not
// stand still (ADR-0198), and the hold where the parameters say nothing
// (ADR-0205). And the curve's request that starts a stopped fan within its
// hold (ADR-0257), which the engine takes from there as well.
#[cfg(test)]
use hwcockpit_config::CLEAR_REQUEST;
use hwcockpit_config::{
    CONTROL_HOLD_S, Calibration, Config, ControlConfig, FanRole, RUNNING_FLOOR, pump_floor,
    running_floor,
};
use hwcockpit_ipc::ControlInfo;

use super::Pair;
use super::math::{clamp, duty_for_rpm, graph_at, in_order, rpm_for_duty};

/// What a control does with the duty a curve asks for (`Shaping`).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Shaping {
    /// Duty the control never goes below while running, hardware included.
    pub(crate) minimum: f64,
    /// Added to whatever the curve says.
    pub(crate) offset: f64,
    /// Duty below which the fan is stopped instead of run, if one is set.
    pub(crate) stop: Option<f64>,
    /// Duty a fan coming from standstill is given at least, if one is set.
    pub(crate) start: Option<f64>,
    /// How long a fan stays started or stopped, in seconds; none is nought.
    pub(crate) hold: Option<f64>,
    /// Whether the fans following the curve may stand still.
    pub(crate) may_stop: bool,
    /// What the first following control was measured to do, if it was.
    pub(crate) profile: Option<Calibration>,
}

/// The shaping of a curve nothing shapes (`NOTHING`).
pub(crate) fn nothing() -> Shaping {
    Shaping {
        may_stop: true,
        ..Shaping::default()
    }
}

/// Whether there are duties the output cannot be given.
pub(crate) fn has_unreachable(shape: &Shaping) -> bool {
    shape.minimum > if shape.may_stop { 1.0 } else { 0.0 }
}

/// Where a duty lands on the output (`landing`): whether the fan stands, the
/// duty it runs at, and what a running fan is held at while its hold keeps
/// it from stopping.
struct Landing {
    stands: bool,
    duty: f64,
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "read by `step_from` alone, which only the tests run"
        )
    )]
    held: f64,
}

fn landing(percent: f64, shape: &Shaping) -> Landing {
    let shifted = clamp(percent + shape.offset, 0.0, 100.0);
    // `held` is what a running fan is given while its hold time keeps it from
    // stopping (`settle_stopped`): where the curve asks for nought, the floor
    // of a fan that may not stand still - its threshold or its minimum, thirty
    // without either (`running_floor`, ADR-0198) -, and the threshold where it
    // asks for less than that.
    if shifted <= 0.0 && shape.may_stop {
        let floor = shape.minimum.max(shape.stop.unwrap_or(0.0));
        let held = if floor > 0.0 {
            floor.min(100.0)
        } else {
            f64::from(RUNNING_FLOOR)
        };
        return Landing {
            stands: true,
            duty: 0.0,
            held,
        };
    }
    let raised = clamp(shifted.max(shape.minimum), 0.0, 100.0);
    if let Some(stop) = shape.stop
        && raised < stop
        && shape.may_stop
    {
        return Landing {
            stands: true,
            duty: 0.0,
            held: stop,
        };
    }
    Landing {
        stands: false,
        duty: raised,
        held: raised,
    }
}

/// The duty the hardware is given once it has settled (`effective`).
pub(crate) fn effective(percent: f64, shape: &Shaping) -> f64 {
    landing(percent, shape).duty
}

/// Where a control stands after one pass: running or not, at what duty, for
/// how long, and whether only its hold time keeps it there (`Settled`).
///
/// The window draws no passes - a line over temperature has no "before" -
/// so this, [`STANDSTILL`] and [`step_from`] are built for the tests alone.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Settled {
    /// Whether the fan is running; a fan at nought that may stand, stands.
    pub(crate) running: bool,
    /// The duty written on that pass.
    pub(crate) duty: f64,
    /// How long it has been running or standing, in seconds.
    pub(crate) since: f64,
    /// Whether it is where it is only because its hold time has not run out
    /// (ADR-0205): running at the duty it stops from, or standing where the
    /// curve asks it to run.
    pub(crate) held: bool,
}

/// A fan that has not been driven yet, which the engine counts as standing,
/// and as standing long enough to start at once (`STANDSTILL`,
/// `State::default`).
#[cfg(test)]
pub(crate) const STANDSTILL: Settled = Settled {
    running: false,
    duty: 0.0,
    since: f64::INFINITY,
    held: false,
};

/// One pass of the engine for one duty a curve asks for, from where the
/// control stood after the pass before: `drive()` with
/// `settle_stopped` and `settle_running`, under the one thing the window
/// never draws - no step limits, so a running fan goes to its duty at once.
/// What it adds to [`effective`] is what depends on the passes before: the
/// start kick, and the hold time (`hold_s`, ADR-0205) with the curve's
/// request that starts a stopped fan before it has run out (`CLEAR_REQUEST`,
/// ADR-0257). A pass stands for `seconds`.
#[cfg(test)]
pub(crate) fn step_from(previous: Settled, percent: f64, shape: &Shaping, seconds: f64) -> Settled {
    let hold = shape.hold.unwrap_or(0.0);
    let landed = landing(percent, shape);
    let longer = previous.since + seconds;
    if landed.stands {
        if !previous.running {
            return Settled {
                running: false,
                duty: 0.0,
                since: longer,
                held: false,
            };
        }
        if previous.since >= hold {
            return Settled {
                running: false,
                duty: 0.0,
                since: 0.0,
                held: false,
            };
        }
        return Settled {
            running: true,
            duty: landed.held,
            since: longer,
            held: true,
        };
    }
    if previous.running {
        return Settled {
            running: true,
            duty: landed.duty,
            since: longer,
            held: false,
        };
    }
    // A fan that may not stand still is never held standing (`settle_running`),
    // nor one whose curve asks for `CLEAR_REQUEST` or more (ADR-0257) - the
    // curve's request with the offset, as `landing` shifts it, before the lift
    // to the minimum (`asked` in `drive`).
    let asked = clamp(percent + shape.offset, 0.0, 100.0);
    if previous.since >= hold || !shape.may_stop || asked >= f64::from(CLEAR_REQUEST) {
        let duty = shape
            .start
            .map_or(landed.duty, |start| landed.duty.max(start));
        return Settled {
            running: true,
            duty,
            since: 0.0,
            held: false,
        };
    }
    Settled {
        running: false,
        duty: 0.0,
        since: longer,
        held: true,
    }
}

/// The duty a fan is started with from standstill, where it is not the
/// duty of the line.
pub(crate) fn start_kick(percent: f64, shape: &Shaping) -> Option<f64> {
    let landed = landing(percent, shape);
    let start = shape.start?;
    (!landed.stands && start > landed.duty).then_some(start)
}

/// The duties at which `landing` changes from one rule to the next, each
/// moved back by the offset (`turns`).
fn turns(shape: &Shaping) -> Vec<f64> {
    let mut at = vec![0.0, shape.minimum, 100.0];
    at.extend(shape.stop);
    at.extend(shape.start);
    at.into_iter().map(|duty| duty - shape.offset).collect()
}

/// Every temperature at which the shaped line can bend or jump, in order
/// (`bends`).
fn bends(points: &[Pair], shape: &Shaping) -> Vec<f64> {
    let mut at = Vec::new();
    let asked = turns(shape);
    for (index, point) in points.iter().enumerate() {
        at.push(point[0]);
        let Some(next) = points.get(index + 1) else {
            continue;
        };
        if next[0] <= point[0] {
            continue;
        }
        for duty in &asked {
            if (point[1] - duty) * (next[1] - duty) < 0.0 {
                let part = (duty - point[1]) / (next[1] - point[1]);
                at.push(point[0] + part * (next[0] - point[0]));
            }
        }
    }
    at.retain(|celsius| celsius.is_finite());
    at.sort_by(f64::total_cmp);
    at.dedup();
    at
}

/// Adds a point to a line unless it is the one the line already ends on
/// (`extend`).
#[expect(clippy::float_cmp, reason = "the same temperature, compared exactly")]
fn extend(line: &mut Vec<Pair>, point: Pair) {
    if let Some(last) = line.last()
        && last[0] == point[0]
        && (last[1] - point[1]).abs() < 1e-9
    {
        return;
    }
    line.push(point);
}

/// The two ends of a straight piece of the line, found from two values
/// inside it (`edge`).
fn edge(from: f64, to: f64, value_at: &impl Fn(f64) -> f64) -> (f64, f64) {
    let third = (to - from) / 3.0;
    let one = value_at(from + third);
    let two = value_at(to - third);
    (2.0 * one - two, 2.0 * two - one)
}

/// The line of what the hardware is given, over the temperatures the points
/// span - exact, not joined point to point.
pub(crate) fn shaped_line(given: &[Pair], shape: &Shaping) -> Vec<Pair> {
    let points = in_order(given);
    let at = bends(&points, shape);
    let value_at = |celsius: f64| effective(graph_at(&points, celsius).unwrap_or(0.0), shape);
    let mut line = Vec::new();
    for (index, from) in at.iter().copied().enumerate() {
        let exact = value_at(from);
        let snapped = |value: f64| {
            if (value - exact).abs() < 1e-9 {
                exact
            } else {
                value
            }
        };
        if let Some(before) = index.checked_sub(1).and_then(|before| at.get(before)) {
            extend(&mut line, [from, snapped(edge(*before, from, &value_at).1)]);
        }
        extend(&mut line, [from, exact]);
        if let Some(to) = at.get(index + 1) {
            extend(&mut line, [from, snapped(edge(from, *to, &value_at).0)]);
        }
    }
    line
}

/// Whether what the hardware is given differs anywhere from what the points
/// ask for, by more than half a percent (`reshapes`).
pub(crate) fn reshapes(given: &[Pair], shape: &Shaping) -> bool {
    let points = in_order(given);
    let at = bends(&points, shape);
    let differs_at = |celsius: f64| {
        graph_at(&points, celsius)
            .is_some_and(|asked| (effective(asked, shape) - asked).abs() > 0.5)
    };
    at.iter().enumerate().any(|(index, celsius)| {
        differs_at(*celsius)
            || at
                .get(index + 1)
                .is_some_and(|next| differs_at(f64::midpoint(*celsius, *next)))
    })
}

/// The temperatures over which a fan starting from standstill is given its
/// start duty rather than the duty of the line.
#[expect(
    clippy::float_cmp,
    reason = "one range's end is the next one's start, the same number"
)]
pub(crate) fn start_ranges(given: &[Pair], shape: &Shaping) -> Vec<(f64, f64)> {
    if shape.start.is_none() {
        return Vec::new();
    }
    let points = in_order(given);
    let at = bends(&points, shape);
    let kicks = |celsius: f64| {
        graph_at(&points, celsius).is_some_and(|asked| start_kick(asked, shape).is_some())
    };
    let mut ranges: Vec<(f64, f64)> = Vec::new();
    let mut take = |from: f64, to: f64| {
        if let Some(last) = ranges.last_mut()
            && last.1 == from
        {
            last.1 = to;
        } else {
            ranges.push((from, to));
        }
    };
    if let [only] = at.as_slice()
        && kicks(*only)
    {
        take(*only, *only);
    }
    for pair in at.windows(2) {
        if kicks(f64::midpoint(pair[0], pair[1])) {
            take(pair[0], pair[1]);
        }
    }
    ranges
}

/// The same as [`effective`], for a curve whose numbers are speeds:
/// through the calibration and back; a standstill is
/// nought revolutions.
pub(crate) fn effective_rpm(rpm: f64, shape: &Shaping) -> Option<f64> {
    let measured = shape.profile.as_ref()?;
    let duty = duty_for_rpm(rpm, measured)?;
    let applied = effective(duty, shape);
    if applied == 0.0 && shape.may_stop {
        return Some(0.0);
    }
    rpm_for_duty(applied, measured)
}

/// Whether that control would stand still if its curve asked for nought: as the
/// planner decides it, a processor fan nobody allowed to stand included
/// (`hwcockpit_config::allowed_to_stand`, ADR-0225).
pub(crate) fn may_stand(controls: &BTreeMap<String, ControlConfig>, control: &ControlInfo) -> bool {
    let entry = controls.get(&control.id);
    if !control.supports_zero || entry.is_some_and(|entry| entry.role == Some(FanRole::Pump)) {
        return false;
    }
    hwcockpit_config::allowed_to_stand(entry, control.stopping_needs_release)
}

/// The least fixed duty a control's error behaviour may have (`MIN_FALLBACK`):
/// a fixed duty is above nought (ADR-0025).
const MIN_FALLBACK: f64 = 1.0;

/// The least fixed duty a control may run at without a reading:
/// its own minimum and the hardware's, held to the floor
/// of a fan that may not stand still, never under one per cent.
pub(crate) fn fallback_floor(config: &Config, control: &ControlInfo) -> f64 {
    let entry = config.controls.get(&control.id);
    let own = entry
        .map_or(0.0, |entry| entry.params.minimum)
        .max(control.min_duty);
    let pump = entry.is_some_and(|entry| entry.role == Some(FanRole::Pump));
    let kept = if pump || may_stand(&config.controls, control) {
        own
    } else {
        running_floor(own, entry.and_then(|entry| entry.params.stop))
    };
    clamp(f64::from(kept), MIN_FALLBACK, 100.0)
}

/// A typed fixed duty as the draft takes it: held between the control's
/// floor and a hundred.
pub(crate) fn fixed_fallback(percent: f64, floor: f64) -> f64 {
    clamp(percent, floor, 100.0)
}

/// What the controls following a curve do with its duty (`shaping`): the
/// strictest minimum, standing still only where every one may, and offset,
/// stop, start and hold of the first control that sets any of them.
///
/// The first that sets an offset is the first whose offset is not nought:
/// the configuration's types write an offset of nought and none alike.
pub(crate) fn shaping(config: &Config, controls: &[ControlInfo], following: &[String]) -> Shaping {
    if following.is_empty() {
        return nothing();
    }
    let mut minimum: f64 = 0.0;
    let mut offset = 0.0;
    let mut stop = None;
    let mut start = None;
    let mut hold = None;
    let mut taken = false;
    let mut may_stop = true;
    let mut profile: Option<Calibration> = None;
    for id in following {
        let entry = config.controls.get(id);
        let params = entry.map(|entry| &entry.params);
        let control = controls.iter().find(|each| &each.id == id);
        if profile.is_none() {
            profile = entry.and_then(|entry| entry.calibration.clone());
        }
        let own_minimum = params.map_or(0.0, |params| params.minimum);
        let floor = if entry.is_some_and(|entry| entry.role == Some(FanRole::Pump)) {
            pump_floor(own_minimum)
        } else {
            0.0
        };
        let own = control
            .map_or(0.0, |control| control.min_duty)
            .max(own_minimum)
            .max(floor);
        let stands = control.is_none_or(|control| may_stand(&config.controls, control));
        let stored_stop = params.and_then(|params| params.stop);
        minimum = minimum.max(f64::from(if stands {
            own
        } else {
            running_floor(own, stored_stop)
        }));
        let params_stop = stored_stop.map(f64::from);
        may_stop = may_stop && stands;
        let params_start = params.and_then(|params| params.start).map(f64::from);
        let params_offset = params.map_or(0.0, |params| f64::from(params.offset));
        if !taken && (params_offset != 0.0 || params_stop.is_some() || params_start.is_some()) {
            offset = params_offset;
            stop = params_stop;
            start = params_start;
            hold = Some(hold_of(params.and_then(|params| params.hold_s)));
            taken = true;
        }
    }
    let hold = hold.or_else(|| {
        Some(hold_of(
            following
                .first()
                .and_then(|first| config.controls.get(first))
                .and_then(|entry| entry.params.hold_s),
        ))
    });
    Shaping {
        minimum: clamp(minimum, 0.0, 100.0),
        offset,
        stop,
        start,
        hold,
        may_stop,
        profile,
    }
}

/// The hold the planner gives an output: what is stored, thirty seconds
/// where nothing is.
fn hold_of(stored: Option<f32>) -> f64 {
    f64::from(stored.unwrap_or(CONTROL_HOLD_S))
}

/// What the plot and the point table draw a curve with (`Against`): the
/// shaping, and the output it is a preview against where it is one.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Against {
    pub(crate) shape: Shaping,
    pub(crate) preview: Option<String>,
}

/// The shaping a curve is drawn with: its followers', or one chosen output's
/// where it does not follow (ADR-0111).
pub(crate) fn shaping_against(
    config: &Config,
    controls: &[ControlInfo],
    following: &[String],
    preview: &str,
) -> Against {
    if preview.is_empty() || following.iter().any(|id| id == preview) {
        return Against {
            shape: shaping(config, controls, following),
            preview: None,
        };
    }
    Against {
        shape: shaping(config, controls, &[preview.to_owned()]),
        preview: Some(preview.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(minimum: f64, stop: Option<f64>, start: Option<f64>, may_stop: bool) -> Shaping {
        Shaping {
            minimum,
            stop,
            start,
            may_stop,
            ..Shaping::default()
        }
    }

    /// The arithmetic and the shared vectors: nought is a
    /// standstill where the fan may stand, the minimum lifts the rest, and
    /// under the stop threshold the fan stands.
    #[test]
    fn a_duty_lands_as_the_engine_lands_it() {
        let lifted = shape(30.0, None, None, true);
        assert!((effective(0.0, &lifted)).abs() < f64::EPSILON);
        assert!((effective(10.0, &lifted) - 30.0).abs() < f64::EPSILON);
        assert!((effective(50.0, &lifted) - 50.0).abs() < f64::EPSILON);
        let kept = shape(30.0, None, None, false);
        assert!((effective(0.0, &kept) - 30.0).abs() < f64::EPSILON);
        let stopping = shape(20.0, Some(25.0), None, true);
        assert!((effective(22.0, &stopping)).abs() < f64::EPSILON);
    }

    /// The example of `shaped_line`'s comment: points at 30 °C/0 % and
    /// 70 °C/100 %, a minimum of 25 %, standing allowed - the line says 25 at
    /// 35 °C, never 12.5, and drops to nought at the first point.
    #[test]
    fn the_shaped_line_follows_the_minimum_between_the_points() {
        let line = shaped_line(
            &[[30.0, 0.0], [70.0, 100.0]],
            &shape(25.0, None, None, true),
        );
        let at = |celsius: f64| {
            line.iter()
                .rev()
                .find(|point| point[0] <= celsius)
                .map(|point| point[1])
        };
        assert_eq!(line.first(), Some(&[30.0, 0.0]));
        assert_eq!(at(35.0), Some(25.0));
        assert_eq!(line.last(), Some(&[70.0, 100.0]));
        assert!(reshapes(
            &[[30.0, 0.0], [70.0, 100.0]],
            &shape(25.0, None, None, true)
        ));
        assert!(!reshapes(
            &[[30.0, 40.0], [70.0, 100.0]],
            &shape(25.0, None, None, true)
        ));
    }

    #[test]
    fn a_start_duty_kicks_where_the_line_is_lower() {
        let kicking = shape(10.0, None, Some(40.0), true);
        assert_eq!(start_kick(20.0, &kicking), Some(40.0));
        assert_eq!(start_kick(50.0, &kicking), None);
        assert_eq!(start_kick(0.0, &kicking), None);
        assert_eq!(
            start_ranges(&[[30.0, 20.0], [70.0, 60.0]], &kicking),
            vec![(30.0, 50.0)]
        );
    }

    #[test]
    fn unreachable_duties_need_a_minimum_above_what_standing_reaches() {
        assert!(!has_unreachable(&nothing()));
        assert!(!has_unreachable(&shape(1.0, None, None, true)));
        assert!(has_unreachable(&shape(1.0, None, None, false)));
        assert!(has_unreachable(&shape(30.0, None, None, true)));
    }

    /// The duty the hardware is actually given: the cases where the window
    /// and the engine could come apart.
    mod arithmetic {
        use serde_json::json;

        use super::super::*;
        use crate::curves::fixtures::{a_calibration, a_config, a_control, ids};

        /// A shape that changes nothing, with what a case sets.
        fn no_shaping() -> Shaping {
            nothing()
        }

        /// "is shifted by the offset, and never outside the percentages".
        #[test]
        fn a_duty_is_shifted_by_the_offset_within_the_percentages() {
            let by = |offset: f64, may_stop: bool| Shaping {
                offset,
                may_stop,
                ..no_shaping()
            };
            assert_eq!(effective(40.0, &by(10.0, true)), 50.0);
            assert_eq!(effective(95.0, &by(20.0, true)), 100.0);
            assert_eq!(effective(5.0, &by(-20.0, false)), 0.0);
        }

        /// "is left alone below the threshold where stopping is not allowed":
        /// the threshold says how a fan behaves at low duties, not whether it
        /// may be stopped.
        #[test]
        fn a_duty_below_the_threshold_is_left_alone_where_stopping_is_not_allowed() {
            let kept = Shaping {
                stop: Some(25.0),
                may_stop: false,
                ..no_shaping()
            };
            assert_eq!(effective(15.0, &kept), 15.0);
            let floored = Shaping {
                minimum: 10.0,
                ..kept
            };
            assert_eq!(effective(20.0, &floored), 20.0);
        }

        /// "shapes a speed by way of a duty, as the service does".
        #[test]
        fn a_speed_is_shaped_by_way_of_a_duty() {
            let shape = Shaping {
                profile: Some(a_calibration(json!({}))),
                minimum: 60.0,
                ..no_shaping()
            };
            assert_eq!(effective_rpm(500.0, &shape), Some(1000.0));
        }

        /// "draws a stopped fan as stopped, not as the slowest it ever
        /// measured".
        #[test]
        fn a_stopped_fan_is_drawn_at_nought_revolutions() {
            let shape = Shaping {
                profile: Some(a_calibration(json!({}))),
                offset: -100.0,
                ..no_shaping()
            };
            assert_eq!(effective_rpm(1000.0, &shape), Some(0.0));
        }

        /// "answers nothing at all without a calibration".
        #[test]
        fn a_speed_is_nothing_without_a_calibration() {
            assert_eq!(effective_rpm(1000.0, &no_shaping()), None);
        }

        /// "changes nothing when nothing follows it".
        #[test]
        fn a_curve_nothing_follows_is_shaped_by_nothing() {
            let shape = shaping(&a_config(json!({})), &[], &[]);
            assert_eq!(shape, nothing());
            assert_eq!(
                (shape.minimum, shape.offset, shape.stop, shape.start),
                (0.0, 0.0, None, None)
            );
            assert!(shape.may_stop && shape.profile.is_none());
        }

        /// "takes the strictest floor of every fan that follows it".
        #[test]
        fn a_curve_takes_the_strictest_floor_of_its_fans() {
            let config =
                a_config(json!({ "controls": { "pwm/1": { "params": { "minimum": 35 } } } }));
            let controls = [
                a_control("pwm/0", json!({ "min_duty": 20 })),
                a_control("pwm/1", json!({ "min_duty": 25 })),
            ];
            assert_eq!(
                shaping(&config, &controls, &ids(&["pwm/0", "pwm/1"])).minimum,
                35.0
            );
        }

        /// "lets a curve stand still only when every fan that follows it may".
        #[test]
        fn a_curve_stands_still_only_where_every_fan_may() {
            let config = a_config(json!({ "controls": { "pwm/1": { "role": "pump" } } }));
            let controls = [a_control("pwm/0", json!({})), a_control("pwm/1", json!({}))];
            assert!(shaping(&config, &controls, &ids(&["pwm/0"])).may_stop);
            assert!(!shaping(&config, &controls, &ids(&["pwm/0", "pwm/1"])).may_stop);
        }

        /// "draws a fan that may not stand still at its running floor
        /// (ADR-0198)": thirty without a minimum or a threshold, the
        /// threshold where it stalls.
        #[test]
        fn a_fan_that_may_not_stand_still_is_drawn_at_its_running_floor() {
            let header = [a_control("pwm/0", json!({ "min_duty": 0 }))];
            let forbidden =
                a_config(json!({ "controls": { "pwm/0": { "zero_rpm_allowed": false } } }));
            assert_eq!(shaping(&forbidden, &header, &ids(&["pwm/0"])).minimum, 30.0);
            let stops_at = a_config(json!({ "controls": { "pwm/0": {
                "zero_rpm_allowed": false, "params": { "stop": 24 } } } }));
            assert_eq!(shaping(&stops_at, &header, &ids(&["pwm/0"])).minimum, 24.0);
        }

        /// "says nothing about standing still for a control this machine
        /// has not got": left out rather than counted as a no.
        #[test]
        fn a_control_this_machine_has_not_got_says_nothing_about_standing() {
            assert!(shaping(&a_config(json!({})), &[], &ids(&["pwm/gone"])).may_stop);
        }

        /// "takes the offset and the threshold from the first control that
        /// sets either".
        #[test]
        fn the_offset_and_threshold_are_the_first_setting_control_s() {
            let config = a_config(json!({ "controls": {
                "pwm/0": { "params": {} },
                "pwm/1": { "params": { "offset": 5, "stop": 15 } },
                "pwm/2": { "params": { "offset": -5, "stop": 40 } },
            } }));
            let controls = [
                a_control("pwm/0", json!({})),
                a_control("pwm/1", json!({})),
                a_control("pwm/2", json!({})),
            ];
            let shape = shaping(&config, &controls, &ids(&["pwm/0", "pwm/1", "pwm/2"]));
            assert_eq!((shape.offset, shape.stop), (5.0, Some(15.0)));
        }

        /// "reads no threshold as no threshold, not as one of nought".
        #[test]
        fn no_threshold_is_read_as_none() {
            let config = a_config(
                json!({ "controls": { "pwm/0": { "params": { "offset": 5, "stop": null } } } }),
            );
            let shape = shaping(&config, &[a_control("pwm/0", json!({}))], &ids(&["pwm/0"]));
            assert_eq!(shape.stop, None);
        }

        /// The outputs of "what a curve is drawn against (ADR-0111)".
        fn drawn_against() -> (Config, [ControlInfo; 3]) {
            let config = a_config(json!({ "controls": {
                "pwm/0": { "params": { "minimum": 25 } },
                "pwm/1": { "params": { "minimum": 40, "start": 60 } },
                "pwm/2": { "params": { "offset": 5 } },
            } }));
            let controls = [
                a_control("pwm/0", json!({})),
                a_control("pwm/1", json!({})),
                a_control("pwm/2", json!({})),
            ];
            (config, controls)
        }

        /// "is what is in force while no preview is chosen".
        #[test]
        fn a_curve_is_drawn_against_what_is_in_force_without_a_preview() {
            let (config, controls) = drawn_against();
            let followers = ids(&["pwm/0", "pwm/1"]);
            assert_eq!(
                shaping_against(&config, &controls, &followers, ""),
                Against {
                    shape: shaping(&config, &controls, &followers),
                    preview: None,
                }
            );
        }

        /// "stays what is in force for a previewed output that follows": the
        /// followers together, not called a preview.
        #[test]
        fn a_previewed_follower_is_drawn_against_what_is_in_force() {
            let (config, controls) = drawn_against();
            let followers = ids(&["pwm/0", "pwm/1"]);
            assert_eq!(
                shaping_against(&config, &controls, &followers, "pwm/0"),
                Against {
                    shape: shaping(&config, &controls, &followers),
                    preview: None,
                }
            );
        }

        /// "is the previewed output's own shaping where it does not follow":
        /// its own floor, not the follower's 25 mixed in.
        #[test]
        fn a_previewed_output_that_does_not_follow_is_drawn_with_its_own_shaping() {
            let (config, controls) = drawn_against();
            let against = shaping_against(&config, &controls, &ids(&["pwm/0"]), "pwm/1");
            assert_eq!(against.preview.as_deref(), Some("pwm/1"));
            assert_eq!(against.shape, shaping(&config, &controls, &ids(&["pwm/1"])));
            assert_eq!(
                (against.shape.minimum, against.shape.start),
                (40.0, Some(60.0))
            );
        }

        /// "previews a curve nothing follows".
        #[test]
        fn a_curve_nothing_follows_is_previewed() {
            let (config, controls) = drawn_against();
            let against = shaping_against(&config, &controls, &[], "pwm/2");
            assert_eq!(against.preview.as_deref(), Some("pwm/2"));
            assert_eq!(against.shape.offset, 5.0);
        }

        /// "whether a control would stand still": "needs hardware that can".
        #[test]
        fn standing_still_needs_hardware_that_can() {
            let control = a_control("pwm/0", json!({ "supports_zero": false }));
            assert!(!may_stand(&a_config(json!({})).controls, &control));
        }

        /// "is never true of a pump, whatever is stored" (ADR-0019).
        #[test]
        fn a_pump_never_stands_still() {
            let config = a_config(
                json!({ "controls": { "pwm/0": { "role": "pump", "zero_rpm_allowed": true } } }),
            );
            assert!(!may_stand(&config.controls, &a_control("pwm/0", json!({}))));
        }

        /// "lets the hardware answer where nothing was stored" (F-031, F-032).
        #[test]
        fn the_hardware_answers_where_nothing_was_stored() {
            let none = a_config(json!({}));
            let needs_release = a_control("pwm/0", json!({ "stopping_needs_release": true }));
            assert!(!may_stand(&none.controls, &needs_release));
            assert!(may_stand(&none.controls, &a_control("pwm/0", json!({}))));
        }

        /// "lets a stored yes release a card that needs one".
        #[test]
        fn a_stored_yes_releases_a_card_that_needs_one() {
            let released =
                a_config(json!({ "controls": { "pwm/0": { "zero_rpm_allowed": true } } }));
            let card = a_control("pwm/0", json!({ "stopping_needs_release": true }));
            assert!(may_stand(&released.controls, &card));
        }

        /// "the least a control may hold without a reading": "is one percent
        /// where nothing stands in the way".
        #[test]
        fn the_least_fixed_duty_is_one_percent_where_nothing_stands_in_the_way() {
            let control = a_control("pwm/0", json!({ "min_duty": 0 }));
            assert_eq!(fallback_floor(&a_config(json!({})), &control), 1.0);
        }

        /// "is the stricter of the hardware's floor and the stored one".
        #[test]
        fn the_least_fixed_duty_is_the_stricter_floor() {
            let control = a_control("pwm/0", json!({ "min_duty": 25 }));
            let config =
                a_config(json!({ "controls": { "pwm/0": { "params": { "minimum": 40 } } } }));
            assert_eq!(fallback_floor(&config, &control), 40.0);
            assert_eq!(fallback_floor(&a_config(json!({})), &control), 25.0);
        }

        /// "keeps a fan that may not stand still at its running floor
        /// (ADR-0198)".
        #[test]
        fn the_least_fixed_duty_keeps_a_fan_that_may_not_stand_still_running() {
            let control = a_control("pwm/0", json!({ "min_duty": 0 }));
            let forbidden =
                a_config(json!({ "controls": { "pwm/0": { "zero_rpm_allowed": false } } }));
            assert_eq!(fallback_floor(&forbidden, &control), 30.0);
            let stops_at = a_config(json!({ "controls": { "pwm/0": {
                "zero_rpm_allowed": false, "params": { "stop": 22 } } } }));
            assert_eq!(fallback_floor(&stops_at, &control), 22.0);
        }

        /// The pump's floor: "is sixty for a pump without a
        /// minimum of its own" - the configuration writes no minimum as
        /// nought - and "is the pump's own minimum where one is set"; the
        /// sixty the configuration's, which the planner lifts a pump to.
        #[test]
        fn a_pump_is_held_at_sixty_or_at_its_own_minimum() {
            let floor = |minimum: u32| {
                let config = a_config(json!({ "controls": { "pwm/0": {
                    "role": "pump", "params": { "minimum": minimum } } } }));
                shaping(&config, &[a_control("pwm/0", json!({}))], &ids(&["pwm/0"])).minimum
            };
            assert_eq!(floor(0), f64::from(hwcockpit_config::PUMP_FLOOR));
            assert_eq!(floor(0), 60.0);
            assert_eq!(floor(40), 40.0);
            assert_eq!(floor(75), 75.0);
        }
    }

    /// What the editor draws between the points of
    /// a curve, and what happens over several passes.
    mod shaped {
        use serde_json::json;

        use super::super::*;
        use crate::curves::fixtures::{a_config, a_control, ids};

        /// The example the drawn line was found wrong by (2026-10-09): a
        /// minimum between two points.
        const FROM_NOUGHT: [Pair; 2] = [[30.0, 0.0], [70.0, 100.0]];

        /// The value of a drawn line at a temperature, between two of its
        /// vertices.
        fn line_at(line: &[Pair], celsius: f64) -> Option<f64> {
            line.windows(2).find_map(|pair| {
                let (before, after) = (pair[0], pair[1]);
                (before[0] < after[0] && before[0] <= celsius && celsius <= after[0]).then(|| {
                    let share = (celsius - before[0]) / (after[0] - before[0]);
                    before[1] + share * (after[1] - before[1])
                })
            })
        }

        fn close(found: Option<f64>, wanted: f64) -> bool {
            found.is_some_and(|found| (found - wanted).abs() < 5e-7)
        }

        /// "agrees with effective() everywhere between the points": a
        /// temperature exactly on a jump has two values on the line; any
        /// other has one, and it is the engine's.
        #[test]
        fn the_shaped_line_agrees_with_effective_between_the_points() {
            let points = [[25.0, 10.0], [40.0, 30.0], [55.0, 20.0], [80.0, 90.0]];
            let shape = Shaping {
                minimum: 22.0,
                stop: Some(25.0),
                offset: -3.0,
                ..nothing()
            };
            let line = shaped_line(&points, &shape);
            let mut celsius = 25.5;
            while celsius < 80.0 {
                let wanted = effective(graph_at(&points, celsius).unwrap_or(0.0), &shape);
                #[expect(clippy::float_cmp, reason = "a vertex exactly on that temperature")]
                let on_a_jump = line.iter().any(|point| point[0] == celsius);
                if !on_a_jump {
                    assert!(
                        close(line_at(&line, celsius), wanted),
                        "{celsius} °C: {:?}, wanted {wanted}",
                        line_at(&line, celsius)
                    );
                }
                celsius += 0.5;
            }
        }

        /// "drops to standstill below the stop threshold as a step, not a
        /// slope": 30 % is asked at 42 °C, standing below, running from
        /// there.
        #[test]
        fn the_shaped_line_drops_to_standstill_as_a_step() {
            let shape = Shaping {
                stop: Some(30.0),
                ..nothing()
            };
            let line = shaped_line(&FROM_NOUGHT, &shape);
            assert!(line.contains(&[42.0, 0.0]), "{line:?}");
            assert!(line.contains(&[42.0, 30.0]), "{line:?}");
            assert!(close(line_at(&line, 41.0), 0.0));
            assert!(close(line_at(&line, 43.0), 32.5));
        }

        /// "is the points themselves where nothing shapes them".
        #[test]
        fn the_shaped_line_is_the_points_where_nothing_shapes_them() {
            let points = [[30.0, 20.0], [50.0, 50.0], [70.0, 100.0]];
            assert_eq!(shaped_line(&points, &nothing()), points.to_vec());
            assert!(!reshapes(&points, &nothing()));
        }

        /// "draws nothing for a curve without points".
        #[test]
        fn the_shaped_line_of_no_points_is_nothing() {
            let shape = Shaping {
                minimum: 25.0,
                ..nothing()
            };
            assert_eq!(shaped_line(&[], &shape), Vec::<Pair>::new());
        }

        /// "a pump without a minimum": "is drawn at the pump floor, as the
        /// planner lifts it".
        #[test]
        fn a_pump_without_a_minimum_is_drawn_at_the_pump_floor() {
            let config = a_config(json!({ "controls": { "pwm/0": { "role": "pump" } } }));
            let shape = shaping(&config, &[a_control("pwm/0", json!({}))], &ids(&["pwm/0"]));
            assert_eq!(shape.minimum, f64::from(hwcockpit_config::PUMP_FLOOR));
            assert!(!shape.may_stop);
        }

        /// "is drawn at its own minimum where it has one".
        #[test]
        fn a_pump_is_drawn_at_its_own_minimum_where_it_has_one() {
            let config = a_config(json!({ "controls": { "pwm/0": {
                "role": "pump", "params": { "minimum": 40 } } } }));
            let shape = shaping(&config, &[a_control("pwm/0", json!({}))], &ids(&["pwm/0"]));
            assert_eq!(shape.minimum, 40.0);
        }

        /// The fan of "a fan starting from standstill".
        fn starting() -> Shaping {
            Shaping {
                start: Some(45.0),
                stop: Some(25.0),
                ..nothing()
            }
        }

        fn settled(running: bool, duty: f64, since: f64, held: bool) -> Settled {
            Settled {
                running,
                duty,
                since,
                held,
            }
        }

        /// "is started with its start duty and runs at the line from then
        /// on".
        #[test]
        fn a_fan_is_started_with_its_start_duty_and_runs_at_the_line_after() {
            let first = step_from(STANDSTILL, 30.0, &starting(), 1.0);
            assert_eq!(first, settled(true, 45.0, 0.0, false));
            assert_eq!(
                step_from(first, 30.0, &starting(), 1.0),
                settled(true, 30.0, 1.0, false)
            );
        }

        /// "stops below the threshold and is kicked again when it starts".
        #[test]
        fn a_fan_stops_below_the_threshold_and_is_kicked_again() {
            let running = settled(true, 70.0, 10.0, false);
            let stopped = step_from(running, 20.0, &starting(), 1.0);
            assert_eq!(stopped, settled(false, 0.0, 0.0, false));
            assert_eq!(step_from(stopped, 30.0, &starting(), 1.0).duty, 45.0);
        }

        /// "is held at its threshold until its hold time has run out"
        /// (ADR-0205): the hold keeps a fan that just started from stopping,
        /// at its threshold, and one that just stopped from starting.
        #[test]
        fn a_fan_is_held_at_its_threshold_until_its_hold_time_has_run_out() {
            let held = Shaping {
                hold: Some(2.0),
                ..starting()
            };
            let mut state = step_from(STANDSTILL, 30.0, &held, 1.0);
            state = step_from(state, 20.0, &held, 1.0);
            assert_eq!(state, settled(true, 25.0, 1.0, true));
            state = step_from(state, 20.0, &held, 1.0);
            assert_eq!(state.duty, 25.0);
            state = step_from(state, 20.0, &held, 1.0);
            assert!(!state.running);
            state = step_from(state, 30.0, &held, 1.0);
            assert_eq!(state, settled(false, 0.0, 1.0, true));
            state = step_from(state, 30.0, &held, 1.0);
            state = step_from(state, 30.0, &held, 1.0);
            assert_eq!(state.duty, 45.0);
        }

        /// "takes the hold time from the output, thirty seconds unless it
        /// says".
        #[test]
        fn the_hold_time_is_the_output_s_thirty_seconds_unless_it_says() {
            let config = a_config(json!({ "controls": {
                "pwm/0": { "params": { "stop": 25 } },
                "pwm/1": { "params": { "hold_s": 5 } },
            } }));
            let hold = |id: &str| shaping(&config, &[a_control(id, json!({}))], &ids(&[id])).hold;
            assert_eq!(hold("pwm/0"), Some(30.0));
            assert_eq!(hold("pwm/1"), Some(5.0));
            assert_eq!(shaping(&config, &[], &[]).hold, None);
        }

        /// "is started at the line where the line asks for more".
        #[test]
        fn a_fan_is_started_at_the_line_where_the_line_asks_for_more() {
            assert_eq!(step_from(STANDSTILL, 70.0, &starting(), 1.0).duty, 70.0);
            assert_eq!(start_kick(70.0, &starting()), None);
        }

        /// What "the start kick of a calibrated output" is about: measured,
        /// and not yet taken over as parameters (ADR-0113).
        fn calibrated() -> Config {
            a_config(json!({ "controls": { "pwm/0": { "calibration": {
                "start": 31, "stop": 22, "rpm_min": 400, "rpm_max": 1500, "table": [] } } } }))
        }

        /// "is not drawn while the measurement has not been taken over":
        /// nothing in the editor reads the calibration for it.
        #[test]
        fn a_start_kick_is_not_drawn_before_the_measurement_is_taken_over() {
            let shape = shaping(
                &calibrated(),
                &[a_control("pwm/0", json!({}))],
                &ids(&["pwm/0"]),
            );
            assert_eq!(shape.start, None);
            assert_eq!(start_kick(25.0, &shape), None);
        }

        /// "is drawn once it has, from the card or by a calibration", and the
        /// setup's way to the same parameters lands there
        /// too.
        #[test]
        fn a_start_kick_is_drawn_once_the_measurement_is_taken_over() {
            use crate::outputs::{Tuned, patches_of, with_patches};
            let fans = [a_control("pwm/0", json!({}))];
            let taken = with_patches(
                &calibrated(),
                "pwm/0",
                &patches_of(&Tuned::Measured {
                    start: 31.0,
                    stop: 22.0,
                }),
            );
            let shape = shaping(&taken, &fans, &ids(&["pwm/0"]));
            assert_eq!((shape.start, shape.stop), (Some(31.0), Some(22.0)));
            assert_eq!(start_kick(25.0, &shape), Some(31.0));

            let mut applied = calibrated();
            let entry = applied.controls.get("pwm/0").cloned().unwrap_or_default();
            applied
                .controls
                .insert("pwm/0".to_owned(), crate::presets::with_measured(&entry));
            assert_eq!(
                start_kick(25.0, &shaping(&applied, &fans, &ids(&["pwm/0"]))),
                Some(31.0)
            );
        }

        /// "has nothing to add where the minimum already holds the fan at its
        /// start": the line never asks for less than the start.
        #[test]
        fn a_start_kick_adds_nothing_where_the_minimum_holds_the_fan_at_its_start() {
            let held = a_config(json!({ "controls": { "pwm/0": {
                "params": { "start": 31, "stop": 22, "minimum": 31 },
                "calibration": { "start": 31, "stop": 22, "rpm_min": 400,
                                 "rpm_max": 1500, "table": [] } } } }));
            let shape = shaping(&held, &[a_control("pwm/0", json!({}))], &ids(&["pwm/0"]));
            assert_eq!(start_kick(25.0, &shape), None);
        }
    }

    /// The shared vectors: what the window draws for a curve on an output, held
    /// against what the engine drives (ADR-0111). The expectations are the
    /// engine's (`crates/hwcockpit-engine/tests/effective_duty.rs`); here they
    /// go through the window's chain - `graph_at`, `shaping`, `step_from` from
    /// [`STANDSTILL`] - and every duty the engine gives is one the editor
    /// draws: on the line (`effective`) or as the start beside it
    /// (`start_kick`), unless the hold time keeps the fan where it was.
    mod vectors {
        use serde_json::{Value, json};

        use super::super::*;
        use crate::curves::math::graph_at;

        const VECTORS: &str =
            include_str!("../../../hwcockpit-engine/tests/vectors/effective-duty.json");
        const CONTROL: &str = "lpc/nct6798d/control/0";

        fn vectors() -> Vec<Value> {
            let file: Value = serde_json::from_str(VECTORS).expect("the vectors' file");
            file["vectors"]
                .as_array()
                .cloned()
                .expect("a list of vectors")
        }

        fn number(value: &Value) -> f64 {
            value.as_f64().expect("a number")
        }

        fn config(vector: &Value) -> Config {
            crate::contents::tests::a_config(json!({ "controls": { CONTROL: vector["control"] } }))
        }

        fn hardware(vector: &Value) -> ControlInfo {
            let hardware = &vector["hardware"];
            serde_json::from_value(json!({
                "id": CONTROL,
                "name": CONTROL,
                "min_duty": hardware["min_duty"],
                "supports_zero": hardware["supports_zero"],
                "stopping_needs_release": hardware["stopping_needs_release"],
                "writable": true,
            }))
            .expect("a control")
        }

        fn points(vector: &Value) -> Vec<Pair> {
            vector["points"]
                .as_array()
                .expect("points")
                .iter()
                .map(|point| [number(&point[0]), number(&point[1])])
                .collect()
        }

        /// The output of a vector following the curve: what is in force.
        fn following(vector: &Value) -> Shaping {
            shaping(&config(vector), &[hardware(vector)], &[CONTROL.to_owned()])
        }

        /// The output of a vector as a preview (ADR-0111): a curve nothing
        /// follows, drawn against that output.
        fn previewed(vector: &Value) -> Shaping {
            let against = shaping_against(&config(vector), &[hardware(vector)], &[], CONTROL);
            assert_eq!(against.preview.as_deref(), Some(CONTROL));
            against.shape
        }

        fn holds(vector: &Value, shape: &Shaping) {
            let id = vector["id"].as_str().unwrap_or_default();
            let points = points(vector);
            let mut state = STANDSTILL;
            for (index, step) in vector["steps"]
                .as_array()
                .expect("steps")
                .iter()
                .enumerate()
            {
                let celsius = number(&step["celsius"]);
                let stopped = step["duty"] == "stopped";
                let expected = if stopped { 0.0 } else { number(&step["duty"]) };
                let where_ = format!(
                    "{id}, step {index} at {celsius} °C: expected {}",
                    step["duty"]
                );
                let asked =
                    graph_at(&points, celsius).unwrap_or_else(|| panic!("{where_}: a duty"));
                state = step_from(state, asked, shape, 1.0);
                assert!(
                    (state.duty - expected).abs() < 0.005,
                    "{where_}: given {}",
                    state.duty
                );
                // A standstill is a fan that stopped, not one that runs at
                // nought.
                if stopped {
                    assert!(!state.running, "{where_}: still running");
                }
                let line = effective(asked, shape);
                let start = start_kick(asked, shape);
                let shown = state.held
                    || (line - state.duty).abs() < 0.01
                    || start.is_some_and(|start| (start - state.duty).abs() < 0.01);
                assert!(shown, "{where_}: the editor shows {line} and {start:?}");
            }
        }

        #[test]
        fn the_duty_the_window_draws_is_the_duty_the_engine_drives() {
            let vectors = vectors();
            assert!(!vectors.is_empty(), "vectors to compare");
            for vector in &vectors {
                // A vector the window answers differently would carry
                // `ui_known_difference`; none does since 2026-10-09, and one
                // that came would have to fail here with its reason.
                assert!(
                    vector.get("ui_known_difference").is_none(),
                    "{}: a known difference to look at",
                    vector["id"]
                );
                holds(vector, &following(vector));
            }
        }

        #[test]
        fn the_preview_draws_with_what_a_following_output_is_drawn_with() {
            for vector in &vectors() {
                let (previewed, following) = (previewed(vector), following(vector));
                assert_eq!(previewed, following, "{}", vector["id"]);
                assert_eq!(
                    shaped_line(&points(vector), &previewed),
                    shaped_line(&points(vector), &following)
                );
                holds(vector, &previewed);
            }
        }

        #[test]
        fn a_fan_held_by_its_hold_time_stays_where_it_was() {
            let shape = Shaping {
                minimum: 20.0,
                stop: Some(25.0),
                start: Some(50.0),
                hold: Some(3.0),
                may_stop: true,
                ..Shaping::default()
            };
            // From standstill, started at once with the start duty.
            let started = step_from(STANDSTILL, 40.0, &shape, 1.0);
            assert_eq!(
                (started.running, started.duty, started.since),
                (true, 50.0, 0.0)
            );
            // Asked to stop a second later: held at the threshold.
            let held = step_from(started, 10.0, &shape, 1.0);
            assert_eq!((held.running, held.duty, held.held), (true, 25.0, true));
            let held = step_from(held, 10.0, &shape, 1.0);
            let held = step_from(held, 10.0, &shape, 1.0);
            assert!(held.held);
            // Run long enough: it stops, and stays standing while held.
            let stopped = step_from(held, 10.0, &shape, 1.0);
            assert_eq!(
                (stopped.running, stopped.duty, stopped.held),
                (false, 0.0, false)
            );
            let waiting = step_from(stopped, 40.0, &shape, 1.0);
            assert_eq!((waiting.running, waiting.held), (false, true));
        }
    }
}
