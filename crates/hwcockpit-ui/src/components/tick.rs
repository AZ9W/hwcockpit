// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A tick box with its words, as the sensors' tools and the log's "follow"
//! draw it - the box and the words in a row centred on one another, 6 px
//! apart, the words at `size::TEXT` in `ink_dim`, the whole label the
//! control.
//!
//! The box is 13 px square with a corner of 2, edged in grey on the panel
//! while it is off, filled in the accent with a white tick while it is on.
//! Drawn by hand, as egui's checkbox does not look like this; nothing of the
//! window's pictures has one ticked yet.

use egui::{CursorIcon, Id, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::look::{self, Palette, size};
use crate::shell::access::Told;
use crate::shell::focus::{Ring, activated};
use crate::shell::text::{Face, Text, line_height};
use crate::shell::{State, snapped};

/// The box's side at 100 %.
const BOX: f32 = 13.0;

/// How wide the label stands with these words.
pub(crate) fn width(painter: &egui::Painter, words: &str) -> f32 {
    BOX + look::SPACE[2]
        + Text::new(
            painter,
            words,
            Face::Body,
            size::TEXT,
            0.0,
            egui::Color32::PLACEHOLDER,
        )
        .width()
}

/// How tall it stands: the line of its words.
pub(crate) fn height() -> f32 {
    line_height(size::TEXT)
}

/// The box and its words as a line of a curve's settings in the curve editor draws
/// them (the hysteresis and the limits): the box first, 2 px under the
/// line's top, the words 7 px after it in the full ink at `size::BODY`, on a
/// line of 20.3 px. The box is drawn in the theme's scheme, as measured on
/// 2026-10-31: off, `#3b3b3b` edged in `#858585` in the dark theme and white
/// edged in `#767676` in the light one; on, the accent with the tick in
/// `#3b3b3b` - white in the light theme. Switched off (`enabled` false), it
/// is drawn at 40 % and takes no press and no focus. Flips `on` and says so
/// where it was pressed.
#[expect(
    clippy::too_many_arguments,
    reason = "the line's place, its words, its state and the frame's"
)]
pub(crate) fn check(
    ui: &Ui,
    id: Id,
    at: egui::Pos2,
    words: &str,
    on: &mut bool,
    enabled: bool,
    palette: &Palette,
    state: &mut State,
) -> bool {
    let painter = ui.painter();
    let line = line_height(size::BODY);
    let text = Text::new(painter, words, Face::Body, size::BODY, 0.0, palette.ink);
    let rect = Rect::from_min_size(at, vec2(BOX + CHECK_GAP + text.width(), line));
    let response = ui.interact(
        rect,
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let response = if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };
    Told::new(egui::Role::CheckBox)
        .named(words)
        .checked(*on)
        .disabled(!enabled)
        .on(ui, &response);
    let square = Rect::from_min_size(pos2(at.x, at.y + look::SPACE[0]), vec2(BOX, BOX));
    let mut flipped = false;
    if enabled {
        state.focus.stop(ui, &response, Ring::around(square, 2.0));
        if activated(ui, &response, false) {
            *on = !*on;
            flipped = true;
        }
    }
    themed_box(ui, square, *on, if enabled { 1.0 } else { 0.4 }, palette);
    text.paint_in_line(painter, pos2(at.x + BOX + CHECK_GAP, at.y), line);
    flipped
}

/// The box in the theme's scheme in `square`, ticked where `on`, at
/// `opacity`: off, `#3b3b3b` edged in `#858585` in the dark theme and white
/// edged in `#767676` in the light one; on, the accent with the tick in
/// `#3b3b3b` - white in the light theme (measured 2026-10-31). For a box
/// drawn apart from its words, as the selection of "Lüfter dieser Kurve"
/// draws its own (an offer switched off at 45 %).
pub(crate) fn themed_box(ui: &Ui, square: Rect, on: bool, opacity: f32, palette: &Palette) {
    let painter = ui.painter();
    let fade = |colour: egui::Color32| colour.gamma_multiply(opacity);
    let controls = &palette.controls;
    let boxed = snapped(ui, square);
    if on {
        // In a contrast theme `Highlight` with the tick in `Canvas`
        // (measured on 2026-11-02, the log page's box in both of the
        // emulation's palettes).
        painter.rect_filled(
            boxed,
            egui::CornerRadius::same(2),
            fade(palette.mark(palette.accent)),
        );
        let mark = match palette.forced {
            Some(system) => system.canvas,
            None => controls.mark,
        };
        let tick = vec![
            pos2(boxed.min.x + 2.6, boxed.min.y + 6.6),
            pos2(boxed.min.x + 5.2, boxed.min.y + 9.2),
            pos2(boxed.min.x + 10.2, boxed.min.y + 3.0),
        ];
        painter.add(Shape::line(tick, Stroke::new(1.8, fade(mark))));
    } else {
        // Off, `CanvasText` round `Canvas` there.
        let (ground, edge) = if let Some(system) = palette.forced {
            (system.canvas, system.canvas_text)
        } else {
            (controls.field, controls.edge)
        };
        painter.rect_filled(boxed, egui::CornerRadius::same(2), fade(ground));
        painter.rect_stroke(
            boxed,
            egui::CornerRadius::same(2),
            Stroke::new(1.0, fade(edge)),
            StrokeKind::Inside,
        );
    }
}

/// The side of the box.
pub(crate) const BOX_SIDE: f32 = BOX;

/// The gap between the box and its words in a line of the curve editor.
const CHECK_GAP: f32 = 7.0;

/// Draws the box and its words from `at`; flips `on` on a press, Space or
/// Enter, and says the response.
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    at: egui::Pos2,
    words: &str,
    on: &mut bool,
    palette: &Palette,
    state: &mut State,
) -> Response {
    let painter = ui.painter();
    let line = height();
    let rect = Rect::from_min_size(at, vec2(width(painter, words), line));
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    Told::new(egui::Role::CheckBox)
        .named(words)
        .checked(*on)
        .on(ui, &response);
    let square = Rect::from_min_size(pos2(at.x, at.y + (line - BOX) / 2.0), vec2(BOX, BOX));
    state.focus.stop(ui, &response, Ring::around(square, 2.0));
    if activated(ui, &response, false) {
        *on = !*on;
    }
    let boxed = snapped(ui, square);
    if *on {
        painter.rect_filled(boxed, egui::CornerRadius::same(2), palette.accent);
        let tick = vec![
            pos2(boxed.min.x + 3.0, boxed.min.y + 6.5),
            pos2(boxed.min.x + 5.5, boxed.min.y + 9.0),
            pos2(boxed.min.x + 10.0, boxed.min.y + 4.0),
        ];
        painter.add(Shape::line(tick, Stroke::new(1.8, palette.bg_panel)));
    } else {
        painter.rect_filled(boxed, egui::CornerRadius::same(2), palette.bg_panel);
        painter.rect_stroke(
            boxed,
            egui::CornerRadius::same(2),
            Stroke::new(1.0, palette.ink_faint),
            StrokeKind::Inside,
        );
    }
    Text::new(painter, words, Face::Body, size::TEXT, 0.0, palette.ink_dim).paint_in_line(
        painter,
        pos2(at.x + BOX + look::SPACE[2], at.y),
        line,
    );
    response
}
