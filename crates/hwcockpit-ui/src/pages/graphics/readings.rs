// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a graphics unit reports that has no place of its own on its card, as
//! the last of its groups (ADR-0134) - the voltage under its quantity, what
//! the cut of the row left over, and under the names the driver gives them
//! the rest (`more_of`); and the processor's telemetry of the graphics in it,
//! as a group named after its source (ADR-0184), whose rows are these with
//! the mark "Ungeprüft" after a name that rests on Intel's description alone.
//!
//! Rows without bars and without an hour, held to 320 px (`ROW_LEAST`), the
//! last without its hairline; a stale reading as its last value with
//! "Stand" beside it (ADR-0117). Measured on
//! 2026-10-31: a row of 32.30 px, the last 25.30.

use egui::{Id, Painter, Rect, Ui};
use hwcockpit_ipc::ValueQuality;

use super::group::{Detail, Frame, SIDE};
use super::unit::{Extra, Look, QualityOf};
use crate::components::trust_tag::TrustTag;
use crate::components::value_mark::ValueMark;
use crate::look::Palette;
use crate::processor::ROW_LEAST;
use crate::quality::{figure_why, last_of};
use crate::shell::State;
use crate::shell::route::Page;
use crate::telemetry::TelemetryRow;
use crate::words::Words;

/// One row's reading: its sensor, its name, its kind, and whether it rests
/// on tables.
pub(super) struct Reading<'a> {
    pub(super) id: &'a str,
    pub(super) name: &'a str,
    pub(super) kind: &'a str,
    pub(super) unproven: bool,
}

impl<'a> From<&'a Extra> for Reading<'a> {
    fn from(extra: &'a Extra) -> Self {
        Self {
            id: &extra.id,
            name: &extra.name,
            kind: &extra.kind,
            unproven: false,
        }
    }
}

impl<'a> From<&'a TelemetryRow> for Reading<'a> {
    fn from(row: &'a TelemetryRow) -> Self {
        Self {
            id: &row.id,
            name: &row.name,
            kind: &row.kind,
            unproven: row.unproven,
        }
    }
}

/// The group of the unit's other sensors.
pub(super) fn more_frame(words: &dyn Words) -> Frame<'_> {
    Frame {
        name: words.graphics_more_sensors(),
        // Readings of every kind, about no one kind: the glyph of the
        // sensors page, which lists them all; the telemetry's group the same.
        glyph: Some(Page::Sensors.glyph()),
        tone: None,
        unit: None,
        count: None,
        range: None,
        note: None,
    }
}

/// The group of the processor's telemetry.
pub(super) fn telemetry_frame(words: &dyn Words) -> Frame<'_> {
    Frame {
        name: words.telemetry_heading(),
        ..more_frame(words)
    }
}

/// The rows of a list, the other readings' and the telemetry's: the
/// telemetry's leave the unit out
/// behind a dash (`always_unit` false), the other sensors' do not.
#[expect(
    clippy::too_many_arguments,
    reason = "the rows' readings, how they are said and the frame's lookups"
)]
fn details(
    painter: &Painter,
    readings: &[Reading<'_>],
    always_unit: bool,
    look: &Look<'_>,
    quality_of: QualityOf<'_>,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
) -> Vec<Detail> {
    readings
        .iter()
        .map(|reading| {
            let value = look.now(Some(reading.id));
            let quality: Option<ValueQuality> = if value.is_none() {
                quality_of(reading.id)
            } else {
                None
            };
            let shown = value.or_else(|| last_of(quality.as_ref()));
            let mut detail = Detail::figure(
                painter,
                reading.name,
                &words.reading(shown, reading.kind),
                palette,
            );
            if always_unit || shown.is_some() {
                detail = detail.with_unit(painter, &words.unit(reading.kind, shown), palette);
            }
            detail.why = figure_why(None, quality.as_ref(), now, words);
            detail.stale = ValueMark::new(
                painter,
                None,
                quality.as_ref(),
                false,
                now,
                true,
                palette,
                words,
            );
            if reading.unproven {
                detail.trust = TrustTag::new(
                    painter,
                    Some("from-tables"),
                    true,
                    Some(words.telemetry_unproven()),
                    palette,
                    words,
                );
            }
            detail
        })
        .collect()
}

/// What a list is drawn from.
pub(super) struct List<'a> {
    pub(super) readings: Vec<Reading<'a>>,
    /// Whether a dash keeps its unit behind it.
    pub(super) always_unit: bool,
}

/// How wide the rows are in a group `width` wide: the group's inner width,
/// and no more than a group of rows is given (320 px).
fn wide(width: f32) -> f32 {
    super::group::inner(width).min(ROW_LEAST)
}

/// How tall the picture comes out at a group's width.
#[expect(
    clippy::too_many_arguments,
    reason = "the list, its place and the frame's lookups"
)]
pub(super) fn height(
    painter: &Painter,
    width: f32,
    list: &List<'_>,
    look: &Look<'_>,
    quality_of: QualityOf<'_>,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let rows = details(
        painter,
        &list.readings,
        list.always_unit,
        look,
        quality_of,
        now,
        palette,
        words,
    );
    let count = rows.len();
    rows.iter()
        .enumerate()
        .map(|(index, row)| row.height(painter, wide(width), index + 1 == count))
        .sum()
}

/// Draws the picture from `top` in a group `rect` wide.
#[expect(
    clippy::too_many_arguments,
    reason = "the picture's place, its list and the frame's lookups and state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    top: f32,
    list: &List<'_>,
    look: &Look<'_>,
    quality_of: QualityOf<'_>,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) {
    let painter = ui.painter();
    let rows = details(
        painter,
        &list.readings,
        list.always_unit,
        look,
        quality_of,
        now,
        palette,
        words,
    );
    let count = rows.len();
    let mut y = top;
    for (index, row) in rows.iter().enumerate() {
        y += row.show(
            ui,
            id.with(("row", index)),
            rect.min.x + SIDE,
            y,
            wide(rect.width()),
            index + 1 == count,
            palette,
            state,
        );
    }
}
