// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the processor's telemetry reads of the memory (ADR-0184): a block
//! of the page's
//! left column under the modules' temperatures, and in their place on
//! soldered memory.
//!
//! The DRAM's temperature and the four throughputs, in the order the
//! service offers them and only those it names a sensor for
//! (`telemetry_rows_of` in `telemetry.rs`). **A block of its own, named
//! after its source**, and not a row of "Temperatur der Module": that
//! block's rows are the modules by their place on the bus, and the DRAM's
//! temperature is the processor's reading of the memory as a whole. Live
//! readings, as the modules' are; the mark "Ungeprüft" after every reading
//! that rests on Intel's description alone, with the telemetry's own
//! sentence behind it.
//!
//! The mark beside the heading opens the telemetry's sheet
//! (`TELEMETRY_WHAT`, `explain.rs`).

use egui::{Id, Ui, pos2};

use super::rows::{self, Figure, Row};
use crate::components::explain;
use crate::components::trust_tag::TrustTag;
use crate::look::{Palette, SPACE, size};
use crate::pages::overview::figures::Lookup;
use crate::quality::last_of;
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height};
use crate::telemetry::{TelemetryRow, telemetry_figure};
use crate::words::Words;

/// Draws the block from `top` across `width`: its heading
/// with the mark beside it, centred on one another 6 px apart, and
/// the rows 4 px under it. Says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the block's place, what it says and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    telemetry: &[TelemetryRow],
    look: &Lookup<'_>,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let label = rows::caps(painter, words.telemetry_heading(), palette);
    let caps = line_height(size::CAPS);
    // The mark is set in the type the block inherits, the body's.
    let glyph = explain::glyph(size::BODY);
    let head = caps.max(glyph);
    label.paint_in_line(painter, pos2(left, top + (head - caps) / 2.0), caps);
    explain::show(
        ui,
        id.with("what"),
        pos2(left + label.width() + SPACE[2], top + (head - glyph) / 2.0),
        size::BODY,
        &explain::Says::about(words, words.telemetry_what(), words.telemetry_heading()),
        palette,
        &mut state.focus,
    );
    let mut y = top + head + SPACE[1];
    let drawn: Vec<Row<'_>> = telemetry
        .iter()
        .map(|row| {
            let value = look.now(Some(&row.id));
            let quality = value
                .is_none()
                .then(|| look.quality(Some(&row.id)))
                .flatten();
            let shown = value.or_else(|| last_of(quality));
            let said = telemetry_figure(shown, &row.kind, words);
            Row {
                name: Text::new(
                    painter,
                    &row.name,
                    Face::Body,
                    size::TEXT,
                    0.0,
                    palette.ink_dim,
                ),
                why: None,
                trust: row
                    .unproven
                    .then(|| {
                        TrustTag::new(
                            painter,
                            Some("from-tables"),
                            true,
                            Some(words.telemetry_unproven()),
                            palette,
                            words,
                        )
                    })
                    .flatten(),
                figure: Some(Figure::new(
                    painter,
                    &said,
                    value,
                    quality,
                    shown.is_some(),
                    now,
                    palette,
                    words,
                )),
                unread: None,
                gap: shown
                    .is_none()
                    .then(|| words.memory_no_reading().to_owned()),
            }
        })
        .collect();
    y += rows::show_rows(ui, id.with("rows"), left, width, y, &drawn, palette, state);
    y - top
}
