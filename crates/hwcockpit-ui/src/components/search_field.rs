// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A search field in its frame with the cross that empties it, as the sensors
//! page draws it.
//!
//! The frame - an edge of `line_strong` with the window's corner on
//! `bg_panel`, 3 px above and below and 8 px beside -, the lens at the size
//! of the type, 6 px before the field, and the field itself, its text at
//! `size::BODY` in the full ink and its placeholder in the faint one. While
//! the field has the keyboard the frame is edged and ringed in the accent,
//! whatever brought it there, a press as well. The cross stands at the far
//! end only while there is something to empty, 4 px either side, the glyph
//! `×` at `size::GLYPH` in a line of one em.

use egui::{CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2};

use crate::look::{self, Palette, size};
use crate::shell::access::Told;
use crate::shell::focus::{Ring, activated};
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, line_height};
use crate::shell::{State, radius, snapped};

/// The field's own padding round its text: a pixel above and below.
const INPUT_PAD: f32 = 1.0;

/// And 2 px either side.
const INPUT_PAD_X: f32 = 2.0;

/// How tall the field stands: its line, the input's padding, the frame's
/// padding and edge.
pub(crate) fn height() -> f32 {
    line_height(size::BODY) + 2.0 * INPUT_PAD + 2.0 * (3.0 + 1.0)
}

/// What a frame of the field came to.
pub(crate) struct Searched {
    /// The text was changed by typing or by the cross.
    pub(crate) changed: bool,
}

/// Draws the field in `rect` - as tall as [`height`] - with `text` in it;
/// says whether it changed.
#[expect(
    clippy::too_many_arguments,
    reason = "the field's place, its text, its words and the frame's state"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    text: &mut String,
    placeholder: &str,
    clear: &str,
    palette: &Palette,
    state: &mut State,
) -> Searched {
    draw(
        ui,
        id,
        rect,
        text,
        placeholder,
        clear,
        false,
        palette,
        state,
    )
}

/// The same with a passing cross, as the log page has it: the cross stands
/// at the far end only while the field has the keyboard or the pointer and
/// something to empty, and is no stop of the keyboard (measured on
/// 2026-10-31).
#[expect(
    clippy::too_many_arguments,
    reason = "the field's place, its text, its words and the frame's state"
)]
pub(crate) fn show_passing_cross(
    ui: &Ui,
    id: Id,
    rect: Rect,
    text: &mut String,
    placeholder: &str,
    clear: &str,
    palette: &Palette,
    state: &mut State,
) -> Searched {
    draw(ui, id, rect, text, placeholder, clear, true, palette, state)
}

/// The field, with its cross always where there is something to empty, or
/// only while it has the keyboard or the pointer (`passing_cross`).
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the field's place, its text, its words and the frame's state; its parts from left to right"
)]
fn draw(
    ui: &Ui,
    id: Id,
    rect: Rect,
    text: &mut String,
    placeholder: &str,
    clear: &str,
    passing_cross: bool,
    palette: &Palette,
    state: &mut State,
) -> Searched {
    let painter = ui.painter();
    let focused = ui.ctx().memory(|memory| memory.has_focus(id.with("field")));
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, radius(look::RADIUS), palette.bg_panel);
    painter.rect_stroke(
        boxed,
        radius(look::RADIUS),
        Stroke::new(
            1.0,
            if focused {
                palette.accent
            } else {
                palette.line_strong
            },
        ),
        StrokeKind::Inside,
    );
    let left = rect.min.x + 1.0 + look::SPACE[3];
    let right = rect.max.x - 1.0 - look::SPACE[3];
    let middle = rect.center().y;
    // The lens, one em of the field's type, in the middle of the row.
    icons::paint(
        ui,
        Icon::Search,
        Rect::from_min_size(
            pos2(left, middle - size::BODY / 2.0),
            vec2(size::BODY, size::BODY),
        ),
        palette.ink_faint,
    );
    let mut changed = false;
    // The cross, while there is something to empty: `×` at the glyph's size
    // in a line of one em, 4 px either side.
    let mut end = right;
    // A passing cross only while the field has the keyboard or the pointer.
    let shown = !passing_cross || focused || ui.rect_contains_pointer(rect);
    if !text.is_empty() && shown {
        let cross = Text::new(
            painter,
            "×",
            Face::Body,
            size::GLYPH,
            0.0,
            palette.ink_faint,
        );
        let wide = cross.width() + 2.0 * look::SPACE[1];
        let button = Rect::from_min_max(
            pos2(right - wide, middle - size::GLYPH / 2.0),
            pos2(right, middle + size::GLYPH / 2.0),
        );
        let response = ui
            .interact(button, id.with("clear"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        // Named for whatever reads the window out, its cross hidden.
        Told::button(clear).on(ui, &response);
        // A passing cross is no stop of the keyboard.
        if !passing_cross {
            state.focus.stop(ui, &response, Ring::around(button, 3.0));
        }
        let ink = if response.hovered() {
            palette.ink
        } else {
            palette.ink_faint
        };
        Text::new(painter, "×", Face::Body, size::GLYPH, 0.0, ink).paint_in_line(
            painter,
            pos2(button.min.x + look::SPACE[1], button.min.y),
            size::GLYPH,
        );
        if activated(ui, &response, false) {
            text.clear();
            changed = true;
            // The field takes the keyboard back.
            ui.ctx()
                .memory_mut(|memory| memory.request_focus(id.with("field")));
        }
        end = button.min.x - look::SPACE[2];
    }
    // The input's text on the frame's baseline: egui puts it at the
    // top of its galley, so the field begins that far above the baseline.
    let line = line_height(size::BODY);
    // The input stands 6 px after the lens, and its text 2 px into it.
    let input_left = left + size::BODY + look::SPACE[2] + INPUT_PAD_X;
    let measure = Text::new(painter, "Ag", Face::Body, size::BODY, 0.0, palette.ink);
    let baseline = rect.min.y + 1.0 + 3.0 + INPUT_PAD + measure.baseline_in(line);
    let input = Rect::from_min_max(
        pos2(input_left, baseline - measure.galley_baseline()),
        pos2(end.max(input_left), rect.max.y - 1.0 - 3.0),
    );
    let empty = text.is_empty();
    let edit = TextEdit::singleline(text)
        .id(id.with("field"))
        .font(look::body(size::BODY))
        .text_color(palette.ink)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .desired_width(input.width());
    // The placeholder while nothing is typed, on the text's baseline in
    // the faint ink, which is counted on the panel the field stands on
    // (`look/contrast.rs`): drawn here, because egui sets its hint a pixel
    // higher than the text it stands for.
    if empty {
        Text::new(
            painter,
            placeholder,
            Face::Body,
            size::BODY,
            0.0,
            // `GrayText` in a contrast theme (measured on 2026-11-02).
            palette.secondary(palette.ink_faint),
        )
        // Cut where the input ends, as typed text is: in a field narrower
        // than its placeholder it ran past the field's edge, and past
        // `main`'s in the smallest window at 200 %. Named by it whole.
        .paint_on_baseline(
            &painter.with_clip_rect(input.intersect(painter.clip_rect())),
            input_left,
            baseline,
        );
    }
    let mut field = crate::shell::child(ui, input, ui.clip_rect());
    let response = field.add(edit);
    crate::shell::access::field(&field, &response);
    // A search field, its placeholder its own and not a text beside it;
    // named by the words of its placeholder, as both of the window's
    // search fields are - not by the text read before it.
    crate::shell::access::hidden(ui, rect);
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_role(egui::Role::SearchInput);
        node.set_label(placeholder);
        node.set_placeholder(placeholder);
    });
    // A stop of the keyboard in its place; its ring is the frame's, drawn
    // whatever brought the focus.
    state
        .focus
        .stop(ui, &response, Ring::around(rect, look::RADIUS));
    if response.has_focus() {
        painter.rect_stroke(
            snapped(ui, rect.expand(2.0)),
            radius(look::RADIUS + 2.0),
            Stroke::new(2.0, palette.accent),
            StrokeKind::Outside,
        );
    }
    if response.changed() {
        changed = true;
    }
    Searched { changed }
}
