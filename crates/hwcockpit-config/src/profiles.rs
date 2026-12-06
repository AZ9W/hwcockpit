// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Profiles: which control follows what (F-042, `data-model.md`, section 6).
//!
//! A profile holds the assignment of controls to modes, and it owns its
//! curves: every curve names the profile it belongs to
//! ([`crate::CurveDef::profile`], ADR-0193), and an assignment may name only
//! a curve of its own profile. Control parameters - minimum, ramps,
//! calibration - are the output's and shared across profiles. Exactly one
//! profile is active at a time.

use std::collections::BTreeMap;

#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Profile {
    /// Stable identifier, named by `active_profile`.
    pub id: String,
    /// What it is called on screen.
    pub name: String,
    /// What each control does, by control identifier.
    ///
    /// A control that is not named here is not driven at all, which is the
    /// same as naming it with [`Mode::Auto`]. Both leave it to the hardware.
    #[serde(default)]
    pub assignments: BTreeMap<String, Mode>,
}

/// What one control does in this profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum Mode {
    /// Left to the automatic control of the hardware (F-006).
    ///
    /// Not the same as a curve that happens to produce the same duties: the
    /// service does not write to the control at all, and hands it back if it
    /// held it before.
    Auto,
    /// Held at a fixed duty (F-001).
    ///
    /// Read and checked as before, and written by no program of HardwareCockpit:
    /// the window's way to a fixed duty is a curve of the kind
    /// [`crate::CurveDef::Flat`] in the profile (ADR-0193). The
    /// conversion of a file from before ADR-0193 turns each one into such a
    /// curve.
    Manual {
        /// The duty to hold.
        percent: f32,
    },
    /// Follows a curve (F-002).
    Curve {
        /// Identifier of the curve, one of this profile's own (ADR-0193).
        curve: String,
    },
}
