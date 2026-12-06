// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A row of particulars - its name in small capitals over what it reads -
//! and the list such rows flow in (decided on 2026-10-16).
//!
//! **The row**: padded 6 above and 7 below, its name 2 px over the value, a
//! hairline of `line_soft` under it; the last row of a column draws no
//! hairline and keeps no padding below - the last N rows in N columns. The
//! value is the caller's: a row whose value is one string draws it with
//! [`text_lines`] and [`show_text`] (the mono face, broken anywhere); a row
//! with parts of its own lays them in the place [`lay`] gives it.
//!
//! **The list** flows its rows into columns of 380 px at least, as many as
//! fit, 18 apart, never wider than the list; a list of one row takes the
//! width. A row of the grid is as tall
//! as its tallest entry, and an entry's hairline stands at the foot of its
//! grid row.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Id, Painter, Pos2, Rect, Ui, pos2, vec2};

use crate::components::hint;
use crate::look::{Palette, SPACE, size};
use crate::shell::State;
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height, wrapped};

/// The least width of a column, and the gap between columns.
const COLUMN_LEAST: f32 = 380.0;
const COLUMN_GAP: f32 = 18.0;

/// A row's padding above (6 px) and below (7 px), and the gap between its
/// name and its value (2 px).
const PAD_TOP: f32 = SPACE[2];
const PAD_BOTTOM: f32 = 7.0;
const LABEL_GAP: f32 = SPACE[0];

/// How many columns a list of `count` rows takes at `width`, and how wide
/// each is: as many of 380 px as fit with their gaps, empty ones kept
/// (`auto-fill`); one as wide as the list for a single row or a list
/// narrower than a column.
pub(crate) fn columns(width: f32, count: usize) -> (usize, f32) {
    if count <= 1 || width < COLUMN_LEAST {
        return (1, width);
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a handful of columns"
    )]
    let fit = (((width + COLUMN_GAP) / (COLUMN_LEAST + COLUMN_GAP)).floor() as usize).max(1);
    #[expect(clippy::cast_precision_loss, reason = "a handful of columns")]
    let wide = (width - (fit as f32 - 1.0) * COLUMN_GAP) / fit as f32;
    (fit, wide)
}

/// A list laid out: where each row's value begins, how wide a column is,
/// and the grid's rows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Laid {
    /// The top left of each row's value.
    pub(crate) values: Vec<Pos2>,
    /// A column's width.
    pub(crate) wide: f32,
    /// Each row: its top left, and whether it is the last of its column.
    rows: Vec<(Pos2, bool)>,
    /// The grid's rows: their tops and heights.
    grid: Vec<(f32, f32)>,
    columns: usize,
    /// The list's height.
    pub(crate) height: f32,
}

/// The name's line, at `size::CAPS`.
fn label_line() -> f32 {
    line_height(size::CAPS)
}

/// Lays out a list from `left` and `top`, `width` wide, of rows whose
/// values are `values` tall.
pub(crate) fn lay(left: f32, top: f32, width: f32, values: &[f32]) -> Laid {
    let count = values.len();
    let (columns, wide) = columns(width, count);
    let last = |index: usize| index + columns >= count;
    let mut grid: Vec<(f32, f32)> = Vec::new();
    let mut y = top;
    for (row, chunk) in values.chunks(columns).enumerate() {
        let tall = chunk
            .iter()
            .enumerate()
            .map(|(column, value)| {
                let below = if last(row * columns + column) {
                    0.0
                } else {
                    PAD_BOTTOM + 1.0
                };
                PAD_TOP + label_line() + LABEL_GAP + value + below
            })
            .fold(0.0, f32::max);
        grid.push((y, tall));
        y += tall;
    }
    let mut rows = Vec::with_capacity(count);
    let mut placed = Vec::with_capacity(count);
    for index in 0..count {
        let (row, column) = (index / columns, index % columns);
        #[expect(clippy::cast_precision_loss, reason = "a handful of columns")]
        let x = left + column as f32 * (wide + COLUMN_GAP);
        let at = pos2(x, grid[row].0);
        rows.push((at, last(index)));
        placed.push(pos2(x, at.y + PAD_TOP + label_line() + LABEL_GAP));
    }
    Laid {
        values: placed,
        wide,
        rows,
        grid,
        columns,
        height: y - top,
    }
}

/// A row's name in the small capitals.
fn label_text(painter: &Painter, label: &str, palette: &Palette) -> Text {
    Text::new(
        painter,
        &label.to_uppercase(),
        Face::Semibold,
        size::CAPS,
        0.08 * size::CAPS,
        palette.ink_faint,
    )
}

/// Draws the rows' names over their values and the hairlines under all but
/// the last of each column.
pub(crate) fn paint(ui: &Ui, laid: &Laid, labels: &[&str], palette: &Palette) {
    let painter = ui.painter();
    for (index, ((at, last), label)) in laid.rows.iter().zip(labels).enumerate() {
        label_text(painter, label, palette).paint_in_line(
            painter,
            pos2(at.x, at.y + PAD_TOP),
            label_line(),
        );
        if !last {
            let (top, tall) = laid.grid[index / laid.columns];
            painter.rect_filled(
                snapped(
                    ui,
                    Rect::from_min_size(pos2(at.x, top + tall - 1.0), vec2(laid.wide, 1.0)),
                ),
                0.0,
                palette.line_soft,
            );
        }
    }
}

/// A value that is one string: in the mono face at the body's
/// size, broken into the lines of its column.
pub(crate) fn text_lines(
    painter: &Painter,
    value: &str,
    width: f32,
    palette: &Palette,
) -> Vec<Text> {
    wrapped(
        painter,
        value,
        Face::Mono,
        size::BODY,
        palette.ink,
        width,
        0.0,
    )
}

/// How tall such a value is: its lines, and the pixel of the dotted line
/// under it where a sentence stands behind it (the tip's box).
pub(crate) fn text_height(lines: &[Text], says: Option<&str>) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "a line or two")]
    let lines = lines.len() as f32;
    lines * line_height(size::BODY) + if says.is_some() { 1.0 } else { 0.0 }
}

/// Draws such a value from `at`, the sentence behind it as a tip round all
/// its lines, as wide as the widest of them or the column where they broke.
#[expect(
    clippy::too_many_arguments,
    reason = "the value, its place, what is behind it and the frame's state"
)]
pub(crate) fn show_text(
    ui: &Ui,
    id: Id,
    lines: &[Text],
    at: Pos2,
    width: f32,
    says: Option<&str>,
    palette: &Palette,
    state: &mut State,
) {
    let line = line_height(size::BODY);
    let mut y = at.y;
    for text in lines {
        text.paint_in_line(ui.painter(), pos2(at.x, y), line);
        y += line;
    }
    let wide = if lines.len() > 1 {
        width
    } else {
        lines.first().map_or(0.0, Text::width)
    };
    hint::around(
        ui,
        id,
        Rect::from_min_size(at, vec2(wide, y - at.y)),
        says,
        palette,
        state,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Measured on 2026-10-31: the network card's
    /// list of 947 px in two columns of 464.5, its rows 72.81 px with two
    /// lines of value and 43.52 for the last with one; at a page of 1600 the
    /// same list of 1229 px in three columns of 398.
    #[test]
    fn a_list_flows_into_columns_of_380_px_at_least() {
        assert_eq!(columns(947.0, 5), (2, 464.5));
        let (three, wide) = columns(1229.0, 5);
        assert_eq!(three, 3);
        assert!((wide - 397.67).abs() < 0.01, "{wide}");
        // A single row takes the width; so does a list narrower than a column.
        assert_eq!(columns(947.0, 1), (1, 947.0));
        assert_eq!(columns(300.0, 4), (1, 300.0));
        // Three rows on a wide card keep their columns narrow.
        assert_eq!(columns(1600.0, 3).0, 4);
        let two_lines = 2.0 * line_height(size::BODY) + 1.0;
        let laid = lay(
            0.0,
            0.0,
            947.0,
            &[
                two_lines,
                two_lines,
                two_lines,
                two_lines,
                line_height(size::BODY),
            ],
        );
        assert!((laid.grid[0].1 - 72.81).abs() < 0.01, "{:?}", laid.grid);
        assert!((laid.grid[2].1 - 43.52).abs() < 0.01, "{:?}", laid.grid);
        assert!((laid.height - 189.14).abs() < 0.01, "{}", laid.height);
        let lasts: Vec<bool> = laid.rows.iter().map(|(_, last)| *last).collect();
        assert_eq!(lasts, [false, false, false, true, true]);
    }
}
