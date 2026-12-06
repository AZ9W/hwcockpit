// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the first-run setup writes.
//!
//! Plain functions over the configuration, with no state and no window: the
//! setup decides what to ask (`crate::setup`), this decides what the answers
//! become. Kept apart so that the one part of the setup that changes the
//! machine can be read in one place - and so that the answer to "what does
//! Leise do?" is data, not a sentence somewhere in a drawing function.
//!
//! The tables the made-up service builds its configuration from are its own
//! copy (`mock/config.rs`), which this does not replace: the made-up
//! configuration must stay as it is (`mock/golden.json`).

use std::collections::{BTreeMap, BTreeSet};

use hwcockpit_config::{
    Config, ControlConfig, CurveDef, FanRole, Hysteresis, Mode, Output, Point, Profile,
};
use hwcockpit_ipc::SensorInfo;

use crate::curves::names::free_name;
use crate::words::Words;

/// The three presets, quietest first (`PresetId`, `PRESETS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Preset {
    #[default]
    Leise,
    Ausgewogen,
    Leistung,
}

impl Preset {
    /// Every preset, in their order (`PRESETS`).
    pub(crate) const ALL: [Self; 3] = [Self::Leise, Self::Ausgewogen, Self::Leistung];

    /// Its identifier, which is the profile's (`PresetId`).
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Leise => "leise",
            Self::Ausgewogen => "ausgewogen",
            Self::Leistung => "leistung",
        }
    }
}

/// The one offered first (`RECOMMENDED`): the mockup recommends it, and it is
/// the reversible end.
pub(crate) const RECOMMENDED: Preset = Preset::Leise;

/// The roles a fan can have (ADR-0018, ADR-0019), in the order they are
/// offered (`ROLES`).
pub(crate) const ROLES: [FanRole; 4] = [
    FanRole::Cpu,
    FanRole::Case,
    FanRole::Radiator,
    FanRole::Pump,
];

/// The word a role is stored as, for its name in the catalogue.
pub(crate) fn role_word(role: FanRole) -> &'static str {
    match role {
        FanRole::Cpu => "cpu",
        FanRole::Case => "case",
        FanRole::Radiator => "radiator",
        FanRole::Pump => "pump",
    }
}

/// Whether giving an output `role` takes the role "CPU" off one whose
/// standstill nobody decided (ADR-0271): its role alone keeps such a fan
/// turning (ADR-0225), and without it the fan would stand still at a
/// curve of nought. An output allowed or forbidden to stand still is not
/// one of them; nor is one without an entry, which has no role to lose.
pub(crate) fn cpu_taken_off(entry: Option<&ControlConfig>, role: Option<FanRole>) -> bool {
    role != Some(FanRole::Cpu)
        && entry.is_some_and(|entry| {
            entry.role == Some(FanRole::Cpu) && entry.zero_rpm_allowed.is_none()
        })
}

/// An output's entry given `role` (ADR-0018), with "may not stand still"
/// written beside it where that takes the role "CPU" off an output nobody
/// decided about ([`cpu_taken_off`]; ADR-0271): the fan keeps
/// turning as it did a moment before, so the change takes no floor away -
/// `hwcockpit_config::standing_rank` ranks forbidden as nought, as it ranks
/// the processor's undecided - and the service takes it from a session
/// that may only operate. Only there: an output allowed or
/// forbidden keeps what it has. For every session alike, one that may
/// manage too. The one rule of the form "Name und Rolle"
/// (`crate::outputs::with_identity`) and of the setup's roles
/// ([`with_answers`]).
pub(crate) fn give_role(entry: &mut ControlConfig, role: Option<FanRole>) {
    if cpu_taken_off(Some(entry), role) {
        entry.zero_rpm_allowed = Some(false);
    }
    entry.role = role;
}

/// The duty a pump holds in every preset unless a curve was released for it
/// (`PUMP_FIXED`, ADR-0019): full speed, the one number nobody is wrong with.
pub(crate) const PUMP_FIXED: f32 = 100.0;

/// The floor the setup gives a pump released to follow a curve, in per cent
/// (`PUMP_MINIMUM`).
pub(crate) const PUMP_MINIMUM: f32 = 60.0;

/// The role a fan without one is regulated as (`FALLBACK_ROLE`): the
/// processor's curve, the careful choice for a fan nobody has placed.
pub(crate) const FALLBACK_ROLE: FanRole = FanRole::Cpu;

/// Duty over temperature, per preset, for the processor and any fan without
/// a role (`PRESET_POINTS`). None starts at 0 %: a curve that stops a fan
/// should be somebody's decision, not a default.
pub(crate) fn preset_points(preset: Preset) -> &'static [[f32; 2]] {
    match preset {
        Preset::Leise => &[
            [30.0, 20.0],
            [45.0, 25.0],
            [62.0, 38.0],
            [75.0, 62.0],
            [88.0, 100.0],
        ],
        Preset::Ausgewogen => &[
            [30.0, 30.0],
            [40.0, 32.0],
            [58.0, 52.0],
            [72.0, 78.0],
            [84.0, 100.0],
        ],
        Preset::Leistung => &[
            [30.0, 40.0],
            [35.0, 48.0],
            [52.0, 72.0],
            [66.0, 92.0],
            [78.0, 100.0],
        ],
    }
}

/// Duty over the air in the case, per preset (`CASE_POINTS`).
pub(crate) fn case_points(preset: Preset) -> &'static [[f32; 2]] {
    match preset {
        Preset::Leise => &[
            [25.0, 20.0],
            [35.0, 25.0],
            [45.0, 40.0],
            [55.0, 70.0],
            [65.0, 100.0],
        ],
        Preset::Ausgewogen => &[
            [25.0, 30.0],
            [33.0, 32.0],
            [43.0, 52.0],
            [53.0, 80.0],
            [62.0, 100.0],
        ],
        Preset::Leistung => &[
            [25.0, 40.0],
            [30.0, 48.0],
            [40.0, 72.0],
            [50.0, 92.0],
            [58.0, 100.0],
        ],
    }
}

/// Duty over the leading temperature for a pump released to follow one
/// (`PUMP_POINTS`, ADR-0019).
fn pump_points(preset: Preset) -> &'static [[f32; 2]] {
    match preset {
        Preset::Leise => &[[30.0, 60.0], [50.0, 60.0], [65.0, 75.0], [80.0, 100.0]],
        Preset::Ausgewogen => &[[30.0, 60.0], [45.0, 65.0], [60.0, 80.0], [75.0, 100.0]],
        Preset::Leistung => &[[30.0, 70.0], [40.0, 75.0], [55.0, 90.0], [70.0, 100.0]],
    }
}

/// How far the temperature must move before the duty follows, per preset
/// (`PRESET_HYSTERESIS`): the quiet preset is the slow one.
pub(crate) fn preset_hysteresis(preset: Preset) -> f32 {
    match preset {
        Preset::Leise => 4.0,
        Preset::Ausgewogen => 3.0,
        Preset::Leistung => 2.0,
    }
}

/// How long a fan takes at the least to come down over the full range, per
/// preset, in seconds - nothing for no limit (`PRESET_FALL_S`, ADR-0108).
pub(crate) fn preset_fall_s(preset: Preset) -> Option<f32> {
    match preset {
        Preset::Leise => Some(30.0),
        Preset::Ausgewogen => Some(15.0),
        Preset::Leistung => None,
    }
}

/// How much slower a radiator answers than the processor's curve, in kelvin
/// (`RADIATOR_EXTRA_HYSTERESIS`); a pump on a curve as well.
const RADIATOR_EXTRA_HYSTERESIS: f32 = 2.0;

/// The shape a preset gives a role.
pub(crate) fn role_points(role: FanRole, preset: Preset) -> &'static [[f32; 2]] {
    match role {
        FanRole::Case => case_points(preset),
        FanRole::Pump => pump_points(preset),
        FanRole::Cpu | FanRole::Radiator => preset_points(preset),
    }
}

/// How far the temperature must move before a role's duty follows
/// (`role_hysteresis`).
pub(crate) fn role_hysteresis(role: FanRole, preset: Preset) -> f32 {
    match role {
        FanRole::Radiator | FanRole::Pump => preset_hysteresis(preset) + RADIATOR_EXTRA_HYSTERESIS,
        FanRole::Cpu | FanRole::Case => preset_hysteresis(preset),
    }
}

/// Identifier of the curve a preset writes for a role.
fn curve_id(preset: Preset, role: FanRole) -> String {
    format!("setup-{}-{}", preset.id(), role_word(role))
}

/// Whether a curve is one a setup wrote - under this build's names or the
/// earlier ones, which had one curve per preset and no role
/// (`written_by_setup`).
fn written_by_setup(id: &str) -> bool {
    Preset::ALL.iter().any(|preset| {
        let own = format!("setup-{}", preset.id());
        id == own || id.starts_with(&format!("{own}-"))
    })
}

/// A profile that decides nothing: every control left to its hardware, or
/// none named at all.
fn decides_nothing(profile: &Profile) -> bool {
    crate::pages::overview::profile_switch::decides_nothing(profile)
}

/// Whether HardwareCockpit regulates nothing under this configuration
/// (`regulates_nothing`): no profile in force, or one that leaves every
/// control to its hardware. A fixed duty counts as regulating.
pub(crate) fn regulates_nothing(config: &Config) -> bool {
    config
        .profiles
        .iter()
        .find(|profile| Some(&profile.id) == config.active_profile.as_ref())
        .is_none_or(decides_nothing)
}

/// The temperatures a suggestion may name: the hardware's own, and the
/// custom ones only where there is nothing else (`suggestible`).
fn suggestible(sensors: &[SensorInfo]) -> Vec<&SensorInfo> {
    let temperatures: Vec<&SensorInfo> = sensors
        .iter()
        .filter(|sensor| sensor.kind == "temperature")
        .collect();
    let hardware: Vec<&SensorInfo> = temperatures
        .iter()
        .copied()
        .filter(|sensor| !hwcockpit_config::is_custom(&sensor.id))
        .collect();
    if hardware.is_empty() {
        temperatures
    } else {
        hardware
    }
}

/// Whether a sensor is one the board labels as the system's or its own, and
/// so reads the air in the case.
pub(crate) fn air_of_case(sensor: &SensorInfo) -> bool {
    let text = format!("{} {}", sensor.name, sensor.id).to_lowercase();
    ["sys", "system", "mainboard", "motherboard"]
        .iter()
        .any(|word| text.contains(word))
}

/// The temperature the case curves follow unless somebody picks another
/// (`case_sensor`): the board's system sensor, otherwise the leading one.
pub(crate) fn case_sensor(sensors: &[SensorInfo], leading: Option<&str>) -> Option<String> {
    suggestible(sensors)
        .into_iter()
        .find(|sensor| air_of_case(sensor))
        .map(|sensor| sensor.id.clone())
        .or_else(|| leading.map(str::to_owned))
}

/// The role a given name speaks of, if it speaks of one: the pump first - a
/// "CPU pump" is a pump -, then the processor, the radiator, and anything
/// that names a place in the case.
pub(crate) fn role_from_name(name: Option<&str>) -> Option<FanRole> {
    let name = name?.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|word| name.contains(word));
    if any(&["pump"]) {
        Some(FanRole::Pump)
    } else if any(&["cpu", "prozessor", "processor"]) {
        Some(FanRole::Cpu)
    } else if any(&["radiator", "aio", "wasser"]) {
        Some(FanRole::Radiator)
    } else if any(&[
        "gehäuse", "gehause", "case", "heck", "rear", "front", "vorn", "oben", "top", "seit",
        "side", "boden", "bottom",
    ]) {
        Some(FanRole::Case)
    } else {
        None
    }
}

/// What the setup was told (`SetupChoice`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SetupChoice {
    /// The preset whose profile is made active.
    pub(crate) preset: Preset,
    /// The temperature the processor's and the radiators' curves follow.
    pub(crate) sensor: String,
    /// The temperature the case curves follow (ADR-0018).
    pub(crate) case_sensor: String,
    /// The controls the presets drive: the measured ones and the pumps.
    pub(crate) controls: Vec<String>,
    /// Whether the pumps were released to follow a curve (ADR-0019).
    pub(crate) pump_curve: bool,
    /// Names given to controls; blank ones are left out.
    pub(crate) names: BTreeMap<String, String>,
    /// Roles, by control: `None` for a control somebody said has none.
    pub(crate) roles: BTreeMap<String, Option<FanRole>>,
}

/// The duty a measured fan is never driven below, in whole per cent: its
/// start duty, rounded up.
fn minimum_for(start: f32) -> f32 {
    start.ceil().min(100.0)
}

/// A control with the fall its preset gives it, unless it already has one
/// (`with_fall`, ADR-0108).
fn with_fall(entry: &ControlConfig, preset: Preset) -> ControlConfig {
    match preset_fall_s(preset) {
        Some(seconds) if entry.params.step_down.is_none() => {
            let mut fallen = entry.clone();
            fallen.params.step_down = Some(100.0 / seconds);
            fallen
        }
        _ => entry.clone(),
    }
}

/// A control with the start and stop its calibration measured, as the ones
/// the engine applies (ADR-0113) - unless it has either already
/// (`with_measured`).
pub(crate) fn with_measured(entry: &ControlConfig) -> ControlConfig {
    let Some(measured) = &entry.calibration else {
        return entry.clone();
    };
    if entry.params.start.is_some() || entry.params.stop.is_some() {
        return entry.clone();
    }
    let mut applied = entry.clone();
    applied.params.start = Some(measured.start);
    applied.params.stop = Some(measured.stop);
    applied
}

/// The names given to controls, written into the configuration
/// (`with_names`).
fn with_names(config: &mut Config, names: &BTreeMap<String, String>) {
    for (id, given) in names {
        let name = given.trim();
        if !name.is_empty() {
            config.controls.entry(id.clone()).or_default().name = Some(name.to_owned());
        }
    }
}

/// The roles given to controls, written into the configuration
/// (`with_roles`, ADR-0018) by [`give_role`] - the role "CPU" taken off an
/// output nobody decided about with "may not stand still" beside the new
/// one (ADR-0271): `None` takes a stored role away; a pump
/// loses a release to stand still, which the service refuses beside the
/// role.
fn with_roles(config: &mut Config, roles: &BTreeMap<String, Option<FanRole>>) {
    for (id, role) in roles {
        match role {
            Some(role) => {
                let entry = config.controls.entry(id.clone()).or_default();
                give_role(entry, Some(*role));
                if *role == FanRole::Pump && entry.zero_rpm_allowed == Some(true) {
                    entry.zero_rpm_allowed = None;
                }
            }
            None => {
                if let Some(entry) = config.controls.get_mut(id) {
                    give_role(entry, None);
                }
            }
        }
    }
}

/// Names and roles together: what the setup learnt about the ports
/// (`with_answers`).
pub(crate) fn with_answers(
    config: &Config,
    names: &BTreeMap<String, String>,
    roles: &BTreeMap<String, Option<FanRole>>,
) -> Config {
    let mut answered = config.clone();
    with_names(&mut answered, names);
    with_roles(&mut answered, roles);
    answered
}

/// The curves the profiles and mixes left in place still point at
/// (`referenced`).
fn referenced(profiles: &[Profile], curves: &[CurveDef]) -> BTreeSet<String> {
    let mut used = BTreeSet::new();
    for profile in profiles {
        for mode in profile.assignments.values() {
            if let Mode::Curve { curve } = mode {
                used.insert(curve.clone());
            }
        }
    }
    for curve in curves {
        if let CurveDef::Mix { curves, .. } = curve {
            used.extend(curves.iter().cloned());
        }
    }
    used
}

/// The roles a setup writes curves for, in the order of [`ROLES`]
/// (`roles_written`): those of the controls it drives, a fan without one as
/// the fallback, a pump only when it was released to follow a curve.
/// Nothing on a curve still leaves the fallback's.
pub(crate) fn roles_written(
    controls: &[String],
    role_of: &dyn Fn(&str) -> FanRole,
    pump_curve: bool,
) -> Vec<FanRole> {
    let in_use: Vec<FanRole> = controls
        .iter()
        .map(|control| role_of(control))
        .filter(|role| *role != FanRole::Pump || pump_curve)
        .collect();
    if in_use.is_empty() {
        vec![FALLBACK_ROLE]
    } else {
        ROLES
            .into_iter()
            .filter(|role| in_use.contains(role))
            .collect()
    }
}

/// The configuration with the setup's answers written into it
/// (`with_setup`): per preset one graph curve per role in use in the
/// preset's own profile, named by its role (ADR-0193); a pump held at a
/// fixed duty on a curve "Fest"; one profile per preset, the chosen one in
/// force; empty profiles dropped unless they hold curves of somebody's own;
/// the names and roles; for every measured fan its measured start and stop
/// and a minimum at its start, unless it was released to stand still; the
/// chosen preset's fall. The revision is left alone.
#[expect(
    clippy::too_many_lines,
    reason = "the steps of the setup, in their order"
)]
pub(crate) fn with_setup(config: &Config, choice: &SetupChoice, words: &dyn Words) -> Config {
    let answered = with_answers(config, &choice.names, &choice.roles);
    let role_of = |control: &str| -> FanRole {
        answered
            .controls
            .get(control)
            .and_then(|entry| entry.role)
            .unwrap_or(FALLBACK_ROLE)
    };
    let roles = roles_written(&choice.controls, &role_of, choice.pump_curve);
    let fixed = |control: &str| role_of(control) == FanRole::Pump && !choice.pump_curve;
    let holds_a_pump = choice.controls.iter().any(|control| fixed(control));

    let own_curve = |curve: &CurveDef, profile: &str| {
        curve.profile() == profile && !written_by_setup(curve.id())
    };
    let kept_profiles: Vec<Profile> = config
        .profiles
        .iter()
        .filter(|profile| {
            !Preset::ALL.iter().any(|preset| preset.id() == profile.id)
                && (!decides_nothing(profile)
                    || config
                        .curves
                        .iter()
                        .any(|curve| own_curve(curve, &profile.id)))
        })
        .cloned()
        .collect();

    let mut written: BTreeSet<String> = BTreeSet::new();
    for preset in Preset::ALL {
        for role in &roles {
            written.insert(curve_id(preset, *role));
        }
        if holds_a_pump {
            written.insert(curve_id(preset, FanRole::Pump));
        }
    }
    let others: Vec<CurveDef> = config
        .curves
        .iter()
        .filter(|curve| !written_by_setup(curve.id()) && !written.contains(curve.id()))
        .cloned()
        .collect();
    let mut preset_curves: Vec<CurveDef> = Vec::new();
    for preset in Preset::ALL {
        let mut taken: Vec<String> = others
            .iter()
            .filter(|curve| curve.profile() == preset.id())
            .map(|curve| curve.name().to_owned())
            .collect();
        let mut named = |role: FanRole| {
            let name = free_name(words.role_name(role_word(role)), &taken);
            taken.push(name.clone());
            name
        };
        for role in &roles {
            preset_curves.push(CurveDef::Graph {
                id: curve_id(preset, *role),
                name: named(*role),
                profile: preset.id().to_owned(),
                sensor: if *role == FanRole::Case {
                    choice.case_sensor.clone()
                } else {
                    choice.sensor.clone()
                },
                points: role_points(*role, preset)
                    .iter()
                    .map(|&point| Point::from(point))
                    .collect(),
                hysteresis: Hysteresis {
                    celsius: role_hysteresis(*role, preset),
                    ignore_at_limits: false,
                },
                output: Output::default(),
            });
        }
        if holds_a_pump {
            preset_curves.push(CurveDef::Flat {
                id: curve_id(preset, FanRole::Pump),
                name: named(FanRole::Pump),
                profile: preset.id().to_owned(),
                percent: PUMP_FIXED,
                output: Output::default(),
            });
        }
    }

    let preset_profiles: Vec<Profile> = Preset::ALL
        .iter()
        .map(|&preset| Profile {
            id: preset.id().to_owned(),
            name: words.preset_name(preset.id()).to_owned(),
            assignments: choice
                .controls
                .iter()
                .map(|control| {
                    let role = if fixed(control) {
                        FanRole::Pump
                    } else {
                        role_of(control)
                    };
                    (
                        control.clone(),
                        Mode::Curve {
                            curve: curve_id(preset, role),
                        },
                    )
                })
                .collect(),
        })
        .collect();

    let still_used = referenced(&kept_profiles, &others);
    let kept_of_ours: Vec<CurveDef> = config
        .curves
        .iter()
        .filter(|curve| {
            written_by_setup(curve.id())
                && !written.contains(curve.id())
                && still_used.contains(curve.id())
        })
        .cloned()
        .collect();
    let profiles: Vec<Profile> = kept_profiles.into_iter().chain(preset_profiles).collect();
    let standing: BTreeSet<&str> = profiles.iter().map(|profile| profile.id.as_str()).collect();
    let placed = |curve: &CurveDef| standing.contains(curve.profile());

    let mut controls = answered.controls.clone();
    for id in &choice.controls {
        let given = controls.get(id).cloned();
        let base = given.clone().unwrap_or_default();
        let current = if fixed(id) {
            base
        } else {
            with_fall(&base, choice.preset)
        };
        if Some(&current) != given.as_ref() && current != ControlConfig::default() {
            controls.insert(id.clone(), current.clone());
        }
        let minimum = current.params.minimum;
        if role_of(id) == FanRole::Pump {
            // Never measured, so no start duty to keep it above. On a curve
            // it gets the floor the service insists on.
            if choice.pump_curve && minimum == 0.0 {
                let mut floored = current.clone();
                floored.params.minimum = PUMP_MINIMUM;
                controls.insert(id.clone(), floored);
            }
            continue;
        }
        let applied = with_measured(&current);
        if applied != current {
            controls.insert(id.clone(), applied.clone());
        }
        // Except a fan somebody released to stand still: it keeps a minimum
        // of nought, so that its measured stop and start act.
        if let Some(start) = applied.calibration.as_ref().map(|measured| measured.start)
            && minimum == 0.0
            && applied.zero_rpm_allowed != Some(true)
        {
            let mut lifted = applied.clone();
            lifted.params.minimum = minimum_for(start);
            controls.insert(id.clone(), lifted);
        }
    }

    Config {
        curves: others
            .iter()
            .filter(|curve| placed(curve))
            .chain(kept_of_ours.iter().filter(|curve| placed(curve)))
            .cloned()
            .chain(preset_curves)
            .collect(),
        profiles: profiles.clone(),
        active_profile: Some(choice.preset.id().to_owned()),
        controls,
        ..answered
    }
}

#[cfg(test)]
mod tests {
    //! What the first-run setup writes.

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    const FAN: &str = "lpc/x/pwm/0";
    const CASE: &str = "lpc/x/pwm/1";
    const PUMP: &str = "lpc/x/pwm/2";

    fn german() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn a_config(controls: &serde_json::Value) -> Config {
        document(&serde_json::json!({
            "controls": controls,
        }))
        .expect("a configuration")
    }

    /// The word a role is stored as is the
    /// word the file writes for it, so that the overview's cards, which
    /// read the role by it rather than by writing the file's form each
    /// frame, name every role as before.
    #[test]
    fn the_word_a_role_is_stored_as_is_the_file_s() {
        for role in ROLES {
            let written = serde_json::to_value(role).expect("a role is written");
            assert_eq!(written.as_str(), Some(role_word(role)), "{role:?}");
        }
    }

    /// ADR-0271: the setup's roles write "may not stand
    /// still" where they take the role "CPU" off an output nobody decided
    /// about - for another role, for the pump or for none, with a preset or
    /// without - and that takes no floor away as the service judges it; an
    /// output allowed or forbidden keeps what it has, a pump losing a
    /// release as before, and a role kept or given anew writes nothing.
    #[test]
    fn the_setup_takes_the_processor_s_role_off_with_the_fan_kept_turning() {
        let stored = a_config(&serde_json::json!({
            FAN: { "role": "cpu" },
            CASE: { "role": "cpu", "zero_rpm_allowed": true },
            PUMP: { "role": "cpu", "zero_rpm_allowed": false },
            "lpc/x/pwm/3": { "role": "cpu" },
            "lpc/x/pwm/4": { "role": "cpu" },
            "lpc/x/pwm/5": { "role": "case" },
        }));
        let mut given = roles(&[
            (FAN, FanRole::Case),
            (CASE, FanRole::Pump),
            (PUMP, FanRole::Radiator),
            ("lpc/x/pwm/3", FanRole::Pump),
            ("lpc/x/pwm/5", FanRole::Radiator),
        ]);
        given.insert("lpc/x/pwm/4".to_owned(), None);
        given.insert("lpc/x/pwm/6".to_owned(), Some(FanRole::Case));
        let answered = with_answers(&stored, &BTreeMap::new(), &given);
        let standing = |id: &str| answered.controls[id].zero_rpm_allowed;
        assert_eq!(standing(FAN), Some(false));
        assert_eq!(standing("lpc/x/pwm/3"), Some(false));
        assert_eq!(standing("lpc/x/pwm/4"), Some(false));
        assert_eq!(answered.controls["lpc/x/pwm/4"].role, None);
        assert_eq!(standing(CASE), None, "a pump loses its release");
        assert_eq!(standing(PUMP), Some(false));
        assert_eq!(standing("lpc/x/pwm/5"), None);
        assert_eq!(standing("lpc/x/pwm/6"), None);
        for id in [FAN, "lpc/x/pwm/3", "lpc/x/pwm/4"] {
            assert!(
                !hwcockpit_config::takes_a_floor_away(
                    stored.controls.get(id),
                    answered.controls.get(id)
                ),
                "{id}"
            );
        }

        let mut setup = choice(Preset::Leise, &[FAN]);
        setup.roles = roles(&[(FAN, FanRole::Case)]);
        let written = with_setup(&stored, &setup, &*german());
        assert_eq!(written.controls[FAN].role, Some(FanRole::Case));
        assert_eq!(written.controls[FAN].zero_rpm_allowed, Some(false));
    }

    /// A stored configuration: the default document with these parts over it.
    fn document(overlay: &serde_json::Value) -> Result<Config, serde_json::Error> {
        let mut base = serde_json::to_value(Config::default())?;
        if let (Some(base), Some(overlay)) = (base.as_object_mut(), overlay.as_object()) {
            base.extend(overlay.clone());
        }
        serde_json::from_value(base)
    }

    fn choice(preset: Preset, controls: &[&str]) -> SetupChoice {
        SetupChoice {
            preset,
            sensor: "cpu/0/temp/package".to_owned(),
            case_sensor: "lpc/x/temp/0".to_owned(),
            controls: controls.iter().map(|&id| id.to_owned()).collect(),
            pump_curve: false,
            names: BTreeMap::new(),
            roles: BTreeMap::new(),
        }
    }

    fn roles(pairs: &[(&str, FanRole)]) -> BTreeMap<String, Option<FanRole>> {
        pairs
            .iter()
            .map(|(id, role)| ((*id).to_owned(), Some(*role)))
            .collect()
    }

    /// The seconds a fall of so many per cent a second takes over the range.
    fn ramp_seconds(step: Option<f32>) -> Option<f32> {
        step.map(|step| (100.0 / step).round())
    }

    /// ADR-0108: the quiet presets fall slowly, the rise is free, and only
    /// the chosen preset's fall is written.
    #[test]
    fn the_quiet_presets_slow_the_fall_and_leave_the_rise_free() {
        let speech = german();
        for preset in [Preset::Leise, Preset::Ausgewogen] {
            let written = with_setup(
                &a_config(&serde_json::json!({})),
                &choice(preset, &[FAN]),
                &*speech,
            );
            let params = &written.controls[FAN].params;
            assert_eq!(ramp_seconds(params.step_down), preset_fall_s(preset));
            assert_eq!(params.step_up, None);
        }
        let written = with_setup(
            &a_config(&serde_json::json!({})),
            &choice(Preset::Leistung, &[FAN]),
            &*speech,
        );
        assert!(!written.controls.contains_key(FAN));
    }

    /// A fall somebody set is kept, and the minimum at the start written
    /// beside it.
    #[test]
    fn a_fall_somebody_set_is_kept_with_the_minimum_beside_it() {
        let config = a_config(&serde_json::json!({ FAN: {
            "params": { "step_down": 2 },
            "calibration": { "start": 27.2, "stop": 20, "rpm_min": 400, "rpm_max": 1500, "table": [] },
        }}));
        let written = with_setup(&config, &choice(Preset::Leise, &[FAN]), &*german());
        assert_eq!(written.controls[FAN].params.step_down, Some(2.0));
        assert!((written.controls[FAN].params.minimum - 28.0).abs() < f32::EPSILON);
    }

    /// A pump held at a fixed duty gets no fall; one on a curve the fall and
    /// its floor.
    #[test]
    fn a_pump_held_gets_no_fall_and_one_on_a_curve_its_floor() {
        let speech = german();
        let mut held = choice(Preset::Leise, &[PUMP]);
        held.roles = roles(&[(PUMP, FanRole::Pump)]);
        let fixed = with_setup(&a_config(&serde_json::json!({})), &held, &*speech);
        assert_eq!(fixed.controls[PUMP].params.step_down, None);
        assert!(fixed.controls[PUMP].params.minimum.abs() < f32::EPSILON);
        let curved = with_setup(
            &a_config(&serde_json::json!({})),
            &SetupChoice {
                pump_curve: true,
                ..held
            },
            &*speech,
        );
        assert_eq!(
            ramp_seconds(curved.controls[PUMP].params.step_down),
            Some(30.0)
        );
        assert!((curved.controls[PUMP].params.minimum - PUMP_MINIMUM).abs() < f32::EPSILON);
    }

    /// ADR-0113: the measured start and stop beside the minimum; a fan
    /// released to stand still keeps a minimum of nought; a pair written by
    /// hand stays; a pump gets none.
    #[test]
    fn the_measured_start_and_stop_are_applied_as_the_engine_reads_them() {
        let speech = german();
        let measured = serde_json::json!({ "start": 27.2, "stop": 20, "rpm_min": 400, "rpm_max": 1500, "table": [] });
        let written = with_setup(
            &a_config(&serde_json::json!({ FAN: { "calibration": measured } })),
            &choice(Preset::Leise, &[FAN]),
            &*speech,
        );
        let params = &written.controls[FAN].params;
        assert_eq!((params.start, params.stop), (Some(27.2), Some(20.0)));
        assert!((params.minimum - 28.0).abs() < f32::EPSILON);

        let released = with_setup(
            &a_config(
                &serde_json::json!({ FAN: { "zero_rpm_allowed": true, "calibration": measured } }),
            ),
            &choice(Preset::Leise, &[FAN]),
            &*speech,
        );
        assert!(released.controls[FAN].params.minimum.abs() < f32::EPSILON);
        assert_eq!(released.controls[FAN].params.stop, Some(20.0));

        let by_hand = with_setup(
            &a_config(
                &serde_json::json!({ FAN: { "params": { "start": 15 }, "calibration": measured } }),
            ),
            &choice(Preset::Leise, &[FAN]),
            &*speech,
        );
        assert_eq!(by_hand.controls[FAN].params.start, Some(15.0));
        assert_eq!(by_hand.controls[FAN].params.stop, None);

        let mut pumped = choice(Preset::Leise, &[PUMP]);
        pumped.roles = roles(&[(PUMP, FanRole::Pump)]);
        let pumped = with_setup(
            &a_config(&serde_json::json!({ PUMP: { "calibration": measured } })),
            &pumped,
            &*speech,
        );
        assert_eq!(pumped.controls[PUMP].params.start, None);
    }

    fn curves_of(config: &Config, profile: &str) -> Vec<(String, &'static str, String)> {
        config
            .curves
            .iter()
            .filter(|curve| curve.profile() == profile)
            .map(|curve| {
                let kind = match curve {
                    CurveDef::Graph { .. } => "graph",
                    CurveDef::Flat { .. } => "flat",
                    _ => "other",
                };
                (curve.id().to_owned(), kind, curve.name().to_owned())
            })
            .collect()
    }

    /// ADR-0193: each preset's curves in its own profile, named by their
    /// role; a pump not released on a curve "Fest" at full speed.
    #[test]
    fn each_preset_s_curves_are_in_its_own_profile_named_by_their_role() {
        let speech = german();
        let mut asked = choice(Preset::Leise, &[FAN, CASE, PUMP]);
        asked.roles = roles(&[
            (FAN, FanRole::Cpu),
            (CASE, FanRole::Case),
            (PUMP, FanRole::Pump),
        ]);
        let released = with_setup(
            &a_config(&serde_json::json!({})),
            &SetupChoice {
                pump_curve: true,
                ..asked.clone()
            },
            &*speech,
        );
        for preset in Preset::ALL {
            let id = preset.id();
            assert_eq!(
                curves_of(&released, id),
                [
                    (format!("setup-{id}-cpu"), "graph", "CPU".to_owned()),
                    (format!("setup-{id}-case"), "graph", "Gehäuse".to_owned()),
                    (format!("setup-{id}-pump"), "graph", "Pumpe".to_owned()),
                ]
            );
        }
        let held = with_setup(&a_config(&serde_json::json!({})), &asked, &*speech);
        for preset in Preset::ALL {
            let id = preset.id();
            assert_eq!(
                curves_of(&held, id)[2],
                (format!("setup-{id}-pump"), "flat", "Pumpe".to_owned())
            );
            let profile = held
                .profiles
                .iter()
                .find(|profile| profile.id == id)
                .expect("profile");
            assert_eq!(
                profile.assignments[PUMP],
                Mode::Curve {
                    curve: format!("setup-{id}-pump")
                }
            );
        }
        assert!(held.controls[PUMP].params.minimum.abs() < f32::EPSILON);
        assert_eq!(held.active_profile.as_deref(), Some("leise"));
    }

    /// What somebody made is kept, a name that is taken is numbered, and an
    /// empty default is dropped.
    #[test]
    fn what_somebody_made_is_kept_and_an_empty_default_dropped() {
        let speech = german();
        let own = |id: &str, profile: &str, name: &str| serde_json::json!({ "type": "flat", "id": id, "name": name, "profile": profile, "percent": 40 });
        let config: Config = document(&serde_json::json!({
            "curves": [
                own("mine", "leise", "CPU"),
                own("night", "nacht", "Nacht"),
                own("setup-leise-radiator", "leise", "Radiator"),
            ],
            "profiles": [
                { "id": "standard", "name": "Standard", "assignments": {} },
                { "id": "nacht", "name": "Nacht", "assignments": {} },
                { "id": "leise", "name": "Leise", "assignments": {} },
            ],
            "active_profile": "standard",
        }))
        .expect("config");
        let mut asked = choice(Preset::Leise, &[FAN, CASE, PUMP]);
        asked.roles = roles(&[
            (FAN, FanRole::Cpu),
            (CASE, FanRole::Case),
            (PUMP, FanRole::Pump),
        ]);
        let written = with_setup(&config, &asked, &*speech);
        assert_eq!(
            written
                .profiles
                .iter()
                .map(|profile| profile.id.as_str())
                .collect::<Vec<_>>(),
            ["nacht", "leise", "ausgewogen", "leistung"]
        );
        assert_eq!(
            curves_of(&written, "leise"),
            [
                ("mine".to_owned(), "flat", "CPU".to_owned()),
                ("setup-leise-cpu".to_owned(), "graph", "CPU (2)".to_owned()),
                ("setup-leise-case".to_owned(), "graph", "Gehäuse".to_owned()),
                ("setup-leise-pump".to_owned(), "flat", "Pumpe".to_owned()),
            ]
        );
        assert_eq!(
            curves_of(&written, "nacht"),
            [("night".to_owned(), "flat", "Nacht".to_owned())]
        );
    }

    /// A name speaks of a role, the pump first.
    #[test]
    fn a_name_speaks_of_a_role_the_pump_first() {
        assert_eq!(role_from_name(Some("CPU-Pumpe")), Some(FanRole::Pump));
        assert_eq!(role_from_name(Some("CPU-Lüfter")), Some(FanRole::Cpu));
        assert_eq!(role_from_name(Some("AIO oben")), Some(FanRole::Radiator));
        assert_eq!(role_from_name(Some("Gehäuse hinten")), Some(FanRole::Case));
        assert_eq!(role_from_name(Some("Fan 3")), None);
        assert_eq!(role_from_name(None), None);
    }
}
