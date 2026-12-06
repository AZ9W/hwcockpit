// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a drive has of its rated life behind it, and what that comes to
//! (F-034, ADR-0033).
//!
//! Three states, exactly one of which is ever true: the drive did not
//! answer and the reason is said; the drive counts its wear and the bar
//! draws it - the figure in whole per cent, where a maker's profile read it
//! the attribute it came from (ADR-0162), the bar with its ten divisions
//! and the marks from new to the end of the rating, how coarsely the
//! counter counts, and the projection where two counters make a third; the
//! drive answered and keeps no such counter, which is a sentence and not an
//! empty bar.
//!
//! Measured on 2026-10-31: the block 123.42 px
//! high - the label; the figure 2 px further down, 28.59 high; the bar 12
//! under it and 20 high; the marks 5 under the bar; the note -, and
//! 142.09 with the source; the projection's box 14 under it, padded 8 and
//! 12 behind its accent's 3 px, 69.89 high.
//!
//! The bar's fill and its divisions are cut at the inside of its rounded
//! edge: the fill's left end rounded, and
//! its right end too where it reaches the bar's (`inside_corner`).

use egui::epaint::{Mesh, Vertex};
use egui::{Color32, CornerRadius, Rect, Stroke, StrokeKind, Ui, pos2, vec2};

use super::rows::{self, BLOCK_GAP};
use crate::drives::Projection;
use crate::look::{self, Palette, SPACE, size};
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// The gap between the blocks of the wear's column (14 px).
pub(super) const WEAR_GAP: f32 = SPACE[6];

/// The bar: 20 px high, 12 px over it and 5 px under it.
const BAR: f32 = 20.0;
const BAR_ABOVE: f32 = SPACE[5];
const BAR_BELOW: f32 = 5.0;

/// The projection's box: its accent's edge, its padding above and beside.
const GUESS_EDGE: f32 = 3.0;
const GUESS_PAD_Y: f32 = SPACE[3];
const GUESS_PAD_X: f32 = SPACE[5];

/// The big figure's line, 1.1 times its size, and the projection's, 1.25.
fn big_line() -> f32 {
    (size::BIG * 1.1 * 64.0).floor() / 64.0
}

fn guess_line() -> f32 {
    (16.0_f32 * 1.25 * 64.0).floor() / 64.0
}

/// The sentence in place of the wear: `ink_dim`, in the body's
/// type, broken into the lines of its column. Says how tall it came out.
fn why(ui: &Ui, text: &str, x: f32, top: f32, width: f32, palette: &Palette) -> f32 {
    let lines = wrapped(
        ui.painter(),
        text,
        Face::Body,
        size::BODY,
        palette.ink_dim,
        width,
        0.0,
    );
    rows::paint_lines(ui.painter(), &lines, x, top, line_height(size::BODY))
}

/// Draws the block - or the sentence in its place - from `x` and `top`,
/// `width` wide; says how tall it came out, the projection's box included.
#[expect(
    clippy::too_many_arguments,
    reason = "the block's place and the four things it is handed"
)]
pub(super) fn show(
    ui: &Ui,
    x: f32,
    top: f32,
    width: f32,
    reason: Option<&str>,
    used: Option<f64>,
    source: Option<&str>,
    forecast: Option<Projection>,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    if let Some(reason) = reason {
        return why(ui, &words.drive_why(reason), x, top, width, palette);
    }
    let Some(used) = used else {
        return why(ui, words.drive_no_wear(), x, top, width, palette);
    };
    let painter = ui.painter();
    let caps = line_height(size::CAPS);
    rows::caps(painter, words.drive_used(), palette).paint_in_line(painter, pos2(x, top), caps);
    let mut y = top + caps + BLOCK_GAP + SPACE[0];
    // The figure, and what it is measured against on its baseline.
    let figure = Text::new(
        painter,
        &words.drive_used_percent(used),
        Face::Mono,
        size::BIG,
        0.0,
        palette.ink,
    );
    let of = Text::new(
        painter,
        words.drive_used_of(),
        Face::Body,
        size::DETAIL,
        0.0,
        palette.ink_dim,
    );
    let baseline = y + figure.baseline_in(big_line());
    figure.paint_on_baseline(painter, x, baseline);
    of.paint_on_baseline(painter, x + figure.width() + SPACE[2], baseline);
    y += big_line();
    if let Some(source) = source {
        y += BLOCK_GAP;
        y += rows::note(painter, source, x, y, width, palette);
    }
    y += BLOCK_GAP + BAR_ABOVE;
    life_bar(
        ui,
        Rect::from_min_size(pos2(x, y), vec2(width, BAR)),
        used,
        palette,
    );
    y += BAR + BAR_BELOW + BLOCK_GAP;
    // Where the bar begins, where it is half gone, and what its end means.
    let small = line_height(size::SMALL);
    let marks = [
        words.drive_bar_new(),
        words.drive_bar_mid(),
        words.drive_bar_end(),
    ]
    .map(|mark| {
        Text::new(
            painter,
            mark,
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        )
    });
    let [new, mid, end] = &marks;
    let free = width - new.width() - mid.width() - end.width();
    new.paint_in_line(painter, pos2(x, y), small);
    mid.paint_in_line(painter, pos2(x + new.width() + free / 2.0, y), small);
    end.paint_in_line(painter, pos2(x + width - end.width(), y), small);
    y += small + BLOCK_GAP;
    y += rows::note(painter, words.drive_used_step(), x, y, width, palette);
    if let Some(forecast) = forecast {
        y += WEAR_GAP;
        y += guess(ui, x, y, width, forecast, palette, words);
    }
    y - top
}

/// The bar of what is used up: an edge of `line` round the
/// sunken field, the share from the left in `SERIES[0]` turning towards the
/// colour of health, and ten divisions over it.
fn life_bar(ui: &Ui, bar: Rect, used: f64, palette: &Palette) {
    let painter = ui.painter();
    let bar = snapped(ui, bar);
    painter.rect_filled(bar, CornerRadius::same(4), palette.bg_sunken);
    let inner = bar.shrink(1.0);
    #[expect(clippy::cast_possible_truncation, reason = "a share of a bar")]
    let filled = inner.width() * (used.clamp(0.0, 100.0) / 100.0) as f32;
    if filled > 0.0 {
        let from = palette.series[0];
        let to = look::mix_oklab(palette.series[0], 0.6, palette.good);
        let fill = Rect::from_min_size(inner.min, vec2(filled, inner.height()));
        painter.add(gradient(fill, inner, from, to));
    }
    // A pixel of `line_soft` at the end of every tenth, where the
    // repeating gradient's hard stop falls on a pixel's centre; the last one
    // cut by the rounded corner it stands in.
    for tenth in 1..=10 {
        #[expect(clippy::cast_precision_loss, reason = "ten divisions")]
        let end = inner.width() * tenth as f32 / 10.0;
        let at = inner.min.x + (end - 1.5).ceil();
        let cut = inside_corner(inner, at + 0.5);
        painter.rect_filled(
            Rect::from_min_max(
                pos2(at, inner.min.y + cut),
                pos2(at + 1.0, inner.max.y - cut),
            ),
            CornerRadius::ZERO,
            // The divisions: `GrayText` in a contrast theme, over the use's
            // `CanvasText`.
            palette.secondary(palette.line_soft),
        );
    }
    painter.rect_stroke(
        bar,
        CornerRadius::same(4),
        Stroke::new(1.0, palette.line),
        StrokeKind::Inside,
    );
}

/// The corner's radius inside the bar's edge: its 4 px less the edge.
const INSIDE_RADIUS: f32 = 3.0;

/// How far the rounded corners of `inner` cut into its top and its foot at
/// `x`: nothing away from its ends.
fn inside_corner(inner: Rect, x: f32) -> f32 {
    let from_end = (x - inner.min.x).min(inner.max.x - x);
    if from_end >= INSIDE_RADIUS {
        return 0.0;
    }
    let off = INSIDE_RADIUS - from_end.max(0.0);
    INSIDE_RADIUS - (INSIDE_RADIUS * INSIDE_RADIUS - off * off).max(0.0).sqrt()
}

/// A rectangle filled from `from` at its left to `to` at its right, cut at
/// the rounded corners of `inner`: strips a quarter of a pixel wide where a
/// corner cuts it, one strip where none does.
fn gradient(rect: Rect, inner: Rect, from: Color32, to: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    let colour = |x: f32| {
        let share = if rect.width() > 0.0 {
            ((x - rect.min.x) / rect.width()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        // As the two ends' colours are blended across the mesh between them.
        from.lerp_to_gamma(to, share)
    };
    // Where the strips stand: the ends, and each quarter pixel inside a
    // corner's reach.
    let mut xs = Vec::new();
    let mut x = rect.min.x;
    loop {
        xs.push(x);
        if x >= rect.max.x {
            break;
        }
        let straight = inner.max.x - INSIDE_RADIUS;
        let next = if x - inner.min.x < INSIDE_RADIUS || x >= straight {
            x + 0.25
        } else {
            straight
        };
        x = next.min(rect.max.x);
    }
    for x in xs {
        let cut = inside_corner(inner, x);
        let index = u32::try_from(mesh.vertices.len()).unwrap_or(0);
        let colour = colour(x);
        mesh.vertices.push(Vertex {
            pos: pos2(x, rect.min.y + cut),
            uv: egui::epaint::WHITE_UV,
            color: colour,
        });
        mesh.vertices.push(Vertex {
            pos: pos2(x, rect.max.y - cut),
            uv: egui::epaint::WHITE_UV,
            color: colour,
        });
        if index >= 2 {
            mesh.indices
                .extend([index - 2, index - 1, index, index - 1, index + 1, index]);
        }
    }
    mesh
}

/// The projection's box: its heading, how long the drive lasts
/// at its rate, and where that comes from. Says how tall it came out.
fn guess(
    ui: &Ui,
    x: f32,
    top: f32,
    width: f32,
    forecast: Projection,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let painter = ui.painter();
    let left = x + GUESS_EDGE + GUESS_PAD_X;
    let inner = width - GUESS_EDGE - 2.0 * GUESS_PAD_X;
    let caps = line_height(size::CAPS);
    let note = rows::notes(
        painter,
        &words.drive_projection_why(forecast.behind, forecast.used, forecast.coarse),
        inner,
        palette,
    );
    let note_line = line_height(size::NOTE);
    #[expect(clippy::cast_precision_loss, reason = "a line or two")]
    let height =
        GUESS_PAD_Y + caps + 1.0 + guess_line() + 1.0 + note.len() as f32 * note_line + GUESS_PAD_Y;
    let field = snapped(ui, Rect::from_min_size(pos2(x, top), vec2(width, height)));
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the window's corner is a few points"
    )]
    let corner = look::RADIUS as u8;
    painter.rect_filled(
        field,
        CornerRadius {
            nw: 0,
            sw: 0,
            ne: corner,
            se: corner,
        },
        palette.bg_sunken,
    );
    painter.rect_filled(
        Rect::from_min_size(field.min, vec2(GUESS_EDGE, field.height())),
        CornerRadius::ZERO,
        palette.accent,
    );
    let mut y = top + GUESS_PAD_Y;
    rows::caps(painter, words.drive_projection(), palette).paint_in_line(
        painter,
        pos2(left, y),
        caps,
    );
    y += caps + 1.0;
    Text::new(
        painter,
        &words.drive_projected(forecast.hours),
        Face::Mono,
        16.0,
        0.0,
        palette.ink,
    )
    .paint_in_line(painter, pos2(left, y), guess_line());
    y += guess_line() + 1.0;
    rows::paint_lines(painter, &note, left, y, note_line);
    height
}

#[cfg(test)]
mod tests {
    //! The line that says where the wear's
    //! figure comes from stands between the figure and its bar where it is
    //! handed one, and is not there for a drive that counts its wear
    //! itself - measured as the room it takes.

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    /// Cut inside the bar's edge of 4 px: the fill and the
    /// last division cut by corners of 3 px, nothing away from the ends.
    #[test]
    fn the_fill_is_cut_at_the_inside_of_the_rounded_edge() {
        let inner = Rect::from_min_size(pos2(10.0, 0.0), vec2(200.0, 18.0));
        assert!(inside_corner(inner, 10.0) > 2.99);
        assert!(inside_corner(inner, 11.5) > 0.0);
        assert!(inside_corner(inner, 13.0).abs() < f32::EPSILON);
        assert!(inside_corner(inner, 100.0).abs() < f32::EPSILON);
        assert!(inside_corner(inner, 209.5) > 0.0);
        // A fill of a third: strips through the left corner, then one to its
        // square right end.
        let fill = Rect::from_min_size(inner.min, vec2(66.0, 18.0));
        let mesh = gradient(fill, inner, Color32::BLACK, Color32::WHITE);
        let xs: Vec<f32> = mesh
            .vertices
            .iter()
            .step_by(2)
            .map(|vertex| vertex.pos.x)
            .collect();
        assert_eq!(xs.first(), Some(&10.0));
        assert_eq!(xs.last(), Some(&76.0));
        assert_eq!(xs.len(), 14);
        assert!(mesh.vertices[0].pos.y > 2.99);
        assert!(
            mesh.vertices
                .last()
                .is_some_and(|last| (last.pos.y - 18.0).abs() < f32::EPSILON)
        );
    }

    fn tall(source: Option<&str>) -> f32 {
        let ctx = crate::charts::testing::context();
        let mut tall = 0.0;
        crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
            let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
            tall = show(
                ui,
                0.0,
                0.0,
                947.0,
                None,
                Some(8.0),
                source,
                None,
                &look::DARK,
                &*speech,
            );
        });
        tall
    }

    /// 123.42 px without the source, measured in the mock; the source a
    /// note's line and the gap more, 142.09.
    #[test]
    fn the_source_stands_under_the_figure_and_is_not_there_without_a_profile() {
        let plain = tall(None);
        assert!((plain - 123.42).abs() < 0.02, "{plain}");
        let sourced = tall(Some("laut Samsung-Profil · Attribut 177"));
        assert!((sourced - 142.09).abs() < 0.02, "{sourced}");
    }
}
