// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The card's left column, the state as a surface: how full the memory is
//! as
//! the overview card's ring, larger, with the load in its middle and its
//! arcs named beside it; the promise as a bar from nought to what Windows
//! may promise, the memory's size drawn across it, with its two ends and two
//! sentences under it; and under those the blocks of the modules, their
//! temperatures and the processor's telemetry of the memory (`modules.rs`,
//! `temperatures.rs`, `telemetry.rs`), each where it has something to say.
//!
//! Each block is a column of its parts 2 px apart, the blocks
//! 14 px apart. Measured on 2026-10-31:
//! the ring 168 px, 4 px under its label, the arcs' names 16 px beside it
//! and centred on it; the bar 10 px high 5 px under its label, its two ends
//! 3 px under it.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::rows::{self, caps};
use super::{Seen, reckoning};
use crate::charts::ring::Standing;
use crate::charts::ring_chart;
use crate::components::hint;
use crate::components::value_mark::ValueMark;
use crate::look::{Palette, SPACE, size};
use crate::pages::overview::figures::Lookup;
use crate::quality::{figure_why, last_of};
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;

/// The ring on the page (168 px), where the cards draw it at
/// 132.
const RING: f32 = 168.0;

/// The gaps round the ring: 8 px between rows, 16 px beside.
const DIAL_ROW_GAP: f32 = SPACE[3];
const DIAL_GAP: f32 = SPACE[7];

/// The figure in the middle: `size::BIG` in the mono face, its line 1.05
/// times its size.
fn figure_line() -> f32 {
    (size::BIG * 1.05 * 64.0).floor() / 64.0
}

/// The blank between the figure and what follows it, in
/// the figure's face: one of Cascadia Mono's letters, 1200 of 2048 units -
/// 15.23 px at `size::BIG`, measured on 2026-10-31.
const BLANK: f32 = size::BIG * 1200.0 / 2048.0;

/// The bar of the promise: 10 px high, 5 px under its label.
const TRACK: f32 = 10.0;
const TRACK_TOP: f32 = 5.0;

/// Draws the column from `top` across `width`; says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the column's place, what it draws and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    seen: &Seen,
    look: &Lookup<'_>,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let mut y = top;
    y += physical(
        ui,
        id.with("physical"),
        left,
        width,
        y,
        seen,
        now,
        palette,
        words,
        state,
    );
    y += SPACE[6];
    y += promise(
        ui,
        id.with("promise"),
        left,
        width,
        y,
        seen,
        palette,
        words,
        state,
    );
    if let Some(fitted) = &seen.fitted {
        y += SPACE[6];
        y += super::modules::show(
            ui,
            id.with("modules"),
            left,
            width,
            y,
            fitted,
            palette,
            words,
            state,
        );
    }
    if let Some(temperatures) = &seen.temperatures {
        y += SPACE[6];
        y += super::temperatures::show(
            ui,
            id.with("temperatures"),
            left,
            width,
            y,
            temperatures,
            look,
            now,
            palette,
            words,
            state,
        );
    }
    if !seen.telemetry.is_empty() {
        y += SPACE[6];
        y += super::telemetry::show(
            ui,
            id.with("telemetry"),
            left,
            width,
            y,
            &seen.telemetry,
            look,
            now,
            palette,
            words,
            state,
        );
    }
    y - top
}

/// A block's label, without a sentence; says how tall it is.
fn label(ui: &Ui, left: f32, top: f32, text: &str, palette: &Palette) -> f32 {
    let line = line_height(size::CAPS);
    caps(ui.painter(), text, palette).paint_in_line(ui.painter(), pos2(left, top), line);
    line
}

/// Why there is no ring or no bar: `size::TEXT` in the faint
/// ink. Says how tall it came out.
fn missing(ui: &Ui, left: f32, width: f32, top: f32, said: &str, palette: &Palette) -> f32 {
    let painter = ui.painter();
    let line = line_height(size::TEXT);
    let lines = crate::shell::text::wrapped(
        painter,
        said,
        Face::Body,
        size::TEXT,
        palette.ink_faint,
        width,
        0.0,
    );
    let mut y = top;
    for text in &lines {
        text.paint_in_line(painter, pos2(left, y), line);
        y += line;
    }
    y - top
}

/// The first block: the memory as a ring, or why there is none. Says how
/// tall it came out.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the block's place, what it draws and the frame's state; the ring, its figure and its names"
)]
fn physical(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    seen: &Seen,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let mut y = top + label(ui, left, top, words.memory_physical(), palette) + SPACE[0];
    if seen.ring.is_empty() {
        let said = reckoning::absent(seen.total, words);
        return y + missing(ui, left, width, y, said, palette) - top;
    }
    let painter = ui.painter();
    // The ring 4 px under its label.
    y += SPACE[1];
    // The names beside the ring, laid out first: their column decides
    // whether it stands beside the ring or wraps under it.
    let line = line_height(size::TEXT);
    let names: Vec<Text> = seen
        .ring
        .iter()
        .map(|slice| {
            Text::new(
                painter,
                &slice.name,
                Face::Body,
                size::TEXT,
                0.0,
                palette.ink_dim,
            )
        })
        .collect();
    let row_of = |at: usize| {
        line + if seen.ring[at].why.is_some() {
            1.0
        } else {
            0.0
        }
    };
    #[expect(clippy::cast_precision_loss, reason = "three parts at the most")]
    let arcs_tall = (0..seen.ring.len()).map(row_of).sum::<f32>()
        + seen.ring.len().saturating_sub(1) as f32 * SPACE[1];
    let arcs_wide = names
        .iter()
        .map(|name| 9.0 + 7.0 + name.width())
        .fold(0.0_f32, f32::max);
    let beside = RING + DIAL_GAP + arcs_wide <= width + 0.01;
    let (arcs_left, arcs_top, tall) = if beside {
        let tall = RING.max(arcs_tall);
        (left + RING + DIAL_GAP, y + (tall - arcs_tall) / 2.0, tall)
    } else {
        (
            left,
            y + RING + DIAL_ROW_GAP,
            RING + DIAL_ROW_GAP + arcs_tall,
        )
    };
    let ring_top = if beside { y + (tall - RING) / 2.0 } else { y };
    let centre = pos2(left + RING / 2.0, ring_top + RING / 2.0);
    ring_chart::paint(painter, centre, RING, &seen.ring, palette);

    // The figure in the middle: this cycle's load, or the last of a stale
    // one, its unit after the blank and 2 px, and a stale value's mark.
    let shown = seen.load.or_else(|| last_of(seen.load_quality.as_ref()));
    let figure_box = figure_line();
    let figure = Text::new(
        painter,
        &words.reading(shown, "load"),
        Face::Mono,
        size::BIG,
        0.0,
        palette.ink,
    );
    let si = Text::new(
        painter,
        &words.unit("load", shown),
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    let mark = ValueMark::new(
        painter,
        None,
        seen.load_quality.as_ref(),
        false,
        now,
        true,
        palette,
        words,
    );
    let mut wide = figure.width() + BLANK + SPACE[0] + si.width();
    if let Some(mark) = &mark {
        wide += BLANK + mark.width();
    }
    let figure_left = centre.x - wide / 2.0;
    let baseline = centre.y - figure_box / 2.0 + figure.baseline_in(figure_box);
    let why = figure_why(None, seen.load_quality.as_ref(), now, words);
    hint::show(
        ui,
        id.with("figure"),
        &figure,
        figure_left,
        baseline,
        figure_box,
        why.as_deref(),
        palette,
        state,
    );
    let si_left = figure_left + figure.width() + BLANK + SPACE[0];
    si.paint_on_baseline(painter, si_left, baseline);
    if let Some(mark) = &mark {
        mark.show(
            ui,
            id.with("mark"),
            pos2(si_left + si.width() + BLANK, baseline - mark.baseline()),
            palette,
            state,
        );
    }

    // Each arc named beside its colour, never by colour alone.
    let mut row_top = arcs_top;
    for (at, (slice, name)) in seen.ring.iter().zip(&names).enumerate() {
        let row = row_of(at);
        let swatch =
            Rect::from_min_size(pos2(arcs_left, row_top + (row - 9.0) / 2.0), vec2(9.0, 9.0));
        let swatch = crate::shell::snapped(ui, swatch);
        painter.rect_filled(swatch, CornerRadius::same(2), slice.swatch(palette));
        // The free part is the sunken field, no colour against the card:
        // its swatch gets the hairline.
        if slice.standing == Some(Standing::Empty) {
            painter.rect_stroke(
                swatch,
                CornerRadius::same(2),
                Stroke::new(1.0, crate::charts::ring::hairline(palette)),
                StrokeKind::Outside,
            );
        }
        hint::show(
            ui,
            id.with(("arc", slice.key)),
            name,
            arcs_left + 9.0 + 7.0,
            row_top + name.baseline_in(line),
            line,
            slice.why.as_deref(),
            palette,
            state,
        );
        row_top += row + SPACE[1];
    }
    y + tall - top
}

/// The second block: the promise as a bar, or why there is none. Says how
/// tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the block's place, what it draws and the frame's state"
)]
fn promise(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    seen: &Seen,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let mut y = top + label(ui, left, top, words.memory_commit(), palette) + SPACE[0];
    let scaled = seen.commit_used.is_some() && seen.commit_total.is_some_and(|total| total > 0.0);
    if !scaled {
        let said = reckoning::absent(seen.commit_total, words);
        return y + missing(ui, left, width, y, said, palette) - top;
    }
    let painter = ui.painter();
    y += TRACK_TOP;
    let track = crate::shell::snapped(ui, Rect::from_min_size(pos2(left, y), vec2(width, TRACK)));
    let round = CornerRadius::same(5);
    painter.rect_filled(track, round, palette.bg_sunken);
    // The bar's edge in a contrast theme.
    crate::look::track_edge(painter, track, 5.0, palette);
    let share = reckoning::share(seen.commit_used, seen.commit_total).unwrap_or(0.0);
    #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
    let piece_wide = (f64::from(width) * share / 100.0) as f32;
    let piece = Rect::from_min_size(track.min, vec2(piece_wide, TRACK));
    if piece_wide > 0.0 {
        // Clipped by the bar's round ends.
        let full = piece_wide >= width - 0.01;
        painter.rect_filled(
            piece,
            CornerRadius {
                nw: 5,
                sw: 5,
                ne: if full { 5 } else { 0 },
                se: if full { 5 } else { 0 },
            },
            palette.series[1],
        );
    }
    // What the piece holds, under the pointer (`Tips::show_value`).
    let response = ui.interact(piece, id.with("piece"), Sense::hover());
    let says = format!(
        "{}: {}",
        words.memory_commit(),
        reckoning::size(seen.commit_used, words)
    );
    state.tips.show_value(ui, &response, &says, palette);
    // The memory's size across the bar.
    if let Some(mark) = reckoning::commit_mark_of(seen.total, seen.commit_total) {
        #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
        let x = left + (f64::from(width) * mark / 100.0) as f32;
        // The edge: a size drawn across the bar, `Highlight` with a pixel of
        // `Canvas` round it in a contrast theme.
        let edge = crate::shell::snapped(ui, Rect::from_min_size(pos2(x, y), vec2(1.0, TRACK)));
        painter.rect_filled(edge, 0.0, palette.mark(palette.ink_dim));
        crate::look::lifted(painter, edge, palette);
    }
    y += TRACK + SPACE[0] + 3.0;
    // Its two ends, in the mono face.
    let small = line_height(size::SMALL);
    let nought = Text::new(
        painter,
        "0",
        Face::Mono,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    let end = Text::new(
        painter,
        &reckoning::size(seen.commit_total, words),
        Face::Mono,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    nought.paint_in_line(painter, pos2(left, y), small);
    end.paint_in_line(painter, pos2(left + width - end.width(), y), small);
    y += small;
    if seen.total.is_some() {
        let said = words.memory_commit_mark_why(&reckoning::size(seen.total, words));
        let lines = rows::notes(painter, &said, width, palette);
        y += SPACE[0] + rows::paint_notes(painter, &lines, left, y + SPACE[0]);
    }
    let lines = rows::notes(painter, words.memory_commit_scale_why(), width, palette);
    y += SPACE[0] + rows::paint_notes(painter, &lines, left, y + SPACE[0]);
    y - top
}
