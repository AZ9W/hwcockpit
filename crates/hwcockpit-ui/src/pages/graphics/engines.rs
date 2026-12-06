// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The engines of a graphics unit as a group of its card (ADR-0134,
//! ADR-0024).
//!
//! A row per engine - its name, cut with its whole behind a tip where the
//! column is too narrow, its reading held to the room of "100,0", and its
//! bar with the hour behind it -, the engines that did nothing in the last
//! hour as one line that opens to show them, in the same columns. Whether
//! the line is open is the page's own and kept nowhere: closed every time
//! the page opens ([`super::Graphics`]).
//!
//! Measured on 2026-10-31: a row of 24.30 px,
//! padded 2 and 14, its columns 10 apart; the bar 6 high in the row's
//! middle; the line 24.30, its triangle 6 wide and its words 6 after it.

use egui::{Color32, CursorIcon, Id, Painter, Rect, Sense, Ui, pos2, vec2};

use super::group::{self, Frame, SIDE};
use super::unit::{Engine, engine_figures_of, engine_range_of, folded_of};
use crate::components::clipped::Clipped;
use crate::look::{Palette, SPACE, TARGET, size};
use crate::pages::sensors::glyphs;
use crate::shell::access::Told;
use crate::shell::focus::{Ring, activated};
use crate::shell::text::{Face, Text, baseline_in, line_height};
use crate::shell::{State, radius, snapped};
use crate::words::Words;

/// A row's padding above and below (2 px), and the gap between its
/// columns (10 px).
const ROW_PAD: f32 = SPACE[0];
const COLUMN_GAP: f32 = SPACE[4];

/// The least the bar's column is wide; it takes the rest.
const BAR_LEAST: f32 = 24.0;

/// The bar: 6 px with a corner of 3.
const BAR: f32 = 6.0;

/// The fold's triangle: 6 px wide and 8 high, and the gap after it (6 px).
const TRIANGLE_WIDE: f32 = 6.0;
const TRIANGLE_HIGH: f32 = 8.0;
const TRIANGLE_GAP: f32 = SPACE[2];

/// A row's height: the body's line and its padding.
fn row_height() -> f32 {
    line_height(size::BODY) + 2.0 * ROW_PAD
}

/// The fold's line: at least `TARGET`, its words padded 2 px.
fn fold_height() -> f32 {
    TARGET.max(line_height(size::BODY) + 2.0 * ROW_PAD)
}

/// The group's frame.
pub(super) fn frame<'a>(engines: &[Engine], tone: Color32, words: &'a dyn Words) -> Frame<'a> {
    Frame {
        name: words.graphics_load(),
        // The engines' load: the kind's glyph.
        glyph: glyphs::of_kind("load"),
        tone: Some(tone),
        unit: Some("%"),
        count: Some(words.engine_count(engines.len())),
        range: engine_range_of(engines, words),
        note: group::note_with_legend(Some(words.engine_scale().to_owned()), words),
    }
}

/// How tall the picture comes out: the rows, the line, and behind it the
/// rested engines where it is open.
pub(super) fn height(engines: &[Engine], open: bool) -> f32 {
    let (shown, rested) = folded_of(engines);
    #[expect(clippy::cast_precision_loss, reason = "a dozen engines")]
    let rows = shown.len() as f32 * row_height();
    if rested.is_empty() {
        return rows;
    }
    #[expect(clippy::cast_precision_loss, reason = "a dozen engines")]
    let behind = if open {
        rested.len() as f32 * row_height()
    } else {
        0.0
    };
    rows + fold_height() + behind
}

/// The columns of the list: the names', the figures' and the bars'.
struct Columns {
    name: f32,
    value: f32,
    bar: f32,
}

fn columns(
    painter: &Painter,
    drawn: &[&Engine],
    figures: usize,
    inner: f32,
    palette: &Palette,
) -> Columns {
    let zero = Text::new(painter, "0", Face::Mono, size::BODY, 0.0, palette.ink).width();
    #[expect(clippy::cast_precision_loss, reason = "a few characters")]
    let held = figures as f32 * zero;
    let value = drawn
        .iter()
        .map(|engine| {
            Text::new(
                painter,
                &engine.figure,
                Face::Mono,
                size::BODY,
                0.0,
                palette.ink,
            )
            .width()
        })
        .fold(held, f32::max);
    let widest = drawn
        .iter()
        .map(|engine| {
            Text::new(
                painter,
                &engine.name,
                Face::Body,
                size::BODY,
                0.0,
                palette.ink,
            )
            .width()
        })
        .fold(0.0, f32::max);
    let name = widest
        .min(inner - 2.0 * COLUMN_GAP - value - BAR_LEAST)
        .max(0.0);
    Columns {
        name,
        value,
        bar: (inner - 2.0 * COLUMN_GAP - value - name).max(0.0),
    }
}

/// Draws the picture from `top` in a group `rect` wide; `open` is whether
/// the line of the rested engines is open, and is turned by its press.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the picture's place, its engines, the line's state and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    top: f32,
    engines: &[Engine],
    tone: Color32,
    open: &mut bool,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) {
    let painter = ui.painter();
    let (shown, rested) = folded_of(engines);
    let mut drawn: Vec<&Engine> = shown.clone();
    if *open {
        drawn.extend(rested.iter().copied());
    }
    let inner = group::inner(rect.width());
    let columns = columns(
        painter,
        &drawn,
        engine_figures_of(engines, words),
        inner,
        palette,
    );
    let left = rect.min.x + SIDE;
    let mut y = top;
    // The children of the list, counted from one for the stripes, every
    // other one striped: the line is one of them.
    let mut child = 0_usize;
    for engine in &shown {
        child += 1;
        row(
            ui, id, rect, left, y, child, engine, &columns, tone, palette, state,
        );
        y += row_height();
    }
    if rested.is_empty() {
        return;
    }
    child += 1;
    // The line, a button that discloses, with its expanded state.
    let said = Text::new(
        painter,
        &words.engines_rested(rested.len(), !shown.is_empty()),
        Face::Body,
        size::BODY,
        0.0,
        palette.ink_dim,
    );
    let tall = fold_height();
    let button = Rect::from_min_size(
        pos2(left, y),
        vec2(TRIANGLE_WIDE + TRIANGLE_GAP + said.width(), tall),
    );
    let response = ui
        .interact(button, id.with("fold"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    state.focus.stop(ui, &response, Ring::around(button, 0.0));
    // The quiet engines' fold, named by its words, open or not.
    Told::button(said.text()).expanded(*open).on(ui, &response);

    if activated(ui, &response, false) {
        *open = !*open;
    }
    let ink = if response.hovered() {
        palette.ink
    } else {
        palette.ink_dim
    };
    let middle = y + tall / 2.0;
    // Turned a quarter, pointing down, over `DUR` with `EASE_OUT`, at once
    // where Windows asks for no animation.
    let turned = [
        pos2(
            left + TRIANGLE_WIDE / 2.0 - TRIANGLE_HIGH / 2.0,
            middle - TRIANGLE_WIDE / 2.0,
        ),
        pos2(
            left + TRIANGLE_WIDE / 2.0 + TRIANGLE_HIGH / 2.0,
            middle - TRIANGLE_WIDE / 2.0,
        ),
        pos2(left + TRIANGLE_WIDE / 2.0, middle + TRIANGLE_WIDE / 2.0),
    ];
    let closed = [
        pos2(left, middle - TRIANGLE_HIGH / 2.0),
        pos2(left + TRIANGLE_WIDE, middle),
        pos2(left, middle + TRIANGLE_HIGH / 2.0),
    ];
    let share = crate::look::turned(
        ui.ctx(),
        id.with("chevron"),
        *open,
        crate::look::DUR,
        crate::look::ease_out,
    );
    let points = crate::look::turning(
        &closed,
        &turned,
        pos2(left + TRIANGLE_WIDE / 2.0, middle),
        share,
    );
    painter.add(egui::Shape::convex_polygon(points, ink, egui::Stroke::NONE));
    let line = line_height(size::BODY);
    Text::new(painter, said.text(), Face::Body, size::BODY, 0.0, ink).paint_on_baseline(
        painter,
        left + TRIANGLE_WIDE + TRIANGLE_GAP,
        middle - line / 2.0 + baseline_in(Face::Body, size::BODY, line),
    );
    y += tall;
    if *open {
        for engine in &rested {
            child += 1;
            row(
                ui, id, rect, left, y, child, engine, &columns, tone, palette, state,
            );
            y += row_height();
        }
    }
}

/// One engine's row: its name, its figure and its bar, on the stripe of an
/// even child.
#[expect(
    clippy::too_many_arguments,
    reason = "the row's place, its engine, the columns and the frame's state"
)]
fn row(
    ui: &Ui,
    id: Id,
    rect: Rect,
    left: f32,
    y: f32,
    child: usize,
    engine: &Engine,
    columns: &Columns,
    tone: Color32,
    palette: &Palette,
    state: &mut State,
) {
    let painter = ui.painter();
    let tall = row_height();
    if child.is_multiple_of(2) {
        painter.rect_filled(
            snapped(
                ui,
                Rect::from_min_size(pos2(rect.min.x, y), vec2(rect.width(), tall)),
            ),
            0.0,
            palette.bg_row,
        );
    }
    let silent = engine.value.is_none();
    let ink = if silent {
        palette.ink_faint
    } else {
        palette.ink
    };
    let line = line_height(size::BODY);
    let baseline = y + ROW_PAD + baseline_in(Face::Body, size::BODY, line);
    let name = Clipped::new(
        painter,
        &engine.name,
        Face::Body,
        size::BODY,
        0.0,
        ink,
        columns.name,
    );
    name.show(
        ui,
        id.with(("engine", &engine.id)),
        left,
        baseline,
        line,
        palette,
        state,
    );
    let figure = Text::new(painter, &engine.figure, Face::Mono, size::BODY, 0.0, ink);
    let value_x = left + columns.name + COLUMN_GAP;
    figure.paint_on_baseline(
        painter,
        value_x + columns.value - figure.width(),
        y + ROW_PAD + baseline_in(Face::Mono, size::BODY, line),
    );
    let bar = Rect::from_min_size(
        pos2(value_x + columns.value + COLUMN_GAP, y + (tall - BAR) / 2.0),
        vec2(columns.bar, BAR),
    );
    paint_bar(
        ui,
        bar,
        engine.fill,
        engine.span.map(|span| (span.from, span.width)),
        tone,
        palette,
    );
}

/// A bar: the sunken field, the hour's reach in the tone at 30 %, and the
/// reading now in the tone itself; shared with the memory's rows.
pub(super) fn paint_bar(
    ui: &Ui,
    bar: Rect,
    fill: Option<f64>,
    span: Option<(f64, f64)>,
    tone: Color32,
    palette: &Palette,
) {
    let painter = ui.painter();
    let field = snapped(ui, bar);
    painter.rect_filled(field, radius(3.0), palette.bg_sunken);
    // The bar's edge in a contrast theme, as on the memory's bars.
    crate::look::track_edge(painter, field, 3.0, palette);
    let clip = painter.with_clip_rect(field.intersect(painter.clip_rect()));
    #[expect(clippy::cast_possible_truncation, reason = "shares in per cent")]
    let along = |share: f64| bar.width() * (share / 100.0) as f32;
    if let Some((from, width)) = span {
        let reach = Rect::from_min_size(
            pos2(bar.min.x + along(from), bar.min.y),
            vec2(along(width), bar.height()),
        );
        // The tone at 30 % over nothing, mixed in Oklab; the reach in
        // `GrayText` in a contrast theme, where it has been this hour.
        let shade = match palette.forced {
            Some(system) => system.gray_text,
            None => Color32::from_rgba_unmultiplied(tone.r(), tone.g(), tone.b(), 77),
        };
        clip.rect_filled(reach, 0.0, shade);
    }
    if let Some(fill) = fill {
        let solid = Rect::from_min_size(bar.min, vec2(along(fill), bar.height()));
        clip.rect_filled(solid, radius(3.0), tone);
    }
}
