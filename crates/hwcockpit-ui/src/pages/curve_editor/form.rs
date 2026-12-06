// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The pieces of a curve's settings - until ADR-0275 the right column,
//! since then the panel under the graph -, which each of its sections uses: the field, the
//! line, its name, what is set, a line that only shows, the unit, the hint
//! and the number field, drawn once here and laid out from the boxes
//! measured at 1240 px on 2026-10-31.
//!
//! - **A field** is padded 8 px above and below and 12 px beside; one that
//!   follows another has a line of `line_soft` over it.
//! - **A line** is a name on the left and what is set, or shown, anchored to
//!   the right, 5 px under the line before it.
//!   A line with a number field is 21 px: the field 1 px under its top, the
//!   name's line box 0.34 px under it, the unit 2 px under it and 3 px and a
//!   space of the body's type after the field. A line with a minor button
//!   or a list of choices is 24 px, the name's line box 1.85 px under its top. A line
//!   that only shows is the body's line, 20.3 px: the figure in
//!   the mono face 2 px under its top, its unit in the mono face at
//!   `size::SMALL` 5 px under it.
//! - **A hint** is the small type in `ink_faint` (`warn` for something
//!   unfinished, `bad` for a refusal), 4 px under what it explains, its
//!   lines 15.94 px; a line after it stands 5 px under it.

use egui::{Color32, Id, Rect, Ui, pos2, vec2};

use crate::components::number_field;
use crate::look::{self, Palette, size};
use crate::shell::State;
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height, wrapped};

/// A field's padding: 8 px above and below, 12 px beside.
pub(crate) const FIELD_Y: f32 = look::SPACE[3];
pub(crate) const FIELD_X: f32 = look::SPACE[5];

/// Between two lines, and from a hint to the line after it.
pub(crate) const LINE_GAP: f32 = 5.0;

/// Over a hint.
pub(crate) const HINT_GAP: f32 = look::SPACE[1];

/// The heights of the three kinds of line, as measured.
pub(crate) const NUMBER_LINE: f32 = 21.0;
pub(crate) const CONTROL_LINE: f32 = 24.0;

/// The body's line, 20.3 px.
pub(crate) fn body_line() -> f32 {
    line_height(size::BODY)
}

/// A hint's line, 15.94 px.
pub(crate) fn hint_line() -> f32 {
    line_height(size::SMALL)
}

/// Paints `text` of `face` at `size` with its letters' box from `top`
/// (`letters` in `shell/text.rs`): where an inline element's box is
/// measured, its letters stand.
pub(crate) fn paint_from(ui: &Ui, text: &Text, face: Face, size: f32, x: f32, top: f32) {
    let (ascent, _) = crate::shell::text::letters(face, size);
    text.paint_on_baseline(ui.painter(), x, top + ascent);
}

/// The column inside its edge, where its sections stand: from `left`,
/// `width` wide.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Column {
    pub(crate) left: f32,
    pub(crate) width: f32,
}

impl Column {
    /// Where a field's lines begin, inside its padding.
    pub(crate) fn inner_left(self) -> f32 {
        self.left + FIELD_X
    }

    /// How wide a field's lines are.
    pub(crate) fn inner_width(self) -> f32 {
        self.width - 2.0 * FIELD_X
    }

    /// A section's band with its heading (`section > h2`), a line of
    /// `line` over it where `over`; says where the band ends.
    pub(crate) fn band(
        self,
        ui: &Ui,
        top: f32,
        heading: &str,
        over: bool,
        palette: &Palette,
    ) -> f32 {
        super::curve_now::band(
            ui,
            Rect::from_min_size(pos2(self.left, top), vec2(self.width, 0.0)),
            heading,
            over,
            palette,
        )
    }

    /// Opens a field at `top` - the line of `line_soft` over it where it
    /// follows a field, then its padding -; says where its lines begin.
    pub(crate) fn field(self, ui: &Ui, top: f32, follows: bool, palette: &Palette) -> f32 {
        if follows {
            rule(ui, self.left, self.width, top, palette.line_soft);
            top + 1.0 + FIELD_Y
        } else {
            top + FIELD_Y
        }
    }
}

/// The line of `line_soft` over a field that follows a field, across the
/// column from `left`.
pub(crate) fn rule(ui: &Ui, left: f32, width: f32, y: f32, colour: Color32) {
    ui.painter().rect_filled(
        snapped(ui, Rect::from_min_size(pos2(left, y), vec2(width, 1.0))),
        0.0,
        colour,
    );
}

/// A name of a line in `ink_dim`, its line box from
/// `top`; says how wide it is.
pub(crate) fn name(ui: &Ui, words: &str, x: f32, top: f32, palette: &Palette) -> f32 {
    let text = Text::new(
        ui.painter(),
        words,
        Face::Body,
        size::BODY,
        0.0,
        palette.ink_dim,
    );
    text.paint_in_line(ui.painter(), pos2(x, top), body_line());
    text.width()
}

/// A hint across `width` from `top`, in `colour`; says how tall it is.
pub(crate) fn hint(ui: &Ui, words: &str, left: f32, width: f32, top: f32, colour: Color32) -> f32 {
    let painter = ui.painter();
    let lines = wrapped(painter, words, Face::Body, size::SMALL, colour, width, 0.0);
    let line = hint_line();
    let mut y = top;
    for text in &lines {
        text.paint_in_line(painter, pos2(left, y), line);
        y += line;
    }
    y - top
}

/// A line with a number field: its name, the field and its unit at the
/// right end of the line from `left` across `width`, from `top`. Says the
/// number taken, if the field took one in this frame.
#[expect(
    clippy::too_many_arguments,
    reason = "the line's place, its words, its number and the frame's state"
)]
pub(crate) fn number_line(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    label: &str,
    shown: &str,
    unit: &str,
    spin: number_field::Spin,
    palette: &Palette,
    state: &mut State,
) -> Option<f64> {
    name(ui, label, left, top + 0.34, palette);
    let painter = ui.painter();
    let unit_text = Text::new(
        painter,
        unit,
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    let space = Text::new(painter, " ", Face::Body, size::BODY, 0.0, palette.ink).width();
    let right = left + width;
    let unit_x = right - unit_text.width();
    paint_from(ui, &unit_text, Face::Body, size::SMALL, unit_x, top + 2.0);
    let field = Rect::from_min_size(
        pos2(unit_x - 3.0 - space - number_field::WIDTH, top + 1.0),
        vec2(number_field::WIDTH, number_field::HEIGHT),
    );
    number_field::show(ui, id, field, shown, spin, palette, &mut state.focus)
}

/// A line that shows a figure and does not set it: its name
/// and the figure in the mono face with its unit at the right end.
#[expect(
    clippy::too_many_arguments,
    reason = "the line's place, its words and its figure"
)]
pub(crate) fn plain_line(
    ui: &Ui,
    left: f32,
    width: f32,
    top: f32,
    label: &str,
    figure: &str,
    unit: &str,
    palette: &Palette,
) {
    name(ui, label, left, top, palette);
    plain_figure(ui, left + width, top, figure, unit, palette);
}

/// The figure of a line that only shows, and its unit, ending at `right`; says
/// where the figure begins and how wide it is.
pub(crate) fn plain_figure(
    ui: &Ui,
    right: f32,
    top: f32,
    figure: &str,
    unit: &str,
    palette: &Palette,
) -> (f32, f32) {
    let painter = ui.painter();
    let unit_text = Text::new(
        painter,
        unit,
        Face::Mono,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    let figure_text = Text::new(painter, figure, Face::Mono, size::BODY, 0.0, palette.ink);
    let unit_x = right - unit_text.width();
    let figure_x = unit_x - 3.0 - figure_text.width();
    paint_from(
        ui,
        &figure_text,
        Face::Mono,
        size::BODY,
        figure_x,
        top + 2.0,
    );
    paint_from(ui, &unit_text, Face::Mono, size::SMALL, unit_x, top + 5.0);
    (figure_x, figure_text.width())
}

/// A way on, set as words: at `size::SMALL` in the accent and
/// underlined, its letters' box from `top`; a press, Enter or Space follows
/// it. Says its box and whether it was followed.
pub(crate) fn link(
    ui: &Ui,
    id: Id,
    words: &str,
    x: f32,
    top: f32,
    palette: &Palette,
    state: &mut State,
) -> (Rect, bool) {
    let painter = ui.painter();
    let text = Text::new(
        painter,
        words,
        Face::Body,
        size::SMALL,
        0.0,
        palette.link(palette.accent),
    );
    let (ascent, descent) = crate::shell::text::letters(Face::Body, size::SMALL);
    let rect = Rect::from_min_size(pos2(x, top), vec2(text.width(), ascent + descent));
    let response = ui
        .interact(rect, id, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    state
        .focus
        .stop(ui, &response, crate::shell::focus::Ring::around(rect, 0.0));
    crate::shell::access::Told::button(text.text()).on(ui, &response);

    let baseline = top + ascent;
    text.paint_on_baseline(painter, x, baseline);
    painter.rect_filled(
        snapped(
            ui,
            Rect::from_min_size(pos2(x, baseline.round() + 1.0), vec2(text.width(), 1.0)),
        ),
        0.0,
        palette.link(palette.accent),
    );
    (rect, crate::shell::focus::activated(ui, &response, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The letters' boxes as measured: 19 and 15 px for the body's 14 and
    /// 11, 16 and 13 for the mono face's.
    #[test]
    fn the_letters_boxes_are_as_measured() {
        let whole = |face, size| {
            let (ascent, descent) = crate::shell::text::letters(face, size);
            ascent + descent
        };
        assert!((whole(Face::Body, size::BODY) - 19.0).abs() < 0.01);
        assert!((whole(Face::Body, size::SMALL) - 15.0).abs() < 0.01);
        assert!((whole(Face::Mono, size::BODY) - 16.0).abs() < 0.01);
        assert!((whole(Face::Mono, size::SMALL) - 13.0).abs() < 0.01);
        assert!((body_line() - 20.296_875).abs() < 0.001);
    }
}
