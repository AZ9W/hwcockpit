// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the cards of the page share (ADR-0275): an empty profile's offers
//! (`empty_profile.rs`), the curves of a profile (`curve_cards.rs`) and the
//! custom sensors (`custom_sensors.rs`) are one family, drawn alike.
//!
//! **The grid** ([`columns`]): cards at least 180 px wide, 8 px apart as the
//! overview's outputs, as many a row as fit up to the most the grid takes.
//!
//! **A card's frame** ([`frame`]): `bg_panel` edged in `line` and rounded as
//! a card, `bg_row_hot` under the pointer; the one accented - the setup's
//! recommended template - on a ground with a tenth of the accent, edged in
//! the accent, 2 px, as the chosen one is (decided on 2026-11-21) - in a
//! contrast theme on `Canvas`, edged in the accent's `CanvasText`, 2 px,
//! without the mark of a chosen one, which is `Highlight`; the one chosen
//! edged in the accent, 2 px, with the contrast theme's mark of a chosen one
//! inside; one that makes something open and dashed, without a ground; one
//! switched off at 45 % over the page, `GrayText` in a contrast theme.
//!
//! **A shape drawn small** ([`shape`]): the faint axis - its left edge and
//! its floor in `line` - and the course over it in the accent, 2 px as the
//! plot's line, level from the left edge to the first point and from the
//! last point to the right edge, as the plot draws a curve's ends; 20 to
//! 100 °C across, nought to the top of the duty's range up. Where the curve
//! stands now, a dot on it ([`dot`]).

use egui::{Color32, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, pos2};

use crate::charts::sparkline::polyline;
use crate::look::{self, Palette, mix_srgb};
use crate::pages::control::dashed_box;
use crate::shell::{radius, snapped};

/// A card's least width (180 px), and the gap between two cards, the
/// overview's outputs' (8 px).
pub(crate) const CARD_LEAST: f32 = 180.0;
pub(crate) const CARD_GAP: f32 = look::SPACE[3];

/// A card's padding (12 px) and the gap between its parts (6 px).
pub(crate) const CARD_PAD: f32 = look::SPACE[5];
pub(crate) const PART_GAP: f32 = look::SPACE[2];

/// How tall a card's shape is drawn (44 px), and the temperatures it
/// spans, 20 to 100 °C.
pub(crate) const SHAPE_HEIGHT: f32 = 44.0;
pub(crate) const SHAPE_FROM: f32 = 20.0;
pub(crate) const SHAPE_TO: f32 = 100.0;

/// The share of the accent in the accented card's ground, and under the
/// pointer: as its button was mixed, with less of the accent on a ground
/// this large, so that its line keeps its contrast (4.5:1 in both themes).
const ACCENTED: f32 = 0.1;
const ACCENTED_HOT: f32 = 0.16;

/// The chosen card's edge (2 px), which the accented one takes as well.
const CHOSEN_EDGE: f32 = 2.0;

/// How much of a card a switched-off one keeps, as a bar's button (45 %).
const OFF: f32 = 0.45;

/// The dot of where a curve stands now: 3.5 px across its middle, with a
/// ring of the card's ground round it so that it stands off the line.
const DOT: f32 = 3.5;
const DOT_HALO: f32 = 1.5;

/// How many cards a row `width` wide holds - `most` at the most, one at the
/// least - and how wide each is.
pub(crate) fn columns(width: f32, most: usize) -> (usize, f32) {
    let count = (1..=most.max(1))
        .rev()
        .find(|count| {
            #[expect(clippy::cast_precision_loss, reason = "a few cards a row")]
            let count = *count as f32;
            count * CARD_LEAST + (count - 1.0) * CARD_GAP <= width + 0.01
        })
        .unwrap_or(1);
    #[expect(clippy::cast_precision_loss, reason = "a few cards a row")]
    let shared = count as f32;
    (count, (width - (shared - 1.0) * CARD_GAP) / shared)
}

/// How a card is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one way a card is set apart, as the design names them"
)]
pub(crate) struct Look {
    /// Under the pointer.
    pub(crate) hot: bool,
    /// The setup's recommended template.
    pub(crate) accented: bool,
    /// The one chosen: on the workbench.
    pub(crate) chosen: bool,
    /// It makes something: open and dashed.
    pub(crate) open: bool,
    /// Switched off.
    pub(crate) off: bool,
}

/// A colour of a switched-off card: at 45 % over the page, `GrayText` in
/// a contrast theme, as a bar's button fades.
pub(crate) fn faded(off: bool, colour: Color32, palette: &Palette) -> Color32 {
    match (off, palette.forced) {
        (true, Some(system)) => system.gray_text,
        (true, None) => mix_srgb(colour, OFF, palette.bg),
        (false, _) => colour,
    }
}

/// Draws a card's ground and edge in `rect`, as it looks.
pub(crate) fn frame(ui: &Ui, rect: Rect, look: Look, palette: &Palette) {
    let painter = ui.painter();
    let hot = look.hot && !look.off;
    let (fill, edge) = if look.accented {
        (
            Some(palette.tint(
                mix_srgb(
                    palette.accent,
                    if hot { ACCENTED_HOT } else { ACCENTED },
                    palette.bg_panel,
                ),
                palette.bg_panel,
            )),
            palette.accent,
        )
    } else if look.open {
        (None, if hot { palette.accent } else { palette.line })
    } else if hot {
        (Some(palette.bg_row_hot), palette.line)
    } else {
        (Some(palette.bg_panel), palette.line)
    };
    let boxed = snapped(ui, rect);
    if let Some(fill) = fill {
        // A ground stays itself in a contrast theme.
        let fill = if palette.forced.is_some() {
            fill
        } else {
            faded(look.off, fill, palette)
        };
        painter.rect_filled(boxed, radius(look::RADIUS), fill);
    }
    let edge = faded(look.off, edge, palette);
    if look.open {
        dashed_box(painter, boxed, edge);
    } else if look.chosen {
        painter.rect_stroke(
            boxed,
            radius(look::RADIUS),
            Stroke::new(CHOSEN_EDGE, palette.mark(palette.accent)),
            StrokeKind::Inside,
        );
        // The contrast theme's mark of a chosen one, inside the edge.
        crate::shell::focus::chosen(painter, boxed.shrink(CHOSEN_EDGE), look::RADIUS, palette);
    } else if look.accented {
        // The chosen one's edge, so that the recommended card stands out on
        // a dark ground as its button did (decided on 2026-11-21): the
        // accent, which a contrast theme makes `CanvasText` - `Highlight`
        // there says chosen, and nothing on the empty profile is.
        painter.rect_stroke(
            boxed,
            radius(look::RADIUS),
            Stroke::new(CHOSEN_EDGE, edge),
            StrokeKind::Inside,
        );
    } else {
        painter.rect_stroke(
            boxed,
            radius(look::RADIUS),
            Stroke::new(1.0, edge),
            StrokeKind::Inside,
        );
    }
}

/// Where a temperature and a duty stand in a shape's `rect`, for a duty
/// axis up to `top`.
fn place(rect: Rect, top: f32, [celsius, duty]: [f32; 2]) -> Pos2 {
    let x = rect.min.x
        + ((celsius - SHAPE_FROM) / (SHAPE_TO - SHAPE_FROM)).clamp(0.0, 1.0) * rect.width();
    let y = rect.max.y - (duty / top.max(f32::EPSILON)).clamp(0.0, 1.0) * rect.height();
    pos2(x, y)
}

/// A shape's course across `rect`, its duty axis up to `top`: level from
/// the left edge to its first point, through its points, and level from
/// its last point to the right edge, as the plot draws a curve's ends.
pub(crate) fn course(points: &[[f32; 2]], top: f32, rect: Rect) -> Vec<Pos2> {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return Vec::new();
    };
    let mut course = vec![pos2(rect.min.x, place(rect, top, *first).y)];
    course.extend(points.iter().map(|point| place(rect, top, *point)));
    course.push(pos2(rect.max.x, place(rect, top, *last).y));
    course
}

/// A shape drawn small: the faint axis and the course over it in the
/// accent, its duty axis up to `top`.
pub(crate) fn shape(
    painter: &Painter,
    rect: Rect,
    points: &[[f32; 2]],
    top: f32,
    palette: &Palette,
) {
    axis(painter, rect, palette);
    polyline(
        painter,
        &course(points, top, rect),
        2.0,
        palette.mark(palette.accent),
        &[],
        0.0,
    );
}

/// The faint axis of a shape alone: its left edge and its floor in `line`.
pub(crate) fn axis(painter: &Painter, rect: Rect, palette: &Palette) {
    let axis = Stroke::new(1.0, palette.line);
    painter.line_segment([rect.left_top(), rect.left_bottom()], axis);
    painter.line_segment([rect.left_bottom(), rect.right_bottom()], axis);
}

/// Where a curve stands now, on its shape in `rect`: a dot in the full ink
/// with a ring of `ground` round it.
pub(crate) fn dot(
    painter: &Painter,
    rect: Rect,
    point: [f32; 2],
    top: f32,
    ground: Color32,
    palette: &Palette,
) {
    let at = place(rect, top, point);
    painter.circle_filled(at, DOT + DOT_HALO, ground);
    painter.circle_filled(at, DOT, palette.ink);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    /// Three cards a row where each is at least 180 px wide with 8 px
    /// between them, else two, else one - never more than the grid takes.
    #[test]
    fn a_row_holds_as_many_cards_as_fit_up_to_the_most() {
        assert_eq!(columns(556.0, 3).0, 3);
        assert_eq!(columns(555.0, 3).0, 2);
        assert_eq!(columns(368.0, 3).0, 2);
        assert_eq!(columns(367.0, 3).0, 1);
        assert_eq!(columns(120.0, 3).0, 1);
        assert_eq!(columns(1200.0, 2).0, 2);
        let (count, width) = columns(1200.0, 3);
        assert_eq!(count, 3);
        assert!((width - (1200.0 - 16.0) / 3.0).abs() < 0.01);
        let (count, width) = columns(475.33, 3);
        assert_eq!(count, 2);
        assert!((width - 233.67).abs() < 0.01);
    }

    /// The rectangles a card's frame of `look` paints on `palette`: each
    /// one's fill, and its edge's colour and width.
    fn painted(look: Look, palette: &Palette) -> Vec<(Color32, Color32, f32)> {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            frame(
                ui,
                Rect::from_min_size(pos2(20.0, 20.0), vec2(200.0, 120.0)),
                look,
                palette,
            );
        });
        output.textures_delta.clear();
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) => Some((rect.fill, rect.stroke.color, rect.stroke.width)),
                _ => None,
            })
            .collect()
    }

    /// The edges a frame paints: colour and width, where it has one.
    fn edges(look: Look, palette: &Palette) -> Vec<(Color32, f32)> {
        painted(look, palette)
            .into_iter()
            .filter(|(_, _, width)| *width > 0.0)
            .map(|(_, colour, width)| (colour, width))
            .collect()
    }

    /// The recommended template's card takes the chosen card's edge - the
    /// accent, 2 px - on its ground with a tenth of the accent, in both
    /// themes; in a contrast theme it is edged in `CanvasText`, 2 px, on
    /// `Canvas`, and only the chosen one carries `Highlight` (decided on
    /// 2026-11-21).
    #[test]
    fn the_accented_card_takes_the_chosen_card_s_edge_on_its_tinted_ground() {
        let accented = Look {
            accented: true,
            ..Look::default()
        };
        let chosen = Look {
            chosen: true,
            ..Look::default()
        };
        for palette in [&look::DARK, &look::LIGHT] {
            assert_eq!(edges(accented, palette), [(palette.accent, CHOSEN_EDGE)]);
            assert_eq!(edges(accented, palette), edges(chosen, palette));
            let ground = mix_srgb(palette.accent, ACCENTED, palette.bg_panel);
            assert!(
                painted(accented, palette)
                    .iter()
                    .any(|(fill, ..)| *fill == ground),
                "the tinted ground stays"
            );
            // Any other card keeps its edge of a pixel in `line`.
            assert_eq!(
                edges(Look::default(), palette),
                [(palette.line, 1.0)],
                "a plain card"
            );
        }
        for system in [look::CONTRAST_BLACK, look::CONTRAST_WHITE] {
            let forced = look::forced(system);
            assert_eq!(
                edges(accented, &forced),
                [(system.canvas_text, CHOSEN_EDGE)]
            );
            assert!(
                painted(accented, &forced)
                    .iter()
                    .all(|(fill, ..)| *fill == system.canvas || *fill == Color32::TRANSPARENT)
            );
            assert!(
                edges(chosen, &forced)
                    .iter()
                    .any(|(colour, _)| *colour == system.highlight)
            );
        }
    }

    /// A shape runs level from the left edge to its first point and from
    /// its last to the right edge; the top of its axis at the top, nought at
    /// the floor; a dot stands where its point does, held to the box.
    #[test]
    fn a_shape_runs_from_edge_to_edge_through_its_points() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(80.0, 50.0));
        let drawn = course(&[[30.0, 20.0], [60.0, 50.0], [100.0, 100.0]], 100.0, rect);
        assert_eq!(
            drawn,
            [
                pos2(0.0, 40.0),
                pos2(10.0, 40.0),
                pos2(40.0, 25.0),
                pos2(80.0, 0.0),
                pos2(80.0, 0.0),
            ]
        );
        assert_eq!(course(&[], 100.0, rect), Vec::<Pos2>::new());
        // An axis of revolutions up to 2000: 1000 rpm stands half way up.
        assert_eq!(place(rect, 2000.0, [60.0, 1000.0]), pos2(40.0, 25.0));
        // Past either end, at the edge.
        assert_eq!(place(rect, 100.0, [120.0, 150.0]), pos2(80.0, 0.0));
    }
}
