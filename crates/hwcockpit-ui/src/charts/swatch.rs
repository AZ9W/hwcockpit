// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A line's colour and dash in a legend or a box of words.
//!
//! Never colour alone: the swatch draws the line's dash as well as
//! its colour, so somebody who cannot tell two of the colours apart can
//! match a name to its line. 16 by 4 with a line through its middle,
//! 2.4 wide, dashed in its slot's dash (`look::SERIES_DASH`).

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Color32, Painter, Pos2, Rect, pos2, vec2};

use super::paint::{dash_of, series_of};
use crate::look::Palette;

/// How wide and how high the swatch is.
pub(crate) const WIDE: f32 = 16.0;
pub(crate) const HIGH: f32 = 4.0;

/// How thick its line is.
const STROKE: f32 = 2.4;

/// Draws the swatch of a slot with its top left at `at`; in the second ink
/// where the line is drawn in no group's colour (`uncoloured`).
pub(crate) fn paint(painter: &Painter, at: Pos2, slot: usize, uncoloured: bool, palette: &Palette) {
    let colour = if uncoloured {
        palette.ink_dim
    } else {
        series_of(slot, palette)
    };
    paint_dashed(painter, at, colour, dash_of(slot));
}

/// The line of a swatch in a colour with a dash: one rectangle per dash,
/// as the dashes fall along 16 px.
pub(crate) fn paint_dashed(painter: &Painter, at: Pos2, colour: Color32, dash: &[f32]) {
    let top = at.y + HIGH / 2.0 - STROKE / 2.0;
    for (from, to) in dashes(WIDE, dash) {
        painter.rect_filled(
            Rect::from_min_size(pos2(at.x + from, top), vec2(to - from, STROKE)),
            0.0,
            colour,
        );
    }
}

/// Where the dashes of a pattern fall along a length, from its start: the
/// whole of it for none.
pub(crate) fn dashes(length: f32, pattern: &[f32]) -> Vec<(f32, f32)> {
    if pattern.is_empty() || pattern.iter().any(|part| *part <= 0.0) {
        return vec![(0.0, length)];
    }
    // An odd list is repeated to make it even, so that dashes and gaps
    // take turns: 4, 2, 1 runs as 4, 2, 1, 4, 2, 1.
    let even: Vec<f32> = if pattern.len() % 2 == 1 {
        pattern.iter().chain(pattern).copied().collect()
    } else {
        pattern.to_vec()
    };
    let mut drawn = Vec::new();
    let mut at = 0.0;
    let mut index = 0;
    while at < length {
        let dash = even[index % even.len()];
        let gap = even[(index + 1) % even.len()];
        drawn.push((at, (at + dash).min(length)));
        at += dash + gap;
        index += 2;
    }
    drawn
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dashes_fall_along_the_swatch_as_stroke_dasharray_lays_them() {
        assert_eq!(dashes(16.0, &[]), [(0.0, 16.0)]);
        assert_eq!(dashes(16.0, &[8.0, 3.0]), [(0.0, 8.0), (11.0, 16.0)]);
        assert_eq!(
            dashes(16.0, &[2.0, 2.5]),
            [(0.0, 2.0), (4.5, 6.5), (9.0, 11.0), (13.5, 15.5)]
        );
        assert_eq!(
            dashes(16.0, &[8.0, 3.0, 2.0, 3.0]),
            [(0.0, 8.0), (11.0, 13.0)]
        );
    }
}
