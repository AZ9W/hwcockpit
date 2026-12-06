// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Every row a drive keeps, in the order it keeps them (F-034, ADR-0033;
//! `page-layout.md`, 5).
//!
//! **Two shapes for one list, and which one is the drive's own doing.** An
//! ATA drive normalises every attribute into a current, a worst and a
//! threshold column, and then there are three filled number columns: a
//! table of five. An NVMe drive normalises nothing, and what is left is a
//! name and a reading: rows that flow into as many columns of 240 px as
//! fit, a hairline under each. `normalised` asks the rows which
//! of the two it is. Where a maker's profile named the rows, a note over
//! the table says whose names they are (ADR-0162).
//!
//! **The table's columns are as wide as an automatic layout makes
//! them**: each as wide as its widest cell and its 12 px of padding,
//! and the room the table has over that shared out in proportion to those
//! widths (measured on 2026-10-31: 368.75, 131.05, 117.55, 198.56 and
//! 131.09 px at 947, each 1.92 times its widest cell). Its rows are 24.39
//! px, the head's and the first body row's half a pixel more for the
//! hairline between them, which the collapsed border puts across the two;
//! every second body row on `bg_row`.
//!
//! Where there is less room, the names' column gives up what the numbers
//! need, its names breaking onto further lines down to its least - its
//! longest word -, and a table wider than its column at that scrolls
//! sideways (`scroll.rs`).
//!
//! **Not built yet:** the head's figures in a semibold mono face, which the
//! window does not carry - they stand in the regular one, as wide.

use egui::{CornerRadius, Id, Painter, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::DriveAttribute;

use super::rows;
use crate::look::{Palette, size};
use crate::shell::State;
use crate::shell::scroll::{self, Axis, Scroller};
use crate::shell::snapped;
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::words::Words;

/// The gap between the sheet's parts (5 px).
pub(super) const SHEET_GAP: f32 = 5.0;

/// The rows' columns: 240 px at the least, 18 apart.
const LOOKUP_LEAST: f32 = 240.0;
const LOOKUP_GAP: f32 = 18.0;

/// A cell's padding after it (`th, td`, 12 px) and above and below.
const CELL_PAD: f32 = 12.0;
const CELL_PAD_Y: f32 = 3.0;

/// Whether a drive's own readings keep the three normalised columns
/// (`normalised`).
pub(super) fn normalised(rows: &[DriveAttribute]) -> bool {
    rows.iter()
        .any(|row| row.current.is_some() || row.worst.is_some() || row.threshold.is_some())
}

/// A row's name and its value, as the table words them.
fn named(row: &DriveAttribute, words: &dyn Words) -> (String, String) {
    #[expect(clippy::cast_precision_loss, reason = "a drive's raw value")]
    let raw = row.raw as f64;
    (
        words.drive_word(&row.key, row.number.map(u32::from)),
        words.drive_value(raw, &row.quantity),
    )
}

/// How many columns of rows flow side by side at `width`, and how wide each
/// is: as many of at least 240 px - or the whole width - as fit, 18 px
/// apart, sharing what is left.
fn lookup_columns(width: f32, count: usize) -> (usize, f32) {
    let least = LOOKUP_LEAST.min(width);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a handful of columns"
    )]
    let fit = (((width + LOOKUP_GAP) / (least + LOOKUP_GAP)).floor() as usize).max(1);
    let columns = fit.min(count.max(1));
    #[expect(clippy::cast_precision_loss, reason = "a handful of columns")]
    let wide = (width - (columns as f32 - 1.0) * LOOKUP_GAP) / columns as f32;
    (columns, wide)
}

/// Draws the sheet from `x` and `top`, `width` wide; says how tall it came
/// out.
#[expect(
    clippy::too_many_arguments,
    reason = "the sheet's place, what it draws and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    x: f32,
    top: f32,
    width: f32,
    attributes: &[DriveAttribute],
    names: Option<&str>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let mut y = top
        + rows::sub(
            ui,
            id,
            words.drive_table(),
            None,
            &words.drive_row_count(attributes.len()),
            x,
            top,
            width,
            palette,
            state,
        );
    let text_line = line_height(size::TEXT);
    let note = |text: &str, y: f32| {
        let lines = wrapped(
            &painter,
            text,
            Face::Body,
            size::TEXT,
            palette.ink_faint,
            width,
            0.0,
        );
        rows::paint_lines(&painter, &lines, x, y, text_line)
    };
    y += SHEET_GAP;
    y += note(words.drive_table_why(), y);
    if let Some(names) = names {
        y += SHEET_GAP;
        y += note(names, y);
    }
    y += SHEET_GAP;
    y += if normalised(attributes) {
        table(ui, id, x, y, width, attributes, palette, words, state)
    } else {
        lookup(ui, &painter, x, y, width, attributes, palette, words)
    };
    y - top
}

/// The rows of a drive that normalises nothing, flowing into columns.
/// Says how tall they came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the rows' place, what they draw and how"
)]
fn lookup(
    ui: &Ui,
    painter: &Painter,
    x: f32,
    top: f32,
    width: f32,
    attributes: &[DriveAttribute],
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let (columns, wide) = lookup_columns(width, attributes.len());
    let row = rows::row_height();
    let mut y = top;
    for chunk in attributes.chunks(columns) {
        for (column, attribute) in chunk.iter().enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "a handful of columns")]
            let left = x + column as f32 * (wide + LOOKUP_GAP);
            let (name, value) = named(attribute, words);
            let baseline = y + rows::row_baseline();
            Text::new(painter, &name, Face::Body, size::TEXT, 0.0, palette.ink_dim)
                .paint_on_baseline(painter, left, baseline);
            let value = Text::new(painter, &value, Face::Mono, size::TEXT, 0.0, palette.ink);
            value.paint_on_baseline(painter, left + wide - value.width(), baseline);
            rows::row_rule(ui, left, y, wide, palette);
        }
        y += row;
    }
    y - top
}

/// One row of the table, laid out: the name, then the value, the current,
/// the worst and the threshold.
struct Cells {
    name: Text,
    numbers: [Text; 4],
}

/// The table of an ATA drive's attributes. Says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the table's place, what it draws and the frame's state; its columns, its scroll and its rows"
)]
fn table(
    ui: &Ui,
    id: Id,
    x: f32,
    top: f32,
    width: f32,
    attributes: &[DriveAttribute],
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let count = |value: Option<u8>| words.reading(value.map(f64::from), "count");
    let number = |text: &str, ink| Text::new(painter, text, Face::Mono, size::TEXT, 0.0, ink);
    let head = Cells {
        name: Text::new(
            painter,
            words.drive_table_name(),
            Face::Semibold,
            size::TEXT,
            0.0,
            palette.ink_faint,
        ),
        numbers: [
            words.drive_table_value(),
            words.drive_table_current(),
            words.drive_table_worst(),
            words.drive_table_threshold(),
        ]
        .map(|said| number(said, palette.ink_faint)),
    };
    let body: Vec<Cells> = attributes
        .iter()
        .map(|attribute| {
            let (name, value) = named(attribute, words);
            Cells {
                name: Text::new(painter, &name, Face::Body, size::TEXT, 0.0, palette.ink_dim),
                numbers: [
                    value,
                    count(attribute.current),
                    count(attribute.worst),
                    count(attribute.threshold),
                ]
                .map(|said| number(&said, palette.ink)),
            }
        })
        .collect();
    // The names' least: their longest word, which no line breaks.
    let least = std::iter::once(&head)
        .chain(&body)
        .flat_map(|cells| cells.name.text().split(' '))
        .map(|word| Text::new(painter, word, Face::Body, size::TEXT, 0.0, palette.ink_dim).width())
        .fold(0.0, f32::max)
        + CELL_PAD;
    let widths = column_widths(&head, &body, least, width);
    let wide: f32 = widths.iter().sum();
    let line = line_height(size::TEXT);
    let baseline = baseline_in(Face::Body, size::TEXT, line);
    // A name broken onto as many lines as its column needs.
    let lines_of = |name: &Text, face: Face, ink| {
        if name.width() + CELL_PAD <= widths[0] + 0.01 {
            vec![Text::new(painter, name.text(), face, size::TEXT, 0.0, ink)]
        } else {
            wrapped(
                painter,
                name.text(),
                face,
                size::TEXT,
                ink,
                widths[0] - CELL_PAD,
                0.0,
            )
        }
    };
    let head_lines = lines_of(&head.name, Face::Semibold, palette.ink_faint);
    let body_lines: Vec<Vec<Text>> = body
        .iter()
        .map(|cells| lines_of(&cells.name, Face::Body, palette.ink_dim))
        .collect();
    #[expect(clippy::cast_precision_loss, reason = "a line or two")]
    let row_of = |lines: &[Text]| CELL_PAD_Y + line * lines.len().max(1) as f32 + 1.0 + CELL_PAD_Y;

    // Wider than its column, the table scrolls sideways in it, and its box
    // is taller by the scroll bar's strip under the rows then
    // (`scroll.rs`), known from the columns' widths before anything is
    // drawn.
    let high =
        row_of(&head_lines) + 0.5 + body_lines.iter().map(|lines| row_of(lines)).sum::<f32>();
    let below = scroll::reserved(wide, width, 0.0);
    let view = Rect::from_min_size(pos2(x, top), vec2(width, high + below));
    let scroller = Scroller::kept(
        ui,
        id.with("table"),
        view,
        wide,
        Axis::Across,
        &mut state.focus,
    );
    let inside = scroll::inside(ui, id.with("table box"), view);
    let ui = &inside;
    let painter = ui.painter();
    let x = x - scroller.offset();
    let width = wide.max(width);

    let paint = |lines: &[Text], numbers: &[Text; 4], row_top: f32| {
        let mut name_top = row_top + CELL_PAD_Y;
        for text in lines {
            text.paint_on_baseline(painter, x, name_top + baseline);
            name_top += line;
        }
        // The figures on the first line's baseline (`vertical-align:
        // baseline`).
        let baseline = row_top + CELL_PAD_Y + baseline;
        let mut right = x + widths[0];
        for (text, wide) in numbers.iter().zip(&widths[1..]) {
            right += wide;
            text.paint_on_baseline(painter, right - CELL_PAD - text.width(), baseline);
        }
    };
    paint(&head_lines, &head.numbers, top);
    let row = row_of(&head_lines);
    // The hairline under the head, across the boundary of the two rows.
    painter.rect_filled(
        snapped(
            ui,
            Rect::from_min_size(pos2(x, top + row), vec2(width, 1.0)),
        ),
        CornerRadius::ZERO,
        palette.line_soft,
    );
    let mut row_top = top + row + 0.5;
    for (index, (cells, lines)) in body.iter().zip(&body_lines).enumerate() {
        let row = row_of(lines);
        let tall = if index == 0 { row + 0.5 } else { row };
        if index % 2 == 1 {
            painter.rect_filled(
                snapped(ui, Rect::from_min_size(pos2(x, row_top), vec2(width, tall))),
                CornerRadius::ZERO,
                palette.bg_row,
            );
        }
        paint(
            lines,
            &cells.numbers,
            row_top + if index == 0 { 0.5 } else { 0.0 },
        );
        row_top += tall;
    }
    let _ = scroller.end(ui, palette, &mut state.focus);
    row_top - top + below
}

/// The columns' widths, as the automatic table layout gives them: each its
/// widest cell and the padding after it, and the room left over shared in
/// proportion; where there is less room than that, the names' column gives
/// up what the numbers need, down to `least`, its longest word - the table
/// is wider than `width` then.
fn column_widths(head: &Cells, body: &[Cells], least: f32, width: f32) -> [f32; 5] {
    let mut widest = [0.0_f32; 5];
    for cells in std::iter::once(head).chain(body) {
        widest[0] = widest[0].max(cells.name.width() + CELL_PAD);
        for (most, text) in widest[1..].iter_mut().zip(&cells.numbers) {
            *most = most.max(text.width() + CELL_PAD);
        }
    }
    let sum: f32 = widest.iter().sum();
    if sum <= width {
        widest.map(|most| most * width / sum)
    } else {
        let numbers: f32 = widest[1..].iter().sum();
        [
            (width - numbers).max(least.min(widest[0])),
            widest[1],
            widest[2],
            widest[3],
            widest[4],
        ]
    }
}

#[cfg(test)]
mod tests {
    //! A row a profile named reads its name
    //! with the attribute's number beside it, a row nobody named keeps its
    //! number, and the two shapes by what the drive normalises.

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn ata(number: u8, key: &str, raw: u64, current: u8) -> DriveAttribute {
        DriveAttribute {
            key: key.to_owned(),
            number: Some(number),
            quantity: if key == "power-on-hours" {
                "hours"
            } else {
                "count"
            }
            .to_owned(),
            raw,
            current: Some(current),
            worst: Some(current),
            threshold: Some(0),
        }
    }

    #[test]
    fn a_profile_s_rows_carry_their_number_and_a_row_nobody_named_is_its_number() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let samsung = [
            ata(5, "reallocated-sectors", 0, 100),
            ata(9, "power-on-hours", 11_374, 97),
            ata(177, "wear-leveling", 279, 92),
            ata(241, "host-written", 40_551_293_619, 99),
        ];
        let names: Vec<String> = samsung.iter().map(|row| named(row, &*speech).0).collect();
        assert_eq!(
            names,
            [
                "Neu zugewiesene Sektoren (5)",
                "Betriebszeit",
                "Verschleißausgleich (177)",
                "Geschriebene Daten (241)",
            ]
        );
        let plain = [ata(9, "power-on-hours", 31_207, 58), ata(3, "", 6_183, 177)];
        let names: Vec<String> = plain.iter().map(|row| named(row, &*speech).0).collect();
        assert_eq!(names, ["Betriebszeit", "Attribut 3"]);
        assert!(normalised(&samsung));
        let nvme = [DriveAttribute {
            key: "critical-warning".to_owned(),
            quantity: "flags".to_owned(),
            ..DriveAttribute::default()
        }];
        assert!(!normalised(&nvme));
    }

    #[test]
    fn the_rows_flow_into_as_many_columns_of_240_px_as_fit() {
        // 947 px: three columns of 303.67, measured in the mock.
        let (columns, wide) = lookup_columns(947.0, 17);
        assert_eq!(columns, 3);
        assert!((wide - 303.67).abs() < 0.01, "{wide}");
        // Fewer rows than columns: the rows take the width.
        assert_eq!(lookup_columns(947.0, 2).0, 2);
        assert_eq!(lookup_columns(200.0, 5), (1, 200.0));
    }
}
