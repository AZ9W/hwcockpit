// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The emergency rule's thresholds as the made-up service judges and follows
//! them (ADR-0142): the half that is about what somebody set. What the rule
//! does by itself and the bounds are `machine.rs`'s (`rule`), and the made-up
//! service describes the rule with what is stored from the next ask on
//! (`MadeUp::info`).
//!
//! What this judges is what the service judges, in the service's words: an
//! entry outside this machine's bounds, a distance or a hold outside
//! theirs, each as `out_of_range` at its path with both bounds - enough for
//! the settings page's card to be used end to end.

use serde_json::{Value, json};

use super::machine::LIMIT;

/// The bounds the thresholds may be set within: 60 to the limit for the
/// entry, 5 to 30 K below it for the exit, up to 60 s of hold.
const ENTER_MIN: f64 = 60.0;
const EXIT_BELOW_MIN: f64 = 5.0;
const EXIT_BELOW_MAX: f64 = 30.0;
const HOLD_MAX: f64 = 60.0;

/// The three numbers of thresholds somebody set, as the configuration holds
/// them; nothing where the section holds none or not all three.
fn numbers(set: &Value) -> Option<(f64, f64, f64)> {
    Some((
        set.get("enter_celsius")?.as_f64()?,
        set.get("exit_below_kelvin")?.as_f64()?,
        set.get("hold_s")?.as_f64()?,
    ))
}

/// One number held to its bounds, as the service's finding says it
/// (`out_of_range`).
fn out_of_range(path: &str, found: f64, min: f64, max: f64, unit: &str) -> Option<Value> {
    (found < min || found > max).then(|| {
        json!({
            "path": path,
            "message": format!("must be between {min} and {max} - found {found}"),
            "level": "deny",
            "code": "out_of_range",
            "params": { "min": min, "max": max, "found": found, "unit": unit },
        })
    })
}

/// What the service finds wrong with thresholds somebody set: each of the
/// three held to its bounds, refused and not clamped.
pub(super) fn threshold_issues(set: &Value) -> Vec<Value> {
    let Some((enter, below, hold)) = numbers(set) else {
        return Vec::new();
    };
    #[expect(clippy::cast_precision_loss, reason = "the limit is a temperature")]
    let limit = LIMIT as f64;
    [
        out_of_range(
            "safety.emergency.enter_celsius",
            enter,
            ENTER_MIN,
            limit,
            "celsius",
        ),
        out_of_range(
            "safety.emergency.exit_below_kelvin",
            below,
            EXIT_BELOW_MIN,
            EXIT_BELOW_MAX,
            "kelvin",
        ),
        out_of_range("safety.emergency.hold_s", hold, 0.0, HOLD_MAX, "seconds"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The thresholds as the service's line about a change names them: `auto`,
/// or the entry, the distance and the hold with strokes between
/// (`thresholds_word`).
pub(super) fn thresholds_word(set: Option<&Value>) -> String {
    match set.and_then(numbers) {
        Some((enter, below, hold)) => format!("{enter}/{below}/{hold}"),
        None => "auto".to_owned(),
    }
}

/// The rule as `system.info` describes it, with what is stored: the three
/// numbers in force with the basis `set` where something is set and this
/// machine can follow it, the rule by itself otherwise - followed by nobody
/// rather than clamped (`followed`).
pub(super) fn with_set(rule: &mut Value, set: Option<&Value>) {
    let Some(set) = set else {
        return;
    };
    let Some((enter, below, hold)) = numbers(set) else {
        return;
    };
    if !threshold_issues(set).is_empty() {
        return;
    }
    rule["enter_celsius"] = json!(enter);
    rule["exit_celsius"] = json!(enter - below);
    rule["hold_s"] = json!(hold);
    rule["basis"] = json!("set");
}

/// The graphics cards' and the drives' own emergency rules as the made-up
/// service describes them (`emergency_devices`, ADR-0253), from what it
/// says of its graphics and its drives - by the service's rule
/// (`for_devices` in `crates/hwcockpitd/src/emergency.rs`): a card at its
/// throttling point, its highest less ten, or 85; a drive at its warning
/// temperature, or 55 for a hard disk and 70 for a drive that does not
/// spin; out ten under, after ten seconds. The graphics in a processor get
/// none, nor does a drive whose medium can be taken out - the made-up card
/// reader -, which has no temperature (decided on 2026-11-21).
pub(super) fn devices(graphics: &Value, drives: &Value) -> Value {
    let rule = |source: &str, device: &str, name: &str, enter: f64, basis: &str| {
        json!({
            "source": source, "device": device, "name": name,
            "enter_celsius": enter, "exit_celsius": enter - 10.0, "hold_s": 10.0,
            "basis": basis,
        })
    };
    let reported = |value: &Value| value.as_f64().filter(|celsius| *celsius > 0.0);
    let mut rules = Vec::new();
    for card in graphics.as_array().into_iter().flatten() {
        let Some(source) = card["sensors"]["temperature"].as_str() else {
            continue;
        };
        if card["integrated"].as_bool() == Some(true) {
            continue;
        }
        let (enter, basis) = match (
            reported(&card["throttle_celsius"]),
            reported(&card["highest_celsius"]),
        ) {
            (Some(throttle), _) => (throttle, "throttle"),
            (None, Some(highest)) => (highest - 10.0, "below_highest"),
            (None, None) => (85.0, "assumed"),
        };
        let name = card["name"].as_str().unwrap_or_default();
        rules.push(rule(source, "graphics", name, enter, basis));
    }
    for drive in drives["drives"].as_array().into_iter().flatten() {
        let Some(prefix) = drive["prefix"].as_str() else {
            continue;
        };
        if drive["removable"].as_bool() == Some(true) {
            continue;
        }
        let solid = drive["bus"] == "nvme" || drive["spins"].as_bool() == Some(false);
        let (enter, basis) = match (reported(&drive["warning"]), solid) {
            (Some(warning), _) => (warning, "warning"),
            (None, true) => (70.0, "assumed"),
            (None, false) => (55.0, "assumed"),
        };
        let device = if solid { "solid_state" } else { "hard_disk" };
        let name = drive["model"].as_str().unwrap_or_default();
        let source = format!("{prefix}/temp/composite");
        rules.push(rule(&source, device, name, enter, basis));
    }
    Value::Array(rules)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR-0253 as the made-up service describes it: the card at its
    /// throttling point, the NVMe drive at its warning temperature, a hard
    /// disk without one at 55 and a drive that does not spin at 70; the
    /// graphics in a processor and the card reader, whose medium can be
    /// taken out, without a rule (decided on 2026-11-21).
    #[test]
    fn the_devices_rules_are_described_as_the_service_describes_them() {
        let graphics = json!([
            { "name": "HD", "integrated": true, "sensors": { "temperature": "gpu/intel/0/temp/core" } },
            { "name": "Card", "integrated": false, "throttle_celsius": 83, "highest_celsius": 92,
              "sensors": { "temperature": "gpu/nvidia/0/temp/core" } },
        ]);
        let drives = json!({ "drives": [
            { "prefix": "storage/0", "model": "SSD", "bus": "nvme", "spins": false, "warning": 85 },
            { "prefix": "storage/1", "model": "HDD", "bus": "ata", "spins": true },
            { "prefix": "storage/2", "model": "Reader", "bus": "usb", "removable": true },
            { "prefix": "storage/3", "model": "SATA SSD", "bus": "ata", "spins": false },
        ] });
        let rules = devices(&graphics, &drives);
        let said: Vec<(&str, f64, &str)> = rules
            .as_array()
            .expect("a list")
            .iter()
            .map(|rule| {
                (
                    rule["source"].as_str().expect("a source"),
                    rule["enter_celsius"].as_f64().expect("an entry"),
                    rule["basis"].as_str().expect("a basis"),
                )
            })
            .collect();
        assert_eq!(
            said,
            [
                ("gpu/nvidia/0/temp/core", 83.0, "throttle"),
                ("storage/0/temp/composite", 85.0, "warning"),
                ("storage/1/temp/composite", 55.0, "assumed"),
                ("storage/3/temp/composite", 70.0, "assumed"),
            ]
        );
    }

    /// The service's findings, its word for a change, and the rule it
    /// describes with what is stored.
    #[test]
    fn the_thresholds_are_judged_named_and_followed_as_the_service_does() {
        let fits = json!({ "enter_celsius": 100, "exit_below_kelvin": 12, "hold_s": 5 });
        assert_eq!(threshold_issues(&fits), Vec::<Value>::new());
        assert_eq!(thresholds_word(Some(&fits)), "100/12/5");
        assert_eq!(thresholds_word(None), "auto");
        let wrong = json!({ "enter_celsius": 130, "exit_below_kelvin": 2, "hold_s": 90 });
        let issues = threshold_issues(&wrong);
        assert_eq!(issues.len(), 3);
        assert_eq!(issues[0]["path"], "safety.emergency.enter_celsius");
        assert_eq!(issues[0]["params"]["max"], 110.0);
        assert_eq!(issues[1]["params"]["unit"], "kelvin");
        assert_eq!(issues[2]["params"]["found"], 90.0);
        let mut rule = json!({ "enter_celsius": 105, "exit_celsius": 95, "hold_s": 10, "basis": "near_limit" });
        with_set(&mut rule, Some(&wrong));
        assert_eq!(rule["basis"], "near_limit");
        with_set(&mut rule, Some(&fits));
        assert_eq!(rule["basis"], "set");
        assert_eq!(rule["exit_celsius"], 88.0);
    }
}
