// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A text field of the curve editor, as the custom sensors draw it - an
//! edge of `line_strong` with a corner of 4 on `bg_sunken`, the text at
//! `size::TEXT` in the full ink, 6 px in from either side; the edge in the
//! accent while it has the keyboard. At most so many characters as the
//! caller allows; the placeholder in the faint ink, `GrayText` in a
//! contrast theme (`look/contrast.rs` counts it on the sunken ground).
//!
//! What is typed is the caller's on every key; that the keyboard
//! left the field is said apart, for a run of typing that is one step
//! back.

use egui::{Id, Rect, Stroke, StrokeKind, TextEdit, Ui, pos2};

use crate::look::{self, Palette, size};
use crate::shell::focus::{Focus, Ring};
use crate::shell::text::{Face, Text, line_height};
use crate::shell::{radius, snapped};

/// The padding at either side (6 px).
const PAD: f32 = look::SPACE[2];

/// The corner.
const CORNER: f32 = 4.0;

/// What a frame of the field came to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each says one thing that came of the frame, as the input's events did"
)]
pub(crate) struct Typed {
    /// The text was changed by a key.
    pub(crate) changed: bool,
    /// The keyboard left the field, or Enter was pressed in it.
    pub(crate) done: bool,
    /// Enter was pressed in it.
    pub(crate) entered: bool,
    /// Escape was pressed in it.
    pub(crate) escaped: bool,
}

/// Draws the field in `rect` with `text` in it, at most `most` characters;
/// says what came of this frame.
#[expect(
    clippy::too_many_arguments,
    reason = "the field's place, its text, its limits and the frame's state"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    text: &mut String,
    most: usize,
    placeholder: Option<&str>,
    palette: &Palette,
    focus: &mut Focus,
) -> Typed {
    show_sized(
        ui,
        id,
        rect,
        text,
        most,
        placeholder,
        size::TEXT,
        palette,
        focus,
    )
}

/// The same with its text at `font`, as a field set in the body's type
/// (the setup's text fields).
#[expect(
    clippy::too_many_arguments,
    reason = "the field's place, its text, its limits, its type and the frame's state"
)]
pub(crate) fn show_sized(
    ui: &Ui,
    id: Id,
    rect: Rect,
    text: &mut String,
    most: usize,
    placeholder: Option<&str>,
    font: f32,
    palette: &Palette,
    focus: &mut Focus,
) -> Typed {
    let painter = ui.painter();
    let focused = ui.ctx().memory(|memory| memory.has_focus(id));
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, radius(CORNER), palette.bg_sunken);
    painter.rect_stroke(
        boxed,
        radius(CORNER),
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
    let measure = Text::new(painter, "Ag", Face::Body, font, 0.0, palette.ink);
    let line = line_height(font);
    let left = rect.min.x + 1.0 + PAD;
    let baseline = rect.center().y - line / 2.0 + measure.baseline_in(line);
    let inner = Rect::from_min_max(
        pos2(left, baseline - measure.galley_baseline()),
        pos2(rect.max.x - 1.0 - PAD, rect.max.y - 1.0),
    );
    if text.is_empty()
        && let Some(placeholder) = placeholder
    {
        Text::new(
            painter,
            placeholder,
            Face::Body,
            font,
            0.0,
            palette.secondary(palette.ink_faint),
        )
        .paint_on_baseline(painter, left, baseline);
    }
    let mut child = crate::shell::child(ui, inner, rect.intersect(ui.clip_rect()));
    let response = child.add(
        TextEdit::singleline(text)
            .id(id)
            .char_limit(most)
            .font(look::body(font))
            .text_color(palette.ink)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .desired_width(inner.width()),
    );
    focus.stop(ui, &response, Ring::around(rect, CORNER));
    crate::shell::access::field(&child, &response);
    // What is drawn in it is the field's own to say: its text, and the
    // placeholder as its placeholder; named by its label where the caller
    // says it (`crate::components::number_field::name`).
    crate::shell::access::hidden(ui, rect);
    if let Some(placeholder) = placeholder {
        ui.ctx()
            .accesskit_node_builder(id, |node| node.set_placeholder(placeholder));
    }
    let (enter, escape) = ui.input(|input| {
        (
            input.key_pressed(egui::Key::Enter),
            input.key_pressed(egui::Key::Escape),
        )
    });
    Typed {
        changed: response.changed(),
        done: response.lost_focus() || (response.has_focus() && enter),
        entered: (response.has_focus() || response.lost_focus()) && enter,
        escaped: (response.has_focus() || response.lost_focus()) && escape,
    }
}

/// Puts the keyboard into the field `id` with all of `text` selected, as a
/// script's `focus()` and `select()` do: typing replaces it.
pub(crate) fn take_selected(ctx: &egui::Context, id: Id, text: &str) {
    let mut edit = TextEdit::load_state(ctx, id).unwrap_or_default();
    edit.cursor
        .set_char_range(Some(egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(text.chars().count()),
        )));
    edit.store(ctx, id);
    ctx.memory_mut(|memory| memory.request_focus(id));
}
