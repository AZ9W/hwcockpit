// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the curve editor hands its plot: lines, an axis, guides, a band, a
//! ghost.
//!
//! A curve and the shaping of the outputs that follow it go in, and what a
//! surface draws comes out: the kinds that get one, the lines, the value
//! axis and how far it is rounded up, the shaping as it has to be drawn, the
//! guides, the band and the ghost.

use hwcockpit_config::CurveDef;

use crate::curves::math::{
    duty_for_rpm, falling_branch, flat_line, in_rpm, pairs, rising_branch, rpm_for_duty,
};
use crate::curves::shape::{Shaping, effective_rpm};
use crate::curves::{MAX_RPM, Pair};

/// The kinds this build can store, in the order the design lists them
/// (`KINDS`).
pub(crate) const KINDS: [&str; 7] = ["graph", "linear", "flat", "mix", "trigger", "sync", "auto"];

/// The shape a kind change starts from where there is nothing to carry over
/// (`FROM`, `TO`).
pub(crate) const FROM: Pair = [30.0, 30.0];
pub(crate) const TO: Pair = [70.0, 100.0];

/// How far a value axis of revolutions is rounded up (`RPM_ROUNDING`).
const RPM_ROUNDING: f64 = 100.0;

/// The symbols a curve's numbers are counted in (`SI_PERCENT`, `SI_RPM`):
/// the same in either language.
pub(crate) const SI_PERCENT: &str = "%";
pub(crate) const SI_RPM: &str = "rpm";

/// The symbol a curve's numbers are counted in.
pub(crate) fn unit_of(curve: Option<&CurveDef>) -> &'static str {
    if in_rpm(curve) { SI_RPM } else { SI_PERCENT }
}

/// The highest a point of a curve may be put.
pub(crate) fn ceiling_for(curve: Option<&CurveDef>) -> f64 {
    if in_rpm(curve) { MAX_RPM } else { 100.0 }
}

/// Which kinds get a surface at all (`drawable`).
pub(crate) fn drawable(kind: Option<&str>) -> bool {
    matches!(kind, Some("graph" | "linear" | "flat" | "trigger" | "auto"))
}

/// One of a curve's numbers as a duty: through the calibration
/// for a curve in revolutions, nothing without one.
pub(crate) fn as_duty(value: f64, curve: Option<&CurveDef>, shape: &Shaping) -> Option<f64> {
    if !in_rpm(curve) {
        return Some(value);
    }
    duty_for_rpm(value, shape.profile.as_ref()?)
}

/// The other direction, for a duty drawn on an axis of revolutions.
pub(crate) fn as_drawn(duty: f64, curve: Option<&CurveDef>, shape: &Shaping) -> Option<f64> {
    if !in_rpm(curve) {
        return Some(duty);
    }
    rpm_for_duty(duty, shape.profile.as_ref()?)
}

/// The points a plot can draw for a curve (`outline`): a graph's points, a
/// linear curve's two ends, nothing for the other kinds.
pub(crate) fn outline(of: Option<&CurveDef>) -> Vec<Pair> {
    match of {
        Some(CurveDef::Graph { points, .. }) => pairs(points),
        Some(CurveDef::Linear {
            min_celsius,
            max_celsius,
            min_percent,
            max_percent,
            ..
        }) => vec![
            [f64::from(*min_celsius), f64::from(*min_percent)],
            [f64::from(*max_celsius), f64::from(*max_percent)],
        ],
        _ => Vec::new(),
    }
}

/// The line a curve is drawn as (`drawn`): a trigger's rising branch, a
/// fixed curve's one value across, the outline otherwise.
pub(crate) fn drawn(of: Option<&CurveDef>) -> Vec<Pair> {
    match of {
        Some(curve @ CurveDef::Trigger { .. }) => rising_branch(curve),
        Some(curve @ CurveDef::Flat { .. }) => flat_line(curve),
        _ => outline(of),
    }
}

/// The second line, for the one kind that has two.
pub(crate) fn falling_of(curve: Option<&CurveDef>) -> Vec<Pair> {
    curve.map_or_else(Vec::new, falling_branch)
}

/// How far the value axis reaches, and what its numbers are called:
/// a hundred in percent; in revolutions what the fan was
/// measured to reach, rounded up, never less than the curve asks for.
pub(crate) fn axis_of(
    curve: Option<&CurveDef>,
    shape: &Shaping,
    points: &[Pair],
    falling: &[Pair],
) -> (f64, &'static str) {
    if !in_rpm(curve) {
        return (100.0, SI_PERCENT);
    }
    let mut wanted = shape
        .profile
        .as_ref()
        .map_or(0.0, |profile| f64::from(profile.rpm_max));
    if let Some(CurveDef::Auto {
        min_percent,
        max_percent,
        ..
    }) = curve
    {
        wanted = wanted
            .max(f64::from(*min_percent))
            .max(f64::from(*max_percent));
    }
    for point in points.iter().chain(falling) {
        wanted = wanted.max(point[1]);
    }
    (
        RPM_ROUNDING.max((wanted / RPM_ROUNDING).ceil() * RPM_ROUNDING),
        SI_RPM,
    )
}

/// The shaping as the plot and the table have to read it:
/// its duties as the speeds they produce on an axis of revolutions.
pub(crate) fn drawn_shaping(curve: Option<&CurveDef>, shape: &Shaping) -> Shaping {
    if !in_rpm(curve) {
        return shape.clone();
    }
    Shaping {
        minimum: as_drawn(shape.minimum, curve, shape).unwrap_or(0.0),
        stop: shape.stop.and_then(|stop| as_drawn(stop, curve, shape)),
        start: shape.start.and_then(|start| as_drawn(start, curve, shape)),
        ..shape.clone()
    }
}

/// The effective line, where the plot cannot work it out for itself:
/// in revolutions each value out through the
/// calibration, the shaping and back.
pub(crate) fn effective_line_of(
    curve: Option<&CurveDef>,
    shape: &Shaping,
    points: &[Pair],
) -> Option<Vec<Pair>> {
    in_rpm(curve).then(|| {
        points
            .iter()
            .map(|point| [point[0], effective_rpm(point[1], shape).unwrap_or(point[1])])
            .collect()
    })
}

/// The second branch, shaped here when the first one was.
pub(crate) fn falling_line_of(
    curve: Option<&CurveDef>,
    shape: &Shaping,
    falling: &[Pair],
) -> Vec<Pair> {
    if in_rpm(curve) {
        falling
            .iter()
            .map(|point| [point[0], effective_rpm(point[1], shape).unwrap_or(point[1])])
            .collect()
    } else {
        falling.to_vec()
    }
}

/// One guide: a value and its caption.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Guide {
    pub(crate) value: f64,
    pub(crate) label: String,
}

/// The two duties an auto curve may never leave (F-016).
pub(crate) fn guides_of(
    curve: Option<&CurveDef>,
    unit: &str,
    words: &dyn crate::words::Words,
) -> Vec<Guide> {
    let Some(CurveDef::Auto {
        min_percent,
        max_percent,
        ..
    }) = curve
    else {
        return Vec::new();
    };
    let (low, high) = (f64::from(*min_percent), f64::from(*max_percent));
    vec![
        Guide {
            value: low,
            label: words.floor_label(low, unit),
        },
        Guide {
            value: high,
            label: words.ceiling_label(high, unit),
        },
    ]
}

/// The range around an auto curve's target in which it changes nothing.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Deadband {
    pub(crate) from: f64,
    pub(crate) to: f64,
    pub(crate) label: &'static str,
}

pub(crate) fn deadband_of(
    curve: Option<&CurveDef>,
    words: &dyn crate::words::Words,
) -> Option<Deadband> {
    let Some(CurveDef::Auto {
        target_celsius,
        deadband,
        ..
    }) = curve
    else {
        return None;
    };
    Some(Deadband {
        from: f64::from(*target_celsius - *deadband),
        to: f64::from(*target_celsius + *deadband),
        label: words.holds_still(),
    })
}

/// What was stored, for the before-and-after: only while both
/// are counted in one unit, none for a trigger, and none where what is
/// stored draws the same line as the draft - a dashed line under the solid
/// one, and "Vorher gespeichert" in the legend, would show a change where
/// there is none to see.
pub(crate) fn ghost_of(before: Option<&CurveDef>, curve: Option<&CurveDef>) -> Option<Vec<Pair>> {
    let before = before?;
    let unit = |curve: &CurveDef| curve.output();
    if unit(before) != curve.map_or(unit(before), unit) {
        return None;
    }
    let line = |of: &CurveDef| match of {
        CurveDef::Flat { .. } => flat_line(of),
        _ => outline(Some(of)),
    };
    let saved = line(before);
    if saved.is_empty() || curve.is_some_and(|curve| line(curve) == saved) {
        return None;
    }
    Some(saved)
}

#[cfg(test)]
mod tests {
    use hwcockpit_config::Calibration;

    use super::*;
    use crate::curves::shape::nothing;

    fn curve(json: serde_json::Value) -> CurveDef {
        serde_json::from_value(json).expect("a curve")
    }

    fn graph(output: Option<&str>) -> CurveDef {
        let mut json = serde_json::json!({
            "type": "graph", "id": "g", "name": "G", "profile": "p", "sensor": "s",
            "points": [[30, 400], [70, 1840]]
        });
        if let Some(output) = output {
            json["output"] = serde_json::json!(output);
        }
        curve(json)
    }

    fn measured() -> Shaping {
        Shaping {
            minimum: 20.0,
            profile: Some(Calibration {
                start: 20.0,
                stop: 10.0,
                rpm_min: 400,
                rpm_max: 1900,
                table: vec![(20.0, 400), (100.0, 1900)],
            }),
            ..nothing()
        }
    }

    /// Which unit, which surface, which line.
    #[test]
    fn the_unit_and_the_surface_follow_the_kind() {
        let rpm = graph(Some("rpm"));
        assert_eq!(unit_of(Some(&rpm)), SI_RPM);
        assert!((ceiling_for(Some(&rpm)) - MAX_RPM).abs() < f64::EPSILON);
        assert_eq!(unit_of(Some(&graph(None))), SI_PERCENT);
        for kind in ["graph", "linear", "flat", "trigger", "auto"] {
            assert!(drawable(Some(kind)));
        }
        assert!(!drawable(Some("sync")) && !drawable(Some("mix")));
        let linear = curve(serde_json::json!({
            "type": "linear", "id": "l", "name": "L", "profile": "p", "sensor": "s",
            "min_celsius": 40, "max_celsius": 80, "min_percent": 20, "max_percent": 100
        }));
        assert_eq!(drawn(Some(&linear)), vec![[40.0, 20.0], [80.0, 100.0]]);
    }

    /// The value axis reaches what the fan was measured for, rounded up,
    /// and never falls below what the curve asks for.
    #[test]
    fn an_axis_of_revolutions_is_rounded_up() {
        let rpm = graph(Some("rpm"));
        let points = drawn(Some(&rpm));
        assert_eq!(
            axis_of(Some(&rpm), &measured(), &points, &[]),
            (1900.0, SI_RPM)
        );
        assert_eq!(
            axis_of(Some(&rpm), &nothing(), &points, &[]),
            (1900.0, SI_RPM)
        );
        assert_eq!(
            axis_of(Some(&graph(None)), &measured(), &points, &[]),
            (100.0, SI_PERCENT)
        );
    }

    #[test]
    fn a_ghost_is_drawn_only_in_one_unit() {
        let percent = graph(None);
        let moved = curve(serde_json::json!({
            "type": "graph", "id": "g", "name": "G", "profile": "p", "sensor": "s",
            "points": [[30, 500], [70, 1840]]
        }));
        let rpm = graph(Some("rpm"));
        assert!(ghost_of(Some(&percent), Some(&moved)).is_some());
        assert!(ghost_of(Some(&percent), Some(&rpm)).is_none());
        assert!(ghost_of(None, Some(&percent)).is_none());
    }

    #[test]
    fn the_floor_is_drawn_as_the_speed_it_produces() {
        let rpm = graph(Some("rpm"));
        let shaped = drawn_shaping(Some(&rpm), &measured());
        assert!((shaped.minimum - 400.0).abs() < f64::EPSILON);
        assert!(effective_line_of(Some(&graph(None)), &measured(), &[]).is_none());
    }

    /// On fixtures of their own: the slope from
    /// 20 % at 30 °C over 50 % at 50 °C to 100 % at 70 °C, the auto curve
    /// that holds 55 °C between 20 and 90 %, the fan of `a_calibration`.
    mod cases {
        use serde_json::{Value, json};

        use super::*;
        use crate::curves::fixtures::a_calibration;
        use crate::words::Speech;
        use crate::words::locale::Locale;

        const SLOPE: [Pair; 3] = [[30.0, 20.0], [50.0, 50.0], [70.0, 100.0]];

        fn over(mut base: Value, parts: Value) -> Value {
            if let (Some(base), Value::Object(parts)) = (base.as_object_mut(), parts) {
                base.extend(parts);
            }
            base
        }

        /// The slope, with `parts` laid over it.
        fn a_graph(parts: Value) -> CurveDef {
            curve(over(
                json!({
                    "type": "graph", "id": "quiet", "name": "Leise", "profile": "p1",
                    "sensor": "lpc/nct6798d/temp/0", "points": [[30, 20], [50, 50], [70, 100]],
                    "hysteresis": { "celsius": 0, "ignore_at_limits": true }
                }),
                parts,
            ))
        }

        fn auto(parts: Value) -> CurveDef {
            curve(over(
                json!({
                    "type": "auto", "id": "hold", "name": "Halten", "profile": "p1",
                    "sensor": "lpc/nct6798d/temp/0", "target_celsius": 55, "deadband": 3,
                    "step_per_s": 2, "min_percent": 20, "max_percent": 90
                }),
                parts,
            ))
        }

        fn flat() -> CurveDef {
            curve(json!({
                "type": "flat", "id": "half", "name": "Halb", "profile": "p1", "percent": 45
            }))
        }

        fn trigger() -> CurveDef {
            curve(json!({
                "type": "trigger", "id": "t", "name": "T", "profile": "p1",
                "sensor": "lpc/nct6798d/temp/0", "idle_celsius": 45, "load_celsius": 65,
                "idle_percent": 25, "load_percent": 80, "hold_s": 20
            }))
        }

        fn rpm() -> CurveDef {
            a_graph(json!({ "output": "rpm" }))
        }

        /// A shape that changes nothing but what `parts` sets.
        fn measured_up_to(rpm_max: u32) -> Shaping {
            Shaping {
                profile: Some(a_calibration(json!({ "rpm_max": rpm_max }))),
                ..nothing()
            }
        }

        fn calibrated() -> Shaping {
            Shaping {
                profile: Some(a_calibration(json!({}))),
                ..nothing()
            }
        }

        // the line

        #[test]
        fn is_a_graph_s_own_points() {
            assert_eq!(outline(Some(&a_graph(json!({})))), SLOPE);
        }

        #[test]
        fn is_empty_for_the_kinds_that_have_no_shape_over_temperature() {
            let mix = curve(json!({
                "type": "mix", "id": "m", "name": "M", "profile": "p1",
                "operation": "max", "curves": []
            }));
            assert_eq!(outline(Some(&auto(json!({})))), Vec::<Pair>::new());
            assert_eq!(outline(Some(&mix)), Vec::<Pair>::new());
            assert_eq!(outline(None), Vec::<Pair>::new());
        }

        #[test]
        fn draws_a_fixed_curve_across_and_a_trigger_on_its_way_up() {
            let flat = flat();
            assert_eq!(drawn(Some(&flat)), [[20.0, 45.0], [95.0, 45.0]]);
            assert_ne!(drawn(Some(&flat)), outline(Some(&flat)));
            assert_ne!(drawn(Some(&trigger())), Vec::<Pair>::new());
            assert_eq!(outline(Some(&trigger())), Vec::<Pair>::new());
        }

        // the value axis

        #[test]
        fn reaches_what_the_fan_was_measured_for_rounded_up_to_the_next_hundred() {
            // An axis ending at 1847 would put a grid line at every number
            // nobody counts in.
            assert_eq!(
                axis_of(Some(&rpm()), &measured_up_to(1847), &[], &[]),
                (1900.0, SI_RPM)
            );
        }

        #[test]
        fn makes_room_for_the_falling_branch_as_well() {
            assert_eq!(
                axis_of(Some(&rpm()), &measured_up_to(1000), &[], &[[40.0, 1750.0]]).0,
                1800.0
            );
        }

        #[test]
        fn makes_room_for_an_auto_curve_s_two_ends_which_are_guides_and_not_points() {
            // An auto curve draws no line, so its ends reach the surface as
            // guides - and a guide above the top of the axis is a limit
            // nobody can see.
            let auto = auto(json!({ "output": "rpm", "max_percent": 1650 }));
            assert_eq!(
                axis_of(Some(&auto), &measured_up_to(800), &[], &[]).0,
                1700.0
            );
        }

        #[test]
        fn is_a_hundred_wide_at_the_least_for_a_fan_nothing_is_known_about() {
            assert_eq!(axis_of(Some(&rpm()), &nothing(), &[], &[]).0, 100.0);
        }

        // a duty and a speed, in both directions

        #[test]
        fn hands_a_percentage_straight_back_while_the_curve_is_in_percent() {
            let graph = a_graph(json!({}));
            assert_eq!(as_duty(40.0, Some(&graph), &calibrated()), Some(40.0));
            assert_eq!(as_drawn(40.0, Some(&graph), &calibrated()), Some(40.0));
        }

        #[test]
        fn goes_through_the_calibration_while_the_curve_is_in_revolutions() {
            // 1000 rpm is the middle row of the fixture's table, at 60 percent.
            assert_eq!(as_duty(1000.0, Some(&rpm()), &calibrated()), Some(60.0));
            assert_eq!(as_drawn(60.0, Some(&rpm()), &calibrated()), Some(1000.0));
        }

        #[test]
        fn has_no_answer_at_all_where_nothing_was_measured() {
            // Rather than a number that looks like one.
            assert_eq!(as_duty(1000.0, Some(&rpm()), &nothing()), None);
            assert_eq!(as_drawn(60.0, Some(&rpm()), &nothing()), None);
        }

        // the shaping as a surface of revolutions has to read it

        #[test]
        fn is_handed_over_untouched_while_the_numbers_are_duties() {
            let shape = Shaping {
                minimum: 30.0,
                stop: Some(15.0),
                ..nothing()
            };
            assert_eq!(drawn_shaping(Some(&a_graph(json!({}))), &shape), shape);
        }

        #[test]
        fn turns_the_floor_and_the_stop_threshold_into_the_speeds_they_produce() {
            let shape = Shaping {
                minimum: 60.0,
                stop: Some(20.0),
                ..calibrated()
            };
            let drawn = drawn_shaping(Some(&rpm()), &shape);
            assert_eq!(drawn.minimum, 1000.0);
            assert_eq!(drawn.stop, Some(500.0));
        }

        #[test]
        fn leaves_the_band_out_where_nothing_was_measured_rather_than_drawing_an_invented_speed() {
            let shape = Shaping {
                minimum: 60.0,
                stop: Some(20.0),
                ..nothing()
            };
            let drawn = drawn_shaping(Some(&rpm()), &shape);
            assert_eq!(drawn.minimum, 0.0);
            assert_eq!(drawn.stop, None);
        }

        #[test]
        fn keeps_a_stop_threshold_that_was_never_set_absent() {
            let shape = Shaping {
                minimum: 60.0,
                stop: None,
                ..calibrated()
            };
            assert_eq!(drawn_shaping(Some(&rpm()), &shape).stop, None);
        }

        // the effective line

        #[test]
        fn puts_every_value_out_through_the_calibration_and_back() {
            let shape = Shaping {
                minimum: 60.0,
                ..calibrated()
            };
            // The floor of 60 percent is 1000 rpm, so the cold end is lifted
            // to it and the warm one is already above.
            assert_eq!(
                effective_line_of(Some(&rpm()), &shape, &[[30.0, 500.0], [70.0, 1500.0]]),
                Some(vec![[30.0, 1000.0], [70.0, 1500.0]])
            );
        }

        #[test]
        fn draws_the_curve_as_it_was_set_where_that_cannot_be_worked_out() {
            // Which says the one true thing left: this is what was asked
            // for, and what becomes of it is not known here.
            let points = [[30.0, 600.0]];
            assert_eq!(
                effective_line_of(Some(&rpm()), &nothing(), &points),
                Some(points.to_vec())
            );
        }

        #[test]
        fn shapes_the_second_branch_only_when_the_first_one_was() {
            let shape = Shaping {
                minimum: 60.0,
                ..calibrated()
            };
            let falling = [[40.0, 500.0]];
            assert_eq!(
                falling_line_of(Some(&a_graph(json!({}))), &shape, &falling),
                falling
            );
            assert_eq!(
                falling_line_of(Some(&rpm()), &shape, &falling),
                [[40.0, 1000.0]]
            );
        }

        // the guides and the band of an auto curve

        fn speech() -> Speech {
            Speech::new(Locale::restore(None, None, "de-DE"))
        }

        #[test]
        fn names_the_two_duties_it_may_never_leave_in_the_curve_s_own_unit() {
            let speech = speech();
            let auto = auto(json!({}));
            let guides = guides_of(Some(&auto), SI_PERCENT, &*speech);
            assert_eq!(
                guides.iter().map(|guide| guide.value).collect::<Vec<_>>(),
                [20.0, 90.0]
            );
            assert!(guides[0].label.contains("20"), "{}", guides[0].label);
            let in_rpm = guides_of(Some(&auto), SI_RPM, &*speech);
            assert!(in_rpm[1].label.contains("rpm"), "{}", in_rpm[1].label);
        }

        #[test]
        fn is_the_range_around_the_target_the_curve_holds_still_in() {
            let band = deadband_of(Some(&auto(json!({}))), &*speech()).expect("a band");
            assert_eq!((band.from, band.to), (52.0, 58.0));
        }

        #[test]
        fn is_nothing_for_every_other_kind() {
            let speech = speech();
            let graph = a_graph(json!({}));
            assert_eq!(guides_of(Some(&graph), SI_PERCENT, &*speech), []);
            assert_eq!(deadband_of(Some(&graph), &*speech), None);
            assert_eq!(guides_of(None, SI_PERCENT, &*speech), []);
            assert_eq!(deadband_of(None, &*speech), None);
        }

        // the ghost of what was stored

        #[test]
        fn draws_a_stored_fixed_curve_across_as_the_plot_does() {
            let flat = flat();
            let higher = curve(json!({
                "type": "flat", "id": "half", "name": "Halb", "profile": "p1", "percent": 60
            }));
            assert_eq!(
                ghost_of(Some(&flat), Some(&higher)),
                Some(vec![[20.0, 45.0], [95.0, 45.0]])
            );
        }

        /// "keeps none where the stored curve draws the line the draft
        /// draws": nothing changed, or only what the line does not show -
        /// the name, the hysteresis.
        #[test]
        fn keeps_none_where_the_stored_curve_draws_the_draft_s_line() {
            let graph = a_graph(json!({}));
            assert_eq!(ghost_of(Some(&graph), Some(&graph)), None);
            let renamed = a_graph(json!({
                "name": "Ruhig",
                "hysteresis": { "celsius": 3, "ignore_at_limits": false }
            }));
            assert_eq!(ghost_of(Some(&graph), Some(&renamed)), None);
            let flat = flat();
            assert_eq!(ghost_of(Some(&flat), Some(&flat)), None);
            let moved = a_graph(json!({ "points": [[30, 25], [50, 50], [70, 100]] }));
            assert_eq!(ghost_of(Some(&graph), Some(&moved)), Some(SLOPE.to_vec()));
        }

        #[test]
        fn keeps_none_for_a_trigger_whose_two_branches_are_enough_to_read_at_once() {
            let trigger = trigger();
            assert_eq!(ghost_of(Some(&trigger), Some(&trigger)), None);
        }

        #[test]
        fn compares_against_itself_where_there_is_no_draft_yet() {
            // Nothing chosen means the stored curve is held against its own
            // unit, which always matches.
            assert_eq!(
                ghost_of(Some(&a_graph(json!({}))), None),
                Some(SLOPE.to_vec())
            );
        }
    }
}
