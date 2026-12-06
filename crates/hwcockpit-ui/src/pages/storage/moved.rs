// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How much a drive has written and read, and the two held against each
//! other (F-034, ADR-0033).
//!
//! A measure of work done and deliberately no condition reading: the bar is
//! the written amount's share of the two together, which is a ratio, drawn
//! only where both are kept, with the two keys under it in the shades of
//! their halves; and the sentence under it says outright that no drive
//! names a write limit for it to be a share of (ADR-0054). Where a maker's
//! profile read the amounts, the attribute stands under them (ADR-0162).
//!
//! Measured on 2026-10-31: the line 21.25 px,
//! the bar 5 under it, the keys 2 under the bar - each a swatch of 8 px, 5
//! before its word -, the notes 2 apart; 91.53 in all with the rate.

use egui::{Color32, CornerRadius, Id, Rect, Ui, pos2, vec2};

use super::reckoning::Moved;
use super::rows::{self, BLOCK_GAP, Figure, Line, TRACK, TRACK_TOP};
use crate::look::{Palette, size};
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;

/// A key's swatch, and the gap after it.
const DOT: f32 = 8.0;
const DOT_GAP: f32 = 5.0;

/// The read half's shade: `SERIES[1]` at 45 % over nothing, mixed in
/// Oklab.
///
/// `GrayText` in a contrast theme, the second half of a pair, in the bar
/// and in its key.
fn read_shade(palette: &Palette) -> Color32 {
    if let Some(system) = palette.forced {
        return system.gray_text;
    }
    let series = palette.series[1];
    Color32::from_rgba_unmultiplied(series.r(), series.g(), series.b(), 115)
}

/// An amount of data, or the sign this window uses for "no reading"
/// (`amount`).
fn amount(bytes: Option<f64>, words: &dyn Words) -> String {
    bytes.map_or_else(
        || words.reading(None, "data"),
        |bytes| words.drive_size(bytes),
    )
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
    moved: &Moved,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let line = Line::new(
        &painter,
        words.drive_moved(),
        None,
        &Figure::Plain(format!(
            "{} / {}",
            amount(moved.written, words),
            amount(moved.read, words)
        )),
        &[],
        now,
        palette,
        words,
    );
    let mut y = top + line.show(ui, id, x, top, width, palette, state);
    if let Some(source) = &moved.source {
        y += BLOCK_GAP;
        y += rows::note(&painter, source, x, y, width, palette);
    }
    if let Some(share) = moved.share {
        y += BLOCK_GAP + TRACK_TOP;
        rows::track(
            ui,
            x,
            y,
            width,
            share,
            palette.series[0],
            read_shade(palette),
            None,
            palette,
        );
        y += TRACK + BLOCK_GAP;
        let small = line_height(size::SMALL);
        let key = |word: &str| {
            Text::new(
                &painter,
                word,
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink_faint,
            )
        };
        let (written, read) = (key(words.drive_written()), key(words.drive_read()));
        let dot = |at: f32, colour: Color32| {
            painter.rect_filled(
                Rect::from_min_size(pos2(at, y + (small - DOT) / 2.0), vec2(DOT, DOT)),
                CornerRadius::same(2),
                colour,
            );
        };
        dot(x, palette.series[0]);
        written.paint_in_line(&painter, pos2(x + DOT + DOT_GAP, y), small);
        let read_x = x + width - read.width() - DOT - DOT_GAP;
        dot(read_x, read_shade(palette));
        read.paint_in_line(&painter, pos2(read_x + DOT + DOT_GAP, y), small);
        y += small;
    }
    y += BLOCK_GAP;
    y += rows::note(&painter, words.drive_moved_why(), x, y, width, palette);
    if let Some(sub) = &moved.sub {
        y += BLOCK_GAP;
        y += rows::note(&painter, sub, x, y, width, palette);
    }
    y - top
}
