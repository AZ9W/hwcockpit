// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Everything the type system does not catch.
//!
//! Deserialising a document proves that the fields are there and of the right
//! type. It proves nothing about whether the numbers are usable, whether a
//! profile names a curve that exists, or whether two mix curves feed each
//! other. That is this file, and it answers with a list rather than with the
//! first problem it found: somebody correcting a configuration wants to see
//! all of it, and the protocol carries the list as `data.issues` (`ipc.md`,
//! section 6).

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::controls::Calibration;
use crate::curves::{CurveDef, Output, Point, SyncOffset};
use crate::profiles::Mode;
use crate::sensors::{CustomSensor, SensorOffset, is_custom};
use crate::{Anchor, Config, ControlParams, Places};

mod heat;

pub use heat::{Heat, check_heat};

/// Most curves one configuration may hold.
///
/// Limits on what is read rather than on what is written
/// (`security-model.md`): a file that arrives over the protocol is checked
/// before it is stored, and none of these numbers is anywhere near what a
/// machine with a hundred fans would need.
pub const MAX_CURVES: usize = 128;

/// Most points one graph curve may hold.
pub const MAX_POINTS: usize = 32;

/// Fewest points a graph curve must have.
///
/// Below two there is nothing to interpolate between.
pub const MIN_POINTS: usize = 2;

/// Most inputs one mix curve may combine.
pub const MAX_MIX_INPUTS: usize = 8;

/// Deepest one mix curve may nest others: one for a mix of plain curves, two
/// for a mix that takes such a mix as an input.
///
/// The engine builds a mix by building its inputs into it, so a mix of mixes is
/// a tree, and a tree that may branch on every level grows with the power of
/// its depth. Eight inputs on four levels are 4096 curves to work out every
/// cycle; the 128 curves a file may hold, stacked sixty levels deep, would be
/// more than any machine could. Four is more nesting than anything the editor
/// has a use for.
pub const MAX_MIX_DEPTH: usize = 4;

/// Longest hold a trigger curve may have, in seconds (F-013).
///
/// An hour. Beyond that it is not a hold any more, it is a fan that was
/// switched on and forgotten.
pub const MAX_HOLD_S: f32 = 3600.0;

/// How long a fan stays started or stopped before it may change again, in
/// seconds, where its parameters do not say (ADR-0205).
///
/// Long enough that a fan whose curve sits on its stop threshold does not
/// cycle audibly, short enough that one stopped on a cool machine is turning
/// again within half a minute of the load. The emergency rule is not held up
/// by it.
pub const CONTROL_HOLD_S: f32 = 30.0;

/// Longest hold time an output may have, in seconds (ADR-0205).
///
/// Five minutes. A fan that stays stopped longer while its curve asks it to
/// turn is left to the emergency rule, which is not what a setting is for.
pub const MAX_CONTROL_HOLD_S: f32 = 300.0;

/// The curve's request, in percent, at or above which a fan that has stopped
/// starts again at once instead of waiting for the rest of its hold time
/// (ADR-0257).
///
/// The hold is there for a fan whose curve sits on its stop threshold, so
/// that it does not start and stop every second (ADR-0205); a fan whose
/// curve asks for this much or more is not that case. What is compared is
/// the curve's request - its answer with the offset, held to 0-100 % -
/// before any lift to the minimum (`asked` in `drive`, and
/// `settle_running`, in `hwcockpit-engine`'s `regulation.rs`): a minimum lifts
/// what a fan runs at, it asks for nothing. An absolute figure needs no
/// calibration, and it lies above the start the alarms take for a fan nobody
/// calibrated (40 %, `UNCALIBRATED_START` in `hwcockpitd`'s `alarms.rs`); a
/// fan whose start is higher still is kicked to it, as on every start. The
/// hold before a stop is untouched: a fan started this way still runs for
/// its hold before it may stop again. Shared with the window, whose
/// explanation of the hold time names it.
pub const CLEAR_REQUEST: f32 = 50.0;

/// Largest hysteresis a graph or linear curve may have, in kelvin (F-010).
///
/// The band a temperature has to leave before the curve moves at all. At a
/// thousand it never leaves it, and the curve stays at its first answer however
/// hot it gets - the emergency rule would be all that is left. Twenty is the
/// same as the dead band below, which is the same idea for the auto curve; the
/// editor's slider reaches it (`curve_hysteresis.rs` in `hwcockpit-ui`).
pub const MAX_HYSTERESIS: f32 = 20.0;

/// Lowest duty a pump is held at by hand when it has no minimum of its own,
/// in percent (ADR-0079).
///
/// The number the first-run setup already gives a pump that follows a curve
/// (`first-run-setup.md`), so one number and not two. How low a particular
/// pump runs without faltering is in its data sheet; whoever knows it enters
/// it as the pump's minimum, and that is the floor instead.
pub const PUMP_FLOOR: f32 = 60.0;

/// Slowest ramp an output may have, in percent per second (`step_up` and
/// `step_down`, decided 2026-10-09).
///
/// Half a percent a second is 200 seconds from full to standstill. Slower is
/// not a quiet fan but one that, once up, stays up for many minutes after the
/// load is gone, and looks like a setting that works. A value above nought and
/// below this is asked about rather than refused (ADR-0039): such a value was
/// accepted before the floor existed, and a file that was valid yesterday has
/// to load today. The planner lifts it to this floor whatever the file says
/// (`parameters` in `crates/hwcockpit-engine/src/plan.rs`).
pub const MIN_STEP_PER_S: f32 = 0.5;

/// Highest place a device may hold (ADR-0033; ADR-0035).
///
/// Places are never given back: a device keeps its own while it is away, so
/// they grow with every drive and adapter a machine has ever seen, and a drive
/// asks for its Windows number. Generous for that reason - this refuses only a
/// number no machine reaches, which the service would otherwise turn into a
/// list of that many entries when it starts (`u32::MAX` was a request for a
/// hundred gigabytes, at every start).
pub const MAX_SLOT: u32 = 65_535;

/// Largest dead band an auto curve may have, in kelvin (F-016).
///
/// Beyond this it is not a dead band any more, it is a curve that never does
/// anything.
pub const MAX_DEADBAND: f32 = 20.0;

/// Largest factor a proportional sync offset may have (F-015).
///
/// Above one it means "run faster than the fan being followed", which is a real
/// wish - a small fan keeping up with a large one - and ten times is far past
/// anything that is.
pub const MAX_SYNC_FACTOR: f32 = 10.0;

/// Most sensors the overview's system state may be given (ADR-0159).
///
/// The test machine's chip has thirty-five values; four times that is past
/// any board, and a grid that long is no overview any more.
pub const MAX_OVERVIEW_SENSORS: usize = 128;

/// Most sensors one configuration may name (ADR-0159).
pub const MAX_SENSOR_NAMES: usize = 512;

/// Most custom sensors one configuration may hold (ADR-0022).
pub const MAX_CUSTOM_SENSORS: usize = 64;

/// Shortest window a time average may have, in seconds (F-021).
///
/// A second is a cycle at the default length; less would be an average of
/// one reading, which is the reading.
pub const MIN_WINDOW_S: f32 = 1.0;

/// Longest window a time average may have, in seconds (F-021).
///
/// An hour, like the hold of a trigger. The engine keeps every reading of the
/// window, so this is also a limit on memory: an hour at one hertz is 3600
/// numbers per sensor.
pub const MAX_WINDOW_S: f32 = 3600.0;

/// Largest shift an offset sensor may apply, in kelvin either way (F-024).
///
/// A sensor that reads fifty degrees wrong is not being corrected any more,
/// it is being replaced.
pub const MAX_OFFSET_CELSIUS: f32 = 50.0;

/// Largest factor a proportional offset sensor may apply (F-024).
pub const MAX_SENSOR_FACTOR: f32 = 10.0;

/// Most profiles one configuration may hold.
pub const MAX_PROFILES: usize = 32;

/// Most controls one configuration may describe.
pub const MAX_CONTROLS: usize = 128;

/// Longest identifier or display name, in characters.
pub const MAX_NAME: usize = 64;

/// Fastest speed a curve may ask for, in rpm (F-017).
///
/// Server fans reach ten thousand; twenty is past anything that turns in a
/// computer, which is what a limit on a file is for.
pub const MAX_RPM: f32 = 20_000.0;

/// Most points a calibration table may hold (F-004).
pub const MAX_TABLE: usize = 64;

/// Coldest temperature a curve may mention, in degrees Celsius.
///
/// Below freezing is unusual but real - a machine outdoors in winter, or a
/// chilled loop - and a curve is allowed to say what happens there.
pub const MIN_CELSIUS: f32 = -50.0;

/// Warmest temperature a curve may mention, in degrees Celsius.
pub const MAX_CELSIUS: f32 = 200.0;

/// How much one issue is worth (ADR-0039).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// The document is not stored. Everything that was ever checked here is
    /// of this kind, and it is the default so that an older reader of this
    /// protocol errs towards refusing rather than towards storing.
    #[default]
    Deny,
    /// The document is storable, but somebody should be asked first.
    ///
    /// Not a matter of form but of meaning: a curve that turns a fan down as it
    /// gets hotter is a well-formed document that says the opposite of what
    /// anybody wants. The service refuses it until the caller says plainly that
    /// it has been seen (ADR-0039).
    Warn,
}

/// The finding of ADR-0039: a curve that falls as it gets hotter.
pub const CURVE_FALLS: &str = IssueCode::CurveFalls.as_str();

/// And A2: a curve whose warmest point holds the fan still.
pub const CURVE_STANDSTILL: &str = IssueCode::CurveStandstill.as_str();

/// The finding of ADR-0109: too little duty at a critical temperature, on a
/// sensor no emergency rule watches.
pub const CURVE_TOO_LOW_HOT: &str = IssueCode::CurveTooLowHot.as_str();

/// The three findings of ADR-0253: a duty of nought set by hand, a curve
/// "Fest" at nought, and an offset that takes a curve to nought in the heat.
pub const MANUAL_ZERO: &str = IssueCode::ManualZero.as_str();

/// A curve "Fest" at nought (ADR-0253).
pub const CURVE_FLAT_ZERO: &str = IssueCode::CurveFlatZero.as_str();

/// An offset that takes a curve to nought in the heat (ADR-0253).
pub const OFFSET_ZERO_HOT: &str = IssueCode::OffsetZeroHot.as_str();

/// An offset that takes a curve "Fest" above nought to nought (decided on
/// 2026-11-21).
pub const OFFSET_ZERO_FLAT: &str = IssueCode::OffsetZeroFlat.as_str();

/// An offset that takes a duty set by hand above nought to nought (decided
/// on 2026-11-21).
pub const OFFSET_ZERO_MANUAL: &str = IssueCode::OffsetZeroManual.as_str();

/// Every kind of finding there is, by the language-neutral name an interface
/// translates (NF-012).
///
/// One code per meaning, not per sentence: "must be between 0 and 100" and
/// "must be between -50 and 200 degrees" are both [`IssueCode::OutOfRange`],
/// told apart by their parameters ([`Issue::params`]). What a code takes is
/// [`IssueCode::keys`], and a test holds every finding to it.
///
/// On the wire the code travels as a plain string ([`Issue::code`]), not as
/// this type: an older reader that meets a code a newer service added must
/// still read the issue (ADR-0086). The type exists so that this crate cannot
/// misspell one, and so that the window's catalogue can be held to the whole
/// list: a code without a German sentence fails a test there
/// ([`IssueCode::ALL`], `crates/hwcockpit-ui/src/words/issues.rs`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum IssueCode {
    /// A number outside an inclusive range: `min`, `max`, `found`, `unit`.
    OutOfRange,
    /// A number that must be above nought and at most `max`: `max`, `found`,
    /// `unit`.
    AboveZero,
    /// A number above its ceiling: `max`, `found`, `unit`.
    TooLarge,
    /// A fixed duty below the control's own minimum: `minimum`, `found`.
    BelowControlMinimum,
    /// More of something than a file may hold: `what`, `max`, `found`.
    TooMany,
    /// Fewer of something than it takes: `what`, `min`.
    TooFew,
    /// A text or a reference that is empty: `what`.
    Empty,
    /// A text or an identifier that is too long: `what`, `max`.
    TooLong,
    /// A curve's or a profile's identifier with a character it may not hold.
    IdMalformed,
    /// A custom sensor's identifier that does not begin with `custom/` or
    /// holds a character it may not.
    CustomIdMalformed,
    /// A sensor's or a control's identifier with fewer than two segments:
    /// `what`, `id`.
    HardwareIdTooShort,
    /// A sensor's or a control's identifier with an empty segment: `what`,
    /// `id`.
    HardwareIdEmptySegment,
    /// A sensor's or a control's identifier with a character it may not
    /// hold: `what`, `id`, `character`.
    HardwareIdBadCharacter,
    /// Two of a kind under one identifier: `what`, `id` - the identifier
    /// they share, a curve's as well.
    DuplicateId,
    /// A reference to something the file does not define: `what`, `id` -
    /// the identifier referred to, a curve's as well, for there is no curve
    /// to name.
    UnknownReference,
    /// A custom sensor computed from itself: `id`.
    CustomSensorCycle,
    /// A mix curve that feeds itself: `id`, the curve by its name (decided
    /// on 2026-11-21; its identifier where it has none).
    MixCycle,
    /// Mix curves nested too deep: `id`, the mix by its name as for
    /// [`IssueCode::MixCycle`], `max`, `found`.
    MixTooDeep,
    /// A sync curve that follows itself round a profile: `id`, the curve by
    /// its name as for [`IssueCode::MixCycle`].
    SyncRing,
    /// A curve in rpm as the input of a mix: `id`, the curve by its name as
    /// for [`IssueCode::MixCycle`].
    MixInputRpm,
    /// A curve of another profile, as the input of a mix or followed by an
    /// output of a profile (ADR-0193): `id` the curve, by its name as for
    /// [`IssueCode::MixCycle`], `profile` the profile it belongs to, by its
    /// name as well (decided on 2026-11-21; its identifier where it has
    /// none).
    OtherProfile,
    /// A curve in rpm on a control without a calibration: `curve`, by its
    /// name as for [`IssueCode::MixCycle`], and `control`, the control by
    /// the name the configuration gives it (decided on 2026-11-21; its
    /// identifier where it has none).
    RpmNeedsCalibration,
    /// A custom sensor over an input that is not a temperature: `id`.
    NotATemperature,
    /// Two points of a graph at one temperature.
    PointsShareTemperature,
    /// A trigger whose load temperature is not above its idle temperature.
    TriggerGap,
    /// A linear curve whose warm end is not warmer than its cold end.
    LinearEnds,
    /// An auto curve whose loudest duty is below its quietest.
    AutoLimits,
    /// A stop duty above the start duty, of a control or of a calibration.
    StopAboveStart,
    /// A calibration whose speed at full duty is below its slowest one.
    CalibrationSpeedRange,
    /// A calibration whose duties do not rise from point to point.
    CalibrationDutiesNotRising,
    /// A calibration whose speeds fall as the duty rises.
    CalibrationSpeedsFall,
    /// A place a device already holds: `what`, `slot`.
    SlotTaken,
    /// One device in two places: `what`.
    AnchoredTwice,
    /// A digest the service did not write: `length`, `found`.
    FingerprintMalformed,
    /// A pump released to stand still.
    PumpZeroRpm,
    /// A control that is a pump and a header without one at once.
    PumpRuledOut,
    /// A pump on a curve without a minimum somebody set.
    PumpNeedsMinimum,
    /// A pump held by hand below its floor: `floor`, `found`.
    PumpBelowFloor,
    /// A curve that falls as it gets hotter (ADR-0039): `cooler`, `hotter`,
    /// `unit`. A warning.
    CurveFalls,
    /// A curve that holds the fan still from `celsius` up (ADR-0039). A
    /// warning.
    CurveStandstill,
    /// A curve whose effective duty at the critical temperature `celsius`
    /// is `found`, below the `minimum` for its kind of sensor - `what` is
    /// `drive`, `graphics`, `board` or `custom`, and `limit` is `device`
    /// where the temperature is the one the device reports and `assumed`
    /// where it is the fixed one (ADR-0109). A warning, and only for a
    /// sensor no emergency rule watches - neither the processor's nor a
    /// graphics card's or a drive's own (ADR-0253; decided on 2026-11-21).
    CurveTooLowHot,
    /// A duty of nought set by hand for an output that is not a pump
    /// (ADR-0253): it stands still whatever the temperatures, and only an
    /// emergency rule takes it up. A warning.
    ManualZero,
    /// A curve "Fest" at nought (ADR-0253): every output that follows it
    /// stands still whatever the temperatures. A warning.
    CurveFlatZero,
    /// An offset of `offset` points that takes `curve` - by its name as for
    /// [`IssueCode::MixCycle`] - from `asked` to nought at `celsius`
    /// (ADR-0253): the critical temperature of ADR-0109's check, or the
    /// entry of the processor's emergency rule for a curve on its
    /// temperature - `limit` says which, `device`, `assumed` or `rule`. A
    /// warning.
    OffsetZeroHot,
    /// An offset of `offset` points that takes the curve "Fest" `curve` (by
    /// its name), above nought by itself, to nought (decided on 2026-11-21):
    /// the output stands still whatever the temperatures, and only an
    /// emergency rule takes it up. A warning.
    OffsetZeroFlat,
    /// An offset of `offset` points that takes a duty of `percent` set by
    /// hand, above nought by itself, to nought (decided on 2026-11-21): the
    /// output stands still whatever the temperatures, and only an emergency
    /// rule takes it up. A warning.
    OffsetZeroManual,
    /// An operator that is not a SID, as `BUILTIN\Users` for
    /// `S-1-5-32-545` (ADR-0006): `id`.
    ///
    /// Its own code rather than a malformed identifier's: an identifier's
    /// rules (lower case, slashes) are not a SID's.
    SidMalformed,
    /// A program's identifier, or one of its sensors', that is not one to
    /// [`crate::MAX_EXTERNAL_ID`] lower case letters, digits and `-`
    /// (ADR-0214).
    ///
    /// Its own code rather than a curve's malformed identifier's: those may
    /// hold `.`, `_` and `/`, and the window says which characters are
    /// allowed.
    ExternalIdMalformed,
    /// A file that does not say which version it is.
    VersionMissing,
    /// A document that is not the shape of a configuration at all; the
    /// parser's words are the message.
    Malformed,
    /// A file whose devices are all strangers to this machine: `count`. A
    /// warning, said by the service.
    ForeignHardware,
    /// A file exported on another mainboard than this machine's (ADR-0228):
    /// `maker` and `product` of the board it names. A warning, said by the
    /// service.
    ForeignBoard,
    /// A stored file - the configuration or a saved copy of it - that cannot
    /// be used as a whole; the reason is the message. Said by the service.
    FileUnusable,
    /// A reference to a file sensor, `file/<name>`, which HardwareCockpit no longer
    /// reads (ADR-0224): `id`. A warning - the reference has no reading, as a
    /// sensor this machine does not have, and an output following it goes to
    /// its error behaviour (ADR-0025).
    FileSensorGone,
}

impl IssueCode {
    /// Every code, for the tests that hold the findings to their keys.
    pub const ALL: [Self; 54] = [
        Self::OutOfRange,
        Self::AboveZero,
        Self::TooLarge,
        Self::BelowControlMinimum,
        Self::TooMany,
        Self::TooFew,
        Self::Empty,
        Self::TooLong,
        Self::IdMalformed,
        Self::CustomIdMalformed,
        Self::HardwareIdTooShort,
        Self::HardwareIdEmptySegment,
        Self::HardwareIdBadCharacter,
        Self::DuplicateId,
        Self::UnknownReference,
        Self::CustomSensorCycle,
        Self::MixCycle,
        Self::MixTooDeep,
        Self::SyncRing,
        Self::MixInputRpm,
        Self::OtherProfile,
        Self::RpmNeedsCalibration,
        Self::NotATemperature,
        Self::PointsShareTemperature,
        Self::TriggerGap,
        Self::LinearEnds,
        Self::AutoLimits,
        Self::StopAboveStart,
        Self::CalibrationSpeedRange,
        Self::CalibrationDutiesNotRising,
        Self::CalibrationSpeedsFall,
        Self::SlotTaken,
        Self::AnchoredTwice,
        Self::FingerprintMalformed,
        Self::PumpZeroRpm,
        Self::PumpRuledOut,
        Self::PumpNeedsMinimum,
        Self::PumpBelowFloor,
        Self::CurveFalls,
        Self::CurveStandstill,
        Self::CurveTooLowHot,
        Self::ManualZero,
        Self::CurveFlatZero,
        Self::OffsetZeroHot,
        Self::OffsetZeroFlat,
        Self::OffsetZeroManual,
        Self::SidMalformed,
        Self::ExternalIdMalformed,
        Self::VersionMissing,
        Self::Malformed,
        Self::ForeignHardware,
        Self::ForeignBoard,
        Self::FileUnusable,
        Self::FileSensorGone,
    ];

    /// The name on the wire - the same as serde writes, which a test checks.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OutOfRange => "out_of_range",
            Self::AboveZero => "above_zero",
            Self::TooLarge => "too_large",
            Self::BelowControlMinimum => "below_control_minimum",
            Self::TooMany => "too_many",
            Self::TooFew => "too_few",
            Self::Empty => "empty",
            Self::TooLong => "too_long",
            Self::IdMalformed => "id_malformed",
            Self::CustomIdMalformed => "custom_id_malformed",
            Self::HardwareIdTooShort => "hardware_id_too_short",
            Self::HardwareIdEmptySegment => "hardware_id_empty_segment",
            Self::HardwareIdBadCharacter => "hardware_id_bad_character",
            Self::DuplicateId => "duplicate_id",
            Self::UnknownReference => "unknown_reference",
            Self::CustomSensorCycle => "custom_sensor_cycle",
            Self::MixCycle => "mix_cycle",
            Self::MixTooDeep => "mix_too_deep",
            Self::SyncRing => "sync_ring",
            Self::MixInputRpm => "mix_input_rpm",
            Self::OtherProfile => "other_profile",
            Self::RpmNeedsCalibration => "rpm_needs_calibration",
            Self::NotATemperature => "not_a_temperature",
            Self::PointsShareTemperature => "points_share_temperature",
            Self::TriggerGap => "trigger_gap",
            Self::LinearEnds => "linear_ends",
            Self::AutoLimits => "auto_limits",
            Self::StopAboveStart => "stop_above_start",
            Self::CalibrationSpeedRange => "calibration_speed_range",
            Self::CalibrationDutiesNotRising => "calibration_duties_not_rising",
            Self::CalibrationSpeedsFall => "calibration_speeds_fall",
            Self::SlotTaken => "slot_taken",
            Self::AnchoredTwice => "anchored_twice",
            Self::FingerprintMalformed => "fingerprint_malformed",
            Self::PumpZeroRpm => "pump_zero_rpm",
            Self::PumpRuledOut => "pump_ruled_out",
            Self::PumpNeedsMinimum => "pump_needs_minimum",
            Self::PumpBelowFloor => "pump_below_floor",
            Self::CurveFalls => "curve_falls",
            Self::CurveStandstill => "curve_standstill",
            Self::CurveTooLowHot => "curve_too_low_hot",
            Self::ManualZero => "manual_zero",
            Self::CurveFlatZero => "curve_flat_zero",
            Self::OffsetZeroHot => "offset_zero_hot",
            Self::OffsetZeroFlat => "offset_zero_flat",
            Self::OffsetZeroManual => "offset_zero_manual",
            Self::SidMalformed => "sid_malformed",
            Self::ExternalIdMalformed => "external_id_malformed",
            Self::VersionMissing => "version_missing",
            Self::Malformed => "malformed",
            Self::ForeignHardware => "foreign_hardware",
            Self::ForeignBoard => "foreign_board",
            Self::FileUnusable => "file_unusable",
            Self::FileSensorGone => "file_sensor_gone",
        }
    }

    /// The parameters every finding of this code carries, no more and no
    /// fewer.
    ///
    /// `what` names the kind of thing in English (`curve`, `points`,
    /// `identifier`, `drive` ...), `unit` how a number is measured
    /// (`percent`, `rpm`, `celsius`, `kelvin`, `seconds`, `milliseconds`,
    /// `minutes`, `percent_per_second`, `rpm_per_second`, `factor`, `none`);
    /// an interface translates both and shows one it does not know as it
    /// came.
    pub const fn keys(self) -> &'static [&'static str] {
        match self {
            Self::OutOfRange => &["found", "max", "min", "unit"],
            Self::AboveZero | Self::TooLarge => &["found", "max", "unit"],
            Self::BelowControlMinimum => &["found", "minimum"],
            Self::TooMany => &["found", "max", "what"],
            Self::TooFew => &["min", "what"],
            Self::Empty | Self::AnchoredTwice => &["what"],
            Self::TooLong => &["max", "what"],
            Self::HardwareIdTooShort
            | Self::HardwareIdEmptySegment
            | Self::DuplicateId
            | Self::UnknownReference => &["id", "what"],
            Self::HardwareIdBadCharacter => &["character", "id", "what"],
            Self::CustomSensorCycle
            | Self::MixCycle
            | Self::SyncRing
            | Self::MixInputRpm
            | Self::NotATemperature
            | Self::SidMalformed
            | Self::FileSensorGone => &["id"],
            Self::MixTooDeep => &["found", "id", "max"],
            Self::RpmNeedsCalibration => &["control", "curve"],
            Self::OtherProfile => &["id", "profile"],
            Self::SlotTaken => &["slot", "what"],
            Self::FingerprintMalformed => &["found", "length"],
            Self::PumpBelowFloor => &["floor", "found"],
            Self::CurveFalls => &["cooler", "hotter", "unit"],
            Self::CurveStandstill => &["celsius"],
            Self::CurveTooLowHot => &["celsius", "found", "limit", "minimum", "what"],
            Self::OffsetZeroHot => &["asked", "celsius", "curve", "limit", "offset"],
            Self::OffsetZeroFlat => &["curve", "offset"],
            Self::OffsetZeroManual => &["offset", "percent"],
            Self::ForeignHardware => &["count"],
            Self::ForeignBoard => &["maker", "product"],
            Self::IdMalformed
            | Self::CustomIdMalformed
            | Self::PointsShareTemperature
            | Self::TriggerGap
            | Self::LinearEnds
            | Self::AutoLimits
            | Self::StopAboveStart
            | Self::CalibrationSpeedRange
            | Self::CalibrationDutiesNotRising
            | Self::CalibrationSpeedsFall
            | Self::PumpZeroRpm
            | Self::PumpRuledOut
            | Self::PumpNeedsMinimum
            | Self::ManualZero
            | Self::CurveFlatZero
            | Self::ExternalIdMalformed
            | Self::VersionMissing
            | Self::Malformed
            | Self::FileUnusable => &[],
        }
    }
}

impl fmt::Display for IssueCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// One parameter of a finding: a number or a word.
///
/// A number is written as JSON writes it; a word is an identifier, a name
/// from the file, or one of the closed English words of [`IssueCode::keys`].
/// A number that is not finite travels as its word (`NaN`, `inf`), because
/// JSON has no such number and would write `null`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(untagged)]
pub enum IssueParam {
    /// A count, a limit, or the number that was found.
    Number(f64),
    /// Everything else.
    Text(String),
}

/// Equal by the bits of the number, so that an issue can be `Eq` as it was
/// before it had parameters; no NaN is ever stored as a number.
impl PartialEq for IssueParam {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Number(left), Self::Number(right)) => left.total_cmp(right).is_eq(),
            (Self::Text(left), Self::Text(right)) => left == right,
            _ => false,
        }
    }
}

impl Eq for IssueParam {}

impl From<f32> for IssueParam {
    /// Through its shortest decimal, so that `0.1` is sent as `0.1` and not
    /// as the `0.10000000149011612` a widening would make of it.
    fn from(value: f32) -> Self {
        let said = value.to_string();
        match said.parse::<f64>() {
            Ok(number) if number.is_finite() => Self::Number(number),
            _ => Self::Text(said),
        }
    }
}

impl From<u32> for IssueParam {
    fn from(value: u32) -> Self {
        Self::Number(f64::from(value))
    }
}

impl From<usize> for IssueParam {
    #[expect(
        clippy::cast_precision_loss,
        reason = "a count in a file that is bounded to a few megabytes"
    )]
    fn from(value: usize) -> Self {
        Self::Number(value as f64)
    }
}

impl From<&str> for IssueParam {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for IssueParam {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<char> for IssueParam {
    fn from(value: char) -> Self {
        Self::Text(value.to_string())
    }
}

/// How a number in a finding is measured, as `unit` says it.
#[derive(Debug, Clone, Copy)]
enum Unit {
    Percent,
    Rpm,
    Celsius,
    Kelvin,
    Seconds,
    Milliseconds,
    Minutes,
    PercentPerSecond,
    RpmPerSecond,
    Factor,
    None,
}

impl From<Unit> for IssueParam {
    fn from(unit: Unit) -> Self {
        Self::from(match unit {
            Unit::Percent => "percent",
            Unit::Rpm => "rpm",
            Unit::Celsius => "celsius",
            Unit::Kelvin => "kelvin",
            Unit::Seconds => "seconds",
            Unit::Milliseconds => "milliseconds",
            Unit::Minutes => "minutes",
            Unit::PercentPerSecond => "percent_per_second",
            Unit::RpmPerSecond => "rpm_per_second",
            Unit::Factor => "factor",
            Unit::None => "none",
        })
    }
}

impl From<Output> for Unit {
    fn from(output: Output) -> Self {
        match output {
            Output::Percent => Self::Percent,
            Output::Rpm => Self::Rpm,
        }
    }
}

/// One thing wrong with a configuration.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Issue {
    /// Where it is, in the shape a reader can find in the file.
    ///
    /// For example `curves[2].points[3]` or
    /// `profiles[0].assignments[lpc/nct6798d/control/2]`.
    pub path: String,
    /// What is wrong, in English - it travels in a protocol and lands in logs.
    pub message: String,
    /// Whether this refuses the document or only asks about it.
    ///
    /// Absent means [`Level::Deny`], so a document checked by a build that
    /// knew no levels reads the way it always did.
    #[serde(default, skip_serializing_if = "Level::is_deny")]
    pub level: Level,
    /// A language-neutral name for this finding - one of [`IssueCode`].
    ///
    /// [`Issue::message`] is English prose: it lands in logs and in bug
    /// reports, and it says the numbers of this particular document. What an
    /// interface shows a person is German, and it must not be reached by
    /// matching on English words (AGENTS.md, "Language"). So every finding this
    /// crate and the service make carries a code, and the numbers and names its
    /// sentence needs in [`Issue::params`].
    ///
    /// A string rather than [`IssueCode`], and optional, for the reader on
    /// the other side (ADR-0086): an issue from a build that knew no codes
    /// has none, and one from a newer build may have a code this one does
    /// not know. Either reads as an issue without a code, and an interface
    /// shows its message as it came.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// What the sentence of [`Issue::code`] needs: the numbers, names and
    /// closed words [`IssueCode::keys`] lists for it.
    ///
    /// Absent reads as empty, and empty is not written, so an issue from a
    /// build that knew no parameters reads the way it always did.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, IssueParam>,
}

impl Issue {
    /// A finding that refuses the document, without parameters yet.
    pub fn deny(path: impl Into<String>, code: IssueCode, message: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            message: message.into(),
            level: Level::Deny,
            code: Some(code.as_str().to_owned()),
            params: BTreeMap::new(),
        }
    }

    /// A finding that only asks (ADR-0039), without parameters yet.
    pub fn warning(path: impl Into<String>, code: IssueCode, message: impl Into<String>) -> Self {
        Self {
            level: Level::Warn,
            ..Self::deny(path, code, message)
        }
    }

    /// The same finding with one more parameter.
    #[must_use]
    pub fn with(mut self, key: &str, value: impl Into<IssueParam>) -> Self {
        self.params.insert(key.to_owned(), value.into());
        self
    }
}

impl Level {
    /// Whether this is the level everything used to have.
    ///
    /// Takes the reference `skip_serializing_if` hands it: a document
    /// without levels is a document of refusals, and writing them out
    /// would be noise in every file a bug report carries.
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's skip_serializing_if hands the field by reference"
    )]
    fn is_deny(&self) -> bool {
        matches!(self, Self::Deny)
    }
}

impl Issue {
    /// Whether this one refuses the document.
    pub fn denies(&self) -> bool {
        self.level == Level::Deny
    }
}

/// Whether anything in this report refuses the document.
///
/// The one question every caller of [`check`] asks, in one place, so that
/// nobody has to remember that an empty report and a report of warnings
/// are both fit to store.
pub fn refused(issues: &[Issue]) -> bool {
    issues.iter().any(Issue::denies)
}

impl fmt::Display for Issue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.path, self.message)
    }
}

/// Collects issues while walking a configuration.
struct Report(Vec<Issue>);

/// The parameters of one finding, as the call site writes them.
type Params<const N: usize> = [(&'static str, IssueParam); N];

impl Report {
    /// Says something that refuses the document.
    fn say<const N: usize>(
        &mut self,
        path: impl Into<String>,
        code: IssueCode,
        params: Params<N>,
        message: impl Into<String>,
    ) {
        self.push(Issue::deny(path, code, message), params);
    }

    /// Says something that does not refuse the document (ADR-0039).
    fn warn<const N: usize>(
        &mut self,
        path: impl Into<String>,
        code: IssueCode,
        params: Params<N>,
        message: impl Into<String>,
    ) {
        self.push(Issue::warning(path, code, message), params);
    }

    /// The findings, in the order they were made.
    ///
    /// In this crate's own tests every finding is first held to its code's
    /// keys, so that each test that checks a broken document checks that as
    /// well.
    fn finish(self) -> Vec<Issue> {
        #[cfg(test)]
        tests::hold_to_their_keys(&self.0);
        self.0
    }

    fn push<const N: usize>(&mut self, issue: Issue, params: Params<N>) {
        let issue = params
            .into_iter()
            .fold(issue, |issue, (key, value)| issue.with(key, value));
        self.0.push(issue);
    }

    /// A number outside an inclusive range ([`IssueCode::OutOfRange`]).
    fn out_of_range(
        &mut self,
        path: impl Into<String>,
        (min, max): (f32, f32),
        found: f32,
        unit: Unit,
        message: impl Into<String>,
    ) {
        self.say(
            path,
            IssueCode::OutOfRange,
            [
                ("min", min.into()),
                ("max", max.into()),
                ("found", found.into()),
                ("unit", unit.into()),
            ],
            message,
        );
    }

    /// A number that must be above nought and at most `max`
    /// ([`IssueCode::AboveZero`]).
    fn above_zero(
        &mut self,
        path: impl Into<String>,
        max: f32,
        found: f32,
        unit: Unit,
        message: impl Into<String>,
    ) {
        self.say(
            path,
            IssueCode::AboveZero,
            [
                ("max", max.into()),
                ("found", found.into()),
                ("unit", unit.into()),
            ],
            message,
        );
    }

    /// More of something than a file may hold ([`IssueCode::TooMany`]).
    fn too_many(&mut self, path: impl Into<String>, what: &str, max: usize, found: usize) {
        self.say(
            path,
            IssueCode::TooMany,
            [
                ("what", what.into()),
                ("max", max.into()),
                ("found", found.into()),
            ],
            // The English names the things as the parameter does, with the
            // underscore read as a space: "custom sensors", "points".
            format!("at most {max} {}, found {found}", what.replace('_', " ")),
        );
    }

    /// Fewer of something than it takes ([`IssueCode::TooFew`]).
    fn too_few(&mut self, path: impl Into<String>, what: &str, min: usize, message: &str) {
        self.say(
            path,
            IssueCode::TooFew,
            [("what", what.into()), ("min", min.into())],
            message,
        );
    }

    /// Checks one number that is meant to be a percentage.
    fn percent(&mut self, path: impl Into<String>, value: f32) {
        if !value.is_finite() || !(0.0..=100.0).contains(&value) {
            self.out_of_range(
                path,
                (0.0, 100.0),
                value,
                Unit::Percent,
                format!("must be between 0 and 100, found {value}"),
            );
        }
    }

    /// Checks one number that a curve holds as its output.
    ///
    /// Which range is right depends on what the curve says its numbers mean:
    /// a duty is a percentage, a speed is a few thousand (F-017).
    fn output(&mut self, path: impl Into<String>, value: f32, output: Output) {
        match output {
            Output::Percent => self.percent(path, value),
            Output::Rpm => {
                if !value.is_finite() || !(0.0..=MAX_RPM).contains(&value) {
                    self.out_of_range(
                        path,
                        (0.0, MAX_RPM),
                        value,
                        Unit::Rpm,
                        format!("must be between 0 and {MAX_RPM} rpm, found {value}"),
                    );
                }
            }
        }
    }

    /// Checks one number that is meant to be a temperature.
    fn celsius(&mut self, path: impl Into<String>, value: f32) {
        if !value.is_finite() || !(MIN_CELSIUS..=MAX_CELSIUS).contains(&value) {
            self.out_of_range(
                path,
                (MIN_CELSIUS, MAX_CELSIUS),
                value,
                Unit::Celsius,
                format!("must be between {MIN_CELSIUS} and {MAX_CELSIUS} degrees, found {value}"),
            );
        }
    }

    /// Checks an identifier or a display name; `what` is `identifier` or
    /// `name`.
    fn text(&mut self, path: impl Into<String>, value: &str, what: &str) {
        if value.is_empty() {
            self.say(
                path,
                IssueCode::Empty,
                [("what", what.into())],
                format!("{what} must not be empty"),
            );
        } else if value.chars().count() > MAX_NAME {
            self.say(
                path,
                IssueCode::TooLong,
                [("what", what.into()), ("max", MAX_NAME.into())],
                format!("{what} must be at most {MAX_NAME} characters"),
            );
        }
    }
}

/// Whether an identifier has the documented shape (`data-model.md`, 1).
///
/// Lower case letters, digits, `.`, `_`, `-`, separated by `/`. Checked rather
/// than resolved: a configuration may well name hardware that is not in this
/// machine today - a card that was taken out keeps its settings until somebody
/// removes them - so the shape is all this crate can honestly say about it.
pub fn well_formed_id(id: &str) -> bool {
    if id.is_empty() || id.chars().count() > MAX_NAME {
        return false;
    }
    if id.starts_with('/') || id.ends_with('/') || id.contains("//") {
        return false;
    }
    id.chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-' | '/'))
}

/// What is wrong with the shape of a hardware identifier - a sensor's or a
/// control's, `lpc/nct6798d/fan/2`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathProblem {
    /// Fewer than two segments.
    TooShort,
    /// A segment is empty: a double slash, or one at either end.
    EmptySegment,
    /// A character outside `a-z`, `0-9`, `.`, `_` and `-`.
    BadCharacter(char),
}

impl fmt::Display for PathProblem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort => {
                formatter.write_str("it needs at least two segments, e.g. `lpc/nct6798d/fan/2`")
            }
            Self::EmptySegment => formatter.write_str("it has an empty segment"),
            Self::BadCharacter(c) => write!(
                formatter,
                "it contains `{c}`; allowed are a-z, 0-9, `.`, `_`, `-`"
            ),
        }
    }
}

/// The one rule for a sensor's or a control's identifier.
///
/// `hwcockpit_engine`'s `SensorId` and `ControlId` are built by it, and a
/// configuration is checked by it, so that a file that passes the check
/// cannot name a sensor the engine then refuses. It used to be two rules: a
/// file could name a sensor `cpu`, one segment, and the engine refused it
/// later with a message about something else. Curves and profiles are named
/// by [`well_formed_id`], where one segment is the ordinary case. No length
/// limit here - hardware names what it has; the file's own bound is applied
/// where a file is checked.
pub fn path_problem(id: &str) -> Option<PathProblem> {
    let mut segments = 0;
    for segment in id.split('/') {
        if segment.is_empty() {
            return Some(PathProblem::EmptySegment);
        }
        if let Some(bad) = segment.chars().find(|c| {
            !(c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
        }) {
            return Some(PathProblem::BadCharacter(bad));
        }
        segments += 1;
    }
    (segments < 2).then_some(PathProblem::TooShort)
}

/// Checks a configuration and reports everything wrong with it.
///
/// An empty list means it can be stored and applied.
///
/// # Examples
///
/// ```
/// use hwcockpit_config::{Config, check};
///
/// let mut config = Config::default();
/// assert!(check(&config).is_empty());
///
/// config.general.cycle_ms = 5;
/// let issues = check(&config);
/// assert_eq!(issues[0].path, "general.cycle_ms");
/// ```
pub fn check(config: &Config) -> Vec<Issue> {
    let mut report = Report(Vec::new());

    // The counts first, and nothing else where one is past its limit: the file
    // is refused for it either way, any reader may ask for this check, and
    // every pass below does work - and finds things - by the entry. A million
    // operators gave a million findings and 127 MB of answer; the limits that
    // were reported went on being walked past.
    if over_limits(&mut report, config) {
        return report.finish();
    }

    general(&mut report, config);
    safety(&mut report, config);
    security(&mut report, config);
    api_clients(&mut report, config);
    let custom = sensors(&mut report, config);
    let known = curves(&mut report, config);
    followed(&mut report, config, &custom);
    controls(&mut report, config);
    profiles(&mut report, config, &known);
    pumps(&mut report, config);
    // An offset that takes a curve "Fest" to nought, or a duty set by hand:
    // the curve or the duty, the assignments and the output's parameters
    // together, and no machine.
    heat::offset_on_flat(&mut report, config);
    heat::offset_on_manual(&mut report, config);
    // Last, because it needs both the curves and the assignments: a ring of
    // sync curves only exists through a profile.
    sync_rings(&mut report, config);

    report.finish()
}

/// Whether a top-level list of `config` is past its limit - what [`check`]
/// refuses the file for and nothing else.
pub(crate) fn past_a_limit(config: &Config) -> bool {
    over_limits(&mut Report(Vec::new()), config)
}

/// Reports every top-level list past its limit, and whether there was one.
///
/// The same findings the passes make - `too_many` at the same path - so a
/// file refused here reads as it did; only what came after them is left out.
/// Linear in the lists' lengths and nothing more.
fn over_limits(report: &mut Report, config: &Config) -> bool {
    let counted = [
        (
            "security.operators",
            "operators",
            crate::MAX_OPERATORS,
            config.security.operators.len(),
        ),
        (
            "sensors.overview",
            "sensors",
            MAX_OVERVIEW_SENSORS,
            config.sensors.overview.as_ref().map_or(0, Vec::len),
        ),
        (
            "sensors.names",
            "names",
            MAX_SENSOR_NAMES,
            config.sensors.names.len(),
        ),
        (
            "sensors.custom",
            "custom_sensors",
            MAX_CUSTOM_SENSORS,
            config.sensors.custom.len(),
        ),
        ("curves", "curves", MAX_CURVES, config.curves.len()),
        ("controls", "controls", MAX_CONTROLS, config.controls.len()),
        ("profiles", "profiles", MAX_PROFILES, config.profiles.len()),
        (
            "api_clients",
            "programs",
            crate::MAX_API_CLIENTS,
            config.api_clients.len(),
        ),
    ];
    let mut over = false;
    for (path, what, max, found) in counted {
        if found > max {
            report.too_many(path, what, max, found);
            over = true;
        }
    }
    // A program's sensors are a list one level down, as long as anybody
    // makes it; walked only where the programs themselves are within their
    // limit, so that this stays linear in what was sent.
    if config.api_clients.len() <= crate::MAX_API_CLIENTS {
        for (index, client) in config.api_clients.iter().enumerate() {
            let found = client.sensors.len();
            if found > crate::MAX_EXTERNAL_SENSORS {
                report.too_many(
                    format!("api_clients[{index}].sensors"),
                    "sensors",
                    crate::MAX_EXTERNAL_SENSORS,
                    found,
                );
                over = true;
            }
        }
    }
    over
}

/// Checks the places the devices hold (ADR-0033; ADR-0035), as the service
/// keeps them in `state\places.json` (ADR-0228) and as a configuration from
/// before ADR-0228 held them.
///
/// Written by the service rather than by a person, which is exactly why they
/// are checked: a file edited by hand, or one carried over from another
/// machine, must not be able to give two devices the same place or one
/// device two places. Either would put a curve on a device nobody chose.
#[must_use]
pub fn check_places(places: &Places) -> Vec<Issue> {
    let mut report = Report(Vec::new());
    anchors(&mut report, &places.drives, "drives", "drive");
    anchors(&mut report, &places.networks, "networks", "interface");
    anchors(&mut report, &places.gpu_intel, "gpu_intel", "adapter");
    anchors(&mut report, &places.gpu_nvidia, "gpu_nvidia", "card");
    anchors(&mut report, &places.gpu_amd, "gpu_amd", "card");
    report.finish()
}

/// One class's places, for [`check_places`].
///
/// Both sections are the same list of the same type, so they are read by
/// the same pass; `section` and `thing` are only what the complaint calls
/// them, and a complaint that names the wrong section helps nobody.
fn anchors(report: &mut Report, held: &[Anchor], section: &str, thing: &str) {
    // Sets rather than lists: the places only ever grow (see `MAX_SLOT`), and
    // a list searched once per entry is a square of a number nobody bounds.
    let mut slots: BTreeSet<u32> = BTreeSet::new();
    let mut marks: BTreeSet<&str> = BTreeSet::new();
    for (index, anchor) in held.iter().enumerate() {
        let at = format!("{section}[{index}]");
        if anchor.slot > MAX_SLOT {
            report.say(
                format!("{at}.slot"),
                IssueCode::TooLarge,
                [
                    ("max", MAX_SLOT.into()),
                    ("found", anchor.slot.into()),
                    ("unit", Unit::None.into()),
                ],
                format!("must be at most {MAX_SLOT}, found {}", anchor.slot),
            );
        }
        if !slots.insert(anchor.slot) {
            report.say(
                format!("{at}.slot"),
                IssueCode::SlotTaken,
                [("what", thing.into()), ("slot", anchor.slot.into())],
                format!("{} is already held by another {thing}", anchor.slot),
            );
        }

        if !marks.insert(&anchor.fingerprint) {
            report.say(
                format!("{at}.fingerprint"),
                IssueCode::AnchoredTwice,
                [("what", thing.into())],
                format!("the same {thing} cannot hold two places"),
            );
        }

        // The shape the service writes: sixteen lower-case hex characters.
        // Anything else was not made by a `fingerprint()`, and a place held
        // by something that recognises no device is a place lost.
        if anchor.fingerprint.len() != FINGERPRINT
            || !anchor
                .fingerprint
                .chars()
                .all(|character| character.is_ascii_hexdigit() && !character.is_ascii_uppercase())
        {
            report.say(
                format!("{at}.fingerprint"),
                IssueCode::FingerprintMalformed,
                [
                    ("length", FINGERPRINT.into()),
                    ("found", anchor.fingerprint.as_str().into()),
                ],
                format!(
                    "must be {FINGERPRINT} lower-case hex characters, found {:?}",
                    anchor.fingerprint
                ),
            );
        }
    }
}

/// How long a digest is (`hwcockpit_hw::storage`, `hwcockpit_hw::network`).
const FINGERPRINT: usize = 16;

/// The settings of the control loop itself.
fn general(report: &mut Report, config: &Config) {
    if !(100..=10_000).contains(&config.general.cycle_ms) {
        report.say(
            "general.cycle_ms",
            IssueCode::OutOfRange,
            [
                ("min", 100_u32.into()),
                ("max", 10_000_u32.into()),
                ("found", config.general.cycle_ms.into()),
                ("unit", Unit::Milliseconds.into()),
            ],
            format!(
                "must be between 100 and 10000, found {}",
                config.general.cycle_ms
            ),
        );
    }
    if config.general.history_minutes > 24 * 60 {
        report.say(
            "general.history_minutes",
            IssueCode::TooLarge,
            [
                ("max", 1440_u32.into()),
                ("found", config.general.history_minutes.into()),
                ("unit", Unit::Minutes.into()),
            ],
            format!(
                "must be at most 1440, found {}",
                config.general.history_minutes
            ),
        );
    }
}

/// What somebody set about the emergency rule (ADR-0142).
///
/// The exit's distance and the hold, which have bounds a file can be held
/// to. **Not the entry:** its upper bound is the limit the processor reports,
/// which only a machine knows - the service checks the entry, both ends of
/// it, when the section is stored and again when it arms the rule
/// (`crates/hwcockpitd/src/emergency.rs`).
fn safety(report: &mut Report, config: &Config) {
    let Some(set) = config.safety.emergency else {
        return;
    };
    if !(crate::EMERGENCY_EXIT_BELOW_MIN..=crate::EMERGENCY_EXIT_BELOW_MAX)
        .contains(&set.exit_below_kelvin)
    {
        report.say(
            "safety.emergency.exit_below_kelvin",
            IssueCode::OutOfRange,
            [
                ("min", crate::EMERGENCY_EXIT_BELOW_MIN.into()),
                ("max", crate::EMERGENCY_EXIT_BELOW_MAX.into()),
                ("found", set.exit_below_kelvin.into()),
                ("unit", Unit::Kelvin.into()),
            ],
            format!(
                "must be between {} and {}, found {}",
                crate::EMERGENCY_EXIT_BELOW_MIN,
                crate::EMERGENCY_EXIT_BELOW_MAX,
                set.exit_below_kelvin
            ),
        );
    }
    if !(0.0..=crate::EMERGENCY_HOLD_MAX).contains(&set.hold_s) {
        report.say(
            "safety.emergency.hold_s",
            IssueCode::OutOfRange,
            [
                ("min", 0.0_f32.into()),
                ("max", crate::EMERGENCY_HOLD_MAX.into()),
                ("found", set.hold_s.into()),
                ("unit", Unit::Seconds.into()),
            ],
            format!(
                "must be between 0 and {}, found {}",
                crate::EMERGENCY_HOLD_MAX,
                set.hold_s
            ),
        );
    }
}

/// Who may operate besides the administrators (ADR-0006): shapes only -
/// whether an account exists is the machine's to say, and a file may well
/// name one from a domain this machine cannot reach today, or one deleted
/// since, which then grants nothing.
fn security(report: &mut Report, config: &Config) {
    let operators = &config.security.operators;
    if operators.len() > crate::MAX_OPERATORS {
        report.too_many(
            "security.operators",
            "operators",
            crate::MAX_OPERATORS,
            operators.len(),
        );
        // Nothing more about a list that is refused anyway. A frame holds a
        // quarter of a million SIDs, any reader may ask for this check, and a
        // finding for each of them is work and an answer the size of what was
        // sent.
        return;
    }
    // Keyed the way `crate::Security::names_any` compares, trimmed and without
    // regard to case. It used to clone every name seen so far for each new
    // one: 40 000 SIDs took 77 s.
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for (index, operator) in operators.iter().enumerate() {
        let path = format!("security.operators[{index}]");
        if operator.trim().is_empty() {
            report.say(
                path,
                IssueCode::Empty,
                [("what", "account".into())],
                "account must not be empty",
            );
            continue;
        }
        if !crate::is_sid(operator) {
            // The text, cut to a name's length: it travels in the finding.
            let shown: String = operator.chars().take(MAX_NAME).collect();
            report.say(
                path,
                IssueCode::SidMalformed,
                [("id", shown.as_str().into())],
                format!("'{shown}' is not a SID, as S-1-5-21-…-1001"),
            );
            continue;
        }
        if !seen.insert(operator.trim().to_ascii_uppercase()) {
            report.say(
                path,
                IssueCode::DuplicateId,
                [("what", "account".into()), ("id", operator.as_str().into())],
                format!("'{operator}' is named twice"),
            );
        }
    }
}

/// The programs allowed to deliver sensors (ADR-0214): shapes only, as for
/// the operators - whether the account still exists is the machine's to say.
///
/// The counts are [`over_limits`]'s; what comes here is within them.
fn api_clients(report: &mut Report, config: &Config) {
    let mut programs: BTreeSet<&str> = BTreeSet::new();
    for (index, client) in config.api_clients.iter().enumerate() {
        let at = format!("api_clients[{index}]");
        if !crate::is_external_id(&client.id) {
            external_id_malformed(report, format!("{at}.id"), &client.id);
        } else if !programs.insert(&client.id) {
            // One program per identifier whatever the account: two would
            // stand under the same `ext/<program>/` and deliver into each
            // other's sensors.
            report.say(
                format!("{at}.id"),
                IssueCode::DuplicateId,
                [
                    ("what", "program".into()),
                    ("id", client.id.as_str().into()),
                ],
                format!("another program is already called {}", client.id),
            );
        }
        report.text(format!("{at}.name"), &client.name, "name");
        if client.account.trim().is_empty() {
            report.say(
                format!("{at}.account"),
                IssueCode::Empty,
                [("what", "account".into())],
                "account must not be empty",
            );
        } else if !crate::is_sid(&client.account) {
            let shown: String = client.account.chars().take(MAX_NAME).collect();
            report.say(
                format!("{at}.account"),
                IssueCode::SidMalformed,
                [("id", shown.as_str().into())],
                format!("'{shown}' is not a SID, as S-1-5-21-…-1001"),
            );
        }
        if !(crate::MIN_VALIDITY_S..=crate::MAX_VALIDITY_S).contains(&client.validity_s) {
            report.say(
                format!("{at}.validity_s"),
                IssueCode::OutOfRange,
                [
                    ("min", crate::MIN_VALIDITY_S.into()),
                    ("max", crate::MAX_VALIDITY_S.into()),
                    ("found", client.validity_s.into()),
                    ("unit", Unit::Seconds.into()),
                ],
                format!(
                    "must be between {} and {} seconds, found {}",
                    crate::MIN_VALIDITY_S,
                    crate::MAX_VALIDITY_S,
                    client.validity_s
                ),
            );
        }
        let mut sensors: BTreeSet<&str> = BTreeSet::new();
        for (number, sensor) in client.sensors.iter().enumerate() {
            let place = format!("{at}.sensors[{number}]");
            if !crate::is_external_id(&sensor.id) {
                external_id_malformed(report, format!("{place}.id"), &sensor.id);
            } else if !sensors.insert(&sensor.id) {
                report.say(
                    format!("{place}.id"),
                    IssueCode::DuplicateId,
                    [
                        ("what", "external_sensor".into()),
                        ("id", sensor.id.as_str().into()),
                    ],
                    format!("the program already has a sensor called {}", sensor.id),
                );
            }
            report.text(format!("{place}.name"), &sensor.name, "name");
        }
    }
}

/// A program's or a sensor's identifier that is not the shape
/// [`crate::is_external_id`] wants.
fn external_id_malformed(report: &mut Report, path: String, id: &str) {
    let message = if id.is_empty() {
        "identifier must not be empty".to_owned()
    } else {
        format!(
            "identifier may hold only lower case letters, digits and -, at most {} characters",
            crate::MAX_EXTERNAL_ID
        )
    };
    report.say(path, IssueCode::ExternalIdMalformed, [], message);
}

/// The overview's choice and the names given to sensors (ADR-0159): shapes
/// only - whether a sensor exists is the machine's to say, and a choice that
/// names one gone is shown without it.
fn chosen_and_named(report: &mut Report, config: &Config) {
    if let Some(overview) = &config.sensors.overview {
        if overview.len() > MAX_OVERVIEW_SENSORS {
            report.too_many(
                "sensors.overview",
                "sensors",
                MAX_OVERVIEW_SENSORS,
                overview.len(),
            );
        }
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for (index, id) in overview.iter().enumerate() {
            let at = format!("sensors.overview[{index}]");
            sensor_id(report, &at, id);
            if !seen.insert(id) {
                report.say(
                    at,
                    IssueCode::DuplicateId,
                    [("what", "sensor".into()), ("id", id.as_str().into())],
                    format!("{id} is chosen twice"),
                );
            }
        }
    }

    let names = &config.sensors.names;
    if names.len() > MAX_SENSOR_NAMES {
        report.too_many("sensors.names", "names", MAX_SENSOR_NAMES, names.len());
    }
    for (id, name) in names {
        let at = format!("sensors.names.{id}");
        sensor_id(report, &at, id);
        report.text(at, name, "name");
    }
}

/// The custom sensors, and what they refer to (ADR-0022). Returns the
/// identifiers that exist.
fn sensors(report: &mut Report, config: &Config) -> BTreeSet<String> {
    chosen_and_named(report, config);
    let custom = &config.sensors.custom;
    if custom.len() > MAX_CUSTOM_SENSORS {
        report.too_many(
            "sensors.custom",
            "custom_sensors",
            MAX_CUSTOM_SENSORS,
            custom.len(),
        );
    }

    let mut known: BTreeSet<String> = BTreeSet::new();
    for (index, sensor) in custom.iter().enumerate() {
        let at = format!("sensors.custom[{index}]");
        let id = sensor.id();
        report.text(format!("{at}.id"), id, "identifier");
        let custom_shaped = well_formed_id(id) && is_custom(id);
        if !id.is_empty() && !custom_shaped {
            report.say(
                format!("{at}.id"),
                IssueCode::CustomIdMalformed,
                [],
                "identifier must begin with custom/ and hold only lower case letters, digits, . _ - and /",
            );
        }
        report.text(format!("{at}.name"), sensor.name(), "name");
        if !known.insert(id.to_owned()) {
            report.say(
                format!("{at}.id"),
                IssueCode::DuplicateId,
                [("what", "custom_sensor".into()), ("id", id.into())],
                format!("another custom sensor is already called {id}"),
            );
        }
        one_custom(report, &at, sensor);
    }

    // Only once every identifier is known, because a sensor may be computed
    // from one that is written further down the file (ADR-0022).
    for (index, sensor) in custom.iter().enumerate() {
        let at = format!("sensors.custom[{index}]");
        for (slot, input) in sensor.inputs().into_iter().enumerate() {
            if is_custom(input) && !known.contains(input) {
                report.say(
                    input_path(&at, sensor, slot),
                    IssueCode::UnknownReference,
                    [("what", "custom_sensor".into()), ("id", input.into())],
                    format!("there is no custom sensor called {input}"),
                );
            }
        }
    }
    // The search follows one sensor to the next, and a file over the limit can
    // make that chain as long as it likes - a recursion that deep ends the
    // service rather than the check. The count is already said above, and it
    // is what has to be fixed first.
    if config.sensors.custom.len() <= MAX_CUSTOM_SENSORS {
        custom_cycles(report, config);
    }

    known
}

/// What is particular to one kind of custom sensor.
fn one_custom(report: &mut Report, at: &str, sensor: &CustomSensor) {
    for (slot, input) in sensor.inputs().into_iter().enumerate() {
        sensor_id(report, &input_path(at, sensor, slot), input);
    }
    match sensor {
        CustomSensor::TimeAverage { window_s, .. } => {
            if !window_s.is_finite() || !(MIN_WINDOW_S..=MAX_WINDOW_S).contains(window_s) {
                report.out_of_range(
                    format!("{at}.window_s"),
                    (MIN_WINDOW_S, MAX_WINDOW_S),
                    *window_s,
                    Unit::Seconds,
                    format!(
                        "must be between {MIN_WINDOW_S} and {MAX_WINDOW_S} seconds, found {window_s}"
                    ),
                );
            }
        }
        CustomSensor::Mix { sensors, .. } => {
            if sensors.len() < 2 {
                report.too_few(
                    format!("{at}.sensors"),
                    "sensors",
                    2,
                    "a mix needs at least two sensors to combine",
                );
            }
            if sensors.len() > MAX_MIX_INPUTS {
                report.too_many(
                    format!("{at}.sensors"),
                    "sensors",
                    MAX_MIX_INPUTS,
                    sensors.len(),
                );
            }
        }
        CustomSensor::Offset { offset, .. } => match *offset {
            SensorOffset::Absolute { celsius } => {
                if !celsius.is_finite()
                    || !(-MAX_OFFSET_CELSIUS..=MAX_OFFSET_CELSIUS).contains(&celsius)
                {
                    report.out_of_range(
                        format!("{at}.offset.celsius"),
                        (-MAX_OFFSET_CELSIUS, MAX_OFFSET_CELSIUS),
                        celsius,
                        Unit::Kelvin,
                        format!(
                            "must be between -{MAX_OFFSET_CELSIUS} and {MAX_OFFSET_CELSIUS}, found {celsius}"
                        ),
                    );
                }
            }
            SensorOffset::Proportional { factor } => {
                // Above nought: a factor of nought would make every
                // temperature zero, and a fan that follows it would think
                // the machine is cold whatever it does.
                if !factor.is_finite() || factor <= 0.0 || factor > MAX_SENSOR_FACTOR {
                    report.above_zero(
                        format!("{at}.offset.factor"),
                        MAX_SENSOR_FACTOR,
                        factor,
                        Unit::Factor,
                        format!("must be above 0 and at most {MAX_SENSOR_FACTOR}, found {factor}"),
                    );
                }
            }
        },
    }
}

/// Custom sensors over an input a machine reports as something other than a
/// temperature (ADR-0022).
///
/// This crate knows identifiers, not hardware, so the caller says what an
/// input is: `Some(true)` for a temperature, `Some(false)` for anything else,
/// `None` for a sensor the machine does not have. That last one is not
/// refused - hardware that is not there today may be back tomorrow, and the
/// engine leaves such a custom sensor without a value until then.
pub fn check_temperatures(
    config: &Config,
    is_temperature: impl Fn(&str) -> Option<bool>,
) -> Vec<Issue> {
    let mut report = Report(Vec::new());
    for (index, sensor) in config.sensors.custom.iter().enumerate() {
        let at = format!("sensors.custom[{index}]");
        for (slot, input) in sensor.inputs().into_iter().enumerate() {
            if is_temperature(input) == Some(false) {
                report.say(
                    input_path(&at, sensor, slot),
                    IssueCode::NotATemperature,
                    [("id", input.into())],
                    format!("{input} is not a temperature, and a custom sensor combines only temperatures"),
                );
            }
        }
    }
    report.finish()
}

/// Where the input in `slot` of a custom sensor is written in the file.
fn input_path(at: &str, sensor: &CustomSensor, slot: usize) -> String {
    match sensor {
        CustomSensor::Mix { .. } => format!("{at}.sensors[{slot}]"),
        CustomSensor::TimeAverage { .. } | CustomSensor::Offset { .. } => format!("{at}.sensor"),
    }
}

/// Custom sensors computed from themselves, directly or round a longer loop.
///
/// The engine computes them in the order they depend on each other, and a
/// loop has no such order - found before it is stored rather than after.
fn custom_cycles(report: &mut Report, config: &Config) {
    let inputs: BTreeMap<&str, &[String]> = config
        .sensors
        .custom
        .iter()
        .map(|sensor| match sensor {
            CustomSensor::TimeAverage { id, sensor, .. }
            | CustomSensor::Offset { id, sensor, .. } => {
                (id.as_str(), std::slice::from_ref(sensor))
            }
            CustomSensor::Mix { id, sensors, .. } => (id.as_str(), sensors.as_slice()),
        })
        .collect();

    let mut settled: BTreeSet<&str> = BTreeSet::new();
    let mut named: BTreeSet<String> = BTreeSet::new();
    for (index, sensor) in config.sensors.custom.iter().enumerate() {
        let mut path: Vec<&str> = Vec::new();
        if walks_in_a_circle(sensor.id(), &inputs, &mut settled, &mut path)
            && named.insert(sensor.id().to_owned())
        {
            report.say(
                format!("sensors.custom[{index}]"),
                IssueCode::CustomSensorCycle,
                [("id", sensor.id().into())],
                format!(
                    "{} is computed from itself, directly or through another custom sensor",
                    sensor.id()
                ),
            );
        }
    }
}

/// Curves that follow a custom sensor the file does not define.
///
/// A curve may follow hardware this machine does not have today - a card
/// taken out keeps its curves. A custom sensor is not hardware: it is defined
/// in this same file, and one that is not is a mistake in it.
fn followed(report: &mut Report, config: &Config, custom: &BTreeSet<String>) {
    for (index, curve) in config.curves.iter().enumerate() {
        if let Some(sensor) = curve.sensor()
            && is_custom(sensor)
            && !custom.contains(sensor)
        {
            report.say(
                format!("curves[{index}].sensor"),
                IssueCode::UnknownReference,
                [("what", "custom_sensor".into()), ("id", sensor.into())],
                format!("there is no custom sensor called {sensor}"),
            );
        }
    }
}

/// A thing of the file as a person knows it, for every finding that names a
/// curve, a profile or an output to a person (decided on 2026-11-21, for a
/// curve and then for a profile and an output): by its `name`, and by its
/// identifier only where the name is empty or blank - as the window names
/// the curves a draft changes (`unsaved_curves` in
/// `crates/hwcockpit-ui/src/curves/steps.rs`) and an output in a finding's
/// place (`thing_of` in `crates/hwcockpit-ui/src/words/issues.rs`). In the
/// parameter and, in quotation marks, in the English sentence alike.
///
/// Not where the identifier is what the finding is about: a curve or a
/// profile that does not exist ([`IssueCode::UnknownReference`]) has no
/// name, two under one identifier ([`IssueCode::DuplicateId`]) are told
/// apart by nothing else, and an identifier that is not well formed
/// ([`IssueCode::HardwareIdTooShort`] and its kin, [`IssueCode::IdMalformed`])
/// is wrong as written. A finding's path names a curve and a profile by
/// their places and an output by its identifier, as ever; nothing reads
/// these parameters to find what they name - the window files and places a
/// finding by its path, and the service compares a warning as a whole
/// (`Writable::brought` in `crates/hwcockpitd/src/settings.rs`).
fn by_name<'a>(name: &'a str, id: &'a str) -> &'a str {
    if name.trim().is_empty() { id } else { name }
}

/// A curve by its name ([`by_name`]), as the curve editor shows it: `curve`
/// of [`IssueCode::OffsetZeroHot`], [`IssueCode::OffsetZeroFlat`] and
/// [`IssueCode::RpmNeedsCalibration`], `id` of [`IssueCode::MixCycle`],
/// [`IssueCode::MixTooDeep`], [`IssueCode::SyncRing`],
/// [`IssueCode::MixInputRpm`] and [`IssueCode::OtherProfile`].
fn named(curve: &CurveDef) -> &str {
    by_name(curve.name(), curve.id())
}

/// The profile `id` by its name ([`by_name`]): `profile` of
/// [`IssueCode::OtherProfile`]. Its identifier where the file holds no
/// profile under it - a curve's profile that does not exist, which is
/// [`IssueCode::UnknownReference`]'s.
fn profile_named<'a>(config: &'a Config, id: &'a str) -> &'a str {
    config
        .profiles
        .iter()
        .find(|profile| profile.id == id)
        .map_or(id, |profile| by_name(&profile.name, id))
}

/// The output `id` by the name the configuration gives it
/// ([`crate::ControlConfig::name`], [`by_name`]): `control` of
/// [`IssueCode::RpmNeedsCalibration`]. Its identifier where the file gives
/// it none - not the name its hardware reports, which a file does not hold.
fn output_named<'a>(config: &'a Config, id: &'a str) -> &'a str {
    config
        .controls
        .get(id)
        .and_then(|control| control.name.as_deref())
        .map_or(id, |name| by_name(name, id))
}

/// The curves, and what they refer to. Returns the identifiers that exist.
fn curves(report: &mut Report, config: &Config) -> BTreeSet<String> {
    if config.curves.len() > MAX_CURVES {
        report.too_many("curves", "curves", MAX_CURVES, config.curves.len());
    }

    let mut known: BTreeSet<String> = BTreeSet::new();
    for (index, curve) in config.curves.iter().enumerate() {
        let at = format!("curves[{index}]");
        report.text(format!("{at}.id"), curve.id(), "identifier");
        if !curve.id().is_empty() && !well_formed_id(curve.id()) {
            report.say(
                format!("{at}.id"),
                IssueCode::IdMalformed,
                [],
                "identifier may hold only lower case letters, digits, . _ - and /",
            );
        }
        report.text(format!("{at}.name"), curve.name(), "name");
        if !known.insert(curve.id().to_owned()) {
            report.say(
                format!("{at}.id"),
                IssueCode::DuplicateId,
                [("what", "curve".into()), ("id", curve.id().into())],
                format!("another curve is already called {}", curve.id()),
            );
        }
        // Every curve belongs to a profile (ADR-0193). A file from before
        // that is converted as it is read (`conversion.rs`), so an empty
        // one arrives only with a document somebody sent.
        let owner = curve.profile();
        if !config.profiles.iter().any(|profile| profile.id == owner) {
            report.say(
                format!("{at}.profile"),
                IssueCode::UnknownReference,
                [("what", "profile".into()), ("id", owner.into())],
                if owner.is_empty() {
                    "the curve names no profile it belongs to".to_owned()
                } else {
                    format!("there is no profile called {owner}")
                },
            );
        }
        one_curve(report, &at, curve);
    }

    // Only once every identifier is known, because a mix may name a curve that
    // is written further down the file.
    for (index, curve) in config.curves.iter().enumerate() {
        if let CurveDef::Mix { curves, .. } = curve {
            let at = format!("curves[{index}]");
            for (slot, input) in curves.iter().enumerate() {
                if !known.contains(input) {
                    report.say(
                        format!("{at}.curves[{slot}]"),
                        IssueCode::UnknownReference,
                        [("what", "curve".into()), ("id", input.as_str().into())],
                        format!("there is no curve called {input}"),
                    );
                    continue;
                }
                let Some(taken) = config.curve(input) else {
                    continue;
                };
                // A mix combines numbers, and numbers of different units do
                // not combine: the largest of a duty and a speed is whichever
                // happens to be the bigger number (F-017).
                if taken.output() == Output::Rpm {
                    let named = named(taken);
                    report.say(
                        format!("{at}.curves[{slot}]"),
                        IssueCode::MixInputRpm,
                        [("id", named.into())],
                        format!("\"{named}\" works in rpm, and a mix combines duties in percent"),
                    );
                }
                // A mix uses the curves of its own profile only (ADR-0193):
                // changing another profile's curve must never change what this
                // one does.
                let theirs = taken.profile();
                if theirs != curve.profile() {
                    let named = named(taken);
                    let profile = profile_named(config, theirs);
                    report.say(
                        format!("{at}.curves[{slot}]"),
                        IssueCode::OtherProfile,
                        [("id", named.into()), ("profile", profile.into())],
                        format!(
                            "\"{named}\" belongs to the profile \"{profile}\", and a mix takes only curves of its own profile"
                        ),
                    );
                }
            }
        }
    }
    // Both searches follow one curve to the next, so they are bounded by the
    // count - over it, a chain of mixes is a recursion as deep as the file is
    // long. The count is already said above. And the depth is only asked of a
    // file without loops, where every chain of inputs ends.
    if config.curves.len() <= MAX_CURVES && !cycles(report, config) {
        nesting(report, config);
    }

    known
}

/// What is particular to one kind of curve.
fn one_curve(report: &mut Report, at: &str, curve: &CurveDef) {
    if let CurveDef::Graph { hysteresis, .. } | CurveDef::Linear { hysteresis, .. } = curve {
        let celsius = hysteresis.celsius;
        if !celsius.is_finite() || !(0.0..=MAX_HYSTERESIS).contains(&celsius) {
            report.out_of_range(
                format!("{at}.hysteresis.celsius"),
                (0.0, MAX_HYSTERESIS),
                celsius,
                Unit::Kelvin,
                format!("must be between 0 and {MAX_HYSTERESIS} kelvin, found {celsius}"),
            );
        }
    }
    match curve {
        CurveDef::Graph { sensor, points, .. } => {
            one_graph(report, at, sensor, points, curve.output());
        }
        CurveDef::Linear {
            sensor,
            min_celsius,
            max_celsius,
            min_percent,
            max_percent,
            ..
        } => one_linear(
            report,
            at,
            sensor,
            (*min_celsius, *max_celsius),
            (*min_percent, *max_percent),
            curve.output(),
        ),
        CurveDef::Trigger {
            sensor,
            idle_celsius,
            load_celsius,
            idle_percent,
            load_percent,
            hold_s,
            ..
        } => one_trigger(
            report,
            at,
            sensor,
            (*idle_celsius, *load_celsius),
            (*idle_percent, *load_percent),
            (*hold_s, curve.output()),
        ),
        CurveDef::Auto {
            sensor,
            target_celsius,
            deadband,
            step_per_s,
            min_percent,
            max_percent,
            ..
        } => one_auto(
            report,
            at,
            sensor,
            (*target_celsius, *deadband, *step_per_s),
            (*min_percent, *max_percent),
            curve.output(),
        ),
        CurveDef::Sync {
            control, offset, ..
        } => one_sync(report, at, control, *offset),
        CurveDef::Flat { percent, .. } => {
            report.output(format!("{at}.percent"), *percent, curve.output());
            // Nought in rpm stands as still as nought in percent (ADR-0253).
            if *percent <= 0.0 {
                report.warn(
                    format!("{at}.percent"),
                    IssueCode::CurveFlatZero,
                    [],
                    "the curve holds every output that follows it at a standstill, whatever the \
                     temperatures; only an emergency rule takes them up",
                );
            }
        }
        CurveDef::Mix { curves, .. } => {
            if curves.len() < 2 {
                report.too_few(
                    format!("{at}.curves"),
                    "curves",
                    2,
                    "a mix needs at least two curves to combine",
                );
            }
            if curves.len() > MAX_MIX_INPUTS {
                report.too_many(
                    format!("{at}.curves"),
                    "curves",
                    MAX_MIX_INPUTS,
                    curves.len(),
                );
            }
            // `subtract` over more than two curves is deliberately not
            // refused: the engine takes the first less all the others, which
            // is defined for any number of them. It was a warning here once,
            // and a warning is not what this list is - every line in it stops
            // a configuration from being stored. That the order decides the
            // result belongs where somebody is arranging it, and the editor
            // says it there.
        }
    }
}

/// What is particular to a trigger curve (F-013).
///
/// The pairs travel together because they are read together: the two
/// temperatures are a gap and the two duties are what happens either side of
/// it, and splitting them into four arguments would make the call site a row
/// of numbers nobody can check.
fn one_trigger(
    report: &mut Report,
    at: &str,
    sensor: &str,
    gap: (f32, f32),
    duties: (f32, f32),
    hold: (f32, Output),
) {
    let (idle_celsius, load_celsius) = gap;
    let (idle_percent, load_percent) = duties;
    let (hold_s, output) = hold;

    sensor_id(report, &format!("{at}.sensor"), sensor);
    report.celsius(format!("{at}.idle_celsius"), idle_celsius);
    report.celsius(format!("{at}.load_celsius"), load_celsius);
    report.output(format!("{at}.idle_percent"), idle_percent, output);
    report.output(format!("{at}.load_percent"), load_percent, output);

    // The gap between the two is the whole hysteresis of this kind. Without
    // it there is none, and the fan changes duty on every flicker of the
    // sensor.
    if idle_celsius >= load_celsius {
        report.say(
            format!("{at}.load_celsius"),
            IssueCode::TriggerGap,
            [],
            "the load temperature must be above the idle temperature",
        );
    }

    // And again for the two steps of a trigger (ADR-0039).
    if load_percent < idle_percent {
        report.warn(
            format!("{at}.load_percent"),
            IssueCode::CurveFalls,
            [
                ("cooler", idle_percent.into()),
                ("hotter", load_percent.into()),
                ("unit", Unit::from(output).into()),
            ],
            format!(
                "the curve falls as it gets hotter: {} while idle, {} under load",
                said(idle_percent, output),
                said(load_percent, output)
            ),
        );
    }
    if load_percent <= 0.0 {
        report.warn(
            format!("{at}.load_percent"),
            IssueCode::CurveStandstill,
            [("celsius", load_celsius.into())],
            format!("the curve holds the fan at a standstill from {load_celsius} °C upwards"),
        );
    }
    if !hold_s.is_finite() || !(0.0..=MAX_HOLD_S).contains(&hold_s) {
        report.out_of_range(
            format!("{at}.hold_s"),
            (0.0, MAX_HOLD_S),
            hold_s,
            Unit::Seconds,
            format!("must be between 0 and {MAX_HOLD_S} seconds, found {hold_s}"),
        );
    }
}

/// What is particular to a graph curve (F-011).
fn one_graph(report: &mut Report, at: &str, sensor: &str, points: &[Point], output: Output) {
    sensor_id(report, &format!("{at}.sensor"), sensor);
    if points.len() < MIN_POINTS {
        report.too_few(
            format!("{at}.points"),
            "points",
            MIN_POINTS,
            &format!("a graph needs at least {MIN_POINTS} points"),
        );
    }
    if points.len() > MAX_POINTS {
        report.too_many(format!("{at}.points"), "points", MAX_POINTS, points.len());
        // Nothing more of a graph that is refused for its length: a finding for
        // each of its points was work and an answer the size of what was sent.
        return;
    }
    for (slot, point) in points.iter().enumerate() {
        report.celsius(format!("{at}.points[{slot}][0]"), point.celsius);
        report.output(format!("{at}.points[{slot}][1]"), point.percent, output);
    }

    // Two points at one temperature make the curve ambiguous there, and the
    // engine would silently pick whichever sorted first.
    let mut seen: Vec<f32> = points.iter().map(|point| point.celsius).collect();
    seen.sort_by(f32::total_cmp);
    if seen
        .windows(2)
        .any(|pair| pair[0].total_cmp(&pair[1]).is_eq())
    {
        report.say(
            format!("{at}.points"),
            IssueCode::PointsShareTemperature,
            [],
            "two points share a temperature, which leaves the duty there undecided",
        );
    }

    cools_the_wrong_way(report, at, points, output);
}

/// The two shapes that say the opposite of what anybody wants (ADR-0039).
///
/// Not a matter of form: every one of these documents is well built, and
/// the engine would follow it to the letter. What is wrong is the meaning,
/// and meaning is why these warn rather than refuse - it is somebody's own
/// machine, and HardwareCockpit does not know how it is put together.
///
/// The last line of defence lies elsewhere and is unaffected: the emergency
/// rule takes every regulated control to full at the throttle point,
/// whatever a curve says (ADR-0020). What it cannot do is tell somebody
/// that they built the curve backwards.
fn cools_the_wrong_way(report: &mut Report, at: &str, points: &[Point], output: Output) {
    let mut sorted: Vec<&Point> = points.iter().collect();
    sorted.sort_by(|left, right| left.celsius.total_cmp(&right.celsius));

    // A1: hotter and slower. There is no arrangement of hardware in which
    // those two belong together - cooling demand rises with temperature,
    // without exception.
    for pair in sorted.windows(2) {
        let (cooler, hotter) = (pair[0], pair[1]);
        if hotter.percent < cooler.percent {
            report.warn(
                format!("{at}.points"),
                IssueCode::CurveFalls,
                [
                    ("cooler", cooler.percent.into()),
                    ("hotter", hotter.percent.into()),
                    ("unit", Unit::from(output).into()),
                ],
                format!(
                    "the curve falls as it gets hotter: {} at {} °C, but {} at {} °C",
                    said(cooler.percent, output),
                    cooler.celsius,
                    said(hotter.percent, output),
                    hotter.celsius
                ),
            );
            break;
        }
    }

    // A2: standing still in the heat. Beyond the warmest point its value is
    // what applies, however hot the machine gets - so a curve whose warmest
    // point is nought holds the fan still exactly when it is needed.
    if let Some(warmest) = sorted.last()
        && warmest.percent <= 0.0
    {
        report.warn(
            format!("{at}.points"),
            IssueCode::CurveStandstill,
            [("celsius", warmest.celsius.into())],
            format!(
                "the curve holds the fan at a standstill from {} °C upwards, and there is nothing above it",
                warmest.celsius
            ),
        );
    }
}

/// A duty or a speed, in the unit the curve works in, for a message.
fn said(value: f32, output: Output) -> String {
    match output {
        Output::Percent => format!("{value} %"),
        Output::Rpm => format!("{value} rpm"),
    }
}

/// What is particular to a linear curve (F-010).
fn one_linear(
    report: &mut Report,
    at: &str,
    sensor: &str,
    celsius: (f32, f32),
    percent: (f32, f32),
    output: Output,
) {
    let (min_celsius, max_celsius) = celsius;
    let (min_percent, max_percent) = percent;

    sensor_id(report, &format!("{at}.sensor"), sensor);
    report.celsius(format!("{at}.min_celsius"), min_celsius);
    report.celsius(format!("{at}.max_celsius"), max_celsius);
    report.output(format!("{at}.min_percent"), min_percent, output);
    report.output(format!("{at}.max_percent"), max_percent, output);

    if min_celsius >= max_celsius {
        report.say(
            format!("{at}.max_celsius"),
            IssueCode::LinearEnds,
            [],
            "the warm end must be warmer than the cold end",
        );
    }

    // The same two shapes a graph is warned about (ADR-0039), said with the
    // two ends this kind has instead of a list of points.
    if max_percent < min_percent {
        report.warn(
            format!("{at}.max_percent"),
            IssueCode::CurveFalls,
            [
                ("cooler", min_percent.into()),
                ("hotter", max_percent.into()),
                ("unit", Unit::from(output).into()),
            ],
            format!(
                "the curve falls as it gets hotter: {} at the cold end, {} at the warm one",
                said(min_percent, output),
                said(max_percent, output)
            ),
        );
    }
    if max_percent <= 0.0 {
        report.warn(
            format!("{at}.max_percent"),
            IssueCode::CurveStandstill,
            [("celsius", max_celsius.into())],
            format!("the curve holds the fan at a standstill from {max_celsius} °C upwards"),
        );
    }
}

/// What is particular to an auto curve (F-016).
///
/// The three numbers of the loop travel together, and so do the two limits:
/// each group is read as a whole, and five loose arguments would make the
/// call site a row nobody can check.
fn one_auto(
    report: &mut Report,
    at: &str,
    sensor: &str,
    loop_of: (f32, f32, f32),
    limits: (f32, f32),
    output: Output,
) {
    let (target_celsius, deadband, step_per_s) = loop_of;
    let (min_percent, max_percent) = limits;

    sensor_id(report, &format!("{at}.sensor"), sensor);
    report.celsius(format!("{at}.target_celsius"), target_celsius);
    report.output(format!("{at}.min_percent"), min_percent, output);
    report.output(format!("{at}.max_percent"), max_percent, output);

    if !deadband.is_finite() || !(0.0..=MAX_DEADBAND).contains(&deadband) {
        report.out_of_range(
            format!("{at}.deadband"),
            (0.0, MAX_DEADBAND),
            deadband,
            Unit::Kelvin,
            format!("must be between 0 and {MAX_DEADBAND} kelvin, found {deadband}"),
        );
    }
    // A step of nought is a curve that decides once and never moves again.
    // That is not a setting anybody means; it is a curve that looks alive.
    // The ceiling follows the unit: a hundred per cent per second is the
    // whole range at once, and in rpm the whole range is far wider (F-017).
    let (ceiling, per_second) = match output {
        Output::Percent => (100.0, Unit::PercentPerSecond),
        Output::Rpm => (MAX_RPM, Unit::RpmPerSecond),
    };
    if !step_per_s.is_finite() || step_per_s <= 0.0 || step_per_s > ceiling {
        report.above_zero(
            format!("{at}.step_per_s"),
            ceiling,
            step_per_s,
            per_second,
            format!(
                "must be above 0 and at most {ceiling} {}/s, found {step_per_s}",
                output.unit()
            ),
        );
    }
    if min_percent > max_percent {
        report.say(
            format!("{at}.max_percent"),
            IssueCode::AutoLimits,
            [],
            "the loudest must not be below the quietest",
        );
    }
}

/// What is particular to a sync curve (F-015).
fn one_sync(report: &mut Report, at: &str, control: &str, offset: SyncOffset) {
    if control.is_empty() {
        report.say(
            format!("{at}.control"),
            IssueCode::Empty,
            [("what", "control".into())],
            "a control must be named",
        );
    } else {
        hardware_id(report, &format!("{at}.control"), control, "control");
    }

    match offset {
        SyncOffset::Absolute { percent } => {
            if !percent.is_finite() || !(-100.0..=100.0).contains(&percent) {
                report.out_of_range(
                    format!("{at}.offset.percent"),
                    (-100.0, 100.0),
                    percent,
                    Unit::Percent,
                    format!("must be between -100 and 100, found {percent}"),
                );
            }
        }
        SyncOffset::Proportional { factor } => {
            if !factor.is_finite() || !(0.0..=MAX_SYNC_FACTOR).contains(&factor) {
                report.out_of_range(
                    format!("{at}.offset.factor"),
                    (0.0, MAX_SYNC_FACTOR),
                    factor,
                    Unit::Factor,
                    format!("must be between 0 and {MAX_SYNC_FACTOR}, found {factor}"),
                );
            }
        }
    }
}

/// A reference to a sensor, checked for shape rather than for existence - by
/// the rule the engine builds its identifiers with.
fn sensor_id(report: &mut Report, at: &str, id: &str) {
    if id.is_empty() {
        report.say(
            at,
            IssueCode::Empty,
            [("what", "sensor".into())],
            "a sensor must be named",
        );
    } else {
        hardware_id(report, at, id, "sensor");
        file_sensor(report, at, id);
    }
}

/// A reference to a file sensor (ADR-0224): no longer read, and so a
/// warning rather than a refusal. A configuration written while there were
/// file sensors is loaded as it is - the service starts with it, and the
/// reference has no reading, as a sensor this machine does not have - and
/// says where it names one, at the start in the log and in the window at
/// the curve or the sensor.
fn file_sensor(report: &mut Report, at: &str, id: &str) {
    if id
        .strip_prefix(FILE_SENSORS)
        .is_some_and(|rest| rest.starts_with('/'))
    {
        report.0.push(
            Issue::warning(
                at,
                IssueCode::FileSensorGone,
                format!("{id} is a file sensor, and file sensors are no longer read"),
            )
            .with("id", id),
        );
    }
}

/// The prefix the file sensors stood under (ADR-0224).
const FILE_SENSORS: &str = "file";

/// A sensor's or a control's identifier, by [`path_problem`] and the file's
/// bound on length; `what` is `sensor` or `control`.
fn hardware_id(report: &mut Report, at: &str, id: &str, what: &str) {
    if let Some(problem) = path_problem(id) {
        let message = format!("{id} is not a {what} identifier: {problem}");
        let code = match problem {
            PathProblem::TooShort => IssueCode::HardwareIdTooShort,
            PathProblem::EmptySegment => IssueCode::HardwareIdEmptySegment,
            PathProblem::BadCharacter(_) => IssueCode::HardwareIdBadCharacter,
        };
        let mut issue = Issue::deny(at, code, message)
            .with("what", what)
            .with("id", id);
        if let PathProblem::BadCharacter(character) = problem {
            issue = issue.with("character", character);
        }
        report.0.push(issue);
    } else if id.chars().count() > MAX_NAME {
        report.say(
            at,
            IssueCode::TooLong,
            [("what", what.into()), ("max", MAX_NAME.into())],
            format!("{what} identifiers are at most {MAX_NAME} characters"),
        );
    }
}

/// Mix curves that feed each other, directly or round a longer loop.
///
/// The engine builds a mix by nesting its inputs, so a loop here would be an
/// endless nesting - found before it is stored rather than after. Says whether
/// it found one.
fn cycles(report: &mut Report, config: &Config) -> bool {
    let inputs = mix_inputs(config);

    let mut settled: BTreeSet<&str> = BTreeSet::new();
    let mut named: BTreeSet<String> = BTreeSet::new();
    for (index, curve) in config.curves.iter().enumerate() {
        let mut path: Vec<&str> = Vec::new();
        if walks_in_a_circle(curve.id(), &inputs, &mut settled, &mut path)
            && named.insert(curve.id().to_owned())
        {
            let said = self::named(curve);
            report.say(
                format!("curves[{index}].curves"),
                IssueCode::MixCycle,
                [("id", said.into())],
                format!("\"{said}\" feeds itself, directly or through another mix"),
            );
        }
    }
    !named.is_empty()
}

/// The inputs of every mix curve, by the mix's identifier.
fn mix_inputs(config: &Config) -> BTreeMap<&str, &[String]> {
    config
        .curves
        .iter()
        .filter_map(|curve| match curve {
            CurveDef::Mix { id, curves, .. } => Some((id.as_str(), curves.as_slice())),
            _ => None,
        })
        .collect()
}

/// Mix curves nested deeper than [`MAX_MIX_DEPTH`].
///
/// Asked only of a file without loops, so every chain of inputs ends; each
/// mix's depth is worked out once and remembered, which keeps this linear in
/// the number of curves however the mixes share their inputs.
fn nesting(report: &mut Report, config: &Config) {
    let inputs = mix_inputs(config);
    let mut depths: BTreeMap<&str, usize> = BTreeMap::new();
    for (index, curve) in config.curves.iter().enumerate() {
        if let CurveDef::Mix { id, .. } = curve {
            let depth = depth_of(id, &inputs, &mut depths);
            if depth > MAX_MIX_DEPTH {
                let named = named(curve);
                report.say(
                    format!("curves[{index}].curves"),
                    IssueCode::MixTooDeep,
                    [
                        ("id", named.into()),
                        ("max", MAX_MIX_DEPTH.into()),
                        ("found", depth.into()),
                    ],
                    format!(
                        "mixes nest at most {MAX_MIX_DEPTH} deep, and \"{named}\" nests {depth}"
                    ),
                );
            }
        }
    }
}

/// How deep a curve nests mixes: nought for anything but a mix, one for a mix
/// of plain curves, one more for every level of mix below that.
fn depth_of<'a>(
    id: &'a str,
    inputs: &BTreeMap<&'a str, &'a [String]>,
    depths: &mut BTreeMap<&'a str, usize>,
) -> usize {
    if let Some(&known) = depths.get(id) {
        return known;
    }
    let Some(children) = inputs.get(id) else {
        return 0;
    };
    let mut deepest = 0;
    for child in *children {
        deepest = deepest.max(depth_of(child.as_str(), inputs, depths));
    }
    let depth = deepest.saturating_add(1);
    depths.insert(id, depth);
    depth
}

/// Depth first search for a loop, with the path it is currently on.
fn walks_in_a_circle<'a>(
    id: &'a str,
    inputs: &BTreeMap<&'a str, &'a [String]>,
    settled: &mut BTreeSet<&'a str>,
    path: &mut Vec<&'a str>,
) -> bool {
    if path.contains(&id) {
        return true;
    }
    if settled.contains(id) {
        return false;
    }
    path.push(id);
    let found = inputs.get(id).is_some_and(|children| {
        children.iter().any(|child| {
            // Through the key rather than the child string, so that what is
            // pushed onto the path outlives this call.
            inputs
                .keys()
                .find(|known| **known == child.as_str())
                .is_some_and(|known| walks_in_a_circle(known, inputs, settled, path))
        })
    });
    path.pop();
    if !found {
        settled.insert(id);
    }
    found
}

/// Controls that follow each other, round a profile (F-015).
///
/// A sync curve names a control, and in a profile that control is driven by a
/// curve, which may be another sync. Two fans set to follow each other are a
/// question with no answer, and the loop would have to break the tie by
/// itself - so it is refused here, where it can still be repaired.
///
/// Every profile is looked at, not only the active one: a profile is a switch
/// somebody is going to flick, and a loop found on flicking it is a loop
/// found at the worst moment.
///
/// **What is named.** Every curve on a ring that takes at least one step
/// through a control - the ones that, round the profile, come back to
/// themselves. A curve that only leads into a ring is not on it, and saying
/// it follows itself would be untrue; the ring's own curves are enough to
/// refuse the file. A ring of mix curves that never touches a control is
/// already said, in its own words, by [`cycles`].
///
/// **Why it is worked out this way.** The earlier search walked every path from
/// every curve, and mixes that share their inputs make the number of paths
/// double with every level: a file of 126 layered mixes, valid in every other
/// respect, kept the service's threads busy for good - and asking
/// `config.validate` needs no more than the right to read. Here each curve's
/// reach is worked out once per profile, which is bounded by the counts this
/// file already limits.
fn sync_rings(report: &mut Report, config: &Config) {
    // Over the limits a file is long enough to make this the problem; its
    // counts are said elsewhere, and they are what has to be fixed first.
    if config.curves.len() > MAX_CURVES || config.profiles.len() > MAX_PROFILES {
        return;
    }

    let by_id: BTreeMap<&str, &CurveDef> = config
        .curves
        .iter()
        .map(|curve| (curve.id(), curve))
        .collect();
    let curves: Vec<&CurveDef> = by_id.values().copied().collect();
    let position: BTreeMap<&str, usize> =
        by_id.keys().enumerate().map(|(at, id)| (*id, at)).collect();

    for (index, profile) in config.profiles.iter().enumerate() {
        // Which curve drives which control, in this profile.
        let driven: BTreeMap<&str, &str> = profile
            .assignments
            .iter()
            .filter_map(|(control, mode)| match mode {
                Mode::Curve { curve } => Some((control.as_str(), curve.as_str())),
                _ => None,
            })
            .collect();

        // Every step from one curve to another: a mix to each of its inputs,
        // and a sync through the control it names to the curve driving that
        // control here - the step nothing else takes, and the one that marks
        // a ring as this check's.
        let steps: Vec<Vec<Step>> = curves
            .iter()
            .map(|curve| match curve {
                CurveDef::Mix { curves: inputs, .. } => inputs
                    .iter()
                    .filter_map(|input| position.get(input.as_str()))
                    .map(|&to| Step {
                        to,
                        through_a_control: false,
                    })
                    .collect(),
                CurveDef::Sync { control, .. } => driven
                    .get(control.as_str())
                    .and_then(|next| position.get(next))
                    .map(|&to| {
                        vec![Step {
                            to,
                            through_a_control: true,
                        }]
                    })
                    .unwrap_or_default(),
                _ => Vec::new(),
            })
            .collect();
        if !steps.iter().flatten().any(|step| step.through_a_control) {
            continue;
        }

        let on_a_ring = on_a_ring(&steps);
        let mut named: BTreeSet<&str> = BTreeSet::new();
        for curve in &config.curves {
            let ringed = position
                .get(curve.id())
                .and_then(|&at| on_a_ring.get(at))
                .copied()
                .unwrap_or(false);
            if ringed && named.insert(curve.id()) {
                let said = self::named(curve);
                report.say(
                    format!("profiles[{index}].assignments"),
                    IssueCode::SyncRing,
                    [("id", said.into())],
                    format!(
                        "\"{said}\" follows a control that is driven by \"{said}\" again, directly or through another sync"
                    ),
                );
            }
        }
    }
}

/// One step from a curve to another, for [`sync_rings`].
struct Step {
    /// Where it leads, as a position in the list of curves.
    to: usize,
    /// Whether it went from a sync through the control it names.
    through_a_control: bool,
}

/// Which curves lie on a ring that takes at least one step through a control.
///
/// A step through a control from `a` to `b` is on a ring exactly when `b`
/// leads back to `a`; and a curve is on that ring when it both reaches `a` and
/// is reached from it. Mix steps count as much as sync steps for getting
/// round, because a mix of a sync is still a sync.
fn on_a_ring(steps: &[Vec<Step>]) -> Vec<bool> {
    let reach: Vec<Vec<bool>> = (0..steps.len())
        .map(|from| reachable(from, steps))
        .collect();
    let reaches = |from: usize, to: usize| {
        reach
            .get(from)
            .and_then(|row| row.get(to))
            .copied()
            .unwrap_or(false)
    };

    let mut ringed = vec![false; steps.len()];
    for (from, out) in steps.iter().enumerate() {
        for step in out {
            if step.through_a_control && reaches(step.to, from) {
                for (curve, on_it) in ringed.iter_mut().enumerate() {
                    if reaches(curve, from) && reaches(from, curve) {
                        *on_it = true;
                    }
                }
            }
        }
    }
    ringed
}

/// Every curve that can be reached from `from`, itself included.
fn reachable(from: usize, steps: &[Vec<Step>]) -> Vec<bool> {
    let mut seen = vec![false; steps.len()];
    let mut waiting = vec![from];
    while let Some(curve) = waiting.pop() {
        let Some(been) = seen.get_mut(curve) else {
            continue;
        };
        if *been {
            continue;
        }
        *been = true;
        waiting.extend(steps.get(curve).into_iter().flatten().map(|step| step.to));
    }
    seen
}

/// The controls and their parameters.
fn controls(report: &mut Report, config: &Config) {
    if config.controls.len() > MAX_CONTROLS {
        report.too_many("controls", "controls", MAX_CONTROLS, config.controls.len());
    }
    for (id, control) in &config.controls {
        let at = format!("controls[{id}]");
        hardware_id(report, &at, id, "control");
        if let Some(name) = &control.name {
            report.text(format!("{at}.name"), name, "name");
        }
        if let Some(sensor) = &control.paired_sensor {
            sensor_id(report, &format!("{at}.paired_sensor"), sensor);
        }
        if let Some(measured) = &control.calibration {
            one_calibration(report, &format!("{at}.calibration"), measured);
        }
        params(report, &at, &control.params);
        if let Some(crate::OnError::Fixed(percent)) = control.on_error {
            on_error(
                report,
                &format!("{at}.on_error.fixed"),
                percent,
                &control.params,
            );
        }
    }
}

/// A fixed duty for a control without a reading (ADR-0025): a percentage, never
/// nought, and not below the control's own minimum - a fan that cannot see what
/// it is cooling does not stand still.
fn on_error(report: &mut Report, at: &str, percent: f32, params: &ControlParams) {
    if !percent.is_finite() || percent <= 0.0 || percent > 100.0 {
        report.above_zero(
            at,
            100.0,
            percent,
            Unit::Percent,
            format!("must be above 0 and at most 100, found {percent}"),
        );
    } else if percent < params.minimum {
        report.say(
            at,
            IssueCode::BelowControlMinimum,
            [
                ("minimum", params.minimum.into()),
                ("found", percent.into()),
            ],
            format!(
                "must be at least the control's minimum of {}, found {percent}",
                params.minimum
            ),
        );
    }
}

/// What a pump must never be allowed (ADR-0019).
///
/// It never stands still, so a release to stand still is a contradiction,
/// not a preference to be weighed. And it follows a curve only with a floor
/// somebody set: how low a pump runs without faltering is in its data sheet,
/// not in this program, and a curve drawn for fans may go down to twenty per
/// cent.
///
/// A fixed duty by hand has a floor as well (ADR-0079): the pump's own minimum,
/// or [`PUMP_FLOOR`] without one. It used to need none - "a number somebody
/// chose" - and nought was such a number, written to the pump as it stood.
fn pumps(report: &mut Report, config: &Config) {
    for (id, control) in &config.controls {
        if !control.role.is_some_and(crate::FanRole::is_pump) {
            continue;
        }
        let at = format!("controls[{id}]");
        if control.zero_rpm_allowed == Some(true) {
            report.say(
                format!("{at}.zero_rpm_allowed"),
                IssueCode::PumpZeroRpm,
                [],
                "a pump must never stand still",
            );
        }
        // Two sentences that contradict each other: this header carries a pump,
        // and no pump hangs on this header (ADR-0066). Refused rather than
        // silently preferring one of them - the file is a way in of its own,
        // which is why the pump protection lives here at all (ADR-0019).
        if control.pump_ruled_out == Some(true) {
            report.say(
                format!("{at}.pump_ruled_out"),
                IssueCode::PumpRuledOut,
                [],
                "a control with the pump role cannot also be a header where no pump hangs",
            );
        }
        // A curve of the kind "Fest" in percent holds a duty, as `manual` does,
        // and is held to the same floor rather than to a minimum (ADR-0193: a
        // fixed duty is a curve "Fest" now, and the setup holds a pump that
        // way).
        let held = |curve: &str| match config.curve(curve) {
            Some(CurveDef::Flat {
                percent,
                output: Output::Percent,
                ..
            }) => Some(*percent),
            _ => None,
        };
        let on_a_curve = config.profiles.iter().any(|profile| {
            matches!(profile.assignments.get(id), Some(Mode::Curve { curve }) if held(curve).is_none())
        });
        if on_a_curve && control.params.minimum <= 0.0 {
            report.say(
                format!("{at}.params.minimum"),
                IssueCode::PumpNeedsMinimum,
                [],
                "a pump that follows a curve needs a minimum somebody set",
            );
        }
        let floor = pump_floor(control.params.minimum);
        for (index, profile) in config.profiles.iter().enumerate() {
            let fixed = match profile.assignments.get(id) {
                Some(Mode::Manual { percent }) => Some(*percent),
                Some(Mode::Curve { curve }) => held(curve),
                Some(Mode::Auto) | None => None,
            };
            if let Some(percent) = fixed
                // Not a number is refused by `profiles` and `one_curve`
                // already.
                && percent < floor
            {
                report.say(
                    format!("profiles[{index}].assignments[{id}]"),
                    IssueCode::PumpBelowFloor,
                    [("floor", floor.into()), ("found", percent.into())],
                    format!("a pump is held at {floor} % at least, found {percent} %"),
                );
            }
        }
    }
}

/// The lowest duty a pump may be held at by hand: its own minimum where one
/// is set, [`PUMP_FLOOR`] otherwise (ADR-0079). Shared with the planner, which
/// lifts a pump to it whatever a file says.
pub fn pump_floor(minimum: f32) -> f32 {
    if minimum > 0.0 { minimum } else { PUMP_FLOOR }
}

/// Lowest duty a fan that may not stand still is driven at when neither a
/// stop threshold nor a minimum says better, in percent (ADR-0198).
///
/// Chosen, not measured: a calibration finds what the fan really does and
/// replaces it with the stop threshold.
pub const RUNNING_FLOOR: f32 = 30.0;

/// The lowest duty a fan that may not stand still is driven at (ADR-0198):
/// its stop threshold or its minimum, whichever is higher, and
/// [`RUNNING_FLOOR`] where it has neither.
///
/// Below its stop threshold a fan does not run slowly, it stalls - which a
/// fan that may not stand still must not - and a minimum of nought is no
/// floor at all. Shared with the planner, which lifts such a fan to it, and
/// with the window, which draws it.
pub fn running_floor(minimum: f32, stop: Option<f32>) -> f32 {
    let floor = minimum.max(stop.unwrap_or(0.0));
    if floor > 0.0 {
        floor.min(100.0)
    } else {
        RUNNING_FLOOR
    }
}

/// The duty an output's entry holds it at, where the entry holds it at all
/// (ADR-0251): a pump at [`pump_floor`], a fan that may not stand still at
/// [`running_floor`]; `None` for a fan that may.
///
/// Read from the file alone, without the hardware: an entry that decides
/// nothing about standing still counts as it does on a mainboard header,
/// where it means "may" - a graphics card that waits for a release holds
/// its fans at its own lower limit, which the planner lifts the floor to
/// anyway. Shared by the service, which asks for `manage` where a change
/// lowers this, and by the window's made-up service, which does the same.
#[must_use]
pub fn held_floor(entry: Option<&crate::ControlConfig>) -> Option<f32> {
    let entry = entry?;
    if entry.role.is_some_and(crate::FanRole::is_pump) {
        return Some(pump_floor(entry.params.minimum));
    }
    if crate::allowed_to_stand(Some(entry), false) {
        return None;
    }
    Some(running_floor(entry.params.minimum, entry.params.stop))
}

/// The numbers of F-005.
fn params(report: &mut Report, at: &str, params: &ControlParams) {
    if !params.offset.is_finite() || !(-100.0..=100.0).contains(&params.offset) {
        report.out_of_range(
            format!("{at}.params.offset"),
            (-100.0, 100.0),
            params.offset,
            Unit::Percent,
            format!("must be between -100 and 100, found {}", params.offset),
        );
    }
    report.percent(format!("{at}.params.minimum"), params.minimum);
    // Above nought: a limit of nought is not a slow fan but one that never
    // moves that way - `step_up: 0` holds it at the duty it had while the
    // machine heats up, and looks like a setting that works. The way to have no
    // limit is to leave it out (as `step_per_s` of an auto curve).
    for (name, value) in [("step_up", params.step_up), ("step_down", params.step_down)] {
        let Some(value) = value else { continue };
        if !value.is_finite() || value <= 0.0 || value > 100.0 {
            report.above_zero(
                format!("{at}.params.{name}"),
                100.0,
                value,
                Unit::PercentPerSecond,
                format!("must be above 0 and at most 100 per second, found {value}"),
            );
        } else if value < MIN_STEP_PER_S {
            // Below the floor but above nought: asked about, not refused. A
            // refusal would refuse the file at start as well (`from_value`
            // refuses on any denial) and stop `amend` from storing a
            // calibration into it - and 0.1 per second was accepted until
            // 2026-10-09. The planner runs it at the floor either way.
            report.warn(
                format!("{at}.params.{name}"),
                IssueCode::OutOfRange,
                [
                    ("min", MIN_STEP_PER_S.into()),
                    ("max", 100.0_f32.into()),
                    ("found", value.into()),
                    ("unit", Unit::PercentPerSecond.into()),
                ],
                format!(
                    "is run at {MIN_STEP_PER_S} per second at least \
                     (200 seconds from 100 to 0 percent), found {value}"
                ),
            );
        }
    }
    if let Some(hold_s) = params.hold_s
        && (!hold_s.is_finite() || !(0.0..=MAX_CONTROL_HOLD_S).contains(&hold_s))
    {
        report.out_of_range(
            format!("{at}.params.hold_s"),
            (0.0, MAX_CONTROL_HOLD_S),
            hold_s,
            Unit::Seconds,
            format!("must be between 0 and {MAX_CONTROL_HOLD_S} seconds, found {hold_s}"),
        );
    }
    if let Some(start) = params.start {
        report.percent(format!("{at}.params.start"), start);
    }
    if let Some(stop) = params.stop {
        report.percent(format!("{at}.params.stop"), stop);
    }
    // A stop above the start would stop the fan the moment it had started.
    if let (Some(start), Some(stop)) = (params.start, params.stop)
        && stop > start
    {
        report.say(
            format!("{at}.params.stop"),
            IssueCode::StopAboveStart,
            [],
            "the stop duty must not be above the start duty",
        );
    }
}

/// What a fan was measured to do (F-004).
fn one_calibration(report: &mut Report, at: &str, measured: &Calibration) {
    report.percent(format!("{at}.start"), measured.start);
    report.percent(format!("{at}.stop"), measured.stop);

    // A fan gives up below the duty it needs to get going; the other way
    // round is not a measurement, it is a mix-up of the two numbers.
    if measured.stop > measured.start {
        report.say(
            format!("{at}.stop"),
            IssueCode::StopAboveStart,
            [],
            "the duty a fan gives up at must not be above the one it starts at",
        );
    }
    if measured.rpm_min > measured.rpm_max {
        report.say(
            format!("{at}.rpm_max"),
            IssueCode::CalibrationSpeedRange,
            [],
            "the speed at full duty must not be below the slowest measured one",
        );
    }

    if measured.table.len() < 2 {
        report.too_few(
            format!("{at}.table"),
            "points",
            2,
            "a calibration needs at least two measured points to interpolate between",
        );
    }
    if measured.table.len() > MAX_TABLE {
        report.too_many(
            format!("{at}.table"),
            "points",
            MAX_TABLE,
            measured.table.len(),
        );
        // As for a graph's points.
        return;
    }

    for (slot, (percent, _)) in measured.table.iter().enumerate() {
        report.percent(format!("{at}.table[{slot}][0]"), *percent);
    }
    // Rising duties, because that is what interpolation walks along. Speeds
    // may sit still - a fan can be at the same speed at two duties - but they
    // must not fall, or a speed would map to two different duties.
    for (slot, pair) in measured.table.windows(2).enumerate() {
        if pair[1].0 <= pair[0].0 {
            report.say(
                format!("{at}.table[{}][0]", slot + 1),
                IssueCode::CalibrationDutiesNotRising,
                [],
                "the duties of a calibration must rise from point to point",
            );
        }
        if pair[1].1 < pair[0].1 {
            report.say(
                format!("{at}.table[{}][1]", slot + 1),
                IssueCode::CalibrationSpeedsFall,
                [],
                "the speeds of a calibration must not fall as the duty rises",
            );
        }
    }
}

/// The profiles, their assignments, and the one that is active.
/// A duty set by hand for `control`, at `at`: held to 0-100 %, and a
/// warning where it is nought (ADR-0253) - the output stands still whatever
/// the temperatures, and only an emergency rule takes it up. Not for a pump,
/// which is held to its floor instead (`PumpBelowFloor`, ADR-0079) and is not
/// asked about twice.
fn manual(report: &mut Report, at: &str, config: &Config, control: &str, percent: f32) {
    report.percent(format!("{at}.percent"), percent);
    let pump = config
        .controls
        .get(control)
        .and_then(|entry| entry.role)
        .is_some_and(crate::FanRole::is_pump);
    if percent <= 0.0 && !pump {
        report.warn(
            format!("{at}.percent"),
            IssueCode::ManualZero,
            [],
            "a duty of 0 % set by hand holds the output at a standstill, whatever the \
             temperatures; only an emergency rule takes it up",
        );
    }
}

fn profiles(report: &mut Report, config: &Config, known: &BTreeSet<String>) {
    if config.profiles.len() > MAX_PROFILES {
        report.too_many("profiles", "profiles", MAX_PROFILES, config.profiles.len());
    }

    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for (index, profile) in config.profiles.iter().enumerate() {
        let at = format!("profiles[{index}]");
        report.text(format!("{at}.id"), &profile.id, "identifier");
        if !profile.id.is_empty() && !well_formed_id(&profile.id) {
            report.say(
                format!("{at}.id"),
                IssueCode::IdMalformed,
                [],
                "identifier may hold only lower case letters, digits, . _ - and /",
            );
        }
        report.text(format!("{at}.name"), &profile.name, "name");
        if !seen.insert(&profile.id) {
            report.say(
                format!("{at}.id"),
                IssueCode::DuplicateId,
                [
                    ("what", "profile".into()),
                    ("id", profile.id.as_str().into()),
                ],
                format!("another profile is already called {}", profile.id),
            );
        }
        for (control, mode) in &profile.assignments {
            let at = format!("{at}.assignments[{control}]");
            hardware_id(report, &at, control, "control");
            match mode {
                Mode::Auto => {}
                Mode::Manual { percent } => manual(report, &at, config, control, *percent),
                Mode::Curve { curve } => {
                    if !known.contains(curve) {
                        report.say(
                            format!("{at}.curve"),
                            IssueCode::UnknownReference,
                            [("what", "curve".into()), ("id", curve.as_str().into())],
                            format!("there is no curve called {curve}"),
                        );
                    } else if let Some(followed) = config.curve(curve) {
                        let named = named(followed);
                        let theirs = followed.profile();
                        if theirs != profile.id {
                            // A profile's outputs follow its own curves only
                            // (ADR-0193): a curve shared between two profiles
                            // is a change to one that moves the other.
                            let owner = profile_named(config, theirs);
                            report.say(
                                format!("{at}.curve"),
                                IssueCode::OtherProfile,
                                [("id", named.into()), ("profile", owner.into())],
                                format!(
                                    "\"{named}\" belongs to the profile \"{owner}\", and an output follows only curves of its own profile"
                                ),
                            );
                        } else if followed.output() == Output::Rpm
                            && config
                                .controls
                                .get(control)
                                .and_then(|entry| entry.calibration.as_ref())
                                .is_none()
                        {
                            // F-017 in one sentence: a speed only becomes a
                            // duty through this fan's own measurements, so a
                            // curve in rpm may only drive a control that has
                            // them.
                            let output = output_named(config, control);
                            report.say(
                                format!("{at}.curve"),
                                IssueCode::RpmNeedsCalibration,
                                [("curve", named.into()), ("control", output.into())],
                                format!(
                                    "\"{named}\" works in rpm, and \"{output}\" has no calibration to turn a speed into a duty"
                                ),
                            );
                        }
                    }
                }
            }
        }
    }

    if let Some(active) = &config.active_profile
        && !seen.contains(active.as_str())
    {
        report.say(
            "active_profile",
            IssueCode::UnknownReference,
            [("what", "profile".into()), ("id", active.as_str().into())],
            format!("there is no profile called {active}"),
        );
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::{Value, json};

    use super::{
        CURVE_FLAT_ZERO, Issue, IssueCode, IssueParam, MANUAL_ZERO, check, check_temperatures,
    };
    use crate::Config;

    /// Every finding carries a code this build knows, and exactly the keys that
    /// code takes.
    ///
    /// Called by [`super::Report::finish`] in every test of this crate, so
    /// each document a test checks is a case of this as well; the sweep below
    /// only makes sure that every code has been through it.
    pub(super) fn hold_to_their_keys(issues: &[Issue]) {
        for issue in issues {
            let Some(code) = issue.code.as_deref() else {
                panic!("a finding without a code: {issue:?}");
            };
            let known: IssueCode = serde_json::from_value(Value::String(code.to_owned()))
                .unwrap_or_else(|_| panic!("a code this build does not know: {issue:?}"));
            let keys: Vec<&str> = issue.params.keys().map(String::as_str).collect();
            assert_eq!(
                keys,
                known.keys(),
                "{code} takes the keys {:?}: {issue:?}",
                known.keys()
            );
        }
    }

    /// A configuration as JSON, read without being checked.
    fn unchecked(document: &Value) -> Config {
        serde_json::from_value(document.clone()).expect("the shape of a configuration")
    }

    /// The codes a list of findings carries.
    fn codes(issues: &[Issue]) -> BTreeSet<IssueCode> {
        issues
            .iter()
            .filter_map(|issue| issue.code.as_deref())
            .map(|code| serde_json::from_value(Value::String(code.to_owned())).expect("known"))
            .collect()
    }

    /// One document with nearly everything wrong that can be wrong with it
    /// at once.
    fn everything_wrong() -> Value {
        let nine_sensors: Vec<String> = (1..=9).map(|n| format!("a/{n}")).collect();
        json!({
          "schema_version": 1, "revision": 1,
          "general": { "cycle_ms": 5, "history_minutes": 5000 },
          "security": { "operators": ["BUILTIN\\Users", "S-1-5-32-545", "s-1-5-32-545", ""] },
          "sensors": { "custom": [
            { "id": "custom/a", "name": "", "type": "time_average",
              "sensor": "custom/b", "window_s": 0 },
            { "id": "custom/b", "name": "B", "type": "offset", "sensor": "custom/a",
              "offset": { "kind": "absolute", "celsius": 99 } },
            { "id": "custom/d", "name": "D", "type": "offset", "sensor": "cpu",
              "offset": { "kind": "proportional", "factor": 0 } },
            { "id": "custom/d", "name": "D", "type": "offset", "sensor": "a//b",
              "offset": { "kind": "proportional", "factor": 1 } },
            { "id": "Custom/X", "name": "X", "type": "mix", "operation": "max",
              "sensors": ["custom/zz"] },
            { "id": "custom/m", "name": "M", "type": "mix", "operation": "max",
              "sensors": nine_sensors },
            { "id": "custom/t", "name": "T", "type": "time_average",
              "sensor": "A/b", "window_s": 10 },
            { "id": "custom/l", "name": "x".repeat(65), "type": "time_average",
              "sensor": format!("a/{}", "b".repeat(70)), "window_s": 10 },
            { "id": "", "name": "E", "type": "time_average", "sensor": "a/b", "window_s": 10 }
          ] },
          "curves": [
            { "id": "Bad Id", "name": "G", "type": "graph", "sensor": "",
              "points": [[30, 20]], "hysteresis": { "celsius": 50, "ignore_at_limits": false } },
            { "id": "g2", "name": "G2", "type": "graph", "sensor": "custom/none",
              "points": [[30, 50], [30, 40], [300, 0], [40, 120]] },
            { "id": "g2", "name": "G2", "type": "flat", "percent": 10 },
            { "id": "lin", "name": "L", "type": "linear", "sensor": "a/b",
              "min_celsius": 60, "max_celsius": 40, "min_percent": 50, "max_percent": 0 },
            { "id": "trig", "name": "T", "type": "trigger", "sensor": "a/b",
              "idle_celsius": 60, "load_celsius": 50, "idle_percent": 50, "load_percent": 0,
              "hold_s": 9999 },
            { "id": "auto", "name": "A", "type": "auto", "sensor": "a/b",
              "target_celsius": 40, "deadband": 50, "step_per_s": 0,
              "min_percent": 80, "max_percent": 20 },
            { "id": "s1", "name": "S", "type": "sync", "control": "",
              "offset": { "kind": "absolute", "percent": 500 } },
            { "id": "s2", "name": "S", "type": "sync", "control": "a/b",
              "offset": { "kind": "proportional", "factor": 50 } },
            { "id": "fr", "name": "F", "type": "flat", "profile": "standard",
              "percent": 50000, "output": "rpm" },
            { "id": "mx", "name": "M", "type": "mix", "operation": "max",
              "curves": ["fr", "nope"] },
            { "id": "m1", "name": "M", "type": "mix", "operation": "max", "curves": ["m1"] },
            { "id": "m9", "name": "M", "type": "mix", "operation": "max",
              "curves": ["lin", "lin", "lin", "lin", "lin", "lin", "lin", "lin", "lin"] },
            { "id": "ra", "name": "R", "type": "sync", "control": "c/1",
              "offset": { "kind": "absolute", "percent": 0 } },
            { "id": "rb", "name": "R", "type": "sync", "control": "c/2",
              "offset": { "kind": "absolute", "percent": 0 } }
          ],
          "controls": {
            "c/1": { "name": "", "paired_sensor": "cpu",
              "calibration": { "start": 20, "stop": 30, "rpm_min": 900, "rpm_max": 500,
                               "table": [[50, 800]] },
              "params": { "offset": 500, "minimum": 150, "step_up": 0, "start": 10, "stop": 20 },
              "on_error": { "fixed": 0 } },
            "c/2": {
              "calibration": { "start": 30, "stop": 20, "rpm_min": 500, "rpm_max": 900,
                               "table": [[50, 800], [40, 700]] },
              "params": { "minimum": 50 },
              "on_error": { "fixed": 20 } },
            "C/3": {},
            "p/1": { "role": "pump", "zero_rpm_allowed": true, "pump_ruled_out": true }
          },
          "profiles": [
            { "id": "standard", "name": "Standard", "assignments": {
                "c/1": { "mode": "curve", "curve": "rb" },
                "c/2": { "mode": "curve", "curve": "ra" },
                "p/1": { "mode": "curve", "curve": "lin" },
                "u/1": { "mode": "curve", "curve": "fr" },
                "x/1": { "mode": "curve", "curve": "gone" },
                "y/1": { "mode": "manual", "percent": 150 } } },
            { "id": "standard", "name": "", "assignments": {
                "p/1": { "mode": "manual", "percent": 10 } } },
            { "id": "Bad", "name": "B" }
          ],
          "active_profile": "nope"
        })
    }

    /// One more of everything than a file may hold.
    fn too_many_of_everything() -> Value {
        let sensors: Vec<Value> = (0..=crate::MAX_CUSTOM_SENSORS)
            .map(|n| {
                json!({ "id": format!("custom/s{n}"), "name": "S", "type": "time_average",
                        "sensor": "a/b", "window_s": 10 })
            })
            .collect();
        let mut curves: Vec<Value> = (0..crate::MAX_CURVES)
            .map(|n| json!({ "id": format!("f{n}"), "name": "F", "type": "flat", "percent": 10 }))
            .collect();
        let points: Vec<Value> = (0..=crate::MAX_POINTS).map(|n| json!([n, 50])).collect();
        curves.push(
            json!({ "id": "many", "name": "G", "type": "graph", "sensor": "a/b",
                            "points": points }),
        );
        let table: Vec<Value> = (0..=crate::MAX_TABLE).map(|n| json!([n, n])).collect();
        let mut controls = serde_json::Map::new();
        for n in 0..crate::MAX_CONTROLS {
            controls.insert(format!("c/{n}"), json!({}));
        }
        controls.insert(
            "c/calibrated".to_owned(),
            json!({ "calibration": { "start": 30, "stop": 20, "rpm_min": 0, "rpm_max": 100,
                                     "table": table } }),
        );
        let profiles: Vec<Value> = (0..=crate::MAX_PROFILES)
            .map(|n| json!({ "id": format!("p{n}"), "name": "P" }))
            .collect();
        json!({
          "schema_version": 1, "revision": 1,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "sensors": { "custom": sensors },
          "curves": curves,
          "controls": controls,
          "profiles": profiles
        })
    }

    /// Mixes nested one level deeper than they may be.
    fn nested_too_deep() -> Value {
        let mut curves = vec![
            json!({ "id": "f1", "name": "F", "type": "flat", "percent": 10 }),
            json!({ "id": "f2", "name": "F", "type": "flat", "percent": 20 }),
            json!({ "id": "d1", "name": "D", "type": "mix", "operation": "max",
                    "curves": ["f1", "f2"] }),
        ];
        for level in 2..=crate::MAX_MIX_DEPTH + 1 {
            curves.push(
                json!({ "id": format!("d{level}"), "name": "D", "type": "mix",
                                "operation": "max",
                                "curves": [format!("d{}", level - 1), "f1"] }),
            );
        }
        json!({
          "schema_version": 1, "revision": 1,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "curves": curves
        })
    }

    /// A mix and an output of one profile that take another profile's curve,
    /// and a curve whose profile does not exist (ADR-0193).
    fn across_profiles() -> Value {
        json!({
          "schema_version": 1, "revision": 1,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "curves": [
            { "type": "flat", "id": "theirs", "name": "T", "profile": "b", "percent": 50 },
            { "type": "mix", "id": "ours", "name": "M", "profile": "a",
              "operation": "max", "curves": ["theirs", "mine"] },
            { "type": "flat", "id": "mine", "name": "N", "profile": "a", "percent": 40 },
            { "type": "flat", "id": "lost", "name": "L", "profile": "gone", "percent": 50 }
          ],
          "profiles": [
            { "id": "a", "name": "A",
              "assignments": { "x/control/1": { "mode": "curve", "curve": "theirs" } } },
            { "id": "b", "name": "B" }
          ]
        })
    }

    /// A profile's outputs and mixes take its own curves only, and every
    /// curve names a profile there is (ADR-0193): each said where it is.
    #[test]
    fn a_curve_of_another_profile_is_refused_where_it_is_taken() {
        let issues = check(&unchecked(&across_profiles()));
        let found: Vec<(&str, Option<&str>)> = issues
            .iter()
            .map(|issue| (issue.path.as_str(), issue.code.as_deref()))
            .collect();
        assert_eq!(
            found,
            [
                ("curves[3].profile", Some("unknown_reference")),
                ("curves[1].curves[0]", Some("other_profile")),
                (
                    "profiles[0].assignments[x/control/1].curve",
                    Some("other_profile")
                ),
            ],
            "{issues:?}"
        );
        // The curve and the profile by their names (decided on 2026-11-21).
        assert_eq!(issues[1].params["profile"], IssueParam::from("B"));
        assert_eq!(issues[2].params["profile"], IssueParam::from("B"));
        assert_eq!(issues[1].params["id"], IssueParam::from("T"));
        assert_eq!(issues[2].params["id"], IssueParam::from("T"));

        // Each in its own profile, and nothing is said.
        let mut fixed = unchecked(&across_profiles());
        fixed.curves[0].set_profile("a");
        fixed.curves[3].set_profile("b");
        assert_eq!(check(&fixed), Vec::new());
    }

    /// A word a finding carries under `key`.
    #[track_caller]
    fn text(issue: &Issue, key: &str) -> String {
        match issue.params.get(key) {
            Some(IssueParam::Text(text)) => text.clone(),
            other => panic!("{key} is not a word: {other:?} in {issue:?}"),
        }
    }

    /// Decided on 2026-11-21: every finding that names a curve to a person
    /// names it by its name - in its parameter and in its English sentence -,
    /// and by its identifier only where the name is empty or blank. Where
    /// the identifier is what the finding is about, it stays: a curve that
    /// does not exist, and two curves under one identifier. Every path keeps
    /// its identifiers. Here what a curve refers to and what refers to it.
    #[test]
    fn the_findings_name_a_curve_by_its_name() {
        let references = within(&json!({
          "curves": [
            { "id": "fast", "name": "Schnell 2", "type": "flat", "percent": 1200,
              "output": "rpm" },
            { "id": "theirs", "name": "Ihre Kurve", "type": "flat", "percent": 50,
              "profile": "quiet" },
            { "id": "both", "name": "Kombi", "type": "mix", "operation": "max",
              "curves": ["fast", "theirs"] },
            { "id": "dup", "name": "Eins", "type": "flat", "percent": 30 },
            { "id": "dup", "name": "Zwei", "type": "flat", "percent": 40 }
          ],
          "profiles": [
            { "id": "standard", "name": "Standard", "assignments": {
                "a/control/1": { "mode": "curve", "curve": "fast" },
                "a/control/2": { "mode": "curve", "curve": "theirs" },
                "a/control/3": { "mode": "curve", "curve": "gone" } } },
            { "id": "quiet", "name": "Leise" }
          ]
        }));
        let rpm_in_a_mix = the_one_at(&references, "curves[2].curves[0]");
        assert_eq!(rpm_in_a_mix.code.as_deref(), Some("mix_input_rpm"));
        assert_eq!(text(&rpm_in_a_mix, "id"), "Schnell 2");
        assert!(
            rpm_in_a_mix
                .message
                .starts_with("\"Schnell 2\" works in rpm"),
            "{rpm_in_a_mix:?}"
        );
        for path in [
            "curves[2].curves[1]",
            "profiles[0].assignments[a/control/2].curve",
        ] {
            let theirs = the_one_at(&references, path);
            assert_eq!(theirs.code.as_deref(), Some("other_profile"), "{path}");
            assert_eq!(text(&theirs, "id"), "Ihre Kurve", "{path}");
            assert!(
                theirs
                    .message
                    .starts_with("\"Ihre Kurve\" belongs to the profile"),
                "{theirs:?}"
            );
        }
        let uncalibrated = the_one_at(&references, "profiles[0].assignments[a/control/1].curve");
        assert_eq!(uncalibrated.code.as_deref(), Some("rpm_needs_calibration"));
        assert_eq!(text(&uncalibrated, "curve"), "Schnell 2");
        assert!(
            uncalibrated
                .message
                .starts_with("\"Schnell 2\" works in rpm, and "),
            "{uncalibrated:?}"
        );
        // No such curve, and one identifier for two: the identifier.
        let gone = the_one_at(&references, "profiles[0].assignments[a/control/3].curve");
        assert_eq!(gone.code.as_deref(), Some("unknown_reference"));
        assert_eq!(text(&gone, "id"), "gone");
        let twice = the_one_at(&references, "curves[4].id");
        assert_eq!(twice.code.as_deref(), Some("duplicate_id"));
        assert_eq!(text(&twice, "id"), "dup");
    }

    /// The same for the mixes (decided on 2026-11-21): two that feed each
    /// other, one of them without a name, and one nested too deep.
    #[test]
    fn the_findings_about_mixes_name_a_curve_by_its_name() {
        let circle = within(&json!({ "curves": [
            { "id": "ring-a", "name": "Kreis A", "type": "mix", "operation": "max",
              "curves": ["ring-b", "plain"] },
            { "id": "ring-b", "name": "  ", "type": "mix", "operation": "max",
              "curves": ["ring-a", "plain"] },
            flat("plain")
        ] }));
        let fed = the_one_at(&circle, "curves[0].curves");
        assert_eq!(fed.code.as_deref(), Some("mix_cycle"));
        assert_eq!(text(&fed, "id"), "Kreis A");
        assert!(
            fed.message.starts_with("\"Kreis A\" feeds itself"),
            "{fed:?}"
        );
        assert_eq!(
            text(&the_one_at(&circle, "curves[1].curves"), "id"),
            "ring-b"
        );

        // Mixes one level deeper than they may be.
        let mut levels = vec![
            flat("f1"),
            flat("f2"),
            json!({ "id": "d1", "name": "Ebene 1", "type": "mix", "operation": "max",
                    "curves": ["f1", "f2"] }),
        ];
        for level in 2..=super::MAX_MIX_DEPTH + 1 {
            levels.push(
                json!({ "id": format!("d{level}"), "name": format!("Ebene {level}"),
                                "type": "mix", "operation": "max",
                                "curves": [format!("d{}", level - 1), "f1"] }),
            );
        }
        let deepest = format!("curves[{}].curves", levels.len() - 1);
        let deep = the_one_at(&within(&json!({ "curves": levels })), &deepest);
        assert_eq!(deep.code.as_deref(), Some("mix_too_deep"));
        assert_eq!(
            text(&deep, "id"),
            format!("Ebene {}", super::MAX_MIX_DEPTH + 1)
        );
        assert!(
            deep.message
                .ends_with(&format!("\"Ebene {}\" nests 5", super::MAX_MIX_DEPTH + 1)),
            "{deep:?}"
        );
    }

    /// The same for a ring of syncs (decided on 2026-11-21): two that follow
    /// each other, one of them without a name - one finding for each, at the
    /// profile's path.
    #[test]
    fn a_sync_ring_names_its_curves_by_their_names() {
        let ring = within(&json!({
          "curves": [
            { "id": "ra", "name": "Folgt Gehäuse", "type": "sync", "control": "c/1",
              "offset": { "kind": "absolute", "percent": 0 } },
            { "id": "rb", "name": "", "type": "sync", "control": "c/2",
              "offset": { "kind": "absolute", "percent": 0 } }
          ],
          "profiles": [{ "id": "standard", "name": "Standard", "assignments": {
            "c/1": { "mode": "curve", "curve": "rb" },
            "c/2": { "mode": "curve", "curve": "ra" } } }]
        }));
        let rings: Vec<Issue> = check(&ring)
            .into_iter()
            .filter(|issue| issue.code.as_deref() == Some("sync_ring"))
            .collect();
        let named: Vec<String> = rings.iter().map(|issue| text(issue, "id")).collect();
        assert_eq!(named, ["Folgt Gehäuse", "rb"], "{rings:?}");
        assert!(
            rings
                .iter()
                .all(|issue| issue.path == "profiles[0].assignments"),
            "{rings:?}"
        );
        assert!(
            rings[0].message.starts_with(
                "\"Folgt Gehäuse\" follows a control that is driven by \"Folgt Gehäuse\" again"
            ),
            "{rings:?}"
        );
    }

    /// Decided on 2026-11-21: a finding names a profile and an output as it
    /// names a curve - by the name the file gives it, in its parameter and
    /// in its English sentence, and by its identifier only where that name
    /// is empty or blank, or where the file gives the output none.
    #[test]
    fn the_findings_name_a_profile_and_an_output_by_their_names() {
        let document = within(&json!({
          "curves": [
            { "id": "fast", "name": "Schnell", "type": "flat", "percent": 1200,
              "output": "rpm" },
            { "id": "theirs", "name": "Ihre Kurve", "type": "flat", "percent": 50,
              "profile": "quiet" },
            { "id": "other", "name": "Andere", "type": "flat", "percent": 50,
              "profile": "nameless" },
            { "id": "both", "name": "Kombi", "type": "mix", "operation": "max",
              "curves": ["theirs"] }
          ],
          "controls": {
            "a/control/1": { "name": "Gehäuse hinten" },
            "a/control/2": { "name": " " }
          },
          "profiles": [
            { "id": "standard", "name": "Standard", "assignments": {
                "a/control/1": { "mode": "curve", "curve": "fast" },
                "a/control/2": { "mode": "curve", "curve": "fast" },
                "a/control/3": { "mode": "curve", "curve": "fast" },
                "a/control/4": { "mode": "curve", "curve": "theirs" },
                "a/control/5": { "mode": "curve", "curve": "other" } } },
            { "id": "quiet", "name": "Leise" },
            { "id": "nameless", "name": "" }
          ]
        }));
        for path in [
            "curves[3].curves[0]",
            "profiles[0].assignments[a/control/4].curve",
        ] {
            let theirs = the_one_at(&document, path);
            assert_eq!(theirs.code.as_deref(), Some("other_profile"), "{path}");
            assert_eq!(text(&theirs, "profile"), "Leise", "{path}");
            assert!(
                theirs
                    .message
                    .starts_with("\"Ihre Kurve\" belongs to the profile \"Leise\", and "),
                "{theirs:?}"
            );
        }
        let nameless = the_one_at(&document, "profiles[0].assignments[a/control/5].curve");
        assert_eq!(text(&nameless, "profile"), "nameless");
        assert!(
            nameless
                .message
                .starts_with("\"Andere\" belongs to the profile \"nameless\", and "),
            "{nameless:?}"
        );

        let named = the_one_at(&document, "profiles[0].assignments[a/control/1].curve");
        assert_eq!(named.code.as_deref(), Some("rpm_needs_calibration"));
        assert_eq!(text(&named, "control"), "Gehäuse hinten");
        assert!(
            named
                .message
                .starts_with("\"Schnell\" works in rpm, and \"Gehäuse hinten\" has no calibration"),
            "{named:?}"
        );
        for (control, why) in [("a/control/2", "a blank name"), ("a/control/3", "no entry")] {
            let unnamed = the_one_at(
                &document,
                &format!("profiles[0].assignments[{control}].curve"),
            );
            assert_eq!(text(&unnamed, "control"), control, "{why}");
            assert!(
                unnamed
                    .message
                    .contains(&format!("and \"{control}\" has no calibration")),
                "{why}: {unnamed:?}"
            );
        }
    }

    /// Where the identifier of a profile or an output is what is wrong, the
    /// finding keeps it, whatever the thing is called: a profile that does
    /// not exist has no name, two profiles under one identifier are told
    /// apart by nothing else, and an output's identifier that is not well
    /// formed is wrong as written.
    #[test]
    fn a_finding_about_a_profile_s_or_an_output_s_identifier_keeps_it() {
        let document = within(&json!({
          "curves": [
            { "id": "lost", "name": "Verloren", "type": "flat", "percent": 50,
              "profile": "gone" }
          ],
          "controls": { "a//b": { "name": "Vorne" } },
          "profiles": [
            { "id": "standard", "name": "Standard", "assignments": {
                "x": { "mode": "auto" } } },
            { "id": "standard", "name": "Leise" }
          ],
          "active_profile": "laut"
        }));
        let gone = the_one_at(&document, "curves[0].profile");
        assert_eq!(gone.code.as_deref(), Some("unknown_reference"));
        assert_eq!(text(&gone, "id"), "gone");
        let active = the_one_at(&document, "active_profile");
        assert_eq!(text(&active, "id"), "laut");
        let twice = the_one_at(&document, "profiles[1].id");
        assert_eq!(twice.code.as_deref(), Some("duplicate_id"));
        assert_eq!(text(&twice, "id"), "standard");
        let malformed = the_one_at(&document, "controls[a//b]");
        assert_eq!(malformed.code.as_deref(), Some("hardware_id_empty_segment"));
        assert_eq!(text(&malformed, "id"), "a//b");
        let short = the_one_at(&document, "profiles[0].assignments[x]");
        assert_eq!(short.code.as_deref(), Some("hardware_id_too_short"));
        assert_eq!(text(&short, "id"), "x");
    }

    /// The codes are the names serde writes, and no two are the same.
    #[test]
    fn every_code_has_one_name_and_it_is_the_one_on_the_wire() {
        let mut names = BTreeSet::new();
        for code in IssueCode::ALL {
            assert_eq!(
                serde_json::to_value(code).expect("a name"),
                Value::String(code.as_str().to_owned())
            );
            assert!(names.insert(code.as_str()), "{code} twice");
            // The keys are listed sorted, the way a map writes them.
            let mut sorted = code.keys().to_vec();
            sorted.sort_unstable();
            assert_eq!(sorted, code.keys(), "{code}");
        }
        assert_eq!(names.len(), IssueCode::ALL.len());
    }

    /// Every code the check can give is given by one of these documents, and so
    /// held to its keys at least once.
    #[test]
    fn every_code_the_check_can_give_is_given_with_its_keys() {
        let mut seen = BTreeSet::new();
        for document in [
            everything_wrong(),
            too_many_of_everything(),
            too_many_inside(),
            nested_too_deep(),
            across_profiles(),
            programs_wrong(),
        ] {
            seen.extend(codes(&check(&unchecked(&document))));
        }
        let temperatures =
            check_temperatures(&unchecked(&everything_wrong()), |id| Some(id != "a/b"));
        seen.extend(codes(&temperatures));
        // The places, which the service keeps beside the configuration now
        // (ADR-0228) and checks with the same rules.
        let places: crate::Places = serde_json::from_value(json!({ "drives": [
            { "slot": 70000, "fingerprint": "abc" },
            { "slot": 70000, "fingerprint": "abc" }
        ] }))
        .expect("places");
        seen.extend(codes(&super::check_places(&places)));
        // The rule that needs the machine (ADR-0109): a flat twenty per cent
        // on a drive, checked by a machine that knows nothing.
        let timid = unchecked(&json!({
          "schema_version": 1, "revision": 1,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "curves": [{ "id": "quiet", "name": "Leise", "type": "graph",
            "sensor": "storage/0/temp/composite", "points": [[30, 20], [100, 20]] }]
        }));
        seen.extend(codes(&super::check_heat(&timid, &super::Heat::default())));
        // The three of ADR-0253: a duty of nought by hand, a curve "Fest" at
        // nought, and an offset that takes a curve to nought in the heat -
        // and the offsets that take a curve "Fest" and a duty by hand to
        // nought (decided on 2026-11-21).
        let still = unchecked(&json!({
          "schema_version": 1, "revision": 1,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "curves": [
            { "id": "still", "name": "Still", "type": "flat", "percent": 0 },
            { "id": "low", "name": "Low", "type": "flat", "percent": 20 },
            { "id": "warm", "name": "Warm", "type": "graph",
              "sensor": "storage/0/temp/composite", "points": [[30, 30], [70, 70]] }
          ],
          "controls": {
            "a/control/2": { "params": { "offset": -80 } },
            "a/control/3": { "params": { "offset": -20 } },
            "a/control/4": { "params": { "offset": -20 } }
          },
          "profiles": [{ "id": "standard", "name": "Standard", "assignments": {
            "a/control/1": { "mode": "manual", "percent": 0 },
            "a/control/2": { "mode": "curve", "curve": "warm" },
            "a/control/3": { "mode": "curve", "curve": "low" },
            "a/control/4": { "mode": "manual", "percent": 20 } } }]
        }));
        seen.extend(codes(&check(&still)));
        seen.extend(codes(&super::check_heat(&still, &super::Heat::default())));
        // A file sensor named, no longer read (ADR-0224).
        let filed = unchecked(&json!({
          "schema_version": 1, "revision": 1,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "sensors": { "overview": ["file/wasser"] }
        }));
        seen.extend(codes(&check(&filed)));
        seen.extend(codes(
            &crate::from_json(r#"{"schema_version":0,"revision":1}"#)
                .err()
                .and_then(|error| match error {
                    crate::ConfigError::Invalid(issues) => Some(issues),
                    _ => None,
                })
                .expect("refused for its version"),
        ));

        // Made elsewhere, by whoever reads a file or answers for this
        // machine: the window and the service (`hwcockpit-ui`, `hwcockpitd`).
        let elsewhere = [
            IssueCode::Malformed,
            IssueCode::ForeignHardware,
            IssueCode::ForeignBoard,
            IssueCode::FileUnusable,
        ];
        let missing: Vec<IssueCode> = IssueCode::ALL
            .into_iter()
            .filter(|code| !seen.contains(code) && !elsewhere.contains(code))
            .collect();
        assert!(missing.is_empty(), "never given: {missing:?}");
    }

    /// ADR-0006: an operator is a SID, named once, and a file names at most
    /// [`crate::MAX_OPERATORS`] of them.
    #[test]
    fn an_operator_is_a_sid_and_is_named_once() {
        let mut config = Config::default();
        config.security.operators = vec![
            "S-1-5-21-1-2-3-1001".to_owned(),
            "PC\\operator".to_owned(),
            "s-1-5-21-1-2-3-1001".to_owned(),
            " ".to_owned(),
            "S-1-5-32-545".to_owned(),
        ];
        let issues = check(&config);
        let found: Vec<(&str, Option<&str>)> = issues
            .iter()
            .map(|issue| (issue.path.as_str(), issue.code.as_deref()))
            .collect();
        assert_eq!(
            found,
            [
                ("security.operators[1]", Some("sid_malformed")),
                ("security.operators[2]", Some("duplicate_id")),
                ("security.operators[3]", Some("empty")),
            ]
        );

        config.security.operators = (0..=crate::MAX_OPERATORS)
            .map(|n| format!("S-1-5-21-1-2-3-{n}"))
            .collect();
        let issues = check(&config);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].code.as_deref(), Some("too_many"));
        assert_eq!(issues[0].path, "security.operators");
    }

    /// The same SID with blanks around it grants the same as without them
    /// (`Security::names_any` trims), so it is named twice either way round.
    #[test]
    fn an_operator_with_blanks_around_it_is_the_same_operator() {
        let mut config = Config::default();
        config.security.operators = vec![
            "S-1-5-32-545".to_owned(),
            " s-1-5-32-545 ".to_owned(),
            " S-1-5-21-1-2-3-1001".to_owned(),
            "S-1-5-21-1-2-3-1001".to_owned(),
        ];
        let found: Vec<(String, Option<String>)> = check(&config)
            .into_iter()
            .map(|issue| (issue.path, issue.code))
            .collect();
        assert_eq!(
            found,
            [
                (
                    "security.operators[1]".to_owned(),
                    Some("duplicate_id".to_owned())
                ),
                (
                    "security.operators[3]".to_owned(),
                    Some("duplicate_id".to_owned())
                ),
            ]
        );
    }

    /// The case of as many SIDs as a frame of 4 MiB holds, which any reader may
    /// send to `config.validate`. Each was compared with a fresh copy of all
    /// before it, and 40 000 of them took 77 s in a release build. Refused for
    /// their number, at once, and with one finding rather than one each.
    #[test]
    fn a_frame_full_of_operators_is_refused_at_once() {
        let mut config = Config::default();
        config.security.operators = (0..250_000).map(|n| format!("S-1-5-21-{n}")).collect();

        let started = std::time::Instant::now();
        let issues = check(&config);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(1),
            "took {:?}",
            started.elapsed()
        );

        let codes: Vec<(&str, Option<&str>)> = issues
            .iter()
            .map(|issue| (issue.path.as_str(), issue.code.as_deref()))
            .collect();
        assert_eq!(codes, [("security.operators", Some("too_many"))]);
    }

    /// One program allowed with a sensor of each kind (ADR-0214), as the
    /// service writes it.
    fn a_program(id: &str, account: &str) -> crate::ApiClient {
        crate::ApiClient {
            id: id.to_owned(),
            name: "Wasser-Brücke".to_owned(),
            account: account.to_owned(),
            validity_s: crate::DEFAULT_VALIDITY_S,
            sensors: [
                ("wasser-ein", crate::ExternalKind::Temperature),
                ("pumpe", crate::ExternalKind::Speed),
                ("durchfluss", crate::ExternalKind::Flow),
            ]
            .into_iter()
            .map(|(id, kind)| crate::ExternalSensor {
                id: id.to_owned(),
                name: id.to_owned(),
                kind,
            })
            .collect(),
        }
    }

    /// Programs with everything wrong that can be wrong with one, and every
    /// count within its limit.
    fn programs_wrong() -> Value {
        json!({
          "schema_version": 1, "revision": 1,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "api_clients": [
            { "id": "Wasser Brücke", "name": "", "account": "PC\\operator", "validity_s": 4,
              "sensors": [
                { "id": "wasser_ein", "name": "Wasser ein", "kind": "temperature" },
                { "id": "aus", "name": "", "kind": "temperature" },
                { "id": "aus", "name": "Wasser aus", "kind": "flow" }
              ] },
            { "id": "loop", "name": "Loop", "account": " ", "validity_s": 301 },
            { "id": "loop", "name": "Loop", "account": "S-1-5-21-1-2-3-1002",
              "sensors": [{ "id": "", "name": "Leer", "kind": "speed" }] }
          ]
        })
    }

    /// ADR-0214: a program's identifier and its sensors', its name, its
    /// account and its time are each held to their shape where they are.
    #[test]
    fn a_program_is_held_to_its_shape() {
        let config = unchecked(&programs_wrong());

        assert_eq!(
            found(&config),
            [
                "api_clients[0].id: external_id_malformed",
                "api_clients[0].name: empty",
                "api_clients[0].account: sid_malformed",
                "api_clients[0].validity_s: out_of_range",
                "api_clients[0].sensors[0].id: external_id_malformed",
                "api_clients[0].sensors[1].name: empty",
                "api_clients[0].sensors[2].id: duplicate_id",
                "api_clients[1].account: empty",
                "api_clients[1].validity_s: out_of_range",
                "api_clients[2].id: duplicate_id",
                "api_clients[2].sensors[0].id: external_id_malformed",
            ]
        );
        let issues = check(&config);
        let duplicate = &issues[9];
        assert_eq!(duplicate.params["what"], IssueParam::Text("program".into()));
        let sensor = &issues[6];
        assert_eq!(
            sensor.params["what"],
            IssueParam::Text("external_sensor".into())
        );
    }

    /// ADR-0224: a file sensor named anywhere a sensor is named - a curve, a
    /// custom sensor's input, the overview, a name given - is a warning at
    /// that place, never a refusal; a sensor whose prefix only begins with
    /// the word is not one.
    #[test]
    fn a_file_sensor_named_is_a_warning_and_nothing_more() {
        let config = within(&json!({
            "sensors": {
                "overview": ["file/wasser"],
                "custom": [{ "id": "custom/w", "name": "W", "type": "time_average",
                             "sensor": "file/wasser", "window_s": 10 }]
            },
            "curves": [{ "id": "c", "name": "C", "type": "graph", "profile": "standard",
                         "sensor": "file/luft", "points": [[30, 20], [50, 60]] },
                       { "id": "d", "name": "D", "type": "graph", "profile": "standard",
                         "sensor": "files/luft", "points": [[30, 20], [50, 60]] }]
        }));
        let issues = check(&config);
        assert!(
            issues.iter().all(|issue| issue.level == crate::Level::Warn),
            "{issues:?}"
        );
        let mut found: Vec<&str> = issues
            .iter()
            .filter(|issue| issue.code.as_deref() == Some(IssueCode::FileSensorGone.as_str()))
            .map(|issue| issue.path.as_str())
            .collect();
        found.sort_unstable();
        assert_eq!(
            found,
            [
                "curves[0].sensor",
                "sensors.custom[0].sensor",
                "sensors.overview[0]"
            ]
        );
        let named: Vec<&IssueParam> = issues
            .iter()
            .filter_map(|issue| issue.params.get("id"))
            .collect();
        assert!(
            named.contains(&&IssueParam::Text("file/luft".to_owned())),
            "{issues:?}"
        );
    }

    /// ADR-0214: eight programs of 32 sensors each, identifiers of 32
    /// characters and times of 5 and 300 s are allowed - and one more of any of
    /// them is not.
    #[test]
    fn a_program_may_reach_every_limit_and_no_further() {
        let full = |sensors: usize| {
            let mut client = a_program("p", "S-1-5-21-1-2-3-1001");
            client.sensors = (0..sensors)
                .map(|n| crate::ExternalSensor {
                    id: format!("s{n}"),
                    name: format!("S{n}"),
                    kind: crate::ExternalKind::Temperature,
                })
                .collect();
            client
        };
        let mut config = Config {
            api_clients: (0..crate::MAX_API_CLIENTS)
                .map(|n| crate::ApiClient {
                    id: format!("{n}{}", "p".repeat(crate::MAX_EXTERNAL_ID - 1)),
                    ..full(crate::MAX_EXTERNAL_SENSORS)
                })
                .collect(),
            ..Config::default()
        };
        config.api_clients[0].validity_s = crate::MIN_VALIDITY_S;
        config.api_clients[1].validity_s = crate::MAX_VALIDITY_S;
        config.api_clients[2].sensors[0].id = "s".repeat(crate::MAX_EXTERNAL_ID);
        assert_eq!(found(&config), Vec::<String>::new());

        let mut more = config.clone();
        more.api_clients.push(full(1));
        assert_eq!(found(&more), ["api_clients: too_many"]);

        let mut more = config.clone();
        more.api_clients[3] = full(crate::MAX_EXTERNAL_SENSORS + 1);
        assert_eq!(found(&more), ["api_clients[3].sensors: too_many"]);

        for (validity_s, max_or_min) in [
            (crate::MIN_VALIDITY_S - 1, crate::MIN_VALIDITY_S),
            (crate::MAX_VALIDITY_S + 1, crate::MAX_VALIDITY_S),
        ] {
            let mut more = config.clone();
            more.api_clients[0].validity_s = validity_s;
            assert_eq!(
                found(&more),
                ["api_clients[0].validity_s: out_of_range"],
                "{validity_s}"
            );
            let issues = check(&more);
            assert!(
                [&issues[0].params["min"], &issues[0].params["max"]]
                    .contains(&&IssueParam::from(max_or_min))
            );
        }

        let mut longer = config.clone();
        longer.api_clients[0].id = "p".repeat(crate::MAX_EXTERNAL_ID + 1);
        longer.api_clients[1].sensors[0].id = "s".repeat(crate::MAX_EXTERNAL_ID + 1);
        assert_eq!(
            found(&longer),
            [
                "api_clients[0].id: external_id_malformed",
                "api_clients[1].sensors[0].id: external_id_malformed",
            ]
        );
    }

    /// ADR-0214: one program per identifier, whatever the account - the
    /// same name under another account would stand under the same
    /// `ext/<program>/`.
    #[test]
    fn a_name_another_account_has_taken_is_refused() {
        let mut config = Config {
            api_clients: vec![
                a_program("wasser-bruecke", "S-1-5-21-1-2-3-1001"),
                a_program("wasser-bruecke", "S-1-5-21-1-2-3-1002"),
            ],
            ..Config::default()
        };

        assert_eq!(found(&config), ["api_clients[1].id: duplicate_id"]);

        config.api_clients[1].id = "wasser-bruecke-2".to_owned();
        assert_eq!(found(&config), Vec::<String>::new());
    }

    /// The limit on the programs' sensors: a frame's worth of them in one
    /// program is refused for the count alone, at once.
    #[test]
    fn a_frame_full_of_a_program_s_sensors_is_refused_at_once() {
        let mut config = Config::default();
        let mut client = a_program("p", "x");
        client.sensors = vec![client.sensors[0].clone(); 250_000];
        config.api_clients = vec![client];

        let started = std::time::Instant::now();
        let issues = check(&config);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(1),
            "took {:?}",
            started.elapsed()
        );
        assert_eq!(
            issues
                .iter()
                .map(|issue| (issue.path.as_str(), issue.code.as_deref()))
                .collect::<Vec<_>>(),
            [("api_clients[0].sensors", Some("too_many"))]
        );
    }

    /// A file without programs writes no section, and one with them reads
    /// back as it was written.
    #[test]
    fn the_programs_are_written_and_read_back_and_absent_when_there_are_none() {
        let written = serde_json::to_value(Config::default()).expect("JSON");
        assert!(written.get("api_clients").is_none(), "{written}");

        let config = Config {
            api_clients: vec![a_program("wasser-bruecke", "S-1-5-21-1-2-3-1001")],
            ..Config::default()
        };
        let written = serde_json::to_value(&config).expect("JSON");
        assert_eq!(written["api_clients"][0]["validity_s"], 30);
        assert_eq!(written["api_clients"][0]["sensors"][2]["kind"], "flow");
        let read: Config = serde_json::from_value(written).expect("a configuration");
        assert_eq!(read, config);
    }

    /// The numbers are said as the file wrote them, and the words as the
    /// interface looks them up.
    #[test]
    fn a_range_says_its_bounds_what_was_found_and_its_unit() {
        let mut config = Config::default();
        config.general.cycle_ms = 5;
        let issues = check(&config);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(
            serde_json::to_value(&issues[0]).expect("JSON"),
            json!({
                "path": "general.cycle_ms",
                "message": "must be between 100 and 10000, found 5",
                "code": "out_of_range",
                "params": { "min": 100.0, "max": 10000.0, "found": 5.0, "unit": "milliseconds" }
            })
        );
    }

    /// A tenth is sent as a tenth, not as the float nearest to it widened.
    /// The overview's choice and the names given to sensors are checked for
    /// shape, and a sensor chosen twice is named (ADR-0159).
    #[test]
    fn the_overview_s_choice_and_the_names_are_checked() {
        let document = json!({
          "schema_version": 1, "revision": 1,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "sensors": {
            "overview": ["lpc/nct6779d/temp/1", "lpc/nct6779d/temp/1", "Bad Id"],
            "names": { "lpc/nct6779d/temp/2": "", "lpc/nct6779d/fan/0": "CPU-Lüfter" }
          }
        });
        let issues = check(&unchecked(&document));
        let at = |path: &str| {
            issues
                .iter()
                .filter(|issue| issue.path == path)
                .filter_map(|issue| issue.code.as_deref())
                .collect::<Vec<_>>()
        };
        assert_eq!(at("sensors.overview[1]"), ["duplicate_id"]);
        assert!(!at("sensors.overview[2]").is_empty(), "{issues:?}");
        assert_eq!(at("sensors.names.lpc/nct6779d/temp/2"), ["empty"]);
        assert_eq!(at("sensors.names.lpc/nct6779d/fan/0"), [] as [&str; 0]);
        assert_eq!(at("sensors.overview[0]"), [] as [&str; 0]);
    }

    #[test]
    fn a_fraction_is_sent_as_it_was_written() {
        let document = json!({
          "schema_version": 1, "revision": 1,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "curves": [{ "id": "g", "name": "G", "type": "graph", "sensor": "a/b",
                       "points": [[30.1, 20], [40, 100.1]] }]
        });
        let issues = check(&unchecked(&document));
        let found = issues
            .iter()
            .find(|issue| issue.path == "curves[0].points[1][1]")
            .and_then(|issue| issue.params.get("found"))
            .expect("the duty over a hundred");
        assert_eq!(serde_json::to_value(found).expect("JSON"), json!(100.1));
    }

    /// An issue from a build that knew no codes and no parameters reads as
    /// it always did, and one with a code this build does not know reads as
    /// well - with that code kept (ADR-0086).
    #[test]
    fn issues_without_codes_and_with_unknown_ones_are_read() {
        let old: Issue =
            serde_json::from_value(json!({ "path": "x", "message": "m" })).expect("an old issue");
        assert_eq!(old.code, None);
        assert!(old.params.is_empty());

        let newer: Issue = serde_json::from_value(json!({
            "path": "x", "message": "m", "code": "something_new",
            "params": { "count": 3, "what": "thing" }
        }))
        .expect("a newer issue");
        assert_eq!(newer.code.as_deref(), Some("something_new"));
        assert_eq!(newer.params.len(), 2);

        // And nothing is written that an older reader did not know before,
        // where there is nothing to say.
        let plain = serde_json::to_value(Issue {
            path: "x".to_owned(),
            message: "m".to_owned(),
            level: super::Level::Deny,
            code: None,
            params: std::collections::BTreeMap::new(),
        })
        .expect("JSON");
        assert_eq!(plain, json!({ "path": "x", "message": "m" }));
    }

    /// The English stays what it was: it is what logs and the command line
    /// show, and what bug reports quote.
    #[test]
    fn the_english_is_unchanged() {
        let issues = check(&unchecked(&too_many_of_everything()));
        let said: BTreeSet<&str> = issues.iter().map(|issue| issue.message.as_str()).collect();
        for expected in [
            "at most 64 custom sensors, found 65",
            "at most 128 curves, found 129",
            "at most 128 controls, found 129",
            "at most 32 profiles, found 33",
        ] {
            assert!(said.contains(expected), "{expected} in {said:?}");
        }

        // The lists inside an entry, said where the top ones are within their
        // limits - past them, nothing else is checked.
        let issues = check(&unchecked(&too_many_inside()));
        let said: BTreeSet<&str> = issues.iter().map(|issue| issue.message.as_str()).collect();
        for expected in ["at most 32 points, found 33", "at most 64 points, found 65"] {
            assert!(said.contains(expected), "{expected} in {said:?}");
        }
    }

    /// A file past a top-level limit is refused for that and nothing else, at
    /// once, however much else is in it.
    #[test]
    fn a_file_past_a_limit_is_refused_for_it_alone() {
        let issues = check(&unchecked(&too_many_of_everything()));
        assert!(
            issues
                .iter()
                .all(|issue| issue.code.as_deref() == Some("too_many")),
            "{issues:?}"
        );
        assert_eq!(issues.len(), 4, "{issues:?}");

        // A million malformed operators: one finding, not a million.
        let mut config = Config::default();
        config.security.operators = vec!["x".to_owned(); 1_000_000];
        let started = std::time::Instant::now();
        let issues = check(&config);
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        assert_eq!(issues.len(), 1, "{issues:?}");
    }

    /// Lists inside an entry past their limits: a graph's points and a
    /// calibration's table, with every top-level list within its own.
    fn too_many_inside() -> Value {
        let points: Vec<Value> = (0..=crate::MAX_POINTS).map(|n| json!([n, 50])).collect();
        let table: Vec<Value> = (0..=crate::MAX_TABLE).map(|n| json!([n, n])).collect();
        json!({
          "schema_version": 1, "revision": 1,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "curves": [{ "id": "many", "name": "G", "type": "graph", "sensor": "a/b",
                       "points": points }],
          "controls": { "c/calibrated": {
              "calibration": { "start": 30, "stop": 20, "rpm_min": 0, "rpm_max": 100,
                               "table": table } } }
        })
    }

    /// A document that is right in every respect, with the sections of
    /// `extra` in it: the standard profile, active, and every curve that
    /// names no profile of its own in that one.
    fn within(extra: &Value) -> Config {
        let mut document = json!({
          "schema_version": 1, "revision": 1,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "profiles": [{ "id": "standard", "name": "Standard" }],
          "active_profile": "standard"
        });
        for (key, value) in extra.as_object().expect("sections by name") {
            document[key] = value.clone();
        }
        if let Some(curves) = document.get_mut("curves").and_then(Value::as_array_mut) {
            for curve in curves {
                curve
                    .as_object_mut()
                    .expect("a curve")
                    .entry("profile")
                    .or_insert_with(|| json!("standard"));
            }
        }
        unchecked(&document)
    }

    /// Each finding as `path: code`, in the order the check made them.
    fn found(config: &Config) -> Vec<String> {
        check(config)
            .into_iter()
            .map(|issue| format!("{}: {}", issue.path, issue.code.unwrap_or_default()))
            .collect()
    }

    /// A flat curve in percent, for a mix to take or a list to fill.
    fn flat(id: &str) -> Value {
        json!({ "id": id, "name": "F", "type": "flat", "percent": 50 })
    }

    /// The finding at `path`, which there must be exactly one of.
    fn the_one_at(config: &Config, path: &str) -> Issue {
        let mut at: Vec<Issue> = check(config)
            .into_iter()
            .filter(|issue| issue.path == path)
            .collect();
        assert_eq!(at.len(), 1, "one finding at {path}: {at:?}");
        at.remove(0)
    }

    #[test]
    fn a_code_is_shown_by_its_name_on_the_wire() {
        for code in IssueCode::ALL {
            assert_eq!(code.to_string(), code.as_str());
        }
    }

    /// Two parameters are equal when they are the same kind and say the same.
    #[test]
    fn parameters_are_equal_only_by_kind_and_value() {
        use super::IssueParam;
        assert_eq!(IssueParam::from(1.5_f32), IssueParam::Number(1.5));
        assert_ne!(IssueParam::Number(1.0), IssueParam::Number(2.0));
        assert_ne!(IssueParam::from("a"), IssueParam::from("b"));
        assert_ne!(IssueParam::from("1"), IssueParam::Number(1.0));
        assert_ne!(IssueParam::Number(1.0), IssueParam::from("1"));
    }

    /// JSON has no such number and would write `null`.
    #[test]
    fn a_number_that_is_not_finite_travels_as_its_word() {
        use super::IssueParam;
        assert_eq!(IssueParam::from(f32::NAN), IssueParam::from("NaN"));
        assert_eq!(IssueParam::from(f32::INFINITY), IssueParam::from("inf"));
        assert_eq!(
            serde_json::to_value(IssueParam::from(f32::NAN)).expect("JSON"),
            json!("NaN")
        );
    }

    /// A refusal is written as an issue always was; a warning says so.
    #[test]
    fn a_warning_says_its_level_and_a_refusal_does_not() {
        let warning =
            serde_json::to_value(Issue::warning("x", IssueCode::CurveFalls, "m")).expect("JSON");
        assert_eq!(warning["level"], json!("warn"));
        let refusal = serde_json::to_value(Issue::deny("x", IssueCode::Empty, "m")).expect("JSON");
        assert_eq!(refusal.get("level"), None);
    }

    #[test]
    fn the_history_is_held_to_a_day() {
        let mut config = Config::default();
        config.general.history_minutes = 24 * 60;
        assert_eq!(check(&config), Vec::new());
        config.general.history_minutes = 24 * 60 + 1;
        assert_eq!(found(&config), ["general.history_minutes: too_large"]);
    }

    /// Every list a file may hold, each filled exactly to its limit, and
    /// nothing said about any of them.
    #[test]
    fn every_list_may_be_filled_to_its_limit() {
        let operators: Vec<String> = (0..crate::MAX_OPERATORS)
            .map(|n| format!("S-1-5-21-1-2-3-{}", 1000 + n))
            .collect();
        let overview: Vec<String> = (0..super::MAX_OVERVIEW_SENSORS)
            .map(|n| format!("lpc/x/temp/{n}"))
            .collect();
        let names: serde_json::Map<String, Value> = (0..super::MAX_SENSOR_NAMES)
            .map(|n| (format!("lpc/x/temp/{n}"), json!("N")))
            .collect();
        let custom: Vec<Value> = (0..super::MAX_CUSTOM_SENSORS)
            .map(|n| {
                json!({ "id": format!("custom/s{n}"), "name": "S", "type": "time_average",
                        "sensor": "a/b", "window_s": 10 })
            })
            .collect();
        let curves: Vec<Value> = (0..super::MAX_CURVES)
            .map(|n| flat(&format!("f{n}")))
            .collect();
        let controls: serde_json::Map<String, Value> = (0..super::MAX_CONTROLS)
            .map(|n| (format!("c/{n}"), json!({})))
            .collect();
        let mut profiles = vec![json!({ "id": "standard", "name": "Standard" })];
        profiles.extend(
            (1..super::MAX_PROFILES).map(|n| json!({ "id": format!("p{n}"), "name": "P" })),
        );

        let config = within(&json!({
          "security": { "operators": operators },
          "sensors": { "overview": overview, "names": names, "custom": custom },
          "curves": curves,
          "controls": controls,
          "profiles": profiles
        }));
        assert_eq!(check(&config), Vec::new());
    }

    /// Two syncs that follow each other, in a file with as many curves and
    /// profiles as it may hold: the ring is found there as well.
    #[test]
    fn a_ring_is_found_in_a_file_filled_to_its_limits() {
        let mut curves = vec![
            json!({ "id": "ra", "name": "R", "type": "sync", "control": "c/1",
                    "offset": { "kind": "absolute", "percent": 0 } }),
            json!({ "id": "rb", "name": "R", "type": "sync", "control": "c/2",
                    "offset": { "kind": "absolute", "percent": 0 } }),
        ];
        curves.extend((2..super::MAX_CURVES).map(|n| flat(&format!("f{n}"))));
        let mut profiles = vec![
            json!({ "id": "standard", "name": "Standard", "assignments": {
            "c/1": { "mode": "curve", "curve": "rb" },
            "c/2": { "mode": "curve", "curve": "ra" } } }),
        ];
        profiles.extend(
            (1..super::MAX_PROFILES).map(|n| json!({ "id": format!("p{n}"), "name": "P" })),
        );

        let config = within(&json!({ "curves": curves, "profiles": profiles }));
        assert_eq!(
            found(&config),
            [
                "profiles[0].assignments: sync_ring",
                "profiles[0].assignments: sync_ring"
            ]
        );
    }

    #[test]
    fn an_identifier_may_be_as_long_as_the_limit_and_no_longer() {
        assert!(super::well_formed_id(&"a".repeat(super::MAX_NAME)));
        assert!(!super::well_formed_id(&"a".repeat(super::MAX_NAME + 1)));

        // A sensor's, by the same bound.
        let following = |sensor: String| {
            within(
                &json!({ "curves": [{ "id": "l", "name": "L", "type": "linear",
                "sensor": sensor, "min_celsius": 30, "max_celsius": 80,
                "min_percent": 20, "max_percent": 100 }] }),
            )
        };
        let longest = format!("a/{}", "b".repeat(super::MAX_NAME - 2));
        assert_eq!(check(&following(longest.clone())), Vec::new());
        assert_eq!(
            found(&following(format!("{longest}b"))),
            ["curves[0].sensor: too_long"]
        );
    }

    #[test]
    fn a_name_may_be_as_long_as_the_limit_and_no_longer() {
        let named = |name: String| {
            within(&json!({ "curves": [
                { "id": "f", "name": name, "type": "flat", "percent": 50 }] }))
        };
        assert_eq!(check(&named("n".repeat(super::MAX_NAME))), Vec::new());
        assert_eq!(
            found(&named("n".repeat(super::MAX_NAME + 1))),
            ["curves[0].name: too_long"]
        );
    }

    #[test]
    fn a_temperature_is_held_between_its_bounds() {
        let graph = |points: Value| {
            within(&json!({ "curves": [
                { "id": "g", "name": "G", "type": "graph", "sensor": "a/b", "points": points }] }))
        };
        assert_eq!(check(&graph(json!([[-50, 20], [200, 100]]))), Vec::new());
        assert_eq!(
            found(&graph(json!([[-50.5, 20], [200.5, 100]]))),
            [
                "curves[0].points[0][0]: out_of_range",
                "curves[0].points[1][0]: out_of_range"
            ]
        );
    }

    #[test]
    fn a_speed_is_held_to_its_ceiling() {
        let speed = |rpm: f32| {
            within(&json!({ "curves": [
                { "id": "f", "name": "F", "type": "flat", "percent": rpm, "output": "rpm" }] }))
        };
        assert_eq!(check(&speed(super::MAX_RPM)), Vec::new());
        assert_eq!(
            found(&speed(super::MAX_RPM + 0.5)),
            ["curves[0].percent: out_of_range"]
        );
    }

    /// A shift either way up to its bound, and a factor above nought up to
    /// its own.
    #[test]
    fn an_offset_sensor_is_held_to_its_bounds() {
        let offset = |id: &str, offset: Value| {
            json!({ "id": id, "name": "O", "type": "offset",
                    "sensor": "cpu/0/temp/package", "offset": offset })
        };
        let config = within(&json!({ "sensors": { "custom": [
            offset("custom/a", json!({ "kind": "absolute", "celsius": -50 })),
            offset("custom/b", json!({ "kind": "absolute", "celsius": 50 })),
            offset("custom/c", json!({ "kind": "proportional", "factor": 1 })),
            offset("custom/d", json!({ "kind": "proportional", "factor": 10 }))
        ] } }));
        assert_eq!(check(&config), Vec::new());

        let config = within(&json!({ "sensors": { "custom": [
            offset("custom/a", json!({ "kind": "absolute", "celsius": -50.5 })),
            offset("custom/b", json!({ "kind": "absolute", "celsius": 50.5 })),
            offset("custom/c", json!({ "kind": "proportional", "factor": 10.5 }))
        ] } }));
        assert_eq!(
            found(&config),
            [
                "sensors.custom[0].offset.celsius: out_of_range",
                "sensors.custom[1].offset.celsius: out_of_range",
                "sensors.custom[2].offset.factor: above_zero"
            ]
        );
        let shift = the_one_at(&config, "sensors.custom[0].offset.celsius");
        assert_eq!(shift.params["min"], IssueParam::from(-50.0_f32));
        assert_eq!(shift.params["max"], IssueParam::from(50.0_f32));
    }

    #[test]
    fn a_mix_sensor_combines_at_most_eight() {
        let mix = |count: usize| {
            let sensors: Vec<String> = (0..count).map(|n| format!("a/{n}")).collect();
            within(&json!({ "sensors": { "custom": [
                { "id": "custom/m", "name": "M", "type": "mix", "operation": "max",
                  "sensors": sensors }] } }))
        };
        assert_eq!(check(&mix(super::MAX_MIX_INPUTS)), Vec::new());
        assert_eq!(
            found(&mix(super::MAX_MIX_INPUTS + 1)),
            ["sensors.custom[0].sensors: too_many"]
        );
    }

    #[test]
    fn a_mix_curve_combines_two_to_eight() {
        let mix = |count: usize| {
            let mut curves: Vec<Value> = (0..count).map(|n| flat(&format!("f{n}"))).collect();
            let inputs: Vec<String> = (0..count).map(|n| format!("f{n}")).collect();
            curves.insert(
                0,
                json!({ "id": "m", "name": "M", "type": "mix", "operation": "max",
                        "curves": inputs }),
            );
            within(&json!({ "curves": curves }))
        };
        for count in [2, 3, super::MAX_MIX_INPUTS] {
            assert_eq!(check(&mix(count)), Vec::new(), "{count}");
        }
        assert_eq!(found(&mix(1)), ["curves[0].curves: too_few"]);
        assert_eq!(
            found(&mix(super::MAX_MIX_INPUTS + 1)),
            ["curves[0].curves: too_many"]
        );
    }

    #[test]
    fn a_graph_may_hold_as_many_points_as_the_limit() {
        let points: Vec<Value> = (0..super::MAX_POINTS).map(|n| json!([n, 50])).collect();
        let config = within(&json!({ "curves": [
            { "id": "g", "name": "G", "type": "graph", "sensor": "a/b", "points": points }] }));
        assert_eq!(check(&config), Vec::new());
    }

    /// A trigger that holds its duty under load is not falling, one that
    /// lowers it is; and its hold is an hour at most.
    #[test]
    fn a_trigger_is_warned_about_only_when_it_falls() {
        let trigger = |load_percent: f32, hold_s: f32| {
            within(
                &json!({ "curves": [{ "id": "t", "name": "T", "type": "trigger",
                "sensor": "a/b", "idle_celsius": 40, "load_celsius": 60,
                "idle_percent": 50, "load_percent": load_percent, "hold_s": hold_s }] }),
            )
        };
        assert_eq!(check(&trigger(50.0, super::MAX_HOLD_S)), Vec::new());
        assert_eq!(
            found(&trigger(40.0, 10.0)),
            ["curves[0].load_percent: curve_falls"]
        );
        assert_eq!(
            found(&trigger(50.0, super::MAX_HOLD_S + 0.5)),
            ["curves[0].hold_s: out_of_range"]
        );
    }

    #[test]
    fn a_linear_curve_is_warned_about_only_when_it_falls() {
        let linear = |max_percent: f32| {
            within(
                &json!({ "curves": [{ "id": "l", "name": "L", "type": "linear",
                "sensor": "a/b", "min_celsius": 30, "max_celsius": 80,
                "min_percent": 50, "max_percent": max_percent }] }),
            )
        };
        assert_eq!(check(&linear(50.0)), Vec::new());
        assert_eq!(found(&linear(40.0)), ["curves[0].max_percent: curve_falls"]);
    }

    /// The dead band and the step up to their bounds, and the two limits
    /// allowed to be the same.
    #[test]
    fn an_auto_curve_may_reach_its_bounds() {
        let auto = |deadband: f32| {
            within(
                &json!({ "curves": [{ "id": "a", "name": "A", "type": "auto",
                "sensor": "a/b", "target_celsius": 60, "deadband": deadband,
                "step_per_s": 100, "min_percent": 50, "max_percent": 50 }] }),
            )
        };
        assert_eq!(check(&auto(super::MAX_DEADBAND)), Vec::new());
        assert_eq!(
            found(&auto(super::MAX_DEADBAND + 0.5)),
            ["curves[0].deadband: out_of_range"]
        );
    }

    #[test]
    fn a_sync_offset_is_held_to_its_bounds() {
        let sync = |offset: Value| {
            within(
                &json!({ "curves": [{ "id": "s", "name": "S", "type": "sync",
                "control": "lpc/x/control/1", "offset": offset }] }),
            )
        };
        for offset in [
            json!({ "kind": "absolute", "percent": -100 }),
            json!({ "kind": "absolute", "percent": 100 }),
            json!({ "kind": "proportional", "factor": 10 }),
        ] {
            assert_eq!(check(&sync(offset.clone())), Vec::new(), "{offset}");
        }

        let config = sync(json!({ "kind": "absolute", "percent": 100.5 }));
        assert_eq!(found(&config), ["curves[0].offset.percent: out_of_range"]);
        let shift = the_one_at(&config, "curves[0].offset.percent");
        assert_eq!(shift.params["min"], IssueParam::from(-100.0_f32));
        assert_eq!(
            found(&sync(json!({ "kind": "proportional", "factor": 10.5 }))),
            ["curves[0].offset.factor: out_of_range"]
        );
    }

    /// Full duty, and the control's own minimum, are both fixed duties a
    /// control without a reading may be held at.
    #[test]
    fn a_fixed_duty_on_error_may_be_full_or_the_minimum() {
        let config = within(&json!({ "controls": {
            "c/1": { "on_error": { "fixed": 100 } },
            "c/2": { "params": { "minimum": 40 }, "on_error": { "fixed": 40 } } } }));
        assert_eq!(check(&config), Vec::new());
    }

    /// An offset either way up to a hundred, and a stop at the start.
    #[test]
    fn the_parameters_of_a_control_may_reach_their_bounds() {
        let config = within(&json!({ "controls": {
            "c/1": { "params": { "offset": -100, "start": 30, "stop": 30 } },
            "c/2": { "params": { "offset": 100 } } } }));
        assert_eq!(check(&config), Vec::new());

        let config = within(&json!({ "controls": {
            "c/1": { "params": { "offset": 100.5, "start": 30, "stop": 31 } } } }));
        assert_eq!(
            found(&config),
            [
                "controls[c/1].params.offset: out_of_range",
                "controls[c/1].params.stop: stop_above_start"
            ]
        );
        let offset = the_one_at(&config, "controls[c/1].params.offset");
        assert_eq!(offset.params["min"], IssueParam::from(-100.0_f32));
    }

    /// A fan that starts and stops at one duty, runs at one speed throughout,
    /// and was measured at as many points as a table may hold.
    #[test]
    fn a_calibration_may_reach_its_bounds() {
        let table: Vec<Value> = (0..super::MAX_TABLE).map(|n| json!([n, 500])).collect();
        let config = within(&json!({ "controls": { "c/1": { "calibration": {
            "start": 30, "stop": 30, "rpm_min": 500, "rpm_max": 500, "table": table } } } }));
        assert_eq!(check(&config), Vec::new());

        let config = within(&json!({ "controls": { "c/1": { "calibration": {
            "start": 30, "stop": 31, "rpm_min": 500, "rpm_max": 900,
            "table": [[20, 500], [100, 900]] } } } }));
        assert_eq!(
            found(&config),
            ["controls[c/1].calibration.stop: stop_above_start"]
        );
    }

    #[test]
    fn a_profile_with_a_malformed_identifier_is_refused() {
        let config = within(&json!({ "profiles": [
            { "id": "standard", "name": "Standard" },
            { "id": "Bad", "name": "B" }
        ] }));
        assert_eq!(found(&config), ["profiles[1].id: id_malformed"]);
    }

    /// ADR-0251: what an entry holds an output at, read from the entry
    /// alone - a pump at its minimum or sixty, a fan that may not stand still
    /// at its stop threshold, its minimum or thirty, and nothing for a fan
    /// that may.
    #[test]
    fn an_entry_holds_a_pump_and_a_fan_kept_turning_and_nothing_else() {
        use crate::{ControlConfig, held_floor};

        let entry =
            |value: Value| -> ControlConfig { serde_json::from_value(value).expect("an entry") };
        let held = |value: Value| held_floor(Some(&entry(value)));

        assert_eq!(held_floor(None), None, "nobody said anything");
        assert_eq!(held(json!({ "role": "pump" })), Some(super::PUMP_FLOOR));
        assert_eq!(
            held(json!({ "role": "pump", "params": { "minimum": 70 } })),
            Some(70.0)
        );
        assert_eq!(
            held(json!({ "role": "cpu" })),
            Some(super::RUNNING_FLOOR),
            "undecided keeps the processor's fan turning (ADR-0225)"
        );
        assert_eq!(
            held(json!({ "role": "cpu",
                "params": { "minimum": 20, "start": 35, "stop": 25 } })),
            Some(25.0),
            "the stop threshold where it is higher than the minimum"
        );
        assert_eq!(
            held(json!({ "zero_rpm_allowed": false, "params": { "minimum": 40 } })),
            Some(40.0)
        );
        assert_eq!(
            held(json!({ "role": "cpu", "zero_rpm_allowed": true })),
            None
        );
        assert_eq!(held(json!({ "role": "case" })), None, "undecided may stand");
        assert_eq!(
            held(json!({ "role": "pump", "zero_rpm_allowed": true })),
            Some(super::PUMP_FLOOR),
            "a pump is held whatever the box says (ADR-0019)"
        );
    }

    /// ADR-0253: a duty of 0 % set by hand is a warning, said at the
    /// assignment, with no parameters; any duty above it is not. A pump is
    /// held to its floor instead, and is not asked about a second time.
    #[test]
    fn a_duty_of_nought_set_by_hand_is_warned_about() {
        let by_hand = |percent: f64, role: Option<&str>| {
            let mut document = json!({
              "schema_version": 1, "revision": 1,
              "general": { "cycle_ms": 1000, "history_minutes": 60 },
              "profiles": [{ "id": "standard", "name": "Standard",
                "assignments": { "lpc/x/control/1": { "mode": "manual", "percent": percent } } }]
            });
            if let Some(role) = role {
                document["controls"] = json!({ "lpc/x/control/1": { "role": role } });
            }
            check(&unchecked(&document))
        };
        let issues = by_hand(0.0, None);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].code.as_deref(), Some(MANUAL_ZERO));
        assert_eq!(issues[0].level, super::Level::Warn);
        assert_eq!(
            issues[0].path,
            "profiles[0].assignments[lpc/x/control/1].percent"
        );
        assert_eq!(issues[0].params.len(), 0, "{issues:?}");
        assert_eq!(by_hand(0.0, Some("case")).len(), 1);
        assert_eq!(by_hand(1.0, None), [] as [Issue; 0]);
        assert_eq!(by_hand(35.0, Some("cpu")), [] as [Issue; 0]);

        let pump = by_hand(0.0, Some("pump"));
        assert_eq!(
            codes(&pump),
            BTreeSet::from([IssueCode::PumpBelowFloor]),
            "the pump's floor alone: {pump:?}"
        );
    }

    /// ADR-0253: a curve "Fest" at nought is a warning, in percent and in
    /// rpm alike; one above nought is not.
    #[test]
    fn a_curve_fest_at_nought_is_warned_about() {
        let fixed = |percent: f64, output: &str| {
            check(&unchecked(&json!({
              "schema_version": 1, "revision": 1,
              "general": { "cycle_ms": 1000, "history_minutes": 60 },
              "curves": [{ "id": "still", "name": "Still", "type": "flat",
                "profile": "standard", "percent": percent, "output": output }],
              "profiles": [{ "id": "standard", "name": "Standard", "assignments": {} }]
            })))
        };
        let issues = fixed(0.0, "percent");
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].code.as_deref(), Some(CURVE_FLAT_ZERO));
        assert_eq!(issues[0].level, super::Level::Warn);
        assert_eq!(issues[0].path, "curves[0].percent");
        assert_eq!(
            codes(&fixed(0.0, "rpm")),
            BTreeSet::from([IssueCode::CurveFlatZero])
        );
        assert_eq!(fixed(25.0, "percent"), [] as [Issue; 0]);
    }
}
