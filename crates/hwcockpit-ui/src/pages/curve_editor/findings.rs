// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The sentences the editor can say about a curve that the service
//! cannot.
//!
//! They reckon in the shaping of the output that follows the curve, which
//! the service does not send: a duty under the output's floor, and a fan
//! standing still in the heat - the latter only on the temperatures the
//! service leaves to an emergency rule (ADR-0109): the processor's own, and
//! the one a graphics card's or a drive's own rule watches (ADR-0253;
//! decided on 2026-11-21).

use hwcockpit_config::{CurveDef, is_custom};
use hwcockpit_ipc::DeviceRuleInfo;

use super::plotting::as_duty;
use crate::curves::Pair;
use crate::curves::math::output_at;
use crate::curves::shape::{Shaping, effective};
use crate::words::Words;

/// Where the warning about a stopped fan starts looking, how far, and in
/// what steps (`HOT_CELSIUS`, `HOTTEST_CELSIUS`, `HOT_STEP`).
const HOT_CELSIUS: u32 = 75;
const HOTTEST_CELSIUS: u32 = 100;
const HOT_STEP: usize = 5;

/// Where the processor's temperatures begin (`PROCESSOR`).
const PROCESSOR: &str = "cpu/";

/// Whether the service judges this curve in the heat (ADR-0109): it follows a
/// temperature of its own that no emergency rule watches - not the
/// processor's, and not the one a device's own rule watches (`devices`,
/// `emergency_devices` of `system.info`, which the service describes from
/// the same rules it hands its check: `describe_devices` and
/// `watched_by_devices` in `crates/hwcockpitd/src/emergency.rs`).
pub(crate) fn heat_is_the_services(curve: &CurveDef, devices: &[DeviceRuleInfo]) -> bool {
    let Some(sensor) = curve.sensor() else {
        return false;
    };
    if sensor.starts_with(PROCESSOR) || devices.iter().any(|rule| rule.source == sensor) {
        return false;
    }
    is_custom(sensor) || sensor.split('/').any(|part| part == "temp")
}

/// The duties of a curve that are settled whatever it has been doing, as
/// duties.
pub(crate) fn settled_duties(curve: &CurveDef, shape: &Shaping, points: &[Pair]) -> Vec<f64> {
    let values: Vec<f64> = match curve {
        CurveDef::Trigger {
            idle_percent,
            load_percent,
            ..
        } => vec![f64::from(*idle_percent), f64::from(*load_percent)],
        CurveDef::Auto {
            min_percent,
            max_percent,
            ..
        } => vec![f64::from(*min_percent), f64::from(*max_percent)],
        _ => points.iter().map(|point| point[1]).collect(),
    };
    values
        .into_iter()
        .filter_map(|value| as_duty(value, Some(curve), shape))
        .collect()
}

/// What is worth warning about, over the graph and nowhere else; `devices`
/// are the devices' own rules (`heat_is_the_services`).
pub(crate) fn own_findings(
    curve: Option<&CurveDef>,
    shape: &Shaping,
    points: &[Pair],
    standstill_said: bool,
    devices: &[DeviceRuleInfo],
    words: &dyn Words,
) -> Vec<String> {
    let mut said = Vec::new();
    let Some(curve) = curve else {
        return said;
    };
    let settled = settled_duties(curve, shape, points);
    if shape.minimum > 1.0
        && settled
            .iter()
            .any(|percent| *percent >= 1.0 && *percent <= shape.minimum - 1.0)
    {
        said.push(words.warns_below_minimum(shape.minimum));
    }
    if heat_is_the_services(curve, devices) {
        return said;
    }
    match curve {
        CurveDef::Trigger {
            load_celsius,
            load_percent,
            ..
        } => {
            let load = as_duty(f64::from(*load_percent), Some(curve), shape);
            if !standstill_said && load.is_some_and(|load| effective(load, shape) == 0.0) {
                said.push(words.warns_stops_hot(f64::from(*load_celsius)));
            }
        }
        CurveDef::Auto { max_percent, .. } => {
            let ceiling = as_duty(f64::from(*max_percent), Some(curve), shape);
            if ceiling.is_some_and(|ceiling| effective(ceiling, shape) == 0.0) {
                said.push(words.never_runs().to_owned());
            }
        }
        _ if !standstill_said => {
            for celsius in (HOT_CELSIUS..=HOTTEST_CELSIUS).step_by(HOT_STEP) {
                let Some(value) = output_at(curve, f64::from(celsius)) else {
                    continue;
                };
                if as_duty(value, Some(curve), shape)
                    .is_some_and(|duty| effective(duty, shape) == 0.0)
                {
                    said.push(words.warns_stops_hot(f64::from(HOT_CELSIUS)));
                    break;
                }
            }
        }
        _ => {}
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curves::shape::nothing;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn graph(sensor: &str, points: &[[f64; 2]]) -> CurveDef {
        serde_json::from_value(serde_json::json!({
            "type": "graph", "id": "g", "name": "G", "profile": "p", "sensor": sensor,
            "points": points
        }))
        .expect("a graph")
    }

    fn speech() -> Speech {
        Speech::new(Locale::restore(None, None, "de-DE"))
    }

    /// A settled duty under the floor is said, a curve
    /// asking for nothing is not.
    #[test]
    fn a_duty_under_the_floor_is_said() {
        let speech = speech();
        let shape = Shaping {
            minimum: 30.0,
            ..nothing()
        };
        let points = [[30.0, 20.0], [80.0, 100.0]];
        let curve = graph("cpu/0/temp/package", &points);
        let said = own_findings(Some(&curve), &shape, &points, false, &[], &*speech);
        assert_eq!(said.len(), 1);
        assert!(said[0].contains("29 %"), "{}", said[0]);
        let resting = [[30.0, 0.0], [80.0, 100.0]];
        let nought = graph("cpu/0/temp/package", &resting);
        assert_eq!(
            own_findings(Some(&nought), &shape, &resting, false, &[], &*speech).len(),
            0
        );
    }

    /// A graph on the processor that falls to nothing at the top is said; on
    /// a temperature no emergency rule watches it is the service's
    /// (ADR-0109).
    #[test]
    fn a_fan_stopping_hot_is_said_on_the_processor_and_not_on_the_board() {
        let speech = speech();
        let points = [[30.0, 80.0], [70.0, 0.0]];
        let processor = graph("cpu/0/temp/package", &points);
        let said = own_findings(Some(&processor), &nothing(), &points, false, &[], &*speech);
        assert_eq!(said.len(), 1);
        assert_eq!(
            own_findings(Some(&processor), &nothing(), &points, true, &[], &*speech).len(),
            0
        );
        let board = graph("lpc/nct6779d/temp/1", &points);
        assert!(heat_is_the_services(&board, &[]));
        assert_eq!(
            own_findings(Some(&board), &nothing(), &points, false, &[], &*speech).len(),
            0
        );
        assert_eq!(
            own_findings(None, &nothing(), &[], false, &[], &*speech).len(),
            0
        );
    }

    /// A rule of a device's own, as `system.info` describes it, watching
    /// `source`.
    fn a_rule_on(source: &str) -> DeviceRuleInfo {
        serde_json::from_value(serde_json::json!({
            "source": source, "device": "graphics", "name": "Karte",
            "enter_celsius": 83, "exit_celsius": 73, "hold_s": 10, "basis": "throttle"
        }))
        .expect("a rule")
    }

    /// Decided on 2026-11-21: on the temperature a graphics card's or a
    /// drive's own rule watches, the service leaves the heat to that rule as
    /// it leaves the processor's, so the editor says a fan stopping hot
    /// there itself - and on another temperature of the same card it does
    /// not.
    #[test]
    fn a_fan_stopping_hot_is_said_on_a_sensor_a_device_s_rule_watches() {
        let speech = speech();
        let points = [[30.0, 80.0], [70.0, 0.0]];
        let rules = [
            a_rule_on("gpu/nvidia/0/temp/core"),
            a_rule_on("storage/0/temp/composite"),
        ];
        for sensor in ["gpu/nvidia/0/temp/core", "storage/0/temp/composite"] {
            let curve = graph(sensor, &points);
            assert!(!heat_is_the_services(&curve, &rules), "{sensor}");
            let said = own_findings(Some(&curve), &nothing(), &points, false, &rules, &*speech);
            assert_eq!(said, [speech.warns_stops_hot(75.0)], "{sensor}");
            assert!(heat_is_the_services(&curve, &[]), "{sensor} without a rule");
        }
        let hot_spot = graph("gpu/nvidia/0/temp/hotspot", &points);
        assert!(heat_is_the_services(&hot_spot, &rules));
        assert_eq!(
            own_findings(
                Some(&hot_spot),
                &nothing(),
                &points,
                false,
                &rules,
                &*speech
            )
            .len(),
            0
        );
    }

    /// The cases the two tests above do not hold, on curves of their own.
    mod cases {
        use serde_json::{Value, json};

        use super::*;
        use crate::curves::fixtures::a_calibration;

        /// A shape that changes nothing, with `parts` laid over it.
        fn no_shaping(minimum: f64, stop: Option<f64>) -> Shaping {
            Shaping {
                minimum,
                stop,
                ..nothing()
            }
        }

        /// A floor of 30 and a stop under 20.
        fn stops() -> Shaping {
            no_shaping(30.0, Some(20.0))
        }

        fn curve(value: Value) -> CurveDef {
            serde_json::from_value(value).expect("a curve")
        }

        /// A graph, on the board's first temperature unless `parts` says.
        fn a_graph(points: &[[f64; 2]], parts: Value) -> CurveDef {
            let mut base = json!({
                "type": "graph", "id": "quiet", "name": "Leise", "profile": "p1",
                "sensor": "lpc/nct6798d/temp/0", "points": points,
                "hysteresis": { "celsius": 0, "ignore_at_limits": true }
            });
            if let (Some(base), Value::Object(parts)) = (base.as_object_mut(), parts) {
                base.extend(parts);
            }
            curve(base)
        }

        /// A trigger curve, with `parts` laid over it.
        fn trigger(parts: Value) -> CurveDef {
            let mut base = json!({
                "type": "trigger", "id": "t", "name": "T", "profile": "p1",
                "sensor": "lpc/nct6798d/temp/0", "idle_celsius": 45, "load_celsius": 65,
                "idle_percent": 25, "load_percent": 80, "hold_s": 20
            });
            if let (Some(base), Value::Object(parts)) = (base.as_object_mut(), parts) {
                base.extend(parts);
            }
            curve(base)
        }

        /// An auto curve, with `parts` laid over it.
        fn auto(parts: Value) -> CurveDef {
            let mut base = json!({
                "type": "auto", "id": "hold", "name": "Halten", "profile": "p1",
                "sensor": "lpc/nct6798d/temp/0", "target_celsius": 55, "deadband": 3,
                "step_per_s": 2, "min_percent": 20, "max_percent": 90
            });
            if let (Some(base), Value::Object(parts)) = (base.as_object_mut(), parts) {
                base.extend(parts);
            }
            curve(base)
        }

        fn package() -> Value {
            json!({ "sensor": "cpu/0/temp/package" })
        }

        fn found(curve: &CurveDef, shape: &Shaping, points: &[Pair], said: bool) -> Vec<String> {
            own_findings(Some(curve), shape, points, said, &[], &*speech())
        }

        #[test]
        fn is_every_point_of_a_graph() {
            let points = [[30.0, 20.0], [70.0, 60.0]];
            assert_eq!(
                settled_duties(&a_graph(&points, json!({})), &nothing(), &points),
                [20.0, 60.0]
            );
        }

        #[test]
        fn is_a_trigger_s_two_duties_and_not_the_band_between_them() {
            assert_eq!(
                settled_duties(&trigger(json!({})), &nothing(), &[]),
                [25.0, 80.0]
            );
        }

        #[test]
        fn is_an_auto_curve_s_two_ends_which_it_may_never_leave() {
            assert_eq!(
                settled_duties(&auto(json!({})), &nothing(), &[]),
                [20.0, 90.0]
            );
        }

        #[test]
        fn drops_a_speed_that_cannot_be_turned_back_into_a_duty() {
            let points = [[30.0, 600.0]];
            let speeds = a_graph(&points, json!({ "output": "rpm" }));
            assert_eq!(
                settled_duties(&speeds, &nothing(), &points),
                Vec::<f64>::new()
            );
            let measured = Shaping {
                profile: Some(a_calibration(json!({}))),
                ..nothing()
            };
            assert_eq!(settled_duties(&speeds, &measured, &points).len(), 1);
        }

        #[test]
        fn is_not_said_where_the_output_has_no_floor_worth_naming() {
            let points = [[30.0, 10.0]];
            let graph = a_graph(&points, json!({}));
            assert_eq!(
                found(&graph, &no_shaping(1.0, None), &points, false),
                Vec::<String>::new()
            );
            assert_eq!(
                found(&graph, &nothing(), &points, false),
                Vec::<String>::new()
            );
        }

        #[test]
        fn is_not_said_for_a_duty_that_exactly_reaches_the_floor() {
            let points = [[30.0, 40.0]];
            assert_eq!(
                found(
                    &a_graph(&points, json!({})),
                    &no_shaping(40.0, None),
                    &points,
                    false
                ),
                Vec::<String>::new()
            );
        }

        /// "is said for a graph that falls to nothing at the top", the half
        /// the test above leaves: the sentence names `HOT_CELSIUS`.
        #[test]
        fn is_said_for_a_graph_that_falls_to_nothing_at_the_top() {
            let points = [[30.0, 60.0], [70.0, 60.0], [80.0, 0.0]];
            let said = found(&a_graph(&points, package()), &stops(), &points, false);
            assert_eq!(said.len(), 1);
            assert!(said[0].contains(&HOT_CELSIUS.to_string()), "{}", said[0]);
        }

        #[test]
        fn is_not_said_for_a_curve_that_keeps_its_fan_turning_when_hot() {
            let points = [[30.0, 40.0], [100.0, 90.0]];
            assert_eq!(
                found(&a_graph(&points, package()), &stops(), &points, false),
                Vec::<String>::new()
            );
        }

        #[test]
        fn names_the_load_temperature_for_a_trigger_which_has_no_line_to_walk() {
            let curve = trigger(json!({
                "sensor": "cpu/0/temp/package", "idle_percent": 40, "load_percent": 0
            }));
            let said = found(&curve, &stops(), &[], false);
            assert_eq!(said.len(), 1);
            assert!(said[0].contains("65"), "{}", said[0]);
        }

        #[test]
        fn says_an_auto_curve_never_runs_at_all_with_no_temperature_named() {
            let curve = auto(json!({
                "sensor": "cpu/0/temp/package", "min_percent": 0, "max_percent": 0
            }));
            let said = found(&curve, &stops(), &[], false);
            assert_eq!(said.len(), 1);
            assert!(!said[0].contains(&HOT_CELSIUS.to_string()));
            assert_eq!(said[0], speech().never_runs());
        }

        #[test]
        fn says_nothing_about_an_auto_curve_whose_ceiling_turns_the_fan() {
            let curve = auto(json!({ "sensor": "cpu/0/temp/package", "min_percent": 40 }));
            assert_eq!(found(&curve, &stops(), &[], false), Vec::<String>::new());
        }

        #[test]
        fn is_left_to_the_service_for_a_graph_a_trigger_and_an_auto_curve() {
            let points = [[30.0, 60.0], [70.0, 60.0], [80.0, 0.0]];
            assert_eq!(
                found(&a_graph(&points, json!({})), &stops(), &points, false),
                Vec::<String>::new()
            );
            let curve = trigger(json!({ "idle_percent": 40, "load_percent": 0 }));
            assert_eq!(found(&curve, &stops(), &[], false), Vec::<String>::new());
            let curve = auto(json!({ "min_percent": 0, "max_percent": 0 }));
            assert_eq!(found(&curve, &stops(), &[], false), Vec::<String>::new());
        }

        #[test]
        fn still_says_a_duty_under_the_output_s_floor_which_the_service_does_not() {
            let points = [[30.0, 10.0], [70.0, 30.0]];
            let said = found(
                &a_graph(&points, json!({})),
                &no_shaping(40.0, None),
                &points,
                false,
            );
            assert_eq!(said.len(), 1);
            assert!(said[0].contains("40"), "{}", said[0]);
        }

        /// "is every curve on a temperature outside the processor", the three
        /// sensors the test above leaves - where no device's own rule
        /// watches them.
        #[test]
        fn is_every_curve_on_a_temperature_outside_the_processor() {
            for sensor in [
                "lpc/nct6798d/temp/0",
                "storage/0/temp/composite",
                "gpu/nvidia/0/temp/core",
                "custom/case-avg",
            ] {
                assert!(
                    heat_is_the_services(&a_graph(&[], json!({ "sensor": sensor })), &[]),
                    "{sensor}"
                );
            }
        }

        #[test]
        fn is_none_on_the_processor_which_the_emergency_rule_watches() {
            assert!(!heat_is_the_services(&a_graph(&[], package()), &[]));
            assert!(!heat_is_the_services(
                &a_graph(&[], json!({ "sensor": "cpu/0/temp/core-3" })),
                &[]
            ));
        }

        #[test]
        fn is_none_without_a_temperature_of_its_own() {
            assert!(!heat_is_the_services(
                &a_graph(&[], json!({ "sensor": "gpu/intel/0/load/3d" })),
                &[]
            ));
            let flat = curve(json!({
                "type": "flat", "id": "f", "name": "F", "profile": "p1", "percent": 0
            }));
            assert!(!heat_is_the_services(&flat, &[]));
        }

        #[test]
        fn is_nothing_for_the_kinds_that_have_no_shape_over_temperature() {
            let mix = curve(json!({
                "type": "mix", "id": "m", "name": "M", "profile": "p1",
                "operation": "max", "curves": []
            }));
            assert_eq!(
                found(&mix, &no_shaping(30.0, Some(20.0)), &[], false),
                Vec::<String>::new()
            );
        }
    }
}
