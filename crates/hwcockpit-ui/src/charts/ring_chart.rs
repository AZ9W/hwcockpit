// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A whole as arcs of one circle: the
//! memory's ring on the overview's card and its page (ADR-0158), and a
//! drive's space.
//!
//! Circles, each a dash of its share round a ring of 132 units
//! with a stroke of 16 - 6 for a quiet part -, three units short of its
//! share so that two parts keep a gap, beginning at the top and going
//! clockwise. What stands in the ring's middle is the caller's.

use egui::epaint::{PathShape, PathStroke};
use egui::{Painter, Pos2, Shape, pos2};

use super::ring::{Slice, Standing};
use crate::look::Palette;

/// The ring's own box, in its units (`BOX`).
const BOX: f32 = 132.0;

/// How thick an arc is, and a quiet one (`STROKE`, `QUIET`).
const STROKE: f32 = 16.0;
const QUIET: f32 = 6.0;

/// The radius the arcs are drawn on, inside the box.
const RADIUS: f32 = (BOX - STROKE) / 2.0;

/// How much of the circle two neighbouring parts keep between them, in the
/// ring's units (`GAP`).
const GAP: f32 = 3.0;

/// The size a ring is drawn at where its holder says none.
pub(crate) const SIZE: f32 = 132.0;

/// Draws the slices as a ring `size` across, centred on `centre`.
///
/// In a contrast theme by what each part is: a part secondary to the reading
/// in `GrayText`, an empty one a hairline of `GrayText` two of the box's
/// units wide along the ring's path; the reading's own tone is a series
/// colour, a system colour there already.
pub(crate) fn paint(
    painter: &Painter,
    centre: Pos2,
    size: f32,
    slices: &[Slice],
    palette: &Palette,
) {
    let scale = size / BOX;
    let round = std::f32::consts::TAU * RADIUS;
    for slice in slices {
        #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
        let (share, from) = (slice.share as f32, slice.from as f32);
        let length = (share / 100.0 * round - GAP).max(0.0);
        if length <= 0.0 {
            continue;
        }
        let start = from / 100.0 * round;
        let width = match slice.standing {
            Some(Standing::Empty) if palette.forced.is_some() => 2.0,
            _ if slice.quiet => QUIET,
            _ => STROKE,
        } * scale;
        let tone = match slice.standing {
            Some(_) => palette.secondary(slice.tone),
            None => slice.tone,
        };
        // A point every two units of the ring's length, at least two.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a few hundred points"
        )]
        let steps = ((length / 2.0).ceil() as usize).max(2);
        let points: Vec<Pos2> = (0..=steps)
            .map(|step| {
                #[expect(clippy::cast_precision_loss, reason = "a few hundred points")]
                let along = start + length * step as f32 / steps as f32;
                // From the top, clockwise: the circle turned by -90°.
                let angle = along / RADIUS - std::f32::consts::FRAC_PI_2;
                pos2(
                    centre.x + RADIUS * scale * angle.cos(),
                    centre.y + RADIUS * scale * angle.sin(),
                )
            })
            .collect();
        painter.add(Shape::Path(PathShape::line(
            points,
            PathStroke::new(width, tone),
        )));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charts::ring::ring_of;
    use crate::charts::testing::{context, frame};
    use crate::look::DARK;
    use crate::words::{Speech, locale::Locale};

    #[test]
    fn draws_an_arc_per_part_that_has_any_length() {
        const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let slices = ring_of(
            Some(16.0 * GIB),
            Some(6.0 * GIB),
            Some(4.0 * GIB),
            &DARK,
            &*speech,
        );
        let ctx = context();
        let shapes = frame(&ctx, 0.0, vec![], |ui| {
            paint(ui.painter(), pos2(100.0, 100.0), SIZE, &slices, &DARK);
        });
        assert_eq!(shapes.len(), 3);
    }
}
