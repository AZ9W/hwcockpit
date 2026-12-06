// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Core types: identifiers, readings, duty values, and the units the control
//! loop counts in.

use std::collections::HashMap;
use std::fmt;

/// Error returned when an identifier is malformed.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum IdError {
    /// The identifier is empty or has fewer than two segments.
    #[error("identifier needs at least two segments, e.g. `lpc/nct6798d/fan/2`")]
    TooShort,
    /// A segment is empty (double slash, leading or trailing slash).
    #[error("identifier contains an empty segment")]
    EmptySegment,
    /// A character is not allowed.
    #[error("identifier contains the invalid character `{0}`; allowed are a-z, 0-9, `.`, `_`, `-`")]
    BadCharacter(char),
}

/// Validates a path-like identifier against the rules in `data-model.md` - the
/// rule a configuration is checked by too (`hwcockpit_config::path_problem`).
fn check_path(text: &str) -> Result<(), IdError> {
    use hwcockpit_config::PathProblem;

    match hwcockpit_config::path_problem(text) {
        None => Ok(()),
        Some(PathProblem::TooShort) => Err(IdError::TooShort),
        Some(PathProblem::EmptySegment) => Err(IdError::EmptySegment),
        Some(PathProblem::BadCharacter(bad)) => Err(IdError::BadCharacter(bad)),
    }
}

/// Stable identifier of a sensor, e.g. `lpc/nct6798d/fan/2`.
///
/// Identifiers never change meaning; display names are kept separate.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SensorId(String);

/// Stable identifier of a control, e.g. `lpc/nct6798d/control/2`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ControlId(String);

macro_rules! impl_id {
    ($t:ty) => {
        impl $t {
            /// Builds an identifier and validates it.
            ///
            /// # Errors
            ///
            /// [`IdError`] for fewer than two segments, an empty segment or
            /// a character outside `a-z`, `0-9`, `.`, `_` and `-`.
            pub fn new(text: impl Into<String>) -> Result<Self, IdError> {
                let text = text.into();
                check_path(&text)?;
                Ok(Self(text))
            }

            /// An identifier written into this crate's own code, taken as it
            /// is.
            ///
            /// For literals only, and a test holds each of them to the rules
            /// (`backend::mock`, `its_identifiers_are_valid`). Checking them
            /// at run time needed an answer for a failure that cannot happen,
            /// and the answer was `unwrap_or_else(|_| unreachable!())` - a
            /// panic the lints against `unwrap` and `expect` do not see, in a
            /// module the service runs.
            pub(crate) fn known(text: &'static str) -> Self {
                Self(text.to_owned())
            }

            /// The identifier as a string slice.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $t {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        // The standard conversions, every one of them through `new`, so no
        // way in skips the check (Rust API Guidelines C-CONV-TRAITS).
        impl std::str::FromStr for $t {
            type Err = IdError;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                Self::new(text)
            }
        }

        impl TryFrom<&str> for $t {
            type Error = IdError;

            fn try_from(text: &str) -> Result<Self, Self::Error> {
                Self::new(text)
            }
        }

        impl TryFrom<String> for $t {
            type Error = IdError;

            fn try_from(text: String) -> Result<Self, Self::Error> {
                Self::new(text)
            }
        }

        impl AsRef<str> for $t {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }
    };
}

impl_id!(SensorId);
impl_id!(ControlId);

/// Kind of a sensor, which also determines its unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SensorKind {
    /// Temperature in degrees Celsius.
    Temperature,
    /// Rotational speed in revolutions per minute.
    Speed,
    /// Voltage in volts.
    Voltage,
    /// Load in percent.
    Load,
    /// Clock in megahertz.
    Clock,
    /// Power in watts.
    Power,
    /// Throughput in bytes per second.
    Throughput,
    /// Amount of data in bytes.
    Data,
    /// A plain count of things that happened, such as how often a drive was
    /// switched on. It has no unit; what is counted is in the name.
    Count,
    /// A span of time in seconds, such as how long a drive has been powered
    /// on. Seconds however long the span: the interface writes it in hours
    /// or days, and a unit that changes with the value is no unit.
    Duration,
    /// The strength of a radio signal in dBm - a wireless interface's own
    /// connection (ADR-0157). Negative, and the nearer nought the stronger.
    Signal,
    /// Electric current in amperes - a fan channel's on a USB controller, a
    /// power supply's rail (ADR-0182).
    Current,
    /// Flow of a liquid in litres per hour - a water cooling loop's, as a
    /// USB pump or flow sensor reports it (ADR-0182).
    Flow,
    /// Stored energy in watt-hours - what a battery holds now, and what it
    /// holds when full (ADR-0186).
    Energy,
    /// How full something is, in percent of what it holds when full - a
    /// battery's charge (ADR-0186). Not [`SensorKind::Load`], which the
    /// window words as work being done.
    Level,
}

impl SensorKind {
    /// Unit used for display.
    pub fn unit(self) -> &'static str {
        match self {
            Self::Temperature => "°C",
            Self::Speed => "rpm",
            Self::Voltage => "V",
            // Both per cent: of work being done, of what is held when full.
            Self::Load | Self::Level => "%",
            Self::Clock => "MHz",
            Self::Power => "W",
            Self::Throughput => "B/s",
            Self::Data => "B",
            Self::Count => "",
            Self::Duration => "s",
            Self::Signal => "dBm",
            Self::Current => "A",
            Self::Flow => "l/h",
            Self::Energy => "Wh",
        }
    }
}

/// How much time one tick of the control loop stands for (ADR-0060).
///
/// Everything the engine holds over time - a hold around starting and
/// stopping, a grace period without a reading, how fast a duty may move - used
/// to count passes. A pass is not a unit: the loop's period is configurable
/// (`general.cycle_ms`), and it is not even that, because the loop waits its
/// cycle *after* doing its work. So "three cycles" meant three different
/// things on three machines, and the same file behaved differently on each.
///
/// The engine still reads no clock. The caller measures the time between two
/// passes and hands it in, which is what lets an hour of operation be tested
/// in a millisecond.
///
/// # Why it is bounded
///
/// A gap where the loop was not running - the machine slept, a pass stalled -
/// is not a period during which anything held. Nobody was looking. Handing in
/// two hours would spend every grace period at once and declare every sensor
/// failed on the first pass after a wake, which is the opposite of what a
/// grace period is for. [`Step::between`] therefore takes a bound, and the
/// caller sets it from the cycle it asked for.
///
/// # How long anybody was looking
///
/// The bound is generous on purpose - it is the watchdog's patience, several
/// cycles. For a grace period that is right; for the emergency rule's hold
/// it is not. The hold asks for a temperature to stay above the
/// threshold for a while, read after read, so that one spike does not send
/// every fan to full. A pass after a stall stood for several seconds and
/// counted them all, and a single hot reading then did most of the holding.
/// So a step also says how much of it was watched - at most one cycle, set
/// with [`Step::watched_at_most`] - and the hold counts that.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Step {
    /// The time the pass stands for.
    seconds: f32,
    /// How much of it was watched: at most one cycle.
    watched: f32,
}

impl Step {
    /// A step of that many seconds.
    ///
    /// Negative and `NaN` become nought: no time has passed that anything
    /// should age by. Mostly for tests, which say plainly how far they are
    /// moving the clock.
    #[must_use]
    pub fn of_seconds(seconds: f32) -> Self {
        let seconds = if seconds.is_nan() || seconds < 0.0 {
            0.0
        } else {
            seconds
        };
        Self {
            seconds,
            watched: seconds,
        }
    }

    /// The time between two passes, as the caller measured it, but never more
    /// than `most`.
    #[must_use]
    pub fn between(elapsed: std::time::Duration, most: std::time::Duration) -> Self {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a cycle is measured in milliseconds; the bound keeps it small"
        )]
        let seconds = elapsed.min(most).as_secs_f64() as f32;
        Self {
            seconds,
            watched: seconds,
        }
    }

    /// The same step, of which at most `cycle` was watched.
    #[must_use]
    #[expect(
        clippy::disallowed_methods,
        reason = "neither time is NaN: a step's are made nought by `of_seconds` or measured from a `Duration`, and so is the cycle"
    )]
    pub fn watched_at_most(self, cycle: std::time::Duration) -> Self {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a cycle is measured in milliseconds"
        )]
        let cycle = cycle.as_secs_f64() as f32;
        Self {
            watched: self.watched.min(cycle),
            ..self
        }
    }

    /// How many seconds it stands for.
    #[must_use]
    pub fn seconds(self) -> f32 {
        self.seconds
    }

    /// How many of them were watched (see the type).
    #[must_use]
    pub fn watched(self) -> f32 {
        self.watched
    }
}

/// State of a reading.
///
/// A missing value is never rendered as `0`; it stays recognisable as missing:
/// what the hardware does not give is shown as not given, not concealed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SensorStatus {
    /// Value is current and plausible.
    Valid,
    /// Value is older than expected, e.g. an external sensor stopped reporting.
    Stale,
    /// No value available.
    Unavailable,
}

/// A reading together with its state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SensorValue {
    /// Value in the unit of the matching [`SensorKind`].
    pub value: f64,
    /// State of the value.
    pub status: SensorStatus,
}

impl SensorValue {
    /// A valid reading - or a missing one, if the number is not finite.
    ///
    /// `NaN` and the infinities are not something a sensor measured, and
    /// taken as valid they did harm on the way through: `f32::max` swallows a
    /// `NaN`, so a curve's `NaN` became the control's minimum and, below its
    /// stop threshold, a standing fan - the opposite of what `Duty::new` does
    /// with the same value. A missing reading
    /// has an answer that was worked out for it: the error behaviour.
    pub fn valid(value: f64) -> Self {
        if !value.is_finite() {
            return Self::unavailable();
        }
        Self {
            value,
            status: SensorStatus::Valid,
        }
    }

    /// A missing reading.
    pub fn unavailable() -> Self {
        Self {
            value: f64::NAN,
            status: SensorStatus::Unavailable,
        }
    }

    /// Returns the value only when it is valid.
    pub fn as_valid(self) -> Option<f64> {
        (self.status == SensorStatus::Valid).then_some(self.value)
    }
}

/// Duty of a control in percent, always between 0 and 100.
///
/// What a fan is written. The arithmetic on the way there - a curve's answer,
/// the offset, the minimum, the thresholds, the step limits - is done in
/// [`Percent`], which is not clamped, and becomes a duty once, at the end.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Duty(f32);

impl Duty {
    /// Standstill.
    pub const ZERO: Self = Self(0.0);
    /// Full speed, used by the emergency rule.
    pub const FULL: Self = Self(100.0);

    /// Builds a duty value, clamped to 0..=100.
    ///
    /// Values outside the range are a programming error but must not stop the
    /// service (AGENTS.md, rule 5), so this clamps instead of panicking.
    ///
    /// **`NaN` becomes full, not zero**. A duty is never a
    /// measurement - nothing in this workspace returns one - so it is always
    /// an instruction to a fan, and an instruction nobody could work out must
    /// not read as "stop". The arithmetic that produces one divides by sensor
    /// readings and by calibrated ranges, and the day one of those is zero,
    /// the fan this lands on is attached to something that is getting warm.
    ///
    /// The readings are guarded before they get here: `SensorValue::valid`
    /// turns a value that is not finite into a missing one, and `drive` in
    /// `regulation.rs` treats a curve's non-finite answer as no answer. Both
    /// stay beside this - they answer what the reading and the curve are
    /// worth, this answers what the type does when nothing else caught it.
    pub fn new(percent: f32) -> Self {
        if percent.is_nan() {
            return Self::FULL;
        }
        Self(percent.clamp(0.0, 100.0))
    }

    /// The duty value in percent.
    pub fn percent(self) -> f32 {
        self.0
    }
}

/// What the controls are being driven at, within one cycle.
///
/// A sync curve follows another control rather than a sensor (F-015), so it
/// needs to know what that control was just told to do. The loop fills this
/// in as it decides, in an order where a control is decided before anything
/// that follows it - see `Regulator::tick`.
///
/// A control that is missing from here is one nothing has decided yet, or one
/// this loop does not drive at all. Both are the same answer to a sync curve:
/// there is nothing to follow, so it produces nothing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Driving(HashMap<ControlId, Duty>);

impl Driving {
    /// Nothing decided yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records what a control was told to do.
    pub fn set(&mut self, control: ControlId, duty: Duty) {
        self.0.insert(control, duty);
    }

    /// What that control was told to do, if anything has told it yet.
    pub fn get(&self, control: &ControlId) -> Option<Duty> {
        self.0.get(control).copied()
    }

    /// Forgets everything, keeping the room it has already taken.
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

impl fmt::Display for Duty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.0} %", self.0)
    }
}

/// A percentage the control loop computes with, not yet held to 0..=100.
///
/// What a curve asks for once its assignment has read it in percent
/// ([`crate::regulation::Output::read`]), and the parameters a control
/// applies to it ([`crate::regulation::ControlParameters`]): its minimum, its
/// start and stop thresholds, and its offset, which is negative to subtract.
/// None of them is a [`Duty`] yet, and none may be clamped like one on the
/// way: an offset of minus ten is not nought. What reaches a fan becomes a
/// duty once, through [`Percent::to_duty`].
///
/// Its own type rather than an `f32`, so that the numbers beside it that are
/// not percentages - a rate in [`PercentPerSecond`], a time in [`Seconds`], a
/// speed in [`Rpm`] - cannot stand in for one:
///
/// ```compile_fail
/// use hwcockpit_engine::model::{Percent, PercentPerSecond};
///
/// // A rate becomes percentage points only over a length of time.
/// let _ = Percent::new(40.0) + PercentPerSecond::new(5.0);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Percent(f32);

impl Percent {
    /// Nought: standstill, once it is a duty.
    pub const ZERO: Self = Self(0.0);
    /// A hundred: full, once it is a duty.
    pub const FULL: Self = Self(100.0);

    /// That many percent, taken as it is - negative, above a hundred and
    /// `NaN` included: what such a number means is for the loop to decide.
    #[must_use]
    pub const fn new(percent: f32) -> Self {
        Self(percent)
    }

    /// The number of percent.
    #[must_use]
    pub const fn get(self) -> f32 {
        self.0
    }

    /// Whether it is a number at all.
    #[must_use]
    pub fn is_finite(self) -> bool {
        self.0.is_finite()
    }

    /// The larger of the two, as `f32::max` has it: a `NaN` gives way to the
    /// other.
    #[expect(
        clippy::disallowed_methods,
        reason = "`f32`'s behaviour, said above; the regulator holds what reaches it to `is_finite` first (`regulation.rs`)"
    )]
    #[must_use]
    pub fn max(self, other: Self) -> Self {
        Self(self.0.max(other.0))
    }

    /// The smaller of the two, as `f32::min` has it.
    #[expect(
        clippy::disallowed_methods,
        reason = "`f32`'s behaviour, said above; the regulator holds what reaches it to `is_finite` first (`regulation.rs`)"
    )]
    #[must_use]
    pub fn min(self, other: Self) -> Self {
        Self(self.0.min(other.0))
    }

    /// Held to 0..=100, as `f32::clamp` holds it: a `NaN` stays one.
    #[must_use]
    pub fn bounded(self) -> Self {
        Self(self.0.clamp(0.0, 100.0))
    }

    /// What a fan is written: [`Duty::new`], which clamps, and makes full of
    /// a `NaN`.
    #[must_use]
    pub fn to_duty(self) -> Duty {
        Duty::new(self.0)
    }
}

impl From<Duty> for Percent {
    fn from(duty: Duty) -> Self {
        Self(duty.percent())
    }
}

impl std::ops::Add for Percent {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self(self.0 + other.0)
    }
}

impl std::ops::Sub for Percent {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self(self.0 - other.0)
    }
}

/// A speed in revolutions per minute, as a curve in rpm mode asks for one
/// (F-017) - a few thousand, and no duty until a fan's measurements have said
/// which duty gives it ([`crate::calibration::Profile::duty_for_rpm`]).
///
/// Its own type, so that the one place a speed becomes a duty,
/// [`crate::regulation::Output::read`], is the one place that holds one.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Rpm(f32);

impl Rpm {
    /// That many revolutions per minute, taken as it is.
    #[must_use]
    pub const fn new(rpm: f32) -> Self {
        Self(rpm)
    }

    /// The number of revolutions per minute.
    #[must_use]
    pub const fn get(self) -> f32 {
        self.0
    }

    /// In whole revolutions, as a fan's measurements keep them: rounded, and
    /// floored at nought. A `NaN` becomes nought here, and is to be caught
    /// before - `drive` in `regulation.rs` does.
    #[must_use]
    pub fn whole(self) -> u32 {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "rounded and floored at nought; fan speeds are a few thousand"
        )]
        #[expect(
            clippy::disallowed_methods,
            reason = "a `NaN` becomes nought here, as said above, and `drive` in `regulation.rs` catches one before"
        )]
        let whole = self.0.max(0.0).round() as u32;
        whole
    }
}

/// How fast a duty may move, in percentage points per second - a control's
/// step limits (F-005; ADR-0060).
///
/// Not a percentage: it becomes one only over a length of time,
/// [`PercentPerSecond::over`].
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct PercentPerSecond(f32);

impl PercentPerSecond {
    /// That many percentage points per second, taken as it is.
    #[must_use]
    pub const fn new(per_second: f32) -> Self {
        Self(per_second)
    }

    /// The number of percentage points per second.
    #[must_use]
    pub const fn get(self) -> f32 {
        self.0
    }

    /// How far it lets a duty move in the time one pass stands for: never
    /// less than nought, and nought for a rate that is negative or not a
    /// number. Per pass it was a different speed on every machine.
    #[must_use]
    #[expect(
        clippy::disallowed_methods,
        reason = "nought for a rate that is not a number is what this promises, as for a negative one"
    )]
    pub fn over(self, elapsed: Step) -> Percent {
        Percent((self.0.max(0.0) * elapsed.seconds()).max(0.0))
    }
}

/// A length of time in seconds, as a control's parameters hold one: how long
/// a fan stays started or stopped, how long it rides out a missing reading,
/// how long readings have to keep arriving before it follows its curve again.
///
/// The `f32` the loop counts its passes in ([`Step::seconds`]) rather than a
/// `Duration`, which cannot hold a `NaN` or a negative number and panics on
/// being built from one: whatever the loop is handed, it does with it what
/// it did before.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Seconds(f32);

impl Seconds {
    /// No time at all.
    pub const ZERO: Self = Self(0.0);

    /// That many seconds, taken as it is.
    #[must_use]
    pub const fn new(seconds: f32) -> Self {
        Self(seconds)
    }

    /// The number of seconds.
    #[must_use]
    pub const fn get(self) -> f32 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_identifiers_are_accepted() {
        assert_eq!(
            SensorId::new("lpc/nct6798d/fan/2").unwrap().as_str(),
            "lpc/nct6798d/fan/2"
        );
        assert!(ControlId::new("gpu/nvidia/0/control/0").is_ok());
        assert!(SensorId::new("storage/nvme-3f9a2c/temp/composite").is_ok());
    }

    #[test]
    fn malformed_identifiers_are_rejected() {
        assert_eq!(SensorId::new("cpu"), Err(IdError::TooShort));
        assert_eq!(SensorId::new("cpu//temp"), Err(IdError::EmptySegment));
        assert_eq!(SensorId::new("/cpu/temp"), Err(IdError::EmptySegment));
        assert_eq!(SensorId::new("CPU/temp"), Err(IdError::BadCharacter('C')));
        assert_eq!(
            SensorId::new("cpu/temp kitchen"),
            Err(IdError::BadCharacter(' '))
        );
    }

    /// The standard conversions check as `new` does.
    #[test]
    fn the_standard_conversions_check_the_identifier() {
        let parsed: SensorId = "lpc/nct6798d/fan/2".parse().expect("valid");
        assert_eq!(parsed.as_ref(), "lpc/nct6798d/fan/2");
        assert_eq!("cpu".parse::<SensorId>(), Err(IdError::TooShort));
        assert!(ControlId::try_from("gpu/nvidia/0/control/0").is_ok());
        assert_eq!(
            ControlId::try_from("CPU/temp".to_owned()),
            Err(IdError::BadCharacter('C'))
        );
    }

    /// What no sensor measured is no reading.
    #[test]
    fn a_value_that_is_not_finite_is_missing() {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let reading = SensorValue::valid(value);
            assert_eq!(reading.status, SensorStatus::Unavailable, "{value}");
            assert_eq!(reading.as_valid(), None, "{value}");
        }
        assert_eq!(SensorValue::valid(-273.15).as_valid(), Some(-273.15));
    }

    #[test]
    fn duty_is_clamped() {
        assert_eq!(Duty::new(150.0), Duty::FULL);
        assert_eq!(Duty::new(-5.0), Duty::ZERO);
        assert_eq!(Duty::new(28.0).to_string(), "28 %");
    }

    /// The direction a duty fails in.
    ///
    /// This test used to say `ZERO`, which was the wrong way round and looked
    /// deliberate. A duty is an instruction to a fan, never a reading, so a
    /// number nobody could work out has to mean "full" - the alternative is a
    /// fan that stops on the day an arithmetic error meets a warm machine.
    #[test]
    fn a_duty_nobody_could_work_out_is_full_and_not_off() {
        assert_eq!(Duty::new(f32::NAN), Duty::FULL);
        // Through an actual division rather than the constant, because the
        // way this reaches a fan is a calibrated range that turned out to be
        // zero wide - not somebody writing `NAN`.
        let no_range = std::hint::black_box(0.0_f32);
        assert_eq!(Duty::new(no_range / no_range), Duty::FULL);
        // Infinities are ordered, so they clamp rather than take this path -
        // and they clamp the right way round on both ends.
        assert_eq!(Duty::new(f32::INFINITY), Duty::FULL);
        assert_eq!(Duty::new(f32::NEG_INFINITY), Duty::ZERO);
    }

    #[test]
    fn missing_reading_is_not_zero() {
        let reading = SensorValue::unavailable();
        assert_eq!(reading.as_valid(), None);
        assert_eq!(SensorValue::valid(47.0).as_valid(), Some(47.0));
    }

    /// A percentage is not clamped while the loop computes with it -
    /// an offset below nought stays below nought - and becomes a duty the
    /// way a duty is built, `NaN` to full included.
    #[test]
    fn a_percentage_is_clamped_only_once_it_becomes_a_duty() {
        let shifted = Percent::new(5.0) + Percent::new(-20.0);
        assert!((shifted.get() + 15.0).abs() < f32::EPSILON);
        assert_eq!(shifted.bounded(), Percent::ZERO);
        assert_eq!(shifted.to_duty(), Duty::ZERO);
        assert_eq!(Percent::new(140.0).bounded(), Percent::FULL);
        assert!(Percent::new(f32::NAN).bounded().get().is_nan());
        assert_eq!(Percent::new(f32::NAN).to_duty(), Duty::FULL);
        assert_eq!(Percent::from(Duty::new(42.0)), Percent::new(42.0));
    }

    /// A rate is percentage points only over a length of time, and
    /// one that is negative or not a number allows nothing - as the loop's
    /// arithmetic did before it had a type.
    #[test]
    fn a_rate_allows_its_points_per_second_and_never_less_than_nought() {
        let half = Step::of_seconds(0.5);
        assert_eq!(PercentPerSecond::new(8.0).over(half), Percent::new(4.0));
        assert_eq!(PercentPerSecond::new(-3.0).over(half), Percent::ZERO);
        assert_eq!(PercentPerSecond::new(f32::NAN).over(half), Percent::ZERO);
    }

    /// A speed is looked up in whole revolutions, rounded and floored
    /// at nought, as `read` in `regulation.rs` did before it had a type.
    #[test]
    fn a_speed_is_looked_up_in_whole_revolutions() {
        assert_eq!(Rpm::new(1199.6).whole(), 1200);
        assert_eq!(Rpm::new(-40.0).whole(), 0);
        assert_eq!(Rpm::new(f32::NAN).whole(), 0);
    }
}
