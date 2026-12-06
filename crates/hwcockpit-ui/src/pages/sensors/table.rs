// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Every reading this machine reports in one table, grouped by kind, by device or not at
//! all - the star, the name, the kind, the value, the lowest and the highest of the
//! hour, and the eye (F-050): the three flat groupings. The tree is `tree_grid.rs`, and
//! the sentence that stands in for an empty table is drawn by the page, in either's
//! place.
//!
//! **The column in force and its direction** are the table's own: by kind
//! to begin with, a head pressed again turns it round, another starts
//! ascending. **One block per kind or device**, under its name in the
//! letters of the heads - small, capitals, `ink_dim` - with the device's
//! prefix in the identifiers' face where its name is a class's word, and the
//! count; before the name the glyph of its device, in the accent, or of its
//! kind, in `ink_dim` (`glyphs.rs`); no name where one block comes out,
//! which divides nothing. **Every other row** of a block on `bg_row`,
//! counted by the block and not by the heading. **The favourites** of each
//! block stand first in it (`favourites_first` in `list.rs`).
//!
//! The keyboard has a stop for every star, name and eye, as the flat
//! table's buttons were. An eye pressed from the keyboard takes its row
//! away: the keyboard goes to the eye of the row that took its place, or
//! the one before where it was the last.

use std::collections::BTreeSet;

use egui::{Id, Rect, Role, Ui, pos2, vec2};

use super::cells::{self, Columns, Given, Prepared, reach};
use super::glyphs;
use super::list::{Block, Column, Pick};
use super::sort_head::{self, Head};
use super::tree_grid::{Mark, head_row};
use super::{Event, Sensors};
use crate::look::{Palette, SPACE, size};
use crate::shell::State;
use crate::shell::access::{self, Told};
use crate::shell::icons::Icon;
use crate::shell::text::{Face, Text};

/// The columns of the flat table (`HEADINGS`).
const HEADINGS: [(Column, &str); 5] = [
    (Column::Name, "name"),
    (Column::Kind, "kind"),
    (Column::Value, "value"),
    (Column::Low, "low"),
    (Column::High, "high"),
];

/// Draws the table from `top`, across `left` to `left + width`; says how
/// tall it came out.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the table's place, what it holds, and the frame's state; its rows in the document's order"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    blocks: &[Block<'_>],
    given: &Given<'_>,
    chosen: Option<usize>,
    favourites: &BTreeSet<String>,
    hidden: &BTreeSet<String>,
    page: &mut Sensors,
    palette: &Palette,
    state: &mut State,
    events: &mut Vec<Event>,
) -> f32 {
    let painter = ui.painter();
    let speech = state.speech;
    let columns = Columns::of(left, width, true);
    let (column, ascending) = page.flat_sort;
    head_row(ui, id, &columns, top, Mark::Star, &*speech);
    for (sorts, key) in HEADINGS {
        let (from, to) = columns.span(sorts);
        let (pressed, _) = sort_head::show(
            ui,
            id.with(("head", key)),
            &Head {
                label: speech.sensors_column(key),
                numeric: sorts.numeric(),
                sorted: (column == sorts).then_some(ascending),
            },
            from,
            to,
            top,
            false,
            palette,
            state,
        );
        if pressed.clicked() {
            events.push(Event::SortFlat(sorts));
        }
    }
    let head_bottom = top + sort_head::height();
    head_row(ui, id, &columns, top, Mark::Eye, &*speech);
    painter.rect_filled(
        crate::shell::snapped(
            ui,
            Rect::from_min_max(
                pos2(left, head_bottom),
                pos2(left + width, head_bottom + 1.0),
            ),
        ),
        0.0,
        palette.line_soft,
    );
    let mut y = head_bottom + 1.0;
    let heads = blocks.len() > 1;
    // The eye the keyboard goes to after a press took its row away.
    let mut drawn = 0_usize;
    let total: usize = blocks.iter().map(|block| block.rows.len()).sum();
    let focus_at = page
        .after_hide
        .take()
        .map(|was| was.min(total.saturating_sub(1)));
    for block in blocks {
        if heads && let Some(title) = &block.title {
            let tall = group_head(
                ui,
                left,
                y,
                title,
                block.detail.as_deref(),
                // A kind's block is keyed by its kind (`head_of` in
                // `list.rs`), a device's by its device.
                (block.glyph, block.key.starts_with("kind:")),
                block.rows.len(),
                palette,
                state,
            );
            // The block's name as a row of its own, its one cell across the
            // table the head of the rows under it.
            let across = Rect::from_min_size(pos2(left, y), vec2(width, tall));
            access::part(ui, id.with(("group row", &block.key)), Role::Row, across);
            // Named by what it holds, as a head is: the block's name, the prefix and the count.
            let named = [Some(title.as_str()), block.detail.as_deref()]
                .into_iter()
                .flatten()
                .map(str::to_owned)
                .chain(std::iter::once(speech.sensors_in_kind(block.rows.len())))
                .collect::<Vec<_>>()
                .join(" ");
            Told::new(Role::RowHeader)
                .named(&named)
                .container()
                .keeps_texts()
                .spans(HEADINGS.len() + 2)
                .at(ui, id.with(("group head", &block.key)), across);
            y += tall;
        }
        for (index, row) in block.rows.iter().enumerate() {
            let prepared = Prepared::new(
                painter,
                *row,
                given,
                true,
                favourites.contains(&row.sensor.id),
                hidden.contains(&row.sensor.id),
                palette,
            );
            let rect = Rect::from_min_size(pos2(left, y), vec2(width, prepared.height()));
            y += prepared.height();
            let row_id = id.with(("row", row.at));
            if focus_at == Some(drawn) {
                ui.memory_mut(|memory| memory.request_focus(row_id.with("eye")));
            }
            drawn += 1;
            // Every row is drawn, the ones out of sight as well: each holds
            // three stops of Tab. A row of the table, the picked one
            // marked current; its cells are `cells.rs`'s.
            let here = chosen == Some(row.at);
            Told::new(Role::Row)
                .container()
                .keeps_texts()
                .current(here)
                .at(ui, row_id.with("row"), rect);
            let hovered = ui.rect_contains_pointer(rect);
            cells::ground(ui, rect, index % 2 == 1, hovered, here, palette);
            let eye_had = ui.memory(|memory| memory.has_focus(row_id.with("eye")));
            let (pressed, _) =
                prepared.show(ui, row_id, rect, &columns, 0.0, false, palette, state);
            if here {
                cells::here_bar(ui, rect, palette);
            }
            if page.reveal.as_deref() == Some(row.sensor.id.as_str()) {
                state.reveal = Some(rect);
                page.reveal = None;
            }
            if pressed.star {
                events.push(Event::Favourite(row.sensor.id.clone()));
            }
            if pressed.pick {
                events.push(Event::Pick(Pick {
                    at: row.at,
                    id: row.sensor.id.clone(),
                }));
            }
            if pressed.eye {
                if eye_had {
                    page.after_hide = Some(drawn - 1);
                }
                events.push(Event::Hide(row.sensor.id.clone()));
            }
        }
    }
    // The table, named by a caption for a screen reader alone
    // (`sensors_page`): its rows are read inside it.
    Told::new(Role::Table)
        .named(speech.sensors_page())
        .container()
        .keeps_texts()
        .at(
            ui,
            id.with("table"),
            Rect::from_min_max(pos2(left, top), pos2(left + width, y)),
        );
    y - top
}

/// The name of a block across the table: padded 10 px above, 12 px beside,
/// 3 px below, the glyph of its device or its kind (`glyphs.rs`) before it -
/// `glyph`, and whether it is a kind's -, in the letters of the heads, the
/// prefix and the count after it; says how tall it stands.
#[expect(
    clippy::too_many_arguments,
    reason = "the heading's place, what it says, and the frame's state"
)]
fn group_head(
    ui: &Ui,
    left: f32,
    top: f32,
    title: &str,
    detail: Option<&str>,
    (glyph, by_kind): (Option<Icon>, bool),
    count: usize,
    palette: &Palette,
    state: &State,
) -> f32 {
    let painter = ui.painter();
    let (mut above, mut below) = reach(Face::Body, size::SMALL);
    if detail.is_some() {
        let (mono_above, mono_below) = reach(Face::Mono, size::SMALL);
        above = above.max(mono_above);
        below = below.max(mono_below);
    }
    let baseline = top + SPACE[4] + above;
    let spacing = 0.06 * size::SMALL;
    let name = Text::new(
        painter,
        &title.to_uppercase(),
        Face::Semibold,
        size::SMALL,
        spacing,
        palette.ink_dim,
    );
    // A device's glyph in the accent, a kind's in the name's ink, its middle
    // on the middle of the name's line box.
    let (name_above, name_below) = reach(Face::Semibold, size::SMALL);
    let middle = baseline + (name_below - name_above) / 2.0;
    let (side, tint) = if by_kind {
        (glyphs::KIND, palette.ink_dim)
    } else {
        (glyphs::DEVICE, palette.accent)
    };
    let mut x = glyphs::paint(ui, glyph, left + SPACE[5], middle, side, tint);
    name.paint_on_baseline(painter, x, baseline);
    let blank = cells::blank(painter, Face::Semibold, size::SMALL) + spacing;
    x += name.width();
    if let Some(detail) = detail {
        x += blank + SPACE[2];
        let prefix = Text::new(
            painter,
            detail,
            Face::Mono,
            size::SMALL,
            0.0,
            palette.ink_faint,
        );
        prefix.paint_on_baseline(painter, x, baseline);
        x += prefix.width();
    }
    x += blank + SPACE[2];
    Text::new(
        painter,
        &state.speech.sensors_in_kind(count),
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    )
    .paint_on_baseline(painter, x, baseline);
    SPACE[4] + above + below + 3.0
}
