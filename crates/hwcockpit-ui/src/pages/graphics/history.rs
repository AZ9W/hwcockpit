// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The last hour of a graphics unit as one chart, with a switch for which of
//! its readings it draws (ADR-0134).
//!
//! Under a hairline, the heading - "Verlauf", how far back it reaches, and
//! the axis' unit where that is an amount's - with the switch at the far end
//! of its line where the row of readings has more than one field; then the
//! chart of the reading chosen, in its field's step of the palette, colour
//! and dash, on its own frame (`chart_of`, `Charted`); then its legend. What
//! was chosen is the page's own and kept nowhere: the page opens on the
//! reading the unit is built round ([`super::Graphics`]).
//!
//! Measured on 2026-10-31: the heading's line
//! 25.39 px 11 under the hairline, the chart 8 under it, the caption of a
//! condensed hour 8 under the chart and the legend 8 under that; 12 under
//! the legend.

use egui::{Id, Rect, Ui, pos2, vec2};

use super::unit::{BandKey, Charted, Look, chart_of};
use crate::charts::axis_unit::{axis_unit_of, peak_of};
use crate::charts::chart::Chart;
use crate::charts::history::Line;
use crate::charts::spans::{cut, kept_of, key};
use crate::charts::swatch;
use crate::components::choice;
use crate::components::span_label;
use crate::look::{Palette, SPACE, size};
use crate::model::Model;
use crate::shell::State;
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::words::Words;

/// The heading's letters 0.06 em apart, at `size::SMALL`.
const SUB_SPACING: f32 = 0.06 * size::SMALL;

/// The hour: 10 px above and 12 px below, 8 px between its
/// parts; the heading, the sentence and the legend padded 14 px.
const TOP: f32 = SPACE[4];
const BOTTOM: f32 = SPACE[5];
const GAP: f32 = SPACE[3];
const SIDE: f32 = SPACE[6];

/// The sentence's line, 1.5 times its size.
fn note_line() -> f32 {
    (size::SMALL * 1.5 * 64.0).floor() / 64.0
}

/// Draws the hour from `top` across `width`; `chosen` is what the switch
/// was turned to, turned by its press. Says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the hour's place, its readings, the switch's state and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    model: &Model,
    look: &Look<'_>,
    left: f32,
    width: f32,
    top: f32,
    charts: &[Charted],
    headline: Option<&str>,
    chosen: &mut Option<BandKey>,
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
    let chart = chart_of(charts, *chosen, headline).cloned();
    // The axis' unit: an amount counts in the binary unit its hour's peak,
    // or its floor, reads in - the hour read in place, not copied for it.
    let axis = chart.as_ref().map(|chart| {
        let peak = if chart.kind == "data" {
            peak_of(model.record.readings(&chart.id).iter())
        } else {
            0.0
        };
        axis_unit_of(words.locale(), chart.kind, peak.max(chart.floor))
    });
    let named = match (&chart, &axis) {
        (Some(chart), Some(axis)) if axis.named != words.unit(chart.kind, None) => {
            Some(axis.named.clone())
        }
        _ => None,
    };

    // The heading's line, as high as the span's label and the switch.
    let y = top + 1.0 + TOP;
    let small = line_height(size::SMALL);
    let over = if charts.len() > 1 {
        choice::height().max(span_label::height())
    } else {
        span_label::height().max(small)
    };
    let heading_top = y + (over - small) / 2.0;
    let baseline = heading_top + baseline_in(Face::Semibold, size::SMALL, small);
    let sub = Text::new(
        painter,
        &words.graphics_history().to_uppercase(),
        Face::Semibold,
        size::SMALL,
        SUB_SPACING,
        palette.ink_faint,
    );
    sub.paint_on_baseline(painter, left + SIDE, baseline);
    // A heading under the unit's: the hour.
    crate::shell::access::Told::heading(words.graphics_history(), 3).at(
        ui,
        id.with("heading"),
        Rect::from_min_size(pos2(left + SIDE, heading_top), vec2(sub.width(), small)),
    );
    let x = left + SIDE + sub.width() + SPACE[3];
    // The axis' unit after the heading; how far back the chart reaches is
    // the label's to say (ADR-0293).
    if let Some(when) = named {
        let text = Text::new(
            painter,
            &when,
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        );
        text.paint_on_baseline(painter, x, baseline);
    }
    let mut end = left + width - SIDE;
    if charts.len() > 1 {
        let labels: Vec<String> = charts.iter().map(|chart| chart.label.clone()).collect();
        let at_now = chart
            .as_ref()
            .and_then(|drawn| charts.iter().position(|each| each.key == drawn.key))
            .unwrap_or(0);
        let (_, row) = choice::placed(painter, pos2(0.0, 0.0), f32::INFINITY, &labels);
        let at = pos2(left + width - SIDE - row.width(), y);
        end = at.x - SPACE[3];
        let (picked, _) = choice::show(
            ui,
            id.with("switch"),
            at,
            &labels,
            at_now,
            palette,
            &mut state.focus,
        );
        // Named by what it chooses, not by the text before it.
        choice::name(ui, id.with("switch"), words.graphics_chart_choice());
        if let Some(picked) = picked
            && let Some(offered) = charts.get(picked)
        {
            *chosen = Some(offered.key);
        }
    }
    // The span's label before the switch, kept under `graphics/history`
    // whichever reading the switch shows (ADR-0293, ADR-0134).
    let kept = kept_of(model);
    let span = state.spans.shown(key::GRAPHICS, kept);
    span_label::show_for(
        ui,
        id.with("span"),
        key::GRAPHICS,
        words.graphics_history(),
        end,
        y + over / 2.0,
        kept,
        palette,
        state,
        words,
    );
    let mut y = y + over + GAP;

    if model.record.recorded() == 0 {
        for text in wrapped(
            painter,
            words.no_history(),
            Face::Body,
            size::SMALL,
            palette.ink_faint,
            width - 2.0 * SIDE,
            0.0,
        ) {
            text.paint_in_line(painter, pos2(left + SIDE, y), note_line());
            y += note_line();
        }
        return y + BOTTOM - top;
    }
    let (Some(drawn), Some(axis)) = (chart, axis) else {
        return y - GAP + BOTTOM - top;
    };
    let lines = [Line {
        id: drawn.id.clone(),
        name: drawn.series.clone(),
        slot: drawn.slot,
        uncoloured: false,
    }];
    let (samples, coarse) = cut(&model.record, &[&drawn.id], span);
    let shown = Chart {
        id: id.with(("chart", drawn.key.word())),
        lines: &lines,
        span: drawn.floor,
        samples: &samples,
        coarse: Some(&coarse),
        kind: drawn.kind,
        marks: &[],
        moments: None,
        axis_reaches_marks: false,
        range: drawn.range,
        base: drawn.base,
        unit_size: axis.per,
        // The caption's own room under it stands for the mark's box, a
        // target high (the caption's line 23.94 px, measured), as on the
        // processor's hour (`pages/processor/history.rs`).
        foot: (SPACE[5], GAP, GAP),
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
    y += shown.height + GAP;

    // The legend: the line's swatch, its name, where it stands now.
    let line = line_height(size::BODY);
    let mut x = left + SIDE;
    swatch::paint(
        painter,
        pos2(x, y + (line - swatch::HIGH) / 2.0),
        drawn.slot,
        false,
        palette,
    );
    x += swatch::WIDE + 7.0;
    let baseline = y + baseline_in(Face::Body, size::BODY, line);
    let lead = Text::new(
        painter,
        &drawn.series,
        Face::Body,
        size::BODY,
        0.0,
        palette.ink_dim,
    );
    lead.paint_on_baseline(painter, x, baseline);
    x += lead.width() + 7.0;
    let value = look.now(Some(&drawn.id));
    let figure = Text::new(
        painter,
        &words.reading(value, drawn.kind),
        Face::Mono,
        size::BODY,
        0.0,
        palette.ink,
    );
    // On the name's baseline.
    figure.paint_on_baseline(painter, x, baseline);
    let blank = Text::new(painter, "0", Face::Mono, size::BODY, 0.0, palette.ink).width();
    Text::new(
        painter,
        &words.unit(drawn.kind, value),
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    )
    .paint_on_baseline(painter, x + figure.width() + blank, baseline);
    y += line;
    y + BOTTOM - top
}
