// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An hour drawn small, without axes.
//!
//! The courses `spark.rs` works out, stretched over the rectangle they are
//! drawn in, each way on its own: the fill under the lowest readings, the
//! band between the lowest and the highest, the line of the means over
//! both, its stroke not stretched.
//!
//! The two fills are no convex shapes, which egui fills only where they are
//! (ADR-0218, "What egui offers and what it lacks"): each is built as a
//! strip of four-sided columns between two courses ([`strip`]), its upper
//! and lower edge smoothed over a pixel as a canvas smooths a fill's edge.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::epaint::{Mesh, PathShape, PathStroke};
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2};

use super::spark::{Frame, Run};

/// How the courses are drawn, set by whoever holds the drawing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Look {
    /// The line's colour.
    pub(crate) colour: Color32,
    /// Whether the two fills are drawn (`fills`).
    pub(crate) fills: bool,
    /// How much of the colour the fill, the band and the line take
    /// (30, 15 and 100 per cent where nothing is said).
    pub(crate) base: f32,
    pub(crate) band: f32,
    pub(crate) line: f32,
    /// How thick the line is (1.5 where nothing is said).
    pub(crate) stroke: f32,
    /// Its dash (none where nothing is said).
    pub(crate) dash: &'static [f32],
}

impl Look {
    /// The look with nothing set round it.
    pub(crate) fn plain(colour: Color32, fills: bool) -> Self {
        Self {
            colour,
            fills,
            base: 0.30,
            band: 0.15,
            line: 1.0,
            stroke: 1.5,
            dash: &[],
        }
    }
}

/// A colour with only a share of it, over nothing: `color-mix(in oklab,
/// colour p%, transparent)`.
pub(crate) fn share_of(colour: Color32, share: f32) -> Color32 {
    let [r, g, b, a] = colour.to_srgba_unmultiplied();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "an alpha of a byte"
    )]
    let alpha = (f32::from(a) * share.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

/// Draws the runs of an hour stretched over `rect`.
pub(crate) fn paint(painter: &Painter, rect: Rect, runs: &[Run], frame: Frame, look: Look) {
    if runs.is_empty() {
        return;
    }
    #[expect(clippy::cast_possible_truncation, reason = "a few hundred pixels")]
    let place = |(x, y): (f64, f64)| {
        pos2(
            rect.min.x + (x / frame.width) as f32 * rect.width(),
            rect.min.y + (y / frame.height) as f32 * rect.height(),
        )
    };
    for run in runs {
        if look.fills {
            // The fill closes on the foot: its points are the lowest course
            // between the two corners on the foot.
            let foot: Vec<Pos2> = run.base[1..run.base.len().saturating_sub(1)]
                .iter()
                .map(|point| place(*point))
                .collect();
            let floor: Vec<Pos2> = foot.iter().map(|point| pos2(point.x, rect.max.y)).collect();
            painter.add(strip(&foot, &floor, share_of(look.colour, look.base)));
            let half = run.band.len() / 2;
            let top: Vec<Pos2> = run.band[..half].iter().map(|point| place(*point)).collect();
            let bottom: Vec<Pos2> = run.band[half..]
                .iter()
                .rev()
                .map(|point| place(*point))
                .collect();
            painter.add(strip(&top, &bottom, share_of(look.colour, look.band)));
        }
        let line: Vec<Pos2> = run.line.iter().map(|point| place(*point)).collect();
        polyline(
            painter,
            &line,
            look.stroke,
            share_of(look.colour, look.line),
            look.dash,
            0.0,
        );
    }
}

/// A line through points in a colour, dashed by a pattern that begins
/// `phase` into itself; solid for none. Says how far along the pattern it
/// ends, for a line that goes on after a gap.
pub(crate) fn polyline(
    painter: &Painter,
    points: &[Pos2],
    width: f32,
    colour: Color32,
    dash: &[f32],
    phase: f32,
) -> f32 {
    if points.len() < 2 {
        return phase;
    }
    if dash.is_empty() {
        painter.add(Shape::Path(PathShape::line(
            points.to_vec(),
            PathStroke::new(width, colour),
        )));
        return phase;
    }
    let (pieces, phase) = dashed(points, dash, phase);
    for piece in pieces {
        if piece.len() == 2 {
            painter.line_segment([piece[0], piece[1]], Stroke::new(width, colour));
        } else {
            painter.add(Shape::Path(PathShape::line(
                piece,
                PathStroke::new(width, colour),
            )));
        }
    }
    phase
}

/// A line cut into the pieces of a dash pattern that begins `phase` into
/// itself, as a canvas dashes a path: each dash one piece through the
/// corners it passes. Says how far along the pattern it ends.
pub(crate) fn dashed(points: &[Pos2], pattern: &[f32], phase: f32) -> (Vec<Vec<Pos2>>, f32) {
    let even: Vec<f32> = if pattern.len() % 2 == 1 {
        pattern.iter().chain(pattern).copied().collect()
    } else {
        pattern.to_vec()
    };
    let period: f32 = even.iter().sum();
    if period <= 0.0 {
        return (vec![points.to_vec()], phase);
    }
    // Where in the pattern the line begins: which part, and how far into it.
    let mut part = 0;
    let mut left = phase.rem_euclid(period);
    while left >= even[part] {
        left -= even[part];
        part = (part + 1) % even.len();
    }
    let mut remaining = even[part] - left;
    let mut pieces: Vec<Vec<Pos2>> = Vec::new();
    let mut current: Vec<Pos2> = Vec::new();
    if part % 2 == 0 {
        current.push(points[0]);
    }
    let mut travelled = phase.rem_euclid(period);
    for pair in points.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        let length = start.distance(end);
        let mut along = 0.0;
        while length - along > remaining {
            along += remaining;
            travelled += remaining;
            let at = start + (end - start) * (along / length);
            if part % 2 == 0 {
                current.push(at);
                pieces.push(std::mem::take(&mut current));
            } else {
                current.push(at);
            }
            part = (part + 1) % even.len();
            remaining = even[part];
        }
        remaining -= length - along;
        travelled += length - along;
        if part % 2 == 0 {
            current.push(end);
        }
    }
    if part % 2 == 0 && current.len() > 1 {
        pieces.push(current);
    }
    (pieces, travelled.rem_euclid(period))
}

/// A fill between two courses of points at the same places across - a strip
/// of four-sided columns, its upper and lower edges smoothed over a pixel.
pub(crate) fn strip(top: &[Pos2], bottom: &[Pos2], colour: Color32) -> Shape {
    let mut mesh = Mesh::default();
    let clear = Color32::TRANSPARENT;
    let count = top.len().min(bottom.len());
    if count < 2 {
        return Shape::Noop;
    }
    for at in 0..count {
        let (upper, lower) = (top[at], bottom[at]);
        let tall = (lower.y - upper.y).max(0.0);
        // Under a pixel tall, the edges meet in the middle, at the share of
        // the colour the column covers.
        let (inner_top, inner_bottom, ink) = if tall >= 1.0 {
            (upper.y + 0.5, lower.y - 0.5, colour)
        } else {
            let middle = f32::midpoint(upper.y, lower.y);
            (middle, middle, share_of(colour, tall))
        };
        mesh.colored_vertex(pos2(upper.x, upper.y - 0.5), clear);
        mesh.colored_vertex(pos2(upper.x, inner_top), ink);
        mesh.colored_vertex(pos2(lower.x, inner_bottom), ink);
        mesh.colored_vertex(pos2(lower.x, lower.y + 0.5), clear);
    }
    for at in 0..count - 1 {
        #[expect(clippy::cast_possible_truncation, reason = "a few thousand vertices")]
        let (a, b) = ((at * 4) as u32, ((at + 1) * 4) as u32);
        for (one, other) in [(0, 1), (1, 2), (2, 3)] {
            mesh.add_triangle(a + one, a + other, b + other);
            mesh.add_triangle(a + one, b + other, b + one);
        }
    }
    Shape::mesh(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dashed_line_is_cut_as_a_canvas_cuts_it_and_goes_on_after_a_gap() {
        let line = [pos2(0.0, 0.0), pos2(20.0, 0.0)];
        let (pieces, phase) = dashed(&line, &[8.0, 3.0], 0.0);
        let spans: Vec<(f32, f32)> = pieces
            .iter()
            .map(|piece| (piece[0].x, piece[piece.len() - 1].x))
            .collect();
        assert_eq!(spans, [(0.0, 8.0), (11.0, 19.0)]);
        assert!((phase - 9.0).abs() < 1e-4);
        // Begun inside a gap, the first dash waits for its end.
        let (later, _) = dashed(&line, &[8.0, 3.0], 9.0);
        assert!((later[0][0].x - 2.0).abs() < 1e-4);
        // A dash round a corner is one piece through it.
        let corner = [pos2(0.0, 0.0), pos2(4.0, 0.0), pos2(4.0, 4.0)];
        let (bent, _) = dashed(&corner, &[8.0, 3.0], 0.0);
        assert_eq!(bent[0].len(), 3);
    }

    #[test]
    fn draws_the_fill_the_band_and_the_line_of_each_run_or_the_line_alone() {
        use crate::charts::spark::{Frame, Hour, sparkline};
        use crate::charts::testing::{context, frame};
        let moments: Vec<f64> = (0..10).map(|at| 1_700_000_000.0 + f64::from(at)).collect();
        let values: Vec<Option<f64>> = (0..10).map(|at| Some(40.0 + f64::from(at % 3))).collect();
        let card = Frame {
            width: 120.0,
            height: 28.0,
            pad: 2.5,
            points: 120.0,
        };
        let runs = sparkline(
            Hour {
                moments: &moments,
                values: &values,
                span: None,
                before: None,
            },
            10.0,
            card,
            None,
        );
        let ctx = context();
        let rect = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(120.0, 28.0));
        let filled = frame(&ctx, 0.0, vec![], |ui| {
            paint(
                ui.painter(),
                rect,
                &runs,
                card,
                Look::plain(Color32::RED, true),
            );
        });
        let alone = frame(&ctx, 0.1, vec![], |ui| {
            paint(
                ui.painter(),
                rect,
                &runs,
                card,
                Look::plain(Color32::RED, false),
            );
        });
        assert_eq!(filled.len(), 3);
        assert_eq!(alone.len(), 1);
    }
}
