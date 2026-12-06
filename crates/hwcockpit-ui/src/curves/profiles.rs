// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Profiles created, renamed and deleted in the draft (ADR-0192).
//!
//! Plain functions on a document; the store calls them as steps of its
//! draft (`Curves::add_profile`, `rename_profile`, `remove_profile`), so
//! Ctrl+Z, "Verwerfen" and "Übernehmen" apply as to every other change.
//!
//! **The identifier is made from the name once** and kept through a rename:
//! the tray switches by it, every curve names its profile by it (ADR-0193),
//! and `active_profile` holds it. Folded as a curve's is ([`slug`]), and
//! numbered on where the draft or what is stored has it.
//!
//! **Names are unique**, compared without case and without the spaces at
//! either end: "Leise" and "leise " in one menu could not be told apart.

use std::collections::BTreeMap;

use hwcockpit_config::{Config, CurveDef, Mode, Profile};

use super::making::{MAX_ID, SUFFIX_ROOM, fresh, slug};

/// Most profiles one configuration may hold (`MAX_PROFILES` in
/// `validate.rs`).
pub(crate) const MAX_PROFILES: usize = 32;

/// The longest name the service takes (`MAX_NAME` in `validate.rs`).
pub(crate) const MAX_PROFILE_NAME: usize = MAX_ID;

/// Why a name is not taken (`NameRefusal`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NameRefusal {
    Empty,
    TooLong,
    Taken,
}

impl NameRefusal {
    /// The code the catalogue words it by.
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::TooLong => "too_long",
            Self::Taken => "taken",
        }
    }
}

/// Why a profile cannot be deleted (`DeleteRefusal`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeleteRefusal {
    /// It runs (ADR-0192): deleting moves no fan.
    Running,
    /// It is the last (ADR-0192, D): without a profile the service controls
    /// nothing.
    Last,
}

/// Why `name` cannot be a profile's name in `config`, or nothing;
/// `except` is the profile being renamed, whose own name is
/// no clash.
pub(crate) fn name_refusal(
    config: Option<&Config>,
    name: &str,
    except: Option<&str>,
) -> Option<NameRefusal> {
    let wanted = name.trim();
    if wanted.is_empty() {
        return Some(NameRefusal::Empty);
    }
    if wanted.chars().count() > MAX_PROFILE_NAME {
        return Some(NameRefusal::TooLong);
    }
    let folded = wanted.to_lowercase();
    let clash = config.is_some_and(|config| {
        config.profiles.iter().any(|profile| {
            Some(profile.id.as_str()) != except && profile.name.trim().to_lowercase() == folded
        })
    });
    clash.then_some(NameRefusal::Taken)
}

/// The identifier a new profile of that name gets: folded, and
/// numbered on where `taken` has it already.
pub(crate) fn profile_id(name: &str, taken: &[&str]) -> String {
    fresh(
        &slug(name.trim(), "profile", MAX_ID - SUFFIX_ROOM),
        taken,
        "-",
    )
}

/// Why a profile cannot be deleted from `config`, or nothing:
/// the running one first, the reason somebody can act on.
pub(crate) fn delete_refusal(config: Option<&Config>, id: &str) -> Option<DeleteRefusal> {
    let config = config?;
    if config.active_profile.as_deref() == Some(id) {
        return Some(DeleteRefusal::Running);
    }
    (config.profiles.len() <= 1).then_some(DeleteRefusal::Last)
}

/// The document with a new profile at the end: a copy of
/// `from`, or an empty one - every output with its board - where `from` is
/// none (ADR-0192). A copy takes copies of `from`'s curves along, each
/// under an identifier of its own, and its outputs and mixes follow those
/// (ADR-0193); the copies keep their names.
pub(crate) fn with_profile(config: &Config, id: &str, name: &str, from: Option<&str>) -> Config {
    let mut next = config.clone();
    let Some(source) = from.and_then(|from| config.profiles.iter().find(|each| each.id == from))
    else {
        next.profiles.push(Profile {
            id: id.to_owned(),
            name: name.trim().to_owned(),
            assignments: BTreeMap::new(),
        });
        return next;
    };
    let mut taken: Vec<String> = config
        .curves
        .iter()
        .map(|curve| curve.id().to_owned())
        .collect();
    let mut renamed: BTreeMap<String, String> = BTreeMap::new();
    for curve in config
        .curves
        .iter()
        .filter(|curve| curve.profile() == source.id)
    {
        let borrowed: Vec<&str> = taken.iter().map(String::as_str).collect();
        let copy = fresh(
            &slug(
                &format!("{}-{id}", curve.id()),
                "curve",
                MAX_ID - SUFFIX_ROOM,
            ),
            &borrowed,
            "-",
        );
        taken.push(copy.clone());
        renamed.insert(curve.id().to_owned(), copy);
    }
    let follow = |curve: &str| {
        renamed
            .get(curve)
            .cloned()
            .unwrap_or_else(|| curve.to_owned())
    };
    let copies: Vec<CurveDef> = config
        .curves
        .iter()
        .filter(|curve| curve.profile() == source.id)
        .map(|curve| {
            let mut copy = curve.clone();
            copy.set_id(follow(curve.id()));
            copy.set_profile(id);
            if let CurveDef::Mix { curves, .. } = &mut copy {
                for input in curves.iter_mut() {
                    *input = follow(input);
                }
            }
            copy
        })
        .collect();
    let assignments = source
        .assignments
        .iter()
        .map(|(control, mode)| {
            let mode = match mode {
                Mode::Curve { curve } => Mode::Curve {
                    curve: follow(curve),
                },
                other => other.clone(),
            };
            (control.clone(), mode)
        })
        .collect();
    next.curves.extend(copies);
    next.profiles.push(Profile {
        id: id.to_owned(),
        name: name.trim().to_owned(),
        assignments,
    });
    next
}

/// The document with one profile called something else; its identifier
/// stays.
pub(crate) fn with_profile_name(config: &Config, id: &str, name: &str) -> Config {
    let mut next = config.clone();
    for profile in next.profiles.iter_mut().filter(|each| each.id == id) {
        name.trim().clone_into(&mut profile.name);
    }
    next
}

/// The document without one profile, and without its curves: a curve
/// belongs to one profile and goes with it
/// (ADR-0193).
pub(crate) fn without_profile(config: &Config, id: &str) -> Config {
    let mut next = config.clone();
    next.curves.retain(|curve| curve.profile() != id);
    next.profiles.retain(|profile| profile.id != id);
    next
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::curves::steps::{What, step_of};

    const CPU: &str = "lpc/nct6798d/pwm/0";
    const CASE: &str = "lpc/nct6798d/pwm/1";

    fn config() -> Config {
        let mut config = crate::curves::editor::tests::config();
        config.profiles = serde_json::from_value(json!([
            { "id": "leise", "name": "Leise",
              "assignments": { CPU: { "mode": "manual", "percent": 30 } } },
            { "id": "leistung", "name": "Leistung",
              "assignments": { CPU: { "mode": "manual", "percent": 90 } } },
        ]))
        .expect("profiles");
        config.active_profile = Some("leise".to_owned());
        config
    }

    #[test]
    fn a_name_is_refused_empty_too_long_or_taken_without_regard_to_case() {
        let config = config();
        let refused = |name: &str, except| name_refusal(Some(&config), name, except);
        assert_eq!(refused("  ", None), Some(NameRefusal::Empty));
        assert_eq!(refused(&"x".repeat(65), None), Some(NameRefusal::TooLong));
        assert_eq!(refused(&"x".repeat(64), None), None);
        assert_eq!(refused(" LEISE ", None), Some(NameRefusal::Taken));
        assert_eq!(refused("Nacht", None), None);
        // No clash with the profile's own name, when it is renamed.
        assert_eq!(refused("leise", Some("leise")), None);
        assert_eq!(refused("Leise", Some("leistung")), Some(NameRefusal::Taken));
    }

    #[test]
    fn an_identifier_is_folded_once_and_stays_through_a_rename() {
        assert_eq!(profile_id("Nacht & Ruhe", &[]), "nacht-ruhe");
        assert_eq!(profile_id("Lüfter größer", &[]), "luefter-groesser");
        assert_eq!(profile_id("Leise", &["leise"]), "leise-2");
        assert_eq!(profile_id("!!!", &[]), "profile");
        let renamed = with_profile_name(&config(), "leistung", " Spiel ");
        assert_eq!(renamed.profiles[1].id, "leistung");
        assert_eq!(renamed.profiles[1].name, "Spiel");
        assert_eq!(
            renamed.profiles[1].assignments,
            config().profiles[1].assignments
        );
    }

    #[test]
    fn a_new_profile_copies_the_assignments_of_the_one_chosen_or_has_none() {
        let copied = with_profile(&config(), "nacht", "Nacht", Some("leistung"));
        let made = copied.profiles.last().expect("made");
        assert_eq!((made.id.as_str(), made.name.as_str()), ("nacht", "Nacht"));
        assert_eq!(made.assignments, config().profiles[1].assignments);
        let empty = with_profile(&config(), "leer", "Leer", None);
        assert!(empty.profiles.last().expect("made").assignments.is_empty());
    }

    /// ADR-0193: a copy takes copies of its curves along, under identifiers
    /// of their own, and a profile deleted takes its curves with it.
    #[test]
    fn a_profile_s_curves_go_with_a_copy_and_with_a_deletion() {
        let mut owning = config();
        owning.curves = serde_json::from_value(json!([
            { "type": "flat", "id": "cpu", "name": "CPU", "profile": "leise", "percent": 40 },
            { "type": "flat", "id": "floor", "name": "FLOOR", "profile": "leise", "percent": 40 },
            { "type": "mix", "id": "both", "name": "Beide", "profile": "leise",
              "operation": "max", "curves": ["cpu", "floor"] },
            { "type": "flat", "id": "loud", "name": "LOUD", "profile": "leistung", "percent": 40 },
        ]))
        .expect("curves");
        owning.profiles = serde_json::from_value(json!([
            { "id": "leise", "name": "Leise", "assignments": {
                CPU: { "mode": "curve", "curve": "cpu" },
                CASE: { "mode": "curve", "curve": "both" } } },
            { "id": "leistung", "name": "Leistung", "assignments": {
                CPU: { "mode": "curve", "curve": "loud" } } },
        ]))
        .expect("profiles");
        let copied = with_profile(&owning, "nacht", "Nacht", Some("leise"));
        let theirs: Vec<(&str, &str)> = copied
            .curves
            .iter()
            .filter(|curve| curve.profile() == "nacht")
            .map(|curve| (curve.id(), curve.name()))
            .collect();
        assert_eq!(
            theirs,
            [
                ("cpu-nacht", "CPU"),
                ("floor-nacht", "FLOOR"),
                ("both-nacht", "Beide")
            ]
        );
        let mix = copied
            .curves
            .iter()
            .find(|curve| curve.id() == "both-nacht")
            .expect("the mix");
        assert_eq!(mix.inputs(), ["cpu-nacht", "floor-nacht"]);
        let made = copied.profiles.last().expect("made");
        assert_eq!(
            made.assignments.get(CPU),
            Some(&Mode::Curve {
                curve: "cpu-nacht".to_owned()
            })
        );
        assert_eq!(
            made.assignments.get(CASE),
            Some(&Mode::Curve {
                curve: "both-nacht".to_owned()
            })
        );
        assert_eq!(copied.curves[..4], owning.curves[..]);
        let step = step_of(&owning, &copied, None);
        assert_eq!(
            (step.what, step.name.as_deref()),
            (What::ProfileAdded, Some("Nacht"))
        );

        let left = without_profile(&owning, "leistung");
        let ids: Vec<&str> = left.curves.iter().map(CurveDef::id).collect();
        assert_eq!(ids, ["cpu", "floor", "both"]);
        assert_eq!(step_of(&owning, &left, None).what, What::ProfileRemoved);
    }

    #[test]
    fn the_running_profile_and_the_last_are_kept() {
        let config = config();
        assert_eq!(
            delete_refusal(Some(&config), "leise"),
            Some(DeleteRefusal::Running)
        );
        assert_eq!(delete_refusal(Some(&config), "leistung"), None);
        let mut alone = without_profile(&config, "leistung");
        alone.active_profile = None;
        assert_eq!(
            delete_refusal(Some(&alone), "leise"),
            Some(DeleteRefusal::Last)
        );
    }

    #[test]
    fn each_is_a_step_of_its_own_on_the_undo_stack() {
        let config = config();
        let what = |next: &Config| step_of(&config, next, None).what;
        assert_eq!(
            what(&with_profile(&config, "nacht", "Nacht", None)),
            What::ProfileAdded
        );
        assert_eq!(
            what(&with_profile_name(&config, "leistung", "Spiel")),
            What::ProfileRenamed
        );
        assert_eq!(
            what(&without_profile(&config, "leistung")),
            What::ProfileRemoved
        );
    }
}
