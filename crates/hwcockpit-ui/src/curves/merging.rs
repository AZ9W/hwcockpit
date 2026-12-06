// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The curve editor's draft carried onto what is stored now (ADR-0243): a
//! merge of three documents, part by part.
//!
//! **Three documents.** The base is what the draft was made from - what
//! was stored when it was read (`saved` in `editor.rs`); ours is the draft;
//! theirs is what is stored now. Each part is taken from theirs where the
//! draft left it as it was, kept from ours where theirs left it as it was,
//! and is a conflict where both changed it, differently - the same change
//! on both sides is that change. A conflict keeps ours in the merged draft
//! until somebody decides ([`Part`]): nothing done here is lost by a store
//! made elsewhere.
//!
//! **The parts**, each with its rule:
//!
//! - **a curve**, by its identifier, whole: a curve is judged whole, so a
//!   point moved here and its sensor changed there are one conflict;
//! - **an output's settings**, by its control identifier and each setting
//!   apart - the name, the role, the minimum, a ramp, "Stillstand", the
//!   fallback ... -, an absent entry read as one of defaults: the page
//!   "Ausgänge" stores one setting at a time and the editor drafts two
//!   others, and the two do not touch each other's;
//! - **what an output follows in a profile**, by profile and control,
//!   `auto` and no entry read alike, as the bar for open changes counts them
//!   (`change_count` in `copying.rs`);
//! - **a profile's name**;
//! - **a profile with everything in it** - its name, its assignments, its
//!   curves - where one side deleted it and the other changed something in
//!   it: one part, since a curve cannot stand without its profile. The
//!   profile in force is never taken out, whoever deleted it: the service
//!   runs it;
//! - **a custom sensor**, by its identifier, whole;
//! - **the profile in force** (`active_profile`): the editor never changes
//!   it in the draft - putting a profile in force goes to the service at
//!   once (`activate` in `pages/curve_editor.rs`) -, so it is theirs; were
//!   both changed, theirs, since theirs is what runs;
//! - **everything the editor has no field for** - `schema_version`,
//!   `general`, `safety`, `security`, `api_clients`, `board`, the overview's
//!   sensors and the names given to sensors -, each one part, by the same
//!   rule as the profile in force.
//!
//! **The order** of the curves, the profiles and the custom sensors is
//! theirs, with what only the draft holds after what stands before it in
//! the draft; an order alone is no change of a part.
//!
//! **Not looked at** is whether what came together holds together - an
//! output put on a curve here that was deleted elsewhere, a curve reading a
//! custom sensor deleted elsewhere: the running check asks the service about
//! the merged draft as about every changed one (`check` in `editor.rs`), and
//! says it there.
//!
//! Plain functions on documents; the store calls them (`Curves::follow`,
//! `Curves::take_stored`).

use std::collections::{BTreeMap, BTreeSet};

use hwcockpit_config::{Config, ControlConfig, CurveDef, CustomSensor, Mode, Profile};
use serde_json::{Map, Value};

/// A part both sides changed, differently.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Part {
    /// A profile one side deleted and the other changed something in, by
    /// its identifier: its name, its assignments and its curves together.
    Profile(String),
    /// A profile's name, by its identifier.
    Name(String),
    /// A curve, by its identifier.
    Curve(String),
    /// One setting of an output: the control's identifier, and the setting
    /// as the file names it - `zero_rpm_allowed`, `params.minimum`.
    Setting(String, String),
    /// What an output follows in a profile: the profile's identifier, and
    /// the control's.
    Assignment(String, String),
    /// A custom sensor, by its identifier.
    Sensor(String),
}

/// What a person decides about: a curve, an output, a custom sensor or a
/// profile, whichever of its parts both sides changed.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Subject {
    Profile(String),
    Curve(String),
    Output(String),
    Sensor(String),
}

impl Part {
    /// What the part belongs to.
    pub(crate) fn subject(&self) -> Subject {
        match self {
            Self::Profile(id) | Self::Name(id) => Subject::Profile(id.clone()),
            Self::Curve(id) => Subject::Curve(id.clone()),
            Self::Setting(control, _) | Self::Assignment(_, control) => {
                Subject::Output(control.clone())
            }
            Self::Sensor(id) => Subject::Sensor(id.clone()),
        }
    }
}

/// What a merge came to: the merged document, on theirs' revision, and the
/// parts both sides changed differently - ours stands in the document for
/// each.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Merged {
    pub(crate) config: Config,
    pub(crate) conflicts: Vec<Part>,
}

/// Which side a part is taken from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Ours,
    Theirs,
    /// Both changed it, differently: ours kept, a conflict.
    Both,
}

/// The rule for one part: ours where it is theirs or theirs left it alone,
/// theirs where ours left it alone, both otherwise.
fn side<T: PartialEq + ?Sized>(base: Option<&T>, ours: Option<&T>, theirs: Option<&T>) -> Side {
    if ours == theirs || theirs == base {
        Side::Ours
    } else if ours == base {
        Side::Theirs
    } else {
        Side::Both
    }
}

/// A part the editor has no field for: ours only where theirs left it
/// alone, theirs otherwise - also where both changed it.
fn kept<T: PartialEq + Clone>(base: &T, ours: &T, theirs: &T) -> T {
    if theirs == base {
        ours.clone()
    } else {
        theirs.clone()
    }
}

/// The draft `ours`, made from `base`, carried onto `theirs`, part by part
/// (the head of this file).
pub(crate) fn merge(base: &Config, ours: &Config, theirs: &Config) -> Merged {
    let mut conflicts = BTreeSet::new();
    let mut config = theirs.clone();
    config.schema_version = kept(
        &base.schema_version,
        &ours.schema_version,
        &theirs.schema_version,
    );
    config.general = kept(&base.general, &ours.general, &theirs.general);
    config.safety = kept(&base.safety, &ours.safety, &theirs.safety);
    config.security = kept(&base.security, &ours.security, &theirs.security);
    config.api_clients = kept(&base.api_clients, &ours.api_clients, &theirs.api_clients);
    config.board = kept(&base.board, &ours.board, &theirs.board);
    config.sensors.overview = kept(
        &base.sensors.overview,
        &ours.sensors.overview,
        &theirs.sensors.overview,
    );
    config.sensors.names = kept(
        &base.sensors.names,
        &ours.sensors.names,
        &theirs.sensors.names,
    );
    config.active_profile = kept(
        &base.active_profile,
        &ours.active_profile,
        &theirs.active_profile,
    );
    let whole = wholes(
        base,
        ours,
        theirs,
        config.active_profile.as_deref(),
        &mut conflicts,
    );
    config.profiles = profiles(base, ours, theirs, &whole, &mut conflicts);
    config.curves = curves(base, ours, theirs, &whole, &mut conflicts);
    config.controls = controls(base, ours, theirs, &mut conflicts);
    config.sensors.custom = sensors(base, ours, theirs, &mut conflicts);
    config.revision = theirs.revision;
    Merged {
        config,
        conflicts: conflicts.into_iter().collect(),
    }
}

/// Every identifier the three lists hold, once.
fn identifiers<T>(lists: [&[T]; 3], key: impl Fn(&T) -> &str) -> BTreeSet<String> {
    lists
        .into_iter()
        .flatten()
        .map(|each| key(each).to_owned())
        .collect()
}

/// The items `kept` holds, in theirs' order, with what only ours holds after
/// what stands before it in ours - at the head where nothing does.
fn ordered<T: Clone>(
    ours: &[T],
    theirs: &[T],
    kept: &BTreeMap<String, T>,
    key: impl Fn(&T) -> &str,
) -> Vec<T> {
    let mut order: Vec<String> = theirs
        .iter()
        .map(&key)
        .filter(|id| kept.contains_key(*id))
        .map(str::to_owned)
        .collect();
    let mut after: Option<usize> = None;
    for item in ours {
        let id = key(item);
        if let Some(at) = order.iter().position(|each| each == id) {
            after = Some(at);
        } else if kept.contains_key(id) {
            let at = after.map_or(0, |at| at + 1);
            order.insert(at, id.to_owned());
            after = Some(at);
        }
    }
    order
        .into_iter()
        .filter_map(|id| kept.get(&id).cloned())
        .collect()
}

/// A profile and its curves, as one document has them: what a profile
/// deleted on one side is held against on the other.
fn subtree<'a>(
    config: &'a Config,
    id: &str,
) -> (Option<&'a Profile>, BTreeMap<&'a str, &'a CurveDef>) {
    (
        config.profiles.iter().find(|each| each.id == id),
        config
            .curves
            .iter()
            .filter(|curve| curve.profile() == id)
            .map(|curve| (curve.id(), curve))
            .collect(),
    )
}

/// The profiles one side holds and the other does not, each taken whole
/// from one side: from the side that changed it where only one did, from
/// ours with a conflict where both did, and from the side that holds it
/// where it is the profile in force.
fn wholes(
    base: &Config,
    ours: &Config,
    theirs: &Config,
    active: Option<&str>,
    conflicts: &mut BTreeSet<Part>,
) -> BTreeMap<String, Side> {
    let mut whole = BTreeMap::new();
    let ids = identifiers(
        [&base.profiles, &ours.profiles, &theirs.profiles],
        |profile| profile.id.as_str(),
    );
    for id in ids {
        let in_ours = ours.profiles.iter().any(|each| each.id == id);
        let in_theirs = theirs.profiles.iter().any(|each| each.id == id);
        if in_ours == in_theirs {
            continue;
        }
        let side = if active == Some(id.as_str()) {
            if in_ours { Side::Ours } else { Side::Theirs }
        } else if subtree(ours, &id) == subtree(base, &id) {
            Side::Theirs
        } else if subtree(theirs, &id) == subtree(base, &id) {
            Side::Ours
        } else {
            conflicts.insert(Part::Profile(id.clone()));
            Side::Both
        };
        whole.insert(id, side);
    }
    whole
}

/// The profiles: those taken whole as [`wholes`] decided, the others merged
/// inside - the name, and what each output follows.
fn profiles(
    base: &Config,
    ours: &Config,
    theirs: &Config,
    whole: &BTreeMap<String, Side>,
    conflicts: &mut BTreeSet<Part>,
) -> Vec<Profile> {
    let find = |config: &'_ Config, id: &str| -> Option<Profile> {
        config.profiles.iter().find(|each| each.id == id).cloned()
    };
    let mut kept = BTreeMap::new();
    let ids = identifiers(
        [&base.profiles, &ours.profiles, &theirs.profiles],
        |profile| profile.id.as_str(),
    );
    for id in ids {
        let chosen = match whole.get(&id) {
            Some(Side::Theirs) => find(theirs, &id),
            Some(_) => find(ours, &id),
            None => match (find(ours, &id), find(theirs, &id)) {
                (Some(mine), Some(stored)) => {
                    Some(profile(find(base, &id).as_ref(), &mine, &stored, conflicts))
                }
                _ => None,
            },
        };
        if let Some(profile) = chosen {
            kept.insert(id, profile);
        }
    }
    ordered(&ours.profiles, &theirs.profiles, &kept, |profile| {
        profile.id.as_str()
    })
}

/// What an output follows, `auto` read as nothing.
fn followed(mode: Option<&Mode>) -> Option<&Mode> {
    mode.filter(|mode| **mode != Mode::Auto)
}

/// One profile both sides hold: its name and each output's assignment
/// merged apart.
fn profile(
    base: Option<&Profile>,
    ours: &Profile,
    theirs: &Profile,
    conflicts: &mut BTreeSet<Part>,
) -> Profile {
    let mut merged = ours.clone();
    match side(
        base.map(|base| base.name.as_str()),
        Some(ours.name.as_str()),
        Some(theirs.name.as_str()),
    ) {
        Side::Ours => {}
        Side::Theirs => merged.name.clone_from(&theirs.name),
        Side::Both => {
            conflicts.insert(Part::Name(ours.id.clone()));
        }
    }
    let empty = BTreeMap::new();
    let before = base.map_or(&empty, |base| &base.assignments);
    let controls: BTreeSet<&String> = before
        .keys()
        .chain(ours.assignments.keys())
        .chain(theirs.assignments.keys())
        .collect();
    let mut assignments = BTreeMap::new();
    for control in controls {
        let (was, mine, stored) = (
            before.get(control),
            ours.assignments.get(control),
            theirs.assignments.get(control),
        );
        let chosen = match side(followed(was), followed(mine), followed(stored)) {
            Side::Ours => mine,
            Side::Theirs => stored,
            Side::Both => {
                conflicts.insert(Part::Assignment(ours.id.clone(), control.clone()));
                mine
            }
        };
        if let Some(mode) = chosen {
            assignments.insert(control.clone(), mode.clone());
        }
    }
    merged.assignments = assignments;
    merged
}

/// The curves: those of a profile taken whole from the side it was taken
/// from, every other one by its own rule.
fn curves(
    base: &Config,
    ours: &Config,
    theirs: &Config,
    whole: &BTreeMap<String, Side>,
    conflicts: &mut BTreeSet<Part>,
) -> Vec<CurveDef> {
    let find = |config: &'_ Config, id: &str| -> Option<CurveDef> {
        config.curves.iter().find(|each| each.id() == id).cloned()
    };
    let mut kept = BTreeMap::new();
    let ids = identifiers([&base.curves, &ours.curves, &theirs.curves], CurveDef::id);
    for id in ids {
        let (was, mine, stored) = (find(base, &id), find(ours, &id), find(theirs, &id));
        let profile = mine
            .as_ref()
            .or(stored.as_ref())
            .or(was.as_ref())
            .map(|curve| curve.profile().to_owned());
        let chosen = match profile.and_then(|profile| whole.get(&profile)) {
            Some(Side::Theirs) => stored,
            Some(_) => mine,
            None => match side(was.as_ref(), mine.as_ref(), stored.as_ref()) {
                Side::Ours => mine,
                Side::Theirs => stored,
                Side::Both => {
                    conflicts.insert(Part::Curve(id.clone()));
                    mine
                }
            },
        };
        if let Some(curve) = chosen {
            kept.insert(id, curve);
        }
    }
    ordered(&ours.curves, &theirs.curves, &kept, CurveDef::id)
}

/// An output's settings as the file names them, the behaviour's under
/// `params.`: an absent entry is one of defaults. Nothing where it cannot
/// be written, which a configuration's own type always can.
fn settings(entry: Option<&ControlConfig>) -> BTreeMap<String, Value> {
    let written = serde_json::to_value(entry.cloned().unwrap_or_default());
    let Ok(Value::Object(fields)) = written else {
        return BTreeMap::new();
    };
    let mut flat = BTreeMap::new();
    for (name, value) in fields {
        match value {
            Value::Object(params) if name == "params" => {
                for (param, value) in params {
                    flat.insert(format!("params.{param}"), value);
                }
            }
            value => {
                flat.insert(name, value);
            }
        }
    }
    flat
}

/// The settings put back together into an entry; nothing where they do not
/// make one.
fn entry_of(flat: BTreeMap<String, Value>) -> Option<ControlConfig> {
    let mut fields = Map::new();
    let mut params = Map::new();
    for (name, value) in flat {
        match name.strip_prefix("params.") {
            Some(param) => {
                params.insert(param.to_owned(), value);
            }
            None => {
                fields.insert(name, value);
            }
        }
    }
    fields.insert("params".to_owned(), Value::Object(params));
    serde_json::from_value(Value::Object(fields)).ok()
}

/// The outputs' settings, each output's setting by setting. An entry that
/// comes out as nothing but defaults stays only where both sides hold one.
fn controls(
    base: &Config,
    ours: &Config,
    theirs: &Config,
    conflicts: &mut BTreeSet<Part>,
) -> BTreeMap<String, ControlConfig> {
    let ids: BTreeSet<&String> = base
        .controls
        .keys()
        .chain(ours.controls.keys())
        .chain(theirs.controls.keys())
        .collect();
    let mut merged = BTreeMap::new();
    for id in ids {
        let (was, mine, stored) = (
            base.controls.get(id),
            ours.controls.get(id),
            theirs.controls.get(id),
        );
        let entry = if mine == stored || stored == was {
            mine.cloned()
        } else if mine == was {
            stored.cloned()
        } else {
            let (was, mine, stored) = (settings(was), settings(mine), settings(stored));
            let names: BTreeSet<&String> =
                was.keys().chain(mine.keys()).chain(stored.keys()).collect();
            let mut flat = BTreeMap::new();
            let mut clashes = Vec::new();
            for name in names {
                let chosen = match side(was.get(name), mine.get(name), stored.get(name)) {
                    Side::Ours => mine.get(name),
                    Side::Theirs => stored.get(name),
                    Side::Both => {
                        clashes.push(name.clone());
                        mine.get(name)
                    }
                };
                if let Some(value) = chosen {
                    flat.insert(name.clone(), value.clone());
                }
            }
            if let Some(entry) = entry_of(flat) {
                for name in clashes {
                    conflicts.insert(Part::Setting(id.clone(), name));
                }
                let only_defaults = entry == ControlConfig::default()
                    && !(ours.controls.contains_key(id) && theirs.controls.contains_key(id));
                (!only_defaults).then_some(entry)
            } else {
                // Settings that do not make an entry together: the output
                // as ours has it, one conflict for the whole of it.
                conflicts.insert(Part::Setting(id.clone(), String::new()));
                ours.controls.get(id).cloned()
            }
        };
        if let Some(entry) = entry {
            merged.insert(id.clone(), entry);
        }
    }
    merged
}

/// The custom sensors, each whole.
fn sensors(
    base: &Config,
    ours: &Config,
    theirs: &Config,
    conflicts: &mut BTreeSet<Part>,
) -> Vec<CustomSensor> {
    let find = |config: &'_ Config, id: &str| -> Option<CustomSensor> {
        config
            .sensors
            .custom
            .iter()
            .find(|each| each.id() == id)
            .cloned()
    };
    let mut kept = BTreeMap::new();
    let ids = identifiers(
        [
            &base.sensors.custom,
            &ours.sensors.custom,
            &theirs.sensors.custom,
        ],
        CustomSensor::id,
    );
    for id in ids {
        let (was, mine, stored) = (find(base, &id), find(ours, &id), find(theirs, &id));
        let chosen = match side(was.as_ref(), mine.as_ref(), stored.as_ref()) {
            Side::Ours => mine,
            Side::Theirs => stored,
            Side::Both => {
                conflicts.insert(Part::Sensor(id.clone()));
                mine
            }
        };
        if let Some(sensor) = chosen {
            kept.insert(id, sensor);
        }
    }
    ordered(
        &ours.sensors.custom,
        &theirs.sensors.custom,
        &kept,
        CustomSensor::id,
    )
}

/// `list` with the item `id` as `value` has it - put in its place, taken
/// out, or put after what stands before it in `order`, at the head where
/// nothing does.
fn put<T: Clone>(
    list: &mut Vec<T>,
    id: &str,
    value: Option<&T>,
    order: &[T],
    key: impl Fn(&T) -> &str,
) {
    match (list.iter().position(|each| key(each) == id), value) {
        (Some(at), Some(value)) => {
            if let Some(place) = list.get_mut(at) {
                *place = value.clone();
            }
        }
        (Some(at), None) => {
            list.remove(at);
        }
        (None, Some(value)) => {
            let before = order
                .iter()
                .position(|each| key(each) == id)
                .unwrap_or(order.len());
            let at = order
                .iter()
                .take(before)
                .rev()
                .find_map(|each| list.iter().position(|item| key(item) == key(each)))
                .map_or(0, |at| at + 1);
            list.insert(at, value.clone());
        }
        (None, None) => {}
    }
}

/// What an output follows in one profile of a document, `auto` read as
/// nothing; nothing where the document has no such profile.
fn assignment<'a>(config: &'a Config, profile: &str, control: &str) -> Option<&'a Mode> {
    followed(
        config
            .profiles
            .iter()
            .find(|each| each.id == profile)
            .and_then(|each| each.assignments.get(control)),
    )
}

/// The draft with one part as `stored` has it: "Gespeicherte übernehmen"
/// (ADR-0243).
pub(crate) fn taken(draft: &Config, stored: &Config, part: &Part) -> Config {
    let mut next = draft.clone();
    match part {
        Part::Profile(id) => {
            put(
                &mut next.profiles,
                id,
                stored.profiles.iter().find(|each| &each.id == id),
                &stored.profiles,
                |profile| profile.id.as_str(),
            );
            next.curves.retain(|curve| curve.profile() != id);
            for curve in stored.curves.iter().filter(|curve| curve.profile() == id) {
                put(
                    &mut next.curves,
                    curve.id(),
                    Some(curve),
                    &stored.curves,
                    CurveDef::id,
                );
            }
        }
        Part::Name(id) => {
            if let (Some(mine), Some(theirs)) = (
                next.profiles.iter_mut().find(|each| &each.id == id),
                stored.profiles.iter().find(|each| &each.id == id),
            ) {
                mine.name.clone_from(&theirs.name);
            }
        }
        Part::Curve(id) => put(
            &mut next.curves,
            id,
            stored.curves.iter().find(|each| each.id() == id),
            &stored.curves,
            CurveDef::id,
        ),
        Part::Setting(control, name) => {
            let entry = if name.is_empty() {
                stored.controls.get(control).cloned()
            } else {
                let mut flat = settings(next.controls.get(control));
                match settings(stored.controls.get(control)).remove(name) {
                    Some(value) => flat.insert(name.clone(), value),
                    None => flat.remove(name),
                };
                entry_of(flat).or_else(|| next.controls.get(control).cloned())
            };
            match entry {
                Some(entry)
                    if entry != ControlConfig::default()
                        || stored.controls.contains_key(control) =>
                {
                    next.controls.insert(control.clone(), entry);
                }
                _ => {
                    next.controls.remove(control);
                }
            }
        }
        Part::Assignment(profile, control) => {
            let theirs = stored
                .profiles
                .iter()
                .find(|each| &each.id == profile)
                .and_then(|each| each.assignments.get(control))
                .cloned();
            if let Some(mine) = next.profiles.iter_mut().find(|each| &each.id == profile) {
                match theirs {
                    Some(mode) => mine.assignments.insert(control.clone(), mode),
                    None => mine.assignments.remove(control),
                };
            }
        }
        Part::Sensor(id) => put(
            &mut next.sensors.custom,
            id,
            stored.sensors.custom.iter().find(|each| each.id() == id),
            &stored.sensors.custom,
            CustomSensor::id,
        ),
    }
    next
}

/// Whether the draft still holds that part otherwise than `stored` does:
/// a conflict that no longer does has nothing left to decide.
pub(crate) fn differs(draft: &Config, stored: &Config, part: &Part) -> bool {
    match part {
        Part::Profile(id) => subtree(draft, id) != subtree(stored, id),
        Part::Name(id) => {
            let name = |config: &Config| {
                config
                    .profiles
                    .iter()
                    .find(|each| &each.id == id)
                    .map(|each| each.name.clone())
            };
            name(draft) != name(stored)
        }
        Part::Curve(id) => {
            let curve =
                |config: &Config| config.curves.iter().find(|each| each.id() == id).cloned();
            curve(draft) != curve(stored)
        }
        Part::Setting(control, name) if name.is_empty() => {
            settings(draft.controls.get(control)) != settings(stored.controls.get(control))
        }
        Part::Setting(control, name) => {
            settings(draft.controls.get(control)).get(name)
                != settings(stored.controls.get(control)).get(name)
        }
        Part::Assignment(profile, control) => {
            assignment(draft, profile, control) != assignment(stored, profile, control)
        }
        Part::Sensor(id) => {
            let sensor = |config: &Config| {
                config
                    .sensors
                    .custom
                    .iter()
                    .find(|each| each.id() == id)
                    .cloned()
            };
            sensor(draft) != sensor(stored)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curves::editor::tests::config;
    use serde_json::json;

    /// The base, and two copies of it: ours and theirs, theirs one revision
    /// on.
    fn three() -> (Config, Config, Config) {
        let base = Config {
            revision: 23,
            ..config()
        };
        let theirs = Config {
            revision: 24,
            ..base.clone()
        };
        (base.clone(), base, theirs)
    }

    /// A curve of the fixture changed as `change` says.
    fn changed(config: &mut Config, id: &str, change: impl FnOnce(&mut CurveDef)) {
        if let Some(curve) = config.curves.iter_mut().find(|each| each.id() == id) {
            change(curve);
        }
    }

    fn curve<'a>(config: &'a Config, id: &str) -> Option<&'a CurveDef> {
        config.curves.iter().find(|each| each.id() == id)
    }

    fn ids(config: &Config) -> Vec<&str> {
        config.curves.iter().map(CurveDef::id).collect()
    }

    /// A curve: theirs taken where ours left it, ours kept where theirs left
    /// it, the same change once, and two changes a conflict with ours kept;
    /// "Gespeicherte übernehmen" puts theirs in, and nothing is left to
    /// decide then.
    #[test]
    fn a_curve_is_taken_kept_or_a_conflict() {
        let (base, mut ours, mut theirs) = three();
        changed(&mut theirs, "cpu", |curve| curve.set_name("Prozessor"));
        changed(&mut ours, "case", |curve| curve.set_name("Gehäuse vorn"));
        let merged = merge(&base, &ours, &theirs);
        assert_eq!(merged.conflicts, []);
        assert_eq!(merged.config.revision, 24);
        assert_eq!(
            curve(&merged.config, "cpu").map(CurveDef::name),
            Some("Prozessor")
        );
        assert_eq!(
            curve(&merged.config, "case").map(CurveDef::name),
            Some("Gehäuse vorn")
        );
        // The same change on both sides.
        changed(&mut ours, "cpu", |curve| curve.set_name("Prozessor"));
        assert_eq!(merge(&base, &ours, &theirs).conflicts, []);
        // Two changes of one curve: a conflict, ours kept.
        changed(&mut ours, "cpu", |curve| curve.set_name("CPU leise"));
        let merged = merge(&base, &ours, &theirs);
        assert_eq!(merged.conflicts, [Part::Curve("cpu".to_owned())]);
        assert_eq!(
            curve(&merged.config, "cpu").map(CurveDef::name),
            Some("CPU leise")
        );
        let part = &merged.conflicts[0];
        assert!(differs(&merged.config, &theirs, part));
        let taken = taken(&merged.config, &theirs, part);
        assert_eq!(curve(&taken, "cpu").map(CurveDef::name), Some("Prozessor"));
        assert!(!differs(&taken, &theirs, part));
        assert_eq!(part.subject(), Subject::Curve("cpu".to_owned()));
    }

    /// A curve added on one side stands after what stands before it there;
    /// one deleted on one side and changed on the other is a conflict, the
    /// deletion kept until decided.
    #[test]
    fn a_curve_added_or_deleted_is_a_part_too() {
        let (base, mut ours, mut theirs) = three();
        let mut added = curve(&ours, "cpu").cloned().expect("cpu");
        added.set_id("cpu-2".to_owned());
        ours.curves.insert(1, added);
        let mut theirs_added = curve(&theirs, "case").cloned().expect("case");
        theirs_added.set_id("case-2".to_owned());
        theirs.curves.push(theirs_added);
        let merged = merge(&base, &ours, &theirs);
        assert_eq!(merged.conflicts, []);
        assert_eq!(
            ids(&merged.config),
            ["cpu", "cpu-2", "case", "loud-flat", "case-2"]
        );
        // Deleted here, changed there.
        let (base, mut ours, mut theirs) = three();
        ours.curves.retain(|each| each.id() != "case");
        changed(&mut theirs, "case", |curve| curve.set_name("Front"));
        let merged = merge(&base, &ours, &theirs);
        assert_eq!(merged.conflicts, [Part::Curve("case".to_owned())]);
        assert_eq!(curve(&merged.config, "case"), None);
        let taken = taken(&merged.config, &theirs, &merged.conflicts[0]);
        assert_eq!(ids(&taken), ["cpu", "case", "loud-flat"]);
        // Deleted here, left alone there: gone.
        let (base, mut ours, theirs) = three();
        ours.curves.retain(|each| each.id() != "case");
        let merged = merge(&base, &ours, &theirs);
        assert_eq!(
            (merged.conflicts.len(), ids(&merged.config)),
            (0, vec!["cpu", "loud-flat"])
        );
    }

    fn control<'a>(config: &'a mut Config, id: &str) -> &'a mut ControlConfig {
        config.controls.entry(id.to_owned()).or_default()
    }

    /// An output's settings, setting by setting: "Stillstand" drafted here
    /// and the minimum stored on the page "Ausgänge" come together; the
    /// same setting changed on both is a conflict of that output, and taking
    /// the stored one takes that setting alone.
    #[test]
    fn an_output_s_settings_merge_setting_by_setting() {
        let (base, mut ours, mut theirs) = three();
        control(&mut ours, "fan/1").zero_rpm_allowed = Some(true);
        control(&mut theirs, "fan/1").params.minimum = 25.0;
        let merged = merge(&base, &ours, &theirs);
        assert_eq!(merged.conflicts, []);
        let entry = &merged.config.controls["fan/1"];
        assert_eq!(
            (entry.zero_rpm_allowed, entry.params.minimum),
            (Some(true), 25.0)
        );
        // Only theirs, only ours.
        let (base, ours, mut theirs) = three();
        control(&mut theirs, "fan/2").params.offset = 5.0;
        let merged = merge(&base, &ours, &theirs);
        assert_eq!(merged.config.controls["fan/2"].params.offset, 5.0);
        let merged = merge(&base, &theirs, &ours);
        assert_eq!(merged.config.controls["fan/2"].params.offset, 5.0);
        // Both the same.
        assert_eq!(merge(&base, &theirs, &theirs).conflicts, []);
        // The same setting both ways.
        let (base, mut ours, mut theirs) = three();
        control(&mut ours, "fan/1").zero_rpm_allowed = Some(true);
        control(&mut ours, "fan/1").params.offset = 3.0;
        control(&mut theirs, "fan/1").zero_rpm_allowed = Some(false);
        let merged = merge(&base, &ours, &theirs);
        let part = Part::Setting("fan/1".to_owned(), "zero_rpm_allowed".to_owned());
        assert_eq!(merged.conflicts, std::slice::from_ref(&part));
        assert_eq!(part.subject(), Subject::Output("fan/1".to_owned()));
        assert_eq!(merged.config.controls["fan/1"].zero_rpm_allowed, Some(true));
        let taken = taken(&merged.config, &theirs, &part);
        assert_eq!(
            (
                taken.controls["fan/1"].zero_rpm_allowed,
                taken.controls["fan/1"].params.offset
            ),
            (Some(false), 3.0),
            "the stored setting, and the draft's other one kept"
        );
        assert!(!differs(&taken, &theirs, &part));
    }

    fn assigned(config: &mut Config, profile: &str, control: &str, curve: &str) {
        if let Some(found) = config.profiles.iter_mut().find(|each| each.id == profile) {
            found.assignments.insert(
                control.to_owned(),
                Mode::Curve {
                    curve: curve.to_owned(),
                },
            );
        }
    }

    fn follows(config: &Config, profile: &str, control: &str) -> Option<Mode> {
        config
            .profiles
            .iter()
            .find(|each| each.id == profile)
            .and_then(|each| each.assignments.get(control))
            .cloned()
    }

    /// What an output follows, by profile and output: two outputs assigned
    /// on two sides come together, one output assigned two ways is a
    /// conflict, and `auto` is no entry.
    #[test]
    fn assignments_merge_by_profile_and_output() {
        let (base, mut ours, mut theirs) = three();
        assigned(&mut ours, "quiet", "fan/2", "case");
        assigned(&mut theirs, "quiet", "fan/3", "cpu");
        let merged = merge(&base, &ours, &theirs);
        assert_eq!(merged.conflicts, []);
        assert!(follows(&merged.config, "quiet", "fan/2").is_some());
        assert!(follows(&merged.config, "quiet", "fan/3").is_some());
        // The same both ways.
        assigned(&mut ours, "quiet", "fan/3", "cpu");
        assert_eq!(merge(&base, &ours, &theirs).conflicts, []);
        // One output two ways.
        assigned(&mut ours, "quiet", "fan/3", "case");
        let merged = merge(&base, &ours, &theirs);
        let part = Part::Assignment("quiet".to_owned(), "fan/3".to_owned());
        assert_eq!(merged.conflicts, std::slice::from_ref(&part));
        assert_eq!(part.subject(), Subject::Output("fan/3".to_owned()));
        let taken = taken(&merged.config, &theirs, &part);
        assert_eq!(
            follows(&taken, "quiet", "fan/3"),
            Some(Mode::Curve {
                curve: "cpu".to_owned()
            })
        );
        // Handed back as `auto` here and with no entry there: the same.
        let (base, mut ours, mut theirs) = three();
        if let Some(quiet) = ours.profiles.first_mut() {
            quiet.assignments.insert("fan/1".to_owned(), Mode::Auto);
        }
        if let Some(quiet) = theirs.profiles.first_mut() {
            quiet.assignments.remove("fan/1");
        }
        assert_eq!(merge(&base, &ours, &theirs).conflicts, []);
    }

    /// The profile in force switched elsewhere is taken; a profile's name
    /// is a part of its own; a profile deleted on one side and changed on
    /// the other is one conflict with its curves, and taking the stored one
    /// brings it back with them.
    #[test]
    fn profiles_merge_by_name_and_as_a_whole() {
        let (base, mut ours, mut theirs) = three();
        theirs.active_profile = Some("loud".to_owned());
        changed(&mut ours, "cpu", |curve| curve.set_name("CPU leise"));
        let merged = merge(&base, &ours, &theirs);
        assert_eq!(merged.conflicts, []);
        assert_eq!(merged.config.active_profile.as_deref(), Some("loud"));
        // Renamed here, renamed there.
        let (base, mut ours, mut theirs) = three();
        ours.profiles[1].name = "Laut!".to_owned();
        theirs.profiles[1].name = "Sehr laut".to_owned();
        let merged = merge(&base, &ours, &theirs);
        assert_eq!(merged.conflicts, [Part::Name("loud".to_owned())]);
        assert_eq!(merged.config.profiles[1].name, "Laut!");
        let taken = taken(&merged.config, &theirs, &merged.conflicts[0]);
        assert_eq!(taken.profiles[1].name, "Sehr laut");
        // Renamed on one side only.
        let merged = merge(&base, &base, &theirs);
        assert_eq!(merged.config.profiles[1].name, "Sehr laut");
        // Deleted here, its curve changed there.
        let (base, mut ours, mut theirs) = three();
        ours.profiles.retain(|each| each.id != "loud");
        ours.curves.retain(|each| each.profile() != "loud");
        changed(&mut theirs, "loud-flat", |curve| curve.set_name("Fest 80"));
        let merged = merge(&base, &ours, &theirs);
        let part = Part::Profile("loud".to_owned());
        assert_eq!(merged.conflicts, std::slice::from_ref(&part));
        assert_eq!(part.subject(), Subject::Profile("loud".to_owned()));
        assert_eq!(merged.config.profiles.len(), 1);
        assert_eq!(curve(&merged.config, "loud-flat"), None);
        let taken = super::taken(&merged.config, &theirs, &part);
        assert_eq!(taken.profiles.len(), 2);
        assert_eq!(
            curve(&taken, "loud-flat").map(CurveDef::name),
            Some("Fest 80")
        );
        assert!(!differs(&taken, &theirs, &part));
        // Deleted here, left alone there: gone, its curves with it.
        let (base, mut ours, theirs) = three();
        ours.profiles.retain(|each| each.id != "loud");
        ours.curves.retain(|each| each.profile() != "loud");
        let merged = merge(&base, &ours, &theirs);
        assert_eq!(merged.conflicts, []);
        assert_eq!(ids(&merged.config), ["cpu", "case"]);
        // Deleted here and put in force there: it runs, so it stays.
        let mut running = theirs.clone();
        running.active_profile = Some("loud".to_owned());
        let merged = merge(&base, &ours, &running);
        assert_eq!(merged.conflicts, []);
        assert_eq!(merged.config.profiles.len(), 2);
    }

    fn sensor(id: &str, name: &str) -> CustomSensor {
        serde_json::from_value(json!({
            "type": "offset", "id": id, "name": name,
            "sensor": "cpu/0/temp/package", "offset": { "kind": "absolute", "celsius": 2 }
        }))
        .expect("a custom sensor")
    }

    /// A custom sensor, by its identifier: theirs, ours, the same, and a
    /// conflict.
    #[test]
    fn a_custom_sensor_is_taken_kept_or_a_conflict() {
        let (mut base, _, _) = three();
        base.sensors.custom = vec![sensor("custom/a", "A"), sensor("custom/b", "B")];
        let (mut ours, mut theirs) = (base.clone(), base.clone());
        theirs.revision = 24;
        theirs.sensors.custom[0] = sensor("custom/a", "A2");
        ours.sensors.custom[1] = sensor("custom/b", "B2");
        let merged = merge(&base, &ours, &theirs);
        assert_eq!(merged.conflicts, []);
        let names: Vec<&str> = merged
            .config
            .sensors
            .custom
            .iter()
            .map(CustomSensor::name)
            .collect();
        assert_eq!(names, ["A2", "B2"]);
        ours.sensors.custom[0] = sensor("custom/a", "A2");
        assert_eq!(merge(&base, &ours, &theirs).conflicts, []);
        ours.sensors.custom[0] = sensor("custom/a", "A3");
        let merged = merge(&base, &ours, &theirs);
        let part = Part::Sensor("custom/a".to_owned());
        assert_eq!(merged.conflicts, std::slice::from_ref(&part));
        assert_eq!(part.subject(), Subject::Sensor("custom/a".to_owned()));
        let taken = taken(&merged.config, &theirs, &part);
        assert_eq!(taken.sensors.custom[0].name(), "A2");
    }

    /// What the editor has no field for is theirs: the cycle stored
    /// elsewhere comes into the draft, and is not lost on the next store.
    #[test]
    fn what_the_editor_does_not_edit_is_theirs() {
        let (base, mut ours, mut theirs) = three();
        theirs.general.cycle_ms = 500;
        theirs
            .sensors
            .names
            .insert("cpu/0/temp/package".to_owned(), "Kern".to_owned());
        changed(&mut ours, "cpu", |curve| curve.set_name("CPU leise"));
        let merged = merge(&base, &ours, &theirs);
        assert_eq!(merged.config.general.cycle_ms, 500);
        assert_eq!(merged.config.sensors.names.len(), 1);
        assert_eq!(merged.conflicts, []);
    }
}
