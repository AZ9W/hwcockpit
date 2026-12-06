// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The spare blocks a drive has left, against the threshold the drive
//! itself names for them (F-034, ADR-0033).
//!
//! A condition reading - `verdict` in `drives.rs` reads the same number -,
//! so a block of its own beside the amounts moved, which deliberately is
//! not one. The mark on the bar is the drive's own row
//! `available-spare-threshold` and nothing else: no row, no mark, and the
//! sentence under the bar then names no number (ADR-0054).
//!
//! Measured on 2026-10-31: the line 21.25 px,
//! the bar 5 under it, the note 2 under the bar; 54.92 in all.

use egui::{Id, Ui};

use super::reckoning::bounded;
use super::rows::{self, BLOCK_GAP, Figure, Line, TRACK, TRACK_TOP};
use crate::look::Palette;
use crate::shell::State;
use crate::words::Words;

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
    (spare, limit, why): (f64, Option<f64>, &str),
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let line = Line::new(
        &painter,
        words.drive_spare(),
        None,
        &Figure::Value {
            figure: words.reading(Some(spare), "load"),
            unit: words.unit("load", None),
            quality: None,
        },
        &[],
        now,
        palette,
        words,
    );
    let mut y = top + line.show(ui, id, x, top, width, palette, state);
    y += BLOCK_GAP + TRACK_TOP;
    rows::track(
        ui,
        x,
        y,
        width,
        bounded(spare),
        palette.series[2],
        palette.line,
        limit.map(bounded),
        palette,
    );
    y += TRACK + BLOCK_GAP;
    y += rows::note(&painter, why, x, y, width, palette);
    y - top
}
