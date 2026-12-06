// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The choice of how much of the log is asked for, as the list's own
//! switch.
//!
//! Drawn in two places since ADR-0126 - in the bar over the log page's list
//! and in the head of the strip at the foot of the window - and written
//! once, so that the two are one control and not two that agree for now.
//! The loose row of a choice (`choice.rs`) of the four levels, each "this
//! and everything worse", as the service reads one; named by `level_name`,
//! the level a line arrived with, and not by `log_level_name`, the setting.

use egui::{Id, Pos2, Rect, Ui};

use super::choice;
use crate::logs::Level;
use crate::look::Palette;
use crate::shell::focus::Focus;
use crate::words::Words;

/// Draws the row from `at` within `width`, `least` chosen; says the level
/// chosen by this frame's press or key, if one was, the row's box, and its
/// buttons' controls.
#[expect(
    clippy::too_many_arguments,
    reason = "the row's place, its level, its words and the frame's keyboard"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    at: Pos2,
    width: f32,
    least: Level,
    palette: &Palette,
    focus: &mut Focus,
    words: &dyn Words,
) -> (Option<Level>, Rect, Vec<Id>) {
    let labels: Vec<String> = Level::ALL
        .iter()
        .map(|level| words.level_name(level.word()))
        .collect();
    let chosen = Level::ALL
        .iter()
        .position(|level| *level == least)
        .unwrap_or_default();
    let (picked, row, responses) =
        choice::show_row(ui, id, at, width, &labels, chosen, palette, focus);
    // A second press on the chosen button changes nothing (ADR-0051).
    let picked = picked
        .and_then(|index| Level::ALL.get(index).copied())
        .filter(|level| *level != least);
    (
        picked,
        row,
        responses.iter().map(|response| response.id).collect(),
    )
}

/// How wide the row stands, for laying out what follows it.
pub(crate) fn width(painter: &egui::Painter, words: &dyn Words) -> f32 {
    let labels: Vec<String> = Level::ALL
        .iter()
        .map(|level| words.level_name(level.word()))
        .collect();
    choice::placed(painter, Pos2::ZERO, f32::INFINITY, &labels)
        .1
        .width()
}
