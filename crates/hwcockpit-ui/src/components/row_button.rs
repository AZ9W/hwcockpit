// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One click in the look of a choice's button (`choice.rs`), as the sensors'
//! table and tools draw it, for a single click that is no choice between
//! several.
//!
//! 3 px above and below, 10 px beside, an edge of `line` with the window's
//! corner on `bg_row`, the word at `size::TEXT` in `ink_dim` and the
//! full ink under the pointer. Waiting, it refuses a press and stays a stop of
//! the keyboard in the faint ink, so that the sentence why can be reached.

use egui::{CursorIcon, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::components::tip::Side;
use crate::look::{self, Palette, size};
use crate::shell::access::Told;
use crate::shell::focus::Ring;
use crate::shell::text::{Face, Text, line_height};
use crate::shell::{State, radius, snapped};

/// How tall the button stands: its line, 3 px above and below, its edge.
pub(crate) fn height() -> f32 {
    line_height(size::TEXT) + 2.0 * (3.0 + 1.0)
}

/// How wide it stands with this word.
pub(crate) fn width(painter: &egui::Painter, word: &str) -> f32 {
    Text::new(
        painter,
        word,
        Face::Body,
        size::TEXT,
        0.0,
        egui::Color32::PLACEHOLDER,
    )
    .width()
        + 2.0 * (look::SPACE[4] + 1.0)
}

/// Draws the button with its top left at `at`; `waits` draws it waiting,
/// with `says` behind it. Says what the pointer and the keys did to it -
/// a waiting button's press is the caller's to pass over.
#[expect(
    clippy::too_many_arguments,
    reason = "the button's place, its word, whether it waits and why, and the frame's state"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    at: egui::Pos2,
    word: &str,
    waits: bool,
    says: Option<&str>,
    palette: &Palette,
    state: &mut State,
) -> Response {
    let painter = ui.painter();
    let rect = Rect::from_min_size(at, vec2(width(painter, word), height()));
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(if waits {
            CursorIcon::Default
        } else {
            CursorIcon::PointingHand
        });
    // What is behind it its description.
    let says = says.filter(|says| !says.is_empty());
    let mut told = Told::button(word).disabled(waits);
    if let Some(says) = says {
        told = told.described(says);
    }
    told.on(ui, &response);
    state
        .focus
        .stop(ui, &response, Ring::around(rect, look::RADIUS));
    let keyboard = state.focus.visible(true);
    state
        .tips
        .show(ui, &response, says, Side::Top, palette, keyboard);
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, radius(look::RADIUS), palette.bg_row);
    painter.rect_stroke(
        boxed,
        radius(look::RADIUS),
        Stroke::new(1.0, palette.line),
        StrokeKind::Inside,
    );
    let ink = if waits {
        palette.ink_faint
    } else if response.hovered() {
        palette.ink
    } else {
        palette.ink_dim
    };
    let line = line_height(size::TEXT);
    let text = Text::new(painter, word, Face::Body, size::TEXT, 0.0, ink);
    let left = rect.min.x + 1.0 + look::SPACE[4];
    let top = rect.min.y + 1.0 + 3.0;
    // The button is what the tip hangs off itself: no dotted line under
    // its word.
    text.paint_in_line(painter, pos2(left, top), line);
    response
}
