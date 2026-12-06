// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Speed over duty, as a calibration measures it (F-055), for the setup's
//! step and the calibration's dialog alike.
//!
//! Two passes, drawn apart: down from full duty until the fan stops, solid
//! in the first series, then up from the standstill until it starts again,
//! dashed in the second. Once a run is done, what was stored as well: the
//! two thresholds as dashed lines with their names facing away from each
//! other, the range between them shaded - the fan's hysteresis -, and the
//! stored table as a broad line in the third series under the measured
//! ones, named at its top end. The surface is laid out at 600 by 230 and
//! scaled to the width it is given, its type with it. Under it the folded
//! table of the points, opened and closed by a press on its summary or
//! Enter on it.
//!
//! Each mark says its duty and its speed in its caption
//! ([`crate::components::tip::Tips::show_title`]), within 10 units of its
//! middle, and its ring is drawn in the ink under the pointer.
//!
//! To a screen reader (`shell/access.rs`) the drawing is a picture named by
//! its `summary` - the passes counted and what was stored -, and the
//! table's summary opens and closes it as a disclosure.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Color32, Id, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use hwcockpit_config::Calibration;

use crate::components::tip::Tips;

use crate::calibration::{Measured, Pass};
use crate::look::{self, Palette, SPACE, size};
use crate::shell::access::Told;
use crate::shell::focus::{Focus, Ring};
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;

/// The drawing area, in user units (`WIDTH` … `BOTTOM`).
const WIDTH: f32 = 600.0;
const HEIGHT: f32 = 230.0;
const LEFT: f32 = 48.0;
const RIGHT: f32 = 16.0;
const TOP: f32 = 20.0;
const BOTTOM: f32 = 34.0;
const INNER_W: f32 = WIDTH - LEFT - RIGHT;
const INNER_H: f32 = HEIGHT - TOP - BOTTOM;

/// Quarters of the duty (`DUTY_TICKS`), roughly four steps of speed, the
/// readable steps, the reach before anything is measured, a mark's radius,
/// one character of the label's face.
const DUTY_TICKS: [f32; 5] = [0.0, 25.0, 50.0, 75.0, 100.0];
const RPM_STEPS: f32 = 4.0;
const READABLE: [f32; 5] = [1.0, 2.0, 2.5, 5.0, 10.0];
const FALLBACK_RPM: f32 = 2000.0;
const DOT: f32 = 4.5;
const GLYPH: f32 = 6.0;

/// The broad stored line: 7 wide, at 40 %.
const STORED_WIDTH: f32 = 7.0;
const STORED_SHARE: f32 = 0.4;

/// A table cell's padding: 2 px above and below, 12 px at its right.
const CELL_Y: f32 = SPACE[0];
const CELL_RIGHT: f32 = SPACE[5];

/// What a plot shows: the points so far, the duty of now while a run is
/// under way, and what was stored once it is done.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Plot<'a> {
    pub(crate) points: &'a [Measured],
    pub(crate) duty: Option<f64>,
    pub(crate) result: Option<&'a Calibration>,
}

/// A stored speed, in the plot's numbers.
#[expect(clippy::cast_precision_loss, reason = "a speed of a few thousand")]
fn speed(rpm: u32) -> f32 {
    rpm as f32
}

/// The speed axis: a readable step, and a top strictly above the fastest
/// point, what was stored included.
fn speed_axis(plot: &Plot<'_>) -> (f32, Vec<f32>) {
    #[expect(clippy::cast_possible_truncation, reason = "a speed")]
    let mut highest = plot
        .points
        .iter()
        .map(|point| point.rpm as f32)
        .fold(0.0, f32::max);
    if let Some(result) = plot.result {
        highest = highest.max(speed(result.rpm_max));
        for (_, rpm) in &result.table {
            highest = highest.max(speed(*rpm));
        }
    }
    if highest <= 0.0 {
        highest = FALLBACK_RPM - 1.0;
    }
    let exact = highest / RPM_STEPS;
    let magnitude = 10f32.powf(exact.log10().floor());
    let step = READABLE
        .iter()
        .find(|factor| *factor * magnitude >= exact)
        .copied()
        .unwrap_or(10.0)
        * magnitude;
    let top = ((highest + 1.0) / step).ceil() * step;
    let mut ticks = Vec::new();
    let mut value = 0.0;
    while value <= top + step / 1000.0 {
        ticks.push(value.round());
        value += step;
    }
    (top, ticks)
}

/// Whether the table of points under the plot `id` is opened.
fn opened(ui: &Ui, id: Id) -> bool {
    ui.data(|data| data.get_temp::<bool>(id.with("opened")))
        .unwrap_or(false)
}

/// Opens the table of points under the plot `id`, as a press on its summary
/// opens it (the pictures').
#[cfg(test)]
#[cfg(feature = "mock")]
pub(crate) fn open(ctx: &egui::Context, id: Id) {
    ctx.data_mut(|data| data.insert_temp(id.with("opened"), true));
}

/// The table's rows as they are written: the duty, the speed, the pass.
fn rows(points: &[Measured], words: &dyn Words) -> Vec<[String; 3]> {
    points
        .iter()
        .map(|point| {
            [
                format!("{:.0} {}", point.duty.round(), words.si_percent()),
                format!("{:.0} {}", point.rpm.round(), words.si_rpm()),
                if point.pass == Pass::Down {
                    words.pass_down()
                } else {
                    words.pass_up()
                }
                .to_owned(),
            ]
        })
        .collect()
}

/// How far from a mark's middle the pointer finds it, in the plot's units
/// (`HIT`).
const HIT: f32 = 10.0;

/// A table row's height: a line of `size::TEXT` in its padding.
fn row_height() -> f32 {
    line_height(size::TEXT) + 2.0 * CELL_Y
}

/// How tall the plot `id` stands at `width`: the legend, the surface, and
/// the folded table where there are points - opened, with its rows.
pub(crate) fn height(ui: &Ui, id: Id, width: f32, plot: &Plot<'_>) -> f32 {
    let scale = width / WIDTH;
    let legend = line_height(size::SMALL) + SPACE[1];
    let table = if plot.points.is_empty() {
        0.0
    } else if opened(ui, id) {
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let rows = (plot.points.len() + 1) as f32 * row_height();
        SPACE[2] + line_height(size::TEXT) + SPACE[2] + rows
    } else {
        SPACE[2] + line_height(size::TEXT)
    };
    legend + HEIGHT * scale + table
}

/// One polyline's swatch in the legend, 16 px wide, its middle at `y`.
fn swatch(ui: &Ui, x: f32, y: f32, which: usize, palette: &Palette) {
    let painter = ui.painter();
    match which {
        0 => {
            painter.line_segment(
                [pos2(x, y), pos2(x + 16.0, y)],
                Stroke::new(2.0, palette.series[0]),
            );
        }
        1 => {
            painter.extend(Shape::dashed_line(
                &[pos2(x, y), pos2(x + 16.0, y)],
                Stroke::new(2.0, palette.series[1]),
                4.0,
                2.0,
            ));
        }
        _ => {
            // `.swatch.stored`: 7 px high, rounded by 4, at 40 %.
            painter.rect_filled(
                Rect::from_min_size(pos2(x, y - 3.5), vec2(16.0, 7.0)),
                crate::shell::radius(4.0),
                look::mix_srgb(palette.series[2], STORED_SHARE, palette.bg_panel),
            );
        }
    }
}

/// Draws the plot `id` from `at`, `width` wide; a press on the table's
/// summary, or Enter on it, opens or closes the table.
#[expect(clippy::too_many_lines, reason = "the chart's layers in their order")]
#[expect(
    clippy::too_many_arguments,
    reason = "the place, what it shows, its look and the keyboard"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    at: Pos2,
    width: f32,
    plot: &Plot<'_>,
    palette: &Palette,
    words: &dyn Words,
    focus: &mut Focus,
    tips: &mut Tips,
) {
    let painter = ui.painter();
    let scale = width / WIDTH;
    let points = plot.points;
    // The legend: always both passes, and what was stored once it is.
    let small = line_height(size::SMALL);
    let mut x = at.x;
    let mut legend = vec![(words.pass_down(), 0), (words.pass_up(), 1)];
    if plot.result.is_some() {
        legend.push((words.characteristic(), 2));
    }
    for (word, which) in legend {
        swatch(ui, x, at.y + small / 2.0, which, palette);
        x += 16.0 + SPACE[2];
        let text = Text::new(painter, word, Face::Body, size::SMALL, 0.0, palette.ink_dim);
        text.paint_in_line(painter, pos2(x, at.y), small);
        x += text.width() + SPACE[6];
    }
    let surface = at.y + small + SPACE[1];
    // The drawing is a picture named by what it shows, its summary: its
    // passes counted and what was stored; its
    // ticks and marks are not read one by one.
    let down = points
        .iter()
        .filter(|point| point.pass == Pass::Down)
        .count();
    let mut summary = format!(
        "{}. {} {}, {} {}.",
        words.calibration_plot(),
        words.measured_points(down),
        words.pass_down(),
        words.measured_points(points.len() - down),
        words.pass_up()
    );
    if let Some(result) = plot.result {
        summary.push(' ');
        summary.push_str(&words.calibrated_why(
            f64::from(result.start),
            f64::from(result.stop),
            result.rpm_min,
            result.rpm_max,
        ));
        summary.push('.');
    }
    Told::new(egui::Role::Image).named(&summary).at(
        ui,
        id.with("picture"),
        Rect::from_min_size(pos2(at.x, surface), vec2(width, HEIGHT * scale)),
    );
    let (top, ticks) = speed_axis(plot);
    let x_of = |percent: f32| at.x + (LEFT + percent.clamp(0.0, 100.0) / 100.0 * INNER_W) * scale;
    let y_of = |rpm: f32| surface + (TOP + INNER_H - rpm.max(0.0) / top * INNER_H) * scale;
    let caps = size::CAPS * scale;
    let tick = |text: &str, x: f32, baseline: f32, anchor: f32| {
        let laid = Text::new(painter, text, Face::Mono, caps, 0.0, palette.ink_faint);
        laid.paint_on_baseline(painter, x - laid.width() * anchor, baseline);
    };
    // The range in which the fan's answer depends on where it came from,
    // and the two thresholds that bound it, in user units (`thresholds`).
    let thresholds = plot.result.map(|result| {
        let low = result.stop.min(result.start);
        let high = result.stop.max(result.start);
        let stop = LEFT + low.clamp(0.0, 100.0) / 100.0 * INNER_W;
        let start = LEFT + high.clamp(0.0, 100.0) / 100.0 * INNER_W;
        #[expect(clippy::cast_precision_loss, reason = "a short word")]
        let room_left = stop - 5.0 - words.stops_at().chars().count() as f32 * GLYPH >= LEFT;
        let stop_text = if room_left {
            (stop - 5.0, TOP + 10.0, 1.0)
        } else {
            (stop + 5.0, TOP + 24.0, 0.0)
        };
        (stop, start, stop_text, (start + 5.0, TOP + 10.0, 0.0))
    });
    if let Some((stop, start, _, _)) = thresholds {
        painter.rect_filled(
            Rect::from_min_max(
                pos2(at.x + stop * scale, surface + TOP * scale),
                pos2(at.x + start * scale, surface + (TOP + INNER_H) * scale),
            ),
            egui::CornerRadius::ZERO,
            palette.ink_faint.gamma_multiply(0.07),
        );
    }
    for rpm in &ticks {
        painter.line_segment(
            [pos2(x_of(0.0), y_of(*rpm)), pos2(x_of(100.0), y_of(*rpm))],
            Stroke::new(1.0, palette.line_soft),
        );
        tick(
            &format!("{rpm:.0}"),
            at.x + (LEFT - 8.0) * scale,
            y_of(*rpm) + 3.5 * scale,
            1.0,
        );
    }
    for percent in DUTY_TICKS {
        painter.line_segment(
            [
                pos2(x_of(percent), y_of(top)),
                pos2(x_of(percent), y_of(0.0)),
            ],
            Stroke::new(1.0, palette.line_soft),
        );
        tick(
            &format!("{percent:.0}"),
            x_of(percent),
            surface + (HEIGHT - 16.0) * scale,
            0.5,
        );
    }
    painter.line_segment(
        [pos2(x_of(0.0), y_of(0.0)), pos2(x_of(100.0), y_of(0.0))],
        Stroke::new(1.0, palette.line_strong),
    );
    tick(
        words.si_rpm(),
        at.x + (LEFT - 8.0) * scale,
        surface + (TOP - 8.0) * scale,
        1.0,
    );
    tick(
        &format!("{} ({})", words.output_duty(), words.si_percent()),
        at.x + (LEFT + INNER_W) * scale,
        surface + (HEIGHT - 3.0) * scale,
        1.0,
    );
    if let Some((stop, start, stop_text, start_text)) = thresholds {
        for line in [stop, start] {
            painter.extend(Shape::dashed_line(
                &[
                    pos2(at.x + line * scale, surface + TOP * scale),
                    pos2(at.x + line * scale, surface + (TOP + INNER_H) * scale),
                ],
                Stroke::new(1.0, palette.ink_faint.gamma_multiply(0.7)),
                4.0,
                4.0,
            ));
        }
        for ((x, y, anchor), word) in [
            (stop_text, words.stops_at()),
            (start_text, words.starts_at()),
        ] {
            tick(word, at.x + x * scale, surface + y * scale, anchor);
        }
    }
    if let Some(duty) = plot.duty {
        #[expect(clippy::cast_possible_truncation, reason = "a duty")]
        let now = x_of(duty as f32);
        painter.extend(Shape::dashed_line(
            &[pos2(now, y_of(top)), pos2(now, y_of(0.0))],
            Stroke::new(1.0, palette.accent.gamma_multiply(0.6)),
            3.0,
            3.0,
        ));
    }
    // Under the measured lines, and broad: it runs through the same points
    // as the way down. Laid in its colour mixed over the panel, joined and
    // capped round, so that its joins do not darken where it overlaps
    // itself.
    if let Some(result) = plot.result {
        let stored: Vec<Pos2> = result
            .table
            .iter()
            .map(|(duty, rpm)| pos2(x_of(*duty), y_of(speed(*rpm))))
            .collect();
        let colour = look::mix_srgb(palette.series[2], STORED_SHARE, palette.bg_panel);
        if stored.len() > 1 {
            painter.add(Shape::line(
                stored.clone(),
                Stroke::new(STORED_WIDTH * scale, colour),
            ));
        }
        for joint in &stored {
            painter.circle_filled(*joint, STORED_WIDTH * scale / 2.0, colour);
        }
    }
    #[expect(clippy::cast_possible_truncation, reason = "a duty and a speed")]
    let place = |point: &Measured| pos2(x_of(point.duty as f32), y_of(point.rpm as f32));
    let down: Vec<&Measured> = points
        .iter()
        .filter(|point| point.pass == Pass::Down)
        .collect();
    let up: Vec<&Measured> = points
        .iter()
        .filter(|point| point.pass == Pass::Up)
        .collect();
    if down.len() > 1 {
        painter.add(Shape::line(
            down.iter().map(|point| place(point)).collect(),
            Stroke::new(2.0, palette.series[0]),
        ));
    }
    if !up.is_empty() {
        // The way back up starts where the way down ended.
        let mut line: Vec<Pos2> = down.last().map(|point| place(point)).into_iter().collect();
        line.extend(up.iter().map(|point| place(point)));
        painter.extend(Shape::dashed_line(
            &line,
            Stroke::new(2.0, palette.series[1]),
            6.0,
            4.0,
        ));
    }
    let titles = rows(points, words);
    for (index, (point, row)) in points.iter().zip(&titles).enumerate() {
        let colour = if point.pass == Pass::Down {
            palette.series[0]
        } else {
            palette.series[1]
        };
        // The mark's reach for the pointer, and its caption.
        let middle = place(point);
        let reach = Rect::from_center_size(middle, vec2(2.0 * HIT * scale, 2.0 * HIT * scale));
        let response = ui.interact(reach, id.with(("mark", index)), Sense::hover());
        let over = response
            .hover_pos()
            .is_some_and(|at| at.distance(middle) <= HIT * scale);
        painter.circle(
            middle,
            DOT * scale,
            colour,
            Stroke::new(1.5, if over { palette.ink } else { palette.bg_panel }),
        );
        let said = format!("{} · {}", row[0], row[1]);
        tips.show_title(ui, &response, over.then_some(said.as_str()), palette);
    }
    // The names at the ends of the two lines, where the line is not.
    let label = |point: Option<&&Measured>, text: &str| {
        let point = point?;
        #[expect(clippy::cast_possible_truncation, reason = "a duty")]
        let x = LEFT + point.duty.clamp(0.0, 100.0) as f32 / 100.0 * INNER_W;
        #[expect(clippy::cast_possible_truncation, reason = "a speed")]
        let y = (TOP + INNER_H - (point.rpm as f32).max(0.0) / top * INNER_H - 9.0).max(TOP + 10.0);
        #[expect(clippy::cast_precision_loss, reason = "a short word")]
        let wide = text.chars().count() as f32 * GLYPH;
        let fits_left = x - 9.0 - wide >= LEFT;
        let fits_right = x + 9.0 + wide <= LEFT + INNER_W;
        Some(if fits_left || !fits_right {
            (x - 9.0, y, 1.0)
        } else {
            (x + 9.0, y, 0.0)
        })
    };
    // While it runs, the guide of the duty of now stands where the name of
    // the way down would go: it goes under and to the right of the last
    // point instead, where nothing is drawn.
    let running = down
        .last()
        .filter(|last| plot.duty.is_some() && last.rpm > 0.0)
        .and_then(|last| {
            #[expect(clippy::cast_possible_truncation, reason = "a duty and a speed")]
            let (x, rpm) = (
                LEFT + last.duty.clamp(0.0, 100.0) as f32 / 100.0 * INNER_W + 9.0,
                last.rpm as f32,
            );
            #[expect(clippy::cast_precision_loss, reason = "a short word")]
            let wide = words.pass_down().chars().count() as f32 * GLYPH;
            (x + wide <= LEFT + INNER_W).then(|| {
                let y =
                    (TOP + INNER_H - rpm.max(0.0) / top * INNER_H + 18.0).min(TOP + INNER_H - 4.0);
                (x, y, 0.0)
            })
        });
    let down_label = running.or_else(|| label(down.last(), words.pass_down()));
    // The stored line is named at its top end, above it and into the
    // margin if need be.
    let stored_label = plot
        .result
        .and_then(|result| result.table.last())
        .map(|(duty, rpm)| {
            (
                LEFT + duty.clamp(0.0, 100.0) / 100.0 * INNER_W - 4.0,
                (TOP + INNER_H - speed(*rpm) / top * INNER_H - 12.0).max(11.0),
                1.0,
            )
        });
    for (end, text) in [
        (down_label, words.pass_down()),
        (label(up.last(), words.pass_up()), words.pass_up()),
        (stored_label, words.characteristic()),
    ] {
        if let Some((x, y, anchor)) = end {
            let laid = Text::new(
                painter,
                text,
                Face::Mono,
                size::SMALL * scale,
                0.0,
                palette.ink_dim,
            );
            laid.paint_on_baseline(
                painter,
                at.x + x * scale - laid.width() * anchor,
                surface + y * scale,
            );
        }
    }
    if points.is_empty() {
        return;
    }
    // The folded table: its summary with a triangle, pointing down
    // while it is open, and the rows under it.
    let open = opened(ui, id);
    let y = surface + HEIGHT * scale + SPACE[2];
    let line = line_height(size::TEXT);
    let summary = Text::new(
        painter,
        words.measured_table(),
        Face::Body,
        size::TEXT,
        0.0,
        palette.ink_dim,
    );
    let hit = Rect::from_min_size(pos2(at.x, y), vec2(width, line));
    let response = ui
        .interact(hit, id.with("summary"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    focus.stop(
        ui,
        &response,
        Ring::around(
            Rect::from_min_size(pos2(at.x, y), vec2(8.0 + SPACE[2] + summary.width(), line)),
            0.0,
        ),
    );
    // The table's summary, which opens and closes it, a disclosure.
    Told::new(egui::Role::DisclosureTriangle)
        .named(summary.text())
        .expanded(open)
        .on(ui, &response);
    if crate::shell::focus::activated(ui, &response, false) {
        ui.data_mut(|data| data.insert_temp(id.with("opened"), !open));
        ui.ctx().request_repaint();
    }
    let triangle = Rect::from_min_size(pos2(at.x, y + (line - 8.0) / 2.0), vec2(8.0, 8.0));
    let corners = if open {
        vec![
            triangle.left_top() + vec2(0.0, 1.0),
            triangle.right_top() + vec2(0.0, 1.0),
            pos2(triangle.center().x, triangle.bottom()),
        ]
    } else {
        vec![
            triangle.left_top() + vec2(1.0, 0.0),
            triangle.left_bottom() + vec2(1.0, 0.0),
            pos2(triangle.right(), triangle.center().y),
        ]
    };
    painter.add(Shape::convex_polygon(
        corners,
        palette.ink_dim,
        Stroke::NONE,
    ));
    summary.paint_in_line(painter, pos2(at.x + 8.0 + SPACE[2], y), line);
    if !open {
        return;
    }
    // The table, as wide as its cells: each column its widest cell and the
    // room at its right; the numbers to the right of theirs.
    let heads = [words.output_duty(), words.speed_head(), words.pass_head()];
    let body = rows(points, words);
    let face = |column: usize| if column < 2 { Face::Mono } else { Face::Body };
    let widths: Vec<f32> = (0..3)
        .map(|column| {
            let head = Text::new(
                painter,
                heads[column],
                Face::Semibold,
                size::TEXT,
                0.0,
                Color32::PLACEHOLDER,
            )
            .width();
            body.iter()
                .map(|row| {
                    Text::new(
                        painter,
                        &row[column],
                        face(column),
                        size::TEXT,
                        0.0,
                        Color32::PLACEHOLDER,
                    )
                    .width()
                })
                .fold(head, f32::max)
                + CELL_RIGHT
        })
        .collect();
    let mut top_of_row = y + line + SPACE[2];
    let cell = |text: &Text, column: usize, top_of_row: f32| {
        let left = at.x + widths[..column].iter().sum::<f32>();
        let x = if column < 2 {
            left + widths[column] - CELL_RIGHT - text.width()
        } else {
            left
        };
        text.paint_in_line(painter, pos2(x, top_of_row + CELL_Y), line);
    };
    for (column, head) in heads.iter().enumerate() {
        let text = Text::new(
            painter,
            head,
            Face::Semibold,
            size::TEXT,
            0.0,
            palette.ink_dim,
        );
        cell(&text, column, top_of_row);
    }
    top_of_row += row_height();
    for row in &body {
        for (column, said) in row.iter().enumerate() {
            let text = Text::new(painter, said, face(column), size::TEXT, 0.0, palette.ink);
            cell(&text, column, top_of_row);
        }
        top_of_row += row_height();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(duty: f64, rpm: f64, pass: Pass) -> Measured {
        Measured { duty, rpm, pass }
    }

    /// The speed axis: a readable step, the top strictly above the fastest
    /// point and what was stored.
    #[test]
    fn the_speed_axis_clears_the_fastest_point_and_what_was_stored() {
        let points = [point(100.0, 1490.0, Pass::Down)];
        let (top, ticks) = speed_axis(&Plot {
            points: &points,
            duty: None,
            result: None,
        });
        assert!((top - 1500.0).abs() < 0.01, "{top}");
        assert_eq!(ticks, [0.0, 500.0, 1000.0, 1500.0]);
        let stored: Calibration = serde_json::from_value(serde_json::json!({
            "start": 30, "stop": 20, "rpm_min": 480, "rpm_max": 1700, "table": [[20, 480], [100, 1700]]
        }))
        .expect("a calibration");
        let (top, _) = speed_axis(&Plot {
            points: &points,
            duty: None,
            result: Some(&stored),
        });
        assert!((top - 2000.0).abs() < 0.01, "{top}");
        let (top, ticks) = speed_axis(&Plot {
            points: &[],
            duty: None,
            result: None,
        });
        assert!((top - 2000.0).abs() < 0.01, "{top}");
        assert_eq!(ticks.len(), 5);
    }

    /// The table's rows: the duty and the speed rounded, with their units,
    /// and the pass by its name.
    #[test]
    fn the_table_writes_each_point_as_measured() {
        let speech = crate::words::Speech::new(crate::words::locale::Locale::restore(
            Some("de"),
            None,
            "de-DE",
        ));
        let rows = rows(
            &[point(35.4, 612.6, Pass::Down), point(30.0, 0.0, Pass::Up)],
            &*speech,
        );
        assert_eq!(
            rows[0],
            [
                "35 %".to_owned(),
                "613 rpm".to_owned(),
                speech.pass_down().to_owned()
            ]
        );
        assert_eq!(rows[1][2], speech.pass_up());
    }
}
