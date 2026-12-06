// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What "Lüfter dieser Kurve" says of each fan that follows the curve on the
//! workbench (ADR-0193).
//!
//! Each fan with its live state: whether it turns, by the speed sensor it is
//! paired with, in the setup's marks ("dreht · 877 rpm", `spin_of` in
//! `crate::fan_header`), and the duty - in the running profile the one the
//! frame reports for that output ("jetzt 32 %"), in a profile that does not
//! run what the curve would ask for it at the current reading, through that
//! output's own shaping, as the plot draws it ("in diesem Profil wären es
//! jetzt 24 %"). Only where the curve is a function of the reading: a
//! trigger, an auto curve, a sync and a mix depend on where they have been
//! or on other outputs, which only the service knows; so does a curve
//! counted in revolutions.

use hwcockpit_config::{Config, CurveDef, Output};
use hwcockpit_ipc::ControlInfo;

use crate::curves::copying::fans_in;
use crate::curves::math::output_at;
use crate::curves::shape::{effective, shaping};
use crate::fan_header::{Spin, spin_of};
use crate::owed::{Known, Wait, Waits, owed_by, tachometer_of};

/// One fan of the curve, as "Lüfter dieser Kurve" lists it (`FanRow`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FanRow {
    /// The output's identifier.
    pub(crate) id: String,
    /// What it is called on screen.
    pub(crate) name: String,
    /// Whether it turns now, and how fast; nothing without a speed sensor.
    pub(crate) spin: Option<(Spin, Option<f64>)>,
    /// The duty written now, in the running profile, where the frame has
    /// one.
    pub(crate) now: Option<f64>,
    /// What the curve would ask now, in a profile that does not run.
    pub(crate) would: Option<f64>,
    /// What it waits for before the service drives it.
    pub(crate) owed: Vec<Wait>,
}

/// Where the live values come from (`FanReads`): a sensor's reading this
/// cycle, and the duty the frame reports for an output.
pub(crate) struct FanReads<'a> {
    pub(crate) sensor: &'a dyn Fn(&str) -> Option<f64>,
    pub(crate) duty: &'a dyn Fn(&str) -> Option<f64>,
}

/// What the curve asks for one output at the reading, through that output's
/// shaping; nothing where the curve is not a function of a
/// reading, counts in revolutions, or has no reading.
pub(crate) fn would_ask(
    curve: &CurveDef,
    config: &Config,
    controls: &[ControlInfo],
    control: &str,
    sensor: &dyn Fn(&str) -> Option<f64>,
) -> Option<f64> {
    if curve.output() == Output::Rpm {
        return None;
    }
    let celsius = match curve {
        CurveDef::Graph { sensor: id, .. } | CurveDef::Linear { sensor: id, .. } => {
            sensor(id).filter(|value| value.is_finite())?
        }
        CurveDef::Flat { .. } => 0.0,
        _ => return None,
    };
    let asked = output_at(curve, celsius)?;
    Some(effective(
        asked,
        &shaping(config, controls, &[control.to_owned()]),
    ))
}

/// The fans of a curve in its profile, in the order the profile names them,
/// each with its live state. `running` says whether that
/// profile is in force: only then is the frame's duty the curve's.
pub(crate) fn fan_rows_of(
    curve: Option<&CurveDef>,
    config: Option<&Config>,
    controls: &[ControlInfo],
    running: bool,
    reads: &FanReads<'_>,
    known: &Known<'_>,
    waits: &Waits,
) -> Vec<FanRow> {
    let (Some(curve), Some(config)) = (curve, config) else {
        return Vec::new();
    };
    fans_in(Some(config), Some(curve.profile()), curve.id())
        .into_iter()
        .map(|id| {
            let Some(control) = controls.iter().find(|each| each.id == id) else {
                // Named by the profile and not reported by this machine: its
                // name only.
                return FanRow {
                    name: id.clone(),
                    id,
                    spin: None,
                    now: None,
                    would: None,
                    owed: Vec::new(),
                };
            };
            let tachometer = tachometer_of(control, known);
            let rpm = tachometer.as_deref().and_then(|each| (reads.sensor)(each));
            FanRow {
                name: known.display_name(control),
                spin: tachometer.map(|_| (spin_of(rpm), rpm)),
                now: if running { (reads.duty)(&id) } else { None },
                would: if running {
                    None
                } else {
                    would_ask(curve, config, controls, &id, reads.sensor)
                },
                owed: owed_by(control, waits, known),
                id,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A default configuration with these parts of it in place.
    fn config_with(parts: &serde_json::Value) -> Config {
        let mut base = serde_json::to_value(Config::default()).expect("a configuration");
        if let (Some(base), Some(parts)) = (base.as_object_mut(), parts.as_object()) {
            base.extend(parts.clone());
        }
        serde_json::from_value(base).expect("a configuration")
    }
    fn graph() -> CurveDef {
        serde_json::from_value(serde_json::json!({
            "type": "graph", "id": "cpu", "name": "CPU", "profile": "leistung",
            "sensor": "temp/0", "points": [[30, 20], [70, 100]],
            "hysteresis": { "celsius": 2, "ignore_at_limits": false }
        }))
        .expect("a curve")
    }

    fn control(id: &str, name: &str, tachometer: Option<&str>) -> ControlInfo {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": name, "min_duty": 0.0, "supports_zero": true,
            "stopping_needs_release": false, "writable": true, "tachometer": tachometer
        }))
        .expect("a control")
    }

    fn controls() -> Vec<ControlInfo> {
        vec![
            control("lpc/pwm/0", "CPU-Lüfter", Some("lpc/fan/0")),
            control("lpc/pwm/1", "Hecklüfter", None),
        ]
    }

    fn draft() -> Config {
        let mut config: Config = config_with(&serde_json::json!({
            "controls": { "lpc/pwm/1": { "params": { "minimum": 40 } } },
            "profiles": [
                { "id": "leise", "name": "Leise", "assignments": {} },
                { "id": "leistung", "name": "Leistung", "assignments": {
                    "lpc/pwm/0": { "mode": "curve", "curve": "cpu" },
                    "lpc/pwm/1": { "mode": "curve", "curve": "cpu" }
                } }
            ],
            "active_profile": "leise"
        }));
        config.curves = vec![graph()];
        config
    }

    fn sensor(id: &str) -> Option<f64> {
        match id {
            "temp/0" => Some(50.0),
            "lpc/fan/0" => Some(877.0),
            _ => None,
        }
    }

    fn duty(control: &str) -> Option<f64> {
        (control == "lpc/pwm/0").then_some(32.0)
    }

    fn rows(curve: Option<&CurveDef>, running: bool) -> Vec<FanRow> {
        let config = draft();
        let name = |control: &ControlInfo| control.name.clone();
        let known = Known {
            config: Some(&config),
            name: &name,
        };
        fan_rows_of(
            curve,
            Some(&config),
            &controls(),
            running,
            &FanReads {
                sensor: &sensor,
                duty: &duty,
            },
            &known,
            &Waits::default(),
        )
    }

    /// In a profile that does not run, what the curve would
    /// ask now through each fan's shaping, and whether it turns.
    #[test]
    fn a_profile_that_does_not_run_says_what_it_would_ask() {
        let rows = rows(Some(&graph()), false);
        let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, ["CPU-Lüfter", "Hecklüfter"]);
        // 50 °C is half way: 60 %, above the rear fan's minimum of 40.
        assert_eq!((rows[0].now, rows[0].would), (None, Some(60.0)));
        assert_eq!(rows[0].spin, Some((Spin::Turns, Some(877.0))));
        assert_eq!(rows[1].spin, None);
    }

    /// In the running profile: the frame's duty, and no reckoning.
    #[test]
    fn the_running_profile_says_the_duty_written() {
        let rows = rows(Some(&graph()), true);
        assert_eq!((rows[0].now, rows[0].would), (Some(32.0), None));
        assert_eq!((rows[1].now, rows[1].would), (None, None));
    }

    /// Nothing of a curve that is no function of a reading, or without one;
    /// a fixed duty needs none and is lifted to the fan's minimum.
    #[test]
    fn nothing_is_asked_without_a_function_of_a_reading() {
        let trigger: CurveDef = serde_json::from_value(serde_json::json!({
            "type": "trigger", "id": "t", "name": "T", "profile": "leistung",
            "sensor": "temp/0", "idle_celsius": 40, "load_celsius": 60,
            "idle_percent": 30, "load_percent": 80, "hold_s": 10
        }))
        .expect("a trigger");
        let config = draft();
        assert_eq!(
            would_ask(&trigger, &config, &controls(), "lpc/pwm/0", &sensor),
            None
        );
        assert_eq!(
            would_ask(&graph(), &config, &controls(), "lpc/pwm/0", &|_| None),
            None
        );
        let flat: CurveDef = serde_json::from_value(serde_json::json!({
            "type": "flat", "id": "f", "name": "F", "profile": "leistung", "percent": 20
        }))
        .expect("a fixed curve");
        assert_eq!(
            would_ask(&flat, &config, &controls(), "lpc/pwm/1", &|_| None),
            Some(40.0)
        );
    }

    /// Nobody for a curve no fan follows, or none at all.
    #[test]
    fn a_curve_nobody_follows_names_nobody() {
        let mut other = graph();
        if let CurveDef::Graph { id, .. } = &mut other {
            "other".clone_into(id);
        }
        assert_eq!(rows(Some(&other), false).len(), 0);
        assert_eq!(rows(None, false).len(), 0);
    }
}
