// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Sensors as they are stored (`data-model.md`, sections 5 and 7).
//!
//! The custom sensors (ADR-0022): a time average (F-021), a mix (F-022) and
//! an offset (F-024) of other sensors. Since 2026-10-17 the choice of the
//! sensors that stand in the overview's system state and the names given to
//! sensors (ADR-0159, 6.1). The hidden sensors the data model also puts here
//! are not stored yet.
//!
//! A custom sensor is a temperature, and so are its inputs (ADR-0022). This
//! crate cannot check that - it knows identifiers, not what the hardware behind
//! them measures - so it checks what it can ([`crate::check`]) and the engine
//! makes a custom sensor over anything else unavailable.

use std::collections::BTreeMap;

#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::curves::MixOperation;

/// Where every custom sensor's identifier begins.
pub const CUSTOM_PREFIX: &str = "custom/";

/// The `sensors` section of the file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Sensors {
    /// Which sensors stand in the overview's system state, in the order they
    /// stand there (ADR-0159).
    ///
    /// Absent where nobody has chosen: the window then makes a first choice
    /// of its own, worked out afresh from what the sensors read, and stores
    /// nothing until somebody changes it (decided on
    /// 2026-10-17). An empty list is a choice too - of nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overview: Option<Vec<String>>,
    /// Names given to sensors, by identifier (ADR-0159), in place of the one
    /// the hardware reports. The service stores them and does not apply
    /// them; the window does, in the overview's system state and its list of
    /// choices.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub names: BTreeMap<String, String>,
    /// Sensors computed from other sensors (ADR-0022).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom: Vec<CustomSensor>,
}

impl Sensors {
    /// Whether there is nothing in it, for leaving it out of the file.
    pub fn is_empty(&self) -> bool {
        self.overview.is_none() && self.names.is_empty() && self.custom.is_empty()
    }
}

/// How an offset sensor shifts the temperature it follows (F-024).
///
/// Written with its kind, as the offset of a sync curve is: a bare number
/// would leave a reader guessing whether five means five degrees or five
/// per cent.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SensorOffset {
    /// Degrees added, negative to subtract.
    Absolute {
        /// The degrees.
        celsius: f32,
    },
    /// A factor the temperature is multiplied by.
    Proportional {
        /// The factor.
        factor: f32,
    },
}

/// A sensor computed from other sensors (ADR-0022).
///
/// The kind is the `type` field, and every kind carries its own `id` and
/// `name`, as the curves do:
/// `{"id": "custom/cpu-avg", "name": "CPU, gemittelt", "type": "time_average", …}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum CustomSensor {
    /// The mean of one sensor over a window of time (F-021).
    TimeAverage {
        /// Stable identifier, beginning with `custom/`.
        id: String,
        /// What it is called on screen.
        name: String,
        /// The sensor averaged.
        sensor: String,
        /// How far back the mean reaches, in seconds.
        ///
        /// Seconds here and cycles in the engine, as the hold of a trigger:
        /// the conversion happens where the cycle length is known.
        window_s: f32,
    },
    /// Several sensors combined (F-022).
    Mix {
        /// Stable identifier, beginning with `custom/`.
        id: String,
        /// What it is called on screen.
        name: String,
        /// How they are combined - the same five ways a mix curve has.
        operation: MixOperation,
        /// The sensors combined, in order - which `subtract` depends on.
        sensors: Vec<String>,
    },
    /// One sensor, shifted (F-024).
    Offset {
        /// Stable identifier, beginning with `custom/`.
        id: String,
        /// What it is called on screen.
        name: String,
        /// The sensor shifted.
        sensor: String,
        /// By how much.
        offset: SensorOffset,
    },
}

impl CustomSensor {
    /// Its identifier, whatever kind it is.
    pub fn id(&self) -> &str {
        match self {
            Self::TimeAverage { id, .. } | Self::Mix { id, .. } | Self::Offset { id, .. } => id,
        }
    }

    /// What it is called on screen.
    pub fn name(&self) -> &str {
        match self {
            Self::TimeAverage { name, .. } | Self::Mix { name, .. } | Self::Offset { name, .. } => {
                name
            }
        }
    }

    /// The sensors it is computed from, in order.
    pub fn inputs(&self) -> Vec<&str> {
        match self {
            Self::TimeAverage { sensor, .. } | Self::Offset { sensor, .. } => vec![sensor],
            Self::Mix { sensors, .. } => sensors.iter().map(String::as_str).collect(),
        }
    }
}

/// Whether an identifier names a custom sensor rather than hardware.
pub fn is_custom(id: &str) -> bool {
    id.starts_with(CUSTOM_PREFIX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The documented shape, and the two that are not in the document yet.
    #[test]
    fn the_three_kinds_are_read_as_written() {
        let text = r#"[
          { "id": "custom/cpu-avg", "name": "CPU, gemittelt", "type": "time_average",
            "sensor": "cpu/0/temp/package", "window_s": 10 },
          { "id": "custom/hottest", "name": "Heißester", "type": "mix",
            "operation": "max", "sensors": ["custom/cpu-avg", "lpc/nct6798d/temp/1"] },
          { "id": "custom/water", "name": "Wasser", "type": "offset",
            "sensor": "lpc/nct6798d/temp/5", "offset": { "kind": "absolute", "celsius": -2.5 } }
        ]"#;
        let sensors: Vec<CustomSensor> = serde_json::from_str(text).expect("read");
        assert_eq!(sensors[0].id(), "custom/cpu-avg");
        assert_eq!(sensors[0].inputs(), vec!["cpu/0/temp/package"]);
        assert_eq!(
            sensors[1].inputs(),
            vec!["custom/cpu-avg", "lpc/nct6798d/temp/1"]
        );
        assert_eq!(
            sensors[2],
            CustomSensor::Offset {
                id: "custom/water".to_owned(),
                name: "Wasser".to_owned(),
                sensor: "lpc/nct6798d/temp/5".to_owned(),
                offset: SensorOffset::Absolute { celsius: -2.5 },
            }
        );

        let written = serde_json::to_value(&sensors).expect("write");
        let again: Vec<CustomSensor> = serde_json::from_value(written).expect("read again");
        assert_eq!(again, sensors);
    }

    /// A field nobody knows is refused, as everywhere in the file.
    #[test]
    fn an_unknown_field_is_refused() {
        let text = r#"{ "id": "custom/a", "name": "A", "type": "time_average",
                        "sensor": "cpu/0/temp/package", "window_s": 10, "unit": "K" }"#;
        assert!(serde_json::from_str::<CustomSensor>(text).is_err());
    }

    #[test]
    fn custom_is_told_by_its_prefix() {
        assert!(is_custom("custom/cpu-avg"));
        assert!(!is_custom("cpu/0/temp/package"));
        assert!(!is_custom("customs/x"));
    }

    fn average(id: &str, sensor: &str, window_s: f32) -> CustomSensor {
        CustomSensor::TimeAverage {
            id: id.to_owned(),
            name: "Mittel".to_owned(),
            sensor: sensor.to_owned(),
            window_s,
        }
    }

    fn hottest(id: &str, sensors: &[&str]) -> CustomSensor {
        CustomSensor::Mix {
            id: id.to_owned(),
            name: "Heißester".to_owned(),
            operation: MixOperation::Max,
            sensors: sensors.iter().map(|&sensor| sensor.to_owned()).collect(),
        }
    }

    fn with(sensors: Vec<CustomSensor>) -> crate::Config {
        let mut config = crate::Config::default();
        config.sensors.custom = sensors;
        config
    }

    fn paths(config: &crate::Config) -> Vec<String> {
        crate::check(config)
            .into_iter()
            .map(|issue| issue.path)
            .collect()
    }

    /// The section is in the file only when it holds something, so a file
    /// from before there were custom sensors is written as it was read.
    #[test]
    fn the_section_is_written_only_when_it_holds_something() {
        let empty = serde_json::to_value(crate::Config::default()).expect("write");
        assert!(empty.get("sensors").is_none(), "{empty}");

        let config = with(vec![average("custom/cpu-avg", "cpu/0/temp/package", 10.0)]);
        let written = serde_json::to_value(&config).expect("write");
        assert_eq!(
            written["sensors"]["custom"][0]["type"],
            serde_json::json!("time_average")
        );
        let again: crate::Config = serde_json::from_value(written).expect("read");
        assert_eq!(again, config);
    }

    /// A time average over a mix over hardware: the chain ADR-0022 allows,
    /// written in any order.
    #[test]
    fn a_chain_in_any_order_is_accepted() {
        let config = with(vec![
            average("custom/smooth", "custom/hottest", 30.0),
            hottest(
                "custom/hottest",
                &["cpu/0/temp/package", "lpc/nct6798d/temp/1"],
            ),
        ]);
        assert_eq!(paths(&config), Vec::<String>::new());
    }

    #[test]
    fn identifiers_must_be_custom_and_unique() {
        let config = with(vec![
            average("cpu/0/temp/avg", "cpu/0/temp/package", 10.0),
            average("custom/a", "cpu/0/temp/package", 10.0),
            average("custom/a", "cpu/0/temp/package", 10.0),
            average("custom/", "cpu/0/temp/package", 10.0),
        ]);
        assert_eq!(
            paths(&config),
            vec![
                "sensors.custom[0].id",
                "sensors.custom[2].id",
                "sensors.custom[3].id"
            ]
        );
    }

    #[test]
    fn numbers_out_of_range_are_refused() {
        let config = with(vec![
            average("custom/a", "cpu/0/temp/package", 0.5),
            average("custom/b", "cpu/0/temp/package", 7200.0),
            hottest("custom/c", &["cpu/0/temp/package"]),
            CustomSensor::Offset {
                id: "custom/d".to_owned(),
                name: "D".to_owned(),
                sensor: "cpu/0/temp/package".to_owned(),
                offset: SensorOffset::Proportional { factor: 0.0 },
            },
            CustomSensor::Offset {
                id: "custom/e".to_owned(),
                name: "E".to_owned(),
                sensor: "cpu/0/temp/package".to_owned(),
                offset: SensorOffset::Absolute { celsius: f32::NAN },
            },
        ]);
        assert_eq!(
            paths(&config),
            vec![
                "sensors.custom[0].window_s",
                "sensors.custom[1].window_s",
                "sensors.custom[2].sensors",
                "sensors.custom[3].offset.factor",
                "sensors.custom[4].offset.celsius",
            ]
        );
    }

    /// Hardware may be missing today and back tomorrow; a custom sensor is
    /// defined in the same file, and a missing one is a mistake in it.
    #[test]
    fn a_custom_input_that_is_not_defined_is_refused() {
        let config = with(vec![hottest(
            "custom/a",
            &["gpu/nvidia/0/temp/core", "custom/missing"],
        )]);
        assert_eq!(paths(&config), vec!["sensors.custom[0].sensors[1]"]);
    }

    /// Every sensor on a loop is named, once, as the curves of a loop of mix
    /// curves are: whichever of them somebody looks at, it says so.
    #[test]
    fn a_loop_names_each_of_its_sensors_once() {
        let config = with(vec![
            average("custom/a", "custom/b", 10.0),
            hottest("custom/b", &["cpu/0/temp/package", "custom/a"]),
            average("custom/self", "custom/self", 10.0),
        ]);
        let issues = crate::check(&config);
        let loops: Vec<&str> = issues.iter().map(|issue| issue.path.as_str()).collect();
        assert_eq!(
            loops,
            vec![
                "sensors.custom[0]",
                "sensors.custom[1]",
                "sensors.custom[2]"
            ],
            "{issues:?}"
        );
    }

    /// What the machine reports as anything but a temperature is refused; what
    /// it does not have at all is not (ADR-0022).
    #[test]
    fn only_temperatures_the_machine_knows_of_are_refused() {
        let config = with(vec![hottest(
            "custom/a",
            &["lpc/x/temp/1", "lpc/x/fan/1", "gpu/nvidia/0/temp/core"],
        )]);
        let issues = crate::check_temperatures(&config, |input| match input {
            "lpc/x/temp/1" => Some(true),
            "lpc/x/fan/1" => Some(false),
            _ => None,
        });
        let at: Vec<&str> = issues.iter().map(|issue| issue.path.as_str()).collect();
        assert_eq!(at, vec!["sensors.custom[0].sensors[1]"]);
    }

    /// A curve that follows a custom sensor needs it to be defined.
    #[test]
    fn a_curve_may_follow_a_custom_sensor_that_is_defined() {
        let mut config = with(vec![average("custom/cpu-avg", "cpu/0/temp/package", 10.0)]);
        for sensor in ["custom/cpu-avg", "custom/nowhere"] {
            config.curves.push(crate::CurveDef::Linear {
                id: sensor.replace('/', "-"),
                name: "L".to_owned(),
                profile: "standard".to_owned(),
                sensor: sensor.to_owned(),
                min_celsius: 30.0,
                max_celsius: 80.0,
                min_percent: 20.0,
                max_percent: 100.0,
                hysteresis: crate::Hysteresis::default(),
                output: crate::Output::Percent,
            });
        }
        assert_eq!(paths(&config), vec!["curves[1].sensor"]);
    }
}
