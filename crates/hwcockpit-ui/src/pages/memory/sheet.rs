// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The card's right column, the same state in rows to the byte: the
//! breakdown - its two
//! groups, the memory's parts and the promise, each a column of rows that
//! adds up down the column (`parts_of`, `promise_of`) - and under it the ten
//! programs that hold the most memory (ADR-0153,
//! `components/program_list.rs`).
//!
//! **The groups flow, not the rows**: two columns of 240 px
//! at least, 18 apart, where the column has room for both, and one under
//! the other otherwise, 10 px apart; a row's rule stays under the rows
//! it sums. On the widest card (from 1400 px of the page) the programs stand
//! beside the breakdown instead of under it, as wide as their list and half
//! the sheet at most, and the two groups one above the other.
//!
//! A row: the name with its sentence, the amount in the mono face,
//! and its share in a column of seven of the type's noughts; padded 3 px,
//! a hairline under it but the last. What the rows above are read against
//! stands under a rule of its own, and two such rows are one
//! statement under one rule.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Id, Painter, Rect, Ui, pos2, vec2};

use super::Seen;
use super::reckoning::{Entry, absent};
use super::rows::{caps, notes, paint_notes};
use crate::components::hint;
use crate::components::program_list;
use crate::look::{Palette, SPACE, size};
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;

/// The width the programs' column takes on the widest card at most: their
/// list's 520, and the 23 of its rule and padding.
const HELD_MOST: f32 = 543.0;

/// The groups' columns: 240 px at least, 18 apart.
const LOOKUP_MIN: f32 = 240.0;
const LOOKUP_GAP: f32 = 18.0;

/// A row: padded 3 px above and below, 4 px between lines and 10 px between
/// its parts; a row set apart 3 px further down, padded 5 above under its rule.
const LINE_PAD: f32 = 3.0;
const LINE_ROW_GAP: f32 = SPACE[1];
const LINE_GAP: f32 = SPACE[4];
const APART_MARGIN: f32 = 3.0;
const APART_PAD: f32 = 5.0;

/// A sub-heading's letters 0.06 em apart, at `size::SMALL`.
const SUB_SPACING: f32 = 0.06 * size::SMALL;

/// A sub-heading: its words in the capitals at `size::SMALL`,
/// and its remark at the far end, out of them; on one baseline. Says how
/// tall it is: `size::SMALL`'s line.
pub(super) fn sub(
    painter: &Painter,
    left: f32,
    right: f32,
    top: f32,
    words: &str,
    remark: &str,
    palette: &Palette,
) -> f32 {
    let line = line_height(size::SMALL);
    let head = Text::new(
        painter,
        &words.to_uppercase(),
        Face::Semibold,
        size::SMALL,
        SUB_SPACING,
        palette.ink_faint,
    );
    let when = Text::new(
        painter,
        remark,
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    let baseline = top + head.baseline_in(line);
    head.paint_on_baseline(painter, left, baseline);
    when.paint_on_baseline(painter, right - when.width(), baseline);
    line
}

/// Draws the column from `top` across `width`; says how tall it came out.
/// `widest` is whether the page is the widest card's, with the programs
/// beside the breakdown and their rule down the whole of the card's row,
/// which is `stretch` tall at least - the left column's height.
#[expect(
    clippy::too_many_arguments,
    reason = "the column's place, what it draws and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    seen: &Seen,
    widest: bool,
    stretch: f32,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    if widest {
        let held_wide = HELD_MOST.min(width / 2.0).min((width - 22.0).max(0.0));
        let breakdown_wide = (width - 22.0 - held_wide).max(0.0);
        let left_tall = breakdown(
            ui,
            id.with("breakdown"),
            left,
            breakdown_wide,
            top,
            seen,
            true,
            palette,
            words,
            state,
        );
        let held_left = left + breakdown_wide + 22.0;
        let held_tall = program_list::show_in(
            ui,
            id.with("programs"),
            Rect::from_min_max(
                pos2(held_left + 1.0 + 22.0, top),
                pos2(held_left + held_wide, top),
            ),
            &seen.programs,
            Some(&seen.held_head),
            seen.held_scale.as_ref(),
            size::TEXT,
            palette,
            words,
            state,
        );
        let tall = left_tall.max(held_tall).max(stretch);
        painter.rect_filled(
            crate::shell::snapped(
                ui,
                Rect::from_min_size(pos2(held_left, top), vec2(1.0, tall)),
            ),
            0.0,
            palette.line_soft,
        );
        return tall;
    }
    let mut y = top
        + breakdown(
            ui,
            id.with("breakdown"),
            left,
            width,
            top,
            seen,
            false,
            palette,
            words,
            state,
        );
    // The programs under it, set off by the rule the sums are set off with
    // (10 px above the rule, 12 px under it).
    y += 5.0 + SPACE[4];
    painter.rect_filled(
        crate::shell::snapped(ui, Rect::from_min_size(pos2(left, y), vec2(width, 1.0))),
        0.0,
        palette.line_soft,
    );
    y += 1.0 + SPACE[5];
    y += program_list::show_in(
        ui,
        id.with("programs"),
        Rect::from_min_max(pos2(left, y), pos2(left + width, y)),
        &seen.programs,
        Some(&seen.held_head),
        seen.held_scale.as_ref(),
        size::TEXT,
        palette,
        words,
        state,
    );
    y - top
}

/// The breakdown: its heading, and 5 px under it its two
/// groups. Says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the breakdown's place, what it draws and the frame's state"
)]
fn breakdown(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    seen: &Seen,
    stacked: bool,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let mut y =
        top + sub(
            painter,
            left,
            left + width,
            top,
            words.memory_breakdown(),
            words.memory_source(),
            palette,
        ) + 5.0;
    let groups = [
        (words.memory_parts(), &seen.parts, seen.total),
        (words.memory_promise(), &seen.promise, seen.commit_total),
    ];
    let two = !stacked && width + LOOKUP_GAP >= 2.0 * (LOOKUP_MIN + LOOKUP_GAP) - 0.01;
    if two {
        let column = (width - LOOKUP_GAP) / 2.0;
        let mut tall = 0.0_f32;
        for (index, (name, entries, whole)) in groups.into_iter().enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "two groups")]
            let x = left + index as f32 * (column + LOOKUP_GAP);
            tall = tall.max(group(
                ui,
                id.with(("group", index)),
                x,
                column,
                y,
                name,
                entries,
                whole,
                palette,
                words,
                state,
            ));
        }
        y += tall;
    } else {
        for (index, (name, entries, whole)) in groups.into_iter().enumerate() {
            if index > 0 {
                y += SPACE[4];
            }
            y += group(
                ui,
                id.with(("group", index)),
                left,
                width,
                y,
                name,
                entries,
                whole,
                palette,
                words,
                state,
            );
        }
    }
    y - top
}

/// One group: what kind of size its rows are (4 px above it), and its
/// rows. Says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the group's place, what it draws and the frame's state"
)]
fn group(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    name: &str,
    entries: &[Entry],
    whole: Option<f64>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let caps_line = line_height(size::CAPS);
    let mut y = top + SPACE[1];
    caps(painter, name, palette).paint_in_line(painter, pos2(left, y), caps_line);
    y += caps_line;
    let line = line_height(size::TEXT);
    // Seven of the row's noughts at most.
    let share_column =
        7.0 * Text::new(painter, "0", Face::Body, size::TEXT, 0.0, palette.ink).width();
    for (index, entry) in entries.iter().enumerate() {
        let after_apart = index > 0 && entries[index - 1].apart;
        if entry.apart && !after_apart {
            y += APART_MARGIN;
            painter.rect_filled(
                crate::shell::snapped(ui, Rect::from_min_size(pos2(left, y), vec2(width, 1.0))),
                0.0,
                palette.line_soft,
            );
            y += 1.0 + APART_PAD;
        } else {
            y += LINE_PAD;
        }
        let lead = Text::new(
            painter,
            entry.name,
            Face::Body,
            size::TEXT,
            0.0,
            palette.ink_dim,
        );
        let value = Text::new(
            painter,
            &entry.value,
            Face::Mono,
            size::TEXT,
            0.0,
            palette.ink,
        );
        let share = entry.part.map(|part| {
            Text::new(
                painter,
                &format!(
                    "{}\u{a0}{}",
                    words.reading(Some(part), "load"),
                    words.unit("load", Some(part))
                ),
                Face::Mono,
                size::SMALL,
                0.0,
                palette.ink_faint,
            )
        });
        // On one baseline: how far the row's
        // first line reaches over and under it.
        let small = line_height(size::SMALL);
        let mut above = lead.baseline_in(line).max(value.baseline_in(line));
        let mut below = (line - lead.baseline_in(line)
            + if entry.why.is_some() { 1.0 } else { 0.0 })
        .max(line - value.baseline_in(line));
        if let Some(share) = &share {
            above = above.max(share.baseline_in(small));
            below = below.max(small - share.baseline_in(small));
        }
        let baseline = y + above;
        hint::show(
            ui,
            id.with(("line", index)),
            &lead,
            left,
            baseline,
            line,
            entry.why,
            palette,
            state,
        );
        let share_left = left + width - share_column;
        value.paint_on_baseline(painter, share_left - LINE_GAP - value.width(), baseline);
        if let Some(share) = &share {
            share.paint_on_baseline(painter, left + width - share.width(), baseline);
        }
        y += above + below;
        if entry.missing {
            // Not a dash on its own (ADR-0026): why, across the whole row.
            let lines = notes(painter, absent(whole, words), width, palette);
            y += LINE_ROW_GAP + paint_notes(painter, &lines, left, y + LINE_ROW_GAP);
        }
        // Its hairline under it but the last's - and over the first row
        // read against the rest, that row's rule 3 px further down.
        y += LINE_PAD;
        if index + 1 < entries.len() {
            painter.rect_filled(
                crate::shell::snapped(ui, Rect::from_min_size(pos2(left, y), vec2(width, 1.0))),
                0.0,
                palette.line_soft,
            );
            y += 1.0;
        }
    }
    y - top
}
