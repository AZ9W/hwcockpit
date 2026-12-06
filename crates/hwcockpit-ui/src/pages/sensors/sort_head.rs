// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The head of one column of the sensors' table, and the button that sorts
//! by it (F-050).
//!
//! The whole cell is the button: padded 5 px above and below and 12 px at
//! the right, the word in capitals at the table's size, weight 600, its
//! letters 0.04 em apart, in the faint ink and the full one under the pointer. The arrow
//! of the sorted column in the accent at 9 px keeps its room - 0.7 em of
//! its type - whether or not it is drawn, 4 px from the word: after
//! it, and before it in a column of numbers, whose word stands on the
//! numbers' right edge. Only the sorted column carries the sentence that
//! says how it sorts.

use egui::{Color32, CursorIcon, Id, Rect, Response, Sense, Shape, Ui, pos2};

use crate::components::tip::Side;
use crate::look::{Palette, SPACE, size};
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::Ring;
use crate::shell::text::{Face, Text, line_height};

/// The arrow's room: 0.7 em of its 9 px at least.
const ARROW: f32 = 0.7 * 9.0;

/// How tall a head stands: its line and 5 px above and below.
pub(crate) fn height() -> f32 {
    line_height(size::TEXT) + 2.0 * 5.0
}

/// One column's head as the table hands it over.
pub(crate) struct Head<'a> {
    pub(crate) label: &'a str,
    /// Right-aligned: a number, not a word.
    pub(crate) numeric: bool,
    /// Whether it is the column in force, and its direction.
    pub(crate) sorted: Option<bool>,
}

/// Draws the head over the column from `left` to `right`, its top at
/// `top`. `grid` is the tree, which is one stop of the keyboard. Says the
/// button's response and its box.
#[expect(
    clippy::too_many_arguments,
    reason = "the head, its place, and the frame's state"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    head: &Head<'_>,
    left: f32,
    right: f32,
    top: f32,
    grid: bool,
    palette: &Palette,
    state: &mut State,
) -> (Response, Rect) {
    let painter = ui.painter();
    let rect = Rect::from_min_max(pos2(left, top), pos2(right, top + height()));
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    // A column's head that sorts by it, with its sort order.
    Told::new(egui::Role::ColumnHeader)
        .named(head.label)
        .sorted(head.sorted)
        .on(ui, &response);
    if !grid {
        state.focus.stop(ui, &response, Ring::around(rect, 0.0));
    }
    let speech = state.speech;
    let said = head
        .sorted
        .map(|ascending| speech.sorted_by(head.label, ascending));
    let keyboard = state.focus.visible(true);
    state
        .tips
        .show(ui, &response, said.as_deref(), Side::Top, palette, keyboard);
    let ink = if response.hovered() {
        palette.ink
    } else {
        palette.ink_faint
    };
    let word = Text::new(
        painter,
        &head.label.to_uppercase(),
        Face::Semibold,
        size::TEXT,
        0.04 * size::TEXT,
        ink,
    );
    let line = line_height(size::TEXT);
    let baseline = top + 5.0 + word.baseline_in(line);
    let end = right - SPACE[5];
    let (word_x, arrow_x) = if head.numeric {
        (end - word.width(), end - word.width() - SPACE[1] - ARROW)
    } else {
        (left, left + word.width() + SPACE[1])
    };
    word.paint_on_baseline(painter, word_x, baseline);
    if let Some(ascending) = head.sorted {
        arrow(painter, arrow_x, baseline, ascending, palette.accent);
    }
    (response, rect)
}

/// The arrow `▲` or `▼` of 9 px on the baseline: a triangle 0.6 em wide
/// and as tall, its foot a pixel over the baseline.
fn arrow(painter: &egui::Painter, x: f32, baseline: f32, up: bool, colour: Color32) {
    let wide = 0.6 * 9.0;
    let (top, foot) = (baseline - 1.0 - wide * 0.87, baseline - 1.0);
    let points = if up {
        vec![
            pos2(x, foot),
            pos2(x + wide / 2.0, top),
            pos2(x + wide, foot),
        ]
    } else {
        vec![
            pos2(x, top),
            pos2(x + wide, top),
            pos2(x + wide / 2.0, foot),
        ]
    };
    painter.add(Shape::convex_polygon(points, colour, egui::Stroke::NONE));
}
