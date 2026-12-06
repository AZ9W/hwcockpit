// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One choice of several, as a row of buttons of which exactly one is
//! chosen, in its loose row.
//!
//! A second press on the chosen button changes nothing instead of unchoosing
//! it (ADR-0051). Tab stops at one of them - the chosen one, or the one the
//! arrows last went to - and left and right move between them, round from
//! either end, Home and End to the ends, without choosing; Enter, Space or a
//! press chooses. The look: framed in `line` on `bg_row`, under the
//! pointer on `bg_row_hot` in the full ink, chosen framed in the accent and
//! tinted with it.

use egui::{
    Color32, CornerRadius, CursorIcon, Id, Key, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::look::{self, Palette, size};
use crate::shell::access::Told;
use crate::shell::focus::{Focus, Ring, activated, chosen as mark_chosen};
use crate::shell::text::{Face, Text, line_height};
use crate::shell::{radius, snapped};

/// How tall a button of the row is: its line, 3 px above and below, a
/// border.
pub(crate) fn height() -> f32 {
    line_height(size::TEXT) + 2.0 * (3.0 + 1.0)
}

/// Where each button of the row stands from `at` within `width`: the row
/// wraps, 4 px between the buttons and between the lines. Says the boxes, and the box of the
/// whole row.
pub(crate) fn placed(
    painter: &egui::Painter,
    at: egui::Pos2,
    width: f32,
    labels: &[String],
) -> (Vec<Rect>, Rect) {
    let tall = height();
    let gap = look::SPACE[1];
    let (mut x, mut y, mut right) = (at.x, at.y, at.x);
    let mut boxes = Vec::new();
    for label in labels {
        let word = Text::new(
            painter,
            label,
            Face::Body,
            size::TEXT,
            0.0,
            Color32::PLACEHOLDER,
        );
        let wide = word.width() + 2.0 * (look::SPACE[4] + 1.0);
        if x > at.x && x + wide > at.x + width + 0.01 {
            x = at.x;
            y += tall + gap;
        }
        boxes.push(Rect::from_min_size(pos2(x, y), vec2(wide, tall)));
        right = right.max(x + wide);
        x += wide + gap;
    }
    let bottom = if labels.is_empty() { at.y } else { y + tall };
    (boxes, Rect::from_min_max(at, pos2(right, bottom)))
}

/// Draws the row from `at`, its buttons `labels` in order with the one at
/// `chosen` chosen, under the id `id`. Says which was chosen by this frame's
/// press or key, if one was, and where the row ends.
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    at: egui::Pos2,
    labels: &[String],
    chosen: usize,
    palette: &Palette,
    focus: &mut Focus,
) -> (Option<usize>, f32) {
    let (picked, row) = show_within(ui, id, at, f32::INFINITY, labels, chosen, palette, focus);
    (picked, row.max.x)
}

/// The same within `width`, the row wrapping where it is longer; says the box of the whole row.
#[expect(
    clippy::too_many_arguments,
    reason = "the row's place, its room, its answers and the frame's keyboard"
)]
pub(crate) fn show_within(
    ui: &Ui,
    id: Id,
    at: egui::Pos2,
    width: f32,
    labels: &[String],
    chosen: usize,
    palette: &Palette,
    focus: &mut Focus,
) -> (Option<usize>, Rect) {
    let (picked, row, _) = row_of(
        ui,
        id,
        at,
        width,
        labels,
        &Row::chosen(chosen),
        palette,
        focus,
    );
    (picked, row)
}

/// The same, saying each button's response as well: for a caller that has
/// to know whether the keyboard is in the row (the strip with the log,
/// `strip.rs`, `controls`).
#[expect(
    clippy::too_many_arguments,
    reason = "the row's place, its room, its answers and the frame's keyboard"
)]
pub(crate) fn show_row(
    ui: &Ui,
    id: Id,
    at: egui::Pos2,
    width: f32,
    labels: &[String],
    chosen: usize,
    palette: &Palette,
    focus: &mut Focus,
) -> (Option<usize>, Rect, Vec<egui::Response>) {
    row_of(
        ui,
        id,
        at,
        width,
        labels,
        &Row::chosen(chosen),
        palette,
        focus,
    )
}

/// The same with a hint behind each button, a tip round it, as the kinds
/// of a curve and of a custom sensor have them; an empty hint says nothing.
#[expect(
    clippy::too_many_arguments,
    reason = "the row's place, its room, its answers and the frame's state"
)]
pub(crate) fn show_hinted(
    ui: &Ui,
    id: Id,
    at: egui::Pos2,
    width: f32,
    labels: &[String],
    hints: &[&str],
    chosen: usize,
    palette: &Palette,
    state: &mut crate::shell::State,
) -> (Option<usize>, Rect) {
    let (picked, row, responses) = row_of(
        ui,
        id,
        at,
        width,
        labels,
        &Row::chosen(chosen),
        palette,
        &mut state.focus,
    );
    let keyboard = state.focus.visible(true);
    for (response, hint) in responses.iter().zip(hints) {
        state.tips.show(
            ui,
            response,
            Some(*hint).filter(|hint| !hint.is_empty()),
            super::tip::Side::Top,
            palette,
            keyboard,
        );
    }
    (picked, row)
}

/// What the loose row's buttons stand for besides their words: which one is
/// chosen, if one is; which one is on its way, if one is; and whether every
/// one of them is switched off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Row {
    /// The chosen one; none where the value is not known yet.
    pub(crate) chosen: Option<usize>,
    /// The one on its way (`busy`): tinted with the accent while the others
    /// wait with it at 45 %, and no press gets through.
    pub(crate) busy: Option<usize>,
    /// Every one switched off (`disabled`): at 45 %, no press and no focus,
    /// the chosen one still drawn as chosen.
    pub(crate) disabled: bool,
}

impl Row {
    /// A row with this one chosen, nothing on its way, everything usable.
    pub(crate) fn chosen(chosen: usize) -> Self {
        Self {
            chosen: Some(chosen),
            busy: None,
            disabled: false,
        }
    }
}

/// The loose row with a value that may be
/// unknown, a choice on its way, or every option switched off
/// (the emergency rule's ways, the window's unit). Says
/// which was chosen by this frame's press or key, if one was, and the box of
/// the whole row.
#[expect(
    clippy::too_many_arguments,
    reason = "the row's place, its room, its answers and the frame's keyboard"
)]
pub(crate) fn show_held(
    ui: &Ui,
    id: Id,
    at: egui::Pos2,
    width: f32,
    labels: &[String],
    row: &Row,
    palette: &Palette,
    focus: &mut Focus,
) -> (Option<usize>, Rect) {
    let (picked, rect, _) = row_of(ui, id, at, width, labels, row, palette, focus);
    (picked, rect)
}

/// The node of a row's radio group.
fn group_id(id: Id) -> Id {
    id.with("radio group")
}

/// Names the radio group of the row drawn under `id` this frame by what it
/// chooses, where no question
/// stands before it to name it.
pub(crate) fn name(ui: &Ui, id: Id, name: &str) {
    ui.ctx()
        .accesskit_node_builder(group_id(id), |node| node.set_label(name));
}

/// Points the radio group of the row drawn under `id` this frame at the
/// sentences that describe the choice.
pub(crate) fn describe(ui: &Ui, id: Id, said: &[String]) {
    crate::shell::access::pointed(ui, group_id(id), false, said);
}

/// The row, and each button's response.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the row's place, its room, its answers and the frame's keyboard; its buttons laid out and drawn in one"
)]
fn row_of(
    ui: &Ui,
    id: Id,
    at: egui::Pos2,
    width: f32,
    labels: &[String],
    held: &Row,
    palette: &Palette,
    focus: &mut Focus,
) -> (Option<usize>, Rect, Vec<egui::Response>) {
    let chosen = held.chosen.unwrap_or(usize::MAX);
    let refused = held.disabled || held.busy.is_some();
    let painter = ui.painter();
    let line = line_height(size::TEXT);
    // Which button Tab stops at: kept from frame to frame, the chosen one
    // where none was walked to.
    let stop_id = id.with("stop");
    let first_stop = chosen.min(labels.len().saturating_sub(1));
    let mut stop: usize = ui.data(|data| data.get_temp(stop_id)).unwrap_or(first_stop);
    if stop >= labels.len() {
        stop = first_stop;
    }
    let (spots, row) = placed(painter, at, width, labels);
    // A radio group, labelled by the text before it - its question -
    // where nothing names it (`access::label_fields`).
    Told::new(egui::Role::RadioGroup)
        .container()
        .keeps_texts()
        .at(ui, group_id(id), row);
    let mut buttons = Vec::new();
    for (index, (label, rect)) in labels.iter().zip(spots).enumerate() {
        let word = Text::new(painter, label, Face::Body, size::TEXT, 0.0, palette.ink_dim);
        let response = if held.disabled {
            ui.interact(rect, id.with(index), Sense::hover())
                .on_hover_cursor(CursorIcon::NotAllowed)
        } else if held.busy.is_some() {
            ui.interact(rect, id.with(index), Sense::click())
                .on_hover_cursor(CursorIcon::Progress)
        } else {
            ui.interact(rect, id.with(index), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
        };
        buttons.push((index, rect, response, word));
    }
    let mut focused = None;
    // A switched-off button takes no focus.
    let focusable = if held.disabled { &[][..] } else { &buttons[..] };
    for (index, rect, response, _) in focusable {
        let ring = Ring::around(*rect, look::RADIUS);
        let has = if *index == stop {
            focus.stop(ui, response, ring)
        } else {
            false
        };
        if has {
            focused = Some(*index);
        }
    }
    for (index, rect, response, _) in focusable {
        if *index != stop && focus.member(ui, response, Ring::around(*rect, look::RADIUS)) {
            focused = Some(*index);
        }
    }
    if let Some(from) = focused
        && let Some(to) = arrowed(ui, from, labels.len())
    {
        stop = to;
        focus.give(ui, id.with(to));
    }
    let mut picked = None;
    let mut responses = Vec::new();
    for (index, rect, response, word) in buttons {
        if !refused && activated(ui, &response, false) {
            stop = index;
            picked = Some(index);
        }
        let on = index == chosen;
        let waiting = held.busy == Some(index);
        let hot = !refused && response.hovered();
        // A radio named by its word, checked where it is the one chosen;
        // refused while a choice is on its way.
        Told::new(egui::Role::RadioButton)
            .named(word.text())
            .checked(on)
            .disabled(refused)
            .on(ui, &response);
        // At 45 % while switched off, and while another one is on its way.
        let fade = |colour: Color32| {
            if held.disabled || (held.busy.is_some() && !waiting) {
                colour.gamma_multiply(0.45)
            } else {
                colour
            }
        };
        let (field, edge) = if on {
            (
                palette.tint(
                    look::mix_srgb(palette.accent, 0.18, palette.bg_row),
                    palette.bg_row,
                ),
                palette.accent,
            )
        } else if hot {
            (palette.bg_row_hot, palette.line)
        } else {
            (palette.bg_row, palette.line)
        };
        // On its way: the accent's tint over the card in place of the field,
        // the frame its own.
        let field = if waiting {
            palette.accent.gamma_multiply(0.16)
        } else {
            field
        };
        let boxed = snapped(ui, rect);
        painter.rect_filled(boxed, radius(look::RADIUS), fade(field));
        painter.rect_stroke(
            boxed,
            radius(look::RADIUS),
            Stroke::new(1.0, fade(edge)),
            StrokeKind::Inside,
        );
        if on {
            mark_chosen(painter, boxed, look::RADIUS, palette);
        }
        let ink = if on || hot || waiting {
            palette.ink
        } else {
            palette.ink_dim
        };
        let word = Text::new(painter, word.text(), Face::Body, size::TEXT, 0.0, fade(ink));
        word.paint_in_line(
            painter,
            pos2(rect.min.x + 1.0 + look::SPACE[4], rect.min.y + 1.0 + 3.0),
            line,
        );
        responses.push(response);
    }
    ui.data_mut(|data| data.insert_temp(stop_id, stop));
    (picked, row, responses)
}

/// How tall the enclosed bar stands: a button's line and 4 px above and
/// below it, inside the track's 2 px and its edge.
pub(crate) fn track_height() -> f32 {
    line_height(size::TEXT) + 2.0 * look::SPACE[1] + 2.0 * (look::SPACE[0] + 1.0)
}

/// How wide the enclosed bar stands with these labels.
pub(crate) fn track_width(painter: &egui::Painter, labels: &[String]) -> f32 {
    let buttons: f32 = labels
        .iter()
        .map(|label| track_option_width(painter, label))
        .sum();
    #[expect(clippy::cast_precision_loss, reason = "a handful of buttons")]
    let gaps = labels.len().saturating_sub(1) as f32 * look::SPACE[0];
    buttons + gaps + 2.0 * (look::SPACE[0] + 1.0)
}

/// One button of the bar: its word and `11px` either side.
fn track_option_width(painter: &egui::Painter, label: &str) -> f32 {
    Text::new(
        painter,
        label,
        Face::Body,
        size::TEXT,
        0.0,
        Color32::PLACEHOLDER,
    )
    .width()
        + 2.0 * 11.0
}

/// The second shape, enclosed: the frame round the whole group - 2 px
/// inside an edge of `line` with the window's corner on `bg_panel` - and
/// the buttons in it without one, 2 px apart, 4 px above and below and
/// 11 px beside their words. Only the ink lifts under the pointer; the
/// chosen one is raised on `bg_row_hot` and ringed inside in a mix of
/// `line` and `ink_faint`. `chosen` may be none, which is how a group
/// says "none of these" while its value is unknown.
///
/// While `busy` names a button, a choice is on its way: that one is tinted
/// with the accent and ringed in it, the others stand
/// at 45 %, and no press gets through. Says which was chosen
/// by this frame's press or key, if one was, and the bar's box.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the bar's place, its answers, its wait and the frame's keyboard; its frame and its buttons in one"
)]
pub(crate) fn show_track(
    ui: &Ui,
    id: Id,
    at: egui::Pos2,
    labels: &[String],
    chosen: Option<usize>,
    busy: Option<usize>,
    palette: &Palette,
    focus: &mut Focus,
) -> (Option<usize>, Rect) {
    let painter = ui.painter();
    let inset = look::SPACE[0] + 1.0;
    let rect = Rect::from_min_size(at, vec2(track_width(painter, labels), track_height()));
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, radius(look::RADIUS), palette.bg_panel);
    painter.rect_stroke(
        boxed,
        radius(look::RADIUS),
        Stroke::new(1.0, palette.line),
        StrokeKind::Inside,
    );
    let stop_id = id.with("stop");
    let mut stop: usize = ui
        .data(|data| data.get_temp(stop_id))
        .or(chosen)
        .unwrap_or(0);
    if stop >= labels.len() {
        stop = chosen.unwrap_or(0);
    }
    let tall = line_height(size::TEXT) + 2.0 * look::SPACE[1];
    let mut x = rect.min.x + inset;
    let mut buttons = Vec::new();
    Told::new(egui::Role::RadioGroup)
        .container()
        .keeps_texts()
        .at(ui, group_id(id), rect);
    for (index, label) in labels.iter().enumerate() {
        let wide = track_option_width(painter, label);
        let option = Rect::from_min_size(pos2(x, rect.min.y + inset), vec2(wide, tall));
        let response = ui.interact(option, id.with(index), Sense::click());
        let response = if busy.is_some() {
            response.on_hover_cursor(CursorIcon::Progress)
        } else {
            response.on_hover_cursor(CursorIcon::PointingHand)
        };
        buttons.push((index, option, response));
        x += wide + look::SPACE[0];
    }
    let mut focused = None;
    for (index, option, response) in &buttons {
        if *index == stop && focus.stop(ui, response, Ring::around(*option, 4.0)) {
            focused = Some(*index);
        }
    }
    for (index, option, response) in &buttons {
        if *index != stop && focus.member(ui, response, Ring::around(*option, 4.0)) {
            focused = Some(*index);
        }
    }
    if let Some(from) = focused
        && let Some(to) = arrowed(ui, from, labels.len())
    {
        stop = to;
        focus.give(ui, id.with(to));
    }
    let line = line_height(size::TEXT);
    let mut picked = None;
    for ((index, option, response), label) in buttons.into_iter().zip(labels) {
        let waiting = busy == Some(index);
        if busy.is_none() && activated(ui, &response, false) {
            stop = index;
            if chosen != Some(index) {
                picked = Some(index);
            }
        }
        let on = chosen == Some(index);
        Told::new(egui::Role::RadioButton)
            .named(label)
            .checked(on)
            .disabled(busy.is_some())
            .on(ui, &response);
        let field = snapped(ui, option);
        // The others wait with it, at 45 %.
        let fade = |colour: Color32| {
            if busy.is_some() && !waiting {
                colour.gamma_multiply(0.45)
            } else {
                colour
            }
        };
        if waiting {
            painter.rect_filled(
                field,
                CornerRadius::same(4),
                palette.accent.gamma_multiply(0.16),
            );
            painter.rect_stroke(
                field,
                CornerRadius::same(4),
                Stroke::new(1.0, palette.accent.gamma_multiply(0.45)),
                StrokeKind::Inside,
            );
        } else if on {
            painter.rect_filled(field, CornerRadius::same(4), fade(palette.bg_row_hot));
            painter.rect_stroke(
                field,
                CornerRadius::same(4),
                Stroke::new(
                    1.0,
                    fade(look::mix_oklab(palette.line, 0.5, palette.ink_faint)),
                ),
                StrokeKind::Inside,
            );
            mark_chosen(painter, field, 4.0, palette);
        }
        let ink = fade(if on || waiting || (busy.is_none() && response.hovered()) {
            palette.ink
        } else {
            palette.ink_dim
        });
        Text::new(painter, label, Face::Body, size::TEXT, 0.0, ink).paint_in_line(
            painter,
            pos2(option.min.x + 11.0, option.min.y + look::SPACE[1]),
            line,
        );
    }
    ui.data_mut(|data| data.insert_temp(stop_id, stop));
    (picked, rect)
}

/// Where the arrows lead from `at`: left and right round from either end,
/// Home and End to the first and the last.
fn arrowed(ui: &Ui, at: usize, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let last = count - 1;
    ui.input(|input| {
        if input.key_pressed(Key::ArrowRight) {
            Some(if at == last { 0 } else { at + 1 })
        } else if input.key_pressed(Key::ArrowLeft) {
            Some(if at == 0 { last } else { at - 1 })
        } else if input.key_pressed(Key::Home) {
            Some(0)
        } else if input.key_pressed(Key::End) {
            Some(last)
        } else {
            None
        }
    })
}
