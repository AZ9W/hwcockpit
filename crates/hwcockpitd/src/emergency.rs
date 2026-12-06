// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the emergency rule gets its source and its thresholds (ADR-0020).
//!
//! The rule itself is the engine's (`regulation.rs`): every fan to full once
//! a source reaches its threshold, until every source is below the lower one.
//! What this file decides is which sensor that is and where the thresholds
//! lie - the decisions of ADR-0020, in one place:
//!
//! - **Intel:** at the point where the processor starts to throttle -
//!   `TjMax` less the TCC offset, which the processor reports - and out again
//!   ten degrees below it.
//! - **AMD:** Zen reports no limit, so 95 degrees Tctl, the most common
//!   one, and out at 85. On a model whose limit is lower the rule does not
//!   fire by itself; its entry may be set lower.
//! - **Hold (as ADR-0076 and ADR-0258 set it):** ten seconds at the
//!   threshold before it takes hold. ADR-0020 said three readings in a row,
//!   ADR-0060 made that seconds, and ADR-0076 made it ten - see `HOLD_S`.
//!   Ten seconds of readings, since ADR-0258: a pass in which the source
//!   gives none pauses them rather than starting them again, a reading below
//!   the threshold still starts them again, and so does a silence as long as
//!   the grace of a lost source (`SOURCE_LOST_GRACE_S`), when the outputs go
//!   to their firmware. The engine counts them (`check_emergency` in
//!   `crates/hwcockpit-engine/src/regulation.rs`; tests
//!   `a_hot_source_silent_every_third_pass_takes_hold_after_ten_seconds_of_readings`
//!   and `a_silence_as_long_as_the_grace_of_a_lost_source_starts_the_hold_again`
//!   there).
//! - **No source:** no rule, and then nothing is taken over at all -
//!   that part is the loop's (`main.rs`) and the protocol's (`ipc.rs`).
//!
//! And, since ADR-0142, two things more:
//!
//! - **Nearer the limit where the firmware throttles early.** By
//!   itself the rule enters five kelvin under the limit the processor
//!   reports and never under its throttling point - the higher of the two.
//!   On a machine without an offset the two are one value and nothing
//!   changes; on one whose firmware sets the throttling point eighteen
//!   kelvin under the limit, the rule no longer takes hold whenever the chip
//!   runs as it was told to.
//! - **The owner's to set.** Entry, exit and hold may be set in the
//!   section `safety` of the configuration, within bounds: [`in_force`] is
//!   the one place that decides which thresholds the rule runs with, and
//!   [`entry_issue`] the one that holds an entry to this machine's limit.
//!
//! And, since ADR-0172, one more:
//!
//! - **AMD's figure where it states one.** On a part the table of
//!   `hwcockpit_hw`'s `cpu/amd/limits.rs` names, the rule enters at the limit
//!   AMD states for it, in Tctl, and out ten degrees under it; the highest
//!   entry that may be set is that limit. A part the table does not name
//!   stays at the assumed 95 degrees, as before.
//!
//! # The graphics card and the drives (ADR-0253)
//!
//! Beside the processor's rule, each graphics card and each drive has one of
//! its own ([`for_devices`]; `DeviceRule` in
//! `crates/hwcockpit-engine/src/regulation.rs`), at the limit the device
//! reports where it reports one:
//!
//! - **A graphics card** at `TemperatureWarning`, where its driver says it
//!   throttles; where it states only `TemperatureMax`, that less ten kelvin,
//!   as ADR-0109 takes it; where it states neither, 85 degrees, ADR-0109's
//!   figure. The graphics in a processor get none: the processor's rule
//!   stands for them.
//! - **A drive** at the `WarningTemperature` it reports; where it reports
//!   none, 55 degrees for a hard disk and ADR-0109's 70 for a drive that
//!   does not spin. An NVMe drive does not spin, nor one Windows says has
//!   no seek penalty; one about which Windows says nothing is taken for a
//!   hard disk, the lower figure - as ADR-0166 takes it for the question
//!   whether it sleeps (`Drive::hard_disk` in `hwcockpit_hw`).
//!
//! Out ten kelvin under the entry (`BAND`) and in after ten seconds over it
//! (`HOLD_S`), each device by itself. None is the owner's to set:
//! the section `safety` sets the processor's. A device without a reading
//! neither takes hold nor keeps its rule holding, and takes nothing over or
//! back for its silence - which is the engine's.

use hwcockpit_config::{EmergencyThresholds, Issue, IssueCode, Safety};
use hwcockpit_engine::model::SensorId;
use hwcockpit_engine::regulation::{DeviceRule, Emergency, SOURCE_LOST_GRACE_S};
use hwcockpit_hw::cpu::Limit;
use hwcockpit_ipc::{
    DeviceRuleInfo, DriveInfo, EmergencyBounds, EmergencyByItself, EmergencyInfo, GraphicsInfo,
};

use crate::throttle::{Followed, Point};

/// How long the threshold has to be held before the rule takes hold, in
/// seconds.
///
/// Seconds and not passes: a pass is not a unit, and the same three of them
/// were three seconds on one machine and one and a half on another (ADR-0060).
///
/// Ten and not three (ADR-0076). Three was meant to let a boost spike pass,
/// and on a desktop it does. On a notebook it does not: measured on 2026-10-03
/// on a Core Ultra 7 155H - throttle point 92 degrees, so out again at 82 - the
/// rule took hold **22 times in 47 minutes**, for two to twenty-six seconds
/// each, and twice within twelve seconds of letting go. That package crosses
/// those ten kelvin in seconds, and three seconds above the throttle point is
/// not an exception there but the ordinary state under load.
///
/// What the longer hold costs is ten seconds between the throttle point and the
/// takeover instead of three. The processor throttles itself in that time -
/// that is what the throttle point is for - so it costs performance, not
/// safety, and this rule was never the first line of defence
/// (`security-model.md`, 2.3).
pub(crate) const HOLD_S: f32 = 10.0;

/// How far below its entry the rule lets go, by itself.
const BAND: f32 = 10.0;

/// How far under the limit the processor reports the rule enters by itself,
/// where the firmware has it throttle earlier than that (ADR-0142).
const UNDER_THE_LIMIT: f32 = 5.0;

/// Where the rule takes hold on AMD Zen, whose limit no register reports,
/// on a part AMD states no figure for that HardwareCockpit knows (ADR-0172).
///
/// Also the highest entry that may be set there. ADR-0142 left that bound
/// where ADR-0020 had assumed it, until what AMD states for its parts stands
/// in a record: an entry above what a chip reaches before it protects itself
/// is a rule switched off, and no register here says where that is. The
/// record is now `cpu/amd/limits.rs` in `hwcockpit_hw`, and a part it names
/// takes its figure instead ([`Basis::Stated`]).
const ZEN_ENTER: f32 = 95.0;

/// The simulator's temperature, in the tests that need a rule to exist.
#[cfg(test)]
const SIMULATOR_SOURCE: &str = "mock/board/temp/1";

/// A limit the simulator's wandering temperature never reaches.
#[cfg(test)]
const SIMULATOR_LIMIT: f32 = 100.0;

/// Where a rule's thresholds come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Basis {
    /// Where the processor says it starts to throttle (Intel).
    Throttle,
    /// Five kelvin under the limit it reports, its firmware having it
    /// throttle earlier than that (Intel, ADR-0142).
    NearLimit,
    /// No register tells, but AMD states a figure for the part: that, in
    /// Tctl (AMD Zen, ADR-0172).
    Stated,
    /// No register tells and no figure is known: 95 degrees Tctl (AMD Zen).
    Assumed,
    /// Somebody set them (ADR-0142).
    Set,
    /// The stand-in of the tests.
    #[cfg(test)]
    Simulator,
}

impl Basis {
    /// The word of the protocol (`EmergencyInfo::basis`).
    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::Throttle => "throttle",
            Self::NearLimit => "near_limit",
            Self::Stated => "stated",
            Self::Assumed => "assumed",
            Self::Set => "set",
            #[cfg(test)]
            Self::Simulator => "simulator",
        }
    }
}

/// The rule as this machine gives it, before anybody has set anything
/// (ADR-0142).
///
/// Worked out when the service has opened the processor, and again whenever
/// the processor's throttling point moves (ADR-0151, [`Given::now`]). What
/// the rule runs with is this or what the section `safety` says, and that is
/// [`in_force`]'s to decide.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Given {
    /// The rule by itself: its source and its thresholds.
    pub(crate) rule: Emergency,
    /// The highest entry that may be set: the limit the processor reports,
    /// where it reports one, or the one AMD states for the part. A reading reaches it and goes no further, so a
    /// rule at the limit can still enter; one above it could not, and would
    /// be the rule switched off.
    pub(crate) ceiling: f32,
    /// Where the thresholds of `rule` come from.
    pub(crate) basis: Basis,
    /// The processor's throttling point as it stands now, and how often it
    /// had changed when this was reckoned (ADR-0151). `None` where nothing
    /// moves: AMD, which reports no point, and the tests' rules.
    pub(crate) follows: Option<(Followed, u64)>,
    /// How long the rule may be without a source before every output goes back
    /// to its firmware, and how long one has to deliver before they are taken
    /// over again, in seconds (ADR-0223): `SOURCE_LOST_GRACE_S` for every rule
    /// the service arms, shorter in the tests of the loop, which runs in real
    /// time.
    pub(crate) lost_grace_s: f32,
}

impl Given {
    /// Follows the throttling point that `followed` holds: this rule was
    /// reckoned from what it holds now.
    #[must_use]
    pub(crate) fn following(mut self, followed: Followed) -> Self {
        let (count, _) = followed.now();
        self.follows = Some((followed, count));
        self
    }

    /// The rule by itself as the processor stands now (ADR-0151): this one,
    /// where the throttling point has not moved since it was reckoned, and
    /// otherwise reckoned again from the point of now, by the rule of
    /// ADR-0142 - its thresholds, its ceiling and its basis.
    #[must_use]
    pub(crate) fn now(&self) -> Self {
        let Some((followed, at)) = &self.follows else {
            return self.clone();
        };
        let (count, point) = followed.now();
        let Some(source) = self.rule.sources.first() else {
            return self.clone();
        };
        if count == *at {
            return self.clone();
        }
        for_processor(
            source.clone(),
            Limit::Throttle(point.throttle),
            Some(point.tj_max),
        )
        .following(followed.clone())
    }

    /// How often the throttling point had changed when this was reckoned:
    /// two that differ in this are two different points.
    pub(crate) fn count(&self) -> u64 {
        self.follows.as_ref().map_or(0, |(_, at)| *at)
    }

    /// The throttling point of now, where this rule follows one.
    pub(crate) fn point(&self) -> Option<Point> {
        self.follows.as_ref().map(|(followed, _)| followed.now().1)
    }

    /// How often the throttling point has changed by now - not when this was
    /// reckoned ([`Given::count`]). Cheap: one look at the shared value, for
    /// whoever asks often whether there is news.
    pub(crate) fn changes(&self) -> u64 {
        self.follows
            .as_ref()
            .map_or(0, |(followed, _)| followed.now().0)
    }
}

/// The rule for a processor whose temperature is `source`.
///
/// `limit` is where it throttles, where it says; `tj_max` the limit itself.
/// A processor that reports the one reports the other - the throttling point
/// is reckoned from it - and where it should not, the throttling point is
/// taken for both, which is what the rule was before ADR-0142.
///
/// A limit AMD states for the part is taken as it is: in at it, out ten
/// under it, and no entry above it (ADR-0172). It is already in Tctl, the
/// reading the rule watches; `tj_max` plays no part, AMD reporting none.
pub(crate) fn for_processor(source: SensorId, limit: Limit, tj_max: Option<f32>) -> Given {
    let (enter, ceiling, basis) = match limit {
        Limit::Throttle(throttle) => {
            let limit = tj_max.unwrap_or(throttle).max(throttle);
            let near = limit - UNDER_THE_LIMIT;
            if near > throttle {
                (near, limit, Basis::NearLimit)
            } else {
                (throttle, limit, Basis::Throttle)
            }
        }
        Limit::Stated(stated) => (stated, stated, Basis::Stated),
        Limit::Unreported => (ZEN_ENTER, ZEN_ENTER, Basis::Assumed),
    };
    Given {
        rule: Emergency {
            sources: vec![source],
            enter_celsius: enter,
            exit_celsius: enter - BAND,
            hold_s: HOLD_S,
        },
        ceiling,
        basis,
        follows: None,
        lost_grace_s: SOURCE_LOST_GRACE_S,
    }
}

/// A rule on the simulator's temperature, for tests that need one to exist.
///
/// **Not a rule the service ever arms.** It used to be: on a machine with no
/// supported chip the simulator stood in for the hardware and this stood in for
/// the processor, with a limit its wandering temperature never reached. A rule
/// that cannot fire looks like protection and is none, and ADR-0044 took it
/// out. Without a readable source nothing is taken over, which is what ADR-0020
/// said all along.
///
/// Its hold is nought, and that is scaffolding rather than a claim: the real
/// rule waits ten seconds so that nothing but lasting heat fires it (`HOLD_S`),
/// and a test loop that runs a handful of passes in a millisecond would never
/// reach that. What these tests exercise is the path the rule takes, not how
/// long it waits - and how long it waits is tested in the engine, where the
/// clock is an argument.
#[cfg(test)]
pub(crate) fn for_simulator() -> Given {
    Given {
        rule: Emergency {
            sources: vec![SensorId::new(SIMULATOR_SOURCE).expect("a valid identifier")],
            enter_celsius: SIMULATOR_LIMIT,
            exit_celsius: SIMULATOR_LIMIT - BAND,
            hold_s: 0.0,
        },
        ceiling: SIMULATOR_LIMIT,
        basis: Basis::Simulator,
        follows: None,
        lost_grace_s: SOURCE_LOST_GRACE_S,
    }
}

/// What is wrong with an entry somebody set, on this machine - or nothing.
///
/// The one bound a file cannot be held to (`hwcockpit_config::check` leaves
/// it alone): from the floor every machine has up to the limit this
/// processor reports. Refused and not clamped (ADR-0142, C): a file that
/// says 120 and a rule that runs at 110 would be two truths.
pub(crate) fn entry_issue(given: &Given, set: &EmergencyThresholds) -> Option<Issue> {
    let floor = hwcockpit_config::EMERGENCY_ENTER_MIN;
    if (floor..=given.ceiling).contains(&set.enter_celsius) {
        return None;
    }
    Some(
        Issue::deny(
            "safety.emergency.enter_celsius",
            IssueCode::OutOfRange,
            format!(
                "must be between {floor} and {}, the limit of this processor - found {}",
                given.ceiling, set.enter_celsius
            ),
        )
        .with("min", floor)
        .with("max", given.ceiling)
        .with("found", set.enter_celsius)
        .with("unit", "celsius"),
    )
}

/// The rule as it runs: what somebody set, or what the machine gives.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct InForce {
    /// The rule the regulator is armed with.
    pub(crate) rule: Emergency,
    /// Where its thresholds come from.
    pub(crate) basis: Basis,
    /// Whether something was set and could not be followed on this machine,
    /// so that the rule runs by itself after all.
    ///
    /// The way a section reaches the service unchecked is a file written by
    /// hand and read at a start: stored through the service, it was held to
    /// this machine first (`machine_issues`). Followed by nobody rather
    /// than clamped - and never by a rule that is off: the machine's own
    /// thresholds are always there to fall back on.
    pub(crate) refused: bool,
    /// The grace time of the hand-back for want of a source (ADR-0223), as
    /// [`Given::lost_grace_s`]: not something the section `safety` sets.
    pub(crate) lost_grace_s: f32,
}

/// Decides which thresholds the rule runs with (ADR-0142).
pub(crate) fn in_force(given: &Given, safety: &Safety) -> InForce {
    let by_itself = |refused| InForce {
        rule: given.rule.clone(),
        basis: given.basis,
        refused,
        lost_grace_s: given.lost_grace_s,
    };
    let Some(set) = safety.emergency else {
        return by_itself(false);
    };
    if entry_issue(given, &set).is_some() {
        return by_itself(true);
    }
    InForce {
        rule: Emergency {
            sources: given.rule.sources.clone(),
            enter_celsius: set.enter_celsius,
            exit_celsius: set.enter_celsius - set.exit_below_kelvin,
            hold_s: set.hold_s,
        },
        basis: Basis::Set,
        refused: false,
        lost_grace_s: given.lost_grace_s,
    }
}

/// The rule as `system.info` describes it: what is in force, what the
/// machine gives, and within which bounds it may be set.
pub(crate) fn describe(given: &Given, safety: &Safety) -> EmergencyInfo {
    let running = in_force(given, safety);
    EmergencyInfo {
        sources: running
            .rule
            .sources
            .iter()
            .map(|source| source.as_str().to_owned())
            .collect(),
        enter_celsius: running.rule.enter_celsius,
        exit_celsius: running.rule.exit_celsius,
        hold_s: running.rule.hold_s,
        basis: running.basis.code().to_owned(),
        by_itself: Some(EmergencyByItself {
            enter_celsius: given.rule.enter_celsius,
            exit_celsius: given.rule.exit_celsius,
            hold_s: given.rule.hold_s,
            basis: given.basis.code().to_owned(),
        }),
        bounds: Some(EmergencyBounds {
            enter_min_celsius: hwcockpit_config::EMERGENCY_ENTER_MIN,
            enter_max_celsius: given.ceiling,
            exit_below_min_kelvin: hwcockpit_config::EMERGENCY_EXIT_BELOW_MIN,
            exit_below_max_kelvin: hwcockpit_config::EMERGENCY_EXIT_BELOW_MAX,
            hold_max_s: hwcockpit_config::EMERGENCY_HOLD_MAX,
        }),
    }
}

/// Where a graphics card's rule enters that states no limit at all (ADR-0253):
/// ADR-0109's critical temperature for a graphics core.
const GRAPHICS_ASSUMED: f32 = 85.0;

/// How far under the highest temperature a card's driver states its rule
/// enters, where the driver states no throttling point (ADR-0253; ADR-0109's
/// margin).
const UNDER_THE_HIGHEST: f32 = 10.0;

/// Where a hard disk's rule enters that reports no warning temperature
/// (ADR-0253).
const HARD_DISK_ASSUMED: f32 = 55.0;

/// Where the rule of a drive that does not spin enters that reports no warning
/// temperature (ADR-0253): ADR-0109's figure for a drive.
const SOLID_STATE_ASSUMED: f32 = 70.0;

/// The suffix of a drive's temperature the rule watches: the composite, the
/// one its warning temperature is reported for (`SENSORS` in
/// `crate::storage`).
const DRIVE_TEMPERATURE: &str = "temp/composite";

/// What a device with a rule of its own is (ADR-0253).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Device {
    /// A graphics card of its own: not the graphics in a processor.
    Graphics,
    /// A hard disk: one Windows says spins, and one about which it says
    /// nothing that is not NVMe.
    HardDisk,
    /// A drive that does not spin: NVMe, or one Windows says has no seek
    /// penalty.
    SolidState,
}

impl Device {
    /// The word of the protocol (`DeviceRuleInfo::device`).
    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::Graphics => "graphics",
            Self::HardDisk => "hard_disk",
            Self::SolidState => "solid_state",
        }
    }
}

/// Where a device's rule takes its entry from (ADR-0253).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeviceBasis {
    /// Where the card's driver says it throttles: `TemperatureWarning`.
    Throttle,
    /// Ten kelvin under the highest temperature the card's driver states,
    /// `TemperatureMax`, which states no throttling point.
    BelowHighest,
    /// The warning temperature the drive reports.
    Warning,
    /// The device reports none: the figure of its kind.
    Assumed,
}

impl DeviceBasis {
    /// The word of the protocol (`DeviceRuleInfo::basis`).
    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::Throttle => "throttle",
            Self::BelowHighest => "below_highest",
            Self::Warning => "warning",
            Self::Assumed => "assumed",
        }
    }
}

/// One device's rule as this machine gives it (ADR-0253).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DeviceGiven {
    /// The rule the regulator is armed with.
    pub(crate) rule: DeviceRule,
    /// What the device is.
    pub(crate) device: Device,
    /// Where its entry comes from.
    pub(crate) basis: DeviceBasis,
    /// What the device is called: the card as the device manager names it,
    /// the drive as it names itself.
    pub(crate) name: String,
}

impl DeviceGiven {
    /// The rule as `system.info` describes it.
    pub(crate) fn describe(&self) -> DeviceRuleInfo {
        DeviceRuleInfo {
            source: self.rule.source.as_str().to_owned(),
            device: self.device.code().to_owned(),
            name: self.name.clone(),
            enter_celsius: self.rule.enter_celsius,
            exit_celsius: self.rule.exit_celsius,
            hold_s: self.rule.hold_s,
            basis: self.basis.code().to_owned(),
        }
    }
}

/// Whether a limit a device reports is one to believe: above nought - a
/// driver or a drive that leaves it unset says nought - and at most the
/// warmest a curve may mention, as the check of a file takes it
/// (`plausible` in `hwcockpit_config`'s `validate/heat.rs`).
fn reported(celsius: f32) -> Option<f32> {
    (celsius.is_finite() && celsius > 0.0 && celsius <= hwcockpit_config::MAX_CELSIUS)
        .then_some(celsius)
}

/// A rule at `enter`, out [`BAND`] under it, after `hold_s`.
fn device_rule(source: SensorId, enter: f32, hold_s: f32) -> DeviceRule {
    DeviceRule {
        source,
        enter_celsius: enter,
        exit_celsius: enter - BAND,
        hold_s,
    }
}

/// The rule of a graphics adapter, or none: none for the graphics in a
/// processor, for which the processor's rule stands, and none for an adapter
/// whose temperature is not read.
pub(crate) fn for_graphics(card: &GraphicsInfo, hold_s: f32) -> Option<DeviceGiven> {
    if card.integrated {
        return None;
    }
    let source = SensorId::new(card.sensors.temperature.as_deref()?).ok()?;
    let throttle = card.throttle_celsius.and_then(reported);
    let highest = card.highest_celsius.and_then(reported);
    let (enter, basis) = match (throttle, highest) {
        (Some(throttle), _) => (throttle, DeviceBasis::Throttle),
        (None, Some(highest)) => (highest - UNDER_THE_HIGHEST, DeviceBasis::BelowHighest),
        (None, None) => (GRAPHICS_ASSUMED, DeviceBasis::Assumed),
    };
    Some(DeviceGiven {
        rule: device_rule(source, enter, hold_s),
        device: Device::Graphics,
        basis,
        name: card.name.clone(),
    })
}

/// The rule of a drive, or none: none where its place makes no identifier,
/// and none for a drive whose medium can be taken out - a card reader, a USB
/// stick -, which never reports a temperature (decided on 2026-11-21).
/// Which drives those are, Windows says: `RemovableMedia` of the storage
/// stack's device descriptor (`describe` in
/// `crates/hwcockpit-hw/src/storage/device.rs`), carried as
/// [`DriveInfo::removable`]. A drive on USB whose medium Windows does not
/// call removable - an SSD in an enclosure that says it is a fixed disk -
/// keeps its rule.
pub(crate) fn for_drive(drive: &DriveInfo, hold_s: f32) -> Option<DeviceGiven> {
    if drive.removable {
        return None;
    }
    let source = SensorId::new(format!("{}/{DRIVE_TEMPERATURE}", drive.prefix)).ok()?;
    let device = if drive.bus == "nvme" || drive.spins == Some(false) {
        Device::SolidState
    } else {
        Device::HardDisk
    };
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a temperature in degrees, which a drive reports as a 16-bit number"
    )]
    let warning = drive
        .warning
        .map(|celsius| celsius as f32)
        .and_then(reported);
    let (enter, basis) = match (warning, device) {
        (Some(warning), _) => (warning, DeviceBasis::Warning),
        (None, Device::HardDisk) => (HARD_DISK_ASSUMED, DeviceBasis::Assumed),
        (None, Device::SolidState | Device::Graphics) => {
            (SOLID_STATE_ASSUMED, DeviceBasis::Assumed)
        }
    };
    Some(DeviceGiven {
        rule: device_rule(source, enter, hold_s),
        device,
        basis,
        name: drive.model.clone(),
    })
}

/// The rules of every graphics card and every drive, the cards first, each
/// in the order it is listed.
pub(crate) fn for_devices(
    graphics: &[GraphicsInfo],
    drives: &[DriveInfo],
    hold_s: f32,
) -> Vec<DeviceGiven> {
    graphics
        .iter()
        .filter_map(|card| for_graphics(card, hold_s))
        .chain(drives.iter().filter_map(|drive| for_drive(drive, hold_s)))
        .collect()
}

/// The devices' rules as `system.info` describes them: as the loop arms them
/// from the same graphics and drives ([`Devices::given`]).
pub(crate) fn describe_devices(
    graphics: &[GraphicsInfo],
    drives: &[DriveInfo],
) -> Vec<DeviceRuleInfo> {
    for_devices(graphics, drives, HOLD_S)
        .iter()
        .map(DeviceGiven::describe)
        .collect()
}

/// The temperatures the devices' rules watch, one per rule: as the loop arms
/// the rules from the same graphics and drives ([`Devices::given`]). For the
/// check of ADR-0109, which leaves a curve on one of them to its rule as it
/// leaves a curve on the processor's temperature to the processor's
/// (`devices` of `hwcockpit_config::Heat`; decided on 2026-11-21).
pub(crate) fn watched_by_devices(
    graphics: &[GraphicsInfo],
    drives: &[DriveInfo],
) -> std::collections::BTreeSet<String> {
    for_devices(graphics, drives, HOLD_S)
        .iter()
        .map(|given| given.rule.source.as_str().to_owned())
        .collect()
}

/// Where the loop finds the devices' rules, pass by pass (ADR-0253): the
/// graphics as the start found them, and the drives as they last said about
/// themselves - their warning temperatures come with the health page, a
/// minute after a drive is first read (`FULL_EVERY` in `crate::storage`),
/// and a drive may come or go.
#[derive(Debug, Clone)]
pub(crate) struct Devices {
    graphics: Vec<GraphicsInfo>,
    drives: crate::storage::Drives,
    hold_s: f32,
}

impl Default for Devices {
    /// No device: the processor's rule alone, as before ADR-0253.
    fn default() -> Self {
        Self::new(Vec::new(), crate::storage::Drives::default())
    }
}

impl Devices {
    /// The rules of these graphics and these drives, after [`HOLD_S`].
    pub(crate) fn new(graphics: Vec<GraphicsInfo>, drives: crate::storage::Drives) -> Self {
        Self {
            graphics,
            drives,
            hold_s: HOLD_S,
        }
    }

    /// The same, taking hold at once: for the tests of the loop, which run a
    /// pass in a millisecond, as [`for_simulator`]'s rule does.
    #[cfg(test)]
    pub(crate) fn at_once(self) -> Self {
        Self {
            hold_s: 0.0,
            ..self
        }
    }

    /// One graphics card whose temperature is `temperature` and whose driver
    /// says it throttles at `throttle`, taking hold at once: for the tests of
    /// the loop, over the simulator's device temperature
    /// (`MockBackend::device`).
    #[cfg(test)]
    pub(crate) fn a_card(temperature: &str, throttle: f32) -> Self {
        let card = GraphicsInfo {
            vendor: "nvidia".to_owned(),
            name: "Test card".to_owned(),
            integrated: false,
            pci: None,
            prefix: "mock/board".to_owned(),
            sensors: hwcockpit_ipc::GraphicsSensors {
                total: None,
                engines: Vec::new(),
                shared_used: None,
                shared_total: None,
                dedicated_used: None,
                dedicated_total: None,
                power: None,
                clock: None,
                temperature: Some(temperature.to_owned()),
                voltage: None,
                fan_speed: None,
            },
            power_module: None,
            library: None,
            throttle_celsius: Some(throttle),
            highest_celsius: None,
        };
        Self::new(vec![card], crate::storage::Drives::default()).at_once()
    }

    /// The rules as they stand now.
    pub(crate) fn given(&self) -> Vec<DeviceGiven> {
        self.drives
            .with(|drives| for_devices(&self.graphics, drives, self.hold_s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source() -> SensorId {
        SensorId::new("cpu/0/temp/package").expect("id")
    }

    fn set(enter: f32, below: f32, hold: f32) -> Safety {
        Safety {
            emergency: Some(EmergencyThresholds {
                enter_celsius: enter,
                exit_below_kelvin: below,
                hold_s: hold,
            }),
        }
    }

    /// A machine without an offset: throttling at its limit of 100, so in at
    /// 100 and out at 90, as before ADR-0142.
    #[test]
    fn without_an_offset_the_rule_enters_where_the_chip_throttles() {
        let given = for_processor(source(), Limit::Throttle(100.0), Some(100.0));
        assert!((given.rule.enter_celsius - 100.0).abs() < f32::EPSILON);
        assert!((given.rule.exit_celsius - 90.0).abs() < f32::EPSILON);
        // Against the constant and not against a number: what this asserts
        // is that the rule takes the module's hold, and a literal here goes
        // stale the next time that hold is decided (it did, at ADR-0076).
        assert!((given.rule.hold_s - HOLD_S).abs() < f32::EPSILON);
        assert_eq!(given.rule.sources, vec![source()]);
        assert_eq!(given.basis, Basis::Throttle);
        assert!((given.ceiling - 100.0).abs() < f32::EPSILON);
    }

    /// ADR-0142, on the machine it was decided on: a limit of 110 and a
    /// throttling point of 92. The rule enters at 105 and leaves at 95.
    #[test]
    fn where_the_firmware_throttles_early_the_rule_enters_five_under_the_limit() {
        let given = for_processor(source(), Limit::Throttle(92.0), Some(110.0));
        assert!((given.rule.enter_celsius - 105.0).abs() < f32::EPSILON);
        assert!((given.rule.exit_celsius - 95.0).abs() < f32::EPSILON);
        assert_eq!(given.basis, Basis::NearLimit);
        assert!((given.ceiling - 110.0).abs() < f32::EPSILON);
    }

    /// Never under the throttling point: an offset smaller than the five
    /// kelvin leaves the rule where the chip throttles.
    #[test]
    fn a_small_offset_leaves_the_rule_at_the_throttling_point() {
        let given = for_processor(source(), Limit::Throttle(107.0), Some(110.0));
        assert!((given.rule.enter_celsius - 107.0).abs() < f32::EPSILON);
        assert_eq!(given.basis, Basis::Throttle);

        // Exactly five is the same value either way, and is called what it
        // was called before.
        let even = for_processor(source(), Limit::Throttle(105.0), Some(110.0));
        assert!((even.rule.enter_celsius - 105.0).abs() < f32::EPSILON);
        assert_eq!(even.basis, Basis::Throttle);
    }

    /// ADR-0151: the rule of a processor whose offset arrives a minute late,
    /// no offset at the start and 18 K after it, enters at TjMax first and
    /// five kelvin under it once the point has moved, with its ceiling and
    /// its basis; and a rule reckoned from the point of now is not reckoned
    /// again.
    #[test]
    fn a_rule_reckons_itself_again_from_a_throttling_point_that_moved() {
        let followed = Followed::starting_at(Point {
            tj_max: 110.0,
            throttle: 110.0,
        });
        let given = for_processor(source(), Limit::Throttle(110.0), Some(110.0))
            .following(followed.clone());
        assert_eq!(Some(given.rule.enter_celsius), Some(110.0));
        assert_eq!(given.basis, Basis::Throttle);
        assert_eq!(given.now(), given, "nothing moved");
        assert_eq!(given.changes(), 0);

        followed.take(Point {
            tj_max: 110.0,
            throttle: 92.0,
        });
        // What `system.changed` counts: every move, as it happens.
        assert_eq!(given.changes(), 1);
        let now = given.now();
        assert_ne!(now.count(), given.count());
        assert_eq!(Some(now.rule.enter_celsius), Some(105.0));
        assert_eq!(Some(now.rule.exit_celsius), Some(95.0));
        assert_eq!(Some(now.ceiling), Some(110.0));
        assert_eq!(now.basis, Basis::NearLimit);
        assert_eq!(now.rule.sources, given.rule.sources);
        assert_eq!(now.now(), now, "reckoned from the point of now");
        assert_eq!(
            now.point(),
            Some(Point {
                tj_max: 110.0,
                throttle: 92.0
            })
        );

        followed.take(Point {
            tj_max: 110.0,
            throttle: 100.0,
        });
        assert_eq!(
            given.changes(),
            2,
            "counted on the shared point, not as reckoned"
        );
    }

    /// A rule that follows nothing is what it is.
    #[test]
    fn a_rule_that_follows_nothing_stays_as_it_was() {
        let given = for_processor(source(), Limit::Unreported, None);
        assert_eq!(given.now(), given);
        assert_eq!(given.point(), None);
        assert_eq!(given.count(), 0);
    }

    /// A throttling point without a limit beside it is taken for both.
    #[test]
    fn without_a_limit_the_throttling_point_is_the_limit() {
        let given = for_processor(source(), Limit::Throttle(95.0), None);
        assert!((given.rule.enter_celsius - 95.0).abs() < f32::EPSILON);
        assert!((given.ceiling - 95.0).abs() < f32::EPSILON);
    }

    #[test]
    fn zen_enters_at_95_tctl_and_may_not_be_set_higher() {
        let given = for_processor(source(), Limit::Unreported, None);
        assert!((given.rule.enter_celsius - 95.0).abs() < f32::EPSILON);
        assert!((given.rule.exit_celsius - 85.0).abs() < f32::EPSILON);
        assert_eq!(given.basis, Basis::Assumed);
        assert!((given.ceiling - 95.0).abs() < f32::EPSILON);
        assert!(entry_issue(&given, &set(96.0, 10.0, 10.0).emergency.expect("set")).is_some());
        assert!(entry_issue(&given, &set(90.0, 10.0, 10.0).emergency.expect("set")).is_none());
    }

    /// ADR-0172: a part AMD states a figure for enters at it and leaves ten
    /// under it, and no entry above it may be set - one that is lower, and
    /// the figure itself, may. Below 95 and above it alike.
    #[test]
    fn an_amd_part_with_a_stated_figure_enters_at_it() {
        for stated in [89.0, 100.0, 105.0, 115.0] {
            let given = for_processor(source(), Limit::Stated(stated), None);
            assert!((given.rule.enter_celsius - stated).abs() < f32::EPSILON);
            assert!((given.rule.exit_celsius - (stated - 10.0)).abs() < f32::EPSILON);
            assert!((given.rule.hold_s - HOLD_S).abs() < f32::EPSILON);
            assert_eq!(given.basis, Basis::Stated);
            assert!((given.ceiling - stated).abs() < f32::EPSILON);
            assert_eq!(given.now(), given, "nothing to follow");

            let entry = |celsius| set(celsius, 10.0, 10.0).emergency.expect("set");
            assert!(entry_issue(&given, &entry(stated)).is_none());
            assert!(entry_issue(&given, &entry(stated - 5.0)).is_none());
            let over = entry_issue(&given, &entry(stated + 0.5)).expect("over");
            let said = serde_json::to_value(&over).expect("a finding");
            assert_eq!(said["params"]["max"], f64::from(stated));
        }
    }

    /// The stated figure travels as its own basis, by itself and while what
    /// somebody set runs; the bound of the entry is the figure.
    #[test]
    fn the_description_says_the_figure_is_stated() {
        let given = for_processor(source(), Limit::Stated(89.0), None);
        let untouched = describe(&given, &Safety::default());
        assert_eq!(untouched.basis, "stated");
        assert!((untouched.enter_celsius - 89.0).abs() < f32::EPSILON);
        assert!((untouched.exit_celsius - 79.0).abs() < f32::EPSILON);
        let bounds = untouched.bounds.expect("the bounds");
        assert!((bounds.enter_max_celsius - 89.0).abs() < f32::EPSILON);

        let changed = describe(&given, &set(85.0, 10.0, 10.0));
        assert_eq!(changed.basis, "set");
        assert_eq!(changed.by_itself.expect("by itself").basis, "stated");

        // Above the figure, the file is not followed and the rule runs by
        // itself.
        let running = in_force(&given, &set(95.0, 10.0, 10.0));
        assert!(running.refused);
        assert_eq!(running.basis, Basis::Stated);
        assert!((running.rule.enter_celsius - 89.0).abs() < f32::EPSILON);
    }

    /// With nothing set the rule runs as the machine gives it.
    #[test]
    fn nothing_set_is_the_machines_rule() {
        let given = for_processor(source(), Limit::Throttle(92.0), Some(110.0));
        let running = in_force(&given, &Safety::default());
        assert_eq!(running.rule, given.rule);
        assert_eq!(running.basis, Basis::NearLimit);
        assert!(!running.refused);
    }

    /// What is set is what runs: the entry, the exit that far below it, the
    /// hold - on the machine's source, which is not anybody's to set.
    #[test]
    fn what_is_set_is_what_runs() {
        let given = for_processor(source(), Limit::Throttle(92.0), Some(110.0));
        let running = in_force(&given, &set(98.0, 12.0, 20.0));
        assert!((running.rule.enter_celsius - 98.0).abs() < f32::EPSILON);
        assert!((running.rule.exit_celsius - 86.0).abs() < f32::EPSILON);
        assert!((running.rule.hold_s - 20.0).abs() < f32::EPSILON);
        assert_eq!(running.rule.sources, vec![source()]);
        assert_eq!(running.basis, Basis::Set);
        assert!(!running.refused);
    }

    /// The bounds of the entry are the floor and this machine's limit, both
    /// ends allowed. Outside them the finding names both.
    #[test]
    fn an_entry_is_held_to_the_floor_and_to_this_machines_limit() {
        let given = for_processor(source(), Limit::Throttle(92.0), Some(110.0));
        let entry = |celsius| set(celsius, 10.0, 10.0).emergency.expect("set");
        assert!(entry_issue(&given, &entry(60.0)).is_none());
        assert!(entry_issue(&given, &entry(110.0)).is_none());

        let issue = entry_issue(&given, &entry(110.5)).expect("over the limit");
        assert!(issue.denies());
        assert_eq!(issue.path, "safety.emergency.enter_celsius");
        let said = serde_json::to_value(&issue).expect("a finding");
        assert_eq!(said["code"], "out_of_range");
        assert_eq!(said["params"]["min"], 60.0);
        assert_eq!(said["params"]["max"], 110.0);
        assert_eq!(said["params"]["found"], 110.5);

        assert!(entry_issue(&given, &entry(59.9)).is_some());
    }

    /// A section that cannot be followed here - a file written by hand,
    /// read at a start - leaves the rule as the machine gives it, and says
    /// so. Never clamped, and never off.
    #[test]
    fn what_cannot_be_followed_leaves_the_machines_rule_and_says_so() {
        let given = for_processor(source(), Limit::Throttle(92.0), Some(110.0));
        let running = in_force(&given, &set(130.0, 10.0, 10.0));
        assert_eq!(running.rule, given.rule);
        assert_eq!(running.basis, Basis::NearLimit);
        assert!(running.refused);
    }

    /// The description says what runs, what the machine gives beside it, and
    /// the bounds - the upper one of the entry being this machine's.
    #[test]
    fn the_description_carries_what_runs_what_the_machine_gives_and_the_bounds() {
        let given = for_processor(source(), Limit::Throttle(92.0), Some(110.0));

        let untouched = describe(&given, &Safety::default());
        assert_eq!(untouched.basis, "near_limit");
        assert_eq!(untouched.sources, vec!["cpu/0/temp/package".to_owned()]);
        assert!((untouched.enter_celsius - 105.0).abs() < f32::EPSILON);

        let changed = describe(&given, &set(98.0, 12.0, 20.0));
        assert_eq!(changed.basis, "set");
        assert!((changed.enter_celsius - 98.0).abs() < f32::EPSILON);
        assert!((changed.exit_celsius - 86.0).abs() < f32::EPSILON);
        let by_itself = changed.by_itself.expect("what the machine gives");
        assert_eq!(by_itself.basis, "near_limit");
        assert!((by_itself.enter_celsius - 105.0).abs() < f32::EPSILON);
        let bounds = changed.bounds.expect("the bounds");
        assert!((bounds.enter_min_celsius - 60.0).abs() < f32::EPSILON);
        assert!((bounds.enter_max_celsius - 110.0).abs() < f32::EPSILON);
        assert!((bounds.exit_below_min_kelvin - 5.0).abs() < f32::EPSILON);
        assert!((bounds.exit_below_max_kelvin - 30.0).abs() < f32::EPSILON);
        assert!((bounds.hold_max_s - 60.0).abs() < f32::EPSILON);

        let zen = describe(
            &for_processor(source(), Limit::Unreported, None),
            &Safety::default(),
        );
        assert_eq!(zen.basis, "assumed");
        assert_eq!(
            describe(&for_simulator(), &Safety::default()).basis,
            "simulator"
        );
    }

    /// A graphics adapter as a class of the start describes it, with its
    /// temperature and its driver's two limits.
    fn adapter(
        integrated: bool,
        temperature: Option<&str>,
        throttle: Option<f32>,
        highest: Option<f32>,
    ) -> GraphicsInfo {
        GraphicsInfo {
            vendor: if integrated { "intel" } else { "nvidia" }.to_owned(),
            name: "NVIDIA GeForce GTX 1650".to_owned(),
            integrated,
            pci: None,
            prefix: "gpu/nvidia/0".to_owned(),
            sensors: hwcockpit_ipc::GraphicsSensors {
                total: None,
                engines: Vec::new(),
                shared_used: None,
                shared_total: None,
                dedicated_used: None,
                dedicated_total: None,
                power: None,
                clock: None,
                temperature: temperature.map(str::to_owned),
                voltage: None,
                fan_speed: None,
            },
            power_module: None,
            library: None,
            throttle_celsius: throttle,
            highest_celsius: highest,
        }
    }

    /// A drive in place `slot`, on `bus`, spinning or not as Windows says,
    /// with the warning temperature it reports.
    fn drive(slot: u32, bus: &str, spins: Option<bool>, warning: Option<f64>) -> DriveInfo {
        DriveInfo {
            prefix: format!("storage/{slot}"),
            model: format!("Drive {slot}"),
            bus: bus.to_owned(),
            spins,
            warning,
            ..DriveInfo::default()
        }
    }

    /// ADR-0253, for a card: its throttling point first - 83 on a GTX 1650
    /// beside its maximum of 92 -, its maximum less ten where it states no
    /// throttling point, and 85 where it states neither or says nought. Out ten
    /// under, after `HOLD_S`.
    #[test]
    fn a_card_s_rule_enters_where_its_driver_says_it_throttles() {
        const CORE: &str = "gpu/nvidia/0/temp/core";
        let rule = |throttle, highest| {
            for_graphics(&adapter(false, Some(CORE), throttle, highest), HOLD_S)
                .expect("a card of its own with a temperature")
        };
        let both = rule(Some(83.0), Some(92.0));
        assert_eq!(both.rule.source.as_str(), CORE);
        assert!((both.rule.enter_celsius - 83.0).abs() < f32::EPSILON);
        assert!((both.rule.exit_celsius - 73.0).abs() < f32::EPSILON);
        assert!((both.rule.hold_s - HOLD_S).abs() < f32::EPSILON);
        assert_eq!(both.basis, DeviceBasis::Throttle);
        assert_eq!(both.device, Device::Graphics);
        assert_eq!(both.name, "NVIDIA GeForce GTX 1650");

        let highest = rule(None, Some(92.0));
        assert!((highest.rule.enter_celsius - 82.0).abs() < f32::EPSILON);
        assert!((highest.rule.exit_celsius - 72.0).abs() < f32::EPSILON);
        assert_eq!(highest.basis, DeviceBasis::BelowHighest);

        for (throttle, highest) in [(None, None), (Some(0.0), Some(0.0))] {
            let assumed = rule(throttle, highest);
            assert!((assumed.rule.enter_celsius - 85.0).abs() < f32::EPSILON);
            assert!((assumed.rule.exit_celsius - 75.0).abs() < f32::EPSILON);
            assert_eq!(assumed.basis, DeviceBasis::Assumed);
        }
    }

    /// The graphics in a processor have no rule of their own - the
    /// processor's stands for them -, nor an adapter whose temperature is not
    /// read.
    #[test]
    fn the_graphics_in_a_processor_get_no_rule_of_their_own() {
        let integrated = adapter(true, Some("gpu/intel/0/temp/core"), Some(95.0), None);
        assert_eq!(for_graphics(&integrated, HOLD_S), None);
        assert_eq!(
            for_graphics(&adapter(false, None, Some(83.0), None), HOLD_S),
            None
        );
    }

    /// ADR-0253, for a drive: the warning temperature it reports; without one
    /// 55 for a hard disk and 70 for a drive that does not spin. NVMe does not
    /// spin; a drive Windows says nothing about is taken for a hard disk, the
    /// lower figure. The rule watches the composite temperature.
    #[test]
    fn a_drive_s_rule_enters_at_its_warning_temperature_or_its_kind_s_figure() {
        let rule = |drive: &DriveInfo| for_drive(drive, HOLD_S).expect("a place");
        let reporting = rule(&drive(0, "nvme", Some(false), Some(80.0)));
        assert_eq!(reporting.rule.source.as_str(), "storage/0/temp/composite");
        assert!((reporting.rule.enter_celsius - 80.0).abs() < f32::EPSILON);
        assert!((reporting.rule.exit_celsius - 70.0).abs() < f32::EPSILON);
        assert_eq!(reporting.basis, DeviceBasis::Warning);
        assert_eq!(reporting.device, Device::SolidState);
        assert_eq!(reporting.name, "Drive 0");

        for (bus, spins, device, enter) in [
            ("ata", Some(true), Device::HardDisk, 55.0),
            ("ata", None, Device::HardDisk, 55.0),
            ("usb", None, Device::HardDisk, 55.0),
            ("ata", Some(false), Device::SolidState, 70.0),
            ("nvme", None, Device::SolidState, 70.0),
            ("nvme", Some(false), Device::SolidState, 70.0),
        ] {
            let unreported = rule(&drive(1, bus, spins, None));
            assert_eq!(unreported.device, device, "{bus} {spins:?}");
            assert!(
                (unreported.rule.enter_celsius - enter).abs() < f32::EPSILON,
                "{bus} {spins:?}: {}",
                unreported.rule.enter_celsius
            );
            assert!((unreported.rule.exit_celsius - (enter - 10.0)).abs() < f32::EPSILON);
            assert_eq!(unreported.basis, DeviceBasis::Assumed);
        }
        // A warning temperature of nought is none.
        let nought = rule(&drive(2, "ata", Some(true), Some(0.0)));
        assert_eq!(nought.basis, DeviceBasis::Assumed);
        assert!((nought.rule.enter_celsius - 55.0).abs() < f32::EPSILON);
    }

    /// Decided on 2026-11-21: a drive whose medium can be taken out - a card
    /// reader, a USB stick - gets no rule, and so no line in the list of
    /// what the rules watch, which the window reads off `emergency_devices`;
    /// a drive on USB that Windows calls fixed keeps its rule, as a hard
    /// disk where it says nothing of its seek penalty.
    #[test]
    fn a_drive_whose_medium_can_be_taken_out_gets_no_rule() {
        let reader = DriveInfo {
            removable: true,
            medium: Some(false),
            ..drive(3, "usb", None, None)
        };
        assert_eq!(for_drive(&reader, HOLD_S), None);
        let enclosure =
            for_drive(&drive(4, "usb", Some(false), None), HOLD_S).expect("a fixed drive on USB");
        assert_eq!(enclosure.device, Device::SolidState);
        assert!((enclosure.rule.enter_celsius - 70.0).abs() < f32::EPSILON);

        let described = describe_devices(&[], &[drive(0, "nvme", Some(false), None), reader]);
        let sources: Vec<&str> = described.iter().map(|rule| rule.source.as_str()).collect();
        assert_eq!(sources, ["storage/0/temp/composite"]);
    }

    /// Every card of its own and every drive, the cards first; the
    /// description says the words of the protocol, and the loop's rules are
    /// the same, taken from what the drives last said about themselves.
    #[test]
    fn the_devices_rules_are_the_cards_and_then_the_drives() {
        let graphics = [
            adapter(true, Some("gpu/intel/0/temp/core"), None, None),
            adapter(
                false,
                Some("gpu/nvidia/0/temp/core"),
                Some(83.0),
                Some(92.0),
            ),
        ];
        let drives = [
            drive(0, "nvme", Some(false), None),
            drive(1, "ata", Some(true), None),
        ];
        let described = describe_devices(&graphics, &drives);
        let sources: Vec<&str> = described.iter().map(|rule| rule.source.as_str()).collect();
        assert_eq!(
            sources,
            [
                "gpu/nvidia/0/temp/core",
                "storage/0/temp/composite",
                "storage/1/temp/composite"
            ]
        );
        let words: Vec<(&str, &str)> = described
            .iter()
            .map(|rule| (rule.device.as_str(), rule.basis.as_str()))
            .collect();
        assert_eq!(
            words,
            [
                ("graphics", "throttle"),
                ("solid_state", "assumed"),
                ("hard_disk", "assumed")
            ]
        );
        assert!((described[2].hold_s - HOLD_S).abs() < f32::EPSILON);

        let held = crate::storage::Drives::holding(drives.to_vec());
        let devices = Devices::new(graphics.to_vec(), held);
        let given = devices.given();
        assert_eq!(given.len(), 3);
        assert_eq!(given[0].describe(), described[0]);
        assert!(
            devices
                .at_once()
                .given()
                .iter()
                .all(|rule| rule.rule.hold_s == 0.0)
        );
    }

    /// The simulator's temperature wanders between forty and fifty-five; its
    /// rule is armed and does not fire by itself.
    #[test]
    fn the_simulator_has_a_rule_that_stays_quiet() {
        let given = for_simulator();
        assert_eq!(given.rule.sources[0].as_str(), SIMULATOR_SOURCE);
        assert!(given.rule.enter_celsius > 60.0);
    }
}
