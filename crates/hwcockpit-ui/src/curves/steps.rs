// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What one step on the undo stack did, read off the documents on
//! either side of it. The undo button names it, and undo and redo put that curve on the
//! workbench when it is not there. And the curves a draft changes,
//! which the question on closing the window with a draft
//! unsaved names (`shell/closing.rs`).

use std::collections::{BTreeMap, BTreeSet};

use hwcockpit_config::{Config, CurveDef};

/// What kind of change a step was, in the catalogue's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum What {
    PointMoved,
    PointAdded,
    PointRemoved,
    Renamed,
    Kind,
    Source,
    CurveChanged,
    CurveAdded,
    CurveRemoved,
    Output,
    Assigned,
    SensorAdded,
    SensorRemoved,
    SensorChanged,
    ProfileAdded,
    ProfileRenamed,
    ProfileRemoved,
    Discarded,
    /// "Neu laden": what is stored in place of the draft (ADR-0243).
    Reloaded,
    Changed,
}

impl What {
    /// The word the step's sentence in the catalogue switches on.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::PointMoved => "point_moved",
            Self::PointAdded => "point_added",
            Self::PointRemoved => "point_removed",
            Self::Renamed => "renamed",
            Self::Kind => "kind",
            Self::Source => "source",
            Self::CurveChanged => "curve_changed",
            Self::CurveAdded => "curve_added",
            Self::CurveRemoved => "curve_removed",
            Self::Output => "output",
            Self::Assigned => "assigned",
            Self::SensorAdded => "sensor_added",
            Self::SensorRemoved => "sensor_removed",
            Self::SensorChanged => "sensor_changed",
            Self::ProfileAdded => "profile_added",
            Self::ProfileRenamed => "profile_renamed",
            Self::ProfileRemoved => "profile_removed",
            Self::Discarded => "discarded",
            Self::Reloaded => "reloaded",
            Self::Changed => "changed",
        }
    }
}

/// One step, and what it was made to (`Step`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Step {
    pub(crate) what: What,
    /// The curve it was made to, by identifier.
    pub(crate) curve: Option<String>,
    /// The custom sensor it was made to, by identifier.
    pub(crate) sensor: Option<String>,
    /// What that curve, sensor or profile was called once it was made.
    pub(crate) name: Option<String>,
}

impl Step {
    /// A step that names nothing.
    pub(crate) fn of(what: What) -> Self {
        Self {
            what,
            curve: None,
            sensor: None,
            name: None,
        }
    }

    fn curve(what: What, curve: &CurveDef) -> Self {
        Self {
            curve: Some(curve.id().to_owned()),
            name: Some(curve.name().to_owned()),
            ..Self::of(what)
        }
    }

    fn sensor(what: What, id: &str, name: &str) -> Self {
        Self {
            sensor: Some(id.to_owned()),
            name: Some(if name.is_empty() { id } else { name }.to_owned()),
            ..Self::of(what)
        }
    }

    fn named(what: What, name: &str) -> Self {
        Self {
            name: Some(name.to_owned()),
            ..Self::of(what)
        }
    }
}

/// What changed about one curve, the most telling difference first.
fn curve_change(before: &CurveDef, after: &CurveDef) -> What {
    if std::mem::discriminant(before) != std::mem::discriminant(after) {
        return What::Kind;
    }
    if before.name() != after.name() {
        return What::Renamed;
    }
    if let (Some(was), Some(now)) = (before.sensor(), after.sensor())
        && was != now
    {
        return What::Source;
    }
    if let (CurveDef::Graph { points: was, .. }, CurveDef::Graph { points: now, .. }) =
        (before, after)
    {
        if now.len() > was.len() {
            return What::PointAdded;
        }
        if now.len() < was.len() {
            return What::PointRemoved;
        }
        if was != now {
            return What::PointMoved;
        }
    }
    What::CurveChanged
}

/// What one step changed, read off the documents on either side of it;
/// `on_bench` is the curve on the workbench when it was made.
pub(crate) fn step_of(before: &Config, after: &Config, on_bench: Option<&str>) -> Step {
    let ids = |config: &Config| {
        config
            .profiles
            .iter()
            .map(|each| each.id.clone())
            .collect::<Vec<_>>()
    };
    if ids(before) != ids(after)
        && let Some(step) = profile_change(before, after)
    {
        return step;
    }
    let was: BTreeMap<&str, &CurveDef> =
        before.curves.iter().map(|each| (each.id(), each)).collect();
    let now: BTreeSet<&str> = after.curves.iter().map(CurveDef::id).collect();
    let added: Vec<&CurveDef> = after
        .curves
        .iter()
        .filter(|each| !was.contains_key(each.id()))
        .collect();
    let removed: Vec<&CurveDef> = before
        .curves
        .iter()
        .filter(|each| !now.contains(each.id()))
        .collect();
    let changed: Vec<&CurveDef> = after
        .curves
        .iter()
        .filter(|each| was.get(each.id()).is_some_and(|old| *old != *each))
        .collect();
    if added.len() + removed.len() + changed.len() > 1 {
        return Step::of(What::Changed);
    }
    if let Some(made) = added.first() {
        return Step::curve(What::CurveAdded, made);
    }
    if let Some(gone) = removed.first() {
        return Step::curve(What::CurveRemoved, gone);
    }
    if let Some(edited) = changed.first()
        && let Some(old) = was.get(edited.id())
    {
        return Step::curve(curve_change(old, edited), edited);
    }

    let sensors_before = &before.sensors.custom;
    let sensors_after = &after.sensors.custom;
    let sensor_was: BTreeMap<&str, _> = sensors_before
        .iter()
        .map(|each| (each.id(), each))
        .collect();
    let sensor_now: BTreeSet<&str> = sensors_after
        .iter()
        .map(hwcockpit_config::CustomSensor::id)
        .collect();
    let new: Vec<_> = sensors_after
        .iter()
        .filter(|each| !sensor_was.contains_key(each.id()))
        .collect();
    let gone: Vec<_> = sensors_before
        .iter()
        .filter(|each| !sensor_now.contains(each.id()))
        .collect();
    let altered: Vec<_> = sensors_after
        .iter()
        .filter(|each| {
            sensor_was
                .get(each.id())
                .is_some_and(|prior| *prior != *each)
        })
        .collect();
    if new.len() + gone.len() + altered.len() > 1 {
        return Step::of(What::Changed);
    }
    if let Some(sensor) = new.first() {
        return Step::sensor(What::SensorAdded, sensor.id(), sensor.name());
    }
    if let Some(sensor) = gone.first() {
        return Step::sensor(What::SensorRemoved, sensor.id(), sensor.name());
    }
    if let Some(sensor) = altered.first() {
        return Step::sensor(What::SensorChanged, sensor.id(), sensor.name());
    }

    let bench = after.curves.iter().find(|each| Some(each.id()) == on_bench);
    let at = |what: What| bench.map_or_else(|| Step::of(what), |bench| Step::curve(what, bench));
    if before.controls != after.controls {
        return at(What::Output);
    }
    if let Some(step) = profile_change(before, after) {
        return step;
    }
    if before.profiles != after.profiles {
        return at(What::Assigned);
    }
    at(What::Changed)
}

/// A profile made, renamed or deleted between two documents (ADR-0192), or
/// nothing where the profiles are the same ones under the same names.
fn profile_change(before: &Config, after: &Config) -> Option<Step> {
    let was: BTreeMap<&str, &str> = before
        .profiles
        .iter()
        .map(|each| (each.id.as_str(), each.name.as_str()))
        .collect();
    let now: BTreeSet<&str> = after.profiles.iter().map(|each| each.id.as_str()).collect();
    let added: Vec<_> = after
        .profiles
        .iter()
        .filter(|each| !was.contains_key(each.id.as_str()))
        .collect();
    let removed: Vec<_> = before
        .profiles
        .iter()
        .filter(|each| !now.contains(each.id.as_str()))
        .collect();
    let renamed: Vec<_> = after
        .profiles
        .iter()
        .filter(|each| {
            was.get(each.id.as_str())
                .is_some_and(|old| *old != each.name)
        })
        .collect();
    if added.len() + removed.len() + renamed.len() > 1 {
        return Some(Step::of(What::Changed));
    }
    if let Some(made) = added.first() {
        return Some(Step::named(What::ProfileAdded, &made.name));
    }
    if let Some(gone) = removed.first() {
        return Some(Step::named(What::ProfileRemoved, &gone.name));
    }
    renamed
        .first()
        .map(|named| Step::named(What::ProfileRenamed, &named.name))
}

/// The curves a draft changes against what is stored, by name - the
/// identifier where a curve has none -: the changed and added ones in the
/// draft's order, then the removed ones. None while either
/// document is missing, and none where only something other than a curve
/// changed.
pub(crate) fn unsaved_curves(saved: Option<&Config>, draft: Option<&Config>) -> Vec<String> {
    let (Some(saved), Some(draft)) = (saved, draft) else {
        return Vec::new();
    };
    let named = |curve: &CurveDef| {
        if curve.name().is_empty() {
            curve.id().to_owned()
        } else {
            curve.name().to_owned()
        }
    };
    let stored: BTreeMap<&str, &CurveDef> =
        saved.curves.iter().map(|each| (each.id(), each)).collect();
    let kept: BTreeSet<&str> = draft.curves.iter().map(CurveDef::id).collect();
    let changed = draft.curves.iter().filter(|curve| {
        stored
            .get(curve.id())
            .is_none_or(|before| *before != *curve)
    });
    let removed = saved
        .curves
        .iter()
        .filter(|curve| !kept.contains(curve.id()));
    changed.chain(removed).map(named).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curves::editor::tests::config;

    fn graph_points<'a>(config: &'a mut Config, id: &str) -> &'a mut Vec<hwcockpit_config::Point> {
        match config
            .curves
            .iter_mut()
            .find(|each| each.id() == id)
            .expect("the curve")
        {
            CurveDef::Graph { points, .. } => points,
            _ => panic!("a graph"),
        }
    }

    /// A step names the curve it changed
    /// and how; two curves at once are several changes.
    #[test]
    fn a_step_names_what_it_changed() {
        let before = config();
        let mut after = before.clone();
        graph_points(&mut after, "cpu")[0].percent = 25.0;
        let step = step_of(&before, &after, None);
        assert_eq!(step.what, What::PointMoved);
        assert_eq!(step.curve.as_deref(), Some("cpu"));
        assert_eq!(step.name.as_deref(), Some("CPU"));

        graph_points(&mut after, "case").push(hwcockpit_config::Point {
            celsius: 90.0,
            percent: 100.0,
        });
        assert_eq!(step_of(&before, &after, None).what, What::Changed);

        let mut renamed = before.clone();
        renamed.curves[0].set_name("Prozessor");
        assert_eq!(step_of(&before, &renamed, None).what, What::Renamed);
    }

    /// The curves a draft changes: none while
    /// the draft is what is stored or either is missing.
    #[test]
    fn no_curve_is_unsaved_while_the_draft_is_what_is_stored() {
        let stored = config();
        let none: Vec<String> = Vec::new();
        assert_eq!(unsaved_curves(Some(&stored), Some(&stored)), none);
        assert_eq!(unsaved_curves(None, None), none);
        assert_eq!(unsaved_curves(Some(&stored), None), none);
    }

    /// The changed and added ones in the draft's order, an unnamed one by
    /// its identifier, then the removed.
    #[test]
    fn the_unsaved_curves_are_the_changed_and_added_then_the_removed() {
        let stored = config();
        let mut draft = stored.clone();
        // "cpu" goes, "case" is changed, and a curve without a name comes.
        draft.curves.retain(|each| each.id() != "cpu");
        graph_points(&mut draft, "case")[0].percent = 90.0;
        let mut new = draft.curves[0].clone();
        if let CurveDef::Graph { id, name, .. } = &mut new {
            "new".clone_into(id);
            name.clear();
        }
        draft.curves.push(new);
        assert_eq!(
            unsaved_curves(Some(&stored), Some(&draft)),
            ["Gehäuse", "new", "CPU"]
        );
    }

    /// A graph of these points.
    fn a_graph(id: &str, name: &str, points: serde_json::Value) -> serde_json::Value {
        let mut graph = serde_json::json!({
            "type": "graph", "id": id, "name": name, "profile": "p1", "sensor": "temp/0",
            "hysteresis": { "celsius": 0, "ignore_at_limits": true },
        });
        graph["points"] = points;
        graph
    }

    /// The document "what one step of undo did" starts from.
    fn before() -> Config {
        crate::contents::tests::a_config(serde_json::json!({ "curves": [
            a_graph("c1", "CPU leise", serde_json::json!([[30, 20], [70, 50]])),
            a_graph("c2", "Gehäuse", serde_json::json!([[30, 20], [70, 50]])),
        ] }))
    }

    /// The same document with the first curve's points replaced.
    fn with_points(points: serde_json::Value) -> Config {
        crate::contents::tests::a_config(serde_json::json!({ "curves": [
            a_graph("c1", "CPU leise", points),
            a_graph("c2", "Gehäuse", serde_json::json!([[30, 20], [70, 50]])),
        ] }))
    }

    /// Tells a point added, removed and moved apart.
    #[test]
    fn a_point_added_removed_and_moved_are_told_apart() {
        let before = before();
        let three = with_points(serde_json::json!([[30, 20], [50, 30], [70, 50]]));
        assert_eq!(step_of(&before, &three, None).what, What::PointAdded);
        let one = with_points(serde_json::json!([[30, 20]]));
        assert_eq!(step_of(&before, &one, None).what, What::PointRemoved);
        let moved = with_points(serde_json::json!([[30, 20], [70, 90]]));
        assert_eq!(step_of(&before, &moved, None).what, What::PointMoved);
    }

    /// "gives a change to an output to the curve on the workbench": whether
    /// an output may stand still is changed in a curve's panel, and that
    /// curve is where undo shows it.
    #[test]
    fn a_change_to_an_output_is_given_to_the_curve_on_the_workbench() {
        let before = before();
        let mut after = before.clone();
        after.controls.insert(
            "pwm/0".to_owned(),
            hwcockpit_config::ControlConfig {
                zero_rpm_allowed: Some(true),
                ..hwcockpit_config::ControlConfig::default()
            },
        );
        assert_eq!(
            step_of(&before, &after, Some("c2")),
            Step {
                what: What::Output,
                curve: Some("c2".to_owned()),
                sensor: None,
                name: Some("Gehäuse".to_owned()),
            }
        );
    }

    /// None where only something other than a curve changed.
    #[test]
    fn no_curve_is_unsaved_where_only_something_else_changed() {
        let stored = config();
        let mut draft = stored.clone();
        draft.profiles[1].name = "Lauter".to_owned();
        assert_eq!(
            unsaved_curves(Some(&stored), Some(&draft)),
            Vec::<String>::new()
        );
    }
}
