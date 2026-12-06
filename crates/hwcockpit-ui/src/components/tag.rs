// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A quiet word in a frame beside a name - 5 px beside the word, an edge of
//! `line`, a corner of 3 px, `size::SMALL` in `ink_faint` - and the
//! variants that tint it: the trust marking (`trust_tag.rs`), the mark of a
//! stale value (`value_mark.rs`), the emergency's tag and an output's role
//! on the overview.
//!
//! Where the word has a sentence behind it, the dotted line is under the
//! word inside the frame, not under the frame (the `Tip` over the word).

use egui::{Color32, CornerRadius, Id, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, vec2};

use crate::components::hint;
use crate::look::{Palette, size};
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height};

/// The padding beside the word.
const PAD: f32 = 5.0;

/// The edge's width.
const EDGE: f32 = 1.0;

/// The corner.
const CORNER: u8 = 3;

/// A word in a frame, laid out.
pub(crate) struct Tag {
    text: Text,
    line: f32,
    edge: Color32,
    fill: Option<Color32>,
    /// What its word takes beyond egui's width with its figures tabular.
    tabular: f32,
    /// Room before the word, for what the caller draws there.
    lead: f32,
}

impl Tag {
    /// The tag: the word at `size::SMALL` in the line the
    /// body's 1.45 gives it, in `ink`, framed in `edge`.
    pub(crate) fn new(painter: &Painter, word: &str, ink: Color32, edge: Color32) -> Self {
        Self {
            text: Text::new(painter, word, Face::Body, size::SMALL, 0.0, ink),
            line: line_height(size::SMALL),
            edge,
            fill: None,
            tabular: 0.0,
            lead: 0.0,
        }
    }

    /// The same as wide as its word would be with tabular figures, as the
    /// window sets a count (`Text::tabular_width`): the frame where it
    /// stands with them, and what follows it in its place.
    pub(crate) fn tabular(mut self, painter: &Painter) -> Self {
        self.tabular = self.text.tabular_width(painter) - self.text.width();
        self
    }

    /// The same with a line box of its own, `factor` times the size:
    /// the mark of a stale value sets 1.5 (`value_mark.rs`).
    pub(crate) fn with_line(mut self, factor: f32) -> Self {
        self.line = (size::SMALL * factor * 64.0).floor() / 64.0;
        self
    }

    /// The same with room before its word: the dot of the processor's state
    /// badge and its gap of 5 px.
    pub(crate) fn with_lead(mut self, lead: f32) -> Self {
        self.lead = lead;
        self
    }

    /// Set inside running text: as tall as its letters' box and no line of
    /// its own (the info page's licences).
    pub(crate) fn inline(mut self) -> Self {
        let (ascent, descent) = crate::shell::text::letters(Face::Body, size::SMALL);
        self.line = ascent + descent;
        self
    }

    /// The same filled.
    pub(crate) fn filled(mut self, fill: Color32) -> Self {
        self.fill = Some(fill);
        self
    }

    /// The tag in the window's plain colours: `ink_faint` in `line`.
    pub(crate) fn plain(painter: &Painter, word: &str, palette: &Palette) -> Self {
        Self::new(painter, word, palette.ink_faint, palette.line)
    }

    /// How wide it is, its frame included.
    /// Its word.
    #[cfg(test)]
    pub(crate) fn word(&self) -> &str {
        self.text.text()
    }

    pub(crate) fn width(&self) -> f32 {
        self.lead + self.text.width() + self.tabular + 2.0 * (PAD + EDGE)
    }

    /// How tall it is, its frame included.
    pub(crate) fn height(&self) -> f32 {
        self.line + 2.0 * EDGE
    }

    /// How far its word's baseline lies under its top edge: what lines it up
    /// with the words beside it in a row aligned on their baselines.
    pub(crate) fn baseline(&self) -> f32 {
        EDGE + self.text.baseline_in(self.line)
    }

    /// Draws it with its top left at `at`, with `says` behind its word where
    /// there is something to say; says its box.
    pub(crate) fn show(
        &self,
        ui: &Ui,
        id: Id,
        at: Pos2,
        says: Option<&str>,
        palette: &Palette,
        state: &mut State,
    ) -> Rect {
        let rect = Rect::from_min_size(at, vec2(self.width(), self.height()));
        let painter = ui.painter();
        if let Some(fill) = self.fill {
            painter.rect_filled(rect, CornerRadius::same(CORNER), fill);
        }
        painter.rect_stroke(
            rect,
            CornerRadius::same(CORNER),
            Stroke::new(EDGE, self.edge),
            StrokeKind::Inside,
        );
        hint::show(
            ui,
            id,
            &self.text,
            at.x + EDGE + PAD + self.lead,
            at.y + self.baseline(),
            self.line,
            says,
            palette,
            state,
        );
        rect
    }

    /// The same inside a grid that keeps the keyboard to itself (the
    /// sensors' tree): no stop of Tab's, its sentence open while `here` -
    /// while the grid's keyboard is on it (`hint::show_here`).
    #[expect(
        clippy::too_many_arguments,
        reason = "its place, its sentence, the grid's keyboard and the frame's state"
    )]
    pub(crate) fn show_here(
        &self,
        ui: &Ui,
        id: Id,
        at: Pos2,
        says: Option<&str>,
        here: bool,
        palette: &Palette,
        state: &mut State,
    ) -> Rect {
        let rect = self.paint_frame(ui.painter(), at);
        hint::show_here(
            ui,
            id,
            &self.text,
            at.x + EDGE + PAD + self.lead,
            at.y + self.baseline(),
            self.line,
            says,
            here,
            palette,
            state,
        );
        rect
    }

    /// Its ground and its edge, at `at`; says its box.
    fn paint_frame(&self, painter: &Painter, at: Pos2) -> Rect {
        let rect = Rect::from_min_size(at, vec2(self.width(), self.height()));
        if let Some(fill) = self.fill {
            painter.rect_filled(rect, CornerRadius::same(CORNER), fill);
        }
        painter.rect_stroke(
            rect,
            CornerRadius::same(CORNER),
            Stroke::new(EDGE, self.edge),
            StrokeKind::Inside,
        );
        rect
    }

    /// Draws it without a sentence and without the frame's state: for a
    /// picture of a row that takes no keyboard.
    pub(crate) fn paint(&self, painter: &Painter, at: Pos2) -> Rect {
        let rect = Rect::from_min_size(at, vec2(self.width(), self.height()));
        if let Some(fill) = self.fill {
            painter.rect_filled(rect, CornerRadius::same(CORNER), fill);
        }
        painter.rect_stroke(
            rect,
            CornerRadius::same(CORNER),
            Stroke::new(EDGE, self.edge),
            StrokeKind::Inside,
        );
        self.text.paint_on_baseline(
            painter,
            at.x + EDGE + PAD + self.lead,
            at.y + self.baseline(),
        );
        rect
    }
}
