// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The stored configuration the made-up service starts from: what a
//! first-run setup with the quiet preset would have written, and an
//! afternoon of somebody adjusting it. "Leise" is in force.
//!
//! The presets' tables it is built from are kept here as well. The
//! setup's profiles and curves are named out of the catalogue, in the
//! language the window speaks as the made-up service is made (`preset_name`
//! and `role_name`); the names somebody gave by hand stay German in either.

use serde_json::{Value, json};

use super::address::CpuWord;
use super::machine::{FANS, GPU_CORE, PACKAGE, SYSTIN, cpu_sensor, output_id, tachometer_id};
use super::signals::{number, round};
use crate::words::Words;

/// The revision the made-up configuration is stored at.
pub(crate) const REVISION: u64 = 23;

/// The custom sensor: the package temperature, averaged over ten seconds.
const CUSTOM_AVERAGE: &str = "custom/cpu-avg";

/// The presets, in their order.
const PRESETS: [&str; 3] = ["leise", "ausgewogen", "leistung"];

/// The roles a setup writes a curve for.
const ROLES: [&str; 3] = ["cpu", "case", "pump"];

/// The duty a pump is never driven below.
const PUMP_MINIMUM: u32 = 60;

/// The shape a preset gives a role (with `PRESET_POINTS`, `CASE_POINTS` and
/// `PUMP_POINTS`).
fn role_points(role: &str, preset: &str) -> &'static [[u32; 2]] {
    match (role, preset) {
        ("case", "leise") => &[[25, 20], [35, 25], [45, 40], [55, 70], [65, 100]],
        ("case", "ausgewogen") => &[[25, 30], [33, 32], [43, 52], [53, 80], [62, 100]],
        ("case", _) => &[[25, 40], [30, 48], [40, 72], [50, 92], [58, 100]],
        ("pump", "leise") => &[[30, 60], [50, 60], [65, 75], [80, 100]],
        ("pump", "ausgewogen") => &[[30, 60], [45, 65], [60, 80], [75, 100]],
        ("pump", _) => &[[30, 70], [40, 75], [55, 90], [70, 100]],
        (_, "leise") => &[[30, 20], [45, 25], [62, 38], [75, 62], [88, 100]],
        (_, "ausgewogen") => &[[30, 30], [40, 32], [58, 52], [72, 78], [84, 100]],
        _ => &[[30, 40], [35, 48], [52, 72], [66, 92], [78, 100]],
    }
}

/// How far the temperature must move before a role's duty follows: the
/// preset's own, and two kelvin more for a pump
/// (`RADIATOR_EXTRA_HYSTERESIS`).
fn role_hysteresis(role: &str, preset: &str) -> u32 {
    let own = match preset {
        "leise" => 4,
        "ausgewogen" => 3,
        _ => 2,
    };
    if role == "pump" { own + 2 } else { own }
}

/// Identifier of the curve a preset writes for a role (`curve_id`).
pub(super) fn curve_id(preset: &str, role: &str) -> String {
    format!("setup-{preset}-{role}")
}

/// The setup's curves, one per preset and role, each in its preset's
/// profile and named by its role alone.
fn preset_curves(words: &dyn Words) -> Vec<Value> {
    PRESETS
        .iter()
        .flat_map(|&preset| {
            ROLES.iter().map(move |&role| {
                json!({
                    "type": "graph",
                    "id": curve_id(preset, role),
                    "name": words.role_name(role),
                    "profile": preset,
                    "sensor": if role == "case" { SYSTIN } else { PACKAGE },
                    "points": role_points(role, preset),
                    "hysteresis": {
                        "celsius": role_hysteresis(role, preset),
                        "ignore_at_limits": false,
                    },
                })
            })
        })
        .collect()
}

/// The linear curve over the graphics card, in one profile (`gpu_air`).
fn gpu_air(id: &str, profile: &str) -> Value {
    json!({
        "type": "linear",
        "id": id,
        "name": "Grafikkarte · Abluft",
        "profile": profile,
        "sensor": GPU_CORE,
        "min_celsius": 45,
        "max_celsius": 72,
        "min_percent": 25,
        "max_percent": 75,
        "hysteresis": { "celsius": 2, "ignore_at_limits": true },
    })
}

/// One curve of each further kind the editor knows (`OWN_CURVES`).
fn own_curves() -> Vec<Value> {
    vec![
        gpu_air("gpu-air", "leise"),
        json!({
            "type": "mix",
            "id": "case-or-gpu",
            "name": "Gehäuse oder Grafik",
            "profile": "leise",
            "operation": "max",
            "curves": [curve_id("leise", "case"), "gpu-air"],
        }),
        gpu_air("gpu-air-leistung", "leistung"),
        json!({
            "type": "trigger",
            "id": "render",
            "name": "Rendern",
            "profile": "ausgewogen",
            "sensor": PACKAGE,
            "idle_celsius": 55,
            "load_celsius": 70,
            "idle_percent": 35,
            "load_percent": 70,
            "hold_s": 30,
        }),
        json!({ "type": "flat", "id": "fixed-45-leise", "name": "Fest 45 %", "profile": "leise", "percent": 45 }),
        json!({ "type": "flat", "id": "steady-35", "name": "Konstant 35 %", "profile": "leise", "percent": 35 }),
    ]
}

/// What each output does in one preset's profile (`profile`).
fn profile(preset: &str, name: &str) -> Value {
    let third = match preset {
        "leise" => "fixed-45-leise",
        "ausgewogen" => "render",
        _ => "gpu-air-leistung",
    };
    let case = if preset == "leise" {
        "case-or-gpu".to_owned()
    } else {
        curve_id(preset, "case")
    };
    let mut assignments = serde_json::Map::new();
    for (output, curve) in [
        (0, curve_id(preset, "cpu")),
        (1, case),
        (2, third.to_owned()),
        (3, curve_id(preset, "pump")),
    ] {
        assignments.insert(
            output_id(output),
            json!({ "mode": "curve", "curve": curve }),
        );
    }
    assignments.insert(output_id(4), json!({ "mode": "auto" }));
    json!({ "id": preset, "name": name, "assignments": assignments })
}

/// What a fan was measured to do, read off the line its speed is drawn from:
/// a duty every ten per cent from where it stops, and full duty at the end.
fn measured(output: usize) -> Value {
    let fan = FANS.get(output).copied().unwrap_or(FANS[0]);
    let mut duties = Vec::new();
    let mut duty = fan.stop;
    while duty <= 100.0 {
        duties.push(duty);
        duty += 10.0;
    }
    if duties.last() != Some(&100.0) {
        duties.push(100.0);
    }
    let span = 100.0 - fan.stop;
    let table: Vec<[Value; 2]> = duties
        .iter()
        .map(|&duty| {
            [
                number(duty),
                number(round(
                    fan.rpm_min + ((fan.rpm_max - fan.rpm_min) * (duty - fan.stop)) / span,
                )),
            ]
        })
        .collect();
    json!({
        "start": number(fan.start),
        "stop": number(fan.stop),
        "rpm_min": number(fan.rpm_min),
        "rpm_max": number(fan.rpm_max),
        "table": table,
    })
}

/// The duty a measured fan is never driven below: its start duty, rounded
/// up.
fn minimum_for(start: f64) -> f64 {
    100.0_f64.min(start.ceil())
}

/// What is stored per output. The fifth and the card's cooler have nothing.
fn control_configs() -> Value {
    let mut controls = serde_json::Map::new();
    controls.insert(
        output_id(0),
        json!({
            "name": "CPU-Lüfter",
            "paired_sensor": tachometer_id(0),
            "role": "cpu",
            "params": { "minimum": number(minimum_for(FANS[0].start)) },
            "calibration": measured(0),
            "pump_ruled_out": true,
        }),
    );
    controls.insert(
        output_id(1),
        json!({
            "name": "Gehäuse vorn",
            "paired_sensor": tachometer_id(1),
            "role": "case",
            "params": { "minimum": number(minimum_for(FANS[1].start)) },
            "calibration": measured(1),
            "pump_ruled_out": true,
        }),
    );
    controls.insert(
        output_id(2),
        json!({
            "name": "Gehäuse hinten",
            "paired_sensor": tachometer_id(2),
            "role": "case",
            "params": {},
            "pump_ruled_out": true,
        }),
    );
    controls.insert(
        output_id(3),
        json!({
            "name": "Pumpe",
            "paired_sensor": tachometer_id(3),
            "role": "pump",
            "params": { "minimum": PUMP_MINIMUM },
            "on_error": { "fixed": 100 },
        }),
    );
    Value::Object(controls)
}

/// The configuration as stored at [`REVISION`] (`initial_config`), as
/// `config.get` hands it out.
pub(crate) fn initial_config(words: &dyn Words) -> Value {
    let mut curves = preset_curves(words);
    curves.extend(own_curves());
    json!({
        "schema_version": 1,
        "revision": REVISION,
        "general": {
            "cycle_ms": 1000,
            "history_minutes": 60,
            "log_level": "warn",
            "event_log": true,
        },
        "sensors": {
            "custom": [{
                "type": "time_average",
                "id": CUSTOM_AVERAGE,
                "name": "CPU gemittelt",
                "sensor": PACKAGE,
                "window_s": 10,
            }],
        },
        "curves": curves,
        "controls": control_configs(),
        "profiles": PRESETS
            .iter()
            .map(|&preset| profile(preset, words.preset_name(preset)))
            .collect::<Vec<_>>(),
        "active_profile": "leise",
    })
}

/// The stored configuration for the made-up processor (`with_cpu`): on the
/// made-up AMD every curve and custom sensor that followed the package
/// follows Tctl instead, as a configuration made on that machine would. On
/// the Intels it is left as it is.
pub(super) fn with_cpu(stored: &mut Value, cpu: CpuWord) {
    if cpu != CpuWord::Amd {
        return;
    }
    let sensor = cpu_sensor(cpu);
    let moved = |items: &mut Value| {
        for item in items.as_array_mut().into_iter().flatten() {
            if item
                .get("sensor")
                .is_some_and(|followed| followed == PACKAGE)
            {
                item["sensor"] = json!(sensor);
            }
        }
    };
    if let Some(custom) = stored
        .get_mut("sensors")
        .and_then(|sensors| sensors.get_mut("custom"))
    {
        moved(custom);
    }
    if let Some(curves) = stored.get_mut("curves") {
        moved(curves);
    }
}

#[cfg(test)]
mod tests {
    //! `with_cpu`, and the shape of the stored configuration.

    use super::*;
    use crate::mock::machine::TCTL;
    use crate::words::Speech;

    /// The configuration the mock starts from holds to ADR-0193 as the
    /// service checks it - every curve names a profile there is, and a
    /// profile's outputs and mixes take its own curves only
    /// - as it starts, and with the falling curve of `--mock-curve=falling`.
    #[test]
    fn every_curve_has_a_profile_and_nothing_is_taken_across_profiles() {
        let start = initial_config(&*Speech::default());
        let mut falling = start.clone();
        crate::mock::curve::with_curve(&mut falling, true);
        for (what, config) in [("as it starts", start), ("with the falling curve", falling)] {
            let curves = config["curves"].as_array().expect("the curves");
            let profiles = config["profiles"].as_array().expect("the profiles");
            let owner_of = |id: &Value| {
                curves
                    .iter()
                    .find(|curve| curve["id"] == *id)
                    .map(|curve| curve["profile"].clone())
            };
            for curve in curves {
                assert!(
                    profiles
                        .iter()
                        .any(|profile| profile["id"] == curve["profile"]),
                    "{what}: {}",
                    curve["id"]
                );
                if curve["type"] == "mix" {
                    for input in curve["curves"].as_array().into_iter().flatten() {
                        assert_eq!(
                            owner_of(input).as_ref(),
                            Some(&curve["profile"]),
                            "{what}: {} takes {input}",
                            curve["id"]
                        );
                    }
                }
            }
            for profile in profiles {
                for (control, mode) in profile["assignments"].as_object().into_iter().flatten() {
                    if mode["mode"] == "curve" {
                        assert_eq!(
                            owner_of(&mode["curve"]).as_ref(),
                            Some(&profile["id"]),
                            "{what}: {} {control}",
                            profile["id"]
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn on_the_made_up_amd_every_curve_that_followed_the_package_follows_tctl() {
        let mut stored = initial_config(&*Speech::default());
        with_cpu(&mut stored, CpuWord::Amd);
        let text = stored.to_string();
        assert!(!text.contains(PACKAGE), "{text}");
        assert!(text.contains(TCTL));
        for cpu in [CpuWord::Intel, CpuWord::I9] {
            let mut left = initial_config(&*Speech::default());
            with_cpu(&mut left, cpu);
            assert_eq!(left, initial_config(&*Speech::default()));
        }
    }
}
