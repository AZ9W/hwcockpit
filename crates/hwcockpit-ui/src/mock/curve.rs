// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A stored curve that carries a warning, and what the made-up service
//! warns about (`--mock-curve=`, ADR-0039, ADR-0146), as
//! `--mock-curve=falling`.
//!
//! - `plain` - the made-up configuration, in which no curve falls.
//! - `falling` - one curve more, "Abluft · fallend": a graph on the board's
//!   sensor that turns its fan down as it gets warmer ([`falling`]), in the
//!   profile in force and assigned to nothing.
//!
//! **What the made-up service warns about** is one finding: `curve_falls`
//! for a graph whose duty is lower at a warmer point than at the cooler one
//! before it, once per curve ([`curve_warnings`]). `config.validate`
//! answers every warning of the document it is handed; `config.put` asks
//! about the warnings a document brings - those the stored configuration
//! does not carry already, the same warning being the same finding about
//! the same curve by its identifier and not by its place (ADR-0148,
//! [`brought_warnings`]) - and stores once the same document comes with
//! `accept_warnings`.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use serde_json::{Value, json};

use super::machine::SYSTIN;
use super::signals::number;

/// The curve `falling` stores (`FALLING`): 60 % at 30 °C and 30 % at 60 °C,
/// the wrong way round and well formed.
pub(crate) fn falling() -> Value {
    json!({
        "type": "graph",
        "id": "exhaust-falling",
        "name": "Abluft · fallend",
        "profile": "leise",
        "sensor": SYSTIN,
        "points": [[30, 60], [45, 45], [60, 30]],
        "hysteresis": { "celsius": 2, "ignore_at_limits": false },
    })
}

/// The configuration as the word asks for it stored.
pub(crate) fn with_curve(stored: &mut Value, falls: bool) {
    if falls && let Some(curves) = stored["curves"].as_array_mut() {
        curves.push(falling());
    }
}

/// A number as a sentence writes it: "30", "45.5".
fn said(value: f64) -> String {
    format!("{value}")
}

/// What the made-up service warns about in a document: every graph that falls
/// as it gets warmer, once, with the first pair of points that does.
pub(crate) fn curve_warnings(config: &Value) -> Vec<Value> {
    let mut found = Vec::new();
    let Some(curves) = config["curves"].as_array() else {
        return found;
    };
    for (at, curve) in curves.iter().enumerate() {
        if curve["type"] != "graph" {
            continue;
        }
        let mut sorted: Vec<(f64, f64)> = curve["points"]
            .as_array()
            .map(|points| {
                points
                    .iter()
                    .filter_map(|point| Some((point[0].as_f64()?, point[1].as_f64()?)))
                    .collect()
            })
            .unwrap_or_default();
        sorted.sort_by(|left, right| left.0.total_cmp(&right.0));
        for pair in sorted.windows(2) {
            let (cooler, hotter) = (pair[0], pair[1]);
            if hotter.1 < cooler.1 {
                let unit = curve["output"].as_str().unwrap_or("percent");
                let sign = if unit == "rpm" { "rpm" } else { "%" };
                found.push(json!({
                    "path": format!("curves[{at}].points"),
                    "message": format!(
                        "the curve falls as it gets hotter: {} {sign} at {} degrees Celsius, but {} {sign} at {}",
                        said(cooler.1),
                        said(cooler.0),
                        said(hotter.1),
                        said(hotter.0)
                    ),
                    "level": "warn",
                    "code": "curve_falls",
                    "params": { "cooler": number(cooler.1), "hotter": number(hotter.1), "unit": unit },
                }));
                break;
            }
        }
    }
    found
}

/// A finding's path with the curve it is about named by its identifier
/// (`by_curve`): `curves[3].points` becomes
/// `curves[id=exhaust-falling].points`.
fn by_curve(path: &str, config: &Value) -> String {
    let Some(rest) = path.strip_prefix("curves[") else {
        return path.to_owned();
    };
    let Some(close) = rest.find(']') else {
        return path.to_owned();
    };
    let curve = rest
        .get(..close)
        .and_then(|at| at.parse::<usize>().ok())
        .and_then(|at| config["curves"].get(at));
    match (curve, rest.get(close + 1..)) {
        (Some(curve), Some(after)) => format!(
            "curves[id={}]{after}",
            curve["id"].as_str().unwrap_or_default()
        ),
        _ => path.to_owned(),
    }
}

/// One warning as the thing it is compared by.
fn same_as(issue: &Value, config: &Value) -> String {
    json!([
        issue["code"],
        by_curve(issue["path"].as_str().unwrap_or_default(), config),
        issue["params"],
        issue["message"]
    ])
    .to_string()
}

/// The warnings a document brings: those it carries and the stored one does
/// not (`brought_warnings`, ADR-0146, ADR-0148).
pub(crate) fn brought_warnings(sent: &Value, stored: &Value) -> Vec<Value> {
    let standing: Vec<String> = curve_warnings(stored)
        .iter()
        .map(|issue| same_as(issue, stored))
        .collect();
    curve_warnings(sent)
        .into_iter()
        .filter(|issue| !standing.contains(&same_as(issue, sent)))
        .collect()
}

#[cfg(test)]
mod tests {
    //! What the made-up service warns about, what a document brings, the
    //! running check and storing.

    use super::*;
    use crate::mock::address::{Address, CurveWord, RightsWord};
    use crate::mock::config::initial_config;
    use crate::mock::machine::{PACKAGE, output_id};
    use crate::mock::service::MadeUp;
    use crate::words::Speech;

    fn config_with(curves: &[Value]) -> Value {
        json!({ "curves": curves })
    }

    /// The falling curve is warned about once, at its place, and a stored one
    /// is not brought again where it moved.
    #[test]
    fn a_falling_curve_is_warned_about_and_brought_once() {
        let stored = config_with(&[falling()]);
        let found = curve_warnings(&stored);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0]["path"], "curves[0].points");
        assert_eq!(found[0]["params"]["cooler"], 60);
        let other =
            json!({ "type": "flat", "id": "f", "name": "F", "profile": "leise", "percent": 50 });
        let moved = config_with(&[other, falling()]);
        assert_eq!(brought_warnings(&moved, &stored).len(), 0);
        let mut changed = falling();
        changed["points"] = json!([[30, 60], [60, 20]]);
        assert_eq!(brought_warnings(&config_with(&[changed]), &stored).len(), 1);
        let mut another = falling();
        another["id"] = json!("another");
        assert_eq!(brought_warnings(&config_with(&[another]), &stored).len(), 1);
    }

    /// A moment for the made-up service to start at.
    const AT: u64 = 1_791_788_760_000;

    /// Own thresholds inside every bound of the made-up machine (`OWN`).
    fn own() -> Value {
        json!({ "enter_celsius": 98, "exit_below_kelvin": 12, "hold_s": 20 })
    }

    /// The configuration the mock starts with.
    fn initial() -> Value {
        initial_config(&*Speech::default())
    }

    /// It with the falling curve stored ([`with_curve`]).
    fn stored_falling() -> Value {
        let mut stored = initial();
        with_curve(&mut stored, true);
        stored
    }

    /// A second graph that falls, with numbers of its own (`ALSO_FALLING`).
    fn also_falling() -> Value {
        json!({
            "profile": "p1",
            "type": "graph",
            "id": "intake-falling",
            "name": "Zuluft · fallend",
            "sensor": "lpc/nct6798d/temp/1",
            "points": [[25, 80], [50, 55], [70, 35]],
            "hysteresis": { "celsius": 2, "ignore_at_limits": false },
        })
    }

    /// The falling curve drawn again under another identifier
    /// (`DRAWN_AGAIN`).
    fn drawn_again() -> Value {
        let mut curve = falling();
        curve["id"] = json!("exhaust-drawn-again");
        curve
    }

    /// Where a curve stands in a document, as a finding's path names it
    /// (`points_of`).
    fn points_of(config: &Value, id: &str) -> String {
        let at = config["curves"]
            .as_array()
            .and_then(|curves| curves.iter().position(|curve| curve["id"] == id))
            .expect("the curve is there");
        format!("curves[{at}].points")
    }

    /// The document with `change` made to its list of curves.
    fn with_curves(config: &Value, change: impl FnOnce(&mut Vec<Value>)) -> Value {
        let mut next = config.clone();
        if let Some(curves) = next["curves"].as_array_mut() {
            change(curves);
        }
        next
    }

    /// A document with another curve standing where one of its curves stood
    /// (`in_place_of`).
    fn in_place_of(config: &Value, id: &str, other: &Value) -> Value {
        with_curves(config, |curves| {
            for curve in curves.iter_mut().filter(|curve| curve["id"] == id) {
                *curve = other.clone();
            }
        })
    }

    /// The falling curve with other points.
    fn with_points(config: &Value, points: &Value) -> Value {
        with_curves(config, |curves| {
            for curve in curves
                .iter_mut()
                .filter(|curve| curve["id"] == "exhaust-falling")
            {
                curve["points"] = points.clone();
            }
        })
    }

    /// What a second setup of the made-up machine is told (`SETUP_AGAIN`),
    /// handed to the real `with_setup`, which writes the curves in an order
    /// of its own (`presets.rs`).
    fn set_up_again(config: &Value) -> Value {
        use crate::presets::{Preset, SetupChoice, with_setup};
        let typed: hwcockpit_config::Config =
            serde_json::from_value(config.clone()).expect("a configuration");
        let choice = SetupChoice {
            preset: Preset::Leise,
            sensor: PACKAGE.to_owned(),
            case_sensor: SYSTIN.to_owned(),
            controls: vec![output_id(0), output_id(1), output_id(3)],
            pump_curve: true,
            names: std::collections::BTreeMap::new(),
            roles: std::collections::BTreeMap::new(),
        };
        serde_json::to_value(with_setup(&typed, &choice, &*Speech::default())).expect("a document")
    }

    /// The paths of findings.
    fn paths(issues: &[Value]) -> Vec<String> {
        issues
            .iter()
            .map(|issue| issue["path"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    /// "what the made-up service warns about": nothing in the configuration
    /// the mock starts with - so no other page of the mock is asked anything
    /// it was not asked before -, the falling curve at its points with the
    /// two duties, by the temperatures and not by the order the points are
    /// written in, and a graph in rpm in rpm.
    #[test]
    fn the_made_up_service_warns_about_a_curve_that_falls_and_nothing_else() {
        assert_eq!(curve_warnings(&initial()), Vec::<Value>::new());
        let plain = MadeUp::keeping(AT, &*Speech::default(), Address::default())
            .expect("the made-up service");
        assert_eq!(
            curve_warnings(&plain.config()["config"]),
            Vec::<Value>::new()
        );

        let stored = stored_falling();
        assert_eq!(
            curve_warnings(&stored),
            [json!({
                "path": points_of(&stored, "exhaust-falling"),
                "message": "the curve falls as it gets hotter: 60 % at 30 degrees Celsius, but 45 % at 45",
                "level": "warn",
                "code": "curve_falls",
                "params": { "cooler": 60, "hotter": 45, "unit": "percent" },
            })]
        );

        let backwards = json!({ "curves": [{
            "profile": "p1", "type": "graph", "id": "written-backwards",
            "name": "Rückwärts notiert", "sensor": "lpc/nct6798d/temp/1",
            "points": [[60, 70], [30, 20], [45, 40]],
            "hysteresis": { "celsius": 2, "ignore_at_limits": false },
        }] });
        assert_eq!(curve_warnings(&backwards), Vec::<Value>::new());

        let by_speed = json!({ "curves": [{
            "profile": "p1", "type": "graph", "id": "by-speed",
            "name": "Nach Drehzahl", "sensor": "lpc/nct6798d/temp/1", "output": "rpm",
            "points": [[30, 1200], [60, 800]],
            "hysteresis": { "celsius": 2, "ignore_at_limits": false },
        }] });
        assert_eq!(
            curve_warnings(&by_speed)
                .iter()
                .map(|issue| issue["params"].clone())
                .collect::<Vec<_>>(),
            [json!({ "cooler": 1200, "hotter": 800, "unit": "rpm" })]
        );
    }

    /// "what a document brings, held against the stored one": everything
    /// where nothing stored carries a warning; the second falling curve alone
    /// beside the stored one, at the place it has in the document sent; and
    /// nothing where the setup runs a second time and writes the curves in
    /// its own order (ADR-0148).
    #[test]
    fn a_document_brings_what_the_stored_one_does_not_carry() {
        let stored = stored_falling();
        assert_eq!(
            brought_warnings(&stored, &initial()),
            curve_warnings(&stored)
        );

        let beside = with_curves(&stored, |curves| curves.push(also_falling()));
        let brought = brought_warnings(&beside, &stored);
        assert_eq!(paths(&brought), [points_of(&beside, "intake-falling")]);
        assert_eq!(
            brought[0]["params"],
            json!({ "cooler": 80, "hotter": 55, "unit": "percent" })
        );

        let moved_up = with_curves(&stored, |curves| {
            curves.remove(0);
            curves.push(also_falling());
        });
        let last = moved_up["curves"].as_array().map_or(0, Vec::len) - 1;
        assert_eq!(
            brought_warnings(&moved_up, &stored),
            [json!({
                "path": format!("curves[{last}].points"),
                "message": "the curve falls as it gets hotter: 80 % at 25 degrees Celsius, but 55 % at 50",
                "level": "warn",
                "code": "curve_falls",
                "params": { "cooler": 80, "hotter": 55, "unit": "percent" },
            })]
        );

        let again = set_up_again(&stored);
        assert_eq!(points_of(&stored, "exhaust-falling"), "curves[15].points");
        assert_eq!(paths(&curve_warnings(&again)), ["curves[6].points"]);
        assert_eq!(points_of(&again, "exhaust-falling"), "curves[6].points");
        assert_eq!(brought_warnings(&again, &stored), Vec::<Value>::new());
    }

    /// The made-up service with the right to manage, with or without the
    /// falling curve stored.
    fn opened(curve: CurveWord) -> MadeUp {
        MadeUp::keeping(
            AT,
            &*Speech::default(),
            Address {
                rights: RightsWord::Manage,
                curve,
                ..Address::default()
            },
        )
        .expect("the made-up service")
    }

    /// What is stored.
    fn held(made: &MadeUp) -> Value {
        made.config()["config"].clone()
    }

    /// Asks the running check about a document, as the window's binding
    /// does (`config.validate`).
    fn checking(made: &mut MadeUp, config: &Value) -> Value {
        crate::mock::answer_by(
            made,
            AT,
            "config.validate",
            Some(json!({ "config": config })),
        )
        .expect("a verdict")
    }

    /// Sends a document, with the warnings accepted or without a word of
    /// them (`config.put`).
    fn putting(
        made: &mut MadeUp,
        config: &Value,
        accepted: bool,
    ) -> Result<Value, (String, Value)> {
        made.put(made.revision(), config.clone(), accepted, AT)
            .map_err(|refused| (refused.message, refused.data.unwrap_or_default()))
    }

    /// "the running check in the mock": every warning of the document it is
    /// handed, as the service's check answers - nothing in the configuration
    /// the mock starts with; the stored falling curve, which a store of the
    /// same document is not asked about; every falling curve of a draft,
    /// where the store asks about the second alone; a curve drawn falling
    /// without the parameter, and nothing stored by it; and nothing again
    /// once the curve no longer falls.
    #[test]
    fn the_running_check_names_every_warning_of_the_document() {
        let mut plain = opened(CurveWord::Plain);
        let start = held(&plain);
        assert_eq!(
            checking(&mut plain, &start),
            json!({ "ok": true, "issues": [] })
        );

        let mut made = opened(CurveWord::Falling);
        let config = held(&made);
        let revision = made.revision();
        let verdict = checking(&mut made, &config);
        assert_eq!(verdict["ok"], false);
        let found: Vec<(Value, Value, Value)> = verdict["issues"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|issue| {
                (
                    issue["code"].clone(),
                    issue["level"].clone(),
                    issue["path"].clone(),
                )
            })
            .collect();
        assert_eq!(
            found,
            [(
                json!("curve_falls"),
                json!("warn"),
                json!(points_of(&config, "exhaust-falling"))
            )]
        );
        assert_eq!(
            putting(&mut made, &config, false),
            Ok(json!({ "revision": revision + 1 }))
        );

        let mut made = opened(CurveWord::Falling);
        let config = held(&made);
        let draft = with_curves(&config, |curves| curves.push(also_falling()));
        let verdict = checking(&mut made, &draft);
        let issues = verdict["issues"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            paths(&issues),
            [
                points_of(&draft, "exhaust-falling"),
                points_of(&draft, "intake-falling")
            ]
        );
        let (_, asked) = putting(&mut made, &draft, false).expect_err("asked about");
        let issues = asked["issues"].as_array().cloned().unwrap_or_default();
        assert_eq!(paths(&issues), [points_of(&draft, "intake-falling")]);

        let mut plain = opened(CurveWord::Plain);
        let config = held(&plain);
        let revision = plain.revision();
        let drawn = with_curves(&config, |curves| curves.push(falling()));
        let verdict = checking(&mut plain, &drawn);
        assert_eq!(
            verdict["issues"]
                .as_array()
                .map(|issues| issues.iter().map(|issue| issue["code"].clone()).collect()),
            Some(vec![json!("curve_falls")])
        );
        assert_eq!(plain.revision(), revision);
        assert_eq!(held(&plain)["curves"], config["curves"]);

        let mut made = opened(CurveWord::Falling);
        let mended = with_points(&held(&made), &json!([[30, 30], [60, 60]]));
        assert_eq!(
            checking(&mut made, &mended),
            json!({ "ok": true, "issues": [] })
        );
    }

    /// "storing in the mock while a curve with a warning is
    /// stored": the curve held from the start and assigned to nothing; the
    /// unchanged document and a change that has nothing to do with it
    /// stored at once; a second falling curve asked about alone, nothing
    /// stored, and stored once accepted - and not asked about again.
    #[test]
    fn a_store_asks_only_about_the_warnings_it_brings() {
        let made = opened(CurveWord::Falling);
        let config = held(&made);
        assert!(
            config["curves"]
                .as_array()
                .is_some_and(|curves| curves.iter().any(|curve| curve["id"] == "exhaust-falling"))
        );
        for profile in config["profiles"].as_array().into_iter().flatten() {
            for mode in profile["assignments"].as_object().into_iter().flatten() {
                assert_ne!(mode.1["curve"], "exhaust-falling", "{}", profile["id"]);
            }
        }
        assert!(
            !held(&opened(CurveWord::Plain))["curves"]
                .as_array()
                .is_some_and(|curves| curves.iter().any(|curve| curve["id"] == "exhaust-falling"))
        );

        let mut made = opened(CurveWord::Falling);
        let config = held(&made);
        let revision = made.revision();
        assert_eq!(
            putting(&mut made, &config, false),
            Ok(json!({ "revision": revision + 1 }))
        );
        assert!(
            held(&made)["curves"]
                .to_string()
                .contains("exhaust-falling")
        );

        let mut made = opened(CurveWord::Falling);
        let mut next = held(&made);
        next["safety"] = json!({ "emergency": own() });
        let revision = made.revision();
        assert_eq!(
            putting(&mut made, &next, false),
            Ok(json!({ "revision": revision + 1 }))
        );
        assert_eq!(held(&made)["safety"], json!({ "emergency": own() }));
        let rule = &made.info(AT)["emergency"];
        assert_eq!(rule["basis"], "set");
        assert_eq!(rule["enter_celsius"].as_f64(), Some(98.0));

        let mut made = opened(CurveWord::Falling);
        let config = held(&made);
        let revision = made.revision();
        let next = with_curves(&config, |curves| curves.push(also_falling()));
        let (code, asked) = putting(&mut made, &next, false).expect_err("asked about");
        assert_eq!(code, "needs_confirmation");
        let found: Vec<(Value, Value, Value)> = asked["issues"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|issue| {
                (
                    issue["code"].clone(),
                    issue["level"].clone(),
                    issue["path"].clone(),
                )
            })
            .collect();
        assert_eq!(
            found,
            [(
                json!("curve_falls"),
                json!("warn"),
                json!(points_of(&next, "intake-falling"))
            )]
        );
        assert_eq!(made.revision(), revision);
        assert_eq!(held(&made)["curves"], config["curves"]);
        assert_eq!(
            putting(&mut made, &next, true),
            Ok(json!({ "revision": revision + 1 }))
        );
        assert!(held(&made)["curves"].to_string().contains("intake-falling"));
        let now_held = held(&made);
        assert_eq!(
            putting(&mut made, &now_held, false),
            Ok(json!({ "revision": revision + 2 }))
        );
    }

    /// the rest of "storing in the mock": a second setup stored at once
    /// although it moves the stored curve, and not asked about after; another
    /// curve put where the stored one stood, and the stored one with its
    /// points changed, asked about; what is wrong refused before anything is
    /// asked, accepted or not; a curve drawn falling without the parameter
    /// asked about as well; and an import not judged at all - where the
    /// service would ask (ADR-0146).
    #[test]
    fn a_store_asks_by_the_curve_and_not_by_its_place() {
        let mut made = opened(CurveWord::Falling);
        let config = held(&made);
        let revision = made.revision();
        let again = set_up_again(&config);
        assert_ne!(
            points_of(&again, "exhaust-falling"),
            points_of(&config, "exhaust-falling")
        );
        assert_eq!(
            putting(&mut made, &again, false),
            Ok(json!({ "revision": revision + 1 }))
        );
        assert_eq!(
            points_of(&held(&made), "exhaust-falling"),
            points_of(&again, "exhaust-falling")
        );
        let now_held = held(&made);
        assert_eq!(
            putting(&mut made, &now_held, false),
            Ok(json!({ "revision": revision + 2 }))
        );

        let mut made = opened(CurveWord::Falling);
        let config = held(&made);
        let revision = made.revision();
        let next = in_place_of(&config, "exhaust-falling", &drawn_again());
        let (code, asked) = putting(&mut made, &next, false).expect_err("asked about");
        assert_eq!(code, "needs_confirmation");
        let found: Vec<(Value, Value, Value)> = asked["issues"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|issue| {
                (
                    issue["code"].clone(),
                    issue["path"].clone(),
                    issue["params"].clone(),
                )
            })
            .collect();
        assert_eq!(
            found,
            [(
                json!("curve_falls"),
                json!(points_of(&config, "exhaust-falling")),
                json!({ "cooler": 60, "hotter": 45, "unit": "percent" })
            )]
        );
        assert_eq!(made.revision(), revision);

        let mut made = opened(CurveWord::Falling);
        let next = with_points(&held(&made), &json!([[30, 70], [60, 30]]));
        let (code, asked) = putting(&mut made, &next, false).expect_err("asked about");
        assert_eq!(code, "needs_confirmation");
        let found: Vec<(Value, Value)> = asked["issues"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|issue| (issue["path"].clone(), issue["params"].clone()))
            .collect();
        assert_eq!(
            found,
            [(
                json!(points_of(&next, "exhaust-falling")),
                json!({ "cooler": 70, "hotter": 30, "unit": "percent" })
            )]
        );

        let mut made = opened(CurveWord::Falling);
        let mut wild = held(&made);
        let mut set = own();
        set["enter_celsius"] = json!(120);
        wild["safety"] = json!({ "emergency": set });
        for accepted in [false, true] {
            let (code, _) = putting(&mut made, &wild, accepted).expect_err("out of its bounds");
            assert_eq!(code, "validation_failed", "{accepted}");
        }

        let mut plain = opened(CurveWord::Plain);
        let config = held(&plain);
        let revision = plain.revision();
        assert_eq!(
            putting(&mut plain, &config, false),
            Ok(json!({ "revision": revision + 1 }))
        );
        let drawn = with_curves(&config, |curves| curves.push(falling()));
        let (code, _) = putting(&mut plain, &drawn, false).expect_err("asked about");
        assert_eq!(code, "needs_confirmation");
        assert_eq!(
            putting(&mut plain, &drawn, true),
            Ok(json!({ "revision": revision + 2 }))
        );

        let mut plain = opened(CurveWord::Plain);
        let revision = plain.revision();
        let file = with_curves(&held(&plain), |curves| curves.push(falling()));
        assert_eq!(
            plain.import(revision, file, AT).ok(),
            Some(json!({ "revision": revision + 1 }))
        );
    }
}
