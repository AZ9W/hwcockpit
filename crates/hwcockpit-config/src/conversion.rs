// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The one-time conversion of ADR-0193: a configuration whose curves name no
//! profile, or whose outputs are held at a fixed duty without a curve, brought
//! into the shape where every curve belongs to exactly one profile and a fixed
//! duty is a curve "Fest".
//!
//! Before ADR-0193 the curves were one list for every profile, and a profile
//! only said which output follows which of them. Now a curve names its
//! profile ([`CurveDef::profile`]), and [`crate::check`] holds a profile's
//! outputs and mixes to its own curves. A file from before is read as it
//! is - its curves come in with no profile - and converted here, before it
//! is checked, so that the service, the command line's check and the
//! window all read the same document out of it (`from_value` in
//! `lib.rs`).
//!
//! # The rules
//!
//! - **A curve that several profiles use** stays in one of them and is
//!   copied into each further one, with an identifier of its own. It stays
//!   in the profile whose name it begins with ("Leistung · CPU" stays in
//!   "Leistung"), otherwise in the first that uses it.
//! - **A curve no profile uses** goes to the profile in force - the first
//!   profile where none is - and stands there with no output on it.
//! - **A mix** goes with the profiles that use it, and the curves it takes
//!   go along: a profile that uses a mix uses its inputs, so they are copied
//!   into its profile as well, and the copy of the mix takes the copies.
//! - **An output held at a fixed duty** (`Mode::Manual`) gets a curve of the
//!   kind "Fest" at that duty in its profile, named "Fest 80 %", and follows
//!   it. Outputs of one profile at the same duty share one.
//! - **A name that begins with its profile's name and " · "** loses that
//!   part: "Ausgewogen · CPU" in "Ausgewogen" becomes "CPU". A name another
//!   curve of the profile already has gets " (2)", " (3)", ….
//!
//! Nothing that regulates changes on the way: every output follows the same
//! numbers it followed before, and an output held at a fixed duty is held at
//! the same one - by a curve now, which the frame names `curve` where it
//! said `manual` (`Origin` in `crates/hwcockpit-engine/src/regulation.rs`).
//!
//! # Deterministic
//!
//! Everything is decided in the order of the file - the profiles as they
//! stand, the outputs of a profile by identifier, the curves as they stand -
//! and every identifier is made from the curve's and the profile's, so the
//! same file is converted into the same document every time. A copy stands
//! right after its original; the curves "Fest" come last.
//!
//! # When
//!
//! When at least one curve names no profile, or at least one output is held
//! at a fixed duty without a curve ([`needed`]). A converted file names a
//! profile for every curve and holds no output by hand, so reading it again
//! converts nothing.
//!
//! The second half since ADR-0193: nothing in the window writes `Mode::Manual`
//! any more - its page "Ausgänge" assigns nothing, and a fixed duty is a curve
//! "Fest" on "Profile & Kurven" - so a file whose curves already name their
//! profiles and that still holds an output by hand is converted as well, that
//! output alone. `Mode::Manual` stays readable and valid: a file edited by hand
//! may hold one, and so may a document another program sends with `config.put`,
//! which converts nothing (`stored` in
//! `crates/hwcockpitd/src/ipc/handlers/config.rs`). The service regulates it as
//! before until the file is read again, and that reading converts it.

use std::collections::{BTreeMap, BTreeSet};

use crate::{Config, CurveDef, DEFAULT_PROFILE, MAX_NAME, Mode, Output, Profile};

/// What the conversion did, for the line the service writes to its log.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Conversion {
    /// Copies made of curves that several profiles used.
    pub copied: usize,
    /// Curves no profile used, put into the profile in force.
    pub unused: usize,
    /// Curves of the kind "Fest" made for outputs held at a fixed duty.
    pub fixed: usize,
    /// Names that lost their profile's name in front of them.
    pub shortened: usize,
}

/// What stands between a profile's name and the rest of a curve's name, as
/// the setup wrote it before ADR-0193: "Leise · Gehäuse".
const SEPARATOR: &str = " \u{b7} ";

/// The window's word for a curve of the kind `flat` (`curve_kind`), for the
/// name of a curve made from a fixed duty. A stored name and not a text of
/// the program: it is written once and then is the person's to change, as
/// the names the setup writes are.
const FIXED: &str = "Fest";

/// The name of the profile made where a file has curves and no profile -
/// as a fresh configuration calls its own (`Config::default`).
const STANDARD: &str = "Standard";

/// Whether that configuration has a curve that names no profile, or an
/// output held at a fixed duty without a curve (`Mode::Manual`).
pub(crate) fn needed(config: &Config) -> bool {
    config.curves.iter().any(|curve| curve.profile().is_empty())
        || config.profiles.iter().any(|profile| {
            profile
                .assignments
                .values()
                .any(|mode| matches!(mode, Mode::Manual { .. }))
        })
}

/// Converts a configuration whose curves name no profile or whose outputs
/// are held by hand, and says what it did; `None`, and nothing changed,
/// where every curve names one and no output is held by hand.
pub(crate) fn convert(config: &mut Config) -> Option<Conversion> {
    if !needed(config) {
        return None;
    }
    let mut done = Conversion::default();

    // Somewhere to put the curves. A file may hold curves and no profile -
    // the profiles are optional - and then nothing is regulated, which an
    // added profile that is not in force does not change.
    if config.profiles.is_empty() {
        config.profiles.push(Profile {
            id: DEFAULT_PROFILE.to_owned(),
            name: STANDARD.to_owned(),
            assignments: BTreeMap::new(),
        });
    }
    let home = config
        .active()
        .or_else(|| config.profiles.first())
        .map_or_else(|| DEFAULT_PROFILE.to_owned(), |profile| profile.id.clone());

    let unowned = Unowned::of(config);
    let uses = uses(config, &unowned, &home, &mut done);
    let mut placing = Placing::decided(config, &unowned, &uses, &mut done);
    let mut curves = placing.rebuilt(config, &home, &mut done);
    placing.followed(config);
    placing.held(config, &mut curves, &mut done);
    config.curves = curves;
    Some(done)
}

/// The curves that name no profile, in the order of the file, with what
/// each takes and what each is called.
///
/// The first of two curves under one identifier only: a file with two is
/// refused by the check, and must not be the reason the conversion
/// misbehaves first.
struct Unowned {
    /// Their identifiers.
    ids: Vec<String>,
    /// The curves each takes as inputs, by identifier.
    inputs: BTreeMap<String, Vec<String>>,
    /// What each is called.
    names: BTreeMap<String, String>,
}

impl Unowned {
    fn of(config: &Config) -> Self {
        let mut found = Self {
            ids: Vec::new(),
            inputs: BTreeMap::new(),
            names: BTreeMap::new(),
        };
        for curve in config
            .curves
            .iter()
            .filter(|curve| curve.profile().is_empty())
        {
            if !found.inputs.contains_key(curve.id()) {
                found.ids.push(curve.id().to_owned());
                found
                    .inputs
                    .insert(curve.id().to_owned(), curve.inputs().to_vec());
                found
                    .names
                    .insert(curve.id().to_owned(), curve.name().to_owned());
            }
        }
        found
    }
}

/// What each profile uses, in the order of the profiles: the curves its
/// outputs follow and whatever a mix among them takes, all the way down -
/// and for `home`, the profile in force, the curves nobody uses as well.
fn uses(
    config: &Config,
    unowned: &Unowned,
    home: &str,
    done: &mut Conversion,
) -> Vec<BTreeSet<String>> {
    let mut uses: Vec<BTreeSet<String>> = config
        .profiles
        .iter()
        .map(|profile| {
            reach(
                profile.assignments.values().filter_map(|mode| match mode {
                    Mode::Curve { curve } => Some(curve.as_str()),
                    Mode::Auto | Mode::Manual { .. } => None,
                }),
                &unowned.inputs,
            )
        })
        .collect();
    let anywhere: BTreeSet<&String> = uses.iter().flatten().collect();
    let unused: Vec<String> = unowned
        .ids
        .iter()
        .filter(|id| !anywhere.contains(id))
        .cloned()
        .collect();
    done.unused = unused.len();
    let reached = reach(unused.iter().map(String::as_str), &unowned.inputs);
    if let Some(home_uses) = config
        .profiles
        .iter()
        .position(|profile| profile.id == home)
        .and_then(|at| uses.get_mut(at))
    {
        home_uses.extend(reached);
    }
    uses
}

/// Where each curve goes, and under which identifier.
struct Placing {
    /// Every curve identifier taken, the new ones included.
    taken: BTreeSet<String>,
    /// The profiles each curve goes into, by position, the one keeping its
    /// identifier first.
    into: BTreeMap<String, Vec<usize>>,
    /// The identifier a curve has in a profile: (curve, profile) to id.
    instance: BTreeMap<(String, String), String>,
    /// The names taken in each profile.
    called: BTreeMap<String, BTreeSet<String>>,
}

impl Placing {
    /// Decides it: a curve stays in the profile whose name it begins with,
    /// otherwise in the first that uses it, and is copied into the others.
    fn decided(
        config: &Config,
        unowned: &Unowned,
        uses: &[BTreeSet<String>],
        done: &mut Conversion,
    ) -> Self {
        let mut placing = Self {
            taken: config
                .curves
                .iter()
                .map(|curve| curve.id().to_owned())
                .collect(),
            into: BTreeMap::new(),
            instance: BTreeMap::new(),
            called: BTreeMap::new(),
        };
        for curve in config
            .curves
            .iter()
            .filter(|curve| !curve.profile().is_empty())
        {
            placing
                .called
                .entry(curve.profile().to_owned())
                .or_default()
                .insert(curve.name().to_owned());
        }
        for id in &unowned.ids {
            let owners: Vec<usize> = uses
                .iter()
                .enumerate()
                .filter(|(_, used)| used.contains(id))
                .map(|(at, _)| at)
                .collect();
            let name = unowned.names.get(id).map_or("", String::as_str);
            let keeper = owners
                .iter()
                .copied()
                .find(|&at| {
                    config
                        .profiles
                        .get(at)
                        .is_some_and(|profile| shortened(name, &profile.name).is_some())
                })
                .or_else(|| owners.first().copied());
            let Some(keeper) = keeper else {
                continue;
            };
            let mut order = vec![keeper];
            order.extend(owners.iter().copied().filter(|&at| at != keeper));
            for (place, profile) in order
                .iter()
                .filter_map(|&at| config.profiles.get(at))
                .map(|profile| &profile.id)
                .enumerate()
            {
                let made = if place == 0 {
                    id.clone()
                } else {
                    done.copied += 1;
                    fresh_id(&format!("{id}-{profile}"), &mut placing.taken)
                };
                placing.instance.insert((id.clone(), profile.clone()), made);
            }
            placing.into.insert(id.clone(), order);
        }
        placing
    }

    /// The new list of curves: what named a profile already as it stood,
    /// each curve to place in its profiles, its copies right after it.
    fn rebuilt(&mut self, config: &mut Config, home: &str, done: &mut Conversion) -> Vec<CurveDef> {
        let mut placed: BTreeSet<String> = BTreeSet::new();
        let mut curves: Vec<CurveDef> = Vec::with_capacity(config.curves.len());
        for curve in std::mem::take(&mut config.curves) {
            if !curve.profile().is_empty() {
                curves.push(curve);
                continue;
            }
            let order = self
                .into
                .get(curve.id())
                .filter(|_| placed.insert(curve.id().to_owned()));
            let Some(order) = order else {
                // A second curve under an identifier already placed: kept, in
                // the profile in force, for the check to refuse.
                let mut kept = curve;
                kept.set_profile(home);
                curves.push(kept);
                continue;
            };
            for profile in order.iter().filter_map(|&at| config.profiles.get(at)) {
                let mut copy = curve.clone();
                if let Some(id) = self
                    .instance
                    .get(&(curve.id().to_owned(), profile.id.clone()))
                {
                    copy.set_id(id.clone());
                }
                copy.set_profile(profile.id.clone());
                let short = match shortened(curve.name(), &profile.name) {
                    Some(short) => {
                        done.shortened += 1;
                        short.to_owned()
                    }
                    None => curve.name().to_owned(),
                };
                copy.set_name(fresh_name(
                    &short,
                    self.called.entry(profile.id.clone()).or_default(),
                ));
                if let CurveDef::Mix {
                    curves: taken_in, ..
                } = &mut copy
                {
                    for input in taken_in {
                        if let Some(id) = self.instance.get(&(input.clone(), profile.id.clone())) {
                            input.clone_from(id);
                        }
                    }
                }
                curves.push(copy);
            }
        }
        curves
    }

    /// Every output follows its own profile's copy.
    fn followed(&self, config: &mut Config) {
        for profile in &mut config.profiles {
            for mode in profile.assignments.values_mut() {
                if let Mode::Curve { curve } = mode
                    && let Some(id) = self.instance.get(&(curve.clone(), profile.id.clone()))
                {
                    curve.clone_from(id);
                }
            }
        }
    }

    /// And an output held at a fixed duty follows a curve "Fest" at that
    /// duty, added at the end of `curves`.
    fn held(&mut self, config: &mut Config, curves: &mut Vec<CurveDef>, done: &mut Conversion) {
        for profile in &mut config.profiles {
            let mut made: BTreeMap<u32, String> = BTreeMap::new();
            for mode in profile.assignments.values_mut() {
                let Mode::Manual { percent } = *mode else {
                    continue;
                };
                let id = if let Some(id) = made.get(&percent.to_bits()) {
                    id.clone()
                } else {
                    let id = fresh_id(
                        &format!("fixed-{}-{}", number_in_id(percent), profile.id),
                        &mut self.taken,
                    );
                    let name = fresh_name(
                        &format!("{FIXED} {} %", number_in_german(percent)),
                        self.called.entry(profile.id.clone()).or_default(),
                    );
                    curves.push(CurveDef::Flat {
                        id: id.clone(),
                        name,
                        profile: profile.id.clone(),
                        percent,
                        output: Output::Percent,
                    });
                    done.fixed += 1;
                    made.insert(percent.to_bits(), id.clone());
                    id
                };
                *mode = Mode::Curve { curve: id };
            }
        }
    }
}

/// Every curve to place that `roots` reach, themselves included, through the
/// inputs of the mixes among them.
fn reach<'a>(
    roots: impl Iterator<Item = &'a str>,
    inputs: &BTreeMap<String, Vec<String>>,
) -> BTreeSet<String> {
    let mut reached: BTreeSet<String> = BTreeSet::new();
    let mut open: Vec<&str> = roots.collect();
    while let Some(id) = open.pop() {
        let Some((known, taken)) = inputs.get_key_value(id) else {
            // Not a curve to place: one that names a profile already, or one
            // the file does not have, which the check names.
            continue;
        };
        if reached.insert(known.clone()) {
            open.extend(taken.iter().map(String::as_str));
        }
    }
    reached
}

/// The name without its profile's name in front, if it begins with it and
/// something is left.
fn shortened<'a>(name: &'a str, profile: &str) -> Option<&'a str> {
    if profile.is_empty() {
        return None;
    }
    name.strip_prefix(profile)
        .and_then(|rest| rest.strip_prefix(SEPARATOR))
        .map(str::trim)
        .filter(|rest| !rest.is_empty())
}

/// An identifier made from `wanted` that no curve has yet, taken.
///
/// At most [`MAX_NAME`] characters, as the check asks, with no `-` or `/`
/// left at the end of a shortened one; numbered `-2`, `-3`, … where taken.
fn fresh_id(wanted: &str, taken: &mut BTreeSet<String>) -> String {
    let bounded = |text: &str, room: usize| -> String {
        let cut: String = text.chars().take(room).collect();
        cut.trim_end_matches(['-', '/']).to_owned()
    };
    let base = bounded(wanted, MAX_NAME);
    let mut candidate = base.clone();
    let mut number = 2_usize;
    while taken.contains(&candidate) {
        let suffix = format!("-{number}");
        candidate = format!(
            "{}{suffix}",
            bounded(&base, MAX_NAME.saturating_sub(suffix.len()))
        );
        number += 1;
    }
    taken.insert(candidate.clone());
    candidate
}

/// A name made from `wanted` that no curve of the profile has yet, taken:
/// "CPU", then "CPU (2)", "CPU (3)", … - at most [`MAX_NAME`] characters.
fn fresh_name(wanted: &str, taken: &mut BTreeSet<String>) -> String {
    let bounded = |text: &str, room: usize| -> String {
        let cut: String = text.chars().take(room).collect();
        cut.trim_end().to_owned()
    };
    let base = bounded(wanted, MAX_NAME);
    let mut candidate = base.clone();
    let mut number = 2_usize;
    while taken.contains(&candidate) {
        let suffix = format!(" ({number})");
        candidate = format!(
            "{}{suffix}",
            bounded(&base, MAX_NAME.saturating_sub(suffix.chars().count()))
        );
        number += 1;
    }
    taken.insert(candidate.clone());
    candidate
}

/// A duty as part of an identifier: `80`, `62-5`.
fn number_in_id(percent: f32) -> String {
    format!("{percent}")
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// A duty as a German name writes it: `80`, `62,5`.
fn number_in_german(percent: f32) -> String {
    format!("{percent}").replace('.', ",")
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use crate::{Config, CurveDef, Mode, check, from_value, open_value, to_json};

    /// The CPU fan and the pump of the fixtures.
    const FAN: &str = "lpc/nct6798d/control/1";
    const PUMP: &str = "lpc/nct6798d/control/2";

    /// A graph curve as the setup wrote it before ADR-0193: no profile, the
    /// preset's name in front.
    fn setup_curve(id: &str, name: &str) -> Value {
        json!({ "type": "graph", "id": id, "name": name, "sensor": "cpu/0/temp/tctl",
                "points": [[30, 30], [84, 100]],
                "hysteresis": { "celsius": 3, "ignore_at_limits": false } })
    }

    /// One profile following `curve` with the CPU fan.
    fn following(id: &str, name: &str, curve: &str) -> Value {
        json!({ "id": id, "name": name,
                "assignments": { FAN: { "mode": "curve", "curve": curve } } })
    }

    /// The Ryzen machine's configuration of 2026-10-22, as far as the
    /// conversion is concerned: three presets, "Nacht" made as a copy of
    /// "Ausgewogen" - and so following what it followed - and "test" made
    /// empty. "Ausgewogen" follows "Leistung · CPU", as it did that day, so
    /// "Ausgewogen · CPU" is followed by nothing.
    fn ryzen() -> Value {
        json!({
          "schema_version": 1, "revision": 41,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "curves": [
            setup_curve("setup-leise-cpu", "Leise · CPU"),
            setup_curve("setup-ausgewogen-cpu", "Ausgewogen · CPU"),
            setup_curve("setup-leistung-cpu", "Leistung · CPU")
          ],
          "controls": { FAN: { "role": "cpu", "params": { "minimum": 25 } } },
          "profiles": [
            following("leise", "Leise", "setup-leise-cpu"),
            following("ausgewogen", "Ausgewogen", "setup-leistung-cpu"),
            following("leistung", "Leistung", "setup-leistung-cpu"),
            following("nacht", "Nacht", "setup-leistung-cpu"),
            { "id": "test", "name": "test" }
          ],
          "active_profile": "ausgewogen"
        })
    }

    /// Each curve as (identifier, name, profile), in the order of the file.
    fn placed(config: &Config) -> Vec<(&str, &str, &str)> {
        config
            .curves
            .iter()
            .map(|curve| (curve.id(), curve.name(), curve.profile()))
            .collect()
    }

    /// What an output follows in a profile.
    fn follows<'a>(config: &'a Config, profile: &str, control: &str) -> Option<&'a Mode> {
        config
            .profiles
            .iter()
            .find(|each| each.id == profile)
            .and_then(|each| each.assignments.get(control))
    }

    fn curve(id: &str) -> Mode {
        Mode::Curve {
            curve: id.to_owned(),
        }
    }

    #[test]
    fn the_ryzen_machine_s_configuration_is_converted() {
        let opened = open_value(ryzen()).expect("read and converted");
        let config = &opened.config;
        assert_eq!(
            placed(config),
            [
                ("setup-leise-cpu", "CPU", "leise"),
                // Followed by nothing: into the profile in force.
                ("setup-ausgewogen-cpu", "CPU", "ausgewogen"),
                // Followed by three profiles: it stays in the one it is named
                // after, and the two others get copies of their own - under
                // the name it had, which is not theirs to shorten.
                ("setup-leistung-cpu", "CPU", "leistung"),
                (
                    "setup-leistung-cpu-ausgewogen",
                    "Leistung \u{b7} CPU",
                    "ausgewogen"
                ),
                ("setup-leistung-cpu-nacht", "Leistung \u{b7} CPU", "nacht"),
            ]
        );
        assert_eq!(
            follows(config, "leise", FAN),
            Some(&curve("setup-leise-cpu"))
        );
        assert_eq!(
            follows(config, "ausgewogen", FAN),
            Some(&curve("setup-leistung-cpu-ausgewogen"))
        );
        assert_eq!(
            follows(config, "leistung", FAN),
            Some(&curve("setup-leistung-cpu"))
        );
        assert_eq!(
            follows(config, "nacht", FAN),
            Some(&curve("setup-leistung-cpu-nacht"))
        );
        assert_eq!(
            config.curves_of("test").count(),
            0,
            "the empty one stays empty"
        );
        assert_eq!(config.revision, 41, "the revision is the service's to move");
        assert_eq!(
            opened.converted,
            Some(super::Conversion {
                copied: 2,
                unused: 1,
                fixed: 0,
                shortened: 3,
            })
        );
        assert_eq!(check(config), Vec::new());

        // A copy is set as its original was: from here on, changing one
        // changes nothing else.
        let original = config.curve("setup-leistung-cpu").expect("kept");
        let mut copy = config
            .curve("setup-leistung-cpu-nacht")
            .expect("copied")
            .clone();
        copy.set_id("setup-leistung-cpu");
        copy.set_name("CPU");
        copy.set_profile("leistung");
        assert_eq!(&copy, original);
    }

    /// The same file gives the same document every time, and the document
    /// read again is not converted again.
    #[test]
    fn a_conversion_is_the_same_every_time_and_happens_once() {
        let first = open_value(ryzen()).expect("converted");
        let second = open_value(ryzen()).expect("converted");
        assert_eq!(first, second);

        let text = to_json(&first.config).expect("written");
        let again = crate::open_json(&text).expect("read again");
        assert_eq!(again.converted, None);
        assert_eq!(again.config, first.config);
    }

    /// A curve nothing follows goes to the profile in force - the first
    /// where none is in force - and stands there with no output on it.
    #[test]
    fn an_unused_curve_goes_to_the_profile_in_force() {
        let mut document = ryzen();
        document["curves"]
            .as_array_mut()
            .expect("curves")
            .push(json!({ "type": "flat", "id": "spare", "name": "Reserve", "percent": 40 }));
        let config = from_value(document.clone()).expect("converted");
        assert_eq!(
            config.curve("spare").map(CurveDef::profile),
            Some("ausgewogen")
        );

        document["active_profile"] = Value::Null;
        let config = from_value(document).expect("converted");
        assert_eq!(config.curve("spare").map(CurveDef::profile), Some("leise"));
    }

    /// A pump the setup held at a fixed duty follows a curve "Fest" at that
    /// duty, one per profile, shared by the outputs at the same duty there.
    #[test]
    fn an_output_at_a_fixed_duty_follows_a_fixed_curve_in_its_profile() {
        let document = json!({
          "schema_version": 1, "revision": 3,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "curves": [ setup_curve("setup-leise-cpu", "Leise · CPU") ],
          "controls": {
            PUMP: { "role": "pump" },
            "lpc/nct6798d/control/3": { "role": "pump" },
            "lpc/nct6798d/control/4": {}
          },
          "profiles": [
            { "id": "leise", "name": "Leise", "assignments": {
                FAN: { "mode": "curve", "curve": "setup-leise-cpu" },
                PUMP: { "mode": "manual", "percent": 100 },
                "lpc/nct6798d/control/3": { "mode": "manual", "percent": 100 },
                "lpc/nct6798d/control/4": { "mode": "manual", "percent": 62.5 } } },
            { "id": "nacht", "name": "Nacht", "assignments": {
                PUMP: { "mode": "manual", "percent": 100 } } }
          ],
          "active_profile": "leise"
        });
        let opened = open_value(document).expect("converted");
        let config = &opened.config;
        assert_eq!(
            placed(config),
            [
                ("setup-leise-cpu", "CPU", "leise"),
                ("fixed-100-leise", "Fest 100 %", "leise"),
                ("fixed-62-5-leise", "Fest 62,5 %", "leise"),
                ("fixed-100-nacht", "Fest 100 %", "nacht"),
            ]
        );
        assert_eq!(
            follows(config, "leise", PUMP),
            Some(&curve("fixed-100-leise"))
        );
        assert_eq!(
            follows(config, "leise", "lpc/nct6798d/control/3"),
            Some(&curve("fixed-100-leise"))
        );
        assert_eq!(
            follows(config, "leise", "lpc/nct6798d/control/4"),
            Some(&curve("fixed-62-5-leise"))
        );
        assert_eq!(
            follows(config, "nacht", PUMP),
            Some(&curve("fixed-100-nacht"))
        );
        let Some(CurveDef::Flat {
            percent, output, ..
        }) = config.curve("fixed-62-5-leise")
        else {
            panic!("a fixed curve");
        };
        assert_eq!(
            (percent.to_bits(), *output),
            (62.5_f32.to_bits(), crate::Output::Percent)
        );
        assert_eq!(opened.converted.map(|done| done.fixed), Some(3));
        // A pump at a fixed duty needs no minimum, on a curve "Fest" as by
        // hand (ADR-0019, ADR-0079).
        assert_eq!(check(config), Vec::new());
    }

    /// A mix that takes a curve another profile uses as well gets a copy of
    /// it in each profile that uses the mix, and the copy of the mix takes
    /// those copies.
    #[test]
    fn a_mix_across_profiles_takes_copies_in_its_own() {
        let document = json!({
          "schema_version": 1, "revision": 3,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "curves": [
            setup_curve("cpu", "CPU"),
            { "type": "flat", "id": "floor", "name": "Boden", "percent": 30 },
            { "type": "mix", "id": "both", "name": "Beide", "operation": "max",
              "curves": ["cpu", "floor"] }
          ],
          "profiles": [
            following("a", "A", "cpu"),
            following("b", "B", "both"),
            following("c", "C", "both")
          ],
          "active_profile": "a"
        });
        let config = from_value(document).expect("converted");
        assert_eq!(
            placed(&config),
            [
                ("cpu", "CPU", "a"),
                ("cpu-b", "CPU", "b"),
                ("cpu-c", "CPU", "c"),
                ("floor", "Boden", "b"),
                ("floor-c", "Boden", "c"),
                ("both", "Beide", "b"),
                ("both-c", "Beide", "c"),
            ]
        );
        let inputs = |id: &str| config.curve(id).map(CurveDef::inputs).unwrap_or_default();
        assert_eq!(inputs("both"), ["cpu-b", "floor"]);
        assert_eq!(inputs("both-c"), ["cpu-c", "floor-c"]);
        assert_eq!(follows(&config, "c", FAN), Some(&curve("both-c")));
        assert_eq!(check(&config), Vec::new());
    }

    /// A name that would be another curve's of the same profile once its
    /// profile's name is gone gets " (2)"; what stood first keeps its name.
    #[test]
    fn a_name_that_would_clash_in_its_profile_is_numbered() {
        let document = json!({
          "schema_version": 1, "revision": 3,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "curves": [
            setup_curve("own", "CPU"),
            setup_curve("setup-leise-cpu", "Leise · CPU"),
            setup_curve("third", "CPU")
          ],
          "profiles": [ { "id": "leise", "name": "Leise" } ],
          "active_profile": "leise"
        });
        let config = from_value(document).expect("converted");
        assert_eq!(
            placed(&config),
            [
                ("own", "CPU", "leise"),
                ("setup-leise-cpu", "CPU (2)", "leise"),
                ("third", "CPU (3)", "leise"),
            ]
        );
    }

    /// Curves and no profile at all: they go to a profile made for them,
    /// which is not put in force - nothing was regulated, and nothing is.
    #[test]
    fn curves_without_any_profile_get_one() {
        let document = json!({
          "schema_version": 1, "revision": 3,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "curves": [ setup_curve("cpu", "CPU") ]
        });
        let config = from_value(document).expect("converted");
        assert_eq!(placed(&config), [("cpu", "CPU", "standard")]);
        assert_eq!(config.profiles.len(), 1);
        assert_eq!(config.active_profile, None);
    }

    /// A file whose curves all name their profile and that holds no output
    /// by hand is left as it is.
    #[test]
    fn a_file_in_shape_is_not_converted() {
        let document = json!({
          "schema_version": 1, "revision": 3,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "curves": [ { "type": "flat", "id": "f", "name": "F", "profile": "standard",
                        "percent": 40 } ],
          "profiles": [ { "id": "standard", "name": "Standard", "assignments": {
              FAN: { "mode": "curve", "curve": "f" },
              PUMP: { "mode": "auto" } } } ],
          "active_profile": "standard"
        });
        let opened = open_value(document.clone()).expect("read");
        assert_eq!(opened.converted, None);
        assert_eq!(opened.config, from_value(document).expect("read again"));
        assert_eq!(follows(&opened.config, "standard", FAN), Some(&curve("f")));
    }

    /// A file whose curves all name their profile and that still holds an
    /// output by hand - as `controls.assign` wrote one until ADR-0193 - has
    /// that output alone converted: a curve "Fest" at its duty in its profile,
    /// numbered where the name is taken, and every curve that stood stays as it
    /// stood. Read again, nothing is converted.
    #[test]
    fn a_file_in_shape_with_a_duty_by_hand_has_that_converted_alone() {
        let document = json!({
          "schema_version": 1, "revision": 7,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "curves": [
            { "type": "flat", "id": "f", "name": "Fest 40 %", "profile": "leise", "percent": 35 },
            { "profile": "leise", "type": "graph", "id": "cpu", "name": "CPU",
              "sensor": "cpu/0/temp/tctl", "points": [[30, 30], [84, 100]],
              "hysteresis": { "celsius": 3, "ignore_at_limits": false } }
          ],
          "controls": { PUMP: { "role": "pump" } },
          "profiles": [
            { "id": "leise", "name": "Leise", "assignments": {
                FAN: { "mode": "manual", "percent": 40 },
                PUMP: { "mode": "manual", "percent": 100 },
                "lpc/nct6798d/control/3": { "mode": "curve", "curve": "cpu" } } },
            { "id": "leistung", "name": "Leistung", "assignments": {} }
          ],
          "active_profile": "leise"
        });
        let opened = open_value(document).expect("converted");
        let config = &opened.config;
        assert_eq!(
            placed(config),
            [
                ("f", "Fest 40 %", "leise"),
                ("cpu", "CPU", "leise"),
                ("fixed-40-leise", "Fest 40 % (2)", "leise"),
                ("fixed-100-leise", "Fest 100 %", "leise"),
            ]
        );
        assert_eq!(
            follows(config, "leise", FAN),
            Some(&curve("fixed-40-leise"))
        );
        assert_eq!(
            follows(config, "leise", PUMP),
            Some(&curve("fixed-100-leise"))
        );
        assert_eq!(
            follows(config, "leise", "lpc/nct6798d/control/3"),
            Some(&curve("cpu"))
        );
        assert_eq!(
            opened.converted,
            Some(super::Conversion {
                copied: 0,
                unused: 0,
                fixed: 2,
                shortened: 0,
            })
        );
        assert_eq!(config.revision, 7, "the revision is the service's to move");
        assert_eq!(check(config), Vec::new());

        let text = to_json(config).expect("written");
        let again = crate::open_json(&text).expect("read again");
        assert_eq!(again.converted, None);
        assert_eq!(&again.config, config);
    }

    /// `Mode::Manual` stays readable: a file that holds an output by hand is
    /// read, not refused, whatever the conversion makes of it.
    #[test]
    fn a_duty_by_hand_is_still_read_and_valid() {
        let mut config = from_value(json!({
          "schema_version": 1, "revision": 1,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "profiles": [ { "id": "standard", "name": "Standard", "assignments": {} } ],
          "active_profile": "standard"
        }))
        .expect("read");
        config
            .profiles
            .first_mut()
            .expect("a profile")
            .assignments
            .insert(FAN.to_owned(), Mode::Manual { percent: 45.0 });
        assert_eq!(check(&config), Vec::new());
        assert!(super::needed(&config));
    }
}
