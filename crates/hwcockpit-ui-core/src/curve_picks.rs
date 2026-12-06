// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a person has begun on the page "Profile & Kurven" and not yet acted on
//! (ADR-0226): the questions for a new custom sensor, the input picked to add
//! to a custom sensor or to a mix curve, and the fans ticked to put on a curve.
//!
//! Kept here rather than in egui's memory, because a window opened from the
//! tray is drawn in a new egui context and would start without them; and
//! kept beside the page's own state rather than in it, because the page
//! takes its state out of the window's for the length of a frame, so what a
//! section writes back to the window's state in that frame is what lasts.
//! The window keeps one (`State::curve_picks`) and lets it outlast a window
//! closed to the tray (`State::reopen`).

use std::collections::BTreeMap;

/// The choices of the page not acted on yet (`CurvePicks`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CurvePicks {
    /// The questions for a new custom sensor, while they stand
    /// (`pages/curve_editor/custom_sensors.rs`).
    pub new_sensor: NewSensor,
    /// The input picked to add to a custom sensor and not added yet, by the
    /// custom sensor's id (`pages/curve_editor/custom_sensor_form.rs`).
    pub sensor_inputs: BTreeMap<String, String>,
    /// The input picked to add to a mix curve and not added yet, by the mix
    /// curve's id (`pages/curve_editor/curve_mix.rs`). Kept in the page's own
    /// state until then, it was lost at the end of the very frame it was picked
    /// in, and "Hinzufügen" never came on.
    pub mix_inputs: BTreeMap<String, String>,
    /// The selection that puts fans on a curve
    /// (`pages/curve_editor/curve_fans.rs`).
    pub fans: FanSheet,
}

/// The questions for a new custom sensor (`creating`, `name`, `type`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewSensor {
    pub open: bool,
    pub name: String,
    /// Which of the kinds the form offers, by its place in the list.
    pub kind: usize,
    /// Whether the name field has been handed the keyboard since it opened.
    pub focused: bool,
}

/// The selection of fans to put on a curve: whether it is open, and what
/// is ticked in it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FanSheet {
    pub open: bool,
    pub ticked: Vec<String>,
}
