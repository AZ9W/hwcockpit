// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The row at the head of the page "Ausgänge": the one switch that rescues
//! a machine in any state, and under it the sentence that says what it does.
//!
//! "Alles ans BIOS" while HardwareCockpit regulates, in the warning's colour at its
//! edge; "Ans BIOS übergeben" and "Regelung wieder aufnehmen" while everything is
//! with the BIOS. One mark beside the button while the right to press it is missing
//! (ADR-0051). The view leaves the row out where the machine has no output
//! HardwareCockpit may write.
//!
//! "Alles ans BIOS" hands everything over at once, as from every other place
//! (ADR-0244): the window's receipt says it, with the way back on it
//! (`handover.rs`).
//!
//! The page's own button is drawn here ([`act`]) for the bands as well.

use egui::{Color32, CursorIcon, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::components::{explain, tag::Tag};
use crate::look::{self, Palette, mix_oklab, size};
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::{Ring, activated};
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::shell::{radius, snapped};
use crate::words::Words;

/// What was pressed in the row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pressed {
    /// "Alles ans BIOS" (`handover.release`).
    Release,
    /// "Regelung wieder aufnehmen" (`handover.resume`).
    Resume,
}

/// The button's padding beside its word (11 px) and above it (4 px).
const ACT_X: f32 = 11.0;
const ACT_Y: f32 = look::SPACE[1];

/// How wide and tall the page's own button with this word is.
pub(super) fn act_size(ui: &Ui, word: &str) -> egui::Vec2 {
    let text = Text::new(
        ui.painter(),
        word,
        Face::Body,
        size::TEXT,
        0.0,
        Color32::PLACEHOLDER,
    );
    vec2(
        text.width() + 2.0 * (ACT_X + 1.0),
        line_height(size::TEXT) + 2.0 * (ACT_Y + 1.0),
    )
}

/// The page's own button: 4 px of padding above and below and 11 px
/// beside, an edge of `line` with the window's corner on `bg_panel`, the
/// word at `size::TEXT` in `ink_dim`; under the pointer the edge in
/// `ink_faint` and the full ink. `danger` puts the edge and the word in the
/// warning's colour. Switched off at 45 %. Says whether it was pressed.
#[expect(
    clippy::too_many_arguments,
    reason = "the button, its place, its kind and the frame's state"
)]
pub(super) fn act(
    ui: &Ui,
    id: Id,
    at: Pos2,
    word: &str,
    danger: bool,
    enabled: bool,
    palette: &Palette,
    state: &mut State,
) -> bool {
    let rect = Rect::from_min_size(at, act_size(ui, word));
    let response = ui
        .interact(
            rect,
            id,
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        )
        .on_hover_cursor(if enabled {
            CursorIcon::PointingHand
        } else {
            CursorIcon::NotAllowed
        });
    Told::button(word).disabled(!enabled).on(ui, &response);

    if enabled {
        state
            .focus
            .stop(ui, &response, Ring::around(rect, look::RADIUS));
    }
    let hot = enabled && response.hovered();
    let fade = |colour: Color32| {
        if enabled {
            colour
        } else {
            colour.gamma_multiply(0.45)
        }
    };
    let (fill, edge, ink) = match (danger, hot) {
        (true, true) => (
            mix_oklab(palette.warn, 0.14, palette.bg_panel),
            palette.warn,
            palette.warn,
        ),
        (true, false) => (
            palette.bg_panel,
            mix_oklab(palette.warn, 0.55, palette.line),
            palette.warn,
        ),
        (false, true) => (palette.bg_panel, palette.ink_faint, palette.ink),
        (false, false) => (palette.bg_panel, palette.line, palette.ink_dim),
    };
    let painter = ui.painter();
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, radius(look::RADIUS), fade(fill));
    painter.rect_stroke(
        boxed,
        radius(look::RADIUS),
        Stroke::new(1.0, fade(edge)),
        StrokeKind::Inside,
    );
    Text::new(painter, word, Face::Body, size::TEXT, 0.0, fade(ink)).paint_in_line(
        painter,
        pos2(rect.min.x + 1.0 + ACT_X, rect.min.y + 1.0 + ACT_Y),
        line_height(size::TEXT),
    );
    enabled && activated(ui, &response, false)
}

/// What the row is handed.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each a fact the view hands in"
)]
pub(super) struct Head {
    pub(super) released: bool,
    pub(super) can_operate: bool,
    pub(super) busy: bool,
    pub(super) deciding: bool,
}

/// Draws the row and the sentence under it across `column` from `top`; says
/// how tall they came out, and what was pressed.
#[expect(
    clippy::too_many_arguments,
    reason = "the row, its place and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    column: Rect,
    top: f32,
    head: &Head,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Option<Pressed>) {
    let painter = ui.painter();
    let word = if head.released {
        words.resume_all()
    } else {
        words.release_all()
    };
    let button = act_size(ui, word);
    let enabled = head.can_operate && !head.busy && !head.deciding;
    // The mark takes the room of its glyph in the row.
    let mark = if head.can_operate {
        0.0
    } else {
        look::SPACE[3] + explain::glyph(size::BODY)
    };
    let row = button.y;
    let mut x = column.max.x - mark - button.x;
    if head.released {
        let tag = Tag::new(
            painter,
            words.released_now(),
            palette.warn,
            mix_oklab(palette.warn, 0.45, palette.line),
        );
        let at = pos2(
            x - look::SPACE[3] - tag.width(),
            top + (row - tag.height()) / 2.0,
        );
        tag.paint(painter, at);
    }
    let pressed = act(
        ui,
        id.with("act"),
        pos2(x, top),
        word,
        !head.released,
        enabled,
        palette,
        state,
    );
    x += button.x;
    if !head.can_operate {
        let says = if head.released {
            words.needs_operate_resume()
        } else {
            words.needs_operate_release()
        };
        let glyph = explain::glyph(size::BODY);
        explain::show_end(
            ui,
            id.with("why not"),
            pos2(x + look::SPACE[3], top + (row - glyph) / 2.0),
            size::BODY,
            &explain::Says::about(
                words,
                says,
                if head.released {
                    words.resume_all()
                } else {
                    words.release_all()
                },
            ),
            palette,
            &mut state.focus,
        );
    }
    let mut height = row;
    if !head.released {
        let line = line_height(size::NOTE);
        let mut y = top + row + look::GAP;
        for text in wrapped(
            painter,
            words.release_all_why(),
            Face::Body,
            size::NOTE,
            palette.ink_faint,
            column.width(),
            0.0,
        ) {
            text.paint_in_line(painter, pos2(column.min.x, y), line);
            y += line;
        }
        height = y - top;
    }
    let what = match (pressed, head.released) {
        (false, _) => None,
        (true, true) => Some(Pressed::Resume),
        (true, false) => Some(Pressed::Release),
    };
    (height, what)
}
