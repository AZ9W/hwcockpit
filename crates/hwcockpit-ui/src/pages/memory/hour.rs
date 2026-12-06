// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The hour at the foot of the memory's card: amounts, not shares - what
//! is in use, the standby list and what Windows has promised count in the
//! same unit, and on one axis they can be compared - with the memory's size
//! drawn across the chart as the level they are read against; under it the
//! legend, each line's swatch, name and reading now, and the sentence that
//! says what the chart is for. At the far end of the heading's line the
//! label that chooses how far back the chart reaches (ADR-0293), kept under
//! `memory/hour`; the hour where nobody chose, and before the hour's
//! readings the minutes, in the same unit.
//!
//! Measured on 2026-10-31: the heading padded
//! 9, 12 and 2 under the hairline; the chart under it, its caption of a
//! condensed hour padded 8 under its words; the legend padded 6 and 12,
//! its entries 18 apart; the sentence padded 4, 12 and 10.

use egui::{Id, Rect, Ui, pos2, vec2};

use super::reckoning::{
    GIB, MEMORY_SPAN_GIB, chart_samples_of, chart_unit, lines_of, marks_of, size,
};
use super::sheet::sub;
use super::{Seen, rows};
use crate::charts::chart::Chart;
use crate::charts::spans::{clip, kept_of, key, scaled};
use crate::charts::swatch;
use crate::components::span_label;
use crate::look::{Palette, SPACE, size};
use crate::model::Model;
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// The heading at the foot: padded 9 px above, 12 px beside, 2 px below.
const SUB_TOP: f32 = 9.0;
const SIDE: f32 = SPACE[5];

/// The legend: 6 px above it, its entries 4 px apart in rows
/// and 18 beside, each of its parts 7 apart.
const LEGEND_TOP: f32 = SPACE[2];
const LEGEND_ROW_GAP: f32 = SPACE[1];
const LEGEND_GAP: f32 = 18.0;
const PART_GAP: f32 = 7.0;

/// The memory's size as a swatch: 12 by 3, dashed 4 on
/// and 3 off.
const WHOLE_WIDE: f32 = 12.0;
const WHOLE_HIGH: f32 = 3.0;

/// Draws the hour from `top` across `width`; says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the hour's place, what it draws and the frame's state; the heading, the chart, the legend and the sentence in their order"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    model: &Model,
    left: f32,
    width: f32,
    top: f32,
    seen: &Seen,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    painter.rect_filled(
        crate::shell::snapped(ui, Rect::from_min_size(pos2(left, top), vec2(width, 1.0))),
        0.0,
        palette.line_soft,
    );
    let mut y = top + 1.0 + SUB_TOP;
    // The heading's line as high as the span's label at its far end, the
    // unit before the label.
    let over = span_label::height().max(line_height(size::SMALL));
    let kept = kept_of(model);
    let shown = state.spans.shown(key::MEMORY, kept);
    let label = span_label::show_for(
        ui,
        id.with("span"),
        key::MEMORY,
        words.main_memory(),
        left + width - SIDE,
        y + over / 2.0,
        kept,
        palette,
        state,
        words,
    );
    sub(
        painter,
        left + SIDE,
        left + width - SIDE - label - SPACE[3],
        y + (over - line_height(size::SMALL)) / 2.0,
        &words.span_entry(shown),
        &chart_unit(words),
        palette,
    );
    y += over + SPACE[0];
    if model.record.recorded() == 0 {
        // The sentence of an empty record: padded 12 px, in the faint ink
        // at the body's size.
        let line = line_height(size::BODY);
        y += SPACE[5];
        for text in wrapped(
            painter,
            words.no_history(),
            Face::Body,
            size::BODY,
            palette.ink_faint,
            width - 2.0 * SPACE[5],
            0.0,
        ) {
            text.paint_in_line(painter, pos2(left + SPACE[5], y), line);
            y += line;
        }
        return y + SPACE[5] - top;
    }
    let lines = lines_of(seen.reported, words);
    let columns: Vec<_> = lines
        .iter()
        .map(|line| model.record.readings(&line.id))
        .collect();
    let samples = clip(chart_samples_of(&columns), shown);
    let ids: Vec<&str> = lines.iter().map(|line| line.id.as_str()).collect();
    let coarse = scaled(
        model.record.coarse(&ids, f64::from(shown) * 60.0),
        1.0 / GIB,
    );
    let marks = marks_of(seen.total, words);
    let shown = Chart {
        id: id.with("chart"),
        lines: &lines,
        span: MEMORY_SPAN_GIB,
        samples: &samples,
        coarse: Some(&coarse),
        kind: "",
        marks: &marks,
        moments: None,
        axis_reaches_marks: true,
        range: None,
        base: None,
        unit_size: 1.0,
        // The caption's words 8 px over the legend, and the mark beside
        // them standing out over its line (the caption's line 23.94 px,
        // measured).
        foot: (SIDE, 0.0, SPACE[3]),
    }
    .show(
        ui,
        pos2(left, y),
        width,
        ui.clip_rect(),
        palette,
        &mut state.focus,
        words,
    );
    y += shown.height;

    // The legend: each line drawn as the line it is, its name and its
    // reading now; then the memory's size, a level drawn dashed.
    let line = line_height(size::TEXT);
    let mut entries: Vec<(Option<usize>, &str, String)> = lines
        .iter()
        .map(|drawn| {
            let value = match drawn.slot {
                1 => seen.used,
                3 => seen.standby,
                _ => seen.commit_used,
            };
            (Some(drawn.slot), drawn.name.as_str(), size(value, words))
        })
        .collect();
    entries.push((None, words.memory_total(), size(seen.total, words)));
    y += LEGEND_TOP;
    let right = left + width - SIDE;
    let mut x = left + SIDE;
    for (slot, name, value) in &entries {
        let lead = Text::new(painter, name, Face::Body, size::TEXT, 0.0, palette.ink_dim);
        let figure = Text::new(painter, value, Face::Mono, size::TEXT, 0.0, palette.ink);
        let swatch_wide = if slot.is_some() {
            swatch::WIDE
        } else {
            WHOLE_WIDE
        };
        let wide = swatch_wide + PART_GAP + lead.width() + PART_GAP + figure.width();
        if x > left + SIDE && x + wide > right + 0.01 {
            x = left + SIDE;
            y += line + 1.0 + LEGEND_ROW_GAP;
        }
        // The row is the mono figure's, a pixel lower than the words'.
        let tall = line + 1.0;
        if let Some(slot) = slot {
            swatch::paint(
                painter,
                pos2(x, y + (tall - swatch::HIGH) / 2.0),
                *slot,
                false,
                palette,
            );
        } else {
            let top = y + (tall - WHOLE_HIGH) / 2.0;
            for (from, to) in swatch::dashes(WHOLE_WIDE, &[4.0, 3.0]) {
                painter.rect_filled(
                    Rect::from_min_max(pos2(x + from, top), pos2(x + to, top + WHOLE_HIGH)),
                    0.0,
                    // The size's swatch in `GrayText` in a contrast theme.
                    palette.secondary(palette.ink_faint),
                );
            }
        }
        let baseline = y + lead.baseline_in(line);
        let mut at = x + swatch_wide + PART_GAP;
        lead.paint_on_baseline(painter, at, baseline);
        at += lead.width() + PART_GAP;
        figure.paint_on_baseline(painter, at, baseline);
        x += wide + LEGEND_GAP;
    }
    y += line + 1.0;

    // What the chart draws, for everybody.
    y += SPACE[1];
    let said = rows::notes(
        painter,
        words.memory_history_why(),
        width - 2.0 * SIDE,
        palette,
    );
    y += rows::paint_notes(painter, &said, left + SIDE, y);
    y + SPACE[4] - top
}
