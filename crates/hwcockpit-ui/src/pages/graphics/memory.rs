// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What memory a graphics unit holds, as a group of its card (ADR-0134,
//! ADR-0024).
//!
//! A row per amount - its name, the sentence about whose memory it is
//! behind the shared memory's, its figure held to the room the bar's scale
//! can need with the unit behind it, and its bar against an amount the
//! frame reports, or its hour in words where it has none (`memory_of`).
//! The row whole is the reading of the bar, under the pointer
//! (`Tips::show_value`).
//!
//! Measured on 2026-10-31: a row of 24.30 px,
//! 25.30 where the name carries its sentence and 35.88 where the hour in
//! words takes two lines; the figure's box five characters of the mono face
//! wide, a blank of one character before the unit.

use egui::{Color32, Id, Painter, Rect, Sense, Ui, pos2, vec2};

use super::engines::paint_bar;
use super::group::{self, Frame, SIDE};
use super::unit::{Held, Memory};
use crate::components::hint;
use crate::look::{Palette, SPACE, size};
use crate::pages::sensors::glyphs;
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::shell::{State, snapped};
use crate::words::Words;

/// A row's padding above and below, the gap between its columns.
const ROW_PAD: f32 = SPACE[0];
const COLUMN_GAP: f32 = SPACE[4];

/// The least the bar's column is wide.
const BAR_LEAST: f32 = 24.0;

/// The bar's height.
const BAR: f32 = 6.0;

/// The group's frame: a chip and a sentence only where there is a scale.
pub(super) fn frame<'a>(memory: &Memory, tone: Color32, words: &'a dyn Words) -> Frame<'a> {
    Frame {
        name: words.memory(),
        // Amounts of memory, read as the kind `data`: the kind's glyph, not
        // the machine's memory's, which is another device's.
        glyph: glyphs::of_kind("data"),
        tone: memory.scale.is_some().then_some(tone),
        unit: None,
        count: None,
        range: None,
        note: group::note_with_legend(memory.scale.clone(), words),
    }
}

/// The columns: the names', the amounts' and the bars'.
struct Columns {
    name: f32,
    value: f32,
    bar: f32,
}

/// The width of one character of the mono face at the body's size: the
/// room's unit (`ch`) and the blank before a unit.
fn character(painter: &Painter) -> f32 {
    Text::new(painter, "0", Face::Mono, size::BODY, 0.0, Color32::BLACK).width()
}

fn columns(painter: &Painter, memory: &Memory, inner: f32, palette: &Palette) -> Columns {
    let ch = character(painter);
    #[expect(clippy::cast_precision_loss, reason = "a few characters")]
    let held = memory.figures as f32 * ch;
    let figure_of = |row: &Held| {
        Text::new(
            painter,
            &row.figure,
            Face::Mono,
            size::BODY,
            0.0,
            palette.ink,
        )
        .width()
        .max(held)
    };
    let value = memory
        .rows
        .iter()
        .map(|row| {
            figure_of(row)
                + if row.si.is_empty() {
                    0.0
                } else {
                    ch + unit_text(painter, row, palette).width()
                }
        })
        .fold(0.0, f32::max);
    let widest = memory
        .rows
        .iter()
        .map(|row| Text::new(painter, &row.name, Face::Body, size::BODY, 0.0, palette.ink).width())
        .fold(0.0, f32::max);
    let name = widest
        .min(inner - 2.0 * COLUMN_GAP - value - BAR_LEAST)
        .max(0.0);
    Columns {
        name,
        value,
        bar: (inner - 2.0 * COLUMN_GAP - value - name).max(BAR_LEAST),
    }
}

fn unit_text(painter: &Painter, row: &Held, palette: &Palette) -> Text {
    Text::new(
        painter,
        &row.si,
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    )
}

/// The hour in words in the bar's place, broken to its column.
fn range_lines(painter: &Painter, row: &Held, width: f32, palette: &Palette) -> Vec<Text> {
    row.range.as_deref().map_or_else(Vec::new, |range| {
        wrapped(
            painter,
            range,
            Face::Body,
            size::SMALL,
            palette.ink_faint,
            width,
            0.0,
        )
    })
}

/// A row's content height: the tallest of its name, its amount and its bar
/// or its hour in words, centred on one another.
fn content(painter: &Painter, row: &Held, columns: &Columns, palette: &Palette) -> f32 {
    let line = line_height(size::BODY);
    let name = line + if row.why.is_some() { 1.0 } else { 0.0 };
    let has_bar = row.fill.is_some() || row.span.is_some();
    #[expect(clippy::cast_precision_loss, reason = "a line or two")]
    let words = if has_bar {
        BAR
    } else {
        range_lines(painter, row, columns.bar, palette).len() as f32 * line_height(size::SMALL)
    };
    name.max(line).max(words)
}

/// How tall the picture comes out at a group's width.
pub(super) fn height(painter: &Painter, width: f32, memory: &Memory, palette: &Palette) -> f32 {
    let columns = columns(painter, memory, group::inner(width), palette);
    memory
        .rows
        .iter()
        .map(|row| content(painter, row, &columns, palette) + 2.0 * ROW_PAD)
        .sum()
}

/// Draws the picture from `top` in a group `rect` wide.
#[expect(
    clippy::too_many_arguments,
    reason = "the picture's place, its rows and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    top: f32,
    memory: &Memory,
    tone: Color32,
    palette: &Palette,
    state: &mut State,
) {
    let painter = ui.painter();
    let columns = columns(painter, memory, group::inner(rect.width()), palette);
    let left = rect.min.x + SIDE;
    let line = line_height(size::BODY);
    let ch = character(painter);
    let mut y = top;
    for (index, row) in memory.rows.iter().enumerate() {
        let inner = content(painter, row, &columns, palette);
        let tall = inner + 2.0 * ROW_PAD;
        let row_rect = Rect::from_min_size(pos2(rect.min.x, y), vec2(rect.width(), tall));
        if index % 2 == 1 {
            painter.rect_filled(snapped(ui, row_rect), 0.0, palette.bg_row);
        }
        // The row whole is the reading of its bar, under the pointer.
        let response = ui.interact(row_rect, id.with(("row", row.key)), Sense::hover());
        let middle = y + tall / 2.0;
        // The name, with its sentence where it has one.
        let name_tall = line + if row.why.is_some() { 1.0 } else { 0.0 };
        let name_top = middle - name_tall / 2.0;
        let name = Text::new(painter, &row.name, Face::Body, size::BODY, 0.0, palette.ink);
        hint::show(
            ui,
            id.with(("name", row.key)),
            &name,
            left,
            name_top + baseline_in(Face::Body, size::BODY, line),
            line,
            row.why.as_deref(),
            palette,
            state,
        );
        // The amount and its unit, right-aligned in their column.
        let ink = if row.silent {
            palette.ink_faint
        } else {
            palette.ink
        };
        let value_top = middle - line / 2.0;
        let baseline = value_top + baseline_in(Face::Mono, size::BODY, line);
        let value_x = left + columns.name + COLUMN_GAP;
        let unit = (!row.si.is_empty()).then(|| unit_text(painter, row, palette));
        let after = unit.as_ref().map_or(0.0, |unit| ch + unit.width());
        let figure = Text::new(painter, &row.figure, Face::Mono, size::BODY, 0.0, ink);
        let figure_end = value_x + columns.value - after;
        figure.paint_on_baseline(painter, figure_end - figure.width(), baseline);
        if let Some(unit) = &unit {
            unit.paint_on_baseline(painter, figure_end + ch, baseline);
        }
        let bar_x = value_x + columns.value + COLUMN_GAP;
        if row.fill.is_some() || row.span.is_some() {
            let bar = Rect::from_min_size(pos2(bar_x, middle - BAR / 2.0), vec2(columns.bar, BAR));
            paint_bar(
                ui,
                bar,
                row.fill,
                row.span.map(|span| (span.from, span.width)),
                tone,
                palette,
            );
        } else {
            let lines = range_lines(painter, row, columns.bar, palette);
            let small = line_height(size::SMALL);
            #[expect(clippy::cast_precision_loss, reason = "a line or two")]
            let mut at = middle - lines.len() as f32 * small / 2.0;
            for text in &lines {
                text.paint_in_line(painter, pos2(bar_x, at), small);
                at += small;
            }
        }
        state.tips.show_value(ui, &response, &row.about, palette);
        y += tall;
    }
}
