// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The chiplets as a card of their own, on AMD where the processor reports
//! chiplets instead of cores (ADR-0045).
//!
//! The head names them and counts them, with the order they stand in at the
//! far end; a row per chiplet - its name cut short with its whole behind it,
//! its reading with the unit - and the sentence that these are Tdie and not
//! the Tctl of the processor's reading (ADR-0046). No bars: there is no
//! limit the chip reports to draw a chiplet against.

use egui::{Id, Rect, Ui, pos2, vec2};

use crate::components::clipped::Clipped;
use crate::components::panel;
use crate::components::tag::Tag;
use crate::look::{Palette, SPACE, size};
use crate::pages::overview::head::{self, Head, Inline};
use crate::pages::sensors::glyphs;
use crate::processor::Chiplet;
use crate::shell::State;
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// The sentence's line, 1.5 times its size.
fn note_line() -> f32 {
    (size::SMALL * 1.5 * 64.0).floor() / 64.0
}

/// Draws the card in `rect`'s width from its top; says how tall it came out,
/// its frame included.
#[expect(
    clippy::too_many_lines,
    reason = "the head, the rows and the sentence in the order they stand"
)]
pub(super) fn show(
    ui: &Ui,
    rect: Rect,
    chiplets: &[Chiplet],
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let id = Id::NULL.with("processor-chiplets");
    let painter = ui.painter();
    let ground = panel::ground(ui);
    let inner = Rect::from_min_size(rect.min + vec2(1.0, 1.0), vec2(rect.width() - 2.0, 0.0));
    let count = Tag::new(
        painter,
        &words.chiplet_count(chiplets.len()),
        palette.accent,
        palette.line,
    )
    .tabular(painter);
    let placed = head::show(
        ui,
        id.with("head"),
        inner,
        &Head {
            name: words.cpu_chiplets(),
            // A card of the chiplets' temperatures: the kind's glyph.
            glyph: glyphs::of_kind("temperature"),
            aside: Some(words.cpu_parts_order()),
            badges: vec![Inline::of(count.width(), count.height(), count.baseline())],
            // The card's heading.
            heading: Some(2),
            ..Head::default()
        },
        palette,
        state,
    );
    if let Some(at) = placed.badges.first() {
        count.show(ui, id.with("count"), *at, None, palette, state);
    }

    // The body: padded 10 px, 14 px and 12 px, its parts
    // 8 px apart.
    let left = inner.min.x + SPACE[6];
    let width = inner.width() - 2.0 * SPACE[6];
    let mut y = inner.min.y + placed.height + SPACE[4];
    let line = line_height(size::BODY);
    let tall = line + 2.0 * SPACE[0];
    let mono_space = Text::new(painter, " ", Face::Mono, size::BODY, 0.0, palette.ink).width();
    // The values first, for the names' column takes what they leave.
    let values: Vec<(Text, Option<Text>)> = chiplets
        .iter()
        .map(|part| {
            let silent = part.value.is_none();
            (
                Text::new(
                    painter,
                    &words.reading(part.value, "temperature"),
                    Face::Mono,
                    size::BODY,
                    0.0,
                    if silent {
                        palette.ink_faint
                    } else {
                        palette.ink
                    },
                ),
                part.value.map(|value| {
                    Text::new(
                        painter,
                        &words.unit("temperature", Some(value)),
                        Face::Body,
                        size::SMALL,
                        0.0,
                        palette.ink_faint,
                    )
                }),
            )
        })
        .collect();
    let value_width = |value: &(Text, Option<Text>)| {
        value.0.width()
            + value
                .1
                .as_ref()
                .map_or(0.0, |unit| mono_space + unit.width())
    };
    let widest = values.iter().map(value_width).fold(0.0, f32::max);
    let room = (width - widest - SPACE[4]).max(0.0);
    for (index, (part, value)) in chiplets.iter().zip(&values).enumerate() {
        let row = Rect::from_min_size(pos2(inner.min.x, y), vec2(inner.width(), tall));
        if index % 2 == 1 {
            painter.rect_filled(snapped(ui, row), 0.0, palette.bg_row);
        }
        let baseline = y
            + SPACE[0]
            + Text::new(painter, " ", Face::Body, size::BODY, 0.0, palette.ink).baseline_in(line);
        let lead = Clipped::new(
            painter,
            &part.name,
            Face::Body,
            size::BODY,
            0.0,
            if part.value.is_none() {
                palette.ink_faint
            } else {
                palette.ink
            },
            room,
        );
        lead.show(
            ui,
            id.with(("lead", index)),
            left,
            baseline,
            line,
            palette,
            state,
        );
        let mut x = left + width - value_width(value);
        value.0.paint_on_baseline(painter, x, baseline);
        x += value.0.width() + mono_space;
        if let Some(unit) = &value.1 {
            unit.paint_on_baseline(painter, x, baseline);
        }
        y += tall;
    }
    y += SPACE[3];
    for text in wrapped(
        painter,
        words.chiplet_tdie(),
        Face::Body,
        size::SMALL,
        palette.ink_faint,
        width,
        0.0,
    ) {
        text.paint_in_line(painter, pos2(left, y), note_line());
        y += note_line();
    }
    y += SPACE[5];
    let height = y + 1.0 - rect.min.y;
    let whole = Rect::from_min_size(rect.min, vec2(rect.width(), height));
    panel::frame(ui, ground, whole, palette);
    super::region(ui, id.with("card"), words.cpu_chiplets(), whole);
    height
}
