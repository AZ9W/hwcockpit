// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the blocks of the page "Ausgänge" are handed, and the reckoning
//! behind it: the rest.
//!
//! Two parts of that file stood elsewhere before this page was built and
//! stay there: what keeps an output with its board once a profile drives it
//! (`crate::owed`, for "Lüfter dieser Kurve") and what the system state's
//! small cards read of an output's source (`pages/overview/held.rs`, with
//! [`Reading`] and the shared helpers `curve_what`, `source_note` and
//! `source_of`). This module builds on both: an output's row
//! ([`state_of`]), the picture's lanes and lines ([`sources_of`],
//! [`links_of`], [`wires_of`]), the block "Verhalten" ([`behaviour_of`] and
//! the patches a change of it writes) and a name and role
//! ([`with_identity`]). And the one rule for whether a stored change is
//! heard now, which decides between the question after it and a receipt:
//! for a change of an output's behaviour here ([`tuned_in_force`]), and for
//! a store of the curve editor ([`store_heard`], ADR-0242), built on it.
//!
//! Arithmetic only: the page reads the model and the stored configuration
//! and hands them in.

use std::collections::{BTreeMap, BTreeSet};

use egui::{Pos2, Rect, pos2};
use hwcockpit_config::{
    Calibration, Config, ControlConfig, CurveDef, FanRole, Mode, OnError, Profile,
};
use hwcockpit_ipc::{ControlInfo, SensorInfo, ValueQuality};

use crate::curves::derivations::Standing;
use crate::curves::math::{in_rpm, output_at};
use crate::curves::shape::{fallback_floor, may_stand};
use crate::owed::{Known, proof_owed_by, tachometer_of};
use crate::pages::overview::figures::short;
use crate::pages::overview::held::{Reading, curve_of, curve_what, doing, sole_sensor, source_of};
use crate::words::Words;

/// One change of an output's behaviour: a ramp in seconds for the full range,
/// nothing for no limit; the offset or the minimum in per cent; the hold time
/// in seconds, nothing for the default; or the calibration's start and stop
/// taken over (ADR-0108, ADR-0113, ADR-0205).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Tuned {
    Rise(Option<f64>),
    Fall(Option<f64>),
    Offset(f64),
    Minimum(f64),
    Hold(Option<f64>),
    Measured { start: f64, stop: f64 },
}

/// What holds the minimum below a hundred.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum MinimumCap {
    #[default]
    None,
    /// A fixed error behaviour (`on_error`).
    Fallback,
    /// A profile that holds the pump by hand.
    Manual,
}

/// The shortest ramp the block offers, in seconds for the full range: a
/// hundred per cent a second, the most the service takes (`RAMP_SHORTEST_S`).
pub(crate) const RAMP_SHORTEST_S: f64 = 1.0;

/// The longest, two minutes (`RAMP_LONGEST_S`); a longer one in the file is
/// shown as it stands.
pub(crate) const RAMP_LONGEST_S: f64 = 120.0;

/// Where a ramp starts when it is switched on (`RAMP_START_S`).
pub(crate) const RAMP_START_S: f64 = 10.0;

/// The bounds of an offset, in per cent (`OFFSET_LOWEST`, `OFFSET_HIGHEST`).
pub(crate) const OFFSET_LOWEST: f64 = -100.0;
pub(crate) const OFFSET_HIGHEST: f64 = 100.0;

/// A stored limit in per cent a second as the block shows it: the seconds the
/// full range takes, to a tenth; nothing for no limit, or none in effect
/// (`ramp_seconds`).
pub(crate) fn ramp_seconds(per_second: Option<f32>) -> Option<f64> {
    let per_second = f64::from(per_second?);
    if !per_second.is_finite() || per_second <= 0.0 {
        return None;
    }
    Some((1000.0 / per_second).round() / 10.0)
}

/// Seconds for the full range as the per cent a second the engine counts
/// (`ramp_per_second`).
pub(crate) fn ramp_per_second(seconds: f64) -> f64 {
    100.0 / seconds
}

/// A typed number of seconds as the block takes it: to a tenth, inside the
/// bounds it offers.
pub(crate) fn typed_ramp(seconds: f64) -> f64 {
    ((seconds * 10.0).round() / 10.0).clamp(RAMP_SHORTEST_S, RAMP_LONGEST_S)
}

/// A typed duty as the block takes it: whole per cent, inside its bounds
/// (`typed_percent`).
pub(crate) fn typed_percent(percent: f64, low: f64, high: f64) -> f64 {
    percent.round().clamp(low, high)
}

/// A start or stop duty as the engine applies it, and whether the
/// calibration measured that very duty.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Duty {
    pub(crate) percent: f64,
    pub(crate) measured: bool,
}

/// What the block "Verhalten" shows of one output, and the bounds its fields
/// take (`Behaviour`, ADR-0108).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Behaviour {
    pub(crate) rise: Option<f64>,
    pub(crate) fall: Option<f64>,
    pub(crate) offset: f64,
    pub(crate) minimum: f64,
    pub(crate) minimum_lowest: f64,
    pub(crate) minimum_highest: f64,
    pub(crate) minimum_cap: MinimumCap,
    pub(crate) pump: bool,
    pub(crate) start: Option<Duty>,
    pub(crate) stop: Option<Duty>,
    /// The hold time as stored; nothing for the default (ADR-0205).
    pub(crate) hold: Option<f64>,
    pub(crate) calibrated: bool,
    /// The start and stop to take over from the calibration, where the
    /// engine applies others or none (ADR-0113).
    pub(crate) offer: Option<(f64, f64)>,
}

/// The block "Verhalten" for one output, read out of the stored
/// configuration: the bounds of the minimum mirror what the
/// service refuses.
pub(crate) fn behaviour_of(control: &str, config: Option<&Config>) -> Behaviour {
    let entry = config.and_then(|config| config.controls.get(control));
    let params = entry.map(|entry| &entry.params);
    let pump = entry.is_some_and(|entry| entry.role == Some(FanRole::Pump));
    let lowest = if pump { 1.0 } else { 0.0 };
    let mut highest = 100.0;
    let mut cap = MinimumCap::None;
    if let Some(OnError::Fixed(fixed)) = entry.and_then(|entry| entry.on_error) {
        let fixed = f64::from(fixed);
        if fixed < highest {
            highest = fixed;
            cap = MinimumCap::Fallback;
        }
    }
    if pump {
        for profile in config.map_or(&[][..], |config| &config.profiles[..]) {
            if let Some(Mode::Manual { percent }) = profile.assignments.get(control) {
                let percent = f64::from(*percent);
                if percent < highest {
                    highest = percent;
                    cap = MinimumCap::Manual;
                }
            }
        }
    }
    let calibration = entry.and_then(|entry| entry.calibration.as_ref());
    let duty = |set: Option<f32>, measured: Option<f32>| {
        set.map(|set| Duty {
            percent: f64::from(set),
            measured: measured == Some(set),
        })
    };
    let start = params.and_then(|params| params.start);
    let stop = params.and_then(|params| params.stop);
    let offer = calibration.filter(|_| !pump).and_then(|measured| {
        let agrees = start == Some(measured.start) && stop == Some(measured.stop);
        (!agrees).then_some((f64::from(measured.start), f64::from(measured.stop)))
    });
    Behaviour {
        rise: ramp_seconds(params.and_then(|params| params.step_up)),
        fall: ramp_seconds(params.and_then(|params| params.step_down)),
        offset: params.map_or(0.0, |params| f64::from(params.offset)),
        minimum: params.map_or(0.0, |params| f64::from(params.minimum)),
        minimum_lowest: lowest,
        // A file the service would refuse cannot leave the field with no
        // range.
        minimum_highest: f64::max(lowest, highest),
        minimum_cap: cap,
        pump,
        start: duty(start, calibration.map(|measured| measured.start)),
        stop: duty(stop, calibration.map(|measured| measured.stop)),
        hold: params.and_then(|params| params.hold_s).map(f64::from),
        calibrated: calibration.is_some(),
        offer,
    }
}

/// The parameters the block sets, by their names in the file (`Tunable`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tunable {
    StepUp,
    StepDown,
    Offset,
    Minimum,
    HoldS,
    Start,
    Stop,
}

/// One parameter as it is to be written: a number, or nothing for "take it
/// out" (`ParamPatch`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ParamPatch {
    pub(crate) key: Tunable,
    pub(crate) value: Option<f64>,
}

/// A change of the block as what is written into the file, one parameter per
/// patch - two for the measurement taken over.
pub(crate) fn patches_of(change: &Tuned) -> Vec<ParamPatch> {
    let patch = |key, value| ParamPatch { key, value };
    match *change {
        Tuned::Measured { start, stop } => vec![
            patch(Tunable::Start, Some(start)),
            patch(Tunable::Stop, Some(stop)),
        ],
        Tuned::Rise(seconds) => vec![patch(Tunable::StepUp, seconds.map(ramp_per_second))],
        Tuned::Fall(seconds) => vec![patch(Tunable::StepDown, seconds.map(ramp_per_second))],
        Tuned::Offset(percent) => vec![patch(Tunable::Offset, (percent != 0.0).then_some(percent))],
        Tuned::Minimum(percent) => {
            vec![patch(Tunable::Minimum, (percent != 0.0).then_some(percent))]
        }
        // Nothing is the default, which the file leaves out; nought is a hold
        // time of none, and stored (ADR-0205).
        Tuned::Hold(seconds) => vec![patch(Tunable::HoldS, seconds)],
    }
}

/// What stands in the file for that parameter now - the patch that puts it
/// back, for "Zurücknehmen".
pub(crate) fn standing_patch(config: &Config, control: &str, key: Tunable) -> ParamPatch {
    let params = config.controls.get(control).map(|entry| &entry.params);
    let value = params.and_then(|params| match key {
        Tunable::StepUp => params.step_up,
        Tunable::StepDown => params.step_down,
        // Nought is left out where the file leaves it out (`is_zero`).
        Tunable::Offset => Some(params.offset).filter(|offset| *offset != 0.0),
        Tunable::Minimum => Some(params.minimum).filter(|minimum| *minimum != 0.0),
        Tunable::HoldS => params.hold_s,
        Tunable::Start => params.start,
        Tunable::Stop => params.stop,
    });
    ParamPatch {
        key,
        value: value.map(f64::from),
    }
}

/// A configuration with these parameters of one output changed, and nothing
/// else.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a duty or a time, as the file keeps it"
)]
pub(crate) fn with_patches(config: &Config, control: &str, patches: &[ParamPatch]) -> Config {
    let mut next = config.clone();
    let entry = next.controls.entry(control.to_owned()).or_default();
    for patch in patches {
        let value = patch.value.map(|value| value as f32);
        let params = &mut entry.params;
        match patch.key {
            Tunable::StepUp => params.step_up = value,
            Tunable::StepDown => params.step_down = value,
            Tunable::Offset => params.offset = value.unwrap_or(0.0),
            Tunable::Minimum => params.minimum = value.unwrap_or(0.0),
            Tunable::HoldS => params.hold_s = value,
            Tunable::Start => params.start = value,
            Tunable::Stop => params.stop = value,
        }
    }
    next
}

/// The field of the command line's `floor` that carries a change of the block
/// where it lowers the floor the output is held at - a pump, or a fan that may
/// not stand still (ADR-0251) -, judged as the service judges it
/// (`hwcockpit_config::FloorTaken`) against what is stored: the minimum typed,
/// or the stop threshold of the measurement taken over. Only the right to
/// manage may lower it; a session without it hands that field to the command
/// line run elevated (ADR-0263). Nothing for a change that leaves the floor
/// where it is or raises it, and for every other change of the block, which is
/// no floor.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a duty, as the file keeps it"
)]
pub(crate) fn floor_lowered_by(
    config: &Config,
    control: &str,
    change: &Tuned,
) -> Option<hwcockpit_config::FloorChange> {
    let field = match *change {
        Tuned::Minimum(percent) => hwcockpit_config::FloorChange::Minimum(percent as f32),
        Tuned::Measured { stop, .. } => hwcockpit_config::FloorChange::Stop(Some(stop as f32)),
        Tuned::Rise(_) | Tuned::Fall(_) | Tuned::Offset(_) | Tuned::Hold(_) => return None,
    };
    let after = with_patches(config, control, &patches_of(change));
    hwcockpit_config::FloorTaken::Floor
        .by(config.controls.get(control), after.controls.get(control))
        .then_some(field)
}

/// A configuration with one output's name and role changed, and nothing else
/// (`with_identity`): a blank name takes the given one away; the pump role is
/// never given or taken here. The role "CPU" taken off an output whose
/// standstill nobody decided writes "may not stand still" beside the new role,
/// so that the fan keeps turning and the change takes no floor away
/// (`crate::presets::give_role`, ADR-0271) - which the service then takes from
/// a session that may only operate.
pub(crate) fn with_identity(
    config: &Config,
    control: &str,
    name: &str,
    role: Option<FanRole>,
) -> Config {
    let mut next = config.clone();
    let before_pump = config
        .controls
        .get(control)
        .is_some_and(|entry| entry.role == Some(FanRole::Pump));
    let entry: &mut ControlConfig = next.controls.entry(control.to_owned()).or_default();
    let given = name.trim();
    entry.name = (!given.is_empty()).then(|| given.to_owned());
    if !before_pump && role != Some(FanRole::Pump) {
        crate::presets::give_role(entry, role);
    }
    next
}

/// Whether a change of this output's behaviour is heard now: the running
/// profile drives it and the machine is not with its BIOS.
pub(crate) fn tuned_in_force(config: Option<&Config>, control: &str, released: bool) -> bool {
    let Some(config) = config.filter(|_| !released) else {
        return false;
    };
    running_profile(config)
        .and_then(|profile| profile.assignments.get(control))
        .is_some_and(|mode| !matches!(mode, Mode::Auto))
}

/// Whether a change of this curve is heard now (ADR-0242): an output of the
/// running profile follows it - itself, or through a mix that takes it or a
/// sync curve that copies an output following it - and the machine is not
/// with its BIOS. The rule of [`tuned_in_force`] for a curve, so that the
/// curve editor asks after a store where this page would.
pub(crate) fn curve_in_force(config: Option<&Config>, curve: &str, released: bool) -> bool {
    config
        .filter(|_| !released)
        .is_some_and(|config| followed_now(config).contains(curve))
}

/// How a store of the curve editor reaches the fans (ADR-0242), read off
/// the document stored before it and the one stored by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Heard {
    /// An output of the running profile is driven differently from now on:
    /// the question after the store.
    Now,
    /// One would be, but every output is with the BIOS.
    Released,
    /// Nothing it changed drives an output of the running profile.
    Nowhere,
}

/// How a store reaches the fans (ADR-0242): heard [`Heard::Now`] where what
/// drives an output of the running profile differs between the two
/// documents - which curve or fixed duty an output gets, a curve one
/// follows ([`curve_in_force`]), the settings of an output the profile
/// drives ([`tuned_in_force`]), or a custom sensor such a curve reads - and
/// the machine is not with its BIOS. A curve's name is part of the curve,
/// so renaming one an output follows is heard as well; a profile's name and
/// whatever no output of the running profile follows is not.
pub(crate) fn store_heard(
    before: Option<&Config>,
    after: Option<&Config>,
    released: bool,
) -> Heard {
    let Some(after) = after else {
        return Heard::Nowhere;
    };
    let nothing = Config::default();
    let before = before.unwrap_or(&nothing);
    if !moves_running(before, after) {
        Heard::Nowhere
    } else if released {
        Heard::Released
    } else {
        Heard::Now
    }
}

/// Whether what drives the running profile's outputs differs between two
/// documents, the machine's BIOS left aside.
fn moves_running(before: &Config, after: &Config) -> bool {
    if before.active_profile != after.active_profile
        || running_profile(before).map(|profile| &profile.assignments)
            != running_profile(after).map(|profile| &profile.assignments)
    {
        return true;
    }
    // Each curve that changed, heard where an output follows it on either
    // side of the store.
    let changed = |id: &str| {
        before.curves.iter().find(|each| each.id() == id)
            != after.curves.iter().find(|each| each.id() == id)
    };
    let curves: BTreeSet<&str> = before
        .curves
        .iter()
        .chain(&after.curves)
        .map(CurveDef::id)
        .collect();
    if curves.into_iter().any(|id| {
        changed(id)
            && (curve_in_force(Some(before), id, false) || curve_in_force(Some(after), id, false))
    }) {
        return true;
    }
    // Each output's settings that changed, heard where the profile drives
    // it - as the page "Ausgänge" asks after a change of its behaviour.
    let controls: BTreeSet<&str> = before
        .controls
        .keys()
        .chain(after.controls.keys())
        .map(String::as_str)
        .collect();
    if controls.into_iter().any(|id| {
        before.controls.get(id) != after.controls.get(id)
            && (tuned_in_force(Some(before), id, false) || tuned_in_force(Some(after), id, false))
    }) {
        return true;
    }
    // Each custom sensor that changed, heard where such a curve reads it.
    let altered = |id: &str| {
        before.sensors.custom.iter().find(|each| each.id() == id)
            != after.sensors.custom.iter().find(|each| each.id() == id)
    };
    read_now(before)
        .union(&read_now(after))
        .any(|id| altered(id))
}

/// The curves the running profile's outputs follow, by identifier: each
/// one an output follows, the inputs of a mix among them, and the curve
/// driving the output a sync curve among them copies - as far as it
/// reaches.
fn followed_now(config: &Config) -> BTreeSet<&str> {
    fn followed(mode: &Mode) -> Option<&str> {
        match mode {
            Mode::Curve { curve } => Some(curve),
            Mode::Auto | Mode::Manual { .. } => None,
        }
    }
    let Some(profile) = running_profile(config) else {
        return BTreeSet::new();
    };
    let mut open: Vec<&str> = profile.assignments.values().filter_map(followed).collect();
    let mut found = BTreeSet::new();
    while let Some(id) = open.pop() {
        if !found.insert(id) {
            continue;
        }
        match config.curves.iter().find(|each| each.id() == id) {
            Some(CurveDef::Mix { curves, .. }) => open.extend(curves.iter().map(String::as_str)),
            Some(CurveDef::Sync { control, .. }) => {
                open.extend(profile.assignments.get(control).and_then(followed));
            }
            _ => {}
        }
    }
    found
}

/// The sensors the curves the running profile's outputs follow read, by
/// identifier: each curve's own, and what a custom sensor among them is
/// computed from - as far as it reaches.
fn read_now(config: &Config) -> BTreeSet<&str> {
    let mut open: Vec<&str> = followed_now(config)
        .into_iter()
        .filter_map(|id| config.curves.iter().find(|each| each.id() == id))
        .filter_map(CurveDef::sensor)
        .collect();
    let mut found = BTreeSet::new();
    while let Some(id) = open.pop() {
        if !found.insert(id) {
            continue;
        }
        if let Some(custom) = config.sensors.custom.iter().find(|each| each.id() == id) {
            open.extend(custom.inputs());
        }
    }
    found
}

/// The profile in force.
pub(crate) fn running_profile(config: &Config) -> Option<&Profile> {
    config
        .profiles
        .iter()
        .find(|profile| Some(&profile.id) == config.active_profile.as_ref())
}

/// What an output is called in the stored configuration (`display_name`): the
/// given name, a blank one none, else the hardware's.
pub(crate) fn display_name(config: Option<&Config>, control: &ControlInfo) -> String {
    config
        .and_then(|config| config.controls.get(&control.id))
        .and_then(|entry| entry.name.as_deref())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map_or_else(|| control.name.clone(), str::to_owned)
}

/// What a fan was measured to do, where it was (`calibration` of `Known`).
pub(crate) fn calibration_of<'a>(config: Option<&'a Config>, id: &str) -> Option<&'a Calibration> {
    config
        .and_then(|config| config.controls.get(id))
        .and_then(|entry| entry.calibration.as_ref())
}

/// One box of the sensors' lane: a sensor some curve reads (`Source`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Source {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) kind: String,
    pub(crate) trust: Option<String>,
}

/// The sensors a curve reads, its inputs' inputs included; a curve already
/// seen reads nothing more.
pub(crate) fn curve_sensors(
    config: &Config,
    curve: &CurveDef,
    seen: &mut BTreeSet<String>,
) -> Vec<String> {
    if !seen.insert(curve.id().to_owned()) {
        return Vec::new();
    }
    if let CurveDef::Mix { curves, .. } = curve {
        return curves
            .iter()
            .filter_map(|id| config.curves.iter().find(|each| each.id() == id))
            .flat_map(|input| curve_sensors(config, input, seen))
            .collect();
    }
    curve.sensor().map(str::to_owned).into_iter().collect()
}

/// The sensors this page shows: the ones the curves read, in the layout's
/// order, and the ones the layout does not have last, as temperatures
/// (`sources_of`).
pub(crate) fn sources_of(config: Option<&Config>, sensors: &[SensorInfo]) -> Vec<Source> {
    let Some(config) = config else {
        return Vec::new();
    };
    let mut found: Vec<String> = Vec::new();
    for curve in &config.curves {
        for id in curve_sensors(config, curve, &mut BTreeSet::new()) {
            if !found.contains(&id) {
                found.push(id);
            }
        }
    }
    let mut sources: Vec<Source> = sensors
        .iter()
        .filter(|sensor| found.contains(&sensor.id))
        .map(|sensor| Source {
            id: sensor.id.clone(),
            name: sensor.name.clone(),
            kind: sensor.kind.clone(),
            trust: sensor.trust.clone(),
        })
        .collect();
    sources.extend(
        found
            .iter()
            .filter(|id| !sensors.iter().any(|sensor| &sensor.id == *id))
            .map(|id| Source {
                id: id.clone(),
                name: short(id),
                kind: "temperature".to_owned(),
                trust: None,
            }),
    );
    sources
}

/// Whether a curve counts in per cent or in revolutions, as the kind of its
/// figure (`curve_kind_of`, F-017).
pub(crate) fn curve_kind_of(curve: &CurveDef) -> &'static str {
    if in_rpm(Some(curve)) { "speed" } else { "load" }
}

/// What a curve asks for right now, in its own unit: a fixed
/// curve its duty, a curve of one sensor its point at the reading, a mix and
/// a sync curve nothing.
pub(crate) fn curve_now(curve: &CurveDef, read: &Reading<'_>) -> Option<f64> {
    if let CurveDef::Flat { percent, .. } = curve {
        return Some(f64::from(*percent));
    }
    let sensor = curve.sensor()?;
    output_at(curve, read.now(sensor)?)
}

/// How many outputs follow a curve in the running profile (`followers`).
pub(crate) fn followers(id: &str, assignments: &BTreeMap<String, Mode>) -> usize {
    assignments
        .values()
        .filter(|mode| matches!(mode, Mode::Curve { curve } if curve == id))
        .count()
}

/// What an output is told to do in the running profile; the board where it
/// names none (`mode_of`, `FIRMWARE`).
pub(crate) fn mode_of(control: &ControlInfo, assignments: &BTreeMap<String, Mode>) -> Mode {
    assignments.get(&control.id).cloned().unwrap_or(Mode::Auto)
}

/// How much of the machine the running profile holds, in words.
pub(crate) fn held_of(
    profile: Option<&Profile>,
    controls: &[ControlInfo],
    words: &dyn Words,
) -> String {
    let taken = profile.map_or(0, |profile| {
        controls
            .iter()
            .filter(|control| {
                profile
                    .assignments
                    .get(&control.id)
                    .is_some_and(|mode| !matches!(mode, Mode::Auto))
            })
            .count()
    });
    words.profile_assigned_said(taken, controls.len())
}

/// How many curves nothing follows.
pub(crate) fn unused_of(curves: &[CurveDef], assignments: &BTreeMap<String, Mode>) -> usize {
    curves
        .iter()
        .filter(|curve| followers(curve.id(), assignments) == 0)
        .count()
}

/// One line of the picture before it is measured (`Link`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Link {
    pub(crate) from: String,
    pub(crate) to: String,
    pub(crate) live: bool,
}

/// The outputs that follow their curve this cycle, by the frame's word
/// (`curving_of`).
pub(crate) fn curving_of(controls: &[ControlInfo], read: &Reading<'_>) -> BTreeSet<String> {
    controls
        .iter()
        .enumerate()
        .filter(|(at, _)| read.why_of(*at) == Some("curve"))
        .map(|(_, control)| control.id.clone())
        .collect()
}

/// What is joined to what in the picture, and which joins are in effect
/// (`links_of`): solid only where the profile is in force and the frame says
/// the output follows that curve now.
pub(crate) fn links_of(
    config: Option<&Config>,
    controls: &[ControlInfo],
    assignments: &BTreeMap<String, Mode>,
    in_force: bool,
    curving: &BTreeSet<String>,
) -> Vec<Link> {
    let Some(config) = config else {
        return Vec::new();
    };
    let effective = |control: &ControlInfo| in_force && curving.contains(&control.id);
    let driving: BTreeSet<&str> = controls
        .iter()
        .filter(|control| effective(control))
        .filter_map(|control| match assignments.get(&control.id) {
            Some(Mode::Curve { curve }) => Some(curve.as_str()),
            _ => None,
        })
        .collect();
    let mut found = Vec::new();
    for curve in &config.curves {
        for sensor in curve_sensors(config, curve, &mut BTreeSet::new()) {
            found.push(Link {
                from: format!("s:{sensor}"),
                to: format!("k:{}", curve.id()),
                live: driving.contains(curve.id()),
            });
        }
    }
    for control in controls {
        if let Some(Mode::Curve { curve }) = assignments.get(&control.id) {
            found.push(Link {
                from: format!("k:{curve}"),
                to: format!("a:{}", control.id),
                live: effective(control),
            });
        }
    }
    found
}

/// One line of the picture, measured: from the right edge of one box to the
/// left edge of the other, each at its middle (`Wire`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Wire {
    pub(crate) from: Pos2,
    pub(crate) to: Pos2,
    pub(crate) live: bool,
}

/// The lines of the picture, measured against the boxes where they stand
/// (`wires_of`): a link whose boxes are not both there is skipped, and none at
/// all is drawn as soon as one box stands left of where its line starts -
/// the lanes under one another.
pub(crate) fn wires_of(links: &[Link], at: &dyn Fn(&str) -> Option<Rect>) -> Vec<Wire> {
    let mut wires = Vec::new();
    for link in links {
        let (Some(a), Some(b)) = (at(&link.from), at(&link.to)) else {
            continue;
        };
        if b.min.x < a.max.x {
            return Vec::new();
        }
        // To a tenth of a pixel.
        let tenth = |value: f32| (value * 10.0).round() / 10.0;
        wires.push(Wire {
            from: pos2(tenth(a.max.x), tenth(a.center().y)),
            to: pos2(tenth(b.min.x), tenth(b.center().y)),
            live: link.live,
        });
    }
    wires
}

/// The outputs another program is writing to, by the frame's word
/// (`foreign_of`, ADR-0065): handed back after its write, or not
/// (`foreign_unreturned`, ADR-0272) - taken back the same way either.
pub(crate) fn foreign_of<'a>(
    controls: &'a [ControlInfo],
    read: &Reading<'_>,
) -> Vec<&'a ControlInfo> {
    controls
        .iter()
        .enumerate()
        .filter(|(at, _)| matches!(read.why_of(*at), Some("foreign" | "foreign_unreturned")))
        .map(|(_, control)| control)
        .collect()
}

/// The outputs a take-back was asked for that the frame still calls foreign
/// (`still_owed`).
pub(crate) fn still_owed(asked: &[String], foreign: &BTreeSet<String>) -> Vec<String> {
    asked
        .iter()
        .filter(|id| foreign.contains(*id))
        .cloned()
        .collect()
}

/// Why an output has the duty it has this cycle, in words; nothing before
/// the frame has said.
pub(crate) fn said_of(
    control: &ControlInfo,
    at: usize,
    read: &Reading<'_>,
    words: &dyn Words,
) -> Option<String> {
    let why = read.why_of(at)?;
    Some(words.reason(why, read.duty_of(at).flatten(), &control.id))
}

/// The part of the duty range in which this fan does not turn, measured
/// facts only.
pub(crate) fn floor_mark(control: &ControlInfo, known: &Known<'_>) -> Option<Duty> {
    let minimum = f64::from(control.min_duty);
    if let Some(start) =
        calibration_of(known.config, &control.id).map(|measured| f64::from(measured.start))
        && start > minimum
    {
        return Some(Duty {
            percent: start,
            measured: true,
        });
    }
    (minimum > 0.0).then_some(Duty {
        percent: minimum,
        measured: false,
    })
}

/// What the standing rules make of this output.
pub(crate) fn standing_of(control: &ControlInfo, known: &Known<'_>) -> Standing {
    Standing {
        id: control.id.clone(),
        name: known.display_name(control),
        allowed: known
            .config
            .is_some_and(|config| may_stand(&config.controls, control)),
        pump: known.role(&control.id) == Some(FanRole::Pump),
        capable: control.supports_zero,
        needs_release: control.stopping_needs_release,
        processor: known.config.is_some_and(|config| {
            crate::curves::derivations::processor_undecided(&config.controls, &control.id)
        }),
        undecided: known.config.is_none_or(|config| {
            config
                .controls
                .get(&control.id)
                .is_none_or(|entry| entry.zero_rpm_allowed.is_none())
        }),
    }
}

/// What this output does when its curve has no reading, and why
/// (`fallback_of`, ADR-0025; ADR-0250 for an output nothing regulates once
/// handed back).
pub(crate) fn fallback_of(
    control: &ControlInfo,
    known: &Known<'_>,
    words: &dyn Words,
) -> (String, String) {
    if known.role(&control.id) == Some(FanRole::Pump) {
        return (words.control_fixed(100.0), words.fallback_pump(&control.id));
    }
    let fixed = known
        .config
        .and_then(|config| config.controls.get(&control.id))
        .and_then(|entry| match entry.on_error {
            Some(OnError::Fixed(fixed)) => Some(f64::from(fixed)),
            _ => None,
        });
    // Nothing regulates it once handed back: full where no fixed duty is
    // stored, as the planner decides it (ADR-0250).
    if fixed.is_none() && control.no_firmware_automatic {
        return (
            words.control_fixed(100.0),
            format!("{} {}", words.fallback_unregulated(), words.fallback_when()),
        );
    }
    let floor = known.config.map_or(f64::from(control.min_duty), |config| {
        fallback_floor(config, control)
    });
    (
        fixed.map_or_else(
            || words.fallback_keeper(&control.id),
            |fixed| words.control_fixed(fixed),
        ),
        format!(
            "{} {}",
            words.fallback_why(fixed, floor, &control.id),
            words.fallback_when()
        ),
    )
}

/// Why there is no number for what this output's curve asks for; nothing
/// where it follows none.
pub(crate) fn asked_missing(
    curve: Option<&CurveDef>,
    read: &Reading<'_>,
    words: &dyn Words,
) -> Option<String> {
    let curve = curve?;
    Some(sole_sensor(curve).map_or_else(
        || words.control_asks_elsewhere().to_owned(),
        |sensor| words.source_gone(&read.sensor_name(sensor)),
    ))
}

/// The status's lists of waiting outputs and the chips asked about, as
/// [`state_of`] takes them, with the temperatures standing still.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Lists {
    pub(crate) unchecked: Vec<String>,
    /// The outputs that wait for a consent of their own because nothing can
    /// check them beforehand (ADR-0252).
    pub(crate) uncheckable: Vec<String>,
    pub(crate) awaiting: Vec<String>,
    pub(crate) asking: Vec<String>,
    pub(crate) unproven: Vec<String>,
    pub(crate) frozen: Vec<String>,
}

/// Everything one output's row says about it (`OutputState`).
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each wait and mark is a fact of its own, as `OutputState` has them"
)]
pub(crate) struct OutputState {
    pub(crate) name: String,
    pub(crate) mode: Mode,
    pub(crate) doing: String,
    /// The curve it follows in the running profile, where it is held.
    pub(crate) curve: Option<(String, String)>,
    pub(crate) running: Option<String>,
    pub(crate) role: Option<FanRole>,
    /// The duty applied this cycle: nothing before the frame has said,
    /// `Some(None)` for an output with its board.
    #[expect(
        clippy::option_option,
        reason = "no frame yet, and an output with its board, are two answers"
    )]
    pub(crate) duty: Option<Option<f64>>,
    pub(crate) why: Option<String>,
    pub(crate) waiting: bool,
    pub(crate) consent: bool,
    /// Whether it waits for a consent of its own (ADR-0252).
    pub(crate) uncheckable: bool,
    pub(crate) chip_waits: bool,
    pub(crate) unproven: bool,
    pub(crate) device_waits: bool,
    pub(crate) speed: Option<f64>,
    pub(crate) tachometer: Option<String>,
    pub(crate) celsius: Option<f64>,
    pub(crate) source_quality: Option<ValueQuality>,
    pub(crate) source_still: bool,
    pub(crate) source_note: Option<String>,
    pub(crate) curve_what: Option<String>,
    pub(crate) asks: Option<String>,
    pub(crate) asks_missing: Option<String>,
    pub(crate) floor: Option<Duty>,
    pub(crate) standing: Standing,
    pub(crate) fallback: (String, String),
    /// Whether its behaviour may be set at all right now.
    pub(crate) open: bool,
    pub(crate) behaviour: Behaviour,
}

impl OutputState {
    /// Whether the configuration names the output a pump - the reason an output
    /// nothing can check gives in its question (ADR-0252).
    pub(crate) fn is_pump(&self) -> bool {
        self.role.is_some_and(FanRole::is_pump)
    }
}

/// What the page reads to work out a row, besides the output and its place.
pub(crate) struct Facts<'a> {
    pub(crate) assignments: &'a BTreeMap<String, Mode>,
    /// The running profile's curves.
    pub(crate) curves: &'a [CurveDef],
    pub(crate) controls: &'a [ControlInfo],
    pub(crate) settable: bool,
    pub(crate) read: &'a Reading<'a>,
    pub(crate) known: &'a Known<'a>,
    pub(crate) running: Option<&'a str>,
    pub(crate) lists: &'a Lists,
}

/// Everything one output's row says about it; positional for the
/// frame, `at` being its place in the layout.
pub(crate) fn state_of(
    control: &ControlInfo,
    at: usize,
    facts: &Facts<'_>,
    words: &dyn Words,
) -> OutputState {
    let mode = mode_of(control, facts.assignments);
    let curve = curve_of(&mode, facts.curves);
    let read = facts.read;
    let known = facts.known;
    let tachometer = tachometer_of(control, known);
    let source = source_of(
        &mode,
        facts.curves,
        facts.controls,
        read,
        known,
        &facts.lists.frozen,
        words,
    );
    let asked = curve.and_then(|curve| curve_now(curve, read));
    let lists = facts.lists;
    OutputState {
        name: known.display_name(control),
        doing: doing(&mode, facts.curves, &control.id, words),
        curve: curve.map(|curve| (curve.id().to_owned(), curve.name().to_owned())),
        running: facts.running.map(str::to_owned),
        role: known.role(&control.id),
        duty: read.duty_of(at),
        why: read.why_of(at).map(str::to_owned),
        waiting: lists.unchecked.contains(&control.id),
        consent: lists.awaiting.contains(&control.id),
        uncheckable: lists.uncheckable.contains(&control.id),
        chip_waits: lists
            .asking
            .iter()
            .any(|prefix| control.id.starts_with(&format!("{prefix}/"))),
        unproven: lists.unproven.contains(&control.id),
        device_waits: proof_owed_by(control, &lists.unproven),
        speed: tachometer.as_deref().and_then(|sensor| read.now(sensor)),
        tachometer: tachometer.as_deref().map(|sensor| read.sensor_name(sensor)),
        celsius: source.celsius,
        source_quality: source.quality,
        source_still: source.still,
        source_note: source.note,
        curve_what: curve.map(|curve| curve_what(curve, facts.controls, read, known, words)),
        asks: curve.zip(asked).map(|(curve, asked)| {
            let kind = curve_kind_of(curve);
            format!(
                "{} {}",
                words.reading(Some(asked), kind),
                words.unit(kind, Some(asked))
            )
        }),
        asks_missing: asked_missing(curve, read, words),
        floor: floor_mark(control, known),
        standing: standing_of(control, known),
        fallback: fallback_of(control, known, words),
        open: control.writable && facts.settable,
        behaviour: behaviour_of(&control.id, known.config),
        mode,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn control(id: &str, extra: &serde_json::Value) -> ControlInfo {
        let mut value = serde_json::json!({
            "id": id, "name": id, "min_duty": 0.0, "supports_zero": true,
            "stopping_needs_release": false, "writable": true
        });
        if let (Some(base), Some(more)) = (value.as_object_mut(), extra.as_object()) {
            base.extend(more.clone());
        }
        serde_json::from_value(value).expect("a control")
    }

    fn config(extra: serde_json::Value) -> Config {
        let mut value = serde_json::to_value(Config::default()).expect("a document");
        let base = serde_json::json!({
            "active_profile": "quiet",
            "profiles": [{ "id": "quiet", "name": "Leise", "assignments": {
                "fan/0": { "mode": "curve", "curve": "cpu" },
                "fan/1": { "mode": "manual", "percent": 45 }
            } }],
            "curves": [
                { "type": "graph", "id": "cpu", "name": "CPU", "profile": "quiet",
                  "sensor": "cpu/0/temp/package", "points": [[30, 20], [80, 100]] },
                { "type": "mix", "id": "both", "name": "Beide", "profile": "quiet",
                  "operation": "max", "curves": ["cpu", "case"] },
                { "type": "graph", "id": "case", "name": "Gehäuse", "profile": "quiet",
                  "sensor": "lpc/temp/1", "points": [[30, 20], [80, 100]] }
            ],
            "controls": {}
        });
        if let Some(document) = value.as_object_mut() {
            for more in [base, extra] {
                if let Some(more) = more.as_object() {
                    document.extend(more.clone());
                }
            }
        }
        serde_json::from_value(value).expect("a configuration")
    }

    /// A ramp is shown as the seconds for the full range, to a tenth, and
    /// stored as per cent a second; a typed one is bounded.
    #[test]
    fn a_ramp_is_said_as_a_time_and_stored_as_a_speed() {
        assert_eq!(ramp_seconds(Some(10.0)), Some(10.0));
        assert_eq!(ramp_seconds(Some(100.0 / 12.3)), Some(12.3));
        assert_eq!(ramp_seconds(Some(0.0)), None);
        assert_eq!(ramp_seconds(None), None);
        assert!((ramp_per_second(20.0) - 5.0).abs() < 1e-12);
        assert!((typed_ramp(0.2) - 1.0).abs() < 1e-12);
        assert!((typed_ramp(500.0) - 120.0).abs() < 1e-12);
        assert!((typed_ramp(12.34) - 12.3).abs() < 1e-12);
        assert!((typed_percent(4.6, 0.0, 100.0) - 5.0).abs() < 1e-12);
        assert!((typed_percent(-150.0, -100.0, 100.0) + 100.0).abs() < 1e-12);
    }

    /// The block reads what is stored, offers a measurement that does not
    /// act yet, and holds a pump's minimum to what a profile holds it at.
    #[test]
    fn the_behaviour_is_read_out_of_the_configuration() {
        let stored = config(serde_json::json!({ "controls": {
            "fan/0": { "params": { "step_down": 5, "offset": -10, "start": 40, "stop": 25 },
                       "calibration": { "start": 30, "stop": 20, "rpm_min": 400,
                                        "rpm_max": 1600, "table": [] } },
            "pump": { "role": "pump", "params": { "minimum": 50 } }
        }, "profiles": [{ "id": "quiet", "name": "Leise", "assignments": {
            "pump": { "mode": "manual", "percent": 70 } } }] }));
        let fan = behaviour_of("fan/0", Some(&stored));
        assert_eq!(fan.rise, None);
        assert_eq!(fan.fall, Some(20.0));
        assert!((fan.offset + 10.0).abs() < 1e-9);
        assert_eq!(
            fan.start,
            Some(Duty {
                percent: 40.0,
                measured: false
            })
        );
        assert_eq!(fan.offer, Some((30.0, 20.0)));
        assert!(fan.calibrated);
        let pump = behaviour_of("pump", Some(&stored));
        assert!(pump.pump);
        assert!((pump.minimum_lowest - 1.0).abs() < 1e-9);
        assert!((pump.minimum_highest - 70.0).abs() < 1e-9);
        assert_eq!(pump.minimum_cap, MinimumCap::Manual);
        assert_eq!(pump.offer, None);
        let nothing = behaviour_of("fan/9", None);
        assert_eq!(nothing.hold, None);
        assert!((nothing.minimum_highest - 100.0).abs() < 1e-9);
    }

    /// A change is written as its parameters and taken back to what stood,
    /// nought left out where the file leaves it out.
    #[test]
    fn a_change_is_patched_in_and_taken_back() {
        let stored = config(serde_json::json!({ "controls": {
            "fan/0": { "params": { "step_up": 10, "hold_s": 0 } } } }));
        let patches = patches_of(&Tuned::Rise(Some(20.0)));
        assert_eq!(
            patches,
            [ParamPatch {
                key: Tunable::StepUp,
                value: Some(5.0)
            }]
        );
        let back = standing_patch(&stored, "fan/0", Tunable::StepUp);
        let changed = with_patches(&stored, "fan/0", &patches);
        assert_eq!(changed.controls["fan/0"].params.step_up, Some(5.0));
        let restored = with_patches(&changed, "fan/0", &[back]);
        assert_eq!(restored, stored);
        // Nought is a hold time of none, and stays; a minimum of nought is
        // left out.
        assert_eq!(
            standing_patch(&stored, "fan/0", Tunable::HoldS).value,
            Some(0.0)
        );
        assert_eq!(
            standing_patch(&stored, "fan/0", Tunable::Minimum).value,
            None
        );
        assert_eq!(
            patches_of(&Tuned::Minimum(0.0)),
            [ParamPatch {
                key: Tunable::Minimum,
                value: None
            }]
        );
        assert_eq!(
            patches_of(&Tuned::Measured {
                start: 30.0,
                stop: 20.0
            })
            .len(),
            2
        );
    }

    /// A name and a role are stored together; a blank name takes the given
    /// one away; the pump role is neither given nor taken.
    #[test]
    fn a_name_and_role_are_given_and_the_pump_kept() {
        let stored = config(serde_json::json!({ "controls": {
            "pump": { "role": "pump", "name": "Pumpe" } } }));
        let named = with_identity(&stored, "fan/0", "  CPU-Lüfter ", Some(FanRole::Cpu));
        assert_eq!(named.controls["fan/0"].name.as_deref(), Some("CPU-Lüfter"));
        assert_eq!(named.controls["fan/0"].role, Some(FanRole::Cpu));
        let unnamed = with_identity(&named, "fan/0", " ", None);
        assert_eq!(unnamed.controls["fan/0"].name, None);
        assert_eq!(unnamed.controls["fan/0"].role, None);
        let pump = with_identity(&stored, "pump", "P", None);
        assert_eq!(pump.controls["pump"].role, Some(FanRole::Pump));
        let made = with_identity(&stored, "fan/0", "X", Some(FanRole::Pump));
        assert_eq!(made.controls["fan/0"].role, None);
    }

    /// ADR-0271: the role "CPU" taken off an output nobody decided about - for
    /// another role or for none - writes "may not stand still" beside it, and
    /// that takes no floor away as the service judges it
    /// (`hwcockpit_config::takes_a_floor_away`); an output allowed or forbidden
    /// keeps what it has, and so does every other change of role or name.
    #[test]
    fn the_processor_s_role_taken_off_an_undecided_output_keeps_it_turning() {
        let stored = config(serde_json::json!({ "controls": {
            "undecided": { "role": "cpu", "name": "CPU-Lüfter" },
            "allowed": { "role": "cpu", "zero_rpm_allowed": true },
            "forbidden": { "role": "cpu", "zero_rpm_allowed": false },
            "case": { "role": "case" } } }));
        let before = |id: &str| stored.controls.get(id);
        for role in [Some(FanRole::Case), Some(FanRole::Radiator), None] {
            let next = with_identity(&stored, "undecided", "CPU-Lüfter", role);
            let entry = &next.controls["undecided"];
            assert_eq!(entry.role, role);
            assert_eq!(entry.zero_rpm_allowed, Some(false), "{role:?}");
            assert!(
                !hwcockpit_config::takes_a_floor_away(before("undecided"), Some(entry)),
                "{role:?}"
            );
        }
        for (id, kept) in [("allowed", Some(true)), ("forbidden", Some(false))] {
            let next = with_identity(&stored, id, "", Some(FanRole::Case));
            assert_eq!(next.controls[id].role, Some(FanRole::Case), "{id}");
            assert_eq!(next.controls[id].zero_rpm_allowed, kept, "{id}");
        }
        // The role "CPU" kept, with a new name; another role changed; a
        // role given where there was no entry.
        let renamed = with_identity(&stored, "undecided", "Kühler", Some(FanRole::Cpu));
        assert_eq!(renamed.controls["undecided"].zero_rpm_allowed, None);
        let moved = with_identity(&stored, "case", "", Some(FanRole::Radiator));
        assert_eq!(moved.controls["case"].zero_rpm_allowed, None);
        let fresh = with_identity(&stored, "fan/9", "", Some(FanRole::Case));
        assert_eq!(fresh.controls["fan/9"].zero_rpm_allowed, None);
    }

    /// A change is heard where the running profile drives the output and
    /// nothing is with the BIOS.
    #[test]
    fn a_change_is_heard_where_the_running_profile_drives_it() {
        let stored = config(serde_json::json!({}));
        assert!(tuned_in_force(Some(&stored), "fan/0", false));
        assert!(tuned_in_force(Some(&stored), "fan/1", false));
        assert!(!tuned_in_force(Some(&stored), "fan/2", false));
        assert!(!tuned_in_force(Some(&stored), "fan/0", true));
        assert!(!tuned_in_force(None, "fan/0", false));
    }

    /// A curve is heard where an output of the running profile follows it -
    /// itself, through a mix that takes it or through a sync curve copying an
    /// output that follows it - and nothing is with the BIOS (ADR-0242).
    #[test]
    fn a_curve_is_heard_where_an_output_of_the_running_profile_follows_it() {
        let stored = config(serde_json::json!({}));
        assert!(curve_in_force(Some(&stored), "cpu", false));
        assert!(!curve_in_force(Some(&stored), "case", false));
        assert!(!curve_in_force(Some(&stored), "both", false));
        assert!(!curve_in_force(Some(&stored), "cpu", true));
        assert!(!curve_in_force(None, "cpu", false));
        // The mix followed: both its inputs are heard through it.
        let mut mixed = stored.clone();
        mixed.profiles[0].assignments.insert(
            "fan/2".to_owned(),
            Mode::Curve {
                curve: "both".to_owned(),
            },
        );
        assert!(curve_in_force(Some(&mixed), "both", false));
        assert!(curve_in_force(Some(&mixed), "case", false));
        // A sync curve followed, copying an output that follows "case".
        let mut synced = config(serde_json::json!({
            "profiles": [{ "id": "quiet", "name": "Leise", "assignments": {
                "fan/0": { "mode": "curve", "curve": "copy" },
                "fan/2": { "mode": "curve", "curve": "case" }
            } }],
        }));
        synced.curves.push(
            serde_json::from_value(serde_json::json!({
                "type": "sync", "id": "copy", "name": "Kopie", "profile": "quiet",
                "control": "fan/2", "offset": { "kind": "absolute", "percent": 0 }
            }))
            .expect("a sync curve"),
        );
        assert!(curve_in_force(Some(&synced), "copy", false));
        assert!(curve_in_force(Some(&synced), "case", false));
        assert!(!curve_in_force(Some(&synced), "cpu", false));
    }

    /// A store is heard where what drives an output of the running profile
    /// changed, and nowhere where nothing it changed is followed there; with
    /// every output at the BIOS, what would be heard waits for it
    /// (ADR-0242).
    #[test]
    fn a_store_is_heard_where_it_moves_an_output_of_the_running_profile() {
        let before = config(serde_json::json!({}));
        let after = |change: &dyn Fn(&mut Config)| {
            let mut after = before.clone();
            change(&mut after);
            after
        };
        let heard =
            |after: &Config, released: bool| store_heard(Some(&before), Some(after), released);
        let raised = |id: &'static str| {
            move |config: &mut Config| {
                if let Some(CurveDef::Graph { points, .. }) =
                    config.curves.iter_mut().find(|each| each.id() == id)
                {
                    points[0].percent += 5.0;
                }
            }
        };
        // A point of the curve an output follows.
        let followed = after(&raised("cpu"));
        assert_eq!(heard(&followed, false), Heard::Now);
        assert_eq!(heard(&followed, true), Heard::Released);
        // Of a curve no output of the running profile follows.
        let unfollowed = after(&raised("case"));
        assert_eq!(heard(&unfollowed, false), Heard::Nowhere);
        assert_eq!(heard(&unfollowed, true), Heard::Nowhere);
        // An output taken off its last curve (ADR-0190), and one given a
        // curve in a profile that does not run.
        let handed = after(&|config| {
            config.profiles[0]
                .assignments
                .insert("fan/0".to_owned(), Mode::Auto);
        });
        assert_eq!(heard(&handed, false), Heard::Now);
        let elsewhere = after(&|config| {
            let mut loud = config.profiles[0].clone();
            "loud".clone_into(&mut loud.id);
            loud.assignments.insert(
                "fan/2".to_owned(),
                Mode::Curve {
                    curve: "case".to_owned(),
                },
            );
            config.profiles.push(loud);
        });
        assert_eq!(heard(&elsewhere, false), Heard::Nowhere);
        // The settings of an output the profile drives - as the page
        // "Ausgänge" asks -, and of one it leaves to the board.
        let tuned = |control: &'static str| {
            after(&move |config: &mut Config| {
                config
                    .controls
                    .entry(control.to_owned())
                    .or_default()
                    .params
                    .minimum = 20.0;
            })
        };
        assert_eq!(heard(&tuned("fan/0"), false), Heard::Now);
        assert_eq!(heard(&tuned("fan/2"), false), Heard::Nowhere);
        // A name: a curve's is the curve's, a profile's nobody follows.
        let renamed = after(&|config| config.curves[0].set_name("Prozessor"));
        assert_eq!(heard(&renamed, false), Heard::Now);
        let retitled = after(&|config| "Still".clone_into(&mut config.profiles[0].name));
        assert_eq!(heard(&retitled, false), Heard::Nowhere);
        // Nothing stored, nothing heard; nothing stored before, against an
        // empty document.
        assert_eq!(store_heard(Some(&before), None, false), Heard::Nowhere);
        assert_eq!(store_heard(None, Some(&before), false), Heard::Now);
    }

    /// A custom sensor is heard where a curve an output of the running
    /// profile follows reads it, directly or through another custom sensor
    /// (ADR-0242).
    #[test]
    fn a_custom_sensor_is_heard_where_a_followed_curve_reads_it() {
        let sensors: Vec<hwcockpit_config::CustomSensor> =
            serde_json::from_value(serde_json::json!([
                { "id": "custom/avg", "name": "Mittel", "type": "time_average",
                  "sensor": "cpu/0/temp/package", "window_s": 10 },
                { "id": "custom/hot", "name": "Heißester", "type": "mix",
                  "operation": "max", "sensors": ["custom/avg", "lpc/temp/1"] },
                { "id": "custom/idle", "name": "Ungelesen", "type": "time_average",
                  "sensor": "lpc/temp/1", "window_s": 10 }
            ]))
            .expect("custom sensors");
        let mut before = config(serde_json::json!({}));
        before.sensors.custom = sensors;
        if let Some(CurveDef::Graph { sensor, .. }) = before.curves.first_mut() {
            "custom/hot".clone_into(sensor);
        }
        let widened = |id: &str| {
            let mut after = before.clone();
            if let Some(hwcockpit_config::CustomSensor::TimeAverage { window_s, .. }) =
                after.sensors.custom.iter_mut().find(|each| each.id() == id)
            {
                *window_s = 30.0;
            }
            store_heard(Some(&before), Some(&after), false)
        };
        assert_eq!(widened("custom/avg"), Heard::Now);
        assert_eq!(widened("custom/idle"), Heard::Nowhere);
    }

    /// The picture's lanes: the sensors the curves read, a mix through its
    /// inputs; a line is solid only where the frame says the curve drives.
    #[test]
    fn the_picture_joins_what_is_joined() {
        let stored = config(serde_json::json!({}));
        let sensors: Vec<SensorInfo> = serde_json::from_value(serde_json::json!([
            { "id": "lpc/temp/1", "kind": "temperature", "name": "SYSTIN" },
            { "id": "cpu/0/temp/package", "kind": "temperature", "name": "CPU Package" }
        ]))
        .expect("sensors");
        let sources = sources_of(Some(&stored), &sensors);
        assert_eq!(
            sources
                .iter()
                .map(|source| source.id.as_str())
                .collect::<Vec<_>>(),
            ["lpc/temp/1", "cpu/0/temp/package"]
        );
        let mix = &stored.curves[1];
        assert_eq!(
            curve_sensors(&stored, mix, &mut BTreeSet::new()),
            ["cpu/0/temp/package", "lpc/temp/1"]
        );
        let controls = [
            control("fan/0", &serde_json::json!({})),
            control("fan/1", &serde_json::json!({})),
        ];
        let assignments = &stored.profiles[0].assignments;
        let curving = BTreeSet::from(["fan/0".to_owned()]);
        let links = links_of(Some(&stored), &controls, assignments, true, &curving);
        let line = |from: &str, to: &str| {
            links
                .iter()
                .find(|link| link.from == from && link.to == to)
                .map(|link| link.live)
        };
        assert_eq!(line("s:cpu/0/temp/package", "k:cpu"), Some(true));
        assert_eq!(line("k:cpu", "a:fan/0"), Some(true));
        assert_eq!(line("s:lpc/temp/1", "k:case"), Some(false));
        let handed = links_of(Some(&stored), &controls, assignments, false, &curving);
        assert!(handed.iter().all(|link| !link.live));
        assert_eq!(unused_of(&stored.curves, assignments), 2);
        assert_eq!(followers("cpu", assignments), 1);
    }

    /// The lines run from box to box, and none is drawn once a box stands
    /// left of where its line starts.
    #[test]
    fn the_lines_are_measured_or_left_out() {
        let links = vec![Link {
            from: "a".into(),
            to: "b".into(),
            live: true,
        }];
        let side = |key: &str| match key {
            "a" => Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 50.0))),
            "b" => Some(Rect::from_min_max(pos2(140.0, 100.0), pos2(240.0, 160.0))),
            _ => None,
        };
        let wires = wires_of(&links, &side);
        assert_eq!(wires[0].from, pos2(100.0, 25.0));
        assert_eq!(wires[0].to, pos2(140.0, 130.0));
        let under = |key: &str| match key {
            "a" => Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 50.0))),
            "b" => Some(Rect::from_min_max(pos2(0.0, 100.0), pos2(100.0, 160.0))),
            _ => None,
        };
        assert_eq!(wires_of(&links, &under).len(), 0);
        assert_eq!(
            still_owed(&["x".into(), "y".into()], &BTreeSet::from(["y".to_owned()])),
            ["y"]
        );
    }

    /// A row says what is true of its output: the reason of the frame, the
    /// waits the status lists, the source of its curve, and nothing of a
    /// source where it follows no curve.
    #[test]
    fn a_row_says_what_is_true_of_its_output() {
        let speech = speech();
        let stored = config(serde_json::json!({ "controls": {
            "fan/0": { "name": "CPU-Lüfter", "role": "cpu" } } }));
        let controls = vec![
            control(
                "fan/0",
                &serde_json::json!({ "tachometer": "lpc/fan/0", "min_duty": 20 }),
            ),
            control(
                "lpc/nct6798d/control/1",
                &serde_json::json!({ "writing": "unproven" }),
            ),
        ];
        let sensors: Vec<SensorInfo> = serde_json::from_value(serde_json::json!([
            { "id": "cpu/0/temp/package", "kind": "temperature", "name": "CPU Package" },
            { "id": "lpc/fan/0", "kind": "speed", "name": "Fan 1" }
        ]))
        .expect("sensors");
        let now = vec![Some(55.0), Some(900.0)];
        let qualities = BTreeMap::new();
        let frame = vec![
            (Some(52.0), "curve".to_owned()),
            (None, "hardware".to_owned()),
        ];
        let read = Reading {
            sensors: &sensors,
            now: &now,
            qualities: &qualities,
            controls: Some(&frame),
        };
        let name = |control: &ControlInfo| display_name(Some(&stored), control);
        let known = Known {
            config: Some(&stored),
            name: &name,
        };
        let mut assignments = stored.profiles[0].assignments.clone();
        assignments.insert(
            "lpc/nct6798d/control/1".into(),
            Mode::Manual { percent: 40.0 },
        );
        let lists = Lists {
            awaiting: vec!["lpc/nct6798d/control/1".into()],
            asking: vec!["lpc/nct6798d".into()],
            ..Lists::default()
        };
        let facts = Facts {
            assignments: &assignments,
            curves: &stored.curves,
            controls: &controls,
            settable: true,
            read: &read,
            known: &known,
            running: Some("Leise"),
            lists: &lists,
        };
        let first = state_of(&controls[0], 0, &facts, &*speech);
        assert_eq!(first.name, "CPU-Lüfter");
        assert_eq!(first.role, Some(FanRole::Cpu));
        assert_eq!(first.duty, Some(Some(52.0)));
        assert_eq!(first.speed, Some(900.0));
        assert_eq!(first.tachometer.as_deref(), Some("Fan 1"));
        assert_eq!(first.source_note.as_deref(), Some("CPU Package"));
        assert_eq!(first.curve, Some(("cpu".into(), "CPU".into())));
        assert!(first.asks.is_some());
        assert_eq!(
            first.floor,
            Some(Duty {
                percent: 20.0,
                measured: false
            })
        );
        assert!(first.open);
        let second = state_of(&controls[1], 1, &facts, &*speech);
        assert!(second.consent && second.chip_waits && !second.waiting);
        assert_eq!(second.duty, Some(None));
        assert_eq!(second.source_note, None);
        assert_eq!(second.curve_what, None);
        assert_eq!(second.asks_missing, None);
        assert_eq!(second.doing, "fest auf 40 %");
        assert_eq!(
            said_of(&controls[1], 1, &read, &*speech).as_deref(),
            Some(speech.reason("hardware", None, &controls[1].id).as_str())
        );
        assert_eq!(foreign_of(&controls, &read).len(), 0);
        assert_eq!(
            curving_of(&controls, &read),
            BTreeSet::from(["fan/0".to_owned()])
        );
        assert_eq!(
            held_of(Some(&stored.profiles[0]), &controls, &*speech),
            "1 von 2 Ausgängen zugeordnet"
        );
    }
}

#[cfg(test)]
mod cases {
    //! More of the outputs' states, on the curve modules' fixtures:
    //! `a_control`, `a_sensor` and `a_calibration` of
    //! `curves::fixtures`, the frame written as the service sends it. What
    //! is asked of `reading_of` and `source_of` is in
    //! `pages/overview/held.rs`, what of `owed_by` and `consent_asked`
    //! in `owed.rs`.

    use serde_json::json;

    use super::*;
    use crate::curves::fixtures::{a_config, a_control, a_sensor};
    use crate::words::Speech;
    use crate::words::locale::Locale;

    const CPU: &str = "cpu/0/temp/package";

    fn german() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn curves(value: serde_json::Value) -> Vec<CurveDef> {
        serde_json::from_value(value).expect("curves")
    }

    /// What `reading_of` is handed: the layout's sensors, this cycle's
    /// readings and what the frame says of each output.
    struct Frame {
        sensors: Vec<SensorInfo>,
        now: Vec<Option<f64>>,
        qualities: BTreeMap<usize, ValueQuality>,
        controls: Option<Vec<(Option<f32>, String)>>,
    }

    impl Frame {
        /// A frame with these outputs.
        fn of(controls: &[(Option<f32>, &str)]) -> Self {
            Self {
                sensors: Vec::new(),
                now: Vec::new(),
                qualities: BTreeMap::new(),
                controls: Some(
                    controls
                        .iter()
                        .map(|(duty, why)| (*duty, (*why).to_owned()))
                        .collect(),
                ),
            }
        }

        /// The same with the layout's sensors and their readings.
        fn reading(mut self, sensors: Vec<SensorInfo>, now: Vec<Option<f64>>) -> Self {
            self.sensors = sensors;
            self.now = now;
            self
        }

        fn read(&self) -> Reading<'_> {
            Reading {
                sensors: &self.sensors,
                now: &self.now,
                qualities: &self.qualities,
                controls: self.controls.as_deref(),
            }
        }
    }

    /// One output's record as `state_of` gives it, with nothing stored
    /// (`known()`): the output named by its identifier.
    struct Rows<'a> {
        curves: &'a [CurveDef],
        controls: &'a [ControlInfo],
        running: Option<&'a str>,
    }

    impl Rows<'_> {
        fn state(
            &self,
            control: &ControlInfo,
            at: usize,
            mode: Mode,
            read: &Reading<'_>,
            lists: &Lists,
        ) -> OutputState {
            let speech = german();
            let name = |control: &ControlInfo| control.id.clone();
            let known = Known {
                config: None,
                name: &name,
            };
            let assignments = BTreeMap::from([(control.id.clone(), mode)]);
            let facts = Facts {
                assignments: &assignments,
                curves: self.curves,
                controls: self.controls,
                settable: true,
                read,
                known: &known,
                running: self.running,
                lists,
            };
            state_of(control, at, &facts, &*speech)
        }
    }

    fn curve(id: &str) -> Mode {
        Mode::Curve {
            curve: id.to_owned(),
        }
    }

    fn ids(controls: &[&ControlInfo]) -> Vec<String> {
        controls.iter().map(|control| control.id.clone()).collect()
    }

    /// "counting what is assigned": "counts the outputs a profile takes
    /// over, and not the ones it leaves" - one left to the firmware is not
    /// counted.
    #[test]
    fn counts_the_outputs_a_profile_takes_over_and_not_the_ones_it_leaves() {
        let speech = german();
        let controls = [
            a_control("pwm/0", json!({})),
            a_control("pwm/1", json!({})),
            a_control("pwm/2", json!({})),
        ];
        let profile: Profile = serde_json::from_value(json!({
            "id": "standard", "name": "Standard", "assignments": {
                "pwm/0": { "mode": "curve", "curve": "quiet" },
                "pwm/1": { "mode": "auto" }
            }
        }))
        .expect("a profile");
        assert_eq!(
            held_of(Some(&profile), &controls, &*speech),
            speech.profile_assigned_said(1, 3)
        );
    }

    /// "says of no profile what it says of a profile that takes nothing".
    #[test]
    fn says_of_no_profile_what_it_says_of_a_profile_that_takes_nothing() {
        let speech = german();
        let controls = [
            a_control("pwm/0", json!({})),
            a_control("pwm/1", json!({})),
            a_control("pwm/2", json!({})),
        ];
        let profile: Profile =
            serde_json::from_value(json!({ "id": "standard", "name": "Standard" }))
                .expect("a profile");
        assert_eq!(
            held_of(None, &controls, &*speech),
            held_of(Some(&profile), &controls, &*speech)
        );
    }

    /// "what an output is doing when nothing says otherwise": "is the
    /// firmware's business".
    #[test]
    fn is_the_firmware_s_business() {
        assert_eq!(
            mode_of(&a_control("pwm/9", json!({})), &BTreeMap::new()),
            Mode::Auto
        );
    }

    /// "the source an output's curve reads": "keeps the curve and what it
    /// asks for, or why there is no number, for an output that follows one":
    /// a sensor fallen silent, a mix the service resolves, and a flat curve
    /// that asks for its own number.
    #[test]
    fn keeps_the_curve_and_what_it_asks_for_or_why_there_is_no_number() {
        let speech = german();
        let control = a_control("lpc/x/pwm/0", json!({}));
        let controls = [control.clone()];
        let curves = curves(json!([
            { "id": "cpu", "name": "Prozessor", "type": "graph", "sensor": CPU,
              "points": [[30, 20], [80, 100]] },
            { "id": "both", "name": "Beide", "type": "mix", "operation": "max",
              "curves": ["cpu", "cpu"] },
            { "id": "flat", "name": "Konstant", "type": "flat", "percent": 35 }
        ]));
        let sensors = || vec![a_sensor(CPU, "temperature", "CPU Package")];
        let live = Frame::of(&[(Some(45.0), "manual")]).reading(sensors(), vec![Some(61.5)]);
        let silent = Frame::of(&[(Some(45.0), "curve")]).reading(sensors(), vec![None]);
        let rows = Rows {
            curves: &curves,
            controls: &controls,
            running: None,
        };
        let none = Lists::default();
        let state = |mode: Mode, frame: &Frame| rows.state(&control, 0, mode, &frame.read(), &none);

        let lively = state(curve("cpu"), &live);
        assert!(
            lively
                .curve_what
                .as_deref()
                .is_some_and(|what| what.contains("CPU Package"))
        );
        assert!(lively.asks.is_some());

        let gone = state(curve("cpu"), &silent);
        assert!(
            gone.curve_what
                .as_deref()
                .is_some_and(|what| what.contains("CPU Package"))
        );
        assert_eq!(
            (gone.asks, gone.asks_missing),
            (None, Some(speech.source_gone("CPU Package")))
        );

        let mix = state(curve("both"), &live);
        assert!(mix.curve_what.is_some());
        assert_eq!(
            (mix.asks, mix.asks_missing.as_deref()),
            (None, Some(speech.control_asks_elsewhere()))
        );

        let flat = state(curve("flat"), &silent);
        assert!(flat.curve_what.is_some());
        assert!(flat.asks.is_some());
    }

    /// The configuration of "the sensors the picture draws a lane for".
    fn lanes() -> Config {
        a_config(json!({ "curves": [
            { "id": "warm", "name": "Warm", "type": "graph", "sensor": "b/temp/0",
              "points": [[30, 20], [80, 100]] },
            { "id": "cold", "name": "Kalt", "type": "graph", "sensor": "gone/temp/0",
              "points": [[30, 20], [80, 100]] }
        ] }))
    }

    /// "is in the layout's order, with the ones it cannot name last".
    #[test]
    fn is_in_the_layout_s_order_with_the_ones_it_cannot_name_last() {
        let sensors = [
            a_sensor("a/temp/0", "temperature", "a/temp/0"),
            a_sensor("b/temp/0", "temperature", "b/temp/0"),
        ];
        assert_eq!(
            sources_of(Some(&lanes()), &sensors)
                .iter()
                .map(|source| source.id.as_str())
                .collect::<Vec<_>>(),
            ["b/temp/0", "gone/temp/0"]
        );
    }

    /// "is empty where nothing is configured".
    #[test]
    fn is_empty_where_nothing_is_configured() {
        assert_eq!(sources_of(None, &[]), Vec::new());
    }

    /// "the outputs a second program is writing to": "is read out of the
    /// frame by place and nowhere else (ADR-0065)".
    #[test]
    fn is_read_out_of_the_frame_by_place_and_nowhere_else() {
        let controls = [a_control("pwm/0", json!({})), a_control("pwm/1", json!({}))];
        let frame = Frame::of(&[(Some(40.0), ""), (Some(50.0), "foreign")]);
        assert_eq!(ids(&foreign_of(&controls, &frame.read())), ["pwm/1"]);
    }

    /// "who regulates an output HardwareCockpit does not": "is the BIOS for the
    /// mainboard's chip and for the simulated one".
    #[test]
    fn is_the_bios_for_the_mainboard_s_chip_and_for_the_simulated_one() {
        let speech = german();
        for id in ["lpc/nct6798d/control/2", "mock/board/control/1"] {
            assert_eq!(speech.fallback_keeper(id), "BIOS regelt selbst", "{id}");
        }
    }

    /// ADR-0250: a USB device's output without a fixed duty is said at full
    /// without a reading, as the planner runs it; with one, the fixed duty;
    /// a mainboard header stays with its board.
    #[test]
    fn an_output_nothing_regulates_once_handed_back_is_said_at_full_without_a_reading() {
        let speech = german();
        let usb = a_control(
            "hid/kraken-x/0/control/0",
            json!({ "no_firmware_automatic": true }),
        );
        let header = a_control("lpc/nct6798d/control/2", json!({}));
        let said = |config: &Config, control: &ControlInfo| {
            let name = |control: &ControlInfo| display_name(Some(config), control);
            let known = Known {
                config: Some(config),
                name: &name,
            };
            fallback_of(control, &known, &*speech)
        };
        let nothing = a_config(json!({}));
        assert_eq!(
            said(&nothing, &usb),
            (
                "fest auf 100 %".to_owned(),
                format!(
                    "{} {}",
                    speech.fallback_unregulated(),
                    speech.fallback_when()
                )
            )
        );
        assert_eq!(said(&nothing, &header).0, "BIOS regelt selbst");
        let fixed = a_config(json!({ "controls": {
            "hid/kraken-x/0/control/0": { "on_error": { "fixed": 45 } }
        } }));
        assert_eq!(said(&fixed, &usb).0, "fest auf 45 %");
    }

    /// "is said in the line under the output and in the reason beside its
    /// duty".
    #[test]
    fn is_said_in_the_line_under_the_output_and_in_the_reason_beside_its_duty() {
        let speech = german();
        assert_eq!(
            doing(&Mode::Auto, &[], "lpc/nct6798d/control/2", &*speech),
            "das BIOS regelt selbst"
        );
        assert_eq!(
            doing(&Mode::Auto, &[], "usb/aquaero/control/0", &*speech),
            "das Gerät regelt selbst"
        );
        assert_eq!(
            speech.reason("hardware", None, "lpc/nct6798d/control/2"),
            "BIOS regelt selbst"
        );
        assert_eq!(
            speech.reason("blind", None, "usb/aquaero/control/0"),
            "Sensor ausgefallen – Gerät regelt selbst"
        );
        assert_eq!(
            speech.reason("implausible", None, "lpc/nct6798d/control/2"),
            "Sensor unplausibel – BIOS regelt selbst"
        );
        assert_eq!(
            speech.reason("implausible", Some(40.0), "lpc/nct6798d/control/2"),
            "Sensor unplausibel – fester Wert 40 %"
        );
    }

    /// "what the picture draws solid": "draws the sensor's line dashed when no
    /// follower is following it now".
    #[test]
    fn draws_the_sensor_s_line_dashed_when_no_follower_is_following_it_now() {
        let config = a_config(json!({ "curves": [
            { "id": "cpu", "name": "CPU", "type": "graph", "sensor": "a/temp/0",
              "points": [[30, 20], [80, 100]] },
            { "id": "idle", "name": "Leer", "type": "graph", "sensor": "b/temp/0",
              "points": [[30, 20], [80, 100]] }
        ] }));
        let controls = [
            a_control("lpc/x/pwm/0", json!({})),
            a_control("lpc/x/pwm/1", json!({})),
        ];
        let assignments = BTreeMap::from([
            ("lpc/x/pwm/0".to_owned(), curve("cpu")),
            ("lpc/x/pwm/1".to_owned(), curve("cpu")),
        ]);
        let links = links_of(
            Some(&config),
            &controls,
            &assignments,
            true,
            &BTreeSet::new(),
        );
        assert_eq!(
            links
                .iter()
                .find(|link| link.from == "s:a/temp/0" && link.to == "k:cpu")
                .map(|link| link.live),
            Some(false)
        );
    }

    /// The fixture of "what an output follows in the running profile
    /// (ADR-0193)": a curve of the profile "Leise", an output the frame says
    /// follows it.
    fn followed() -> (ControlInfo, Vec<CurveDef>, Frame) {
        (
            a_control("lpc/x/pwm/0", json!({})),
            curves(json!([
                { "id": "cpu", "profile": "leise", "name": "CPU", "type": "graph",
                  "sensor": "a/temp/0", "points": [[30, 20], [80, 100]] }
            ])),
            Frame::of(&[(Some(35.0), "curve")]),
        )
    }

    /// "carries the running profile's name and the curve, for the line and
    /// its link".
    #[test]
    fn carries_the_running_profile_s_name_and_the_curve_for_the_line_and_its_link() {
        let speech = german();
        let (control, curves, frame) = followed();
        let controls = [control.clone()];
        let rows = Rows {
            curves: &curves,
            controls: &controls,
            running: Some("Leise"),
        };
        let state = rows.state(&control, 0, curve("cpu"), &frame.read(), &Lists::default());
        assert_eq!(state.running.as_deref(), Some("Leise"));
        assert_eq!(state.curve, Some(("cpu".to_owned(), "CPU".to_owned())));
        assert_eq!(state.doing, "folgt CPU");
        let (before, after) = speech.follows_in_running(state.running.as_deref());
        let name = state.curve.map(|(_, name)| name).unwrap_or_default();
        assert_eq!(
            format!("{before}{name}{after}"),
            "folgt Kurve „CPU“ im laufenden Profil „Leise“"
        );
    }

    /// "carries no curve for an output on the board, a fixed duty from
    /// before, or a curve gone".
    #[test]
    fn carries_no_curve_for_an_output_on_the_board_a_fixed_duty_or_a_curve_gone() {
        let speech = german();
        let (control, curves, frame) = followed();
        let controls = [control.clone()];
        let rows = Rows {
            curves: &curves,
            controls: &controls,
            running: Some("Leise"),
        };
        let none = Lists::default();
        let state = |mode: Mode| rows.state(&control, 0, mode, &frame.read(), &none);
        assert_eq!(state(Mode::Auto).curve, None);
        assert_eq!(
            speech.board_in_running(&control.id, Some("Leise")),
            "BIOS – im laufenden Profil „Leise“ folgt dieser Ausgang keiner Kurve"
        );
        let fixed = state(Mode::Manual { percent: 45.0 });
        assert_eq!(fixed.curve, None);
        assert_eq!(
            speech.fixed_in_running(45.0, fixed.running.as_deref()),
            "fest auf 45 % im laufenden Profil „Leise“"
        );
        assert_eq!(state(curve("gone")).curve, None);
    }

    /// Two outputs, the first with its board and the second on its curve, as
    /// "an output that waits for its calibration (ADR-0173)" writes them.
    fn waiting(at: usize, unchecked: &[&str], awaiting: &[&str]) -> OutputState {
        let controls = [
            a_control("lpc/x/pwm/0", json!({})),
            a_control("lpc/x/pwm/1", json!({})),
        ];
        let frame = Frame::of(&[(None, "hardware"), (Some(35.0), "curve")]);
        let rows = Rows {
            curves: &[],
            controls: &controls,
            running: None,
        };
        let lists = Lists {
            unchecked: unchecked.iter().map(|id| (*id).to_owned()).collect(),
            awaiting: awaiting.iter().map(|id| (*id).to_owned()).collect(),
            ..Lists::default()
        };
        rows.state(&controls[at], at, curve("cpu"), &frame.read(), &lists)
    }

    /// "an output that waits for its calibration": "says so for the outputs
    /// the status lists, and for no other".
    #[test]
    fn says_its_calibration_for_the_outputs_the_status_lists_and_for_no_other() {
        assert!(waiting(0, &["lpc/x/pwm/0"], &[]).waiting);
        assert!(!waiting(1, &["lpc/x/pwm/0"], &[]).waiting);
    }

    /// "leaves the frame's reason as the service gave it".
    #[test]
    fn leaves_the_frame_s_reason_as_the_service_gave_it() {
        let state = waiting(0, &["lpc/x/pwm/0"], &[]);
        assert_eq!(
            (state.duty, state.why.as_deref()),
            (Some(None), Some("hardware"))
        );
    }

    /// Two outputs of a chip behind an EC window, both with their board, as "an
    /// output that waits for consent to its chip's takeover (ADR-0173)" writes
    /// them.
    fn consenting(at: usize, lists: &Lists) -> OutputState {
        let controls = [
            a_control("lpc/nct6687d/control/0", json!({})),
            a_control("lpc/nct6687d/control/1", json!({})),
        ];
        let frame = Frame::of(&[(None, "hardware"), (None, "hardware")]);
        let rows = Rows {
            curves: &[],
            controls: &controls,
            running: None,
        };
        rows.state(&controls[at], at, curve("cpu"), &frame.read(), lists)
    }

    fn listed(awaiting: &[&str], asking: &[&str]) -> Lists {
        Lists {
            awaiting: awaiting.iter().map(|id| (*id).to_owned()).collect(),
            asking: asking.iter().map(|id| (*id).to_owned()).collect(),
            ..Lists::default()
        }
    }

    /// "an output that waits for consent": "says so for the outputs the
    /// status lists, and for no other".
    #[test]
    fn says_its_consent_for_the_outputs_the_status_lists_and_for_no_other() {
        let lists = listed(&["lpc/nct6687d/control/0"], &[]);
        assert!(consenting(0, &lists).consent);
        assert!(!consenting(1, &lists).consent);
    }

    /// "is said of none where the status lists none, as a service before
    /// the decision sends".
    #[test]
    fn says_no_consent_where_the_status_lists_none() {
        assert!(!consenting(0, &Lists::default()).consent);
    }

    /// "locks the bench of every output of a chip that waits, listed or
    /// not".
    #[test]
    fn locks_the_bench_of_every_output_of_a_chip_that_waits_listed_or_not() {
        let asked = listed(&["lpc/nct6687d/control/0"], &["lpc/nct6687d"]);
        let first = consenting(0, &asked);
        assert_eq!((first.consent, first.chip_waits), (true, true));
        let second = consenting(1, &asked);
        assert_eq!((second.consent, second.chip_waits), (false, true));
        let none = consenting(1, &Lists::default());
        assert_eq!((none.consent, none.chip_waits), (false, false));
    }

    /// "counts an output to a chip by its prefix and a slash, not by the
    /// prefix alone".
    #[test]
    fn counts_an_output_to_a_chip_by_its_prefix_and_a_slash() {
        assert!(!consenting(0, &listed(&[], &["lpc/nct6687"])).chip_waits);
    }

    /// "is a fact of its own beside the calibration's, which the record
    /// does not decide between".
    #[test]
    fn is_a_fact_of_its_own_beside_the_calibration_s() {
        let both = Lists {
            unchecked: vec!["lpc/nct6687d/control/0".to_owned()],
            ..listed(&["lpc/nct6687d/control/0"], &[])
        };
        let state = consenting(0, &both);
        assert_eq!((state.consent, state.waiting), (true, true));
        assert_eq!(
            (state.duty, state.why.as_deref()),
            (Some(None), Some("hardware"))
        );
    }

    /// The Kraken's pump and fans, both with their device, as "an output that
    /// waits for its device's proof run (ADR-0182)" writes them, the outputs as
    /// the case hands them.
    fn proving(output: &ControlInfo, at: usize, unproven: &[&str]) -> OutputState {
        let controls = [
            a_control("hid/kraken-x/0/control/0", json!({})),
            a_control("hid/kraken-x/0/control/1", json!({})),
        ];
        let frame = Frame::of(&[(None, "hardware"), (None, "hardware")]);
        let rows = Rows {
            curves: &[],
            controls: &controls,
            running: None,
        };
        let lists = Lists {
            unproven: unproven.iter().map(|id| (*id).to_owned()).collect(),
            ..Lists::default()
        };
        rows.state(output, at, curve("cpu"), &frame.read(), &lists)
    }

    const PUMP: &str = "hid/kraken-x/0/control/0";
    const FANS: &str = "hid/kraken-x/0/control/1";

    /// "an output that waits for its device's proof run": "says so for the
    /// outputs the status lists, and for no other".
    #[test]
    fn says_its_proof_for_the_outputs_the_status_lists_and_for_no_other() {
        let pump = a_control(PUMP, json!({}));
        let fans = a_control(FANS, json!({}));
        assert!(proving(&pump, 0, &[PUMP]).unproven);
        assert!(!proving(&fans, 1, &[PUMP]).unproven);
    }

    /// "is said of none where the status lists none, as after the proof or
    /// from an older service".
    #[test]
    fn says_no_proof_where_the_status_lists_none() {
        assert!(!proving(&a_control(PUMP, json!({})), 0, &[]).unproven);
    }

    /// "is a fact of its own, beside the calibration's and the consent's".
    #[test]
    fn is_a_fact_of_its_own_beside_the_calibration_s_and_the_consent_s() {
        let state = proving(&a_control(PUMP, json!({})), 0, &[PUMP]);
        assert_eq!(
            (state.unproven, state.waiting, state.consent),
            (true, false, false)
        );
        assert_eq!(
            (state.duty, state.why.as_deref()),
            (Some(None), Some("hardware"))
        );
    }

    /// "locks the bench of every output of the device, listed or not".
    #[test]
    fn locks_the_bench_of_every_output_of_the_device_listed_or_not() {
        let marked = a_control(PUMP, json!({ "writing": "unproven" }));
        let other = a_control(FANS, json!({ "writing": "unproven" }));
        let first = proving(&marked, 0, &[PUMP]);
        assert_eq!((first.unproven, first.device_waits), (true, true));
        let second = proving(&other, 1, &[PUMP]);
        assert_eq!((second.unproven, second.device_waits), (false, true));
        assert!(proof_owed_by(&other, &[]));
    }

    /// "is owed by none once the device is proven, and by no chip's
    /// output".
    #[test]
    fn is_owed_by_none_once_the_device_is_proven_and_by_no_chip_s_output() {
        assert!(!proving(&a_control(FANS, json!({})), 1, &[]).device_waits);
        assert!(!proof_owed_by(
            &a_control("lpc/nct6798d/control/1", json!({ "writing": "unproven" })),
            &[]
        ));
    }

    /// "a new name and role for an output": "gives the name and the role and
    /// leaves the rest of the entry alone".
    #[test]
    fn gives_the_name_and_the_role_and_leaves_the_rest_of_the_entry_alone() {
        let config = a_config(json!({ "controls": {
            "lpc/x/pwm/0": { "name": "Alt", "role": "case", "paired_sensor": "lpc/x/fan/0" },
            "lpc/x/pwm/1": { "role": "pump", "params": { "minimum": 60 } }
        } }));
        let next = with_identity(&config, "lpc/x/pwm/0", "  Heck  ", Some(FanRole::Radiator));
        let expected: ControlConfig = serde_json::from_value(
            json!({ "name": "Heck", "role": "radiator", "paired_sensor": "lpc/x/fan/0" }),
        )
        .expect("an entry");
        assert_eq!(next.controls["lpc/x/pwm/0"], expected);
        // Nothing else moved, and what came in was not changed.
        assert_eq!(next.controls["lpc/x/pwm/1"], config.controls["lpc/x/pwm/1"]);
        assert_eq!(config.controls["lpc/x/pwm/0"].name.as_deref(), Some("Alt"));
    }

    /// "a ramp in seconds and in per cent a second (ADR-0108)": "shows a
    /// stored value that is not a hundred over a tenth to the nearest
    /// tenth".
    #[test]
    fn shows_a_stored_value_that_is_not_a_hundred_over_a_tenth_to_the_nearest_tenth() {
        assert_eq!(ramp_seconds(Some(3.0)), Some(33.3));
        assert_eq!(ramp_seconds(Some(0.7)), Some(142.9));
    }

    const ID: &str = "lpc/x/pwm/0";

    /// A configuration of this one entry and these profiles.
    fn with_entry(entry: &serde_json::Value, profiles: &serde_json::Value) -> Config {
        a_config(json!({ "controls": { ID: entry }, "profiles": profiles }))
    }

    /// "what the block shows of an output, and its bounds (ADR-0108)":
    /// "says nothing configured as no limits, no offset, no minimum".
    #[test]
    fn says_nothing_configured_as_no_limits_no_offset_no_minimum() {
        let shown = behaviour_of(ID, None);
        assert_eq!((shown.rise, shown.fall), (None, None));
        assert_eq!((shown.offset, shown.minimum), (0.0, 0.0));
        assert_eq!((shown.minimum_lowest, shown.minimum_highest), (0.0, 100.0));
        assert!(!shown.pump);
        assert_eq!((shown.start, shown.stop, shown.hold), (None, None, None));
    }

    /// "reads the hold time as stored, nought included (ADR-0205)".
    #[test]
    fn reads_the_hold_time_as_stored_nought_included() {
        let hold = |params: serde_json::Value| {
            behaviour_of(
                ID,
                Some(&with_entry(&json!({ "params": params }), &json!([]))),
            )
            .hold
        };
        assert_eq!(hold(json!({ "hold_s": 10 })), Some(10.0));
        assert_eq!(hold(json!({ "hold_s": 0 })), Some(0.0));
        assert_eq!(hold(json!({})), None);
    }

    /// "shows start and stop as the file sets them, and whether they were
    /// measured": taken over, measured and never taken over, set otherwise,
    /// and nothing measured.
    #[test]
    fn shows_start_and_stop_as_the_file_sets_them_and_whether_they_were_measured() {
        let calibration =
            json!({ "start": 31.5, "stop": 22, "rpm_min": 400, "rpm_max": 1500, "table": [] });
        let shown =
            |entry: serde_json::Value| behaviour_of(ID, Some(&with_entry(&entry, &json!([]))));
        let duty = |percent: f64, measured: bool| Some(Duty { percent, measured });

        let taken =
            shown(json!({ "params": { "start": 31.5, "stop": 22 }, "calibration": calibration }));
        assert_eq!(
            (taken.start, taken.stop),
            (duty(31.5, true), duty(22.0, true))
        );
        assert!(taken.calibrated);
        assert_eq!(taken.offer, None);

        let untaken = shown(json!({ "calibration": calibration }));
        assert_eq!((untaken.start, untaken.stop), (None, None));
        assert_eq!(untaken.offer, Some((31.5, 22.0)));

        let set = shown(json!({ "params": { "start": 40 }, "calibration": calibration }));
        assert_eq!((set.start, set.stop), (duty(40.0, false), None));
        assert_eq!(set.offer, Some((31.5, 22.0)));

        let plain = shown(json!({ "params": { "start": 40, "stop": 30 } }));
        assert!(!plain.calibrated);
        assert_eq!(plain.offer, None);
    }

    /// "offers a pump nothing, which is never measured (ADR-0019)" - a pump
    /// with a calibration stored.
    #[test]
    fn offers_a_pump_nothing_which_is_never_measured() {
        let config = with_entry(
            &json!({ "role": "pump", "params": { "minimum": 60 },
                    "calibration": { "start": 31, "stop": 22, "rpm_min": 400,
                                     "rpm_max": 1500, "table": [] } }),
            &json!([]),
        );
        assert_eq!(behaviour_of(ID, Some(&config)).offer, None);
    }

    /// "keeps the minimum at or under a fixed error behaviour, as the
    /// service does".
    #[test]
    fn keeps_the_minimum_at_or_under_a_fixed_error_behaviour() {
        let config = with_entry(&json!({ "on_error": { "fixed": 45 } }), &json!([]));
        let shown = behaviour_of(ID, Some(&config));
        assert!((shown.minimum_highest - 45.0).abs() < 1e-9);
        assert_eq!(shown.minimum_cap, MinimumCap::Fallback);
    }

    /// The configuration of "a change of the block, as written and as taken
    /// back (ADR-0108)".
    fn tuned() -> Config {
        a_config(json!({
            "controls": {
                ID: { "name": "Heck", "params": { "minimum": 20, "step_down": 4 } },
                "lpc/x/pwm/1": { "name": "Front" }
            },
            "profiles": [{ "id": "leise", "name": "Leise",
                           "assignments": { ID: { "mode": "curve", "curve": "c" } } }],
            "active_profile": "leise"
        }))
    }

    fn patch(key: Tunable, value: Option<f64>) -> ParamPatch {
        ParamPatch { key, value }
    }

    /// "writes a ramp as per cent a second, and no limit as nothing".
    #[test]
    fn writes_a_ramp_as_per_cent_a_second_and_no_limit_as_nothing() {
        assert_eq!(
            patches_of(&Tuned::Fall(Some(12.0))),
            [patch(Tunable::StepDown, Some(100.0 / 12.0))]
        );
        assert_eq!(
            patches_of(&Tuned::Rise(None)),
            [patch(Tunable::StepUp, None)]
        );
        // Nought is what the file leaves out for these two (`is_zero`).
        assert_eq!(
            patches_of(&Tuned::Offset(0.0)),
            [patch(Tunable::Offset, None)]
        );
        assert_eq!(
            patches_of(&Tuned::Minimum(30.0)),
            [patch(Tunable::Minimum, Some(30.0))]
        );
        // The hold time stores nought and leaves the default out.
        assert_eq!(
            patches_of(&Tuned::Hold(Some(0.0))),
            [patch(Tunable::HoldS, Some(0.0))]
        );
        assert_eq!(
            patches_of(&Tuned::Hold(None)),
            [patch(Tunable::HoldS, None)]
        );
    }

    /// "changes the one parameter and nothing else".
    #[test]
    fn changes_the_one_parameter_and_nothing_else() {
        let config = tuned();
        let next = with_patches(&config, ID, &[patch(Tunable::StepUp, Some(10.0))]);
        let expected: ControlConfig = serde_json::from_value(json!({
            "name": "Heck", "params": { "minimum": 20, "step_down": 4, "step_up": 10 }
        }))
        .expect("an entry");
        assert_eq!(next.controls[ID], expected);
        assert_eq!(next.controls["lpc/x/pwm/1"], config.controls["lpc/x/pwm/1"]);
        assert_eq!(config.controls[ID].params.step_up, None);

        let off = with_patches(&config, ID, &[patch(Tunable::StepDown, None)]);
        let expected: hwcockpit_config::ControlParams =
            serde_json::from_value(json!({ "minimum": 20 })).expect("parameters");
        assert_eq!(off.controls[ID].params, expected);
    }

    /// "writes a measurement taken over as the pair, and takes the pair
    /// back".
    #[test]
    fn writes_a_measurement_taken_over_as_the_pair_and_takes_the_pair_back() {
        let config = tuned();
        let patches = patches_of(&Tuned::Measured {
            start: 31.0,
            stop: 0.0,
        });
        // A stop at nought is a threshold, not a value the file leaves out.
        assert_eq!(
            patches,
            [
                patch(Tunable::Start, Some(31.0)),
                patch(Tunable::Stop, Some(0.0))
            ]
        );
        assert_eq!(
            patches_of(&Tuned::Minimum(30.0)),
            [patch(Tunable::Minimum, Some(30.0))]
        );
        let before: Vec<ParamPatch> = patches
            .iter()
            .map(|patch| standing_patch(&config, ID, patch.key))
            .collect();
        assert_eq!(
            before,
            [patch(Tunable::Start, None), patch(Tunable::Stop, None)]
        );
        let changed = with_patches(&config, ID, &patches);
        let expected: hwcockpit_config::ControlParams = serde_json::from_value(
            json!({ "minimum": 20, "step_down": 4, "start": 31, "stop": 0 }),
        )
        .expect("parameters");
        assert_eq!(changed.controls[ID].params, expected);
        assert_eq!(
            standing_patch(&changed, ID, Tunable::Stop),
            patch(Tunable::Stop, Some(0.0))
        );
        assert_eq!(
            with_patches(&changed, ID, &before).controls[ID],
            config.controls[ID]
        );
    }

    /// "where the picture's lines run": "skips a line whose boxes are not both
    /// there yet".
    #[test]
    fn skips_a_line_whose_boxes_are_not_both_there_yet() {
        let at = |left: f32, top: f32, width: f32, height: f32| {
            Rect::from_min_size(pos2(left, top), egui::vec2(width, height))
        };
        let boxes = |key: &str| match key {
            "s:t" => Some(at(110.0, 60.0, 200.0, 40.0)),
            "k:c" => Some(at(410.0, 80.0, 200.0, 40.0)),
            "a:p" => Some(at(710.0, 120.0, 200.0, 60.0)),
            _ => None,
        };
        let links = [Link {
            from: "s:t".to_owned(),
            to: "k:gone".to_owned(),
            live: true,
        }];
        assert_eq!(wires_of(&links, &boxes), Vec::new());
    }
}
