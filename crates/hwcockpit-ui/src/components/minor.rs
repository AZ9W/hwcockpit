// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The small button of a part beside readings (ADR-0074): at least
//! `look::TARGET` each way, 2 px above and below and 8 px beside its word,
//! an edge of `line` with a corner of 4, the word at `size::SMALL` in
//! `ink_dim`; under the pointer a field of `bg_row` and the full ink;
//! switched off at 40 % and taking no focus.
//!
//! The strip with the log draws its "Neu laden" and "Schließen" with it as
//! well (`shell/log_strip.rs`).

use egui::{
    Color32, CornerRadius, CursorIcon, Id, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, vec2,
};

use crate::look::{self, Palette, size};
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::{Ring, activated};
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height};

/// The edge's width.
const EDGE: f32 = 1.0;

/// The corner.
const CORNER: f32 = 4.0;

/// A small button, laid out.
#[expect(
    clippy::struct_excessive_bools,
    reason = "the states of the button, each said on its own"
)]
pub(crate) struct Minor {
    word: String,
    text: Text,
    /// The edge, `line` or the tone a variant gives it.
    edge: Option<Color32>,
    /// The word's ink, `ink_dim` or the tone a variant gives it.
    ink: Option<Color32>,
    /// Drawn as the side of a switch that is in force.
    pressed: bool,
    /// The edge under the pointer, where a variant gives it one (the mix's
    /// button that removes an input).
    hot_edge: Option<Color32>,
    /// What its tip says.
    says: Option<String>,
    /// The face of its word: the body's, or the mono face of an arrow (the
    /// mix's nudges).
    face: Face,
    /// Refused while it keeps the keyboard: at 45 %, the
    /// pointer "not allowed", a press swallowed.
    refused: bool,
    /// Waiting for what it set off: a press swallowed, not
    /// dimmed, the pointer waiting.
    waiting: bool,
    /// Its name where its word does not say it.
    name: Option<String>,
    /// One side of a switch, which says whether it is in force.
    toggle: bool,
    /// Whether what it discloses is open, where it discloses something.
    expanded: Option<bool>,
    /// What it discloses while that is drawn.
    controls: Option<Id>,
}

impl Minor {
    /// A button saying `word`.
    pub(crate) fn new(painter: &Painter, word: &str, palette: &Palette) -> Self {
        Self {
            word: word.to_owned(),
            text: Text::new(painter, word, Face::Body, size::SMALL, 0.0, palette.ink_dim),
            edge: None,
            ink: None,
            pressed: false,
            hot_edge: None,
            says: None,
            face: Face::Body,
            refused: false,
            waiting: false,
            name: None,
            toggle: false,
            expanded: None,
            controls: None,
        }
    }

    /// The same as a button that discloses something, saying whether it is
    /// open: the service page's button for the strip with the log.
    pub(crate) fn discloses(mut self, open: bool) -> Self {
        self.expanded = Some(open);
        self
    }

    /// The node told under `id` is what it changes, where that is drawn.
    pub(crate) fn controls(mut self, id: Option<Id>) -> Self {
        self.controls = id;
        self
    }

    /// The same named otherwise than by its word, for whatever reads the
    /// window out: an arrow, a word that needs what it acts on.
    pub(crate) fn named(mut self, name: &str) -> Self {
        self.name = Some(name.to_owned());
        self
    }

    /// The same refused where `refused`, and waiting where `waiting`, both
    /// keeping the keyboard (the accounts approved to operate).
    pub(crate) fn held(mut self, refused: bool, waiting: bool) -> Self {
        self.refused = refused;
        self.waiting = waiting;
        self
    }

    /// The same as the side of a two-button switch, in force where `on`
    /// (the curve's parameters): edged in the accent on its tint of
    /// `bg_row`, the word in the full ink.
    pub(crate) fn pressed(mut self, on: bool) -> Self {
        self.pressed = on;
        self.toggle = true;
        self
    }

    /// The same with another edge under the pointer.
    pub(crate) fn hot_edged(mut self, edge: Color32) -> Self {
        self.hot_edge = Some(edge);
        self
    }

    /// The same with a tip behind it.
    pub(crate) fn says(mut self, says: &str) -> Self {
        self.says = Some(says.to_owned());
        self
    }

    /// The same with its word in the mono face, for an arrow.
    pub(crate) fn mono(mut self, painter: &Painter, palette: &Palette) -> Self {
        self.face = Face::Mono;
        self.text = Text::new(
            painter,
            &self.word,
            Face::Mono,
            size::SMALL,
            0.0,
            palette.ink_dim,
        );
        self
    }

    /// The same with its edge in another colour: the control page's
    /// warning, an edge in the colour of "look here".
    pub(crate) fn edged(mut self, edge: Color32) -> Self {
        self.edge = Some(edge);
        self
    }

    /// The same with its word in another colour, at rest and under the
    /// pointer: the control page's warning, in `warn`.
    pub(crate) fn inked(mut self, ink: Color32) -> Self {
        self.ink = Some(ink);
        self
    }

    /// How wide it is: its word, the padding and the edge, and no narrower
    /// than `look::TARGET`.
    pub(crate) fn width(&self) -> f32 {
        (self.text.width() + 2.0 * (look::SPACE[3] + EDGE)).max(look::TARGET)
    }

    /// How tall it is: one line of small type, the padding and the edge,
    /// and no lower than `look::TARGET`.
    pub(crate) fn height() -> f32 {
        (line_height(size::SMALL) + 2.0 * (look::SPACE[0] + EDGE)).max(look::TARGET)
    }

    /// How far its word's baseline lies under its top edge, which is the
    /// button's baseline in a row aligned on baselines.
    pub(crate) fn baseline() -> f32 {
        let line = line_height(size::SMALL);
        (Self::height() - line) / 2.0
            + crate::shell::text::baseline_in(Face::Body, size::SMALL, line)
    }

    /// Draws it with its top left at `at`; says whether it was set off. A
    /// button switched off is drawn at 40 % and is no stop of the keyboard.
    pub(crate) fn show(
        &self,
        ui: &Ui,
        id: Id,
        at: Pos2,
        enabled: bool,
        palette: &Palette,
        state: &mut State,
    ) -> bool {
        let rect = Rect::from_min_size(at, vec2(self.width(), Self::height()));
        let response = ui.interact(
            rect,
            id,
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let held = self.refused || self.waiting;
        let response = if self.waiting {
            response.on_hover_cursor(CursorIcon::Progress)
        } else if enabled && !self.refused {
            response.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            response.on_hover_cursor(CursorIcon::NotAllowed)
        };
        if enabled {
            state.focus.stop(ui, &response, Ring::around(rect, CORNER));
        }
        // Its word or its name, its tip as its description, refused or
        // switched off.
        let mut said = Told::button(self.name.as_deref().unwrap_or(&self.word))
            .described(self.says.as_deref().unwrap_or_default())
            .disabled(!enabled || self.refused);
        if self.toggle {
            said = said.checked(self.pressed);
        }
        if let Some(open) = self.expanded {
            said = said.expanded(open);
        }
        if let Some(controlled) = self.controls {
            said = said.controls(controlled);
        }
        said.on(ui, &response);
        // Switched off, in a contrast theme `GrayText` (measured on
        // 2026-11-02, "Alles ans BIOS"
        // without the right to operate).
        let fade = |colour: Color32| {
            if let (false, Some(system)) = (enabled, palette.forced) {
                system.gray_text
            } else if !enabled {
                colour.gamma_multiply(0.4)
            } else if self.refused && !self.waiting {
                colour.gamma_multiply(0.45)
            } else {
                colour
            }
        };
        let painter = ui.painter();
        let boxed = snapped(ui, rect);
        let hot = enabled && !held && response.hovered();
        if let Some(says) = self.says.as_deref() {
            let keyboard = state.focus.visible(true);
            state.tips.show(
                ui,
                &response,
                Some(says),
                crate::components::tip::Side::Top,
                palette,
                keyboard,
            );
        }
        if self.pressed {
            // `Canvas` in a contrast theme.
            let tint = look::mix_srgb(palette.accent, 0.18, palette.bg_row);
            let field = fade(palette.tint(tint, palette.bg_row));
            painter.rect_filled(boxed, crate::shell::radius(CORNER), field);
        } else if hot {
            painter.rect_filled(boxed, crate::shell::radius(CORNER), palette.bg_row);
        }
        let edge = if self.pressed {
            palette.accent
        } else if hot && let Some(edge) = self.hot_edge {
            edge
        } else {
            self.edge.unwrap_or(palette.line)
        };
        painter.rect_stroke(
            boxed,
            CornerRadius::same(4),
            Stroke::new(EDGE, fade(edge)),
            StrokeKind::Inside,
        );
        let ink = match self.ink {
            Some(ink) => ink,
            None if hot || self.pressed => palette.ink,
            None => palette.ink_dim,
        };
        let text = Text::new(painter, &self.word, self.face, size::SMALL, 0.0, fade(ink));
        let baseline = if self.face == Face::Mono {
            // A line 1.1 times the size, in the middle of the button.
            let line = size::SMALL * 1.1;
            (Self::height() - line) / 2.0
                + crate::shell::text::baseline_in(Face::Mono, size::SMALL, line)
        } else {
            Self::baseline()
        };
        text.paint_on_baseline(
            painter,
            rect.min.x + (rect.width() - text.width()) / 2.0,
            rect.min.y + baseline,
        );
        let pressed = activated(ui, &response, false);
        enabled && !held && pressed
    }
}
