// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! "Folgen": the switch that lets the log's list ask again by itself, and
//! the mark that says what that means.
//!
//! Drawn in two places since ADR-0126 and written once: on the log page and
//! in the strip at the foot of the window. The switch is the same in both;
//! what stops the asking is not - leaving the page there, closing the strip
//! here - so the sentence is handed in. It holds no state: whoever draws it
//! holds the switch, and the feed reads it from there.
//!
//! The label is the box and its word, 6 px apart, at `size::TEXT` in
//! `ink_dim`; the box is the one in the theme's scheme
//! (`tick::themed_box`). A press anywhere on the label switches, and so
//! does Space with the focus on the box - not Enter, which a checkbox
//! leaves alone. The mark (`explain.rs`) stands after it, as far as the
//! row the two stand in spaces its items.

use egui::{CursorIcon, Id, PointerButton, Rect, Sense, Ui, pos2, vec2};

use super::{explain, tick};
use crate::look::{self, Palette, size};
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::Ring;
use crate::shell::text::{Face, Text, line_height};

/// The box's side.
const BOX: f32 = tick::BOX_SIDE;

/// How wide the label and its mark stand together, with `gap` between.
pub(crate) fn width(painter: &egui::Painter, word: &str, gap: f32) -> f32 {
    tick::width(painter, word) + gap + explain::glyph(size::BODY)
}

/// Draws the label from `left`, centred on `middle`, and the mark `gap`
/// after it, saying `why`. Flips `on` where it was pressed and says so,
/// with where the mark ends and the two controls.
#[expect(
    clippy::too_many_arguments,
    reason = "the switch's place, its state, its words and the frame's"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    middle: f32,
    gap: f32,
    on: &mut bool,
    why: &str,
    palette: &Palette,
    state: &mut State,
) -> (bool, f32, Vec<Id>) {
    let speech = state.speech;
    let painter = ui.painter();
    let line = line_height(size::TEXT);
    let word = Text::new(
        painter,
        speech.log_follow(),
        Face::Body,
        size::TEXT,
        0.0,
        palette.ink_dim,
    );
    let label = Rect::from_min_size(
        pos2(left, middle - line / 2.0),
        vec2(BOX + look::SPACE[2] + word.width(), line),
    );
    let response = ui
        .interact(label, id.with("switch"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    Told::new(egui::Role::CheckBox)
        .named(speech.log_follow())
        .checked(*on)
        .on(ui, &response);
    let square = Rect::from_min_size(pos2(left, middle - BOX / 2.0), vec2(BOX, BOX));
    state.focus.stop(ui, &response, Ring::around(square, 2.0));
    let by_enter = ui.input(|input| input.key_pressed(egui::Key::Enter))
        && !response.clicked_by(PointerButton::Primary);
    let flipped = response.clicked() && !by_enter;
    if flipped {
        *on = !*on;
    }
    tick::themed_box(ui, square, *on, 1.0, palette);
    word.paint_in_line(
        painter,
        pos2(left + BOX + look::SPACE[2], label.min.y),
        line,
    );
    let glyph = explain::glyph(size::BODY);
    let mark = explain::show(
        ui,
        id.with("why"),
        pos2(label.max.x + gap, middle - glyph / 2.0),
        size::BODY,
        &explain::Says::about(&*speech, why, speech.log_follow()),
        palette,
        &mut state.focus,
    );
    (
        flipped,
        mark.max.x - (mark.width() - glyph) / 2.0,
        vec![response.id, id.with("why")],
    )
}
