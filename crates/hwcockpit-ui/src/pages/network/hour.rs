// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The hour of a connected interface, across the card behind its two
//! columns: both directions in one chart, because the question is which of them the
//! line is busy with, and under it the legend - each line's swatch, name
//! and reading now.
//!
//! **The value axis counts in one unit, and the heading says which** (decided
//! 2026-10-10): the binary unit the hour's reach reads in - its largest rate
//! either way, or the floor under the axis where that is more (`axis_unit_of`)
//! -, named once at the heading's far end. The readings beside the chart keep
//! the unit each reads best in.
//!
//! Measured on 2026-10-31: the heading 11 under
//! the hairline, the chart 8 under it, the caption of a condensed hour 8
//! under the chart and 23.94 with its room, the legend 8 under that and
//! padded 6, its lines 2 apart, 12 to the hour's foot.

use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::NetworkInfo;

use super::parts::{self, Sub, note_line, notes, paint_lines};
use super::reckoning::{Seen, lines_of};
use crate::charts::axis_unit::axis_unit_of;
use crate::charts::chart::Chart;
use crate::charts::history::min_span;
use crate::charts::spans::{cut, kept_of, key};
use crate::charts::swatch;
use crate::components::span_label;
use crate::look::{Palette, SPACE, size};
use crate::model::Model;
use crate::pages::overview::drives::mono_ch;
use crate::shell::State;
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;

/// The hour's padding (10 px above, 12 px below), its parts'
/// gap (8 px) and the inset of its heading, note and legend
/// (14 px).
const PAD_TOP: f32 = SPACE[4];
const PAD_BOTTOM: f32 = SPACE[5];
const GAP: f32 = SPACE[3];
const INSET: f32 = SPACE[6];

/// The legend: 6 px above it, its lines 2 px apart, each of
/// its parts 7 apart, the names at least 5.5 em of the body's type.
const LEGEND_TOP: f32 = SPACE[2];
const LEGEND_GAP: f32 = SPACE[0];
const PART_GAP: f32 = 7.0;
const LEAD_LEAST: f32 = 5.5 * size::BODY;

/// The caption of a condensed hour: as far in as the chart's foot sets it
/// (12 px), the parts' gap above it and 8 px of room under it.
const FOOT: (f32, f32, f32) = (SPACE[5], GAP, SPACE[3]);

/// Draws the hour from `top` across the card inside its frame, the
/// hairline over it included; says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the hour's place, what it draws and the frame's state; the heading, the chart and the legend in their order"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    model: &Model,
    left: f32,
    width: f32,
    top: f32,
    link: &NetworkInfo,
    seen: &Seen,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    painter.rect_filled(
        snapped(ui, Rect::from_min_size(pos2(left, top), vec2(width, 1.0))),
        0.0,
        palette.line_soft,
    );
    let floor = min_span("throughput");
    let axis = axis_unit_of(words.locale(), "throughput", seen.peak.max(floor));
    let mut y = top + 1.0 + PAD_TOP;
    // The heading's line as high as the span's label at its far end
    // (ADR-0293), the axis' unit before the label.
    let over = span_label::height().max(line_height(size::SMALL));
    let kept = kept_of(model);
    let span = state.spans.shown(key::NETWORK, kept);
    let label = span_label::show_for(
        ui,
        id.with("span"),
        key::NETWORK,
        words.network(),
        left + width - INSET,
        y + over / 2.0,
        kept,
        palette,
        state,
        words,
    );
    let heading = parts::sub(
        ui,
        id.with("sub"),
        left + INSET,
        left + width - INSET - label - SPACE[3],
        y + (over - line_height(size::SMALL)).max(0.0) / 2.0,
        &Sub {
            words: &words.span_entry(span),
            when: seen.recorded.then_some(axis.named.as_str()),
            ..Sub::default()
        },
        palette,
        state,
    );
    y += (heading + (over - line_height(size::SMALL)).max(0.0) / 2.0).max(over) + GAP;
    if !seen.recorded {
        let said = notes(&painter, words.no_history(), width - 2.0 * INSET, palette);
        y += paint_lines(&painter, &said, left + INSET, y, note_line());
        return y + PAD_BOTTOM - top;
    }
    let lines = lines_of(&link.prefix, words);
    let ids: Vec<&str> = lines.iter().map(|line| line.id.as_str()).collect();
    let (samples, coarse) = cut(&model.record, &ids, span);
    let shown = Chart {
        id: id.with("chart"),
        lines: &lines,
        span: floor,
        samples: &samples,
        coarse: Some(&coarse),
        kind: "throughput",
        marks: &[],
        moments: None,
        axis_reaches_marks: true,
        range: None,
        base: None,
        unit_size: axis.per,
        foot: FOOT,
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
    y += shown.height + GAP + LEGEND_TOP;
    // The legend: each line's swatch, its name and where it stands now.
    let body = line_height(size::BODY);
    for (index, (drawn, value)) in lines.iter().zip([seen.into, seen.out]).enumerate() {
        if index > 0 {
            y += LEGEND_GAP;
        }
        let x = left + INSET;
        swatch::paint(
            &painter,
            pos2(x, y + (body - swatch::HIGH) / 2.0),
            drawn.slot,
            false,
            palette,
        );
        let lead = Text::new(
            &painter,
            &drawn.name,
            Face::Body,
            size::BODY,
            0.0,
            palette.ink_dim,
        );
        let baseline = y + lead.baseline_in(body);
        let lead_x = x + swatch::WIDE + PART_GAP;
        lead.paint_on_baseline(&painter, lead_x, baseline);
        let figure = Text::new(
            &painter,
            &words.reading(value, "throughput"),
            Face::Mono,
            size::BODY,
            0.0,
            palette.ink,
        );
        let figure_x = lead_x + lead.width().max(LEAD_LEAST) + PART_GAP;
        figure.paint_on_baseline(&painter, figure_x, baseline);
        let unit = words.unit("throughput", value);
        if !unit.is_empty() {
            Text::new(
                &painter,
                &unit,
                Face::Body,
                size::TEXT,
                0.0,
                palette.ink_faint,
            )
            .paint_on_baseline(
                &painter,
                figure_x + figure.width() + mono_ch(size::BODY),
                baseline,
            );
        }
        y += body;
    }
    y + PAD_BOTTOM - top
}
