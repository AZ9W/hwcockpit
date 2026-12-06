// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Curves copied into a profile and deleted from one, and the changes a draft
//! holds (ADR-0193).
//!
//! Every curve belongs to exactly one profile: its outputs follow it there,
//! a mix of the same profile may take it, and no other profile sees it. So a
//! curve is never shared, it is copied, and deleting it touches its own
//! profile alone. Plain functions on a document; the store calls them as
//! steps of its draft (`Curves::copy_to`, `Curves::remove`).

use std::collections::{BTreeMap, BTreeSet};

use hwcockpit_config::{Config, CurveDef, Mode, Profile};

use super::making::{MAX_ID, SUFFIX_ROOM, fresh, slug};
use super::names::free_name;

/// The curves of one profile, in the order of the document.
pub(crate) fn curves_in<'a>(
    config: Option<&'a Config>,
    profile: Option<&str>,
) -> Vec<&'a CurveDef> {
    config.map_or_else(Vec::new, |config| {
        config
            .curves
            .iter()
            .filter(|curve| Some(curve.profile()) == profile)
            .collect()
    })
}

/// The document with a copy of one curve in another profile, and the
/// copy's identifier; nothing where the curve or the profile is not in it.
///
/// **The curve alone** (ADR-0193): which fans follow the copy is chosen
/// afterwards, in the profile it went to. A combination brings copies of its
/// inputs along, each named and numbered as the copy is. **Its name is kept**,
/// with " (2)" where the profile has it already ([`free_name`]); the identifier
/// is made from the name and numbered against the draft and against what is
/// `stored`. The copies stand after the last curve of the profile they went to.
pub(crate) fn with_curve_copy(
    config: &Config,
    id: &str,
    profile: &str,
    stored: &[String],
) -> Option<(Config, String)> {
    let original = config.curves.iter().find(|curve| curve.id() == id)?;
    if !config.profiles.iter().any(|each| each.id == profile) {
        return None;
    }
    let mut taken: Vec<String> = config
        .curves
        .iter()
        .map(|curve| curve.id().to_owned())
        .chain(stored.iter().cloned())
        .collect();
    let mut names: Vec<String> = curves_in(Some(config), Some(profile))
        .iter()
        .map(|curve| curve.name().to_owned())
        .collect();
    let mut made: BTreeMap<String, String> = BTreeMap::new();
    let mut copies: Vec<CurveDef> = Vec::new();
    let copy_id = copy_into(
        config,
        original,
        profile,
        &mut taken,
        &mut names,
        &mut made,
        &mut copies,
    );
    let last = config
        .curves
        .iter()
        .rposition(|curve| curve.profile() == profile);
    let at = last.map_or(config.curves.len(), |last| last + 1);
    let mut next = config.clone();
    next.curves.splice(at..at, copies);
    Some((next, copy_id))
}

/// One curve copied into `profile` for [`with_curve_copy`], a combination's
/// inputs first, so that the list reads the way the mix does; says the
/// copy's identifier. A curve copied once is not copied again.
fn copy_into(
    config: &Config,
    curve: &CurveDef,
    profile: &str,
    taken: &mut Vec<String>,
    names: &mut Vec<String>,
    made: &mut BTreeMap<String, String>,
    copies: &mut Vec<CurveDef>,
) -> String {
    if let Some(already) = made.get(curve.id()) {
        return already.clone();
    }
    let name = free_name(curve.name(), names.as_slice());
    names.push(name.clone());
    let borrowed: Vec<&str> = taken.iter().map(String::as_str).collect();
    let copy_id = fresh(&slug(&name, "curve", MAX_ID - SUFFIX_ROOM), &borrowed, "-");
    taken.push(copy_id.clone());
    made.insert(curve.id().to_owned(), copy_id.clone());
    let mut cloned = curve.clone();
    cloned.set_id(copy_id.clone());
    cloned.set_name(name);
    cloned.set_profile(profile);
    if let CurveDef::Mix { curves, .. } = &mut cloned {
        let inputs: Vec<String> = curves
            .iter()
            .map(|input| {
                config
                    .curves
                    .iter()
                    .find(|each| each.id() == input)
                    .map_or_else(
                        || input.clone(),
                        |source| copy_into(config, source, profile, taken, names, made, copies),
                    )
            })
            .collect();
        *curves = inputs;
    }
    copies.push(cloned);
    copy_id
}

/// A profile's assignments with one output handed back to its board,
/// written as the stored profile has it (`released`, ADR-0190): `auto`
/// where it names the output, no entry where it does not - so that adding an
/// output and taking it off again leaves no trace.
pub(crate) fn released(
    assignments: &BTreeMap<String, Mode>,
    control: &str,
    stored: Option<&Profile>,
) -> BTreeMap<String, Mode> {
    let mut next = assignments.clone();
    if stored.is_some_and(|stored| stored.assignments.contains_key(control)) {
        next.insert(control.to_owned(), Mode::Auto);
    } else {
        next.remove(control);
    }
    next
}

/// The document without one curve, its fans handed back to their board in its
/// profile (ADR-0193); `saved` is what is stored, for how each fan is handed
/// back. The store refuses a curve a mix takes before it gets here.
pub(crate) fn without_curve(config: &Config, id: &str, saved: Option<&Config>) -> Config {
    let mut next = config.clone();
    next.curves.retain(|curve| curve.id() != id);
    for profile in &mut next.profiles {
        let fans = fans_in(Some(config), Some(&profile.id), id);
        if fans.is_empty() {
            continue;
        }
        let stored =
            saved.and_then(|saved| saved.profiles.iter().find(|each| each.id == profile.id));
        for fan in fans {
            profile.assignments = released(&profile.assignments, &fan, stored);
        }
    }
    next
}

/// The mix curves that take a curve as an input: the line
/// under a curve's settings that names them, and why a curve cannot be
/// deleted.
pub(crate) fn mixes_taking<'a>(config: Option<&'a Config>, id: &str) -> Vec<&'a CurveDef> {
    config.map_or_else(Vec::new, |config| {
        config
            .curves
            .iter()
            .filter(|curve| curve.id() != id && curve.inputs().iter().any(|input| input == id))
            .collect()
    })
}

/// The outputs that follow a curve in one profile, by identifier, in its
/// order: the assignments' order, which the configuration keeps
/// sorted by identifier.
pub(crate) fn fans_in(config: Option<&Config>, profile: Option<&str>, curve: &str) -> Vec<String> {
    config
        .and_then(|config| {
            config
                .profiles
                .iter()
                .find(|each| Some(each.id.as_str()) == profile)
        })
        .map_or_else(Vec::new, |profile| {
            profile
                .assignments
                .iter()
                .filter(|(_, mode)| matches!(mode, Mode::Curve { curve: followed } if followed == curve))
                .map(|(control, _)| control.clone())
                .collect()
        })
}

/// How many changes a draft holds against what is stored, for the bar over the
/// page (ADR-0193): counted by what a person changed, at least one where the
/// two differ at all.
#[expect(
    clippy::too_many_lines,
    reason = "the profiles, the curves, the custom sensors, the outputs and the rest, in turn"
)]
pub(crate) fn change_count(saved: Option<&Config>, draft: Option<&Config>) -> usize {
    let (Some(saved), Some(draft)) = (saved, draft) else {
        return 0;
    };
    if saved == draft {
        return 0;
    }
    let mut count = 0;
    let before: BTreeMap<&str, _> = saved
        .profiles
        .iter()
        .map(|each| (each.id.as_str(), each))
        .collect();
    let after: BTreeSet<&str> = draft.profiles.iter().map(|each| each.id.as_str()).collect();
    let mut come_or_gone: BTreeSet<&str> = BTreeSet::new();
    let auto = Mode::Auto;
    for profile in &draft.profiles {
        let Some(old) = before.get(profile.id.as_str()) else {
            come_or_gone.insert(&profile.id);
            count += 1;
            continue;
        };
        if old.name != profile.name {
            count += 1;
        }
        let outputs: BTreeSet<&String> = old
            .assignments
            .keys()
            .chain(profile.assignments.keys())
            .collect();
        for output in outputs {
            let was = old.assignments.get(output).unwrap_or(&auto);
            let now = profile.assignments.get(output).unwrap_or(&auto);
            if was != now {
                count += 1;
            }
        }
    }
    for profile in &saved.profiles {
        if !after.contains(profile.id.as_str()) {
            come_or_gone.insert(&profile.id);
            count += 1;
        }
    }
    let stored: BTreeMap<&str, &CurveDef> =
        saved.curves.iter().map(|each| (each.id(), each)).collect();
    let kept: BTreeSet<&str> = draft.curves.iter().map(CurveDef::id).collect();
    for curve in &draft.curves {
        let old = stored.get(curve.id());
        if come_or_gone.contains(curve.profile()) && old.is_none() {
            continue;
        }
        if old.is_none_or(|old| *old != curve) {
            count += 1;
        }
    }
    for curve in &saved.curves {
        if !kept.contains(curve.id()) && !come_or_gone.contains(curve.profile()) {
            count += 1;
        }
    }
    let sensors_before: BTreeMap<&str, _> = saved
        .sensors
        .custom
        .iter()
        .map(|each| (each.id(), each))
        .collect();
    for sensor in &draft.sensors.custom {
        if sensors_before
            .get(sensor.id())
            .is_none_or(|old| *old != sensor)
        {
            count += 1;
        }
    }
    let sensors_kept: BTreeSet<&str> = draft
        .sensors
        .custom
        .iter()
        .map(hwcockpit_config::CustomSensor::id)
        .collect();
    count += sensors_before
        .keys()
        .filter(|id| !sensors_kept.contains(*id))
        .count();
    let controls: BTreeSet<&String> = saved.controls.keys().chain(draft.controls.keys()).collect();
    count += controls
        .into_iter()
        .filter(|control| saved.controls.get(*control) != draft.controls.get(*control))
        .count();
    let rest = |config: &Config| {
        let mut rest = config.clone();
        rest.revision = 0;
        rest.profiles.clear();
        rest.curves.clear();
        rest.controls.clear();
        rest.sensors.custom.clear();
        rest
    };
    if rest(saved) != rest(draft) {
        count += 1;
    }
    count.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curves::editor::tests::config;

    /// A curve changed is one change, an output
    /// moved is one more, and nothing is nought.
    #[test]
    fn changes_are_counted_by_what_a_person_changed() {
        let saved = config();
        assert_eq!(change_count(Some(&saved), Some(&saved)), 0);
        let mut draft = saved.clone();
        draft.curves[0].set_name("Prozessor");
        assert_eq!(change_count(Some(&saved), Some(&draft)), 1);
        draft.profiles[0].assignments.insert(
            "fan/9".to_owned(),
            Mode::Curve {
                curve: "cpu".to_owned(),
            },
        );
        assert_eq!(change_count(Some(&saved), Some(&draft)), 2);
    }

    #[test]
    fn a_curve_s_fans_are_its_profile_s() {
        let saved = config();
        assert_eq!(
            fans_in(Some(&saved), Some("quiet"), "cpu"),
            vec!["fan/1".to_owned()]
        );
        assert_eq!(fans_in(Some(&saved), Some("loud"), "cpu").len(), 0);
        assert_eq!(curves_in(Some(&saved), Some("quiet")).len(), 2);
        assert_eq!(mixes_taking(Some(&saved), "cpu").len(), 0);
    }

    /// "Leise" with CPU and Gehäuse, the case fan on a mix of both;
    /// "Leistung" with its CPU.
    fn a_draft() -> Config {
        let graph = |id: &str, name: &str, profile: &str| {
            serde_json::json!({
                "type": "graph", "id": id, "name": name, "profile": profile,
                "sensor": "temp/0", "points": [[30, 20], [70, 60]],
                "hysteresis": { "celsius": 2, "ignore_at_limits": false },
            })
        };
        let mut draft = config();
        draft.curves = serde_json::from_value(serde_json::json!([
            graph("leise-cpu", "CPU", "leise"),
            graph("leise-case", "Gehäuse", "leise"),
            { "type": "mix", "id": "leise-mix", "name": "Beides", "profile": "leise",
              "operation": "max", "curves": ["leise-cpu", "leise-case"] },
            graph("leistung-cpu", "CPU", "leistung"),
        ]))
        .expect("curves");
        draft.profiles = serde_json::from_value(serde_json::json!([
            { "id": "leise", "name": "Leise", "assignments": {
                "pwm/0": { "mode": "curve", "curve": "leise-cpu" },
                "pwm/1": { "mode": "curve", "curve": "leise-mix" } } },
            { "id": "leistung", "name": "Leistung", "assignments": {
                "pwm/0": { "mode": "curve", "curve": "leistung-cpu" } } },
        ]))
        .expect("profiles");
        draft.active_profile = Some("leise".to_owned());
        draft
    }

    fn names_in(config: &Config, profile: &str) -> Vec<String> {
        curves_in(Some(config), Some(profile))
            .iter()
            .map(|curve| curve.name().to_owned())
            .collect()
    }

    #[test]
    fn a_copy_is_the_curve_alone_after_the_profile_s_last_curve() {
        let (made, id) = with_curve_copy(&a_draft(), "leise-case", "leistung", &[]).expect("made");
        let copy = made
            .curves
            .iter()
            .find(|curve| curve.id() == id)
            .expect("the copy");
        assert_eq!(
            (
                copy.name(),
                copy.profile(),
                crate::curves::math::kind_of(copy)
            ),
            ("Gehäuse", "leistung", "graph")
        );
        assert_eq!(made.curves.last().map(CurveDef::id), Some(id.as_str()));
        assert_eq!(made.profiles, a_draft().profiles);

        // A name taken there numbered, the identifier clear of what is stored.
        let (made, id) = with_curve_copy(&a_draft(), "leise-cpu", "leistung", &["cpu".to_owned()])
            .expect("made");
        let copy = made.curves.iter().find(|curve| curve.id() == id);
        assert_eq!(copy.map(CurveDef::name), Some("CPU (2)"));
        assert_ne!(id, "cpu");

        // Within what the service takes.
        let long = "x".repeat(crate::curves::MAX_CURVE_NAME);
        let mut draft = a_draft();
        let mut first = draft.curves[0].clone();
        first.set_id("leise-long");
        first.set_name(long.clone());
        let mut second = first.clone();
        second.set_id("leistung-long");
        second.set_profile("leistung");
        draft.curves.extend([first, second]);
        let (made, id) = with_curve_copy(&draft, "leise-long", "leistung", &[]).expect("made");
        let copy = made.curves.iter().find(|curve| curve.id() == id);
        assert_eq!(
            copy.map(CurveDef::name),
            Some(format!("{} (2)", "x".repeat(crate::curves::MAX_CURVE_NAME - 4)).as_str())
        );
    }

    #[test]
    fn a_combination_brings_copies_of_what_it_combines() {
        let (made, _) = with_curve_copy(&a_draft(), "leise-mix", "leistung", &[]).expect("made");
        assert_eq!(
            names_in(&made, "leistung"),
            ["CPU", "CPU (2)", "Gehäuse", "Beides"]
        );
        let leistung = curves_in(Some(&made), Some("leistung"));
        let mix = leistung
            .iter()
            .find(|curve| matches!(curve, CurveDef::Mix { .. }))
            .expect("the mix");
        assert!(
            mix.inputs()
                .iter()
                .all(|input| leistung.iter().any(|curve| curve.id() == input))
        );
        assert!(with_curve_copy(&a_draft(), "gone", "leistung", &[]).is_none());
        assert!(with_curve_copy(&a_draft(), "leise-cpu", "gone", &[]).is_none());
    }

    #[test]
    fn a_curve_deleted_hands_its_fans_back_as_the_stored_profile_has_them() {
        let saved = a_draft();
        let mut draft = saved.clone();
        draft.profiles[0].assignments.insert(
            "pwm/2".to_owned(),
            Mode::Curve {
                curve: "leise-cpu".to_owned(),
            },
        );
        let after = without_curve(&draft, "leise-cpu", Some(&saved));
        assert!(after.curves.iter().all(|curve| curve.id() != "leise-cpu"));
        // Stored: "auto". Added in the draft: gone again.
        assert_eq!(
            after.profiles[0].assignments.get("pwm/0"),
            Some(&Mode::Auto)
        );
        assert!(!after.profiles[0].assignments.contains_key("pwm/2"));
        assert_eq!(after.profiles[1], saved.profiles[1]);
        let mixing: Vec<&str> = mixes_taking(Some(&saved), "leise-case")
            .iter()
            .map(|curve| curve.id())
            .collect();
        assert_eq!(mixing, ["leise-mix"]);
    }

    /// "counts a rename, each output moved and each curve changed": the
    /// rename, two outputs, one curve; and nought without a stored document.
    #[test]
    fn a_rename_each_output_moved_and_each_curve_changed_are_counted() {
        use crate::curves::profiles::with_profile_name;
        let saved = a_draft();
        assert_eq!(change_count(None, Some(&saved)), 0);
        let mut draft = with_profile_name(&saved, "leistung", "Volle Leistung");
        if let Some(leise) = draft.profiles.iter_mut().find(|each| each.id == "leise") {
            leise.assignments = serde_json::from_value(serde_json::json!({
                "pwm/0": { "mode": "curve", "curve": "leise-case" },
                "pwm/1": { "mode": "curve", "curve": "leise-case" },
            }))
            .expect("assignments");
        }
        if let Some(curve) = draft
            .curves
            .iter_mut()
            .find(|each| each.id() == "leistung-cpu")
        {
            curve.set_name("Prozessor");
        }
        assert_eq!(change_count(Some(&saved), Some(&draft)), 4);
    }

    #[test]
    fn a_profile_or_a_curve_copied_or_deleted_is_one_change() {
        use crate::curves::profiles::{with_profile, without_profile};
        let saved = a_draft();
        let copied = with_profile(&saved, "nacht", "Nacht", Some("leise"));
        assert_eq!(change_count(Some(&saved), Some(&copied)), 1);
        let deleted = without_profile(&saved, "leistung");
        assert_eq!(change_count(Some(&saved), Some(&deleted)), 1);
        let (made, _) = with_curve_copy(&saved, "leise-case", "leistung", &[]).expect("made");
        assert_eq!(change_count(Some(&saved), Some(&made)), 1);
    }
}
