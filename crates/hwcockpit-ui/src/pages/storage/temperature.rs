// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How warm a drive is, against the scale the drive itself gives (F-034,
//! ADR-0033).
//!
//! One reading read four ways: the figure with the hour's mean after it,
//! the bar against the drive's own ceiling with the gentler threshold
//! marked, the hour behind it as the small chart the processor's fields
//! draw, and the drive's further sensors where its health page keeps any.
//! The bar's scale ends at a threshold the drive named for itself and at
//! nothing else: a drive that names neither gets no bar, and the sentence
//! under it says why (ADR-0054). A stale reading is its last value with
//! "Stand" beside it, and without the bar.
//!
//! Laid out so: the block's lines 2 px apart, the bar 5 px under the line,
//! the chart 6 px under the note, the further sensors 8 px under that.
//! Measured on 2026-10-31: a block of 137.45 px with the bar, 121.19 with the
//! sentence of a drive that names no threshold in two lines.

use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::DriveAttribute;

use super::reckoning::{Seen, bounded};
use super::rows::{self, BLOCK_GAP, Figure, Line, TRACK, TRACK_TOP};
use crate::charts::hour_chart::{self, Spec};
use crate::charts::slots::UNFIXED_SLOT;
use crate::look::{Palette, SPACE, size};
use crate::pages::overview::figures::said;
use crate::processor::SPARK;
use crate::quality::last_of;
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;

/// The further sensors' columns: as many of 110 px as fit, 14 px apart.
const SENSOR_LEAST: f32 = 110.0;
const SENSOR_GAP: f32 = SPACE[6];

/// The drive's colour: the first slot no device holds (`UNFIXED_SLOT`).
pub(crate) fn colour(palette: &Palette) -> egui::Color32 {
    palette.series[UNFIXED_SLOT - 1]
}

/// The figure the line draws: the reading, its last value where it is
/// stale, the sentence where there is neither.
fn figure_of<'a>(seen: &'a Seen, words: &dyn Words) -> Figure<'a> {
    match seen.temperature.or_else(|| last_of(seen.quality.as_ref())) {
        Some(shown) => Figure::Value {
            figure: words.reading(Some(shown), "temperature"),
            unit: words.unit("temperature", None),
            quality: seen.quality.as_ref(),
        },
        None => Figure::Missing(seen.quality.as_ref()),
    }
}

/// Draws the block from `x` and `top`, `width` wide; says how tall it came
/// out.
#[expect(
    clippy::too_many_arguments,
    reason = "the block's place, what it draws and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    x: f32,
    top: f32,
    width: f32,
    seen: &Seen,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let charted = !seen.chart.runs.is_empty();
    let mean: &[_] = if charted { &seen.facts } else { &[] };
    let line = Line::new(
        &painter,
        words.drive_temperature(),
        None,
        &figure_of(seen, words),
        mean,
        now,
        palette,
        words,
    );
    let mut y = top + line.show(ui, id.with("line"), x, top, width, palette, state);

    // The bar, against the drive's own ceiling, and its far end in words.
    if let (Some(ceiling), Some(temperature)) = (seen.ceiling, seen.temperature) {
        y += BLOCK_GAP + TRACK_TOP;
        rows::track(
            ui,
            x,
            y,
            width,
            bounded(temperature / ceiling * 100.0),
            palette.series[1],
            palette.line,
            seen.limit.map(|limit| bounded(limit / ceiling * 100.0)),
            palette,
        );
        y += TRACK + BLOCK_GAP;
        let small = line_height(size::SMALL);
        let end = Text::new(
            &painter,
            &format!(
                "{} {}",
                words.reading(Some(ceiling), "temperature"),
                words.unit("temperature", None)
            ),
            Face::Mono,
            size::SMALL,
            0.0,
            palette.ink_faint,
        );
        end.paint_in_line(&painter, pos2(x + width - end.width(), y), small);
        y += small;
    }

    // The thresholds the drive names, or why there is no bar.
    y += BLOCK_GAP;
    let said_thresholds = seen
        .thresholds
        .as_deref()
        .unwrap_or_else(|| words.drive_temp_no_scale());
    y += rows::note(&painter, said_thresholds, x, y, width, palette);

    // The hour, as the processor's fields draw it; its three facts in its
    // place where it holds too little for a chart.
    if charted {
        y += BLOCK_GAP + SPACE[2];
        let say = |value: f64| said(Some(value), "temperature", words);
        hour_chart::show(
            ui,
            Rect::from_min_size(pos2(x, y), vec2(width, hour_chart::HEIGHT)),
            &Spec {
                id: id.with("hour"),
                chart: &seen.chart,
                frame: SPARK,
                colour: colour(palette),
                moments: &[],
                say: &say,
            },
            palette,
            &mut state.focus,
            words,
        );
        y += crate::pages::overview::processor::chart_height(&seen.chart);
    } else if !seen.facts.is_empty() {
        y += BLOCK_GAP + SPACE[2];
        y += instead(&painter, x, y, width, &seen.facts, palette);
    }

    if !seen.sensors.is_empty() {
        y += BLOCK_GAP + SPACE[3];
        y += sensors(&painter, x, y, width, &seen.sensors, palette, words);
    }
    y - top
}

/// The hour's three facts in the chart's place, broken as they flow; says
/// how tall they came out.
pub(super) fn instead(
    painter: &egui::Painter,
    x: f32,
    top: f32,
    width: f32,
    facts: &[crate::processor::Fact],
    palette: &Palette,
) -> f32 {
    let small = line_height(size::SMALL);
    let mut y = top;
    for line in rows::facts_lines(rows::facts_texts(painter, facts, palette), width) {
        if let Some((name, _)) = line.first() {
            rows::paint_facts(painter, x, y + name.baseline_in(small), &line);
        }
        y += small;
    }
    y - top
}

/// The drive's further temperature sensors: their label, and
/// rows of a name and a reading in as many columns as fit. Says how tall
/// they came out.
fn sensors(
    painter: &egui::Painter,
    x: f32,
    top: f32,
    width: f32,
    sensors: &[DriveAttribute],
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let caps = line_height(size::CAPS);
    rows::caps(painter, words.drive_sensors(), palette).paint_in_line(painter, pos2(x, top), caps);
    let mut y = top + caps + BLOCK_GAP;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a handful of columns"
    )]
    let columns = (((width + SENSOR_GAP) / (SENSOR_LEAST + SENSOR_GAP)).floor() as usize)
        .clamp(1, sensors.len().max(1));
    #[expect(clippy::cast_precision_loss, reason = "a handful of columns")]
    let wide = (width - (columns as f32 - 1.0) * SENSOR_GAP) / columns as f32;
    let line = line_height(size::TEXT) + 1.0;
    for (index, chunk) in sensors.chunks(columns).enumerate() {
        if index > 0 {
            y += 1.0;
        }
        for (column, row) in chunk.iter().enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "a handful of columns")]
            let left = x + column as f32 * (wide + SENSOR_GAP);
            let lead = Text::new(
                painter,
                &words.drive_word(&row.key, row.number.map(u32::from)),
                Face::Body,
                size::TEXT,
                0.0,
                palette.ink_dim,
            );
            #[expect(clippy::cast_precision_loss, reason = "a drive's raw value")]
            let value = Text::new(
                painter,
                &words.drive_value(row.raw as f64, &row.quantity),
                Face::Mono,
                size::TEXT,
                0.0,
                palette.ink,
            );
            let baseline = y + lead.baseline_in(line_height(size::TEXT));
            lead.paint_on_baseline(painter, left, baseline);
            value.paint_on_baseline(painter, left + wide - value.width(), baseline);
        }
        y += line;
    }
    y - top
}
