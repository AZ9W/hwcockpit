// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The load as a surface: one bar per direction under the heading "Auslastung" and its mark.
//!
//! **A bar only where there is a scale.** A throughput has no upper bound
//! of its own; the one end it has is the speed of the link, a property of
//! the link the driver reports (`page-layout.md`, 3). So a bar is drawn
//! where the driver names a speed, the speed stands under it in words, and
//! where it names none the bar is left out and a sentence says why. What the
//! bar is filled with is the load the service worked out, not a share this
//! page divides for itself; an empty track would read as nought, so the fill
//! is drawn only where there is a reading.
//!
//! The mark beside the heading opens its sheet (`NETWORK_LOAD_WHY`,
//! `explain.rs`).

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Id, Ui, pos2};

use super::parts::{self, Sub, TRACK, note_line, notes, paint_lines};
use super::reckoning::{Seen, bounded};
use crate::look::{Palette, SPACE, size};
use crate::pages::overview::drives::mono_ch;
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;

/// The group's padding (10 px above, 14 px beside,
/// 12 px below) and the gap between its parts (8 px).
const PAD_TOP: f32 = SPACE[4];
const PAD_SIDE: f32 = SPACE[6];
const PAD_BOTTOM: f32 = SPACE[5];
const GAP: f32 = SPACE[3];

/// The gap between a bar's parts (4 px).
const BAR_GAP: f32 = SPACE[1];

/// One direction's bar, as the group draws it.
struct Way<'a> {
    name: &'a str,
    slot: usize,
    load: Option<f64>,
    bits: Option<u64>,
}

fn ways_of<'a>(seen: &Seen, words: &'a dyn Words) -> [Way<'a>; 2] {
    [
        Way {
            name: words.network_in(),
            slot: 1,
            load: seen.load_in,
            bits: seen.scale_in,
        },
        Way {
            name: words.network_out(),
            slot: 2,
            load: seen.load_out,
            bits: seen.scale_out,
        },
    ]
}

/// Whether the driver names a speed either way: no bar at all otherwise.
fn scaled(seen: &Seen) -> bool {
    seen.scale_in.is_some() || seen.scale_out.is_some()
}

fn heading(words: &dyn Words) -> Sub<'_> {
    Sub {
        words: words.network_load(),
        explain: true,
        ..Sub::default()
    }
}

/// Draws the group from `left` and `top`, `width` wide; says how tall it
/// came out, its padding included.
#[expect(
    clippy::too_many_arguments,
    reason = "the group's place, what it draws and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    seen: &Seen,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let x = left + PAD_SIDE;
    let inner = width - 2.0 * PAD_SIDE;
    let mut y = top + PAD_TOP;
    y += parts::sub(
        ui,
        id.with("sub"),
        x,
        x + inner,
        y,
        &heading(words),
        palette,
        state,
    );
    y += GAP;
    let painter = ui.painter().clone();
    if scaled(seen) {
        for (index, way) in ways_of(seen, words).iter().enumerate() {
            if index > 0 {
                y += GAP;
            }
            y += bar(ui, x, y, inner, way, palette, words);
        }
    } else {
        let said = notes(&painter, words.network_no_scale(), inner, palette);
        y += paint_lines(&painter, &said, x, y, note_line());
    }
    y + PAD_BOTTOM - top
}

/// One direction's bar from `x` and `top`: the rail with its name and its
/// load - no unit beside a dash, a dash is not measured in per cent -, and
/// under it the track and its scale, or the sentence that the driver names
/// no speed for it. Says how tall it came out.
fn bar(
    ui: &Ui,
    x: f32,
    top: f32,
    width: f32,
    way: &Way<'_>,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let painter = ui.painter();
    let line = line_height(size::BODY);
    let name = Text::new(
        painter,
        way.name,
        Face::Body,
        size::NOTE,
        0.0,
        palette.ink_dim,
    );
    let figure = Text::new(
        painter,
        &words.reading(way.load, "load"),
        Face::Mono,
        size::BODY,
        0.0,
        if way.load.is_some() {
            palette.ink
        } else {
            palette.ink_faint
        },
    );
    let unit = way.load.map(|_| {
        Text::new(
            painter,
            &words.unit("load", None),
            Face::Body,
            size::TEXT,
            0.0,
            palette.ink_faint,
        )
    });
    // The figure and its unit with the blank between them, against the
    // right edge, on one baseline with the name.
    let baseline = top + figure.baseline_in(line);
    let value_wide = figure.width()
        + unit
            .as_ref()
            .map_or(0.0, |unit| mono_ch(size::BODY) + unit.width());
    name.paint_on_baseline(painter, x, baseline);
    let value_x = x + width - value_wide;
    figure.paint_on_baseline(painter, value_x, baseline);
    if let Some(unit) = &unit {
        unit.paint_on_baseline(
            painter,
            value_x + figure.width() + mono_ch(size::BODY),
            baseline,
        );
    }
    let mut y = top + line + BAR_GAP;
    if let Some(bits) = way.bits {
        parts::track(
            ui,
            x,
            y,
            width,
            way.load.map(bounded),
            palette.series[way.slot - 1],
            palette,
        );
        y += TRACK + BAR_GAP;
        let scale = Text::new(
            painter,
            &words.network_scale(bits),
            Face::Body,
            size::CAPS,
            0.0,
            palette.ink_faint,
        );
        scale.paint_in_line(painter, pos2(x, y), line_height(size::CAPS));
        y += line_height(size::CAPS);
    } else {
        let said = notes(painter, words.network_no_scale_way(), width, palette);
        y += paint_lines(painter, &said, x, y, note_line());
    }
    y - top
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(scale_in: Option<u64>, scale_out: Option<u64>) -> Seen {
        Seen {
            into: Some(1.0),
            out: Some(1.0),
            data_in: None,
            data_out: None,
            load_in: Some(0.0),
            load_out: Some(0.0),
            scale_in,
            scale_out,
            recorded: true,
            peak: 1.0,
        }
    }

    /// Measured on 2026-10-31: the group 153.61
    /// px with its two bars of 49.52 under a heading with its mark.
    #[test]
    fn the_group_is_as_tall_as_measured() {
        let ctx = crate::charts::testing::context();
        let speech = crate::words::Speech::default();
        let mut state = State::from_preferences(&crate::preferences::Preferences::default());
        let mut tall = (0.0, 0.0);
        crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
            let gigabit = Some(1_000_000_000);
            let mut drawn = |seen: &Seen| {
                show(
                    ui,
                    Id::NULL,
                    0.0,
                    0.0,
                    975.0,
                    seen,
                    &crate::look::DARK,
                    &*speech,
                    &mut state,
                )
            };
            tall = (drawn(&seen(gigabit, gigabit)), drawn(&seen(None, None)));
        });
        assert!((tall.0 - 153.61).abs() < 0.02, "{tall:?}");
        // No speed either way: the sentence in the bars' place.
        assert!(tall.1 < tall.0, "{tall:?}");
    }
}
