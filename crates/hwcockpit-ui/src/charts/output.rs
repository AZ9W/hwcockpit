// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An output's hour - its duty and the speed of its fan - as the control
//! page's row and the system state's held output draw it.
//!
//! The duty in the first slot with its fills, the speed in the second as a
//! line alone and dashed ([`SPEED_DASH`]). The bands of a held output lay
//! the two in lanes of their own, each with its swatch and unit, a base line
//! and a dotted line at half its scale, and the time once under both.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Painter, Rect, Stroke, pos2, vec2};

use super::history::min_span;
use super::spark::{Frame, Hour, Run, Scale, traced};
use super::sparkline::{self, Look};
use super::swatch;
use crate::look::{self, Palette, size};
use crate::shell::text::{Face, Text};
use crate::words::Words;

/// The box an output's hour is drawn in (`ROW_BOX`).
pub(crate) const ROW_BOX: Frame = Frame {
    width: 140.0,
    height: 28.0,
    pad: 2.5,
    points: 70.0,
};

/// The dash of the speed's line.
const SPEED_DASH: &[f32] = &[4.0, 3.0];

/// An output's hour, worked out (`Spark`).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Spark {
    /// The duty's runs, where the output has a duty sensor.
    pub(crate) duty: Option<Vec<Run>>,
    /// The speed's, where it is paired with a tachometer.
    pub(crate) speed: Option<Vec<Run>>,
    /// How long the longer of the two records is, in seconds.
    pub(crate) span: f64,
}

/// An output's hour from its two records: the duty stands on
/// nought against a hundred, the speed on nought.
pub(crate) fn spark_of(duty: Option<Hour<'_>>, speed: Option<Hour<'_>>) -> Spark {
    let duty = duty.map(|hour| {
        traced(
            hour,
            min_span("load"),
            ROW_BOX,
            Some(Scale {
                from: 0.0,
                to: Some(100.0),
            }),
        )
    });
    let speed = speed.map(|hour| {
        traced(
            hour,
            min_span("speed"),
            ROW_BOX,
            Some(Scale {
                from: 0.0,
                to: None,
            }),
        )
    });
    Spark {
        span: duty
            .as_ref()
            .map_or(0.0, |trace| trace.span)
            .max(speed.as_ref().map_or(0.0, |trace| trace.span)),
        duty: duty.map(|trace| trace.runs),
        speed: speed.map(|trace| trace.runs),
    }
}

/// Where the dotted line at half the scale stands, in per cent of the box's
/// height from its top.
pub(crate) fn half_scale_at(frame: Frame) -> f64 {
    (f64::midpoint(frame.height, frame.pad) / frame.height) * 100.0
}

/// An output's hour on the control page's row: both
/// courses over one another in a box 28 high.
pub(crate) fn paint_spark(painter: &Painter, rect: Rect, spark: &Spark, palette: &Palette) {
    if let Some(duty) = &spark.duty {
        sparkline::paint(
            painter,
            rect,
            duty,
            ROW_BOX,
            Look::plain(palette.series[0], true),
        );
    }
    if let Some(speed) = &spark.speed {
        sparkline::paint(
            painter,
            rect,
            speed,
            ROW_BOX,
            Look {
                dash: SPEED_DASH,
                ..Look::plain(palette.series[1], false)
            },
        );
    }
}

/// A held output's two bands in `rect`, the column of a wide card's body
/// beside its figures.
///
/// **Laid out as the card's body lays it out**: the column spans the body's
/// two rows, so the lanes take the first row - `row_one`, as high
/// as the bow and the figures beside them - and the time stands in the
/// second, 2 px under it, as tall as its line. In the lanes two
/// tracks of one share each 4 px apart, or three of one, two and one
/// 2 px apart with the speed alone in the middle; a column of keys as
/// wide as the widest key, 6 px before the courses; the time under
/// the courses alone. A band whose hour has no line draws nothing, its key
/// neither; the time is not drawn where neither band is.
#[expect(
    clippy::too_many_lines,
    reason = "the two lanes and the time under them, in their order"
)]
pub(crate) fn paint_bands(
    painter: &Painter,
    rect: Rect,
    row_one: f32,
    spark: &Spark,
    palette: &Palette,
    words: &dyn Words,
) {
    let times_line = (size::CAPS * 1.2 * 64.0).floor() / 64.0;
    let lanes = Rect::from_min_size(rect.min, vec2(rect.width(), row_one));
    // The picture with its units is hidden from a screen reader, which has
    // the readings beside it in figures;
    // the time under it is read.
    crate::shell::access::hidden_on(painter, lanes);
    let mut bands: Vec<(&Vec<Run>, usize, &'static str, &'static [f32])> = Vec::new();
    if let Some(duty) = spark.duty.as_ref().filter(|runs| !runs.is_empty()) {
        bands.push((duty, 1, "load", &[]));
    }
    if let Some(speed) = spark.speed.as_ref().filter(|runs| !runs.is_empty()) {
        bands.push((speed, 2, "speed", SPEED_DASH));
    }
    let alone = spark.duty.is_none();
    // The tracks: one and one, or one, two and one with the speed between.
    let (gap, tracks): (f32, &[f32]) = if alone {
        (look::SPACE[0], &[1.0, 2.0, 1.0])
    } else {
        (look::SPACE[1], &[1.0, 1.0])
    };
    #[expect(clippy::cast_precision_loss, reason = "three tracks at most")]
    let share = (lanes.height() - gap * (tracks.len() - 1) as f32) / tracks.iter().sum::<f32>();
    let track = |row: usize| -> (f32, f32) {
        let top: f32 = tracks[..row].iter().map(|each| each * share + gap).sum();
        (lanes.min.y + top, tracks[row] * share)
    };
    let keys: Vec<Text> = bands
        .iter()
        .map(|(_, _, kind, _)| {
            Text::new(
                painter,
                &words.unit(kind, None),
                Face::Body,
                size::CAPS,
                0.0,
                palette.ink_dim,
            )
        })
        .collect();
    let key_wide = keys
        .iter()
        .map(|key| swatch::WIDE + look::SPACE[1] + key.width())
        .fold(0.0, f32::max);
    let course_left = lanes.min.x + key_wide + look::SPACE[2];
    for ((runs, slot, _, dash), key) in bands.iter().zip(keys) {
        // The duty in the first track, the speed in the second.
        let row = usize::from(alone || *slot == 2);
        let (top, high) = track(row);
        let band = Rect::from_min_max(pos2(course_left, top), pos2(lanes.max.x, top + high));
        let middle = band.center().y;
        swatch::paint_dashed(
            painter,
            pos2(lanes.min.x, middle - swatch::HIGH / 2.0),
            palette.series[slot - 1],
            if dash.is_empty() {
                super::paint::dash_of(*slot)
            } else {
                dash
            },
        );
        // The key's line is its size, its letters centred
        // in the lane with it.
        key.paint_on_baseline(
            painter,
            lanes.min.x + swatch::WIDE + look::SPACE[1],
            middle - size::CAPS / 2.0 + key.baseline_in(size::CAPS),
        );
        // The base line on the band's foot and the dotted line at half the
        // scale, under the course.
        painter.hline(
            band.x_range(),
            band.max.y,
            // The base line: a line of a scale, `GrayText` in a contrast
            // theme.
            Stroke::new(1.0, palette.secondary(palette.line_strong)),
        );
        #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
        let half = band.min.y + band.height() * (half_scale_at(ROW_BOX) / 100.0) as f32;
        let mut x = band.min.x;
        while x < band.max.x {
            painter.rect_filled(
                Rect::from_min_size(pos2(x, half - 0.5), vec2(1.0, 1.0)),
                0.0,
                // The line at half the scale, likewise.
                palette.secondary(palette.rule),
            );
            x += 2.0;
        }
        sparkline::paint(
            painter,
            band,
            runs,
            ROW_BOX,
            Look {
                dash,
                ..Look::plain(palette.series[slot - 1], false)
            },
        );
    }
    if !bands.is_empty() {
        let top = lanes.max.y + look::SPACE[0];
        let began = Text::new(
            painter,
            &words.hour_began(spark.span),
            Face::Body,
            size::CAPS,
            0.0,
            palette.ink_faint,
        );
        let baseline = top + began.baseline_in(times_line);
        began.paint_on_baseline(painter, course_left, baseline);
        let now = Text::new(
            painter,
            words.hour_now(),
            Face::Body,
            size::CAPS,
            0.0,
            palette.ink_faint,
        );
        now.paint_on_baseline(painter, rect.max.x - now.width(), baseline);
    }
}

#[cfg(test)]
mod tests {
    //! What the row's hour and the held output's bands draw.

    use super::*;
    use crate::charts::testing::{context, frame};
    use crate::look::DARK;
    use crate::words::{Speech, locale::Locale};

    fn hour() -> (Vec<f64>, Vec<Option<f64>>) {
        let moments: Vec<f64> = (0..60).map(|at| 1_700_000_000.0 + f64::from(at)).collect();
        let values: Vec<Option<f64>> = (0..60).map(|at| Some(30.0 + f64::from(at % 5))).collect();
        (moments, values)
    }

    #[test]
    fn the_duty_stands_on_nought_against_a_hundred_and_the_speed_on_nought() {
        let (moments, values) = hour();
        let one = || Hour {
            moments: &moments,
            values: &values,
            span: None,
            before: None,
        };
        let both = spark_of(Some(one()), Some(one()));
        assert!((both.span - 59.0).abs() < f64::EPSILON);
        let duty = &both.duty.expect("a duty")[0];
        assert!(
            duty.line.iter().all(|(_, y)| *y > 14.0),
            "a duty of a third"
        );
        let alone = spark_of(None, Some(one()));
        assert!(alone.duty.is_none() && alone.speed.is_some());
        assert!((half_scale_at(ROW_BOX) - f64::midpoint(28.0, 2.5) / 28.0 * 100.0).abs() < 1e-9);
    }

    #[test]
    fn draws_the_duty_with_its_fills_and_the_speed_as_a_line_alone() {
        let (moments, values) = hour();
        let one = || Hour {
            moments: &moments,
            values: &values,
            span: None,
            before: None,
        };
        let spark = spark_of(Some(one()), Some(one()));
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let ctx = context();
        let row = frame(&ctx, 0.0, vec![], |ui| {
            paint_spark(
                ui.painter(),
                Rect::from_min_size(pos2(0.0, 0.0), vec2(140.0, 28.0)),
                &spark,
                &DARK,
            );
        });
        let bands = frame(&ctx, 0.1, vec![], |ui| {
            paint_bands(
                ui.painter(),
                Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 60.0)),
                44.0,
                &spark,
                &DARK,
                &*speech,
            );
        });
        assert!(row.len() >= 3);
        assert!(bands.len() > row.len());
    }

    /// An hour of `count` readings a second apart, each `value`.
    fn flat(count: u32, value: f64) -> (Vec<f64>, Vec<Option<f64>>) {
        (
            (0..count)
                .map(|at| 1_700_000_000.0 + f64::from(at))
                .collect(),
            vec![Some(value); count as usize],
        )
    }

    /// An hour of thirty readings a second apart, climbing from `from`.
    fn climbing(from: f64) -> (Vec<f64>, Vec<Option<f64>>) {
        (
            (0..30).map(|at| 1_700_000_000.0 + f64::from(at)).collect(),
            (0..30).map(|at| Some(from + f64::from(at))).collect(),
        )
    }

    fn of((moments, values): &(Vec<f64>, Vec<Option<f64>>)) -> Hour<'_> {
        Hour {
            moments,
            values,
            span: None,
            before: None,
        }
    }

    /// Every `y` of the first run's line.
    fn heights(runs: Option<&Vec<Run>>) -> Vec<f64> {
        runs.and_then(|runs| runs.first())
            .map(|run| run.line.iter().map(|(_, y)| *y).collect())
            .unwrap_or_default()
    }

    #[test]
    fn draws_the_duty_on_a_scale_of_nought_to_a_hundred_so_fifty_lies_in_the_middle() {
        // The box is 28 high with 2.5 kept clear at the top: fifty per cent
        // is half of the 25.5 under it, 12.75 above the foot - to the tenth
        // the points are written in.
        let duty = flat(30, 50.0);
        let ys = heights(spark_of(Some(of(&duty)), None).duty.as_ref());
        assert_ne!(ys.len(), 0);
        for y in ys {
            assert!((y - (28.0 - 12.75)).abs() <= 0.1, "{y}");
        }
    }

    #[test]
    fn says_how_long_the_longer_of_its_two_records_is() {
        // Thirty readings a second apart are 29 seconds; the speed's 60 the
        // longer.
        let (duty, speed) = (flat(30, 45.0), flat(60, 900.0));
        assert!((spark_of(Some(of(&duty)), Some(of(&speed))).span - 59.0).abs() < f64::EPSILON);
        assert!((spark_of(Some(of(&duty)), None).span - 29.0).abs() < f64::EPSILON);
        assert!(spark_of(None, None).span.abs() < f64::EPSILON);
    }

    #[test]
    fn puts_half_of_either_scale_where_a_duty_of_fifty_is_drawn() {
        // The dotted line of a band (ADR-0169) and the line of an hour at
        // half its scale are one height: 15.25 of the box's 28, from the top.
        let at = half_scale_at(ROW_BOX) / 100.0 * ROW_BOX.height;
        assert!((at - 15.25).abs() < 1e-5);
        let duty = flat(30, 50.0);
        for y in heights(spark_of(Some(of(&duty)), None).duty.as_ref()) {
            assert!((y - at).abs() <= 0.1, "{y}");
        }
        // And the speed's, whose upper end is the hour's highest: half of it.
        let speed = (
            (0..30)
                .map(|at| 1_700_000_000.0 + f64::from(at))
                .collect::<Vec<_>>(),
            (0..30)
                .map(|at| Some(if at < 15 { 1000.0 } else { 2000.0 }))
                .collect::<Vec<_>>(),
        );
        let fan = heights(spark_of(None, Some(of(&speed))).speed.as_ref());
        assert!((fan[0] - at).abs() <= 0.1, "{}", fan[0]);
    }

    /// The speed is a line alone, with no
    /// shape for a fill - the fills are the meshes of `sparkline::strip`.
    #[test]
    fn draws_the_speed_as_a_line_alone_with_no_shape_for_a_fill() {
        let speed = climbing(900.0);
        let spark = spark_of(None, Some(of(&speed)));
        let ctx = context();
        let row = frame(&ctx, 0.0, vec![], |ui| {
            paint_spark(
                ui.painter(),
                Rect::from_min_size(pos2(0.0, 0.0), vec2(140.0, 28.0)),
                &spark,
                &DARK,
            );
        });
        assert_ne!(row.len(), 0);
        assert!(
            row.iter()
                .all(|shape| !matches!(shape.shape, egui::Shape::Mesh(_))),
            "{row:?}"
        );
        // The duty, by contrast, has both its fills.
        let duty = climbing(40.0);
        let filled = spark_of(Some(of(&duty)), None);
        let row = frame(&ctx, 0.1, vec![], |ui| {
            paint_spark(
                ui.painter(),
                Rect::from_min_size(pos2(0.0, 0.0), vec2(140.0, 28.0)),
                &filled,
                &DARK,
            );
        });
        assert_eq!(
            row.iter()
                .filter(|shape| matches!(shape.shape, egui::Shape::Mesh(_)))
                .count(),
            2
        );
    }

    /// The two bands of a held output, a duty climbing from 40 and a speed
    /// from 900, drawn in a column 300 wide with lanes 44 high: what was
    /// painted and what a screen reader is told.
    fn bands_of(
        spark: &Spark,
    ) -> (
        Vec<egui::epaint::ClippedShape>,
        egui_kittest::kittest::State,
    ) {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let ctx = context();
        crate::charts::testing::told(&ctx, 0.0, vec![], |ui| {
            paint_bands(
                ui.painter(),
                Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 60.0)),
                44.0,
                spark,
                &DARK,
                &*speech,
            );
        })
    }

    fn both() -> Spark {
        let (duty, speed) = (climbing(40.0), climbing(900.0));
        spark_of(Some(of(&duty)), Some(of(&speed)))
    }

    /// Where the text that says `words` was painted.
    fn painted(shapes: &[egui::epaint::ClippedShape], words: &str) -> Vec<Rect> {
        crate::charts::testing::texts(shapes)
            .into_iter()
            .filter(|(text, _)| text == words)
            .map(|(_, rect)| rect)
            .collect()
    }

    #[test]
    fn draws_the_duty_above_and_the_speed_below_each_with_its_unit() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        assert_eq!(speech.unit("load", None), "%");
        assert_eq!(speech.unit("speed", None), "rpm");
        let (shapes, _) = bands_of(&both());
        let duty = painted(&shapes, "%");
        let speed = painted(&shapes, "rpm");
        assert_eq!((duty.len(), speed.len()), (1, 1));
        assert!(duty[0].max.y <= speed[0].min.y, "{duty:?} over {speed:?}");
    }

    #[test]
    fn labels_each_band_as_a_legend_does_a_swatch_of_its_line_then_its_unit() {
        let (shapes, _) = bands_of(&both());
        for (unit, slot) in [("%", 0), ("rpm", 1)] {
            let key = painted(&shapes, unit)[0];
            // The legend's swatch first, in the line's series, level with
            // the unit and before it.
            let swatch: Vec<Rect> = shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect) if rect.fill == DARK.series[slot] => Some(rect.rect),
                    _ => None,
                })
                .collect();
            assert!(!swatch.is_empty(), "{unit}");
            for dash in &swatch {
                assert!(dash.max.x <= key.min.x, "{unit}: {dash:?} before {key:?}");
                assert!(
                    dash.center().y > key.min.y && dash.center().y < key.max.y,
                    "{unit}"
                );
            }
            // The speed's swatch is dashed as its line is; the duty's solid.
            assert_eq!(swatch.len() > 1, slot == 1, "{unit}: {swatch:?}");
        }
    }

    #[test]
    fn draws_both_as_lines_alone_the_duty_solid_and_the_speed_dashed() {
        let (shapes, _) = bands_of(&both());
        // No fill: nothing of `sparkline::strip`'s meshes.
        assert!(
            shapes
                .iter()
                .all(|shape| !matches!(shape.shape, egui::Shape::Mesh(_)))
        );
        let of_colour = |colour: egui::Color32| -> Vec<&egui::Shape> {
            shapes
                .iter()
                .map(|shape| &shape.shape)
                .filter(|shape| match shape {
                    egui::Shape::Path(path) => {
                        path.stroke.color == egui::epaint::ColorMode::Solid(colour)
                    }
                    egui::Shape::LineSegment { stroke, .. } => stroke.color == colour,
                    _ => false,
                })
                .collect()
        };
        // The duty one line, unbroken; the speed cut into its dashes.
        assert_eq!(of_colour(DARK.series[0]).len(), 1);
        assert!(of_colour(DARK.series[1]).len() > 1);
    }

    #[test]
    fn says_the_time_once_under_both_and_hides_the_picture_with_its_units() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let (shapes, tree) = bands_of(&both());
        let began = speech.hour_began(29.0);
        assert_eq!(painted(&shapes, &began).len(), 1);
        assert_eq!(painted(&shapes, speech.hour_now()).len(), 1);
        let read: Vec<String> = crate::charts::testing::read(&tree)
            .into_iter()
            .map(|(_, said, _)| said)
            .collect();
        assert_eq!(
            read.iter()
                .filter(|said| ["%", "rpm"].contains(&said.as_str()))
                .count(),
            0,
            "{read:?}"
        );
        assert_eq!(read, [began.as_str(), speech.hour_now()]);
    }

    #[test]
    fn draws_no_band_and_keeps_the_time_out_of_sight_while_the_record_has_no_line() {
        let empty: (Vec<f64>, Vec<Option<f64>>) = (Vec::new(), Vec::new());
        let spark = spark_of(Some(of(&empty)), Some(of(&empty)));
        let (shapes, _) = bands_of(&spark);
        assert!(shapes.is_empty(), "{shapes:?}");
    }
}
