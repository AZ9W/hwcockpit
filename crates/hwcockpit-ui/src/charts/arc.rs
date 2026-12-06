// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A share of something as a half circle.
//!
//! A bow from the left end over the top to the right, the track in `line`
//! and the share over it, its colour moving from the accent towards `warn`
//! as the share grows. Where there is no share, the track alone, thin and
//! dashed in the faintest ink. What stands under the bow is the caller's.

use egui::epaint::{PathShape, PathStroke};
use egui::{Color32, Painter, Pos2, Shape, pos2};

use super::sparkline::dashed;
use crate::look::{self, Palette};

/// The bow's own box, in its units: 100 wide, half as high (`WIDE`).
const WIDE: f32 = 100.0;

/// How thick the bow is (`STROKE`).
const STROKE: f32 = 10.0;

/// The size a bow is drawn at where its holder says none.
pub(crate) const SIZE: f32 = 88.0;

/// The points of the bow `size` wide whose box begins at `at`, from the
/// left end to `share` per cent of the way.
fn bow(at: Pos2, size: f32, share: f32) -> Vec<Pos2> {
    let scale = size / WIDE;
    let radius = WIDE / 2.0 - STROKE / 2.0;
    let centre = pos2(at.x + WIDE / 2.0 * scale, at.y + WIDE / 2.0 * scale);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a few dozen points"
    )]
    let steps = ((share / 2.0).ceil() as usize).max(1);
    (0..=steps)
        .map(|step| {
            #[expect(clippy::cast_precision_loss, reason = "a few dozen points")]
            let done = share / 100.0 * step as f32 / steps as f32;
            let angle = std::f32::consts::PI * (1.0 + done);
            pos2(
                centre.x + radius * scale * angle.cos(),
                centre.y + radius * scale * angle.sin(),
            )
        })
        .collect()
}

/// Draws the bow of a share in per cent, `size` wide, its box's top left at
/// `at`; the open track where there is no share.
pub(crate) fn paint(painter: &Painter, at: Pos2, size: f32, share: Option<f64>, palette: &Palette) {
    let scale = size / WIDE;
    let held = share
        .filter(|share| share.is_finite())
        .map(|share| share.clamp(0.0, 100.0));
    let track = bow(at, size, 100.0);
    let Some(held) = held else {
        // Thin and dashed: a bow with nothing on it says nothing is known.
        // In a contrast theme a hairline of `GrayText` of 2 px, open or
        // not.
        let width = if palette.forced.is_some() { 2.0 } else { 1.0 };
        let (pieces, _) = dashed(&track, &[3.0, 3.0], 0.0);
        for piece in pieces {
            painter.add(Shape::Path(PathShape::line(
                piece,
                PathStroke::new(width, palette.secondary(palette.ink_faint)),
            )));
        }
        return;
    };
    // The track: no reading of anything, a hairline of `GrayText` along the
    // bow in a contrast theme; the share itself is
    // `CanvasText` there, which its tint of two state colours comes to.
    let track_width = if palette.forced.is_some() {
        2.0
    } else {
        STROKE * scale
    };
    painter.add(Shape::Path(PathShape::line(
        track,
        PathStroke::new(track_width, palette.secondary(palette.line)),
    )));
    #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
    let share = held as f32;
    if share > 0.0 {
        let tint: Color32 = look::mix_oklab(palette.warn, share / 100.0, palette.accent);
        painter.add(Shape::Path(PathShape::line(
            bow(at, size, share),
            PathStroke::new(STROKE * scale, tint),
        )));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charts::testing::{context, frame};
    use crate::look::DARK;

    #[test]
    fn draws_the_track_and_the_share_over_it_or_the_open_track_alone() {
        let ctx = context();
        let shapes = |share: Option<f64>| {
            frame(&ctx, 0.0, vec![], |ui| {
                paint(ui.painter(), pos2(10.0, 10.0), SIZE, share, &DARK);
            })
            .len()
        };
        assert_eq!(shapes(Some(40.0)), 2);
        assert_eq!(shapes(Some(0.0)), 1);
        assert!(shapes(None) > 2);
    }
}
