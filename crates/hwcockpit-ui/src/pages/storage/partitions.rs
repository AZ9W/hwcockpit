// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How a drive is divided (F-034, ADR-0042).
//!
//! A heading with the table's style and how many partitions it holds -
//! "GPT · 4 Partitionen" -, its sentence behind the heading's word, and one
//! row per partition in the order the table keeps them: its number in the
//! room of three and a half figures of the mono face, kept where it has
//! none so that the kinds stand in one line, what it is for, the letter
//! where one begins on it in the full ink, and its size at the far end. The
//! list does not flow, it ends - held to 520 px, the measure a name and its
//! size are read across. A disk without a table says so in a sentence.
//!
//! Measured on 2026-10-31: the heading 16.94 px
//! with its dotted line, the rows 5 under it and 25.39 each.

use egui::{Id, Ui};

use super::reckoning::Partitions;
use super::rows;
use super::table::SHEET_GAP;
use crate::look::{Palette, SPACE, size};
use crate::pages::overview::drives::mono_ch;
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// The rows' measure: 520 px at most.
const MEASURE: f32 = 520.0;

/// Draws the block from `x` and `top`, `width` wide; says how tall it came
/// out.
#[expect(
    clippy::too_many_arguments,
    reason = "the block's place, what it draws and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    x: f32,
    top: f32,
    width: f32,
    partitions: &Partitions,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let mut y = top
        + rows::sub(
            ui,
            id,
            words.drive_partitions(),
            Some(words.drive_partitions_why()),
            &partitions.table,
            x,
            top,
            width,
            palette,
            state,
        );
    let text_line = line_height(size::TEXT);
    if let Some(none) = partitions.none {
        y += SHEET_GAP;
        let lines = wrapped(
            &painter,
            none,
            Face::Body,
            size::TEXT,
            palette.ink_faint,
            width,
            0.0,
        );
        y += rows::paint_lines(&painter, &lines, x, y, text_line);
    }
    if !partitions.rows.is_empty() {
        y += SHEET_GAP;
        let measure = MEASURE.min(width);
        let number_room = 3.5 * mono_ch(size::TEXT);
        for row in &partitions.rows {
            let baseline = y + rows::row_baseline();
            let mut at = x;
            if let Some(number) = &row.number {
                Text::new(
                    &painter,
                    number,
                    Face::Mono,
                    size::TEXT,
                    0.0,
                    palette.ink_faint,
                )
                .paint_on_baseline(&painter, at, baseline);
            }
            at += number_room + SPACE[3];
            let kind = Text::new(
                &painter,
                row.kind,
                Face::Body,
                size::TEXT,
                0.0,
                palette.ink_dim,
            );
            kind.paint_on_baseline(&painter, at, baseline);
            at += kind.width() + SPACE[3];
            if let Some(letter) = &row.letter {
                Text::new(&painter, letter, Face::Mono, size::TEXT, 0.0, palette.ink)
                    .paint_on_baseline(&painter, at, baseline);
            }
            let size_text = Text::new(
                &painter,
                &row.size,
                Face::Mono,
                size::TEXT,
                0.0,
                palette.ink,
            );
            size_text.paint_on_baseline(&painter, x + measure - size_text.width(), baseline);
            rows::row_rule(ui, x, y, measure, palette);
            y += rows::row_height();
        }
    }
    y - top
}

#[cfg(test)]
mod tests {
    //! The rows in the table's order with
    //! their parts, the number's room kept for the extended frame, and a disk
    //! without a table said in a sentence with no rows.

    use hwcockpit_ipc::{DriveInfo, DrivePartition};

    use super::super::reckoning::partitions_of;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    const MIB: u64 = 1024 * 1024;
    const GIB: u64 = 1024 * MIB;

    fn partition(number: u32, bytes: u64, kind: &str, letter: Option<&str>) -> DrivePartition {
        DrivePartition {
            number,
            bytes,
            kind: kind.to_owned(),
            letter: letter.map(str::to_owned),
        }
    }

    fn rows_of(style: &str, partitions: Vec<DrivePartition>) -> Vec<Vec<String>> {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let drive = DriveInfo {
            partition_style: Some(style.to_owned()),
            partitions,
            ..DriveInfo::default()
        };
        let parts = partitions_of(&drive, &*speech).expect("a block");
        parts
            .rows
            .iter()
            .map(|row| {
                [
                    Some(row.number.clone().unwrap_or_default()),
                    Some(row.kind.to_owned()),
                    row.letter.clone(),
                    Some(row.size.clone()),
                ]
                .into_iter()
                .flatten()
                .collect()
            })
            .collect()
    }

    #[test]
    fn each_is_listed_in_the_table_s_order_with_its_letter_where_one_begins_on_it() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let kind = |code: &str| speech.drive_partition_kind(code).to_owned();
        assert_eq!(
            rows_of(
                "gpt",
                vec![
                    partition(1, 100 * MIB, "efi", None),
                    partition(2, 16 * MIB, "reserved", None),
                    partition(3, 250 * GIB, "data", Some("C")),
                    partition(4, 750 * MIB, "recovery", None),
                ],
            ),
            [
                vec!["#1".to_owned(), kind("efi"), "100 MiB".to_owned()],
                vec!["#2".to_owned(), kind("reserved"), "16 MiB".to_owned()],
                vec![
                    "#3".to_owned(),
                    kind("data"),
                    "C:".to_owned(),
                    "250,0 GiB".to_owned()
                ],
                vec!["#4".to_owned(), kind("recovery"), "750 MiB".to_owned()],
            ]
        );
        // The empty number keeps its room, so the kinds stand in one line.
        let mbr = rows_of(
            "mbr",
            vec![
                partition(1, 40 * GIB, "data", Some("C")),
                partition(0, 60 * GIB, "extended", None),
            ],
        );
        assert_eq!(mbr[1], ["", kind("extended").as_str(), "60,0 GiB"]);
        // A disk without a table: a sentence and no rows.
        assert_eq!(rows_of("raw", Vec::new()).len(), 0);
    }
}
