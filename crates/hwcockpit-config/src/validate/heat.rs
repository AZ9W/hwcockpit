// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Too little duty in the heat, outside the emergency rule's reach
//! (ADR-0109).
//!
//! ADR-0039 left out its A3 - "too little at the upper end" - because the
//! right threshold depends on the setup, and a warning that is often wrong
//! gets clicked away. For a curve on the processor's temperature that still
//! holds: the emergency rule watches that temperature and takes every fan to
//! full at the throttle point (ADR-0020, `for_processor` in
//! `crates/hwcockpitd/src/emergency.rs`). So it holds for a curve on the one
//! temperature a graphics card's or a drive's own rule watches (ADR-0253,
//! `for_graphics` and `for_drive` there; decided on 2026-11-21). For a curve
//! on anything else - another temperature of a drive or a card, a drive or
//! a card without a rule of its own, a mainboard or case sensor, a custom
//! sensor - nothing catches a timid curve, and this is the one rule that
//! says so.
//!
//! The thresholds are ADR-0109's table. A limit the device reports itself
//! comes first: a drive's warning temperature, a graphics card's highest
//! temperature less ten kelvin. Only where it reports none does a fixed value
//! apply. This crate knows no hardware, so whoever checks hands those limits
//! in as [`Heat`]; a check without them uses the fixed values throughout.
//!
//! **The rule believes what it is handed**, so it is the caller's to hand in
//! only what is a limit. The service hands in the drives' warning
//! temperatures and, for a card whose driver states one through Windows, the
//! highest temperature before damage, for the temperature the card is built
//! round (ADR-0215; `heat` in
//! `crates/hwcockpitd/src/ipc/handlers/config.rs`) - not the number NVAPI
//! reports beside a reading, which is the range of the sensor (ADR-0121).
//! Every other graphics temperature is held to the fixed 85 °C.

use std::collections::{BTreeMap, BTreeSet};

use super::{IssueCode, Report, named, pump_floor, running_floor};
use crate::controls::Calibration;
use crate::curves::{CurveDef, Output, Point};
use crate::profiles::Mode;
use crate::sensors::is_custom;
use crate::{Config, ControlConfig};

/// What a machine knows about heat that a file does not (ADR-0109).
///
/// Built by the service from what it found when it started and what its
/// drives last said. Plain identifiers and numbers, so that this crate stays
/// free of hardware types. [`Heat::default`] is a check that knows nothing:
/// no sensor counts as watched, and every critical temperature is the fixed
/// one.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Heat {
    /// The sensors the processor's emergency rule watches (ADR-0020) - its
    /// package temperature, `cpu/0/temp/package` or `cpu/0/temp/tctl`.
    ///
    /// A curve on one of them, or on another temperature of the same device,
    /// is left to that rule: the processor whose core runs hot is the
    /// processor whose package reaches the throttle point.
    pub watched: BTreeSet<String>,
    /// The sensors the graphics cards' and the drives' own emergency rules
    /// watch (ADR-0253) - a card's temperature, a drive's composite,
    /// `storage/<n>/temp/composite` -, where a rule exists.
    ///
    /// A curve on one of them is left to its rule as a curve on one of
    /// `watched` is (decided on 2026-11-21) - but these alone: another
    /// temperature of the same card or drive is not what its rule reads, and
    /// is asked about as before. An offset that takes such a curve to nought
    /// is still asked about at ADR-0109's critical temperature
    /// ([`IssueCode::OffsetZeroHot`] with `limit` `device` or `assumed`), not
    /// at the processor's entry.
    pub devices: BTreeSet<String>,
    /// The limits devices report about themselves, by sensor identifier, in
    /// degrees Celsius and as reported.
    ///
    /// A drive's `WarningTemperature`; a graphics card's highest temperature
    /// before damage where its driver states one (ADR-0215). What the rule
    /// makes of them is its
    /// own business: for a card, ten kelvin less. A number that is not a
    /// plausible temperature is treated as not reported - and a plausible
    /// one is believed, so the upper end of a sensor's range does not belong
    /// here (ADR-0121).
    pub limits: BTreeMap<String, f32>,
    /// Where the processor's emergency rule enters by itself on this
    /// machine, in degrees Celsius (ADR-0142): the temperature at which a
    /// curve on one of `watched` is asked what an offset makes of it
    /// (ADR-0253) - unless the configuration checked sets an entry of its
    /// own in its section `safety`, which is then the one. `None` where the
    /// rule has no source, and in a check that knows no machine: such a
    /// curve is asked at an entry only a configuration sets, or not at all.
    pub entry: Option<f32>,
}

/// What a sensor measures, as far as the thresholds of ADR-0109 tell kinds
/// apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A drive, NVMe or SATA.
    Drive,
    /// A graphics adapter.
    Graphics,
    /// A mainboard or case sensor, or anything else the hardware reports.
    Board,
    /// A sensor computed from others (ADR-0022). The emergency rule does not
    /// see these (`data-model.md`, section 5).
    Custom,
}

impl Kind {
    /// The kind of a temperature sensor, by its identifier; `None` for one
    /// that is not a temperature.
    ///
    /// Read off the identifier because that is all a file holds:
    /// `<source>/<device>/<kind>/<channel>` (`data-model.md`, section 1),
    /// with `temp` as the kind of every temperature the service builds
    /// (`cpu.rs`, `nvidia.rs`, `amd.rs`, `gpu.rs`, `storage.rs`, `hardware.rs` in
    /// `crates/hwcockpitd/src`). A custom sensor is a temperature by
    /// definition (ADR-0022).
    fn of(sensor: &str) -> Option<Self> {
        if is_custom(sensor) {
            return Some(Self::Custom);
        }
        if !sensor.split('/').any(|segment| segment == "temp") {
            return None;
        }
        Some(if sensor.starts_with("storage/") {
            Self::Drive
        } else if sensor.starts_with("gpu/") {
            Self::Graphics
        } else {
            Self::Board
        })
    }

    /// The closed English word the finding carries as `what`.
    fn word(self) -> &'static str {
        match self {
            Self::Drive => "drive",
            Self::Graphics => "graphics",
            Self::Board => "board",
            Self::Custom => "custom",
        }
    }

    /// The same, for the English sentence.
    fn named(self) -> &'static str {
        match self {
            Self::Drive => "a drive",
            Self::Graphics => "a graphics card",
            Self::Board => "a mainboard or case sensor",
            Self::Custom => "a custom sensor",
        }
    }

    /// The least effective duty at the critical temperature, in percent.
    fn minimum(self) -> f32 {
        match self {
            Self::Graphics => 50.0,
            Self::Drive | Self::Board | Self::Custom => 40.0,
        }
    }

    /// The critical temperature where the device reports none.
    ///
    /// A project choice and not a vendor fact (ADR-0109): 70 for a drive is
    /// the low end of what drives report, 85 for a graphics core and 70 for
    /// the rest are deliberately cautious.
    fn assumed(self) -> f32 {
        match self {
            Self::Graphics => 85.0,
            Self::Drive | Self::Board | Self::Custom => 70.0,
        }
    }

    /// The critical temperature from what the device reports, where this
    /// kind takes one at all.
    fn critical_of(self, reported: f32) -> Option<f32> {
        match self {
            Self::Drive => Some(reported),
            Self::Graphics => Some(reported - GRAPHICS_MARGIN),
            Self::Board | Self::Custom => None,
        }
    }
}

/// How far below a graphics card's own highest temperature its critical one
/// lies, in kelvin (ADR-0109).
const GRAPHICS_MARGIN: f32 = 10.0;

/// Curves that give too little at a critical temperature, outside the
/// emergency rule's reach (ADR-0109).
///
/// Warnings, like ADR-0039's A1 and A2, and confirmed the same way:
/// `config.put` and `config.import` store such a document only with
/// `accept_warnings`. Kept apart from [`super::check`] because it needs the
/// machine: which sensors the emergency rules watch, and the limits the
/// devices report. Without that a curve on the processor would be warned
/// about as well - the very case in which this warning would be wrong most
/// often. A curve on a sensor an emergency rule watches - the processor's
/// ([`Heat::watched`]) or a card's or a drive's own ([`Heat::devices`]) - is
/// left to that rule.
///
/// What is held against the minimum is the effective duty: where an output
/// follows the curve in any profile, after that output's offset, minimum and
/// stop threshold, and the weakest of them if there are several; where none
/// does, the curve alone. A curve in rpm is turned into a duty through the
/// calibration of the output that follows it, and without one there is
/// nothing to compare. Fixed, sync and mix curves have no sensor of their
/// own and are not checked.
pub fn check_heat(config: &Config, heat: &Heat) -> Vec<super::Issue> {
    let mut report = Report(Vec::new());
    for (index, curve) in config.curves.iter().enumerate() {
        let Some(sensor) = curve.sensor() else {
            continue;
        };
        offset_to_nought(&mut report, config, heat, (curve, sensor));
        if watched(heat, sensor) || heat.devices.contains(sensor) {
            continue;
        }
        let Some(kind) = Kind::of(sensor) else {
            continue;
        };
        let (celsius, own) = match heat
            .limits
            .get(sensor)
            .copied()
            .filter(|reported| plausible(*reported))
            .and_then(|reported| kind.critical_of(reported))
        {
            Some(celsius) => (celsius, true),
            None => (kind.assumed(), false),
        };
        let Some((asked, field)) = asked_at(curve, celsius) else {
            continue;
        };
        let Some(found) = effective(config, curve, asked) else {
            continue;
        };
        let minimum = kind.minimum();
        if found >= minimum {
            continue;
        }
        let shown = floored(found);
        let limit = if own { "device" } else { "assumed" };
        let whose = if own {
            "the critical temperature the device reports"
        } else {
            "the critical temperature assumed"
        };
        report.warn(
            format!("curves[{index}].{field}"),
            IssueCode::CurveTooLowHot,
            [
                ("celsius", celsius.into()),
                ("found", shown.into()),
                ("limit", limit.into()),
                ("minimum", minimum.into()),
                ("what", kind.word().into()),
            ],
            format!(
                "the curve gives {shown} % at {celsius} °C, {whose} for {}, and at least \
                 {minimum} % is meant for it there; no emergency rule watches this sensor",
                kind.named()
            ),
        );
    }
    report.finish()
}

/// An offset that takes a curve to nought in the heat (ADR-0253).
///
/// The effective duty of the check above - after an output's offset, minimum
/// and stop threshold, as the output shapes it -, at the same critical
/// temperature for a curve outside the processor's rule, and for a curve on
/// the processor's temperature at the entry of that rule (`Heat::entry`).
/// Said for each output that follows the curve and whose offset is what
/// takes it there: below nought, the curve asking for more than nought, and
/// the same output without its offset turning. A curve that asks for nought
/// by itself is ADR-0039's standstill, and a stop threshold that stops a fan
/// the curve asks little of is ADR-0109's minimum: neither is this.
///
/// Curves with a sensor of their own only, as above: a curve "Fest", sync
/// and mix curves are not asked (`asked_at`).
fn offset_to_nought(
    report: &mut Report,
    config: &Config,
    heat: &Heat,
    (curve, sensor): (&CurveDef, &str),
) {
    let (celsius, limit) = if watched(heat, sensor) {
        let set = config
            .safety
            .emergency
            .map(|thresholds| thresholds.enter_celsius);
        let Some(entry) = set.or(heat.entry).filter(|entry| entry.is_finite()) else {
            return;
        };
        (entry, "rule")
    } else {
        let Some(kind) = Kind::of(sensor) else {
            return;
        };
        match heat
            .limits
            .get(sensor)
            .copied()
            .filter(|reported| plausible(*reported))
            .and_then(|reported| kind.critical_of(reported))
        {
            Some(celsius) => (celsius, "device"),
            None => (kind.assumed(), "assumed"),
        }
    };
    let Some((asked, _)) = asked_at(curve, celsius) else {
        return;
    };
    for control in followers(config, curve.id()) {
        let shape = Shaping::of(config.controls.get(control));
        if shape.offset >= 0.0 {
            continue;
        }
        let duty = match curve.output() {
            Output::Percent => asked,
            Output::Rpm => match shape
                .calibration
                .and_then(|measured| duty_for_rpm(measured, asked))
            {
                Some(duty) => duty,
                None => continue,
            },
        };
        let unshifted = Shaping {
            offset: 0.0,
            ..Shaping::of(config.controls.get(control))
        };
        if duty <= 0.0 || shape.landed(duty) > 0.0 || unshifted.landed(duty) <= 0.0 {
            continue;
        }
        let shown = floored(duty.clamp(0.0, 100.0));
        let offset = shape.offset;
        let whose = match limit {
            "rule" => "where the processor's emergency rule enters",
            "device" => "the critical temperature the device reports",
            _ => "the critical temperature assumed",
        };
        let named = named(curve);
        report.warn(
            format!("controls[{control}].params.offset"),
            IssueCode::OffsetZeroHot,
            [
                ("asked", shown.into()),
                ("celsius", celsius.into()),
                ("curve", named.into()),
                ("limit", limit.into()),
                ("offset", offset.into()),
            ],
            format!(
                "the offset of {offset} points takes the curve \"{named}\" from {shown} % to 0 % \
                 at {celsius} °C, {whose}: the output stands still in the heat"
            ),
        );
    }
}

/// An offset that takes a curve "Fest" to nought (decided on 2026-11-21).
///
/// A fixed curve at 20 % followed by an output with an offset of -20 holds
/// that fan still at every temperature, as a fixed curve at nought does
/// (`CurveFlatZero`) - and the checks above ask only curves with a sensor of
/// their own. What is held to nought is the effective duty as there
/// ([`Shaping::landed`]): the offset added to what the curve asks, then the
/// minimum and the stop threshold. In rpm the offset is added to the duty
/// the output's calibration gives for the speed, as `drive` in
/// `crates/hwcockpit-engine/src/regulation.rs` adds it after
/// `Output::read`; a curve in rpm on an output without a calibration is
/// `RpmNeedsCalibration`'s and not said here.
///
/// Said for each output that follows the curve in any profile and whose
/// offset is what takes it there: the curve asks for more than nought, and
/// the same output without its offset turns. Never for a pump, which is held
/// to its floor whatever its offset ([`Shaping::of`], as `parameters` in
/// `crates/hwcockpit-engine/src/plan.rs` holds it): a fixed duty below its
/// floor is `PumpBelowFloor`'s. Nor for the processor's fan, kept turning
/// unless somebody allowed it to stand (ADR-0225). A machine is not
/// needed, so this is part of [`super::check`].
pub(super) fn offset_on_flat(report: &mut Report, config: &Config) {
    for curve in &config.curves {
        let CurveDef::Flat { percent, .. } = curve else {
            continue;
        };
        // Nought by itself is `CurveFlatZero`, and not a number is refused.
        if !percent.is_finite() || *percent <= 0.0 {
            continue;
        }
        for control in followers(config, curve.id()) {
            let shape = Shaping::of(config.controls.get(control));
            if !shape.offset.is_finite() || shape.offset >= 0.0 {
                continue;
            }
            let duty = match curve.output() {
                Output::Percent => *percent,
                Output::Rpm => match shape
                    .calibration
                    .and_then(|measured| duty_for_rpm(measured, *percent))
                {
                    Some(duty) => duty,
                    None => continue,
                },
            };
            let unshifted = Shaping {
                offset: 0.0,
                ..Shaping::of(config.controls.get(control))
            };
            if duty <= 0.0 || shape.landed(duty) > 0.0 || unshifted.landed(duty) <= 0.0 {
                continue;
            }
            let offset = shape.offset;
            let named = named(curve);
            report.warn(
                format!("controls[{control}].params.offset"),
                IssueCode::OffsetZeroFlat,
                [("curve", named.into()), ("offset", offset.into())],
                format!(
                    "the offset of {offset} points takes the fixed curve \"{named}\" to 0 %: the \
                     fan always stands still"
                ),
            );
        }
    }
}

/// An offset that takes a duty set by hand to nought (decided on
/// 2026-11-21).
///
/// A duty set by hand is planned as a curve "Fest" at that duty
/// (`Mode::Manual` in `plan` of `crates/hwcockpit-engine/src/plan.rs`), with
/// the output's parameters, its offset among them (`parameters` there), and
/// `drive` in `crates/hwcockpit-engine/src/regulation.rs` adds the offset to
/// it as to the target of any curve - so a duty of 20 % by hand with an
/// offset of -20 holds the fan still at every temperature, as a duty of
/// nought does (`ManualZero`). What is held to nought is the effective duty
/// as for a curve "Fest" ([`Shaping::landed`]): the offset added, then the
/// minimum and the stop threshold.
///
/// Said once for each output and each duty set by hand for it in any
/// profile, where the offset is what takes it there: the duty above nought,
/// and the same output without its offset turning. Never for a pump nor for
/// the processor's fan, as [`offset_on_flat`] says neither: a pump is held to
/// its floor whatever its offset, and a duty by hand below that floor is
/// `PumpBelowFloor`'s. A machine is not needed, so this is part of
/// [`super::check`].
pub(super) fn offset_on_manual(report: &mut Report, config: &Config) {
    let mut said: BTreeSet<(&str, u32)> = BTreeSet::new();
    for profile in &config.profiles {
        for (control, mode) in &profile.assignments {
            let Mode::Manual { percent } = mode else {
                continue;
            };
            // Nought by itself is `ManualZero`, and not a number is refused.
            if !percent.is_finite() || *percent <= 0.0 {
                continue;
            }
            let shape = Shaping::of(config.controls.get(control.as_str()));
            if !shape.offset.is_finite() || shape.offset >= 0.0 {
                continue;
            }
            let unshifted = Shaping {
                offset: 0.0,
                ..Shaping::of(config.controls.get(control.as_str()))
            };
            if shape.landed(*percent) > 0.0 || unshifted.landed(*percent) <= 0.0 {
                continue;
            }
            if !said.insert((control.as_str(), percent.to_bits())) {
                continue;
            }
            let offset = shape.offset;
            report.warn(
                format!("controls[{control}].params.offset"),
                IssueCode::OffsetZeroManual,
                [("offset", offset.into()), ("percent", (*percent).into())],
                format!(
                    "the offset of {offset} points takes the duty of {percent} % set by hand to \
                     0 %: the fan always stands still"
                ),
            );
        }
    }
}

/// Whether the emergency rule watches this sensor, or another temperature
/// of the same device.
fn watched(heat: &Heat, sensor: &str) -> bool {
    heat.watched.contains(sensor)
        || device(sensor).is_some_and(|own| {
            heat.watched
                .iter()
                .any(|source| device(source) == Some(own))
        })
}

/// The device a temperature belongs to: `cpu/0` of `cpu/0/temp/core-3`.
fn device(sensor: &str) -> Option<&str> {
    sensor.split_once("/temp/").map(|(device, _)| device)
}

/// Whether a reported limit is a temperature worth believing.
///
/// Above nought and at most the warmest a curve may mention: a drive that
/// leaves its threshold unset may well report nought.
fn plausible(celsius: f32) -> bool {
    celsius.is_finite() && celsius > 0.0 && celsius <= super::MAX_CELSIUS
}

/// A duty for a person to read: one decimal, rounded down, so that a value
/// found below the minimum is never shown as reaching it.
fn floored(percent: f32) -> f32 {
    (percent * 10.0).floor() / 10.0
}

/// What a curve asks for at `celsius` as it gets there from below, in its own
/// unit, and the field of the file that says it.
///
/// The same arithmetic as `value` in `crates/hwcockpit-engine/src/curve.rs`,
/// without what depends on the passes before: the hysteresis, which only
/// decides which temperature the curve is asked at, and the hold of a
/// trigger, which delays only the way back down.
fn asked_at(curve: &CurveDef, celsius: f32) -> Option<(f32, &'static str)> {
    match curve {
        CurveDef::Graph { points, .. } => on_graph(points, celsius).map(|value| (value, "points")),
        CurveDef::Linear {
            min_celsius,
            max_celsius,
            min_percent,
            max_percent,
            ..
        } => {
            // A linear curve without a warm end above its cold one is refused
            // by the check of its own (`LinearEnds`); nothing to say here.
            if max_celsius <= min_celsius {
                return None;
            }
            let value = interpolate(
                celsius,
                (*min_celsius, *max_celsius),
                (*min_percent, *max_percent),
            );
            Some((value, "max_percent"))
        }
        // On the way up a trigger stays at idle until the load temperature
        // (`trigger` in `curve.rs`): `celsius >= load` and not before.
        CurveDef::Trigger {
            load_celsius,
            idle_percent,
            load_percent,
            ..
        } => Some(if celsius >= *load_celsius {
            (*load_percent, "load_percent")
        } else {
            (*idle_percent, "idle_percent")
        }),
        // Above its target and its dead band the loop works up to its
        // loudest; anywhere else it holds or works down towards its quietest
        // (`towards` in `curve.rs`). A target at or above the critical
        // temperature is a curve that means to keep the sensor there.
        CurveDef::Auto {
            target_celsius,
            deadband,
            min_percent,
            max_percent,
            ..
        } => {
            let rising = celsius > target_celsius + deadband;
            let loudest = max_percent >= min_percent;
            Some(match (rising, loudest) {
                (true, true) | (false, false) => (*max_percent, "max_percent"),
                (true, false) | (false, true) => (*min_percent, "min_percent"),
            })
        }
        CurveDef::Flat { .. } | CurveDef::Sync { .. } | CurveDef::Mix { .. } => None,
    }
    .filter(|(value, _)| value.is_finite())
}

/// A temperature on a graph: clamped at its ends, a straight line between
/// two points (`on_graph` in `crates/hwcockpit-engine/src/curve.rs`).
fn on_graph(points: &[Point], celsius: f32) -> Option<f32> {
    let mut sorted: Vec<&Point> = points.iter().collect();
    sorted.sort_by(|left, right| left.celsius.total_cmp(&right.celsius));
    let first = sorted.first()?;
    let last = sorted.last()?;
    if celsius <= first.celsius {
        return Some(first.percent);
    }
    if celsius >= last.celsius {
        return Some(last.percent);
    }
    let upper = sorted.iter().position(|point| point.celsius >= celsius)?;
    let right = sorted.get(upper)?;
    let left = sorted.get(upper.checked_sub(1)?)?;
    Some(interpolate(
        celsius,
        (left.celsius, right.celsius),
        (left.percent, right.percent),
    ))
}

/// A straight line between two ends, clamped at both.
fn interpolate(value: f32, (from, to): (f32, f32), (at_from, at_to): (f32, f32)) -> f32 {
    if value <= from {
        return at_from;
    }
    if value >= to {
        return at_to;
    }
    let share = (value - from) / (to - from);
    at_from + share * (at_to - at_from)
}

/// What reaches the fans of the curve: the weakest of the outputs that
/// follow it, or the curve alone where none does.
fn effective(config: &Config, curve: &CurveDef, asked: f32) -> Option<f32> {
    let following = followers(config, curve.id());
    let output = curve.output();
    if following.is_empty() {
        return match output {
            Output::Percent => Some(asked.clamp(0.0, 100.0)),
            // A speed is a duty only through a calibration, and a curve
            // nobody follows has none.
            Output::Rpm => None,
        };
    }
    following
        .into_iter()
        .filter_map(|control| {
            let shape = Shaping::of(config.controls.get(control));
            let duty = match output {
                Output::Percent => asked,
                Output::Rpm => duty_for_rpm(shape.calibration?, asked)?,
            };
            Some(shape.landed(duty))
        })
        .reduce(f32::min)
}

/// The outputs that follow a curve in any profile.
///
/// Every profile and not only the one in force: a profile switch changes
/// which outputs follow it, not what the curve says.
fn followers<'a>(config: &'a Config, curve: &str) -> BTreeSet<&'a str> {
    config
        .profiles
        .iter()
        .flat_map(|profile| profile.assignments.iter())
        .filter_map(|(control, mode)| match mode {
            Mode::Curve { curve: followed } if followed == curve => Some(control.as_str()),
            _ => None,
        })
        .collect()
}

/// What an output does to the duty a curve asks for, as far as the file
/// says.
///
/// The stateless part of `drive()` in
/// `crates/hwcockpit-engine/src/regulation.rs`, with the parameters the
/// planner builds (`parameters` in `crates/hwcockpit-engine/src/plan.rs`) less
/// what only the hardware knows: its own minimum, and whether it can stand
/// still at all. Both would only lift a duty or keep a fan turning, so
/// leaving them out errs towards the warning rather than away from it.
struct Shaping<'a> {
    offset: f32,
    minimum: f32,
    stop: Option<f32>,
    may_stop: bool,
    calibration: Option<&'a Calibration>,
}

impl<'a> Shaping<'a> {
    fn of(entry: Option<&'a ControlConfig>) -> Self {
        let pump = entry
            .and_then(|entry| entry.role)
            .is_some_and(crate::FanRole::is_pump);
        let params = entry.map(|entry| &entry.params);
        let stored = params.map_or(0.0, |params| params.minimum);
        let minimum = if pump {
            stored.max(pump_floor(stored))
        } else {
            stored
        };
        let stop = params.and_then(|params| params.stop);
        // As on a mainboard header, where undecided is "may" - except for
        // the processor's fan, which stands still only where somebody allowed
        // it (ADR-0225). A card waits for a release this check cannot
        // see, and taking it for a header errs towards the warning.
        let may_stop = !pump && crate::allowed_to_stand(entry, false);
        // As the planner keeps such a fan turning (ADR-0198).
        let minimum = if may_stop {
            minimum
        } else {
            running_floor(minimum, stop)
        };
        Self {
            offset: params.map_or(0.0, |params| params.offset),
            minimum,
            stop,
            may_stop,
            calibration: entry.and_then(|entry| entry.calibration.as_ref()),
        }
    }

    /// Where a duty lands once the output has settled (`landing` in
    /// `crates/hwcockpit-ui/src/curves/shape.rs` says the same in the window).
    fn landed(&self, percent: f32) -> f32 {
        let asked = (percent + self.offset).clamp(0.0, 100.0);
        if asked <= 0.0 && self.may_stop {
            return 0.0;
        }
        let wanted = asked.max(self.minimum).clamp(0.0, 100.0);
        match self.stop {
            Some(stop) if wanted < stop && self.may_stop => 0.0,
            _ => wanted,
        }
    }
}

/// The duty that gives roughly this speed (`Profile::duty_for_rpm` in
/// `crates/hwcockpit-engine/src/calibration.rs`).
fn duty_for_rpm(measured: &Calibration, rpm: f32) -> Option<f32> {
    let table = &measured.table;
    let first = table.first()?;
    let last = table.last()?;
    let speed = f64::from;
    let rpm = f64::from(rpm.max(0.0));
    if rpm <= speed(first.1) {
        return Some(first.0);
    }
    if rpm >= speed(last.1) {
        return Some(last.0);
    }
    let upper = table.iter().position(|(_, at)| speed(*at) >= rpm)?;
    let (right_duty, right_rpm) = *table.get(upper)?;
    let (left_duty, left_rpm) = *table.get(upper.checked_sub(1)?)?;
    if right_rpm == left_rpm {
        return Some(left_duty);
    }
    let share = (rpm - speed(left_rpm)) / (speed(right_rpm) - speed(left_rpm));
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a share between nought and one"
    )]
    let share = share as f32;
    Some(left_duty + share * (right_duty - left_duty))
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::{Heat, check_heat};
    use crate::controls::Calibration;
    use crate::curves::{CurveDef, Hysteresis, Output, Point};
    use crate::profiles::Mode;
    use crate::validate::{CURVE_TOO_LOW_HOT, IssueParam, Level, check};
    use crate::{Config, ControlConfig, ControlParams, Issue, refused};

    const PACKAGE: &str = "cpu/0/temp/package";
    const DRIVE: &str = "storage/0/temp/composite";
    const CARD: &str = "gpu/nvidia/0/temp/core";
    const BOARD: &str = "lpc/nct6798d/temp/1";
    const CUSTOM: &str = "custom/case-avg";
    const FAN: &str = "lpc/nct6798d/control/2";

    /// A flat twenty per cent up to a hundred degrees.
    const TIMID: [(f32, f32); 2] = [(30.0, 20.0), (100.0, 20.0)];

    /// One graph curve on `sensor`, followed by nothing.
    fn on(sensor: &str, points: &[(f32, f32)]) -> Config {
        let mut config = Config::default();
        config.curves.push(CurveDef::Graph {
            id: "quiet".to_owned(),
            name: "Leise".to_owned(),
            profile: "standard".to_owned(),
            sensor: sensor.to_owned(),
            points: points
                .iter()
                .map(|(celsius, percent)| Point {
                    celsius: *celsius,
                    percent: *percent,
                })
                .collect(),
            hysteresis: Hysteresis::default(),
            output: Output::Percent,
        });
        config
    }

    /// The same curve, followed by [`FAN`] with this entry.
    fn followed(mut config: Config, entry: ControlConfig) -> Config {
        config.profiles[0].assignments.insert(
            FAN.to_owned(),
            Mode::Curve {
                curve: "quiet".to_owned(),
            },
        );
        config.controls.insert(FAN.to_owned(), entry);
        config
    }

    /// An entry with nothing but a minimum and a stop threshold.
    fn shaped(minimum: f32, stop: Option<f32>) -> ControlConfig {
        ControlConfig {
            params: ControlParams {
                minimum,
                stop,
                ..ControlParams::default()
            },
            ..ControlConfig::default()
        }
    }

    /// A machine whose emergency rule watches the processor's package.
    fn this_machine() -> Heat {
        Heat {
            watched: BTreeSet::from([PACKAGE.to_owned()]),
            devices: BTreeSet::new(),
            limits: BTreeMap::new(),
            entry: Some(95.0),
        }
    }

    /// The same machine, with one limit a device reported.
    fn reporting(sensor: &str, celsius: f32) -> Heat {
        Heat {
            limits: BTreeMap::from([(sensor.to_owned(), celsius)]),
            ..this_machine()
        }
    }

    /// A number of a finding.
    fn number(issue: &Issue, key: &str) -> f64 {
        match issue.params.get(key) {
            Some(IssueParam::Number(value)) => *value,
            other => panic!("{key} is not a number: {other:?}"),
        }
    }

    /// A word of a finding.
    fn word<'a>(issue: &'a Issue, key: &str) -> &'a str {
        match issue.params.get(key) {
            Some(IssueParam::Text(value)) => value,
            other => panic!("{key} is not a word: {other:?}"),
        }
    }

    /// The one finding a check gave.
    fn the_one(issues: &[Issue]) -> &Issue {
        assert_eq!(issues.len(), 1, "{issues:?}");
        &issues[0]
    }

    #[test]
    fn each_kind_of_sensor_has_its_temperature_and_its_minimum() {
        for (sensor, kind, celsius, minimum) in [
            (DRIVE, "drive", 70.0, 40.0),
            (CARD, "graphics", 85.0, 50.0),
            (BOARD, "board", 70.0, 40.0),
            (CUSTOM, "custom", 70.0, 40.0),
        ] {
            let issues = check_heat(&on(sensor, &TIMID), &this_machine());
            let issue = the_one(&issues);
            assert_eq!(issue.code.as_deref(), Some(CURVE_TOO_LOW_HOT));
            assert_eq!(issue.level, Level::Warn, "{sensor}");
            assert_eq!(issue.path, "curves[0].points");
            assert_eq!(word(issue, "what"), kind, "{sensor}");
            assert_eq!(word(issue, "limit"), "assumed", "{sensor}");
            assert_eq!(number(issue, "celsius"), celsius, "{sensor}");
            assert_eq!(number(issue, "minimum"), minimum, "{sensor}");
            assert_eq!(number(issue, "found"), 20.0, "{sensor}");
            assert!(!refused(&issues), "a warning, not a refusal");
        }
    }

    #[test]
    fn a_curve_that_reaches_the_minimum_is_not_warned_about_and_one_just_below_is() {
        // 40 % at 70 °C on a board sensor: exactly the minimum.
        let reaches = on(BOARD, &[(30.0, 20.0), (70.0, 40.0), (90.0, 80.0)]);
        assert_eq!(check_heat(&reaches, &this_machine()), Vec::new());

        let short = on(BOARD, &[(30.0, 20.0), (70.0, 39.5), (90.0, 80.0)]);
        let issues = check_heat(&short, &this_machine());
        assert_eq!(number(the_one(&issues), "found"), 39.5);
    }

    #[test]
    fn a_drive_is_held_to_its_own_warning_temperature_where_it_reports_one() {
        // 30 % at 70, 60 % from 80.
        let config = on(DRIVE, &[(30.0, 20.0), (70.0, 30.0), (80.0, 60.0)]);

        let assumed = check_heat(&config, &this_machine());
        assert_eq!(word(the_one(&assumed), "limit"), "assumed");

        assert_eq!(
            check_heat(&config, &reporting(DRIVE, 80.0)),
            Vec::new(),
            "at its own 80 °C the curve gives 60 %"
        );

        let lower = check_heat(&config, &reporting(DRIVE, 66.0));
        let issue = the_one(&lower);
        assert_eq!(word(issue, "limit"), "device");
        assert_eq!(number(issue, "celsius"), 66.0);
        // 20 + 36/40 of 10 = 29, said as it is.
        assert_eq!(number(issue, "found"), 29.0);
    }

    #[test]
    fn a_graphics_card_is_held_ten_kelvin_below_its_own_highest() {
        // 55 % at the assumed 85 °C, under 40 % at 77 °C.
        let config = on(CARD, &[(30.0, 30.0), (80.0, 40.0), (90.0, 70.0)]);
        assert_eq!(check_heat(&config, &this_machine()), Vec::new());

        let issues = check_heat(&config, &reporting(CARD, 87.0));
        let issue = the_one(&issues);
        assert_eq!(word(issue, "limit"), "device");
        assert_eq!(number(issue, "celsius"), 77.0);
        assert_eq!(number(issue, "minimum"), 50.0);
    }

    /// Why the service hands in NVAPI's range for no NVIDIA card (ADR-0121): 127,
    /// the top of the range its sensor reports in, is a plausible
    /// temperature, and the rule would take it at its word. The service's
    /// side is `a_card_that_reports_127_is_held_to_the_assumed_temperature`
    /// in `crates/hwcockpitd/src/ipc/handlers/config.rs`.
    #[test]
    fn a_plausible_number_is_believed_whatever_it_was_meant_as() {
        // 40 % at 85 °C, 55 % from 117 °C.
        let config = on(CARD, &[(30.0, 20.0), (85.0, 40.0), (117.0, 55.0)]);

        assert_eq!(
            check_heat(&config, &reporting(CARD, 127.0)),
            Vec::new(),
            "handed 127, the rule asks at 117 °C and finds 55 %"
        );

        let issues = check_heat(&config, &this_machine());
        let issue = the_one(&issues);
        assert_eq!(word(issue, "limit"), "assumed");
        assert_eq!(number(issue, "celsius"), 85.0);
        assert_eq!(number(issue, "found"), 40.0);
    }

    #[test]
    fn a_limit_that_is_no_temperature_is_not_believed() {
        // A drive that leaves its threshold unset may well report nought.
        let config = on(DRIVE, &TIMID);
        for nonsense in [0.0, -5.0, f32::NAN, 1000.0] {
            let issues = check_heat(&config, &reporting(DRIVE, nonsense));
            assert_eq!(word(the_one(&issues), "limit"), "assumed", "{nonsense}");
        }
    }

    #[test]
    fn a_board_sensor_keeps_its_fixed_temperature_whatever_is_reported() {
        let issues = check_heat(&on(BOARD, &TIMID), &reporting(BOARD, 95.0));
        let issue = the_one(&issues);
        assert_eq!(word(issue, "limit"), "assumed");
        assert_eq!(number(issue, "celsius"), 70.0);
    }

    #[test]
    fn the_processor_is_left_to_the_emergency_rule() {
        // ADR-0109: the weakness that made A3 fail - a wrong warning on the
        // processor - is kept out.
        let package = on(PACKAGE, &TIMID);
        assert_eq!(check_heat(&package, &this_machine()), Vec::new());

        // The same processor's core runs into the same throttle point.
        let core = on("cpu/0/temp/core-3", &TIMID);
        assert_eq!(check_heat(&core, &this_machine()), Vec::new());

        // It is the rule that exempts it, not the name: a check that knows
        // of no rule warns about it like about any other sensor.
        let issues = check_heat(&package, &Heat::default());
        assert_eq!(word(the_one(&issues), "what"), "board");
    }

    /// A machine whose graphics card and first drive have rules of their own
    /// (ADR-0253), watching the card's core and the drive's composite.
    fn with_device_rules() -> Heat {
        Heat {
            devices: BTreeSet::from([CARD.to_owned(), DRIVE.to_owned()]),
            ..this_machine()
        }
    }

    /// Decided on 2026-11-21: a curve on the temperature a card's or a
    /// drive's own rule watches is left to that rule, as a curve on the
    /// processor's is - with the device's own limit as well.
    #[test]
    fn a_curve_on_a_sensor_a_device_s_rule_watches_is_left_to_that_rule() {
        for sensor in [CARD, DRIVE] {
            assert_eq!(
                check_heat(&on(sensor, &TIMID), &with_device_rules()),
                Vec::new(),
                "{sensor}"
            );
            let reported = Heat {
                limits: BTreeMap::from([(sensor.to_owned(), 75.0)]),
                ..with_device_rules()
            };
            assert_eq!(
                check_heat(&on(sensor, &TIMID), &reported),
                Vec::new(),
                "{sensor}, its limit reported"
            );
        }
    }

    /// The sensors a device's rule watches and no other: another temperature
    /// of the same drive or card, a drive without a rule - one whose medium
    /// can be taken out -, and the same sensors on a machine whose devices
    /// have no rule are still asked about, each as its kind.
    #[test]
    fn a_curve_on_a_sensor_no_device_s_rule_watches_is_still_warned_about() {
        for (sensor, kind) in [
            ("storage/0/temp/sensor-1", "drive"),
            ("gpu/nvidia/0/temp/hotspot", "graphics"),
            ("storage/1/temp/composite", "drive"),
            ("gpu/intel/0/temp/core", "graphics"),
        ] {
            let issues = check_heat(&on(sensor, &TIMID), &with_device_rules());
            let issue = the_one(&issues);
            assert_eq!(issue.code.as_deref(), Some(CURVE_TOO_LOW_HOT), "{sensor}");
            assert_eq!(word(issue, "what"), kind, "{sensor}");
            assert!(
                issue
                    .message
                    .ends_with("no emergency rule watches this sensor"),
                "{}",
                issue.message
            );
        }
        // It is the rule that exempts them, not the name.
        for sensor in [CARD, DRIVE] {
            let issues = check_heat(&on(sensor, &TIMID), &this_machine());
            assert_eq!(
                the_one(&issues).code.as_deref(),
                Some(CURVE_TOO_LOW_HOT),
                "{sensor}"
            );
        }
    }

    /// The offset's warning on such a curve stays at ADR-0109's critical
    /// temperature, the device's where it reports one: a device's rule is
    /// not the processor's, whose entry a curve on the processor's
    /// temperature is asked at.
    #[test]
    fn an_offset_on_a_curve_a_device_s_rule_watches_is_asked_at_the_critical_temperature() {
        let warm = [(30.0, 30.0), (70.0, 70.0)];
        let config = followed(on(DRIVE, &warm), offset_by(-80.0));
        let reported = Heat {
            limits: BTreeMap::from([(DRIVE.to_owned(), 75.0)]),
            ..with_device_rules()
        };
        let issues = check_heat(&config, &reported);
        let issue = the_one(&issues);
        assert_eq!(
            issue.code.as_deref(),
            Some(crate::validate::OFFSET_ZERO_HOT)
        );
        assert_eq!(word(issue, "limit"), "device");
        assert!((number(issue, "celsius") - 75.0).abs() < 0.001);

        let card = followed(on(CARD, &warm), offset_by(-80.0));
        let issues = check_heat(&card, &with_device_rules());
        let issue = the_one(&issues);
        assert_eq!(word(issue, "limit"), "assumed");
        assert!((number(issue, "celsius") - 85.0).abs() < 0.001);
    }

    #[test]
    fn the_minimum_of_the_output_that_follows_the_curve_counts() {
        let lifted = followed(on(BOARD, &TIMID), shaped(45.0, None));
        assert_eq!(check_heat(&lifted, &this_machine()), Vec::new());

        let not_enough = followed(on(BOARD, &TIMID), shaped(30.0, None));
        let issues = check_heat(&not_enough, &this_machine());
        assert_eq!(number(the_one(&issues), "found"), 30.0);
    }

    #[test]
    fn a_stop_threshold_above_the_duty_stops_the_fan_where_it_may_stop() {
        // 20 % at 30 °C to 41 % at 100: 32 % at 70, under a threshold of 45.
        let curve = on(BOARD, &[(30.0, 20.0), (100.0, 41.0)]);
        let stopping = |zero_rpm_allowed: Option<bool>| {
            followed(
                curve.clone(),
                ControlConfig {
                    zero_rpm_allowed,
                    ..shaped(0.0, Some(45.0))
                },
            )
        };
        let issues = check_heat(&stopping(None), &this_machine());
        assert_eq!(number(the_one(&issues), "found"), 0.0, "the fan stands");

        // Forbidden to stand still, it runs at its threshold rather than
        // stall under it (ADR-0198) - 45 %, which is enough.
        let issues = check_heat(&stopping(Some(false)), &this_machine());
        assert!(issues.is_empty(), "{issues:?}");
    }

    /// ADR-0198: forbidden to stand still and with neither a threshold nor a
    /// minimum, a fan runs at [`super::super::RUNNING_FLOOR`] at least.
    #[test]
    fn a_fan_forbidden_to_stand_still_runs_at_the_running_floor() {
        let curve = on(BOARD, &[(30.0, 0.0), (100.0, 25.0)]);
        let config = followed(
            curve,
            ControlConfig {
                zero_rpm_allowed: Some(false),
                ..shaped(0.0, None)
            },
        );
        let issues = check_heat(&config, &this_machine());
        assert_eq!(
            number(the_one(&issues), "found"),
            f64::from(super::super::RUNNING_FLOOR)
        );
    }

    #[test]
    fn the_weakest_of_several_outputs_is_the_one_said() {
        let mut config = followed(on(BOARD, &TIMID), shaped(50.0, None));
        config.profiles[0].assignments.insert(
            "lpc/nct6798d/control/3".to_owned(),
            Mode::Curve {
                curve: "quiet".to_owned(),
            },
        );
        let issues = check_heat(&config, &this_machine());
        assert_eq!(number(the_one(&issues), "found"), 20.0);
    }

    #[test]
    fn a_trigger_is_read_on_the_way_up() {
        let mut config = Config::default();
        config.curves.push(CurveDef::Trigger {
            id: "t".to_owned(),
            name: "T".to_owned(),
            profile: "standard".to_owned(),
            sensor: DRIVE.to_owned(),
            idle_celsius: 45.0,
            load_celsius: 75.0,
            idle_percent: 25.0,
            load_percent: 90.0,
            hold_s: 0.0,
            output: Output::Percent,
        });
        // At 70 °C it has not reached its load temperature yet.
        let issues = check_heat(&config, &this_machine());
        let issue = the_one(&issues);
        assert_eq!(issue.path, "curves[0].idle_percent");
        assert_eq!(number(issue, "found"), 25.0);

        // A drive that only warns at 75 meets the load duty there.
        assert_eq!(check_heat(&config, &reporting(DRIVE, 75.0)), Vec::new());
    }

    #[test]
    fn an_auto_curve_is_read_by_where_its_target_lies() {
        let auto = |target_celsius: f32| {
            let mut config = Config::default();
            config.curves.push(CurveDef::Auto {
                id: "a".to_owned(),
                name: "A".to_owned(),
                profile: "standard".to_owned(),
                sensor: BOARD.to_owned(),
                target_celsius,
                deadband: 2.0,
                step_per_s: 1.0,
                min_percent: 20.0,
                max_percent: 90.0,
                output: Output::Percent,
            });
            config
        };
        // Above its target at 70 °C, it works up to its loudest.
        assert_eq!(check_heat(&auto(60.0), &this_machine()), Vec::new());
        // A target of 75 °C keeps the sensor above the critical temperature,
        // and at 70 the loop works down towards its quietest.
        let issues = check_heat(&auto(75.0), &this_machine());
        let issue = the_one(&issues);
        assert_eq!(issue.path, "curves[0].min_percent");
        assert_eq!(number(issue, "found"), 20.0);
    }

    #[test]
    fn a_curve_in_rpm_is_read_through_the_calibration_of_its_fan() {
        let mut config = on(BOARD, &[(30.0, 400.0), (100.0, 600.0)]);
        if let Some(CurveDef::Graph { output, .. }) = config.curves.first_mut() {
            *output = Output::Rpm;
        }
        // Nobody follows it: a speed is no duty, and nothing is said.
        assert_eq!(check_heat(&config, &this_machine()), Vec::new());

        let measured = Calibration {
            start: 30.0,
            stop: 20.0,
            rpm_min: 400,
            rpm_max: 2000,
            table: vec![(20.0, 400), (60.0, 1200), (100.0, 2000)],
        };
        let config = followed(
            config,
            ControlConfig {
                calibration: Some(measured),
                ..ControlConfig::default()
            },
        );
        // About 514 rpm at 70 °C is about 26 % on this fan.
        let issues = check_heat(&config, &this_machine());
        let found = number(the_one(&issues), "found");
        assert!((25.0..27.0).contains(&found), "{found}");
    }

    #[test]
    fn curves_without_a_sensor_of_their_own_are_not_checked() {
        let mut config = Config::default();
        config.curves.push(CurveDef::Flat {
            id: "f".to_owned(),
            name: "F".to_owned(),
            profile: "standard".to_owned(),
            percent: 10.0,
            output: Output::Percent,
        });
        assert_eq!(check_heat(&config, &this_machine()), Vec::new());

        // Nor a curve over something that is not a temperature.
        let load = on("gpu/intel/0/load/3d", &TIMID);
        assert_eq!(check_heat(&load, &this_machine()), Vec::new());
    }

    #[test]
    fn the_rule_is_not_part_of_the_check_a_file_is_loaded_with() {
        // ADR-0039: a file that was valid yesterday has to load today. The
        // rule needs the machine, and the start reads the file before any
        // device is open - so loading never even asks it.
        let config = on(CARD, &TIMID);
        assert_eq!(check(&config), Vec::new());
        let written = crate::to_json(&config).expect("written");
        let read = crate::from_json(&written).expect("and read again");
        assert_eq!(read, config);
        assert_eq!(check_heat(&read, &this_machine()).len(), 1);
    }

    /// An entry with nothing but an offset.
    fn offset_by(offset: f32) -> ControlConfig {
        ControlConfig {
            params: ControlParams {
                offset,
                ..ControlParams::default()
            },
            ..ControlConfig::default()
        }
    }

    /// The test ADR-0253 asked for: an offset that takes a curve on the
    /// processor's temperature to 0 % at the entry of the processor's
    /// emergency rule is a warning, said at the output's offset, with what
    /// the curve asked there and the entry - although the curve itself is
    /// left out of ADR-0109's check as the rule's. Sixty at 95 °C less sixty
    /// is nought; less fifty is ten.
    #[test]
    fn an_offset_that_takes_a_processor_curve_to_nought_at_the_rule_s_entry_is_warned_about() {
        let steep = [(40.0, 20.0), (80.0, 60.0)];
        let config = followed(on(PACKAGE, &steep), offset_by(-60.0));
        let issues = check_heat(&config, &this_machine());
        let issue = the_one(&issues);
        assert_eq!(
            issue.code.as_deref(),
            Some(crate::validate::OFFSET_ZERO_HOT)
        );
        assert_eq!(issue.level, Level::Warn);
        assert_eq!(issue.path, format!("controls[{FAN}].params.offset"));
        assert!(
            (number(issue, "celsius") - 95.0).abs() < 0.001,
            "the rule's entry"
        );
        assert!((number(issue, "asked") - 60.0).abs() < 0.001);
        assert!((number(issue, "offset") + 60.0).abs() < 0.001);
        assert_eq!(word(issue, "limit"), "rule");
        assert_eq!(word(issue, "curve"), "Leise", "by its name");
        assert!(!refused(&issues));

        // Ten points left: no warning.
        let kept = followed(on(PACKAGE, &steep), offset_by(-50.0));
        assert_eq!(check_heat(&kept, &this_machine()), Vec::new());

        // An entry the file sets is the one it is asked at: 70 °C, where
        // the curve asks fifty and the offset of sixty takes it to nought.
        let mut set = followed(on(PACKAGE, &steep), offset_by(-55.0));
        set.safety.emergency = Some(crate::EmergencyThresholds {
            enter_celsius: 70.0,
            exit_below_kelvin: 10.0,
            hold_s: 10.0,
        });
        let issues = check_heat(&set, &this_machine());
        assert!((number(the_one(&issues), "celsius") - 70.0).abs() < 0.001);

        // A machine without a rule says no entry, and the curve is not asked.
        let unarmed = Heat {
            entry: None,
            ..this_machine()
        };
        assert_eq!(check_heat(&config, &unarmed), Vec::new());
    }

    /// The same for a curve outside the processor's rule, at ADR-0109's
    /// critical temperature - and only where the offset is what takes it
    /// there: a fan that may not stand still is lifted to its floor, and a
    /// curve that asks for nought by itself is ADR-0039's standstill.
    #[test]
    fn an_offset_that_takes_a_drive_curve_to_nought_in_the_heat_is_warned_about() {
        let warm = [(30.0, 30.0), (70.0, 70.0)];
        let config = followed(on(DRIVE, &warm), offset_by(-80.0));
        let issues = check_heat(&config, &reporting(DRIVE, 75.0));
        let offset = issues
            .iter()
            .find(|issue| issue.code.as_deref() == Some(crate::validate::OFFSET_ZERO_HOT))
            .expect("the offset's warning");
        assert!((number(offset, "celsius") - 75.0).abs() < 0.001);
        assert!((number(offset, "asked") - 70.0).abs() < 0.001);
        assert_eq!(word(offset, "limit"), "device");
        // ADR-0109's minimum is said beside it, of the curve.
        assert!(
            issues
                .iter()
                .any(|issue| issue.code.as_deref() == Some(CURVE_TOO_LOW_HOT))
        );

        // A processor's fan may not stand still unless somebody allowed it:
        // the offset takes it to its floor, not to nought.
        let mut cpu = offset_by(-80.0);
        cpu.role = Some(crate::FanRole::Cpu);
        let lifted = followed(on(DRIVE, &warm), cpu);
        assert!(
            !check_heat(&lifted, &this_machine())
                .iter()
                .any(|issue| issue.code.as_deref() == Some(crate::validate::OFFSET_ZERO_HOT))
        );

        // A curve at nought by itself: not the offset's doing.
        let still = followed(on(DRIVE, &[(30.0, 0.0), (90.0, 0.0)]), offset_by(-20.0));
        assert!(
            !check_heat(&still, &this_machine())
                .iter()
                .any(|issue| issue.code.as_deref() == Some(crate::validate::OFFSET_ZERO_HOT))
        );
    }

    /// A curve "Fest" at `value`, in percent or rpm, under the name the
    /// other helpers follow, `quiet`.
    fn fixed(value: f32, output: Output) -> Config {
        let mut config = Config::default();
        config.curves.push(CurveDef::Flat {
            id: "quiet".to_owned(),
            name: "Fest".to_owned(),
            profile: "standard".to_owned(),
            percent: value,
            output,
        });
        config
    }

    /// The findings of [`check`] with the code of an offset on a curve
    /// "Fest".
    fn on_flat(config: &Config) -> Vec<Issue> {
        check(config)
            .into_iter()
            .filter(|issue| issue.code.as_deref() == Some(crate::validate::OFFSET_ZERO_FLAT))
            .collect()
    }

    /// Decided on 2026-11-21: a curve "Fest" at 20 % with an offset of -20
    /// holds the fan still at every temperature, and is a warning, said at
    /// the output's offset with the curve and the offset - by the check a
    /// file is stored with, which needs no machine. Ten points left is no
    /// warning; thirty below nought is one.
    #[test]
    fn an_offset_that_takes_a_fixed_curve_to_nought_is_warned_about() {
        let config = followed(fixed(20.0, Output::Percent), offset_by(-20.0));
        let issues = check(&config);
        let issue = the_one(&issues);
        assert_eq!(
            issue.code.as_deref(),
            Some(crate::validate::OFFSET_ZERO_FLAT)
        );
        assert_eq!(issue.level, Level::Warn);
        assert_eq!(issue.path, format!("controls[{FAN}].params.offset"));
        assert_eq!(word(issue, "curve"), "Fest", "by its name");
        assert!((number(issue, "offset") + 20.0).abs() < 0.001);
        assert!(!refused(&issues));
        assert_eq!(check_heat(&config, &this_machine()), Vec::new());

        let kept = followed(fixed(20.0, Output::Percent), offset_by(-10.0));
        assert_eq!(on_flat(&kept), Vec::new());
        let below = followed(fixed(20.0, Output::Percent), offset_by(-30.0));
        assert_eq!(on_flat(&below).len(), 1);
        // Followed by nothing: no output to stand still.
        assert_eq!(on_flat(&fixed(20.0, Output::Percent)), Vec::new());
    }

    /// In rpm the offset is added to the duty the output's calibration
    /// gives for the speed, as the regulator adds it: 800 rpm is 40 % on
    /// this fan, and -40 takes it to nought, -30 to ten. Without a
    /// calibration there is no duty to say anything of - the file is
    /// refused for that by itself (`RpmNeedsCalibration`).
    #[test]
    fn an_offset_on_a_fixed_curve_in_rpm_is_reckoned_through_the_calibration() {
        let measured = Calibration {
            start: 30.0,
            stop: 20.0,
            rpm_min: 400,
            rpm_max: 2000,
            table: vec![(20.0, 400), (60.0, 1200), (100.0, 2000)],
        };
        let calibrated = |offset: f32| ControlConfig {
            calibration: Some(measured.clone()),
            ..offset_by(offset)
        };
        let still = followed(fixed(800.0, Output::Rpm), calibrated(-40.0));
        assert_eq!(on_flat(&still).len(), 1, "{:?}", check(&still));
        let turning = followed(fixed(800.0, Output::Rpm), calibrated(-30.0));
        assert_eq!(on_flat(&turning), Vec::new());
        let unmeasured = followed(fixed(800.0, Output::Rpm), offset_by(-100.0));
        assert_eq!(on_flat(&unmeasured), Vec::new());
    }

    /// Only where the offset is what holds the fan still: a pump is held to
    /// its floor and the processor's fan kept turning whatever the offset; a
    /// stop threshold that stops the fan without the offset is not the
    /// offset's doing; and a curve "Fest" at nought is its own warning.
    #[test]
    fn an_offset_on_a_fixed_curve_is_said_only_where_it_holds_the_fan_still() {
        let mut pump = offset_by(-70.0);
        pump.role = Some(crate::FanRole::Pump);
        let pumped = followed(fixed(70.0, Output::Percent), pump);
        assert_eq!(on_flat(&pumped), Vec::new(), "{:?}", check(&pumped));

        let mut cpu = offset_by(-20.0);
        cpu.role = Some(crate::FanRole::Cpu);
        assert_eq!(
            on_flat(&followed(fixed(20.0, Output::Percent), cpu)),
            Vec::new()
        );

        let stopped = ControlConfig {
            params: ControlParams {
                offset: -15.0,
                stop: Some(25.0),
                ..ControlParams::default()
            },
            ..ControlConfig::default()
        };
        assert_eq!(
            on_flat(&followed(fixed(20.0, Output::Percent), stopped)),
            Vec::new()
        );

        let nought = followed(fixed(0.0, Output::Percent), offset_by(-20.0));
        let issues = check(&nought);
        assert_eq!(on_flat(&nought), Vec::new());
        assert!(
            issues
                .iter()
                .any(|issue| issue.code.as_deref() == Some(crate::validate::CURVE_FLAT_ZERO)),
            "{issues:?}"
        );
    }

    /// Decided on 2026-11-21: the two warnings of an offset name the curve
    /// by its name, as the curve editor shows it - in the parameter `curve`
    /// and in the service's own sentence -, and by its identifier only
    /// where it has no name; where they are, is the output's offset as
    /// before.
    #[test]
    fn the_offset_s_warnings_name_the_curve_by_its_name() {
        let renamed = |mut config: Config, name: &str| {
            match config.curves.first_mut() {
                Some(CurveDef::Flat { name: named, .. } | CurveDef::Graph { name: named, .. }) => {
                    *named = name.to_owned();
                }
                _ => panic!("a curve to rename"),
            }
            config
        };
        let flat = |name: &str| {
            on_flat(&renamed(
                followed(fixed(20.0, Output::Percent), offset_by(-20.0)),
                name,
            ))
        };
        let hot = |name: &str| {
            check_heat(
                &renamed(
                    followed(on(PACKAGE, &[(40.0, 20.0), (80.0, 60.0)]), offset_by(-60.0)),
                    name,
                ),
                &this_machine(),
            )
        };
        for issues in [flat("Leise 20 %"), hot("Leise 20 %")] {
            let issue = the_one(&issues);
            assert_eq!(word(issue, "curve"), "Leise 20 %");
            assert!(
                issue.message.contains("\"Leise 20 %\""),
                "{}",
                issue.message
            );
            assert!(!issue.message.contains("quiet"), "{}", issue.message);
            assert_eq!(issue.path, format!("controls[{FAN}].params.offset"));
        }
        for issues in [flat(""), flat("  "), hot("")] {
            let issue = the_one(&issues);
            assert_eq!(word(issue, "curve"), "quiet", "no name: its identifier");
        }
    }

    /// A duty of `percent` set by hand for the fan in the profile, with
    /// `entry` for the fan.
    fn by_hand(percent: f32, entry: ControlConfig) -> Config {
        let mut config = Config::default();
        config.profiles[0]
            .assignments
            .insert(FAN.to_owned(), Mode::Manual { percent });
        config.controls.insert(FAN.to_owned(), entry);
        config
    }

    /// The findings of [`check`] with the code of an offset on a duty set
    /// by hand.
    fn on_manual(config: &Config) -> Vec<Issue> {
        check(config)
            .into_iter()
            .filter(|issue| issue.code.as_deref() == Some(crate::validate::OFFSET_ZERO_MANUAL))
            .collect()
    }

    /// Decided on 2026-11-21: a duty of 20 % set by hand with an offset of
    /// -20 holds the fan still at every temperature - the engine adds the
    /// offset to a duty by hand as to a curve "Fest" -, and is a warning,
    /// said at the output's offset with the offset and the duty, by the
    /// check a file is stored with. Ten points left is no warning; thirty
    /// below nought is one. The same duty in a second profile is said once,
    /// another duty there once more.
    #[test]
    fn an_offset_that_takes_a_duty_set_by_hand_to_nought_is_warned_about() {
        let config = by_hand(20.0, offset_by(-20.0));
        let issues = check(&config);
        let issue = the_one(&issues);
        assert_eq!(
            issue.code.as_deref(),
            Some(crate::validate::OFFSET_ZERO_MANUAL)
        );
        assert_eq!(issue.level, Level::Warn);
        assert_eq!(issue.path, format!("controls[{FAN}].params.offset"));
        assert!((number(issue, "offset") + 20.0).abs() < 0.001);
        assert!((number(issue, "percent") - 20.0).abs() < 0.001);
        assert!(!refused(&issues));
        assert_eq!(check_heat(&config, &this_machine()), Vec::new());

        assert_eq!(on_manual(&by_hand(20.0, offset_by(-10.0))), Vec::new());
        assert_eq!(on_manual(&by_hand(20.0, offset_by(-30.0))).len(), 1);

        let mut twice = by_hand(20.0, offset_by(-30.0));
        let mut loud = twice.profiles[0].clone();
        loud.id = "loud".to_owned();
        loud.name = "Laut".to_owned();
        twice.profiles.push(loud);
        assert_eq!(on_manual(&twice).len(), 1, "the same duty, said once");
        twice.profiles[1]
            .assignments
            .insert(FAN.to_owned(), Mode::Manual { percent: 25.0 });
        assert_eq!(on_manual(&twice).len(), 2, "another duty, said again");
    }

    /// Only where the offset is what holds the fan still: a pump is held to
    /// its floor and the processor's fan kept turning whatever the offset; a
    /// stop threshold that stops the fan without the offset is not the
    /// offset's doing; and a duty of nought by hand is its own warning.
    #[test]
    fn an_offset_on_a_duty_set_by_hand_is_said_only_where_it_holds_the_fan_still() {
        let mut pump = offset_by(-70.0);
        pump.role = Some(crate::FanRole::Pump);
        let pumped = by_hand(70.0, pump);
        assert_eq!(on_manual(&pumped), Vec::new(), "{:?}", check(&pumped));

        let mut cpu = offset_by(-20.0);
        cpu.role = Some(crate::FanRole::Cpu);
        assert_eq!(on_manual(&by_hand(20.0, cpu)), Vec::new());

        let stopped = ControlConfig {
            params: ControlParams {
                offset: -15.0,
                stop: Some(25.0),
                ..ControlParams::default()
            },
            ..ControlConfig::default()
        };
        assert_eq!(on_manual(&by_hand(20.0, stopped)), Vec::new());

        let nought = by_hand(0.0, offset_by(-20.0));
        let issues = check(&nought);
        assert_eq!(on_manual(&nought), Vec::new());
        assert!(
            issues
                .iter()
                .any(|issue| issue.code.as_deref() == Some(crate::validate::MANUAL_ZERO)),
            "{issues:?}"
        );
    }
}
