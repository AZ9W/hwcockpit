// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the emergency rules watch on this machine, and what they do not: the
//! card "Was die Notfallregeln überwachen" of the info page (NF-014,
//! ADR-0253).
//!
//! The sentence of what a rule does, a row per part of the machine - its
//! name, and the temperature its rule takes hold at or why none watches it
//! (`watched.rs`) -, and the sentence of what no rule watches. **Without a
//! connection the card says so, and nothing else**, as the card "Windows"
//! does: what the service said before the outage is not the machine of now.

use egui::{Id, Ui};

use super::link::sentence;
use crate::components::field;
use crate::look::{Palette, SPACE};
use crate::model::Model;
use crate::shell::State;
use crate::watched::{parts, said};
use crate::words::Words;

/// Draws the card's body from `left` and `top` inside its edge, `width`
/// wide; says where it ends.
#[expect(
    clippy::too_many_arguments,
    reason = "the card's place, what it reads and the frame's state"
)]
pub(super) fn body(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    model: &Model,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let x = left + SPACE[6];
    let inner = width - 2.0 * SPACE[6];
    let y = top + SPACE[4];
    let sensors = model
        .layout
        .as_ref()
        .map_or(&[][..], |layout| layout.sensors.as_slice());
    let found = parts(
        model.info.as_ref().filter(|_| model.connected),
        sensors,
        words.watched_processor(),
    );
    if found.is_empty() {
        return sentence(ui, words.info_not_connected(), x, y, inner, palette) + SPACE[5];
    }
    let y = sentence(ui, words.watched_lede(), x, y, inner, palette) + SPACE[4];
    let values: Vec<String> = found.iter().map(|part| said(part.guard, words)).collect();
    let (_, wide) = field::columns(inner, found.len());
    let lines: Vec<_> = values
        .iter()
        .map(|value| field::text_lines(ui.painter(), value, wide, palette))
        .collect();
    let heights: Vec<f32> = lines
        .iter()
        .map(|lines| field::text_height(lines, None))
        .collect();
    let laid = field::lay(x, y, inner, &heights);
    let labels: Vec<&str> = found.iter().map(|part| part.name.as_str()).collect();
    field::paint(ui, &laid, &labels, palette);
    for (at, (lines, value)) in lines.iter().zip(&laid.values).enumerate() {
        field::show_text(
            ui,
            id.with(("row", at)),
            lines,
            *value,
            laid.wide,
            None,
            palette,
            state,
        );
    }
    let foot_top = y + laid.height + SPACE[4];
    sentence(ui, words.watched_foot(), x, foot_top, inner, palette) + SPACE[5]
}
