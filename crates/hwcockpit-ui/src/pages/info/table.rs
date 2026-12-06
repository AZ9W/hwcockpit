// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The list of builds: the card "Komponenten" of the info page (ADR-0128).
//!
//! **Nothing is reckoned here**: which rows there are and what each says is
//! `parts_of` in `parts.rs`, the sentences under the list `foot_of`. This
//! draws them.
//!
//! **A table, and rows of name and value where it does not fit.** From 730 px
//! of the card's own width six columns under their heads: the component, a
//! program's version, commit and that commit's day - or one thing across the
//! three where the row is not a program's -, the memory it holds, and how it
//! stands. The five in front of the last take what their longest entry needs,
//! the commit's held to fourteen characters, with
//! 16 px between them; the last takes the rest. Narrower, every row is
//! its name with its values under it, each behind the head of its column.
//!
//! **The marks**: a tick where a row was checked and fits, the mark of
//! caution where it is known not to, nothing where it cannot be said - and
//! the mark that opens the sentence behind the few words in its sheet
//! (`explain.rs`).
//!
//! **The memory a row holds** (ADR-0137): a figure in the digits' face, in a
//! box as wide as the longest figure the column is held ready for and
//! right-aligned in it (`memory_room_of`), a dash with its reason as a tip
//! where a reading is missing, or the dash and a word behind it where the
//! row is no process.
//!
//! Measured on 2026-11-01 at 1240 by 1900: the
//! card from 195.56, its list from 241.86 - the heads' row 26.22 high, a row
//! 31.30 and the last 25.30 -, the columns 141.52, 49.36, 51.28, 73.25 and
//! 109.78 wide with 16 between them and the last 441.81; the sentences 10
//! under the list, 6 apart.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Id, Painter, Rect, Role, Ui, pos2, vec2};

use super::held::{Memory, memory_room_of};
use super::parts::{Part, Tone};
use crate::components::{explain, hint};
use crate::look::{Palette, SPACE, size};
use crate::shell::access::{self, Told};
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::shell::{State, snapped};
use crate::words::Words;

/// From how wide a list the rows stand as a table.
const TABLE_FROM: f32 = 730.0;

/// How many characters the commit's column takes at most before it breaks a
/// name.
const COMMIT_CHARS: f32 = 14.0;

/// What the card is handed.
pub(super) struct List<'a> {
    pub(super) parts: &'a [Part],
    pub(super) foot: &'a [&'static str],
}

/// The few words of a row's last column, laid out: the mark in front, the
/// words, and the mark of the sentence behind them.
struct Says {
    text: Text,
    /// The words broken into the lines of the table's last column, where
    /// they are wider than its room; none
    /// where they stand on one line.
    broken: Option<Vec<Text>>,
    tone: Tone,
    why: Option<String>,
}

/// One row, its texts laid out.
struct Row {
    name: Text,
    sub: bool,
    /// The program's three values, or what stands across them.
    three: [Option<Text>; 3],
    across: Option<Text>,
    memory: Option<Cell>,
    says: Option<Says>,
    records: Vec<Text>,
}

/// What a row's cell of the memory draws.
enum Cell {
    Figure { text: Text },
    Missing { dash: Text, why: &'static str },
    NoProcess { text: Text },
}

impl Cell {
    fn width(&self) -> f32 {
        match self {
            Self::Figure { text, .. } | Self::NoProcess { text } => text.width(),
            Self::Missing { dash, .. } => dash.width(),
        }
    }

    fn face(&self) -> (Face, f32) {
        match self {
            Self::Figure { .. } => (Face::Mono, size::DETAIL),
            _ => (Face::Body, size::TEXT),
        }
    }
}

/// A head of a column, in the small capitals a label is set in.
fn caps(painter: &Painter, word: &str, palette: &Palette) -> Text {
    Text::new(
        painter,
        &word.to_uppercase(),
        Face::Semibold,
        size::CAPS,
        0.08 * size::CAPS,
        palette.ink_faint,
    )
}

/// A string of the machine's: the digits' face at `size::DETAIL`.
fn ident(painter: &Painter, said: &str, palette: &Palette) -> Text {
    Text::new(painter, said, Face::Mono, size::DETAIL, 0.0, palette.ink)
}

/// Lines broken anywhere where a word is longer than `width`: a file's
/// path, a digest.
fn anywhere(
    painter: &Painter,
    said: &str,
    face: Face,
    at: f32,
    ink: egui::Color32,
    width: f32,
) -> Vec<Text> {
    let mut lines = Vec::new();
    for line in wrapped(painter, said, face, at, ink, width, 0.0) {
        if line.width() <= width + 0.01 {
            lines.push(line);
            continue;
        }
        let mut piece = String::new();
        for letter in line.text().chars() {
            let longer = format!("{piece}{letter}");
            if !piece.is_empty()
                && Text::new(painter, &longer, face, at, 0.0, ink).width() > width + 0.01
            {
                lines.push(Text::new(painter, &piece, face, at, 0.0, ink));
                piece = letter.to_string();
            } else {
                piece = longer;
            }
        }
        lines.push(Text::new(painter, &piece, face, at, 0.0, ink));
    }
    lines
}

/// Lays a row's texts out.
fn row_of(painter: &Painter, part: &Part, palette: &Palette) -> Row {
    let name = Text::new(
        painter,
        &part.name,
        if part.sub { Face::Body } else { Face::Semibold },
        size::BODY,
        0.0,
        palette.ink,
    );
    let three = [&part.version, &part.commit, &part.day]
        .map(|value| value.as_deref().map(|value| ident(painter, value, palette)));
    let across = part
        .across
        .as_deref()
        .map(|across| ident(painter, across, palette))
        .or_else(|| {
            part.absent.map(|absent| {
                Text::new(
                    painter,
                    absent,
                    Face::Body,
                    size::TEXT,
                    0.0,
                    palette.ink_faint,
                )
            })
        });
    let memory = part.memory.as_ref().map(|memory| match memory {
        Memory::Figure { text } => Cell::Figure {
            text: ident(painter, text, palette),
        },
        Memory::Missing { why } => Cell::Missing {
            dash: Text::new(painter, "–", Face::Body, size::TEXT, 0.0, palette.ink_faint),
            why,
        },
        Memory::NoProcess { because } => Cell::NoProcess {
            text: Text::new(
                painter,
                &format!("– {because}"),
                Face::Body,
                size::TEXT,
                0.0,
                palette.ink_faint,
            ),
        },
    });
    let says = part.note.map(|note| Says {
        text: Text::new(
            painter,
            note,
            Face::Body,
            size::TEXT,
            0.0,
            if part.tone == Tone::Warn {
                palette.warn
            } else {
                palette.ink_dim
            },
        ),
        broken: None,
        tone: part.tone,
        why: part.why.clone(),
    });
    Row {
        name,
        sub: part.sub,
        three,
        across,
        memory,
        says,
        records: Vec::new(),
    }
}

/// How wide the last column's few words stand: the mark, the words, the
/// mark of the sentence.
fn says_width(says: &Says) -> f32 {
    let mark = if says.tone == Tone::Plain {
        0.0
    } else {
        size::TEXT + SPACE[2]
    };
    let why = if says.why.is_some() {
        SPACE[2] + explain::glyph(size::TEXT)
    } else {
        0.0
    };
    mark + says.text.width() + why
}

/// Draws the card from `left` and `top`, `width` wide, framed; says how tall
/// it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the card's place, what it lists and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    list: &List<'_>,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    crate::pages::settings::card(
        ui,
        left,
        top,
        width,
        words.info_parts(),
        palette,
        |inside, body_top, inside_width| {
            let x = inside + SPACE[6];
            let inner = inside_width - 2.0 * SPACE[6];
            let mut y = body_top + SPACE[2];
            y = if inner >= TABLE_FROM {
                table(ui, id, x, y, inner, list.parts, words, palette, state)
            } else {
                stacked(ui, id, x, y, inner, list.parts, words, palette, state)
            };
            // The sentences under the list.
            let line = line_height(size::TEXT);
            for (at, sentence) in list.foot.iter().enumerate() {
                y += if at == 0 { SPACE[4] } else { SPACE[2] };
                for text in wrapped(
                    ui.painter(),
                    sentence,
                    Face::Body,
                    size::TEXT,
                    palette.ink_dim,
                    inner,
                    0.0,
                ) {
                    text.paint_in_line(ui.painter(), pos2(x, y), line);
                    y += line;
                }
            }
            y + SPACE[5]
        },
    )
}

/// The figure of a row's memory in its box, right-aligned, or
/// the dash with its words; says the box's right edge.
#[expect(
    clippy::too_many_arguments,
    reason = "the cell, its place and the frame's state"
)]
fn memory_cell(
    ui: &Ui,
    id: Id,
    cell: &Cell,
    x: f32,
    baseline: f32,
    room: f32,
    palette: &Palette,
    state: &mut State,
) {
    let line = line_height(cell.face().1);
    match cell {
        Cell::Figure { text } => {
            let left = x + (room - text.width()).max(0.0);
            hint::show(ui, id, text, left, baseline, line, None, palette, state);
        }
        Cell::Missing { dash, why } => {
            let drawn = hint::show(ui, id, dash, x, baseline, line, Some(why), palette, state);
            // The word behind the dash, for a screen reader alone
            // (`value_missing`): a dash is
            // read as nothing, or as a minus.
            let speech = state.speech;
            Told::new(Role::Label)
                .named(speech.value_missing())
                .at(ui, id.with("missing"), drawn);
        }
        Cell::NoProcess { text } => {
            text.paint_on_baseline(ui.painter(), x, baseline);
        }
    }
}

/// The last column's few words from `x` on `baseline`: the mark, the words,
/// the mark of the sentence, named after the row's component `topic`.
#[expect(
    clippy::too_many_arguments,
    reason = "the cell's words, its row's name, its place and the frame's"
)]
fn says_cell(
    ui: &Ui,
    id: Id,
    says: &Says,
    topic: &str,
    x: f32,
    baseline: f32,
    palette: &Palette,
    state: &mut State,
) {
    let line = line_height(size::TEXT);
    let above = baseline_in(Face::Body, size::TEXT, line);
    let mut at = x;
    // The words' lines: one, or as many as they were broken into.
    #[expect(clippy::cast_precision_loss, reason = "a line or two")]
    let more = says
        .broken
        .as_ref()
        .map_or(0.0, |lines| lines.len().saturating_sub(1) as f32 * line);
    let mark = match says.tone {
        Tone::Good => Some((Icon::Check, palette.good)),
        Tone::Warn => Some((Icon::Warning, palette.warn)),
        Tone::Plain => None,
    };
    if let Some((icon, ink)) = mark {
        // In the middle of the words' lines.
        let middle = baseline - above + f32::midpoint(line, more);
        icons::paint(
            ui,
            icon,
            Rect::from_min_size(
                pos2(at, middle - size::TEXT / 2.0),
                vec2(size::TEXT, size::TEXT),
            ),
            ink,
        );
        at += size::TEXT + SPACE[2];
    }
    if let Some(lines) = &says.broken {
        let mut on = baseline;
        let mut widest: f32 = 0.0;
        for text in lines {
            text.paint_on_baseline(ui.painter(), at, on);
            widest = widest.max(text.width());
            on += line;
        }
        at += widest;
    } else {
        says.text.paint_on_baseline(ui.painter(), at, baseline);
        at += says.text.width();
    }
    if let Some(why) = &says.why {
        let glyph = explain::glyph(size::TEXT);
        explain::show(
            ui,
            id,
            pos2(at + SPACE[2], baseline - glyph),
            size::TEXT,
            &explain::Says::about(&*state.speech, why, topic),
            palette,
            &mut state.focus,
        );
    }
}

/// How far above and below the baseline a row's last cell reaches: the
/// words' line, the sentence's mark on the baseline, and the records under
/// them, 2 px apart.
fn says_reach(says: Option<&Says>, records: &[Text]) -> (f32, f32) {
    let line = line_height(size::TEXT);
    let above = baseline_in(Face::Body, size::TEXT, line);
    let note = line_height(size::NOTE);
    #[expect(clippy::cast_precision_loss, reason = "a line or two")]
    let records_height = records.len() as f32 * (note + SPACE[0]);
    match says {
        Some(says) => {
            let glyph = if says.why.is_some() {
                explain::glyph(size::TEXT)
            } else {
                0.0
            };
            let up = above.max(glyph);
            #[expect(clippy::cast_precision_loss, reason = "a line or two")]
            let more = says
                .broken
                .as_ref()
                .map_or(0.0, |lines| lines.len().saturating_sub(1) as f32 * line);
            (up, (line - above) + more + records_height)
        }
        None if !records.is_empty() => {
            let first = baseline_in(Face::Mono, size::NOTE, note);
            (first, records_height - SPACE[0] - first)
        }
        None => (0.0, 0.0),
    }
}

/// The rows as a table under their heads; says where it ends.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the six columns, laid out and drawn in the document's order"
)]
fn table(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    parts: &[Part],
    words: &dyn Words,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let gap = SPACE[7];
    let heads = [
        words.info_part(),
        words.info_version(),
        words.info_commit(),
        words.info_committed(),
        words.info_memory(),
        words.info_check(),
    ]
    .map(|head| caps(&painter, head, palette));
    let mut rows: Vec<Row> = parts
        .iter()
        .map(|part| row_of(&painter, part, palette))
        .collect();
    // The room of a figure: as many of the digits' face's noughts as the
    // longest figure the column is held ready for has characters.
    let cells: Vec<Option<&Memory>> = parts.iter().map(|part| part.memory.as_ref()).collect();
    #[expect(clippy::cast_precision_loss, reason = "a handful of characters")]
    let room = memory_room_of(&cells, words) as f32
        * Text::new(&painter, "0", Face::Mono, size::DETAIL, 0.0, palette.ink).width();

    // The five columns in front of the last, as wide as their longest entry.
    let indent = |row: &Row| if row.sub { SPACE[5] } else { 0.0 };
    let mut columns = [0.0_f32; 5];
    for (at, head) in heads.iter().take(5).enumerate() {
        columns[at] = head.width();
    }
    for row in &rows {
        columns[0] = columns[0].max(indent(row) + row.name.width());
        for (at, value) in row.three.iter().enumerate() {
            if let Some(value) = value {
                columns[at + 1] = columns[at + 1].max(value.width());
            }
        }
        if let Some(cell) = &row.memory {
            let wide = match cell {
                Cell::Figure { text, .. } => text.width().max(room),
                other => other.width(),
            };
            columns[4] = columns[4].max(wide);
        }
    }
    let zero = Text::new(&painter, "0", Face::Body, size::BODY, 0.0, palette.ink).width();
    columns[2] = columns[2].min(heads[2].width().max(COMMIT_CHARS * zero));
    // What stands across the three takes more where it is wider than they.
    let spanned = columns[1] + columns[2] + columns[3] + 2.0 * gap;
    let across_widest = rows
        .iter()
        .filter_map(|row| row.across.as_ref().map(Text::width))
        .fold(0.0, f32::max);
    if across_widest > spanned {
        columns[3] += across_widest - spanned;
    }
    let mut lefts = [left; 6];
    for at in 1..6 {
        lefts[at] = lefts[at - 1] + columns[at - 1] + gap;
    }
    let last = (left + width - lefts[5]).max(0.0);
    // The few words of the last column broken to its room where they are
    // wider: the words take what the mark in front and the mark of the
    // sentence behind leave, the words shrinking.
    for (row, part) in rows.iter_mut().zip(parts) {
        if let (Some(says), Some(note)) = (row.says.as_mut(), part.note)
            && says_width(says) > last + 0.01
        {
            let room = last - (says_width(says) - says.text.width());
            says.broken = Some(wrapped(
                &painter,
                note,
                Face::Body,
                size::TEXT,
                if part.tone == Tone::Warn {
                    palette.warn
                } else {
                    palette.ink_dim
                },
                room.max(0.0),
                0.0,
            ));
        }
    }
    // The records under the words, broken to the last column.
    for (row, part) in rows.iter_mut().zip(parts) {
        row.records = part
            .records
            .iter()
            .flat_map(|record| {
                anywhere(
                    &painter,
                    record,
                    Face::Mono,
                    size::NOTE,
                    palette.ink_faint,
                    last,
                )
            })
            .collect();
    }

    // The columns' boxes for a screen reader: each from its left to the
    // next one's, the last to the list's edge.
    let edges = |from: usize, to: usize, top: f32, bottom: f32| {
        let right = if to < 5 { lefts[to + 1] } else { left + width };
        Rect::from_min_max(pos2(lefts[from], top), pos2(right, bottom))
    };

    // The heads, 4 px under the top and 6 px over their line.
    let caps_line = line_height(size::CAPS);
    let mut y = top + SPACE[1];
    for (head, x) in heads.iter().zip(lefts) {
        head.paint_in_line(&painter, pos2(x, y), caps_line);
    }
    y += caps_line + SPACE[2];
    hairline(ui, left, y, width, palette);
    y += 1.0;
    // A group of one row, a head over each column named by its word, which
    // is read inside it (`Role::RowGroup`, `Role::Row`,
    // `Role::ColumnHeader`).
    let head_rect = Rect::from_min_max(pos2(left, top), pos2(left + width, y));
    access::part(ui, id.with("heads"), Role::RowGroup, head_rect);
    access::part(ui, id.with("head row"), Role::Row, head_rect);
    for (at, name) in [
        words.info_part(),
        words.info_version(),
        words.info_commit(),
        words.info_committed(),
        words.info_memory(),
        words.info_check(),
    ]
    .into_iter()
    .enumerate()
    {
        Told::new(Role::ColumnHeader)
            .named(name)
            .container()
            .keeps_texts()
            .at(ui, id.with(("head", at)), edges(at, at, top, y));
    }
    let rows_top = y;

    // The rows, each on its baseline, 5 above and 5 below, parted by a
    // hairline; the last without its padding below.
    let body_line = line_height(size::BODY);
    let name_above = baseline_in(Face::Semibold, size::BODY, body_line);
    let detail_line = line_height(size::DETAIL);
    let ident_above = baseline_in(Face::Mono, size::DETAIL, detail_line);
    let text_line = line_height(size::TEXT);
    let text_above = baseline_in(Face::Body, size::TEXT, text_line);
    let count = rows.len();
    for (at, (row, part)) in rows.iter().zip(parts).enumerate() {
        let mut reach: Vec<(f32, f32)> = vec![(name_above, body_line - name_above)];
        if row.three.iter().any(Option::is_some) {
            reach.push((ident_above, detail_line - ident_above));
        }
        if row.across.is_some() {
            if part.across.is_some() {
                reach.push((ident_above, detail_line - ident_above));
            } else {
                reach.push((text_above, text_line - text_above));
            }
        }
        if let Some(cell) = &row.memory {
            let (face, at) = cell.face();
            let line = line_height(at);
            let above = baseline_in(face, at, line);
            reach.push((above, line - above));
        }
        reach.push(says_reach(row.says.as_ref(), &row.records));
        let above = reach.iter().map(|(up, _)| *up).fold(0.0, f32::max);
        let below = reach.iter().map(|(_, down)| *down).fold(0.0, f32::max);
        let content = y + 5.0;
        let baseline = content + above;
        // The row, its name the head of the row and a cell per column -
        // one across the program's three where it says one thing, each
        // there whether it holds anything or not (`Role::Row`,
        // `Role::RowHeader`, `Role::Cell`, the one across three spanning
        // them).
        let bottom = content + above + below + if at + 1 < count { 5.0 } else { 0.0 };
        let row_id = id.with(("row", &part.key));
        access::part(
            ui,
            row_id.with("row node"),
            Role::Row,
            Rect::from_min_max(pos2(left, y), pos2(left + width, bottom)),
        );
        Told::new(Role::RowHeader)
            .named(part.name.as_str())
            .container()
            .keeps_texts()
            .at(ui, row_id.with("head"), edges(0, 0, y, bottom));
        if row.across.is_some() {
            Told::new(Role::Cell).container().keeps_texts().spans(3).at(
                ui,
                row_id.with(("cell", 1)),
                edges(1, 3, y, bottom),
            );
        } else {
            for column in 1..=3 {
                access::part(
                    ui,
                    row_id.with(("cell", column)),
                    Role::Cell,
                    edges(column, column, y, bottom),
                );
            }
        }
        for column in 4..=5 {
            access::part(
                ui,
                row_id.with(("cell", column)),
                Role::Cell,
                edges(column, column, y, bottom),
            );
        }
        row.name
            .paint_on_baseline(&painter, left + indent(row), baseline);
        if let Some(across) = &row.across {
            across.paint_on_baseline(&painter, lefts[1], baseline);
        } else {
            for (column, value) in row.three.iter().enumerate() {
                if let Some(value) = value {
                    value.paint_on_baseline(&painter, lefts[column + 1], baseline);
                }
            }
        }
        if let Some(cell) = &row.memory {
            memory_cell(
                ui,
                row_id.with("memory"),
                cell,
                lefts[4],
                baseline,
                room,
                palette,
                state,
            );
        }
        let mut under = baseline + (text_line - text_above);
        if let Some(says) = &row.says {
            #[expect(clippy::cast_precision_loss, reason = "a line or two")]
            if let Some(lines) = &says.broken {
                under += lines.len().saturating_sub(1) as f32 * text_line;
            }
            says_cell(
                ui,
                row_id.with("why"),
                says,
                &part.name,
                lefts[5],
                baseline,
                palette,
                state,
            );
        } else {
            under = content;
        }
        let note_line = line_height(size::NOTE);
        for (place, record) in row.records.iter().enumerate() {
            if place > 0 || row.says.is_some() {
                under += SPACE[0];
            }
            record.paint_in_line(&painter, pos2(lefts[5], under), note_line);
            under += note_line;
        }
        y = content + above + below;
        if at + 1 < count {
            y += 5.0;
            hairline(ui, left, y, width, palette);
            y += 1.0;
        }
    }
    // The group of the rows, and the table round both groups, named by the
    // card's heading (`Role::Table`).
    access::part(
        ui,
        id.with("rows"),
        Role::RowGroup,
        Rect::from_min_max(pos2(left, rows_top), pos2(left + width, y)),
    );
    named_table(
        ui,
        id,
        Rect::from_min_max(pos2(left, top), pos2(left + width, y)),
        words,
    );
    y
}

/// The list as a table for a screen reader, named by the card's heading,
/// told once its rows are drawn: they are read inside it, whichever form
/// they are drawn in.
fn named_table(ui: &Ui, id: Id, rect: Rect, words: &dyn Words) {
    Told::new(Role::Table)
        .named(words.info_parts())
        .container()
        .keeps_texts()
        .at(ui, id.with("table"), rect);
}

/// The rows as their names with their values under them, each behind the
/// head of its column, for a card narrower than the table; says where they
/// end.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the rows, their place and the frame's state, in the document's order"
)]
fn stacked(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    parts: &[Part],
    words: &dyn Words,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let heads = [
        words.info_version(),
        words.info_commit(),
        words.info_committed(),
        words.info_memory(),
        words.info_check(),
    ]
    .map(|head| caps(&painter, head, palette));
    let body_line = line_height(size::BODY);
    let detail_line = line_height(size::DETAIL);
    let text_line = line_height(size::TEXT);
    let note_line = line_height(size::NOTE);
    let count = parts.len();
    let mut y = top;
    // A line of the row across the list, from `from` to `to`.
    let across = |from: f32, to: f32| Rect::from_min_max(pos2(left, from), pos2(left + width, to));
    for (at, part) in parts.iter().enumerate() {
        let mut row = row_of(&painter, part, palette);
        let indent = if row.sub { SPACE[5] } else { 0.0 };
        let row_top = y;
        let row_id = id.with(("row", &part.key));
        y += SPACE[2];
        // The name, the head of the row (`Role::RowHeader`).
        Told::new(Role::RowHeader)
            .named(part.name.as_str())
            .container()
            .keeps_texts()
            .at(ui, row_id.with("head"), across(y, y + body_line));
        row.name
            .paint_in_line(&painter, pos2(left + indent, y), body_line);
        y += body_line;
        // The values that say something, each behind its head; the heads'
        // column as wide as this row's widest head.
        let mut lines: Vec<(Option<&Text>, f32)> = Vec::new();
        let across_line = if part.across.is_some() {
            detail_line
        } else {
            text_line
        };
        if row.across.is_some() {
            lines.push((None, across_line));
        } else {
            for (column, value) in row.three.iter().enumerate() {
                if value.is_some() {
                    lines.push((Some(&heads[column]), detail_line));
                }
            }
        }
        if let Some(cell) = &row.memory {
            lines.push((Some(&heads[3]), line_height(cell.face().1)));
        }
        if row.says.is_some() || !part.records.is_empty() {
            lines.push((Some(&heads[4]), text_line));
        }
        let head_width = lines
            .iter()
            .filter_map(|(head, _)| head.map(Text::width))
            .fold(0.0, f32::max);
        let value_left = left + head_width + SPACE[5];
        let value_width = (left + width - value_left).max(0.0);
        row.records = part
            .records
            .iter()
            .flat_map(|record| {
                anywhere(
                    &painter,
                    record,
                    Face::Mono,
                    size::NOTE,
                    palette.ink_faint,
                    width - indent,
                )
            })
            .collect();
        let paint_head = |head: &Text, baseline: f32| {
            head.paint_on_baseline(&painter, left, baseline);
        };
        // Each value that says something a cell of the row, its head in
        // front of it (`Role::Cell`); an empty one is not drawn.
        let told = |key: usize, rect: Rect| {
            access::part(ui, row_id.with(("cell", key)), Role::Cell, rect);
        };
        if let Some(text) = &row.across {
            y += SPACE[0];
            Told::new(Role::Cell).container().keeps_texts().spans(3).at(
                ui,
                row_id.with(("cell", 1)),
                across(y, y + across_line),
            );
            text.paint_in_line(&painter, pos2(left + indent, y), across_line);
            y += across_line;
        } else {
            for (column, value) in row.three.iter().enumerate() {
                if let Some(value) = value {
                    y += SPACE[0];
                    told(column + 1, across(y, y + detail_line));
                    let baseline = y + baseline_in(Face::Mono, size::DETAIL, detail_line);
                    paint_head(&heads[column], baseline);
                    value.paint_on_baseline(&painter, value_left, baseline);
                    y += detail_line;
                }
            }
        }
        if let Some(cell) = &row.memory {
            let (face, at_size) = cell.face();
            let line = line_height(at_size);
            y += SPACE[0];
            told(4, across(y, y + line));
            let baseline = y + baseline_in(face, at_size, line);
            paint_head(&heads[3], baseline);
            memory_cell(
                ui,
                row_id.with("memory"),
                cell,
                value_left,
                baseline,
                0.0,
                palette,
                state,
            );
            y += line;
        }
        let check_top = y + SPACE[0];
        if let Some(says) = &row.says {
            y += SPACE[0];
            let baseline = y + baseline_in(Face::Body, size::TEXT, text_line);
            paint_head(&heads[4], baseline);
            if says_width(says) <= value_width + 0.01 {
                says_cell(
                    ui,
                    row_id.with("why"),
                    says,
                    &part.name,
                    value_left,
                    baseline,
                    palette,
                    state,
                );
            } else {
                says.text.paint_on_baseline(&painter, value_left, baseline);
            }
            y += text_line;
        }
        for record in &row.records {
            y += SPACE[0];
            record.paint_in_line(&painter, pos2(left + indent, y), note_line);
            y += note_line;
        }
        // The last cell: the few words and the records under them.
        if row.says.is_some() || !row.records.is_empty() {
            told(5, across(check_top, y));
        }
        // The row round its head and its cells, told once its box is known.
        let bottom = y + if at + 1 < count { 7.0 } else { 0.0 };
        access::part(
            ui,
            row_id.with("row node"),
            Role::Row,
            across(row_top, bottom),
        );
        if at + 1 < count {
            y += 7.0;
            hairline(ui, left, y, width, palette);
            y += 1.0;
        }
    }
    // Where the rows stand under one another the heads are not drawn, and
    // their group is none: the group of the
    // rows alone, in the table.
    named_table(ui, id, across(top, y), words);
    access::part(ui, id.with("rows"), Role::RowGroup, across(top, y));
    y
}

/// A hairline of `line_soft` across the list.
fn hairline(ui: &Ui, left: f32, top: f32, width: f32, palette: &Palette) {
    ui.painter().rect_filled(
        snapped(ui, Rect::from_min_size(pos2(left, top), vec2(width, 1.0))),
        0.0,
        palette.line_soft,
    );
}
