// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Curves as they are stored (`data-model.md`, section 4).
//!
//! This is the file format, not the runtime model. The engine has its own
//! `hwcockpit_engine::curve::Curve`, which nests its inputs directly; a
//! stored curve refers to other curves by name, because a file has to survive
//! being edited by hand and a person names things rather than nesting them.
//!
//! # All seven kinds
//!
//! Graph (F-011), Linear (F-010), Flat (F-014), Mix (F-012), Trigger
//! (F-013), Sync (F-015) and Auto (F-016).
//!
//! Two of them store a time in seconds - the hold of a trigger and the step
//! of an auto curve - where the engine wants cycles. A person thinks in
//! seconds and a curve has no clock, so the conversion happens where the
//! cycle length is known (`hwcockpit_engine::plan`).

#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One point of a graph curve.
///
/// Stored as a pair - `[60, 45]` rather than an object with two named fields.
/// A curve has a dozen of these, and the documented format writes them as
/// pairs because a dozen objects are not readable in a file somebody opens in
/// an editor (`data-model.md`, section 4).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(from = "[f32; 2]", into = "[f32; 2]")]
#[cfg_attr(feature = "schema", schemars(with = "[f32; 2]"))]
pub struct Point {
    /// Temperature in degrees Celsius.
    pub celsius: f32,
    /// Duty at that temperature, in percent.
    pub percent: f32,
}

impl From<[f32; 2]> for Point {
    fn from([celsius, percent]: [f32; 2]) -> Self {
        Self { celsius, percent }
    }
}

impl From<Point> for [f32; 2] {
    fn from(point: Point) -> Self {
        [point.celsius, point.percent]
    }
}

/// How a mix curve combines its inputs (F-012).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum MixOperation {
    /// The highest of its inputs - the one that matters for cooling.
    Max,
    /// The lowest of its inputs.
    Min,
    /// The mean of its inputs.
    Average,
    /// The inputs added together.
    Sum,
    /// The first input less all the others.
    Subtract,
}

/// How far the temperature must move before the duty follows.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Hysteresis {
    /// Width of the band in kelvin. Zero means the duty follows every change.
    pub celsius: f32,
    /// Whether the band is skipped once the input is past either end (F-018).
    pub ignore_at_limits: bool,
}

impl Default for Hysteresis {
    /// No band, and none at the ends either.
    ///
    /// A stored default that changed the behaviour of a fan would be a
    /// setting nobody chose. Somebody who wants a quieter fan asks for it.
    fn default() -> Self {
        Self {
            celsius: 0.0,
            ignore_at_limits: true,
        }
    }
}

/// What the numbers of a curve mean (F-017).
///
/// Percent unless it says otherwise. A curve in rpm mode holds speeds, and a
/// speed only becomes a duty through the measurements of one particular fan -
/// so such a curve may only drive a control that has been calibrated (F-004).
/// The check for that is in [`crate::check`], because it needs the profile as
/// well as the curve.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Output {
    /// Duties in percent.
    #[default]
    Percent,
    /// Speeds in revolutions per minute.
    Rpm,
}

impl Output {
    /// Whether this is the ordinary one, for leaving it out of the file.
    pub fn is_percent(&self) -> bool {
        matches!(self, Self::Percent)
    }

    /// The unit as it is written, for a message.
    pub fn unit(self) -> &'static str {
        match self {
            Self::Percent => "%",
            Self::Rpm => "rpm",
        }
    }
}

/// How a sync curve shifts the duty it follows (F-015).
///
/// Written with its kind in the file - `{"kind": "absolute", "percent": 5}` -
/// because a bare number would leave a reader guessing whether five means
/// five points or five per cent of something.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SyncOffset {
    /// Percentage points added, negative to subtract.
    Absolute {
        /// The points.
        percent: f32,
    },
    /// A factor: at 0.9 this fan runs at nine tenths of the one it follows.
    Proportional {
        /// The factor.
        factor: f32,
    },
}

/// A stored curve.
///
/// The kind is the `type` field, and every kind carries its own `id`, `name`
/// and `profile` so that the file reads the way it is documented:
/// `{"type": "graph", "id": "cpu-graph", "name": "CPU", "profile": "leise", …}`.
///
/// **Every curve belongs to exactly one profile** (ADR-0193): the profile's
/// outputs follow it, a mix of the same profile may take it, and no other
/// profile sees it. A profile copied takes copies of its curves along, so
/// changing one never changes another. [`crate::check`] holds a file to that.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum CurveDef {
    /// Freely placed points with straight lines between them (F-011).
    Graph {
        /// Stable identifier, referred to by profiles and mix curves.
        id: String,
        /// What it is called on screen.
        name: String,
        /// The profile it belongs to (ADR-0193): see [`CurveDef::profile`].
        #[serde(default)]
        profile: String,
        /// Sensor this curve follows.
        sensor: String,
        /// The points, in any order; the engine sorts them by temperature.
        points: Vec<Point>,
        /// How far the temperature must move before the duty follows.
        #[serde(default)]
        hysteresis: Hysteresis,
        /// What the numbers above mean: percent or rpm (F-017).
        #[serde(default, skip_serializing_if = "Output::is_percent")]
        output: Output,
    },
    /// A straight line between two temperatures (F-010).
    Linear {
        /// Stable identifier.
        id: String,
        /// What it is called on screen.
        name: String,
        /// The profile it belongs to (ADR-0193): see [`CurveDef::profile`].
        #[serde(default)]
        profile: String,
        /// Sensor this curve follows.
        sensor: String,
        /// Temperature at or below which the duty is `min_percent`.
        min_celsius: f32,
        /// Temperature at or above which the duty is `max_percent`.
        max_celsius: f32,
        /// Duty at the cold end.
        min_percent: f32,
        /// Duty at the warm end.
        max_percent: f32,
        /// How far the temperature must move before the duty follows.
        #[serde(default)]
        hysteresis: Hysteresis,
        /// What the numbers above mean: percent or rpm (F-017).
        #[serde(default, skip_serializing_if = "Output::is_percent")]
        output: Output,
    },
    /// A fixed duty, whatever the sensors say (F-014).
    Flat {
        /// Stable identifier.
        id: String,
        /// What it is called on screen.
        name: String,
        /// The profile it belongs to (ADR-0193): see [`CurveDef::profile`].
        #[serde(default)]
        profile: String,
        /// The duty to hold.
        percent: f32,
        /// What the numbers above mean: percent or rpm (F-017).
        #[serde(default, skip_serializing_if = "Output::is_percent")]
        output: Output,
    },
    /// Two duties with a gap between them (F-013).
    Trigger {
        /// Stable identifier.
        id: String,
        /// What it is called on screen.
        name: String,
        /// The profile it belongs to (ADR-0193): see [`CurveDef::profile`].
        #[serde(default)]
        profile: String,
        /// Sensor this curve follows.
        sensor: String,
        /// At or below this temperature the curve asks for `idle_percent`.
        idle_celsius: f32,
        /// At or above this temperature it asks for `load_percent`.
        load_celsius: f32,
        /// The quiet duty.
        idle_percent: f32,
        /// The duty under load.
        load_percent: f32,
        /// How long the load duty is kept before it may fall back, in
        /// seconds.
        ///
        /// Seconds here and cycles in the engine: a person thinks in seconds
        /// and a curve has no clock, so the conversion happens where the
        /// cycle length is known (`hwcockpit_engine::plan`).
        #[serde(default)]
        hold_s: f32,
        /// What the numbers above mean: percent or rpm (F-017).
        #[serde(default, skip_serializing_if = "Output::is_percent")]
        output: Output,
    },
    /// Works the duty towards a temperature rather than reading one off
    /// (F-016).
    Auto {
        /// Stable identifier.
        id: String,
        /// What it is called on screen.
        name: String,
        /// The profile it belongs to (ADR-0193): see [`CurveDef::profile`].
        #[serde(default)]
        profile: String,
        /// Sensor this curve holds.
        sensor: String,
        /// The temperature it works towards.
        target_celsius: f32,
        /// How far from the target nothing is done, in kelvin.
        deadband: f32,
        /// How far the duty moves per second when it moves.
        ///
        /// Per second, not per cycle: the same configuration should behave
        /// the same on a machine that regulates twice as often.
        step_per_s: f32,
        /// The quietest this curve will ask for.
        min_percent: f32,
        /// The loudest.
        max_percent: f32,
        /// What the numbers above mean: percent or rpm (F-017).
        #[serde(default, skip_serializing_if = "Output::is_percent")]
        output: Output,
    },
    /// Follows what another control is doing (F-015).
    Sync {
        /// Stable identifier.
        id: String,
        /// What it is called on screen.
        name: String,
        /// The profile it belongs to (ADR-0193): see [`CurveDef::profile`].
        #[serde(default)]
        profile: String,
        /// The control to follow.
        control: String,
        /// How its duty is shifted on the way.
        offset: SyncOffset,
    },
    /// Several curves combined (F-012).
    Mix {
        /// Stable identifier.
        id: String,
        /// What it is called on screen.
        name: String,
        /// The profile it belongs to (ADR-0193): see [`CurveDef::profile`].
        #[serde(default)]
        profile: String,
        /// How they are combined.
        operation: MixOperation,
        /// The curves being combined, by identifier and in order - which
        /// `subtract` depends on.
        curves: Vec<String>,
    },
}

impl CurveDef {
    /// Its identifier, whatever kind it is.
    pub fn id(&self) -> &str {
        match self {
            Self::Graph { id, .. }
            | Self::Linear { id, .. }
            | Self::Flat { id, .. }
            | Self::Trigger { id, .. }
            | Self::Auto { id, .. }
            | Self::Sync { id, .. }
            | Self::Mix { id, .. } => id,
        }
    }

    /// What it is called on screen.
    pub fn name(&self) -> &str {
        match self {
            Self::Graph { name, .. }
            | Self::Linear { name, .. }
            | Self::Flat { name, .. }
            | Self::Trigger { name, .. }
            | Self::Auto { name, .. }
            | Self::Sync { name, .. }
            | Self::Mix { name, .. } => name,
        }
    }

    /// The identifier of the profile it belongs to (ADR-0193).
    ///
    /// Empty only in a file written before curves belonged to a profile.
    /// Such a file is converted as it is read (`from_value`, the conversion
    /// in `crates/hwcockpit-config/src/conversion.rs`), so a configuration
    /// that was read has no empty one, and [`crate::check`] refuses one
    /// sent empty.
    pub fn profile(&self) -> &str {
        match self {
            Self::Graph { profile, .. }
            | Self::Linear { profile, .. }
            | Self::Flat { profile, .. }
            | Self::Trigger { profile, .. }
            | Self::Auto { profile, .. }
            | Self::Sync { profile, .. }
            | Self::Mix { profile, .. } => profile,
        }
    }

    /// Whether it belongs to that profile.
    pub fn belongs_to(&self, profile: &str) -> bool {
        self.profile() == profile
    }

    /// Moves it into a profile, for a copy or the conversion.
    pub fn set_profile(&mut self, to: impl Into<String>) {
        let to = to.into();
        match self {
            Self::Graph { profile, .. }
            | Self::Linear { profile, .. }
            | Self::Flat { profile, .. }
            | Self::Trigger { profile, .. }
            | Self::Auto { profile, .. }
            | Self::Sync { profile, .. }
            | Self::Mix { profile, .. } => *profile = to,
        }
    }

    /// Gives it another identifier, for a copy.
    pub fn set_id(&mut self, to: impl Into<String>) {
        let to = to.into();
        match self {
            Self::Graph { id, .. }
            | Self::Linear { id, .. }
            | Self::Flat { id, .. }
            | Self::Trigger { id, .. }
            | Self::Auto { id, .. }
            | Self::Sync { id, .. }
            | Self::Mix { id, .. } => *id = to,
        }
    }

    /// Calls it something else.
    pub fn set_name(&mut self, to: impl Into<String>) {
        let to = to.into();
        match self {
            Self::Graph { name, .. }
            | Self::Linear { name, .. }
            | Self::Flat { name, .. }
            | Self::Trigger { name, .. }
            | Self::Auto { name, .. }
            | Self::Sync { name, .. }
            | Self::Mix { name, .. } => *name = to,
        }
    }

    /// The curves it takes as inputs, by identifier: those of a mix, and
    /// none for any other kind.
    ///
    /// The one kind that names curves. A sync curve names a control and
    /// reaches the curve driving it through its own profile's assignment; a
    /// trigger names a sensor.
    pub fn inputs(&self) -> &[String] {
        match self {
            Self::Mix { curves, .. } => curves,
            _ => &[],
        }
    }

    /// The sensor it follows, for the kinds that follow one.
    ///
    /// A flat curve follows nothing and a mix follows whatever its inputs do,
    /// so both answer `None` rather than a sensor that would be a guess.
    pub fn sensor(&self) -> Option<&str> {
        match self {
            Self::Graph { sensor, .. }
            | Self::Linear { sensor, .. }
            | Self::Trigger { sensor, .. }
            | Self::Auto { sensor, .. } => Some(sensor),
            Self::Flat { .. } | Self::Sync { .. } | Self::Mix { .. } => None,
        }
    }

    /// What the numbers of this curve mean (F-017).
    ///
    /// Sync and mix are always in percent and say so: a sync curve copies
    /// another control's duty, which is a percentage by definition, and the
    /// inputs of a mix would each need their own unit for the question even
    /// to make sense.
    pub fn output(&self) -> Output {
        match self {
            Self::Graph { output, .. }
            | Self::Linear { output, .. }
            | Self::Flat { output, .. }
            | Self::Trigger { output, .. }
            | Self::Auto { output, .. } => *output,
            Self::Sync { .. } | Self::Mix { .. } => Output::Percent,
        }
    }

    /// The control this curve follows, for the one kind that follows one.
    pub fn control(&self) -> Option<&str> {
        match self {
            Self::Sync { control, .. } => Some(control),
            _ => None,
        }
    }
}
