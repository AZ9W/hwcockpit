// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The points of a graph curve, as numbers.
//!
//! The third of the three ways of editing a curve: a row per point with its
//! temperature and its value in fields, what the output makes of the value
//! ("Wirksam", marked with an arrow where the two differ), and a button
//! that takes the point away - not below two. Every edit goes up as a plain
//! pair of numbers, the temperature in °C, and the editor decides what
//! becomes of it; a field shows what came back once its text is taken
//! (Enter, or the keyboard leaving it). The temperatures are shown and typed
//! in the unit chosen (ADR-0115). Under the rows "+ Punkt", beside the
//! selected point or in the widest gap.
//!
//! **The table is laid out as a table of automatic width**:
//! each column between the narrowest its content can be and the widest it
//! would be on one line, the room left shared out by the difference. Where
//! a field and its unit do not fit on a line, the unit stands under the
//! field, as it does at 1240 px.
//!
//! The mark beside a switched-off "+ Punkt" opens its sheet
//! (`NO_ROOM_FOR_POINT`, `explain.rs`).

use std::collections::BTreeMap;

use egui::{Color32, Id, Key, Rect, Role, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2};

use super::plotting::SI_RPM;
use crate::components::explain;
use crate::components::hint;
use crate::components::minor::Minor;
use crate::components::number_field::{self, Spin};
use crate::curves::Pair;
use crate::curves::points::point_to_add;
use crate::curves::shape::{Shaping, effective, start_kick};
use crate::look::{self, Palette, mix_srgb, size};
use crate::shell::access::{self, Told};
use crate::shell::focus::{Focus, Ring};
use crate::shell::text::{Face, Text, line_height};
use crate::shell::{State, radius, snapped};
use crate::words::Words;
use crate::words::locale::Locale;

/// A cell's padding (3 px above and below, 12 px beside) and a heading's
/// (6 px and 12 px).
const CELL_Y: f32 = 3.0;
const CELL_X: f32 = look::SPACE[5];
const HEAD_Y: f32 = look::SPACE[2];

/// The headings' type: 10 px, semibold, 0.06 em apart, in capitals.
const HEAD_SIZE: f32 = 10.0;

/// The first column, as wide as its count needs (34 px).
const COUNT: f32 = 34.0;

/// A field: 64 px wide, padded 2 px and 6 px, 20 px
/// high as measured, its unit 4 px after it.
const FIELD_WIDTH: f32 = 64.0;
const FIELD_HEIGHT: f32 = 20.0;
const FIELD_PAD: f32 = look::SPACE[2];
const UNIT_GAP: f32 = look::SPACE[1];

/// The line a field stands in, and the line of the unit under it, as
/// measured: 21.0 and 20.3 (48.30 a row with its border and padding).
const FIELD_LINE: f32 = 21.0;

/// The button that takes a point away: padded 2 px and 8 px.
const REMOVE_Y: f32 = look::SPACE[0];
const REMOVE_X: f32 = look::SPACE[3];

/// The foot under the rows: 6 px above, 12 px beside, 8 px below.
const MORE_TOP: f32 = look::SPACE[2];
const MORE_BOTTOM: f32 = look::SPACE[3];

/// What the table is handed.
pub(crate) struct Table<'a> {
    pub(crate) points: &'a [Pair],
    pub(crate) shape: &'a Shaping,
    pub(crate) selected: Option<usize>,
    /// How a value becomes what the hardware gets, for a curve in
    /// revolutions; duties otherwise.
    pub(crate) effective_of: Option<&'a dyn Fn(f64) -> Option<f64>>,
    pub(crate) unit: &'static str,
    pub(crate) preview: Option<&'a str>,
}

/// What the table asks of the editor: a point changed, added, removed or
/// chosen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Change {
    Point {
        index: usize,
        celsius: f64,
        percent: f64,
    },
    Add {
        celsius: f64,
        percent: f64,
    },
    Remove(usize),
    Select(usize),
}

/// What is being typed into a field, by row and column.
#[derive(Debug, Default)]
pub(crate) struct TableState {
    typed: BTreeMap<(usize, bool), String>,
    /// The field to hand the keyboard next frame, after "+ Punkt".
    focus_next: Option<usize>,
}

/// Why what reaches the fan is not the value in the row (`why`): the stop
/// threshold, the minimum a duty is lifted to, else the general sentence.
fn why(entered: f64, applied: f64, shape: &Shaping, unit: &str, words: &dyn Words) -> String {
    if applied == 0.0
        && entered > 0.0
        && let Some(stop) = shape.stop
    {
        return words.stops_below(stop, unit);
    }
    if applied > entered && (applied - shape.minimum).abs() < f64::EPSILON {
        return words.unreachable(shape.minimum, shape.may_stop, unit);
    }
    words.effective_why().to_owned()
}

/// What hangs off a row's figure in the column of what the output makes of
/// it, if anything (the cell's `data-tip`): why the two differ where they
/// do, and the start duty a fan from standstill is given first where that
/// is more than the row.
fn says_of(
    point: Pair,
    applied: f64,
    differs: bool,
    table: &Table<'_>,
    words: &dyn Words,
) -> Option<String> {
    let kick = table
        .effective_of
        .is_none()
        .then(|| start_kick(point[1], table.shape))
        .flatten();
    let start = kick.map(|kick| words.start_why(kick, table.unit));
    if differs {
        let reason = why(point[1], applied, table.shape, table.unit, words);
        Some(start.map_or_else(|| reason.clone(), |start| format!("{reason} {start}")))
    } else {
        start
    }
}

/// A number as a number field shows it.
fn field_text(value: f64) -> String {
    crate::words::shared::as_written(value)
}

/// A number as typed into a field, with either separator.
fn typed_number(text: &str) -> Option<f64> {
    text.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

/// The columns' widths across `width`, as a table of automatic width shares
/// its width out (`min`, `max` per column).
pub(crate) fn columns(width: f32, spans: &[(f32, f32)]) -> Vec<f32> {
    let least: f32 = spans.iter().map(|span| span.0).sum();
    let most: f32 = spans.iter().map(|span| span.1).sum();
    if most <= width {
        let extra = width - most;
        let growable: f32 = spans
            .iter()
            .filter(|span| span.0 < span.1 || span.1 > 0.0)
            .map(|span| span.1)
            .sum();
        return spans
            .iter()
            .map(|span| {
                span.1
                    + if growable > 0.0 {
                        extra * span.1 / growable
                    } else {
                        0.0
                    }
            })
            .collect();
    }
    let room = (width - least).max(0.0);
    let spread = (most - least).max(f32::EPSILON);
    spans
        .iter()
        .map(|span| span.0 + room * (span.1 - span.0) / spread)
        .collect()
}

/// Draws the table from `top` across `left` and `width`; says how tall it
/// came out with its foot, and what it asks.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the table's columns and rows in the document's order"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    table: &Table<'_>,
    kept: &mut TableState,
    palette: &Palette,
    locale: &Locale,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Vec<Change>) {
    let painter = ui.painter();
    let mut changes = Vec::new();
    let line = line_height(size::BODY);
    let small = line_height(size::SMALL);
    let heading = |said: &str| {
        Text::new(
            painter,
            &said.to_uppercase(),
            Face::Semibold,
            HEAD_SIZE,
            0.06 * HEAD_SIZE,
            palette.ink_faint,
        )
    };
    let heads = [
        heading("#"),
        heading(words.temperature_column()),
        heading(words.output_column()),
        heading(words.effective_column()),
    ];
    let unit_of = |said: &str| {
        Text::new(
            painter,
            said,
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        )
    };
    let space = Text::new(painter, "a b", Face::Body, size::BODY, 0.0, palette.ink).width()
        - Text::new(painter, "ab", Face::Body, size::BODY, 0.0, palette.ink).width();
    let degrees = unit_of(locale.temperature_symbol());
    let value_unit = unit_of(table.unit);
    let applied: Vec<Option<f64>> = table
        .points
        .iter()
        .map(|point| {
            table
                .effective_of
                .map_or_else(|| Some(effective(point[1], table.shape)), |of| of(point[1]))
        })
        .collect();
    let reading = |value: f64| {
        crate::words::shared::reading(
            locale,
            Some(value),
            if table.unit == SI_RPM {
                "speed"
            } else {
                "load"
            },
        )
    };
    let applied_widths: Vec<(f32, f32)> = table
        .points
        .iter()
        .zip(&applied)
        .map(|(point, applied)| match applied {
            None => (
                Text::new(painter, "–", Face::Mono, size::BODY, 0.0, palette.ink).width(),
                0.0,
            ),
            Some(value) => {
                let figure = Text::new(
                    painter,
                    &reading(*value),
                    Face::Mono,
                    size::BODY,
                    0.0,
                    palette.ink,
                )
                .width();
                let differs = (value - point[1]).abs() > 0.05;
                let arrow = if differs {
                    space
                        + Text::new(painter, "↑", Face::Body, size::BODY, 0.0, palette.ink).width()
                } else {
                    0.0
                };
                (figure + UNIT_GAP + value_unit.width(), arrow)
            }
        })
        .collect();
    let remove_word = Text::new(
        painter,
        words.remove(),
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_dim,
    );
    let remove_width = remove_word.width() + 2.0 * (REMOVE_X + 1.0);
    let pad = 2.0 * CELL_X;
    let field_span = |unit: &Text, head: &Text| {
        (
            head.width().max(FIELD_WIDTH) + pad,
            head.width()
                .max(FIELD_WIDTH + space + UNIT_GAP + unit.width())
                + pad,
        )
    };
    let applied_min = applied_widths
        .iter()
        .map(|span| span.0)
        .fold(heads[3].width(), f32::max)
        + pad;
    let applied_max = applied_widths
        .iter()
        .map(|span| span.0 + span.1)
        .fold(heads[3].width(), f32::max)
        + pad;
    let widths = columns(
        width,
        &[
            (COUNT, COUNT),
            field_span(&degrees, &heads[1]),
            field_span(&value_unit, &heads[2]),
            (applied_min, applied_max),
            (remove_width + pad, remove_width + pad),
        ],
    );
    let mut xs = vec![left];
    for wide in &widths {
        let last = *xs.last().unwrap_or(&left);
        xs.push(last + wide);
    }
    let column = |at: usize| xs.get(at).copied().unwrap_or(left);
    let column_width = |at: usize| widths.get(at).copied().unwrap_or(0.0);

    // The headings.
    let head_line = line_height(HEAD_SIZE);
    let preview = table.preview.map(|name| {
        Text::new(
            painter,
            &words.preview_of(name),
            Face::Body,
            HEAD_SIZE,
            0.0,
            palette.accent,
        )
    });
    let head_height = 2.0 * HEAD_Y + head_line * if preview.is_some() { 2.0 } else { 1.0 };
    // The cells of a row from `top`, `tall` high, one per column.
    let cells_of = |top: f32, tall: f32| -> Vec<Rect> {
        (0..widths.len())
            .map(|at| Rect::from_min_size(pos2(column(at), top), vec2(column_width(at), tall)))
            .collect()
    };
    // The head as a row of the table, a head over each column named by its
    // word, which is read inside it: the
    // effective one with the output it is worked out for, the last for a
    // screen reader alone.
    access::part(
        ui,
        id.with("head row"),
        Role::Row,
        Rect::from_min_size(pos2(left, top), vec2(width, head_height)),
    );
    let effective = match table.preview {
        Some(name) => format!("{} {}", words.effective_column(), words.preview_of(name)),
        None => words.effective_column().to_owned(),
    };
    let names = [
        "#",
        words.temperature_column(),
        words.output_column(),
        effective.as_str(),
        words.remove(),
    ];
    for (at, (name, rect)) in names.iter().zip(cells_of(top, head_height)).enumerate() {
        Told::new(Role::ColumnHeader)
            .named(name)
            .container()
            .keeps_texts()
            .at(ui, id.with(("head", at)), rect);
    }
    for (at, text) in heads.iter().enumerate() {
        if at == 0 {
            text.paint_in_line(painter, pos2(column(0) + CELL_X, top + HEAD_Y), head_line);
        } else {
            text.paint_in_line(painter, pos2(column(at) + CELL_X, top + HEAD_Y), head_line);
        }
    }
    if let Some(preview) = &preview {
        preview.paint_in_line(
            painter,
            pos2(column(3) + CELL_X, top + HEAD_Y + head_line),
            head_line,
        );
    }
    let mut y = top + head_height;

    // The rows.
    for (index, point) in table.points.iter().enumerate() {
        let wraps = |at: usize, unit: &Text| {
            FIELD_WIDTH + space + UNIT_GAP + unit.width() > column_width(at) - pad + 0.01
        };
        let field_cell =
            |at: usize, unit: &Text| FIELD_LINE + if wraps(at, unit) { line } else { 0.0 };
        let (applied_one, applied_extra) = applied_widths.get(index).copied().unwrap_or((0.0, 0.0));
        let applied_lines = if applied_one + applied_extra > column_width(3) - pad + 0.01 {
            2.0
        } else {
            1.0
        };
        let differs = applied
            .get(index)
            .copied()
            .flatten()
            .is_some_and(|value| (value - point[1]).abs() > 0.05);
        let applied_cell = applied_lines * line
            + if differs && applied_lines > 1.0 {
                1.0
            } else {
                0.0
            };
        let content = field_cell(1, &degrees)
            .max(field_cell(2, &value_unit))
            .max(applied_cell)
            .max(line);
        let row = Rect::from_min_size(pos2(left, y), vec2(width, 1.0 + content + 2.0 * CELL_Y));
        // A row of the table, its five cells: the count,
        // the two fields, what the output makes of the value, the button.
        access::part(ui, id.with(("row node", index)), Role::Row, row);
        for (at, cell) in cells_of(row.min.y, row.height()).into_iter().enumerate() {
            access::part(ui, id.with(("cell", index, at)), Role::Cell, cell);
        }
        // The border over the row, and the row's own ground.
        let row_response = ui.interact(row, id.with(("row", index)), Sense::hover());
        let chosen = table.selected == Some(index);
        if chosen {
            painter.rect_filled(snapped(ui, row), 0.0, palette.bg_row_hot);
            painter.rect_filled(
                snapped(ui, Rect::from_min_size(row.min, vec2(2.0, row.height()))),
                0.0,
                palette.accent,
            );
        } else if row_response.hovered() {
            painter.rect_filled(snapped(ui, row), 0.0, palette.bg_row);
        }
        painter.rect_filled(
            snapped(ui, Rect::from_min_size(row.min, vec2(width, 1.0))),
            0.0,
            palette.line_soft,
        );
        let inner_top = y + 1.0 + CELL_Y;
        let middle = inner_top + content / 2.0;
        // The count.
        Text::new(
            painter,
            &(index + 1).to_string(),
            Face::Mono,
            size::BODY,
            0.0,
            palette.ink_faint,
        )
        .paint_in_line(painter, pos2(column(0) + CELL_X, middle - line / 2.0), line);
        // The two fields, each with its unit beside it or under it.
        for (at, celsius, unit) in [(1, true, &degrees), (2, false, &value_unit)] {
            let cell_top = middle - field_cell(at, unit) / 2.0;
            let field = Rect::from_min_size(
                pos2(
                    column(at) + CELL_X,
                    cell_top + (FIELD_LINE - FIELD_HEIGHT) / 2.0,
                ),
                vec2(FIELD_WIDTH, FIELD_HEIGHT),
            );
            let shown = if celsius {
                field_text(locale.to_field(point[0]))
            } else {
                field_text(point[1])
            };
            if celsius && kept.focus_next == Some(index) {
                kept.focus_next = None;
                ui.ctx()
                    .memory_mut(|memory| memory.request_focus(id.with(("field", index, celsius))));
            }
            // `step="1"` for a temperature; a value from nought to a hundred
            // by one, or in revolutions by ten (`bounds`).
            let spin = if celsius {
                Spin::by(1.0)
            } else if table.effective_of.is_some() {
                Spin::by(10.0).within(Some(0.0), Some(crate::curves::MAX_RPM))
            } else {
                Spin::by(1.0).within(Some(0.0), Some(100.0))
            };
            // "Temperatur 2", "Ausgang 2", a number field.
            let column = if celsius {
                words.temperature_column()
            } else {
                words.output_column()
            };
            if let Some(change) = field_show(
                ui,
                id.with(("field", index, celsius)),
                field,
                &shown,
                spin,
                (index, celsius),
                &format!("{column} {}", index + 1),
                kept,
                palette,
                &mut state.focus,
                &mut changes,
            ) {
                let celsius_now = if celsius {
                    locale.from_shown(change)
                } else {
                    point[0]
                };
                let percent_now = if celsius { point[1] } else { change };
                changes.push(Change::Point {
                    index,
                    celsius: celsius_now,
                    percent: percent_now,
                });
            }
            if wraps(at, unit) {
                unit.paint_in_line(
                    painter,
                    pos2(
                        field.min.x + UNIT_GAP,
                        cell_top + FIELD_LINE + (line - small) / 2.0,
                    ),
                    small,
                );
            } else {
                unit.paint_in_line(
                    painter,
                    pos2(
                        field.max.x + space + UNIT_GAP,
                        field.center().y - small / 2.0,
                    ),
                    small,
                );
            }
        }
        // What the output makes of the value.
        let cell_left = column(3) + CELL_X;
        let cell_top = middle - applied_cell / 2.0;
        // Where the two differ, or a start duty comes first, the reason hangs
        // off the figure: the dotted line under it says it is there.
        match applied.get(index).copied().flatten() {
            None => {
                let dash = Text::new(painter, "–", Face::Mono, size::BODY, 0.0, palette.ink_faint);
                dash.paint_in_line(painter, pos2(cell_left, cell_top), line);
                let words_box =
                    Rect::from_min_size(pos2(cell_left, cell_top), vec2(dash.width(), line));
                hint::around(
                    ui,
                    id.with(("why", index)),
                    words_box,
                    Some(words.no_conversion()),
                    palette,
                    state,
                );
            }
            Some(value) => {
                let ink = if differs {
                    palette.warn
                } else {
                    palette.ink_faint
                };
                let figure = Text::new(painter, &reading(value), Face::Mono, size::BODY, 0.0, ink);
                figure.paint_in_line(painter, pos2(cell_left, cell_top), line);
                let unit = Text::new(
                    painter,
                    table.unit,
                    Face::Body,
                    size::SMALL,
                    0.0,
                    if differs {
                        palette.warn
                    } else {
                        palette.ink_faint
                    },
                );
                let baseline = cell_top + figure.baseline_in(line);
                unit.paint_on_baseline(painter, cell_left + figure.width() + UNIT_GAP, baseline);
                let mut words_box =
                    Rect::from_min_size(pos2(cell_left, cell_top), vec2(applied_one, line));
                if differs {
                    let arrow = Text::new(
                        painter,
                        if value > point[1] { "↑" } else { "↓" },
                        Face::Body,
                        size::BODY,
                        0.0,
                        palette.warn,
                    );
                    if applied_lines > 1.0 {
                        arrow.paint_in_line(painter, pos2(cell_left, cell_top + line), line);
                    } else {
                        arrow.paint_in_line(
                            painter,
                            pos2(cell_left + applied_one + space, cell_top),
                            line,
                        );
                        words_box.max.x += space + arrow.width();
                    }
                }
                let says = says_of(*point, value, differs, table, words);
                hint::around(
                    ui,
                    id.with(("why", index)),
                    words_box,
                    says.as_deref(),
                    palette,
                    state,
                );
            }
        }
        // The button that takes the point away, at the cell's end.
        let off = table.points.len() <= 2;
        let button = Rect::from_min_size(
            pos2(
                column(4) + column_width(4) - CELL_X - remove_width,
                middle - f32::midpoint(small, 2.0 * (REMOVE_Y + 1.0)),
            ),
            vec2(remove_width, small + 2.0 * (REMOVE_Y + 1.0)),
        );
        let response = ui.interact(
            button,
            id.with(("remove", index)),
            if off { Sense::hover() } else { Sense::click() },
        );
        let hot = response.hovered() && !off;
        if !off {
            state.focus.stop(ui, &response, Ring::around(button, 4.0));
        }
        // "Entfernen 2", switched off with two points left.
        Told::button(&format!("{} {}", state.speech.remove(), index + 1))
            .disabled(off)
            .on(ui, &response);

        let behind = if chosen {
            palette.bg_row_hot
        } else {
            palette.bg_panel
        };
        let fade = |colour: Color32| {
            if off {
                mix_srgb(colour, 0.6, behind)
            } else {
                colour
            }
        };
        let boxed = snapped(ui, button);
        painter.rect_stroke(
            boxed,
            radius(4.0),
            Stroke::new(1.0, fade(if hot { palette.bad } else { palette.line })),
            StrokeKind::Inside,
        );
        Text::new(
            painter,
            words.remove(),
            Face::Body,
            size::SMALL,
            0.0,
            fade(if off {
                palette.ink_faint
            } else if hot {
                palette.ink
            } else {
                palette.ink_dim
            }),
        )
        .paint_in_line(
            painter,
            pos2(button.min.x + 1.0 + REMOVE_X, button.min.y + 1.0 + REMOVE_Y),
            small,
        );
        if !off && response.clicked() {
            changes.push(Change::Remove(index));
        }
        y = row.max.y;
    }

    // The table, named by a caption for a screen reader alone (`POINTS`):
    // its rows are read inside it.
    Told::new(Role::Table)
        .named(words.points_heading())
        .container()
        .keeps_texts()
        .at(
            ui,
            id.with("table"),
            Rect::from_min_max(pos2(left, top), pos2(left + width, y)),
        );

    // "+ Punkt", under the rows.
    let next = point_to_add(table.points, table.selected, locale);
    painter.rect_filled(
        snapped(ui, Rect::from_min_size(pos2(left, y), vec2(width, 1.0))),
        0.0,
        palette.line_soft,
    );
    y += 1.0 + MORE_TOP;
    let add = Minor::new(painter, words.add_point(), palette);
    let pressed = add.show(
        ui,
        id.with("add"),
        pos2(left + CELL_X, y),
        next.is_some(),
        palette,
        state,
    );
    // Why it is off, beside it: a switched-off button takes no focus.
    if next.is_none() {
        let glyph = explain::glyph(size::SMALL);
        explain::show(
            ui,
            id.with("no room"),
            pos2(
                left + CELL_X + add.width() + look::SPACE[2],
                y + (Minor::height() - glyph) / 2.0,
            ),
            size::SMALL,
            &explain::Says::plain(words, words.no_room_for_point()),
            palette,
            &mut state.focus,
        );
    }
    if pressed && let Some(spot) = next {
        changes.push(Change::Add {
            celsius: spot.celsius,
            percent: spot.percent,
        });
        kept.focus_next = Some(spot.at);
    }
    y += Minor::height() + MORE_BOTTOM;
    (y - top, changes)
}

/// A number field of the table: its text while it is typed into, else the
/// point's; taken on Enter or when the keyboard leaves it, and at once when
/// the arrow keys or the spin buttons step it as `spin` says
/// (`number_field.rs`). Says the number taken, if one was.
#[expect(
    clippy::too_many_arguments,
    reason = "the field, its row and the frame's keyboard"
)]
fn field_show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    shown: &str,
    spin: Spin,
    key: (usize, bool),
    name: &str,
    kept: &mut TableState,
    palette: &Palette,
    focus: &mut Focus,
    changes: &mut Vec<Change>,
) -> Option<f64> {
    let painter = ui.painter();
    let focused = ui.ctx().memory(|memory| memory.has_focus(id));
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, radius(4.0), palette.bg_sunken);
    painter.rect_stroke(
        boxed,
        radius(4.0),
        Stroke::new(
            1.0,
            if focused {
                palette.accent
            } else {
                palette.line_strong
            },
        ),
        StrokeKind::Inside,
    );
    let mut text = kept
        .typed
        .get(&key)
        .cloned()
        .unwrap_or_else(|| shown.to_owned());
    let measure = Text::new(painter, "0", Face::Mono, size::TEXT, 0.0, palette.ink);
    let inner = Rect::from_min_max(
        pos2(
            rect.min.x + 1.0 + FIELD_PAD,
            rect.center().y - measure.galley_baseline()
                + measure.baseline_in(line_height(size::TEXT))
                - line_height(size::TEXT) / 2.0,
        ),
        pos2(rect.max.x - 1.0 - FIELD_PAD, rect.max.y - 1.0),
    );
    let mut child = crate::shell::child(ui, inner, ui.clip_rect());
    let response = child.add(
        TextEdit::singleline(&mut text)
            .id(id)
            .font(look::mono(size::TEXT))
            .text_color(palette.ink)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .desired_width(inner.width() - number_field::SPIN),
    );
    focus.stop(ui, &response, Ring::around(rect, 4.0));
    access::field(&child, &response);
    number_field::name(ui, id, name);

    // Focus on a field selects its row.
    if response.gained_focus() {
        changes.push(Change::Select(key.0));
    }
    if response.changed() {
        kept.typed.insert(key, text.clone());
    }
    if let Some(next) = number_field::stepped_to(ui, id, rect, response.has_focus(), &text, spin) {
        kept.typed.remove(&key);
        return Some(next);
    }
    let enter = response.has_focus() && ui.input(|input| input.key_pressed(Key::Enter));
    if response.lost_focus() || enter {
        // An emptied field is no value of nought: put back as it was.
        return kept
            .typed
            .remove(&key)
            .and_then(|typed| typed_number(&typed));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A table of automatic width: each column between its narrowest and its
    /// widest, the room shared out by the difference.
    #[test]
    fn a_table_shares_its_width_out_by_its_columns_content() {
        let shared = columns(100.0, &[(20.0, 20.0), (30.0, 50.0), (30.0, 70.0)]);
        assert!((shared.iter().sum::<f32>() - 100.0).abs() < 1e-3);
        assert!((shared[0] - 20.0).abs() < 1e-3);
        assert!(shared[2] > shared[1], "{shared:?}");
        let roomy = columns(200.0, &[(20.0, 20.0), (30.0, 50.0)]);
        assert!((roomy.iter().sum::<f32>() - 200.0).abs() < 1e-3);
    }

    #[test]
    fn a_typed_number_takes_either_separator() {
        assert_eq!(typed_number(" 54,5 "), Some(54.5));
        assert_eq!(typed_number("60"), Some(60.0));
        assert_eq!(typed_number(""), None);
        assert_eq!(field_text(60.0), "60");
    }

    /// The table of three points,
    /// 30 °C/20 %, 50 °C/50 % and 70 °C/100 %, nothing shaping them, drawn
    /// alone with somewhere for what it asks to go. It is a view
    /// onto the points: what it asks is kept, and the points stay as given.
    mod mounted {
        use egui::accesskit::Role;
        use egui::epaint::ClippedShape;
        use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput};
        use egui_kittest::kittest::{AccessKitNode, State as Tree};

        use super::*;
        use crate::curves::shape::nothing;
        use crate::preferences::Preferences;
        use crate::words::Speech;

        const POINTS: [Pair; 3] = [[30.0, 20.0], [50.0, 50.0], [70.0, 100.0]];

        fn speech() -> Speech {
            Speech::new(Locale::restore(None, None, "de-DE"))
        }

        fn table_id() -> Id {
            Id::NULL.with("table")
        }

        fn a_table<'a>(
            points: &'a [Pair],
            shape: &'a Shaping,
            selected: Option<usize>,
            preview: Option<&'a str>,
        ) -> Table<'a> {
            Table {
                points,
                shape,
                selected,
                effective_of: None,
                unit: "%",
                preview,
            }
        }

        /// A control as a screen reader is told it: its role, its name, its
        /// value, whether it is off, and its box.
        #[derive(Debug, Clone)]
        struct Said {
            role: Role,
            name: String,
            value: Option<String>,
            disabled: bool,
            rect: Rect,
        }

        struct Bench {
            ctx: Context,
            state: State,
            /// The words the table is drawn in.
            speech: Speech,
            kept: TableState,
            time: f64,
            changes: Vec<Change>,
            shapes: Vec<ClippedShape>,
            tree: Option<Tree>,
        }

        fn key_event(key: Key, modifiers: Modifiers, pressed: bool) -> Event {
            Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }
        }

        fn button(at: Pos2, pressed: bool) -> Event {
            Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }
        }

        impl Bench {
            fn new() -> Self {
                let ctx = crate::charts::testing::context();
                ctx.enable_accesskit();
                let mut state = State::from_preferences(&Preferences::default());
                state.speech = speech();
                Self {
                    ctx,
                    state,
                    speech: speech(),
                    kept: TableState::default(),
                    time: 0.0,
                    changes: Vec::new(),
                    shapes: Vec::new(),
                    tree: None,
                }
            }

            fn frame(&mut self, table: &Table<'_>, events: Vec<Event>) {
                self.time += 0.05;
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                    time: Some(self.time),
                    events,
                    ..RawInput::default()
                };
                let speech = self.speech;
                let locale = *speech.locale();
                let (state, kept, changes) = (&mut self.state, &mut self.kept, &mut self.changes);
                let mut output = self.ctx.run_ui(input, |ui| {
                    access::begin(ui.ctx());
                    state.focus.begin(ui);
                    let (_, made) = show(
                        ui,
                        table_id(),
                        20.0,
                        480.0,
                        20.0,
                        table,
                        kept,
                        &look::DARK,
                        &locale,
                        &*speech,
                        state,
                    );
                    changes.extend(made);
                    state.focus.end(ui, &look::DARK);
                    access::finish(ui.ctx());
                });
                output.textures_delta.clear();
                if let Some(update) = output.platform_output.accesskit_update.take() {
                    match &mut self.tree {
                        Some(tree) => tree.update(update),
                        None => self.tree = Some(Tree::new(update)),
                    }
                }
                self.shapes = output.shapes;
            }

            /// Drawn twice: the second pass tells a screen reader what the
            /// first laid out.
            fn open(table: &Table<'_>) -> Self {
                let mut bench = Self::new();
                bench.frame(table, Vec::new());
                bench.frame(table, Vec::new());
                bench
            }

            fn every(&self) -> Vec<Said> {
                fn walk(node: &AccessKitNode<'_>, into: &mut Vec<Said>) {
                    for child in node.children() {
                        #[expect(
                            clippy::cast_possible_truncation,
                            reason = "a window's coordinates fit an f32"
                        )]
                        let rect = child.bounding_box().map_or(Rect::NOTHING, |bounds| {
                            Rect::from_min_max(
                                pos2(bounds.x0 as f32, bounds.y0 as f32),
                                pos2(bounds.x1 as f32, bounds.y1 as f32),
                            )
                        });
                        into.push(Said {
                            role: child.role(),
                            name: child.label().unwrap_or_default(),
                            value: child.value(),
                            disabled: child.is_disabled(),
                            rect,
                        });
                        walk(&child, into);
                    }
                }
                let mut all = Vec::new();
                if let Some(tree) = &self.tree {
                    walk(&tree.root(), &mut all);
                }
                all
            }

            /// The control a screen reader is told of by this name.
            fn control(&self, name: &str) -> Said {
                self.every()
                    .into_iter()
                    .find(|said| said.name == name)
                    .unwrap_or_else(|| panic!("no {name:?} in {:#?}", self.every()))
            }

            /// What a field shows.
            fn value(&self, name: &str) -> String {
                self.control(name).value.unwrap_or_default()
            }

            /// The field of a row and a column, its text typed over with
            /// `text` and taken with Enter (`commit`).
            fn commit(&mut self, table: &Table<'_>, index: usize, celsius: bool, text: &str) {
                self.write(table, index, celsius, text);
                self.frame(table, vec![key_event(Key::Enter, Modifiers::NONE, true)]);
                self.frame(table, Vec::new());
            }

            /// The same, typed and not taken (`write`).
            fn write(&mut self, table: &Table<'_>, index: usize, celsius: bool, text: &str) {
                let field = table_id().with(("field", index, celsius));
                self.ctx.memory_mut(|memory| memory.request_focus(field));
                self.frame(table, Vec::new());
                self.frame(table, vec![key_event(Key::A, Modifiers::COMMAND, true)]);
                let typed = if text.is_empty() {
                    key_event(Key::Delete, Modifiers::NONE, true)
                } else {
                    Event::Text(text.to_owned())
                };
                self.frame(table, vec![typed]);
            }

            /// A press on the control of this name.
            fn press(&mut self, table: &Table<'_>, name: &str) {
                let at = self.control(name).rect.center();
                self.frame(table, vec![Event::PointerMoved(at)]);
                self.frame(table, vec![button(at, true)]);
                self.frame(table, vec![button(at, false)]);
                self.frame(table, Vec::new());
            }

            fn edits(&self) -> Vec<Change> {
                self.changes
                    .iter()
                    .copied()
                    .filter(|change| matches!(change, Change::Point { .. }))
                    .collect()
            }

            fn removed(&self) -> Vec<usize> {
                self.changes
                    .iter()
                    .filter_map(|change| match change {
                        Change::Remove(at) => Some(*at),
                        _ => None,
                    })
                    .collect()
            }

            fn texts(&self) -> Vec<String> {
                crate::charts::testing::texts(&self.shapes)
                    .into_iter()
                    .map(|(text, _)| text)
                    .collect()
            }
        }

        fn names(speech: &Speech, index: usize) -> (String, String) {
            (
                format!("{} {index}", speech.temperature_column()),
                format!("{} {index}", speech.output_column()),
            )
        }

        fn point(index: usize, celsius: f64, percent: f64) -> Change {
            Change::Point {
                index,
                celsius,
                percent,
            }
        }

        // the table of a curve's points

        #[test]
        fn lists_every_point_with_both_of_its_numbers() {
            let shape = nothing();
            let bench = Bench::open(&a_table(&POINTS, &shape, Some(0), None));
            // Numbered from one, because the rows are counted for a reader
            // and not indexed for a program.
            let speech = speech();
            let (first_t, first_o) = names(&speech, 1);
            let (third_t, third_o) = names(&speech, 3);
            assert_eq!(bench.value(&first_t), "30");
            assert_eq!(bench.value(&first_o), "20");
            assert_eq!(bench.value(&third_t), "70");
            assert_eq!(bench.value(&third_o), "100");
        }

        #[test]
        fn carries_the_untouched_half_of_the_point_along_off_the_point() {
            let shape = nothing();
            let table = a_table(&POINTS, &shape, Some(0), None);
            let mut bench = Bench::open(&table);
            bench.commit(&table, 1, true, "55");
            // Both numbers, and the duty is the one the point holds - 50 -
            // and not whatever stands in a field.
            assert_eq!(bench.edits(), [point(1, 55.0, 50.0)]);
        }

        #[test]
        fn carries_the_temperature_along_when_the_duty_is_the_one_edited() {
            let shape = nothing();
            let table = a_table(&POINTS, &shape, Some(0), None);
            let mut bench = Bench::open(&table);
            bench.commit(&table, 1, false, "60");
            assert_eq!(bench.edits(), [point(1, 50.0, 60.0)]);
        }

        #[test]
        fn names_the_row_that_was_edited_and_no_other() {
            // The index, not the number on screen: the rows read 1, 2, 3 and
            // the parent counts from nought.
            let shape = nothing();
            let table = a_table(&POINTS, &shape, Some(0), None);
            let mut bench = Bench::open(&table);
            bench.commit(&table, 2, true, "75");
            assert_eq!(bench.edits(), [point(2, 75.0, 100.0)]);
        }

        #[test]
        fn puts_an_emptied_field_back_the_way_it_was() {
            let shape = nothing();
            let table = a_table(&POINTS, &shape, Some(0), None);
            let mut bench = Bench::open(&table);
            bench.commit(&table, 0, false, "");
            assert_eq!(bench.edits(), []);
            bench.frame(&table, Vec::new());
            assert_eq!(bench.value(&names(&speech(), 1).1), "20");
        }

        #[test]
        fn says_nothing_while_the_number_is_still_being_typed() {
            let shape = nothing();
            let table = a_table(&POINTS, &shape, Some(0), None);
            let mut bench = Bench::open(&table);
            bench.write(&table, 0, true, "4");
            bench.frame(&table, Vec::new());
            assert_eq!(bench.edits(), []);
        }

        #[test]
        fn asks_for_the_row_it_is_told_to_remove() {
            let shape = nothing();
            let table = a_table(&POINTS, &shape, Some(0), None);
            let mut bench = Bench::open(&table);
            bench.press(&table, &format!("{} 2", speech().remove()));
            assert_eq!(bench.removed(), [1]);
        }

        #[test]
        fn removes_nothing_by_itself() {
            let shape = nothing();
            let table = a_table(&POINTS, &shape, Some(0), None);
            let mut bench = Bench::open(&table);
            bench.commit(&table, 0, true, "35");
            bench.press(&table, &format!("{} 3", speech().remove()));
            // It asks and the parent decides.
            assert_eq!(bench.removed(), [2]);
            assert_eq!(bench.value(&names(&speech(), 3).0), "70");
        }

        #[test]
        fn neither_sorts_nor_limits_what_it_was_given() {
            // Out of order and past the ends of both axes: the limits and
            // the order are the parent's.
            let shape = nothing();
            let points = [[70.0, 120.0], [30.0, -5.0]];
            let bench = Bench::open(&a_table(&points, &shape, Some(0), None));
            let speech = speech();
            assert_eq!(bench.value(&names(&speech, 1).0), "70");
            assert_eq!(bench.value(&names(&speech, 1).1), "120");
            assert_eq!(bench.value(&names(&speech, 2).0), "30");
            assert_eq!(bench.value(&names(&speech, 2).1), "-5");
        }

        #[test]
        fn is_off_where_no_whole_degree_is_left_free() {
            let shape = nothing();
            let points = [[199.0, 10.0], [200.0, 20.0]];
            let table = a_table(&points, &shape, None, None);
            let mut bench = Bench::open(&table);
            let add = speech().add_point();
            assert_eq!(bench.control(add).role, Role::Button);
            assert!(bench.control(add).disabled);
            bench.press(&table, add);
            assert!(
                !bench
                    .changes
                    .iter()
                    .any(|change| matches!(change, Change::Add { .. }))
            );
        }

        // the start duty in the effective column

        /// The cells of the column that hang an explanation off their
        /// figure, as the table works them out.
        fn explained(shape: &Shaping) -> Vec<bool> {
            let speech = speech();
            let table = a_table(&POINTS, shape, None, None);
            POINTS
                .iter()
                .map(|point| {
                    let applied = effective(point[1], shape);
                    let differs = (applied - point[1]).abs() > 0.05;
                    says_of(*point, applied, differs, &table, &*speech).is_some()
                })
                .collect()
        }

        #[test]
        fn explains_the_start_where_a_fan_from_standstill_gets_more_than_the_row() {
            // 20 % is run as it stands, but a fan starting there is given
            // 45 % first; 50 % and 100 % are more than the start.
            let shape = Shaping {
                start: Some(45.0),
                ..nothing()
            };
            assert_eq!(explained(&shape), [true, false, false]);
        }

        #[test]
        fn explains_nothing_where_no_start_duty_is_set() {
            assert_eq!(explained(&nothing()), [false, false, false]);
        }

        // the effective column of a preview (ADR-0111)

        #[test]
        fn names_the_output_it_is_worked_out_for_over_the_column() {
            let speech = speech();
            let shape = Shaping {
                minimum: 35.0,
                ..nothing()
            };
            let bench = Bench::open(&a_table(&POINTS, &shape, Some(0), Some("Hecklüfter")));
            let texts = bench.texts();
            // The heading is set in capitals, as `text-transform` sets it.
            assert!(
                texts.contains(&speech.effective_column().to_uppercase()),
                "{texts:?}"
            );
            assert!(
                texts.contains(&speech.preview_of("Hecklüfter")),
                "{texts:?}"
            );
            // And works the column out with that output's floor.
            assert!(texts.iter().any(|text| text.contains("35")), "{texts:?}");
        }

        #[test]
        fn names_nothing_where_the_column_is_what_is_in_force() {
            let shape = nothing();
            let bench = Bench::open(&a_table(&POINTS, &shape, Some(0), None));
            let speech = speech();
            assert!(!bench.texts().contains(&speech.preview_of("")));
        }

        // the point table in °F (ADR-0115): German in °F, the first row chosen

        fn fahrenheit() -> Locale {
            Locale::restore(Some("de"), Some("fahrenheit"), "de-DE")
        }

        /// 130 °F as the configuration holds it: no whole °C.
        fn hot() -> f64 {
            fahrenheit().from_shown(130.0)
        }

        impl Bench {
            /// The table in °F, drawn twice.
            fn in_fahrenheit(table: &Table<'_>) -> Self {
                let mut bench = Self::new();
                bench.speech = Speech::new(fahrenheit());
                bench.state.speech = bench.speech;
                bench.frame(table, Vec::new());
                bench.frame(table, Vec::new());
                bench
            }

            /// A field given the keyboard and left without a key.
            fn look_at(&mut self, table: &Table<'_>, index: usize, celsius: bool) {
                let field = table_id().with(("field", index, celsius));
                self.ctx.memory_mut(|memory| memory.request_focus(field));
                self.frame(table, Vec::new());
                self.ctx.memory_mut(|memory| memory.surrender_focus(field));
                self.frame(table, Vec::new());
                self.frame(table, Vec::new());
            }
        }

        #[test]
        fn shows_the_points_in_fahrenheit_with_fahrenheit_beside_them() {
            let shape = nothing();
            let bench = Bench::in_fahrenheit(&a_table(&POINTS, &shape, Some(0), None));
            let speech = Speech::new(fahrenheit());
            assert_eq!(bench.value(&names(&speech, 1).0), "86");
            assert_eq!(bench.value(&names(&speech, 2).0), "122");
            assert_eq!(bench.value(&names(&speech, 3).0), "158");
            let texts = bench.texts().join(" ");
            assert!(texts.contains("°F"), "{texts}");
            assert!(!texts.contains("°C"), "{texts}");
        }

        #[test]
        fn hands_up_a_temperature_typed_in_fahrenheit_as_the_exact_celsius() {
            let shape = nothing();
            let table = a_table(&POINTS, &shape, Some(0), None);
            let mut bench = Bench::in_fahrenheit(&table);
            bench.commit(&table, 1, true, "130");
            assert_eq!(bench.edits(), [point(1, hot(), 50.0)]);
            assert!(hot().fract().abs() > 1e-9);
        }

        #[test]
        fn reads_a_point_stored_from_fahrenheit_back_as_the_fahrenheit_it_was_typed_in() {
            let shape = nothing();
            let points = [[30.0, 20.0], [hot(), 50.0], [70.0, 100.0]];
            let bench = Bench::in_fahrenheit(&a_table(&points, &shape, Some(0), None));
            let speech = Speech::new(fahrenheit());
            assert_eq!(bench.value(&names(&speech, 2).0), "130");
        }

        #[test]
        fn writes_nothing_for_a_field_that_is_looked_at_and_left() {
            let shape = nothing();
            let points = [[30.0, 20.0], [54.0, 50.0], [70.0, 100.0]];
            let table = a_table(&points, &shape, Some(0), None);
            let mut bench = Bench::in_fahrenheit(&table);
            // 54 °C is 129.2 °F: shown so, and not rounded back into the
            // curve.
            let speech = Speech::new(fahrenheit());
            assert_eq!(bench.value(&names(&speech, 2).0), "129.2");
            bench.look_at(&table, 1, true);
            assert_eq!(bench.edits(), []);
        }

        #[test]
        fn carries_the_temperature_along_untouched_when_the_duty_is_edited() {
            let shape = nothing();
            let points = [[30.0, 20.0], [54.0, 50.0], [70.0, 100.0]];
            let table = a_table(&points, &shape, Some(0), None);
            let mut bench = Bench::in_fahrenheit(&table);
            bench.commit(&table, 1, false, "60");
            assert_eq!(bench.edits(), [point(1, 54.0, 60.0)]);
        }
    }
}
