// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The one big reading under a card's head.
//!
//! Its name in the small capitals of the labels, the figure at `size::BIG`
//! in the mono face with its unit small beside it and the mark of a stale
//! value behind, and a line of explanation under it. A reading that is not
//! there says so in words, "Gerade kein gültiger Messwert.", with the
//! sentence that says why behind it: a dash this large would read as a
//! measurement.
//!
//! As wide as the card, 10 px above,
//! 12 px beside, 11 px below, a line of `line_soft` under it unless
//! it is the card's last part.
//!
//! **What the battery's part of the band has besides** (ADR-0276,
//! [`Extra`]): its name a link to the battery's page, as a card's name is
//! (`head.rs`); the bar of the battery's page under the figure
//! (`pages/network/parts.rs`, `track`); and a second line under the note.

use egui::{CornerRadius, CursorIcon, Id, Painter, Rect, Sense, Ui, pos2, vec2};
use hwcockpit_ipc::ValueQuality;

use crate::components::hint;
use crate::components::value_mark::ValueMark;
use crate::look::{self, Palette, size};
use crate::pages::network::parts::{TRACK, track};
use crate::quality::{figure_why, last_of};
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::{Landing, Ring};
use crate::shell::route::Page;
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;

/// The padding above the name (10 px), beside it (12 px), and
/// under the last line (11 px).
pub(crate) const PAD_TOP: f32 = look::SPACE[4];
pub(crate) const PAD_X: f32 = look::SPACE[5];
pub(crate) const PAD_BOTTOM: f32 = 11.0;

/// The room over the bar under the figure and under it (4 px each).
const BAR_GAP: f32 = look::SPACE[1];

/// The gap between the figure and its unit (5 px).
const BIG_GAP: f32 = 5.0;

/// The labels' letters 0.08 em apart, at `size::SMALL`.
pub(crate) const CAPS_SPACING: f32 = 0.08 * size::SMALL;

/// A big reading.
#[derive(Debug, Clone, Default)]
pub(crate) struct Hero<'a> {
    /// The name over the figure.
    pub(crate) name: &'a str,
    /// The reading; nothing where this cycle has none.
    pub(crate) value: Option<f64>,
    /// Which quantity it is, for the words and the unit.
    pub(crate) kind: &'a str,
    /// The line of explanation under the figure, where there is one.
    pub(crate) note: Option<&'a str>,
    /// What the frame says of a reading that is not valid.
    pub(crate) quality: Option<&'a ValueQuality>,
    /// Whether it is the card's last part, with no line under it.
    pub(crate) last: bool,
}

/// What the battery's part of the band has besides (ADR-0276).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Extra<'a> {
    /// The page the name leads to, where it leads to one: a link, told to a
    /// screen reader as a card's name is ("Seite „Akku“ öffnen").
    pub(crate) page: Option<Page>,
    /// How much of a bar under the figure the reading fills, in per cent,
    /// where it has one: none where the figure is missing.
    pub(crate) bar: Option<f64>,
    /// A second line under the note, where there is one.
    pub(crate) then: Option<&'a str>,
}

/// The line box of the figure, 1.1 times `size::BIG`.
fn figure_line() -> f32 {
    (size::BIG * 1.1 * 64.0).floor() / 64.0
}

/// A label in the small capitals.
pub(crate) fn caps(painter: &Painter, name: &str, palette: &Palette) -> Text {
    Text::new(
        painter,
        &name.to_uppercase(),
        Face::Semibold,
        size::SMALL,
        CAPS_SPACING,
        palette.ink_faint,
    )
}

/// The figure's row, laid out: what it reaches over and under its
/// baseline.
fn big_row(painter: &Painter, figure: &Text, si: &Text, mark: Option<&ValueMark>) -> (f32, f32) {
    let line = figure_line();
    let small = line_height(size::SMALL);
    let mut above = figure.baseline_in(line).max(si.baseline_in(small));
    let mut below = (line - figure.baseline_in(line)).max(small - si.baseline_in(small));
    if let Some(mark) = mark {
        above = above.max(mark.baseline());
        below = below.max(mark.height() - mark.baseline());
    }
    let _ = painter;
    (above, below)
}

/// What the hero shows as its figure: this cycle's reading, or the last
/// value of a stale one (`shown`).
fn shown(hero: &Hero<'_>) -> Option<f64> {
    hero.value.or_else(|| last_of(hero.quality))
}

/// How tall it comes out, its line under it included.
pub(crate) fn height(
    painter: &Painter,
    hero: &Hero<'_>,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    height_with(painter, hero, &Extra::default(), now, palette, words)
}

/// The room the bar takes under the figure, where it has one: the bar and
/// the gap over it and under it.
fn bar_room(hero: &Hero<'_>, extra: &Extra<'_>) -> f32 {
    if extra.bar.is_some() && shown(hero).is_some() {
        BAR_GAP + TRACK + BAR_GAP
    } else {
        0.0
    }
}

/// How tall it comes out with what `extra` adds, its line under it
/// included.
pub(crate) fn height_with(
    painter: &Painter,
    hero: &Hero<'_>,
    extra: &Extra<'_>,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let small = line_height(size::SMALL);
    let row = match shown(hero) {
        None => line_height(size::BODY),
        Some(value) => {
            let figure = Text::new(
                painter,
                &words.reading(Some(value), hero.kind),
                Face::Mono,
                size::BIG,
                0.0,
                palette.ink,
            );
            let si = Text::new(
                painter,
                &words.unit(hero.kind, Some(value)),
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink_faint,
            );
            let mark = ValueMark::new(
                painter,
                hero.value,
                hero.quality,
                false,
                now,
                true,
                palette,
                words,
            );
            let (above, below) = big_row(painter, &figure, &si, mark.as_ref());
            above + below
        }
    };
    let note = hero.note.map_or(0.0, |_| 1.0 + small);
    let then = extra.then.map_or(0.0, |_| 1.0 + small);
    PAD_TOP
        + small
        + 1.0
        + row
        + bar_room(hero, extra)
        + note
        + then
        + PAD_BOTTOM
        + if hero.last { 0.0 } else { 1.0 }
}

/// Draws a big reading's name in the small capitals from `left`, `top`:
/// where it leads to a page, a link to it as a card's name is (`head.rs`) -
/// in `LinkText` in a contrast theme, underlined under the pointer and the
/// keyboard, named "Seite „Akku“ öffnen" by the name as it is written, not
/// as the capitals draw it, and opening the page with the main button or
/// Enter.
#[expect(
    clippy::too_many_arguments,
    reason = "the name, its place, its page and the frame's state"
)]
pub(crate) fn show_name(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    name: &str,
    page: Option<Page>,
    palette: &Palette,
    state: &mut State,
) {
    let painter = ui.painter();
    let small = line_height(size::SMALL);
    let Some(page) = page else {
        caps(painter, name, palette).paint_in_line(painter, pos2(left, top), small);
        return;
    };
    let text = Text::new(
        painter,
        &name.to_uppercase(),
        Face::Semibold,
        size::SMALL,
        CAPS_SPACING,
        palette.link(palette.ink_faint),
    );
    text.paint_in_line(painter, pos2(left, top), small);
    let rect = Rect::from_min_size(pos2(left, top), vec2(text.width(), small));
    let response = ui
        .interact(rect, id.with("name"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let focused = state.focus.stop(ui, &response, Ring::around(rect, 0.0));
    Told::link(&state.speech.open_page(name)).on(ui, &response);
    if response.hovered() || state.focus.visible(focused) {
        let baseline = top + text.baseline_in(small);
        let underline =
            Rect::from_min_size(pos2(left, baseline.round() + 1.0), vec2(text.width(), 1.0));
        painter.rect_filled(
            snapped(ui, underline),
            CornerRadius::ZERO,
            palette.link(palette.ink_faint),
        );
    }
    // A press with the main button or Enter opens the page, with a key held
    // as well; the middle button opens nothing (`follow`, `refuse`).
    if crate::shell::focus::activated(ui, &response, true) && state.go(page) {
        state.focus.land(ui, Landing::Title);
    }
}

/// Draws it from the top of `rect`, as wide as `rect`; says how tall it
/// came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the reading, its place, the moment and the frame's state"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    hero: &Hero<'_>,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    show_with(
        ui,
        id,
        rect,
        hero,
        &Extra::default(),
        now,
        palette,
        words,
        state,
    )
}

/// The same with what `extra` adds: its name a link, the bar under its
/// figure, its second line under the note.
#[expect(
    clippy::too_many_arguments,
    reason = "the reading, what it has besides, its place, the moment and the frame's state"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the name, the figure, the bar and the lines under it, in the order they stand"
)]
pub(crate) fn show_with(
    ui: &Ui,
    id: Id,
    rect: Rect,
    hero: &Hero<'_>,
    extra: &Extra<'_>,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let small = line_height(size::SMALL);
    let left = rect.min.x + PAD_X;
    let mut y = rect.min.y + PAD_TOP;
    show_name(ui, id, left, y, hero.name, extra.page, palette, state);
    y += small + 1.0;
    match shown(hero) {
        None => {
            let line = line_height(size::BODY);
            let text = Text::new(
                painter,
                words.no_reading(),
                Face::Body,
                size::BODY,
                0.0,
                palette.ink_faint,
            );
            let why = figure_why(None, hero.quality, now, words);
            hint::show(
                ui,
                id.with("missing"),
                &text,
                left,
                y + text.baseline_in(line),
                line,
                why.as_deref(),
                palette,
                state,
            );
            y += line;
        }
        Some(value) => {
            let figure = Text::new(
                painter,
                &words.reading(Some(value), hero.kind),
                Face::Mono,
                size::BIG,
                0.0,
                palette.ink,
            );
            let si = Text::new(
                painter,
                &words.unit(hero.kind, Some(value)),
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink_faint,
            );
            let mark = ValueMark::new(
                painter,
                hero.value,
                hero.quality,
                false,
                now,
                true,
                palette,
                words,
            );
            let (above, below) = big_row(painter, &figure, &si, mark.as_ref());
            let baseline = y + above;
            figure.paint_on_baseline(painter, left, baseline);
            let mut x = left + figure.width() + BIG_GAP;
            si.paint_on_baseline(painter, x, baseline);
            x += si.width() + BIG_GAP;
            if let Some(mark) = &mark {
                mark.show(
                    ui,
                    id.with("mark"),
                    pos2(x, baseline - mark.baseline()),
                    palette,
                    state,
                );
            }
            y += above + below;
            if let Some(share) = extra.bar {
                // A picture of the figure above it, as the battery's page
                // draws it: in the palette's first step, as wide as the
                // reading.
                y += BAR_GAP;
                track(
                    ui,
                    left,
                    y,
                    rect.width() - 2.0 * PAD_X,
                    Some(share),
                    palette.series[0],
                    palette,
                );
                y += TRACK + BAR_GAP;
            }
        }
    }
    for line in [hero.note, extra.then].into_iter().flatten() {
        y += 1.0;
        Text::new(
            painter,
            line,
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        )
        .paint_in_line(painter, pos2(left, y), small);
        y += small;
    }
    y += PAD_BOTTOM;
    if !hero.last {
        let rule = Rect::from_min_size(pos2(rect.min.x, y), vec2(rect.width(), 1.0));
        painter.rect_filled(snapped(ui, rule), CornerRadius::ZERO, palette.line_soft);
        y += 1.0;
    }
    y - rect.min.y
}
