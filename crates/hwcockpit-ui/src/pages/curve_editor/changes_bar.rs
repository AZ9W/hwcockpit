// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The bar for open changes, under the tabs and for the whole page
//! (ADR-0193): how many changes the draft
//! holds, "Verwerfen" and "Übernehmen".
//!
//! In the colour this window says "unsaved" in: an edge of `warn` mixed
//! half into `line`, 3 px of `warn` at the left, on `bg_panel` with 8 %
//! of `warn` in it; padded 6 px above and below, 12 px beside. The count in
//! the full ink, semibold; the two buttons at the far end, 8 px
//! apart, and the mark that says why storing is refused after them.
//! "Übernehmen" names its key in its tip, Ctrl+S, as undo and redo name
//! theirs (`curve_head.rs`).

use egui::{Id, Rect, Ui, pos2, vec2};

use crate::components::bar_button::{self, BarButton};
use crate::components::explain;
use crate::components::tip::{Side, Tips};
use crate::look::{self, Palette, mix_oklab, mix_srgb, size};
use crate::shell::focus::Focus;
use crate::shell::text::{Face, Text, line_height};
use crate::shell::{radius, snapped};
use crate::words::Words;

/// The bar's padding and the gap between its two buttons.
const PAD_Y: f32 = look::SPACE[2];
const PAD_X: f32 = look::SPACE[5];
const GAP: f32 = look::SPACE[3];

/// What was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pressed {
    Discard,
    Apply,
}

/// How tall the bar stands: its buttons, its padding and its edge (41.39
/// as measured).
pub(crate) fn height() -> f32 {
    bar_button::height() + 2.0 * (PAD_Y + 1.0)
}

/// Draws the bar across `place` from its top; says what was pressed.
#[expect(
    clippy::too_many_arguments,
    reason = "the bar's count, its state and the frame's keyboard"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    place: Rect,
    count: usize,
    busy: bool,
    refused: Option<&str>,
    palette: &Palette,
    words: &dyn Words,
    focus: &mut Focus,
    tips: &mut Tips,
) -> Option<Pressed> {
    let painter = ui.painter();
    let rect = Rect::from_min_size(place.min, vec2(place.width(), height()));
    let fill = mix_oklab(palette.warn, 0.08, palette.bg_panel);
    let boxed = snapped(ui, rect);
    painter.rect_filled(
        boxed,
        radius(look::RADIUS),
        mix_srgb(palette.warn, 0.5, palette.line),
    );
    painter.rect_filled(
        Rect::from_min_max(
            pos2(boxed.min.x + 3.0, boxed.min.y + 1.0),
            pos2(boxed.max.x - 1.0, boxed.max.y - 1.0),
        ),
        radius(look::RADIUS - 1.0),
        fill,
    );
    painter.rect_filled(
        Rect::from_min_size(boxed.min, vec2(3.0, boxed.height())),
        egui::CornerRadius {
            nw: 6,
            sw: 6,
            ne: 0,
            se: 0,
        },
        palette.warn,
    );
    let line = line_height(size::BODY);
    Text::new(
        painter,
        &words.changes_open(count),
        Face::Semibold,
        size::BODY,
        0.0,
        palette.ink,
    )
    .paint_in_line(
        painter,
        pos2(rect.min.x + 3.0 + PAD_X, rect.center().y - line / 2.0),
        line,
    );
    let mark = refused.map_or(0.0, |_| explain::glyph(size::BODY) + GAP);
    let apply_width = bar_button::width(painter, words.apply());
    let discard_width = bar_button::width(painter, words.discard());
    let right = rect.max.x - 1.0 - PAD_X - mark;
    let top = rect.min.y + 1.0 + PAD_Y;
    let (discarded, _) = BarButton {
        word: words.discard(),
        primary: false,
        off: busy,
        behind: fill,
    }
    .show(
        ui,
        id.with("discard"),
        pos2(right - apply_width - GAP - discard_width, top),
        palette,
        focus,
    );
    let (applied, apply) = BarButton {
        word: words.apply(),
        primary: true,
        off: busy || refused.is_some(),
        behind: fill,
    }
    .show(
        ui,
        id.with("apply"),
        pos2(right - apply_width, top),
        palette,
        focus,
    );
    let keyboard = focus.visible(apply.has_focus());
    tips.show(
        ui,
        &apply,
        Some(words.apply_tip()),
        Side::Top,
        palette,
        keyboard,
    );
    if let Some(refused) = refused {
        let glyph = explain::glyph(size::BODY);
        explain::show_end(
            ui,
            id.with("why"),
            pos2(right + GAP, rect.center().y - glyph / 2.0),
            size::BODY,
            &explain::Says::plain(words, refused),
            palette,
            focus,
        );
    }
    if discarded {
        Some(Pressed::Discard)
    } else if applied {
        Some(Pressed::Apply)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 41.39 px: a line of the buttons and the padding.
    #[test]
    fn the_bar_is_41_39_px_tall() {
        assert!((height() - 41.39).abs() < 0.01);
    }
}
