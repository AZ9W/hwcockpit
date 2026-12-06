// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reading a curve as another kind, and which output a sync curve starts out
//! following.
//!
//! The identifier, the name and the profile stay, so every assignment and
//! every mix pointing at the curve goes on pointing at it; what the new kind
//! can use is carried over, and the unit travels with the numbers.

use hwcockpit_config::{CurveDef, Hysteresis, MixOperation, Output, SyncOffset};
use hwcockpit_ipc::ControlInfo;

use super::plotting::{FROM, TO, outline};
use crate::curves::math::flat_line;
use crate::curves::{Pair, stored};

/// What a kind change needs that the curve itself cannot supply
/// (`Starting`): the sensor a curve starts on where the one it came from
/// had none, and the output a sync curve starts out following.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Starting {
    pub(crate) sensor: String,
    pub(crate) control: String,
}

/// The output a sync curve starts out following: the
/// first this machine offers that the curve does not drive.
pub(crate) fn first_other_control(controls: &[ControlInfo], driven: &[String]) -> String {
    controls
        .iter()
        .find(|each| !driven.contains(&each.id))
        .or_else(|| controls.first())
        .map_or_else(String::new, |control| control.id.clone())
}

#[expect(clippy::cast_possible_truncation, reason = "a stored f32")]
fn single(value: f64) -> f32 {
    value as f32
}

/// The same curve, read as another kind (`retyped`); nothing where the kind
/// is the one it already has.
pub(crate) fn retyped(from: &CurveDef, into: &str, starting: &Starting) -> Option<CurveDef> {
    if crate::curves::math::kind_of(from) == into {
        return None;
    }
    let (id, name, profile) = (
        from.id().to_owned(),
        from.name().to_owned(),
        from.profile().to_owned(),
    );
    let shaped: Vec<Pair> = match from {
        CurveDef::Flat { .. } => flat_line(from),
        _ => outline(Some(from)),
    };
    let first = shaped.first().copied().unwrap_or(FROM);
    let last = shaped.last().copied().unwrap_or(TO);
    let sensor = from
        .sensor()
        .map_or_else(|| starting.sensor.clone(), str::to_owned);
    let hysteresis = match from {
        CurveDef::Graph { hysteresis, .. } | CurveDef::Linear { hysteresis, .. } => *hysteresis,
        _ => Hysteresis::default(),
    };
    let output = from.output();
    Some(match into {
        "graph" => CurveDef::Graph {
            id,
            name,
            profile,
            sensor,
            points: if shaped.len() >= 2 {
                shaped.into_iter().map(stored).collect()
            } else {
                vec![stored(first), stored(last)]
            },
            hysteresis,
            output,
        },
        "linear" => CurveDef::Linear {
            id,
            name,
            profile,
            sensor,
            min_celsius: single(first[0]),
            min_percent: single(first[1]),
            max_celsius: single(last[0]),
            max_percent: single(last[1]),
            hysteresis,
            output,
        },
        "trigger" => CurveDef::Trigger {
            id,
            name,
            profile,
            sensor,
            idle_celsius: 45.0,
            load_celsius: 65.0,
            idle_percent: 25.0,
            load_percent: 80.0,
            hold_s: 20.0,
            output: Output::Percent,
        },
        "auto" => CurveDef::Auto {
            id,
            name,
            profile,
            sensor,
            target_celsius: 40.0,
            deadband: 2.0,
            step_per_s: 2.0,
            min_percent: 20.0,
            max_percent: 100.0,
            output: Output::Percent,
        },
        "sync" => CurveDef::Sync {
            id,
            name,
            profile,
            control: starting.control.clone(),
            offset: SyncOffset::Absolute { percent: 0.0 },
        },
        "flat" => CurveDef::Flat {
            id,
            name,
            profile,
            percent: single(last[1]),
            output,
        },
        _ => CurveDef::Mix {
            id,
            name,
            profile,
            operation: MixOperation::Max,
            curves: Vec::new(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn starting() -> Starting {
        Starting {
            sensor: "cpu/0/temp/package".to_owned(),
            control: "fan/2".to_owned(),
        }
    }

    fn graph() -> CurveDef {
        serde_json::from_value(serde_json::json!({
            "type": "graph", "id": "g", "name": "G", "profile": "p", "sensor": "s",
            "points": [[30, 20], [50, 40], [70, 90]], "output": "rpm"
        }))
        .expect("a graph")
    }

    /// What stays, the shape that carries, the unit that
    /// travels and what is asked for again.
    #[test]
    fn a_curve_read_as_another_kind_keeps_what_it_can() {
        let from = graph();
        assert_eq!(retyped(&from, "graph", &starting()), None);
        let Some(CurveDef::Linear {
            id,
            min_celsius,
            max_percent,
            sensor,
            output,
            ..
        }) = retyped(&from, "linear", &starting())
        else {
            panic!("a linear curve");
        };
        assert_eq!(id, "g");
        assert!((min_celsius - 30.0).abs() < f32::EPSILON);
        assert!((max_percent - 90.0).abs() < f32::EPSILON);
        assert_eq!(sensor, "s");
        assert_eq!(output, Output::Rpm);
        let Some(CurveDef::Trigger { output, .. }) = retyped(&from, "trigger", &starting()) else {
            panic!("a trigger");
        };
        assert_eq!(output, Output::Percent);
        let Some(CurveDef::Sync { control, .. }) = retyped(&from, "sync", &starting()) else {
            panic!("a sync curve");
        };
        assert_eq!(control, "fan/2");
    }

    #[test]
    fn a_sync_curve_starts_on_an_output_it_does_not_drive() {
        let controls: Vec<ControlInfo> = serde_json::from_value(serde_json::json!([
            { "id": "fan/1", "name": "A", "min_duty": 0, "supports_zero": true,
              "stopping_needs_release": false, "writable": true },
            { "id": "fan/2", "name": "B", "min_duty": 0, "supports_zero": true,
              "stopping_needs_release": false, "writable": true }
        ]))
        .expect("controls");
        assert_eq!(
            first_other_control(&controls, &["fan/1".to_owned()]),
            "fan/2"
        );
        assert_eq!(
            first_other_control(&controls, &["fan/1".to_owned(), "fan/2".to_owned()]),
            "fan/1"
        );
        assert_eq!(first_other_control(&[], &[]), "");
    }

    /// On fixtures of their own: a graph over
    /// three points in percent with 3 K of hysteresis kept past its ends,
    /// and what a kind change is handed to start on.
    mod cases {
        use serde_json::{Value, json};

        use super::*;
        use crate::curves::fixtures::a_control;
        use crate::curves::math::pairs;

        fn starting() -> Starting {
            Starting {
                sensor: "lpc/nct6798d/temp/0".to_owned(),
                control: "lpc/pwm/1".to_owned(),
            }
        }

        fn curve(json: Value) -> CurveDef {
            serde_json::from_value(json).expect("a curve")
        }

        /// A graph over three points, in percent, with `parts`
        /// laid over it.
        fn a_graph(parts: Value) -> CurveDef {
            let mut graph = json!({
                "type": "graph", "id": "quiet", "name": "Leise", "profile": "p1",
                "sensor": "lpc/nct6798d/temp/1", "points": [[30, 20], [50, 50], [70, 100]],
                "hysteresis": { "celsius": 3, "ignore_at_limits": false }
            });
            if let (Some(base), Value::Object(parts)) = (graph.as_object_mut(), parts) {
                base.extend(parts);
            }
            curve(graph)
        }

        fn flat() -> CurveDef {
            curve(json!({
                "type": "flat", "id": "half", "name": "Halb", "profile": "p1", "percent": 45
            }))
        }

        fn speeds() -> CurveDef {
            a_graph(json!({ "output": "rpm", "points": [[30, 600], [70, 1200]] }))
        }

        fn points_of(curve: Option<CurveDef>) -> Vec<Pair> {
            match curve {
                Some(CurveDef::Graph { points, .. }) => pairs(&points),
                other => panic!("a graph, not {other:?}"),
            }
        }

        // the shape, where there is one to carry

        #[test]
        fn makes_a_graph_out_of_a_linear_curve_s_two_ends() {
            let linear = curve(json!({
                "type": "linear", "id": "ramp", "name": "Rampe", "profile": "p1",
                "sensor": "lpc/nct6798d/temp/0", "min_celsius": 35, "min_percent": 25,
                "max_celsius": 75, "max_percent": 90,
                "hysteresis": { "celsius": 0, "ignore_at_limits": true }
            }));
            assert_eq!(
                points_of(retyped(&linear, "graph", &starting())),
                [[35.0, 25.0], [75.0, 90.0]]
            );
        }

        #[test]
        fn takes_a_fixed_curve_s_one_value_as_a_flat_line_not_an_invented_ramp() {
            // 20 and 95 are the ends `flat_line` draws a fixed curve between -
            // the ones the plot opens its axis on. The value is what carries.
            assert_eq!(
                points_of(retyped(&flat(), "graph", &starting())),
                [[20.0, 45.0], [95.0, 45.0]]
            );
        }

        #[test]
        fn takes_the_last_point_s_value_into_a_fixed_curve() {
            let Some(CurveDef::Flat { percent, .. }) =
                retyped(&a_graph(json!({})), "flat", &starting())
            else {
                panic!("a fixed curve");
            };
            assert_eq!(percent, 100.0);
        }

        #[test]
        fn writes_something_valid_where_the_old_kind_held_no_shape_at_all() {
            // A mix curve has no temperatures to become a graph from. A curve
            // the service would reject is worse than a curve that needs
            // editing.
            let mix = curve(json!({
                "type": "mix", "id": "both", "name": "Beide", "profile": "p1",
                "operation": "max", "curves": ["quiet", "loud"]
            }));
            assert_eq!(
                points_of(retyped(&mix, "graph", &starting())),
                [[30.0, 30.0], [70.0, 100.0]]
            );
        }

        // the unit travels with the numbers

        #[test]
        fn leaves_it_off_where_the_numbers_are_percentages() {
            let linear = serde_json::to_value(retyped(&a_graph(json!({})), "linear", &starting()))
                .expect("a document");
            assert_eq!(linear["type"], "linear");
            assert_eq!(linear.get("output"), None);
        }

        #[test]
        fn writes_no_unit_on_a_sync_or_a_mix_which_hold_no_numbers() {
            for into in ["sync", "mix"] {
                let next = serde_json::to_value(retyped(&speeds(), into, &starting()))
                    .expect("a document");
                assert_eq!(next["type"], into);
                assert_eq!(next.get("output"), None, "{into}");
            }
        }

        // the sensor, and what is asked for again

        #[test]
        fn starts_a_curve_that_had_none_on_the_one_it_was_handed() {
            let Some(CurveDef::Graph { sensor, .. }) = retyped(&flat(), "graph", &starting())
            else {
                panic!("a graph");
            };
            assert_eq!(sensor, "lpc/nct6798d/temp/0");
        }

        #[test]
        fn asks_for_a_trigger_s_and_an_auto_curve_s_own_numbers_rather_than_reading_them_off_a_line()
         {
            // No line drawn over temperature says which temperature the
            // machine ought to be held at, and none says where an idle ends.
            let Some(CurveDef::Auto {
                target_celsius,
                deadband,
                step_per_s,
                min_percent,
                max_percent,
                ..
            }) = retyped(&a_graph(json!({})), "auto", &starting())
            else {
                panic!("an auto curve");
            };
            assert_eq!(
                [
                    target_celsius,
                    deadband,
                    step_per_s,
                    min_percent,
                    max_percent
                ],
                [40.0, 2.0, 2.0, 20.0, 100.0]
            );
            let Some(CurveDef::Trigger {
                idle_celsius,
                load_celsius,
                hold_s,
                ..
            }) = retyped(&a_graph(json!({})), "trigger", &starting())
            else {
                panic!("a trigger");
            };
            assert_eq!([idle_celsius, load_celsius, hold_s], [45.0, 65.0, 20.0]);
        }

        #[test]
        fn carries_the_hysteresis_where_both_kinds_have_one_and_invents_a_neutral_one_otherwise() {
            let Some(CurveDef::Linear { hysteresis, .. }) =
                retyped(&a_graph(json!({})), "linear", &starting())
            else {
                panic!("a linear curve");
            };
            assert_eq!(
                hysteresis,
                Hysteresis {
                    celsius: 3.0,
                    ignore_at_limits: false
                }
            );
            let Some(CurveDef::Graph { hysteresis, .. }) = retyped(&flat(), "graph", &starting())
            else {
                panic!("a graph");
            };
            assert_eq!(
                hysteresis,
                Hysteresis {
                    celsius: 0.0,
                    ignore_at_limits: true
                }
            );
        }

        // the output a sync curve starts on

        #[test]
        fn is_the_first_of_all_of_them_where_the_curve_drives_nothing() {
            let controls = [
                a_control("lpc/pwm/0", json!({})),
                a_control("lpc/pwm/1", json!({})),
                a_control("lpc/pwm/2", json!({})),
            ];
            assert_eq!(first_other_control(&controls, &[]), "lpc/pwm/0");
        }
    }
}
