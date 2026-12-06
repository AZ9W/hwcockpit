// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The curve editor's state and what it reckons with.
//!
//! - `math.rs`: a curve evaluated;
//! - `shape.rs`: what a control makes of the duty;
//! - `points.rs`: a graph's points moved, added, taken out;
//! - `steps.rs`: what one step of undo did;
//! - `copying.rs`: the curves of a profile, the fans of a curve, the mixes
//!   that take one, a curve copied into another profile and one deleted, the
//!   count of changes;
//! - `derivations.rs`: what the frame and the plot read of a curve, and the
//!   temperature each output's curve holds;
//! - `making.rs`: a new curve's templates, its blank shape and the
//!   identifiers made from names;
//! - `names.rs`: a name taken numbered on;
//! - `profiles.rs`: profiles made, renamed and deleted;
//! - `merging.rs`: the draft carried onto what is stored now, part by part
//!   (ADR-0243);
//! - `editor.rs`: the store itself.
//!
//! Plain modules beside the store: none of them reads the store, and the
//! store reads them. The custom sensors' rules are `crate::custom`.

pub(crate) mod copying;
pub(crate) mod derivations;
pub(crate) mod editor;
pub(crate) mod making;
pub(crate) mod math;
pub(crate) mod merging;
pub(crate) mod names;
pub(crate) mod points;
pub(crate) mod profiles;
pub(crate) mod shape;
pub(crate) mod steps;

/// A point as the plot draws it: a temperature in °C and a value in the unit
/// of the curve, in the window's arithmetic (a pair of numbers).
pub(crate) type Pair = [f64; 2];

/// A stored point as the plot draws it.
pub(crate) fn pair(point: hwcockpit_config::Point) -> Pair {
    [f64::from(point.celsius), f64::from(point.percent)]
}

/// A drawn point as it is stored.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a temperature and a duty or a speed, stored as the configuration's f32"
)]
pub(crate) fn stored(pair: Pair) -> hwcockpit_config::Point {
    hwcockpit_config::Point {
        celsius: pair[0] as f32,
        percent: pair[1] as f32,
    }
}

/// The highest temperature and the lowest a point may be put at, in °C
/// (`MAX_CELSIUS`, the bounds of `validate.rs`).
pub(crate) const MAX_CELSIUS: f64 = 200.0;
pub(crate) const MIN_CELSIUS: f64 = -50.0;

/// The highest speed a curve in revolutions may ask for (`MAX_RPM`).
pub(crate) const MAX_RPM: f64 = 20_000.0;

/// The most inputs a mix curve may take (`MAX_MIX_INPUTS` in the bound of
/// `validate.rs`).
pub(crate) const MAX_MIX_INPUTS: usize = 8;

/// The longest name a curve may have, in characters (`MAX_CURVE_NAME`).
pub(crate) const MAX_CURVE_NAME: usize = 64;

/// The sensor a new curve - or a curve read as another kind - starts on
/// (`leading_sensor`): the processor's own temperature, else one named for the
/// processor, else the first temperature; the custom sensors only where the
/// hardware reports none.
pub(crate) fn leading_sensor(sensors: &[hwcockpit_ipc::SensorInfo]) -> Option<String> {
    let temperatures: Vec<&hwcockpit_ipc::SensorInfo> = sensors
        .iter()
        .filter(|sensor| sensor.kind == "temperature")
        .collect();
    let hardware: Vec<&hwcockpit_ipc::SensorInfo> = temperatures
        .iter()
        .copied()
        .filter(|sensor| !hwcockpit_config::is_custom(&sensor.id))
        .collect();
    let suggestible = if hardware.is_empty() {
        temperatures
    } else {
        hardware
    };
    suggestible
        .iter()
        .find(|sensor| sensor.id.starts_with("cpu/"))
        .or_else(|| {
            suggestible.iter().find(|sensor| {
                format!("{} {}", sensor.name, sensor.id)
                    .to_lowercase()
                    .contains("cpu")
            })
        })
        .or_else(|| suggestible.first())
        .map(|sensor| sensor.id.clone())
}

/// What the tests of the curve modules are built from.
#[cfg(test)]
pub(crate) mod fixtures {
    use hwcockpit_config::Calibration;
    use hwcockpit_ipc::{ControlInfo, SensorInfo};
    use serde_json::{Value, json};

    pub(crate) use crate::contents::tests::a_config;

    /// `base` with the fields of `parts` laid over it.
    fn over(mut base: Value, parts: Value) -> Value {
        if let (Some(base), Value::Object(parts)) = (base.as_object_mut(), parts) {
            base.extend(parts);
        }
        base
    }

    /// An output of the layout, writable and able to stand still
    /// (`a_control`), with `parts` laid over it.
    pub(crate) fn a_control(id: &str, parts: Value) -> ControlInfo {
        let base = json!({
            "id": id, "name": id, "min_duty": 20, "supports_zero": true,
            "stopping_needs_release": false, "writable": true,
        });
        serde_json::from_value(over(base, parts)).expect("a control")
    }

    /// A sensor of the layout.
    pub(crate) fn a_sensor(id: &str, kind: &str, name: &str) -> SensorInfo {
        SensorInfo {
            id: id.to_owned(),
            trust: None,
            kind: kind.to_owned(),
            name: name.to_owned(),
            wiring: None,
        }
    }

    /// A fan measured from 500 to 1500 rpm, with `parts` laid over it.
    pub(crate) fn a_calibration(parts: Value) -> Calibration {
        let base = json!({
            "start": 30, "stop": 20, "rpm_min": 500, "rpm_max": 1500,
            "table": [[20, 500], [60, 1000], [100, 1500]],
        });
        serde_json::from_value(over(base, parts)).expect("a calibration")
    }

    /// Identifiers as the store hands the followers of a curve over.
    pub(crate) fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::a_sensor;
    use super::*;

    /// "the sensor a new curve starts on": "is the processor's, not the first
    /// temperature the layout lists" - the first can be an input with nothing
    /// connected to it.
    #[test]
    fn a_new_curve_starts_on_the_processor_not_on_the_first_temperature() {
        let sensors = [
            a_sensor("lpc/nct/temp/0", "temperature", "AUXTIN0"),
            a_sensor("lpc/nct/fan/2", "fan", "lpc/nct/fan/2"),
            a_sensor("cpu/0/temp/package", "temperature", "CPU Package"),
        ];
        assert_eq!(
            leading_sensor(&sensors).as_deref(),
            Some("cpu/0/temp/package")
        );
    }

    /// "is never a custom sensor while the hardware has a temperature".
    #[test]
    fn a_new_curve_starts_on_the_hardware_before_a_custom_sensor() {
        let sensors = [
            a_sensor("custom/cpu-mean", "temperature", "CPU gemittelt"),
            a_sensor("lpc/nct/temp/1", "temperature", "SYSTIN"),
        ];
        assert_eq!(leading_sensor(&sensors).as_deref(), Some("lpc/nct/temp/1"));
    }

    /// "is nothing where there is no temperature at all".
    #[test]
    fn a_new_curve_starts_on_nothing_without_a_temperature() {
        let sensors = [a_sensor("lpc/nct/fan/2", "fan", "lpc/nct/fan/2")];
        assert_eq!(leading_sensor(&sensors), None);
    }
}
