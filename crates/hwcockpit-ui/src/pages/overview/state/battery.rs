// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The battery's part of the system state (ADR-0276), the band's second, right
//! after the warmest reading, where the service reads a battery; no part on a
//! desktop.
//!
//! **What it shows** is what the battery's card on the overview showed
//! (ADR-0186), and a bar: drawn as the warmest reading is, a big reading
//! (`hero.rs`) - its label "AKKU", the charge level large, the bar of the
//! battery's page under the figure (`track` in `pages/network/parts.rs`), what
//! the battery is doing in words with "Kritisch" behind it where Windows says
//! so, as the card had it, and under that the time left, only while it
//! discharges and Windows knows one (`battery_view` in `crate::battery`). The
//! rate, the wear and the cycles stay on the page.
//!
//! **Several batteries**: under the label one line each - "Akku 1" and its
//! level, in the look of the memory's list of parts
//! (`pages/overview/memory.rs`) - with what it is doing and its time left under
//! it as the one battery has them; no large figure, and so no bar under one.
//!
//! **The way to the page**: the label leads to the page "Akku", as the card's
//! name did - a link to a screen reader named "Seite „Akku“ öffnen", pressed by
//! the pointer or by Enter (`hero::show_name`).
//!
//! **Its width**: as narrow as the warmest reading's part, which its content
//! fits (`lay` in `state.rs`); its bar is never wider than the part is in the
//! row, also where the parts stand under one another.
//!
//! **Where it stands in the row** (ADR-0277, `beside_fits` in `state.rs`):
//! beside the warmest reading while the loop's part keeps as many columns
//! of its cards as without it and every part its least width; under the
//! warmest reading otherwise, in its column and at its width.

use egui::{Id, Painter, Rect, Ui, pos2, vec2};

use super::super::hero::{self, Extra, Hero, PAD_BOTTOM, PAD_TOP, PAD_X, caps};
use super::hero_width;
use crate::battery::BatteryView;
use crate::look::{Palette, size};
use crate::shell::State;
use crate::shell::route::Page;
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;

/// The gap between a battery's name and its level on its line (7 px, as
/// between a part's name and its figure in the memory's list).
const NAME_GAP: f32 = 7.0;

/// The gap between two batteries' lines and what stands under each (6 px).
const BATTERY_GAP: f32 = 6.0;

/// One battery as its part says it.
pub(super) struct Battery {
    /// What the battery's page and its card said of it.
    pub(super) view: BatteryView,
    /// What it is doing, with "Kritisch" behind it where Windows says so,
    /// as the card said it.
    pub(super) doing: String,
}

impl Battery {
    /// The battery as `view` says it.
    pub(super) fn of(view: BatteryView) -> Self {
        let doing = match &view.critical {
            None => view.state.clone(),
            Some(critical) => format!("{} · {critical}", view.state),
        };
        Self { view, doing }
    }
}

/// The one battery as a big reading: its label the word for the battery,
/// not numbered.
fn hero_of<'a>(battery: &'a Battery, words: &'a dyn Words) -> Hero<'a> {
    Hero {
        name: words.battery(),
        value: battery.view.fill,
        kind: "level",
        note: Some(&battery.doing),
        quality: None,
        last: true,
    }
}

/// What the one battery's big reading has besides: the way to the page, the
/// bar - the level held to its two ends, as the page's bar holds it; the
/// figure says it as it came -, and the time left.
fn extra_of(battery: &Battery) -> Extra<'_> {
    Extra {
        page: Some(Page::Battery),
        bar: battery.view.fill.map(|level| level.clamp(0.0, 100.0)),
        then: battery.view.remaining.as_deref(),
    }
}

/// A battery's line among several: its name, its level.
fn line_of(painter: &Painter, battery: &Battery, palette: &Palette) -> (Text, Text) {
    (
        Text::new(
            painter,
            &battery.view.title,
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_dim,
        ),
        Text::new(
            painter,
            &battery.view.level,
            Face::Mono,
            size::SMALL,
            0.0,
            palette.ink,
        ),
    )
}

/// What stands under a battery's line or its figure: what it is doing, and
/// its time left where it has one.
fn notes_of(battery: &Battery) -> impl Iterator<Item = &str> {
    std::iter::once(battery.doing.as_str()).chain(battery.view.remaining.as_deref())
}

/// A note in the small faint type of a big reading's note.
fn note(painter: &Painter, said: &str, palette: &Palette) -> Text {
    Text::new(
        painter,
        said,
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    )
}

/// How wide the part's content wants to be, its padding included.
pub(super) fn width(
    painter: &Painter,
    batteries: &[Battery],
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    match batteries {
        [] => 0.0,
        [one] => {
            let then = one.view.remaining.as_deref().map_or(0.0, |then| {
                note(painter, then, palette).width() + 2.0 * PAD_X
            });
            hero_width(painter, &hero_of(one, words), palette, words).max(then)
        }
        several => {
            let label = caps(painter, words.battery(), palette).width();
            let widest = several
                .iter()
                .map(|battery| {
                    let (name, level) = line_of(painter, battery, palette);
                    let notes = notes_of(battery)
                        .map(|said| note(painter, said, palette).width())
                        .fold(0.0, f32::max);
                    (name.width() + NAME_GAP + level.width()).max(notes)
                })
                .fold(label, f32::max);
            widest + 2.0 * PAD_X
        }
    }
}

/// How tall one battery's line and what stands under it come out.
fn block_height(battery: &Battery) -> f32 {
    let small = line_height(size::SMALL);
    #[expect(clippy::cast_precision_loss, reason = "two notes at the most")]
    let notes = notes_of(battery).count() as f32;
    small + notes * (1.0 + small)
}

/// How tall the part comes out, its padding included.
pub(super) fn height(
    painter: &Painter,
    batteries: &[Battery],
    now: u64,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    match batteries {
        [] => 0.0,
        [one] => hero::height_with(
            painter,
            &hero_of(one, words),
            &extra_of(one),
            now,
            palette,
            words,
        ),
        several => {
            let small = line_height(size::SMALL);
            #[expect(clippy::cast_precision_loss, reason = "a few batteries")]
            let gaps = BATTERY_GAP * several.len().saturating_sub(1) as f32;
            PAD_TOP
                + small
                + 1.0
                + several.iter().map(block_height).sum::<f32>()
                + gaps
                + PAD_BOTTOM
        }
    }
}

/// Draws the part from the top of `rect`, no wider than `most`: the width
/// it has in the row, which its bar keeps where the parts stand under one
/// another.
#[expect(
    clippy::too_many_arguments,
    reason = "the part, its place, the moment and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    most: f32,
    batteries: &[Battery],
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) {
    let rect = Rect::from_min_size(rect.min, vec2(rect.width().min(most), rect.height()));
    match batteries {
        [] => {}
        [one] => {
            hero::show_with(
                ui,
                id,
                rect,
                &hero_of(one, words),
                &extra_of(one),
                now,
                palette,
                words,
                state,
            );
        }
        several => {
            let painter = ui.painter().clone();
            let small = line_height(size::SMALL);
            let left = rect.min.x + PAD_X;
            let right = rect.max.x - PAD_X;
            let mut y = rect.min.y + PAD_TOP;
            hero::show_name(
                ui,
                id,
                left,
                y,
                words.battery(),
                Some(Page::Battery),
                palette,
                state,
            );
            y += small + 1.0;
            for (at, battery) in several.iter().enumerate() {
                if at > 0 {
                    y += BATTERY_GAP;
                }
                // The name, and the level at the line's far end, as the
                // memory's list sets a part's figure.
                let (name, level) = line_of(&painter, battery, palette);
                name.paint_in_line(&painter, pos2(left, y), small);
                level.paint_in_line(&painter, pos2(right - level.width(), y), small);
                y += small;
                for said in notes_of(battery) {
                    y += 1.0;
                    note(&painter, said, palette).paint_in_line(&painter, pos2(left, y), small);
                    y += small;
                }
            }
        }
    }
}
