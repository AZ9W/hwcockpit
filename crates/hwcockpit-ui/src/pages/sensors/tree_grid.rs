// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The sensors as a tree in the table: device › kind › sensor, the
//! favourites as a group of their own above the devices, each group folded
//! and unfolded with its count beside its name (ADR-0194); the tree's
//! arithmetic is `tree.rs`.
//!
//! # The columns
//!
//! The star, the sensor, the value, "Min (1 h)", "Max (1 h)", the eye. A
//! group's line has its name across the four in the middle, behind the
//! chevron that says whether it is open, in by its level, and neither star
//! nor eye. A device and the favourites in the weight of a name; a kind
//! small, in capitals and `ink_dim`, as the flat table sets its groups.
//! Between the chevron and the name a device's glyph in the accent and a
//! kind's in `ink_dim` (`glyphs.rs`); the favourites the outlined star, as
//! a device's. A kind's sensors stand flush under the kind's name, their
//! names beginning where it begins, and the favourites under "Favoriten"
//! alike (both decided on 2026-11-21, `name_left`).
//!
//! # The sort
//!
//! By a column's head, within each kind and among the favourites; the
//! devices and the kinds keep the service's order. It begins with none, and
//! a head pressed a third time goes back to it.
//!
//! # The keyboard: one stop, and the arrows
//!
//! The pattern of a tree grid (WAI-ARIA Authoring Practices, "Treegrid"):
//! the table is one stop of Tab, and the arrows walk it ([`Cursor`]). Up and
//! down from line to line, the head of the columns included; Home and End to
//! the first and the last; Right opens a folded group, goes to the first
//! line of an open one and into a sensor's line, to its star; Left folds an
//! open group, else goes to the group a line stands under, and inside a line
//! a cell back; Enter and Space fold or open a group, pick a sensor, and set
//! off the button the keyboard is on.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{CursorIcon, Id, Key, Rect, Sense, Ui, pos2, vec2};

use super::cells::{self, Columns, Given, Prepared, TREE_STEP, reach};
use super::glyphs;
use super::list::{Column, Pick, segments_of};
use super::sort_head::{self, Head};
use super::tree::{FAVOURITES, Holds, Line, Of, with_fold};
use super::{Event, Sensors};
use crate::look::{Palette, SPACE, size};
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::Ring;
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text};
use crate::words::Words;

/// The columns that sort, in the tree (`HEADINGS`).
const HEADINGS: [(Column, &str); 4] = [
    (Column::Name, "sensor"),
    (Column::Value, "value"),
    (Column::Low, "low"),
    (Column::High, "high"),
];

/// Where the keyboard is in the grid: a line by its key (`head` for the
/// head of the columns), and a stop inside it, or none for the line itself
/// (`current`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Cursor {
    pub(crate) row: String,
    pub(crate) stop: Option<usize>,
    /// After a press that took its line away: the place the line stood at
    /// and the cell, for the line that took its place (`settle`).
    pub(crate) settle: Option<(usize, Option<usize>)>,
}

/// The key of the head of the columns among the rows.
const HEAD: &str = "head";

/// A row of the grid as the keyboard walks it: its key, whether it is a
/// line of the tree, and how many stops it has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Walked {
    pub(crate) key: String,
    pub(crate) line: bool,
    pub(crate) stops: usize,
    /// The group it stands under.
    pub(crate) parent: Option<String>,
    /// For a group's line: whether it is open.
    pub(crate) open: Option<bool>,
}

/// The rows the keyboard walks: the head, then every line.
pub(crate) fn walked(lines: &[Line<'_>]) -> Vec<Walked> {
    let mut rows = vec![Walked {
        key: HEAD.to_owned(),
        line: false,
        stops: 6,
        parent: None,
        open: None,
    }];
    rows.extend(lines.iter().map(|line| match &line.holds {
        Holds::Group { open, .. } => Walked {
            key: line.key.clone(),
            line: true,
            stops: 0,
            parent: line.parent.clone(),
            open: Some(*open),
        },
        Holds::Sensor(_) => Walked {
            key: line.key.clone(),
            line: true,
            stops: 6,
            parent: line.parent.clone(),
            open: None,
        },
    }));
    rows
}

/// What a key in the grid comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Move {
    /// The keyboard to a row, on the line itself or a stop of it.
    To(String, Option<usize>),
    /// A group opened or folded.
    Toggle(String),
    /// The line or the stop the keyboard is on set off.
    Activate,
}

/// The line a key stands under: its group, and that group's device.
fn up_of(key: &str) -> Option<String> {
    if let Some(rest) = key.strip_prefix("sensor:") {
        return rest
            .rfind('#')
            .and_then(|at| rest.get(..at))
            .map(str::to_owned);
    }
    if let Some(rest) = key.strip_prefix("kind:") {
        return rest
            .rfind('|')
            .and_then(|at| rest.get(..at))
            .map(str::to_owned);
    }
    None
}

/// Where the keyboard stands: the row it was left on, or where that row
/// has gone the group it stood under, as far up as one is drawn, or else
/// the first line (`target`).
pub(crate) fn target(rows: &[Walked], cursor: &Cursor) -> Option<(usize, Option<usize>)> {
    let find = |key: &str| rows.iter().position(|row| row.key == key);
    if let Some(at) = find(&cursor.row) {
        let row = &rows[at];
        let stop = match cursor.stop {
            None if row.line => None,
            stop => Some(stop.unwrap_or(0).min(row.stops.saturating_sub(1))),
        };
        let stop = stop.filter(|_| row.stops > 0);
        return Some((at, stop));
    }
    let mut up = up_of(&cursor.row);
    while let Some(key) = up {
        if let Some(at) = find(&key) {
            return Some((at, None));
        }
        up = up_of(&key);
    }
    rows.iter()
        .position(|row| row.line)
        .or(if rows.is_empty() { None } else { Some(0) })
        .map(|at| (at, if rows[at].line { None } else { Some(0) }))
}

/// The same place in another row: the line itself where the keyboard was
/// on a line or the row has no stop in that cell, else that stop.
fn same_in(row: &Walked, cell: Option<usize>) -> (String, Option<usize>) {
    let stop = match cell {
        Some(cell) if row.stops > 0 => Some(cell.min(row.stops - 1)),
        _ if row.line => None,
        _ => Some(0),
    };
    (row.key.clone(), stop)
}

/// What a key does from where the keyboard stands, `held` being a search or
/// a kind that holds every group open. Nothing for a key the
/// grid does not take.
pub(crate) fn key_move(rows: &[Walked], cursor: &Cursor, key: Key, held: bool) -> Option<Move> {
    let (at, stop) = target(rows, cursor)?;
    let row = rows.get(at)?;
    let to = |(key, stop): (String, Option<usize>)| Some(Move::To(key, stop));
    match key {
        Key::ArrowDown => rows.get(at + 1).and_then(|next| to(same_in(next, stop))),
        Key::ArrowUp => {
            let previous = rows.get(at.checked_sub(1)?)?;
            let cell = if stop.is_none() && !previous.line {
                Some(1)
            } else {
                stop
            };
            to(same_in(previous, cell))
        }
        Key::Home => match stop {
            None => rows
                .iter()
                .find(|each| each.line)
                .and_then(|first| to((first.key.clone(), None))),
            Some(_) => to((row.key.clone(), Some(0))),
        },
        Key::End => match stop {
            None => rows
                .iter()
                .rev()
                .find(|each| each.line)
                .and_then(|last| to((last.key.clone(), None))),
            Some(_) => to((row.key.clone(), Some(row.stops.saturating_sub(1)))),
        },
        Key::ArrowRight => match (stop, row.open) {
            (Some(stop), _) => {
                (stop + 1 < row.stops).then(|| Move::To(row.key.clone(), Some(stop + 1)))
            }
            (None, Some(false)) => Some(Move::Toggle(row.key.clone())),
            (None, Some(true)) => rows
                .get(at + 1)
                .and_then(|next| to((next.key.clone(), None))),
            (None, None) => (row.stops > 0).then(|| Move::To(row.key.clone(), Some(0))),
        },
        Key::ArrowLeft => match (stop, row.open) {
            (Some(0), _) => row.line.then(|| Move::To(row.key.clone(), None)),
            (Some(stop), _) => Some(Move::To(row.key.clone(), Some(stop - 1))),
            (None, Some(true)) if !held => Some(Move::Toggle(row.key.clone())),
            (None, _) => row
                .parent
                .as_ref()
                .filter(|parent| rows.iter().any(|each| each.key == **parent))
                .map(|parent| Move::To(parent.clone(), None)),
        },
        Key::Enter | Key::Space => Some(Move::Activate),
        _ => None,
    }
}

/// One of the two narrow columns' heads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    Star,
    Eye,
}

/// The head of the columns as a row of the table, its heads read in it in
/// their order: the star's - with the row, before the heads that sort - and
/// the eye's after them, both named for a screen reader alone.
pub(crate) fn head_row(
    ui: &Ui,
    id: Id,
    columns: &Columns,
    top: f32,
    mark: Mark,
    words: &dyn Words,
) {
    let bottom = top + sort_head::height();
    let at = |from: f32, to: f32| Rect::from_min_max(pos2(from, top), pos2(to, bottom));
    let (name, rect) = match mark {
        Mark::Star => {
            crate::shell::access::part(
                ui,
                id.with("head row"),
                egui::Role::Row,
                at(columns.star, columns.right),
            );
            (words.sensors_favourite(), at(columns.star, columns.name))
        }
        Mark::Eye => (words.sensors_hiding(), at(columns.eye, columns.right)),
    };
    Told::new(egui::Role::ColumnHeader)
        .named(name)
        .at(ui, id.with(("mark head", name)), rect);
}

/// How tall a group's line stands: `padding-top` of 8 px for a
/// device and the favourites, 3 px for a kind, 3 px below, and its line -
/// the mono prefix beside a device's name reaching a pixel lower.
fn group_height(of: Of, prefixed: bool) -> (f32, f32, f32) {
    let (top, size) = match of {
        Of::Kind => (3.0, size::SMALL),
        Of::Device | Of::Favourites => (SPACE[3], size::TEXT),
    };
    let (mut above, mut below) = reach(Face::Body, size);
    if prefixed {
        let (mono_above, mono_below) = reach(Face::Mono, size);
        above = above.max(mono_above);
        below = below.max(mono_below);
    }
    (top, above, top + above + below + 3.0)
}

/// How a group's name is set: its face, its size and the room between its
/// letters - a device's and the favourites' in the weight of a name, a
/// kind's small and spaced.
fn set_of(of: Of) -> (Face, f32, f32) {
    match of {
        Of::Kind => (Face::Semibold, size::SMALL, 0.06 * size::SMALL),
        Of::Device | Of::Favourites => (Face::Semibold, size::TEXT, 0.0),
    }
}

/// A blank of a group's name's type: what stands between the chevron and
/// the glyph, and between the name and what follows it.
fn group_blank(painter: &egui::Painter, of: Of) -> f32 {
    let (face, size, spacing) = set_of(of);
    let width = |text: &str| {
        Text::new(
            painter,
            text,
            face,
            size,
            spacing,
            egui::Color32::PLACEHOLDER,
        )
        .width()
    };
    width("a a") - width("aa")
}

/// Where a group's glyph begins at its `level`: past the levels above it,
/// a chevron's step each, its own chevron's step and a blank of its name's
/// type.
fn glyph_left(painter: &egui::Painter, columns: &Columns, level: usize, of: Of) -> f32 {
    columns.name
        + cells::depth_f32(level.saturating_sub(1)) * TREE_STEP
        + TREE_STEP
        + group_blank(painter, of)
}

/// Where a group's name begins at its `level`: past its glyph's room and
/// the gap after it, whether a glyph is drawn there or not
/// (`glyphs::paint`).
fn name_left(painter: &egui::Painter, columns: &Columns, level: usize, of: Of) -> f32 {
    let side = match of {
        Of::Kind => glyphs::KIND,
        Of::Device | Of::Favourites => glyphs::DEVICE,
    };
    glyph_left(painter, columns, level, of) + side + glyphs::GAP
}

/// How far in from the name's column a sensor's name begins: where its
/// group's name begins - a kind's, or the favourites' (both decided on
/// 2026-11-21) -; a line under neither, a chevron's step a level.
fn sensor_indent(painter: &egui::Painter, columns: &Columns, line: &Line<'_>) -> f32 {
    let level = line.level.saturating_sub(1);
    match line.parent.as_deref() {
        Some(parent) if parent.starts_with("kind:") => {
            name_left(painter, columns, level, Of::Kind) - columns.name
        }
        Some(FAVOURITES) => name_left(painter, columns, level, Of::Favourites) - columns.name,
        _ => cells::depth_f32(level) * TREE_STEP,
    }
}

/// What the tree is drawn from, besides its lines.
pub(crate) struct Grid<'a, 'g> {
    pub(crate) lines: &'a [Line<'g>],
    pub(crate) given: &'a Given<'a>,
    pub(crate) chosen: Option<usize>,
    pub(crate) favourites: &'a std::collections::BTreeSet<String>,
    pub(crate) hidden: &'a std::collections::BTreeSet<String>,
    pub(crate) held: bool,
}

/// Draws the tree from `top`, across `left` to `left + width`; says how
/// tall it came out, and what was pressed.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the head, the lines and the keyboard, in the order of the document, and the frame's state"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    grid: &Grid<'_, '_>,
    page: &mut Sensors,
    palette: &Palette,
    state: &mut State,
    events: &mut Vec<Event>,
) -> f32 {
    let painter = ui.painter();
    let speech = state.speech;
    let columns = Columns::of(left, width, false);
    // The grid itself, under its rows: the one stop of Tab.
    let tree_rect = Rect::from_min_max(pos2(left, top), pos2(left + width, top + 1.0e5));
    let response = ui.interact(tree_rect, id, Sense::focusable_noninteractive());
    // Whether the grid's keyboard is on its lines from a key, for the stop it
    // stands on: a cell's tip opens for it (`Prepared::keyboard_on`).
    let keyboard_here = response.has_focus() && state.focus.visible(true);

    let mut boxes: Vec<(String, Rect, Vec<Rect>)> = Vec::new();

    // The head of the columns.
    head_row(ui, id, &columns, top, Mark::Star, &*speech);
    let (sorted, ascending) = page.tree_sort;
    let mut head_stops = vec![Rect::from_min_max(
        pos2(columns.star, top),
        pos2(columns.name, top + sort_head::height()),
    )];
    for (column, key) in HEADINGS {
        let (from, to) = columns.span(column);
        let (pressed, rect) = sort_head::show(
            ui,
            id.with(("head", key)),
            &Head {
                label: speech.sensors_column(key),
                numeric: column.numeric(),
                sorted: (sorted == Some(column)).then_some(ascending),
            },
            from,
            to,
            top,
            true,
            palette,
            state,
        );
        if pressed.clicked() {
            events.push(Event::SortTree(column));
        }
        head_stops.push(rect);
    }
    head_stops.push(Rect::from_min_max(
        pos2(columns.eye, top),
        pos2(columns.right, top + sort_head::height()),
    ));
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
    boxes.push((
        HEAD.to_owned(),
        Rect::from_min_max(pos2(left, top), pos2(left + width, head_bottom)),
        head_stops,
    ));

    let mut y = head_bottom + 1.0;
    let clip = ui.clip_rect();
    for (index, line) in grid.lines.iter().enumerate() {
        match &line.holds {
            Holds::Group {
                of,
                title,
                detail,
                glyph,
                count,
                open,
            } => {
                let (pad, above, tall) = group_height(*of, detail.is_some());
                let rect = Rect::from_min_size(pos2(left, y), vec2(width, tall));
                y += tall;
                boxes.push((line.key.clone(), rect, Vec::new()));
                if !rect.intersects(clip) {
                    continue;
                }
                let control = ui
                    .interact(rect, id.with(("line", &line.key)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                // A group's row, its level, its place among the lines it
                // shares a group with and whether it is open: the star's
                // empty cell, and its name across the rest.
                Told::new(egui::Role::Row)
                    .container()
                    .keeps_texts()
                    .expanded(*open)
                    .level(line.level)
                    .in_set(line.posinset, line.setsize)
                    .on(ui, &control);
                let across = |from: f32, to: f32| {
                    Rect::from_min_max(pos2(from, rect.min.y), pos2(to, rect.max.y))
                };
                crate::shell::access::part(
                    ui,
                    id.with(("star cell", &line.key)),
                    egui::Role::GridCell,
                    across(columns.star, columns.name),
                );
                // Named by what it holds, as a head is: the group's name, the prefix and the count.
                let named = [
                    Some(if *of == Of::Favourites {
                        speech.sensors_favourites()
                    } else {
                        title.as_str()
                    }),
                    detail.as_deref(),
                ]
                .into_iter()
                .flatten()
                .map(str::to_owned)
                .chain(std::iter::once(speech.sensors_in_kind(*count)))
                .collect::<Vec<_>>()
                .join(" ");
                Told::new(egui::Role::RowHeader)
                    .named(&named)
                    .container()
                    .keeps_texts()
                    .spans(HEADINGS.len() + 1)
                    .at(
                        ui,
                        id.with(("name cell", &line.key)),
                        across(columns.name, columns.right),
                    );

                cells::ground(ui, rect, false, control.hovered(), false, palette);
                if control.clicked() {
                    page.cursor = Cursor {
                        row: line.key.clone(),
                        stop: None,
                        settle: None,
                    };
                    ui.memory_mut(|memory| memory.request_focus(id));
                    if !grid.held {
                        events.push(Event::Fold(
                            with_fold(&page.folds.folds, &line.key, !*open),
                            vec![line.key.clone()],
                        ));
                    }
                }
                draw_group(
                    ui,
                    &columns,
                    rect,
                    pad + above,
                    line,
                    *of,
                    title,
                    detail.as_deref(),
                    *glyph,
                    *count,
                    *open,
                    grid,
                    palette,
                    state,
                );
            }
            Holds::Sensor(row) => {
                let prepared = Prepared::new(
                    painter,
                    *row,
                    grid.given,
                    false,
                    grid.favourites.contains(&row.sensor.id),
                    grid.hidden.contains(&row.sensor.id),
                    palette,
                )
                // The stop of this line the keyboard is on, while the grid
                // has it from the keyboard.
                .keyboard_on(
                    (keyboard_here && page.cursor.row == line.key)
                        .then_some(page.cursor.stop)
                        .flatten(),
                );
                let rect = Rect::from_min_size(pos2(left, y), vec2(width, prepared.height()));
                y += prepared.height();
                // The command palette's row, in its place and not among the
                // favourites (`reveal`), wherever it stands.
                if line.parent.as_deref() != Some(FAVOURITES)
                    && page.reveal.as_deref() == Some(row.sensor.id.as_str())
                {
                    state.reveal = Some(rect);
                    page.reveal = None;
                }
                if !rect.intersects(clip) {
                    boxes.push((line.key.clone(), rect, Vec::new()));
                    continue;
                }
                let here =
                    grid.chosen == Some(row.at) && line.parent.as_deref() != Some(FAVOURITES);
                // A sensor's row, its level, its place among the lines it
                // shares a group with, and the picked one marked current;
                // its cells are `cells.rs`'s.
                Told::new(egui::Role::Row)
                    .container()
                    .keeps_texts()
                    .level(line.level)
                    .in_set(line.posinset, line.setsize)
                    .current(here)
                    .at(ui, id.with(("row node", &line.key)), rect);
                let hovered = ui.rect_contains_pointer(rect) && ui.ui_contains_pointer();
                cells::ground(ui, rect, line.posinset % 2 == 0, hovered, here, palette);
                let (pressed, stops) = prepared.show(
                    ui,
                    id.with(("row", &line.key)),
                    rect,
                    &columns,
                    sensor_indent(painter, &columns, line),
                    true,
                    palette,
                    state,
                );
                if here {
                    cells::here_bar(ui, rect, palette);
                }
                let pick = Pick {
                    at: row.at,
                    id: row.sensor.id.clone(),
                };
                let touched = |stop: usize| Cursor {
                    row: line.key.clone(),
                    stop: Some(stop),
                    settle: None,
                };
                if pressed.star {
                    page.cursor = touched(0);
                    ui.memory_mut(|memory| memory.request_focus(id));
                    events.push(Event::Favourite(row.sensor.id.clone()));
                }
                if pressed.pick {
                    page.cursor = touched(1);
                    ui.memory_mut(|memory| memory.request_focus(id));
                    events.push(Event::Pick(pick));
                }
                if pressed.eye {
                    page.cursor = Cursor {
                        settle: Some((index, Some(5))),
                        ..touched(5)
                    };
                    ui.memory_mut(|memory| memory.request_focus(id));
                    events.push(Event::Hide(row.sensor.id.clone()));
                }
                boxes.push((line.key.clone(), rect, stops.boxes.to_vec()));
            }
        }
    }

    // The keyboard: where it stands, the ring, and the keys.
    let rows = walked(grid.lines);
    if !rows.iter().any(|row| row.key == page.cursor.row)
        && let Some((at, cell)) = page.cursor.settle.take()
    {
        // The line a press took away: the keyboard to the line that took
        // its place, or the one before where it was the last.
        let lines: Vec<&Walked> = rows.iter().filter(|row| row.line).collect();
        if let Some(next) = lines
            .get(at)
            .or_else(|| at.checked_sub(1).and_then(|before| lines.get(before)))
        {
            let (key, stop) = same_in(next, cell);
            page.cursor = Cursor {
                row: key,
                stop,
                settle: None,
            };
        }
    }
    // A tree grid, named by its caption (`sensors_page`): its rows are read
    // inside it. Told once they are drawn, over the box they took: the
    // stop's own reaches far past them, larger than `main`, and a node that
    // large would go into nothing and hold none of them.
    let mut drawn = response.clone();
    drawn.rect = Rect::from_min_max(pos2(left, top), pos2(left + width, y));
    Told::new(egui::Role::TreeGrid)
        .named(speech.sensors_page())
        .container()
        .keeps_texts()
        .on(ui, &drawn);
    let ring = target(&rows, &page.cursor).and_then(|(at, stop)| {
        let (_, rect, stops) = boxes.get(at)?;
        Some(match stop.and_then(|stop| stops.get(stop)) {
            Some(stop) => Ring::around(*stop, 0.0),
            None => Ring::inset(*rect, 2.0),
        })
    });
    let ring = ring.unwrap_or_else(|| {
        Ring::inset(
            Rect::from_min_max(pos2(left, top), pos2(left + width, y)),
            2.0,
        )
    });
    let focused = state.focus.stop(ui, &response, ring);
    if focused {
        let pressed = ui.input(|input| {
            [
                Key::ArrowDown,
                Key::ArrowUp,
                Key::ArrowLeft,
                Key::ArrowRight,
                Key::Home,
                Key::End,
                Key::Enter,
                Key::Space,
            ]
            .into_iter()
            .find(|key| input.key_pressed(*key) && input.modifiers.is_none())
        });
        if let Some(key) = pressed
            && let Some(step) = key_move(&rows, &page.cursor, key, grid.held)
        {
            match step {
                Move::To(row, stop) => {
                    page.cursor = Cursor {
                        row,
                        stop,
                        settle: None,
                    };
                }
                Move::Toggle(key) => {
                    let open = rows
                        .iter()
                        .find(|row| row.key == key)
                        .and_then(|row| row.open)
                        .unwrap_or(false);
                    events.push(Event::Fold(
                        with_fold(&page.folds.folds, &key, !open),
                        vec![key],
                    ));
                }
                Move::Activate => {
                    let cursor = page.cursor.clone();
                    activate(&rows, &cursor, grid, page, events);
                }
            }
        }
    }
    y - top
}

/// Enter or Space where the keyboard stands: a group folds or opens, a
/// sensor's line picks it, a button of the line is set off.
fn activate(
    rows: &[Walked],
    cursor: &Cursor,
    grid: &Grid<'_, '_>,
    page: &mut Sensors,
    events: &mut Vec<Event>,
) {
    let Some((at, stop)) = target(rows, cursor) else {
        return;
    };
    let Some(row) = rows.get(at) else {
        return;
    };
    if row.key == HEAD {
        let column = stop
            .and_then(|stop| stop.checked_sub(1))
            .and_then(|at| HEADINGS.get(at));
        if let Some((column, _)) = column {
            events.push(Event::SortTree(*column));
        }
        return;
    }
    let line = grid.lines.iter().position(|line| line.key == row.key);
    let Some(line_at) = line else {
        return;
    };
    match (&grid.lines[line_at].holds, stop) {
        (Holds::Group { open, .. }, _) => {
            if !grid.held {
                events.push(Event::Fold(
                    with_fold(&page.folds.folds, &row.key, !*open),
                    vec![row.key.clone()],
                ));
            }
        }
        (Holds::Sensor(sensor), None | Some(1)) => events.push(Event::Pick(Pick {
            at: sensor.at,
            id: sensor.sensor.id.clone(),
        })),
        (Holds::Sensor(sensor), Some(0)) => events.push(Event::Favourite(sensor.sensor.id.clone())),
        (Holds::Sensor(sensor), Some(5)) => {
            page.cursor.settle = Some((line_at, Some(5)));
            events.push(Event::Hide(sensor.sensor.id.clone()));
        }
        (Holds::Sensor(_), Some(_)) => {}
    }
}

/// A group's line: the chevron, the glyph, the name with the words a search
/// found, the device's prefix and the count, in by its level.
#[expect(
    clippy::too_many_arguments,
    reason = "the group's place, what it says, and how it is set"
)]
fn draw_group(
    ui: &Ui,
    columns: &Columns,
    rect: Rect,
    baseline_at: f32,
    line: &Line<'_>,
    of: Of,
    title: &str,
    detail: Option<&str>,
    glyph: Option<Icon>,
    count: usize,
    open: bool,
    grid: &Grid<'_, '_>,
    palette: &Palette,
    state: &State,
) {
    let painter = ui.painter();
    let words = &*state.speech;
    let baseline = rect.min.y + baseline_at;
    let (face, size, spacing) = set_of(of);
    let ink = match of {
        Of::Kind => palette.ink_dim,
        Of::Device | Of::Favourites => palette.ink,
    };
    let x = columns.name + cells::depth_f32(line.level.saturating_sub(1)) * TREE_STEP;
    // The chevron, one em of the line's type in the middle of its 18 px,
    // standing on the baseline; turned down while open, quieter while a
    // search holds the tree open.
    let chevron = Rect::from_min_size(
        pos2(x + (TREE_STEP - size) / 2.0, baseline - size),
        vec2(size, size),
    );
    let tint = if grid.held {
        palette.ink_faint.gamma_multiply(0.5)
    } else {
        palette.ink_faint
    };
    // Turned over 0.12 s, easing in and out, at once
    // where Windows asks for no animation.
    let share = crate::look::turned(
        ui.ctx(),
        ui.scope_id().with(("branch", line.key.as_str())),
        open,
        std::time::Duration::from_millis(120),
        crate::look::ease,
    );
    icons::paint_rotated(ui, Icon::Branch, chevron, tint, share);
    let blank = group_blank(painter, of);
    // The glyph after the chevron, its middle on the middle of the name's
    // line box: a device's and the favourites' star in the accent, a kind's
    // in the name's ink (`glyphs.rs`).
    let (above, below) = reach(face, size);
    let middle = baseline + (below - above) / 2.0;
    let (glyph_side, colour) = match of {
        Of::Kind => (glyphs::KIND, ink),
        Of::Device | Of::Favourites => (glyphs::DEVICE, palette.accent),
    };
    // The name from where `glyphs::paint` says, which is `name_left`.
    let mut at = glyphs::paint(
        ui,
        glyph,
        glyph_left(painter, columns, line.level, of),
        middle,
        glyph_side,
        colour,
    );
    let pieces = if of == Of::Favourites {
        vec![(words.sensors_favourites().to_owned(), false)]
    } else {
        segments_of(title, grid.given.query)
            .into_iter()
            .map(|piece| (piece.text, piece.hit))
            .collect()
    };
    for (piece, hit) in pieces {
        let shown = if of == Of::Kind {
            piece.to_uppercase()
        } else {
            piece
        };
        let text = Text::new(
            painter,
            &shown,
            face,
            size,
            spacing,
            if hit { palette.ink } else { ink },
        );
        text.paint_on_baseline(painter, at, baseline);
        if hit {
            painter.rect_filled(
                Rect::from_min_size(pos2(at, baseline + 3.0), vec2(text.width(), 2.0)),
                0.0,
                palette.accent,
            );
        }
        at += text.width();
    }
    if let Some(detail) = detail {
        at += blank + SPACE[2];
        let prefix = Text::new(painter, detail, Face::Mono, size, 0.0, palette.ink_faint);
        prefix.paint_on_baseline(painter, at, baseline);
        at += prefix.width();
    }
    at += blank + SPACE[2];
    Text::new(
        painter,
        &words.sensors_in_kind(count),
        Face::Body,
        size,
        0.0,
        palette.ink_faint,
    )
    .paint_on_baseline(painter, at, baseline);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grid of a head, a device open with a kind open under it holding two
    /// sensors, and a second device folded.
    fn rows() -> Vec<Walked> {
        let group = |key: &str, parent: Option<&str>, open: bool| Walked {
            key: key.to_owned(),
            line: true,
            stops: 0,
            parent: parent.map(str::to_owned),
            open: Some(open),
        };
        let sensor = |key: &str, parent: &str| Walked {
            key: key.to_owned(),
            line: true,
            stops: 6,
            parent: Some(parent.to_owned()),
            open: None,
        };
        vec![
            Walked {
                key: HEAD.to_owned(),
                line: false,
                stops: 6,
                parent: None,
                open: None,
            },
            group("device:a", None, true),
            group("kind:device:a|speed", Some("device:a"), true),
            sensor("sensor:kind:device:a|speed#0", "kind:device:a|speed"),
            sensor("sensor:kind:device:a|speed#1", "kind:device:a|speed"),
            group("device:b", None, false),
        ]
    }

    fn at(row: &str, stop: Option<usize>) -> Cursor {
        Cursor {
            row: row.to_owned(),
            stop,
            settle: None,
        }
    }

    #[expect(clippy::unnecessary_wraps, reason = "a move as `key_move` says it")]
    fn to(row: &str, stop: Option<usize>) -> Option<Move> {
        Some(Move::To(row.to_owned(), stop))
    }

    #[test]
    fn the_arrows_walk_the_lines_the_head_included() {
        let rows = rows();
        assert_eq!(
            key_move(&rows, &at("device:a", None), Key::ArrowDown, false),
            to("kind:device:a|speed", None)
        );
        assert_eq!(
            key_move(&rows, &at("device:a", None), Key::ArrowUp, false),
            to(HEAD, Some(1))
        );
        assert_eq!(
            key_move(&rows, &at("device:a", None), Key::Home, false),
            to("device:a", None)
        );
        assert_eq!(
            key_move(&rows, &at("device:a", None), Key::End, false),
            to("device:b", None)
        );
        // In a line, down keeps the cell.
        assert_eq!(
            key_move(
                &rows,
                &at("sensor:kind:device:a|speed#0", Some(5)),
                Key::ArrowDown,
                false
            ),
            to("sensor:kind:device:a|speed#1", Some(5))
        );
    }

    #[test]
    fn right_opens_goes_in_and_left_folds_and_goes_up() {
        let rows = rows();
        assert_eq!(
            key_move(&rows, &at("device:b", None), Key::ArrowRight, false),
            Some(Move::Toggle("device:b".to_owned()))
        );
        assert_eq!(
            key_move(&rows, &at("device:a", None), Key::ArrowRight, false),
            to("kind:device:a|speed", None)
        );
        assert_eq!(
            key_move(
                &rows,
                &at("sensor:kind:device:a|speed#0", None),
                Key::ArrowRight,
                false
            ),
            to("sensor:kind:device:a|speed#0", Some(0))
        );
        assert_eq!(
            key_move(&rows, &at("device:a", None), Key::ArrowLeft, false),
            Some(Move::Toggle("device:a".to_owned()))
        );
        // Held open by a search, Left goes up instead of folding.
        assert_eq!(
            key_move(
                &rows,
                &at("kind:device:a|speed", None),
                Key::ArrowLeft,
                true
            ),
            to("device:a", None)
        );
        assert_eq!(
            key_move(
                &rows,
                &at("sensor:kind:device:a|speed#0", None),
                Key::ArrowLeft,
                false
            ),
            to("kind:device:a|speed", None)
        );
        assert_eq!(
            key_move(
                &rows,
                &at("sensor:kind:device:a|speed#0", Some(0)),
                Key::ArrowLeft,
                false
            ),
            to("sensor:kind:device:a|speed#0", None)
        );
        assert_eq!(
            key_move(&rows, &at("device:a", None), Key::Enter, false),
            Some(Move::Activate)
        );
    }

    #[test]
    fn a_line_that_has_gone_leaves_the_keyboard_on_its_group() {
        let rows = rows();
        assert_eq!(
            target(&rows, &at("sensor:kind:device:a|speed#7", Some(2))),
            Some((2, None))
        );
        assert_eq!(
            target(&rows, &at("sensor:kind:device:c|load#7", None)),
            Some((1, None))
        );
        // The head has no line of its own: a stop of it.
        assert_eq!(target(&rows, &at(HEAD, None)), Some((0, Some(0))));
    }
}
