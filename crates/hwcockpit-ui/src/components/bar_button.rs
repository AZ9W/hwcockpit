// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The button of a bar and its accented twin - 4 px above and below and
//! 10 px beside its word, an edge of `line` with a corner of 4 on `bg_row`,
//! the word at `size::TEXT` in `ink_dim`; under the pointer `bg_row_hot`
//! and the full ink; switched
//! off at 45 % and taking no focus. The accented one is edged and filled
//! with the accent mixed in, and deeper under the pointer.
//!
//! First drawn by the curve editor (undo, redo, discard and apply); the
//! connection panel keeps its own copy of the same button
//! (`shell/connection.rs`), which came first.

use egui::{Color32, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::look::{self, Palette, mix_srgb, size};
use crate::shell::access::Told;
use crate::shell::focus::{Focus, Ring, activated};
use crate::shell::text::{Face, Text, line_height};
use crate::shell::{radius, snapped};

/// The padding round the word (4 px above and below, 10 px beside).
const PAD_Y: f32 = look::SPACE[1];
const PAD_X: f32 = look::SPACE[4];

/// How much of the button a switched-off one keeps.
const OFF: f32 = 0.45;

/// How tall the button stands: its line, its padding, its edge.
pub(crate) fn height() -> f32 {
    line_height(size::TEXT) + 2.0 * (PAD_Y + 1.0)
}

/// How wide a button of this word stands.
pub(crate) fn width(painter: &egui::Painter, word: &str) -> f32 {
    Text::new(
        painter,
        word,
        Face::Body,
        size::TEXT,
        0.0,
        Color32::PLACEHOLDER,
    )
    .width()
        + 2.0 * (PAD_X + 1.0)
}

/// One button of a bar.
pub(crate) struct BarButton<'a> {
    pub(crate) word: &'a str,
    /// The accented one.
    pub(crate) primary: bool,
    /// Switched off (`disabled`): drawn at 45 % over `behind`, no focus.
    pub(crate) off: bool,
    /// What the button stands on, for the switched-off one's fade.
    pub(crate) behind: Color32,
}

impl BarButton<'_> {
    /// Draws the button with its box at `at`; says whether it was pressed,
    /// and the response, for a tip.
    pub(crate) fn show(
        &self,
        ui: &Ui,
        id: Id,
        at: egui::Pos2,
        palette: &Palette,
        focus: &mut Focus,
    ) -> (bool, egui::Response) {
        let painter = ui.painter();
        let rect = Rect::from_min_size(at, vec2(width(painter, self.word), height()));
        let sense = if self.off {
            Sense::hover()
        } else {
            Sense::click()
        };
        let mut response = ui.interact(rect, id, sense);
        if self.off {
            response = response.on_hover_cursor(CursorIcon::NotAllowed);
        } else {
            response = response.on_hover_cursor(CursorIcon::PointingHand);
            focus.stop(ui, &response, Ring::around(rect, 4.0));
        }
        Told::button(self.word).disabled(self.off).on(ui, &response);
        let hot = response.hovered() && !self.off;
        let (fill, edge, ink) = if self.primary {
            (
                palette.tint(
                    mix_srgb(palette.accent, if hot { 0.32 } else { 0.2 }, palette.bg_row),
                    palette.bg_row,
                ),
                mix_srgb(palette.accent, 0.55, palette.line),
                palette.ink,
            )
        } else if hot {
            (palette.bg_row_hot, palette.line, palette.ink)
        } else {
            (palette.bg_row, palette.line, palette.ink_dim)
        };
        // Switched off, in a contrast theme `GrayText`, edge and word
        // (measured on 2026-11-02,
        // the curve editor's undo and redo).
        let faded = |colour: Color32| match (self.off, palette.forced) {
            (true, Some(system)) => system.gray_text,
            (true, None) => mix_srgb(colour, OFF, self.behind),
            (false, _) => colour,
        };
        let boxed = snapped(ui, rect);
        let fill = if palette.forced.is_some() {
            fill
        } else {
            faded(fill)
        };
        painter.rect_filled(boxed, radius(4.0), fill);
        painter.rect_stroke(
            boxed,
            radius(4.0),
            Stroke::new(1.0, faded(edge)),
            StrokeKind::Inside,
        );
        let line = line_height(size::TEXT);
        Text::new(painter, self.word, Face::Body, size::TEXT, 0.0, faded(ink)).paint_in_line(
            painter,
            pos2(rect.min.x + 1.0 + PAD_X, rect.min.y + 1.0 + PAD_Y),
            line,
        );
        (!self.off && activated(ui, &response, false), response)
    }
}
