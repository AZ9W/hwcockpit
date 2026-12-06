// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The groups of the cores with the switch over them.
//!
//! A heading in the small capitals and, at the far end of its line, the
//! choice between rows and bands; under them the groups across the whole
//! card, one, two or four abreast and never three (ADR-0092, `columns_of`),
//! as the width they are given and the width one wants decide
//! (`fold_of`), with a seam of one pixel in `line_soft` between them. The
//! choice is the page's; this band reports it.

use egui::{Id, Rect, Ui, pos2, vec2};

use super::Processor;
use super::band::band_width;
use super::group::{self, Parts, SEAM};
use crate::components::choice;
use crate::look::{Palette, SPACE, size};
use crate::processor::{Group, columns_of, fold_of};
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height};
use crate::words::{GROUP_SHAPES, Words};

/// The heading's letters 0.06 em apart, at `size::SMALL`.
const SUB_SPACING: f32 = 0.06 * size::SMALL;

/// The stage's padding: 10 px above, 14 px beside, 12 px
/// below, and 8 px between the heading's line and the groups.
const TOP: f32 = SPACE[4];
const SIDE: f32 = SPACE[6];
const BOTTOM: f32 = SPACE[5];
const GAP: f32 = SPACE[3];

/// How many groups stand abreast in `width` for these groups and shape.
pub(super) fn abreast(width: f32, groups: &[Group], processor: &Processor) -> usize {
    let most = groups
        .iter()
        .map(|group| group.rows.len())
        .max()
        .unwrap_or(0);
    columns_of(width, fold_of(processor.shape, band_width(most)))
}

/// Draws the stage from `top` across `width`; says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the stage's place, the groups, the page's choice and the frame's state; the heading's line and the groups in their order"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    groups: &[Group],
    processor: &mut Processor,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let inner = width - 2.0 * SIDE;

    // The heading's line: the heading, and the choice at its far end.
    let over = if groups.is_empty() {
        line_height(size::SMALL)
    } else {
        choice::height()
    };
    let sub = Text::new(
        painter,
        &words.cpu_cores().to_uppercase(),
        Face::Semibold,
        size::SMALL,
        SUB_SPACING,
        palette.ink_faint,
    );
    let small = line_height(size::SMALL);
    let heading_top = top + TOP + (over - small) / 2.0;
    sub.paint_in_line(painter, pos2(left + SIDE, heading_top), small);
    // A heading of the third level: the cores headed under the processor's,
    // in the catalogue's words - the capitals are only painted.
    crate::shell::access::Told::heading(words.cpu_cores(), 3).at(
        ui,
        id.with("heading"),
        Rect::from_min_size(pos2(left + SIDE, heading_top), vec2(sub.width(), small)),
    );
    if !groups.is_empty() {
        let labels: Vec<String> = GROUP_SHAPES
            .iter()
            .map(|shape| words.group_shape_label(*shape).to_owned())
            .collect();
        let chosen = GROUP_SHAPES
            .iter()
            .position(|shape| *shape == processor.shape)
            .unwrap_or(0);
        let (_, row) = choice::placed(painter, pos2(0.0, 0.0), f32::INFINITY, &labels);
        let at = pos2(left + SIDE + inner - row.width(), top + TOP);
        let (picked, _) = choice::show(
            ui,
            id.with("shape"),
            at,
            &labels,
            chosen,
            palette,
            &mut state.focus,
        );
        // Named by what it chooses, not by the text before it.
        choice::name(ui, id.with("shape"), words.group_shape_choice());
        if let Some(picked) = picked
            && let Some(shape) = GROUP_SHAPES.get(picked)
            && let Some(keep) = processor.choose(*shape)
        {
            state.remember(keep);
        }
    }
    let mut y = top + TOP + over + GAP;

    // The groups, a row of them at a time, each row's parts lined up.
    let columns = abreast(width, groups, processor);
    #[expect(clippy::cast_precision_loss, reason = "four columns at the most")]
    let wide = (width - (columns as f32 - 1.0) * SEAM) / columns as f32;
    let groups_top = y;
    let mut drawn = Vec::new();
    for chunk in groups.chunks(columns) {
        let parts = chunk
            .iter()
            .map(|group| group::parts(painter, wide, group, processor.shape, palette, words))
            .fold(Parts::default(), Parts::max);
        let tall = parts.height();
        for (at, group) in chunk.iter().enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "four columns at the most")]
            let x = left + at as f32 * (wide + SEAM);
            drawn.push((
                Rect::from_min_size(pos2(x, y), vec2(wide, tall)),
                parts,
                group,
            ));
        }
        y += tall + SEAM;
    }
    if !groups.is_empty() {
        y -= SEAM;
    }
    // The stage stands on the card's own ground (`bg_panel`); the seam's
    // colour is behind the groups.
    if y > groups_top {
        painter.rect_filled(
            crate::shell::snapped(
                ui,
                Rect::from_min_max(pos2(left, groups_top), pos2(left + width, y)),
            ),
            0.0,
            palette.line_soft,
        );
    }
    for (rect, parts, group) in drawn {
        group::show(
            ui,
            id.with(group.key),
            rect,
            parts,
            group,
            processor.shape,
            palette,
            words,
            state,
        );
    }
    y + BOTTOM - top
}
