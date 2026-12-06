// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The picked line, whole: the column beside the list (ADR-0094, decision
//! 2).
//!
//! Its particulars as rows of fields (`components/field.rs`) - the
//! moment with the day and the thousandths, the level in its tone, the
//! target, and the code where the line carries one -; the message whole, in
//! a sunken block in the mono face, broken anywhere; the fields taken apart
//! into pairs (`fields_of`); and what is done with the line: "Zeile
//! kopieren", and the sentence that a line with a
//! code is an event as well. 10 px between the four.
//!
//! The column stands the height of its row and scrolls in itself, as the
//! list does: a line with a dozen fields is longer than the list beside it.
//! Then it shows the window's scroll bar at its right (`shell/scroll.rs`),
//! and is laid out narrower by the bar's strip, which its height laid out
//! at the whole width says before anything is drawn.
//! While nothing is picked it says so (`LOG_PICK`).
//!
//! Measured at 1240 by 760 on 2026-10-31, with
//! the newest line handed over from the strip: the particulars 95.03 px in
//! two columns of 464.5, the message's caption 15.22 and its block 28.67,
//! 3 apart, the pair 16.67 with the value 8 after the name, the button
//! 24 px high.

use egui::{Id, Pos2, Rect, Ui, pos2, vec2};

use crate::components::field;
use crate::components::minor::Minor;
use crate::logs::{Field, Row, Tone, fields_of, tone};
use crate::look::{Palette, SPACE, size};
use crate::shell::State;
use crate::shell::scroll;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// The gap between the caption and what it names (3 px).
const CAPTION_GAP: f32 = 3.0;

/// The block's padding round the message: 6 px above and below, 8 px
/// beside.
const BLOCK_PAD: (f32, f32) = (SPACE[2], SPACE[3]);

/// A caption in the small capitals: `size::CAPS` at weight 600
/// in `ink_faint`, spaced by 0.08 em.
pub(super) fn caps(painter: &egui::Painter, text: &str, palette: &Palette) -> Text {
    Text::new(
        painter,
        &text.to_uppercase(),
        Face::Semibold,
        size::CAPS,
        0.08 * size::CAPS,
        palette.ink_faint,
    )
}

/// Text in the mono face at `size::NOTE` broken where its column ends,
/// anywhere if a word is longer than the line.
fn broken(painter: &egui::Painter, text: &str, colour: egui::Color32, width: f32) -> Vec<Text> {
    let laid = |text: &str| Text::new(painter, text, Face::Mono, size::NOTE, 0.0, colour);
    let mut lines = Vec::new();
    for line in wrapped(painter, text, Face::Mono, size::NOTE, colour, width, 0.0) {
        if line.width() <= width + 0.01 {
            lines.push(line);
            continue;
        }
        // A word longer than the line: as many letters to a line as fit.
        let mut piece = String::new();
        for letter in line.text().chars() {
            let longer = format!("{piece}{letter}");
            if !piece.is_empty() && laid(&longer).width() > width + 0.01 {
                lines.push(laid(&piece));
                piece = letter.to_string();
            } else {
                piece = longer;
            }
        }
        if !piece.is_empty() {
            lines.push(laid(&piece));
        }
    }
    lines
}

/// The line of the mono face at `size::NOTE`.
fn note_line() -> f32 {
    line_height(size::NOTE)
}

/// The column's parts, laid out for a width.
struct Laid {
    /// Where the column's content begins.
    top: f32,
    /// The particulars: each value's lines, and the grid.
    values: Vec<Vec<Text>>,
    grid: field::Laid,
    /// The message's lines.
    message: Vec<Text>,
    /// The pairs: each name, and its value's lines.
    pairs: Vec<(Text, Vec<Text>)>,
    /// The sentence under the button, where the line has a code.
    also: Vec<Text>,
}

/// The moment of a line with the day and the thousandths: `moment_with_day`
/// and the last four of `tick`, so that the sign before the thousandths is
/// the catalogue's and said in one place.
pub(super) fn stamp(moment: u64, words: &dyn Words) -> String {
    let tick = words.tick(moment);
    let start = tick.char_indices().rev().nth(3).map_or(0, |(at, _)| at);
    format!(
        "{}{}",
        words.moment_with_day(moment),
        tick.get(start..).unwrap_or_default()
    )
}

/// The particulars' labels for a line.
fn labels(row: &Row, words: &dyn Words) -> Vec<&'static str> {
    let mut labels = vec![
        words.log_time(),
        words.log_level_column(),
        words.log_target(),
    ];
    if row.code.is_some() {
        labels.push(words.log_code());
    }
    labels
}

#[expect(
    clippy::too_many_arguments,
    reason = "the line, its fields, the column's place and the words"
)]
fn lay(
    painter: &egui::Painter,
    row: &Row,
    fields: &[Field],
    left: f32,
    top: f32,
    width: f32,
    palette: &Palette,
    words: &dyn Words,
) -> Laid {
    let level_ink = match tone(&row.level) {
        Some(Tone::Bad) => palette.bad,
        Some(Tone::Warn) => palette.warn,
        None => palette.ink,
    };
    let (_, wide) = field::columns(width, labels(row, words).len());
    let mut values = vec![
        field::text_lines(painter, &stamp(row.moment, words), wide, palette),
        vec![Text::new(
            painter,
            &row.word,
            Face::Mono,
            size::BODY,
            0.0,
            level_ink,
        )],
        field::text_lines(painter, &row.target, wide, palette),
    ];
    if let Some(code) = &row.code {
        values.push(field::text_lines(painter, code, wide, palette));
    }
    let heights: Vec<f32> = values
        .iter()
        .map(|lines| field::text_height(lines, None))
        .collect();
    let grid = field::lay(left, top, width, &heights);
    let message = broken(
        painter,
        &row.message,
        palette.ink,
        width - 2.0 * BLOCK_PAD.1,
    );
    let pairs = fields
        .iter()
        .map(|pair| {
            let name = Text::new(
                painter,
                &pair.name,
                Face::Mono,
                size::NOTE,
                0.0,
                palette.ink_faint,
            );
            let room = (width - name.width() - SPACE[3]).max(1.0);
            let value = broken(painter, &pair.value, palette.ink, room);
            (name, value)
        })
        .collect();
    let also = if row.code.is_some() {
        wrapped(
            painter,
            words.log_also_event(),
            Face::Body,
            size::SMALL,
            palette.ink_faint,
            width,
            0.0,
        )
    } else {
        Vec::new()
    };
    Laid {
        top,
        values,
        grid,
        message,
        pairs,
        also,
    }
}

#[expect(clippy::cast_precision_loss, reason = "a few lines")]
fn lines_of(count: usize, line: f32) -> f32 {
    count as f32 * line
}

/// How tall the column's content is for this line at this width: what the
/// page's grid counts as the column's own height.
pub(super) fn height(
    painter: &egui::Painter,
    row: Option<&Row>,
    width: f32,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let Some(row) = row else {
        return lines_of(
            wrapped(
                painter,
                words.log_pick(),
                Face::Body,
                size::TEXT,
                palette.ink_faint,
                width,
                0.0,
            )
            .len(),
            line_height(size::TEXT),
        );
    };
    let fields = fields_of(&row.fields);
    let laid = lay(painter, row, &fields, 0.0, 0.0, width, palette, words);
    tall(&laid)
}

/// The height of a laid-out column.
fn tall(laid: &Laid) -> f32 {
    let caption = line_height(size::CAPS) + CAPTION_GAP;
    let mut height = laid.grid.height;
    height += SPACE[4] + caption + 2.0 * BLOCK_PAD.0 + lines_of(laid.message.len(), note_line());
    if !laid.pairs.is_empty() {
        height += SPACE[4] + caption;
        height += laid
            .pairs
            .iter()
            .map(|(_, value)| lines_of(value.len().max(1), note_line()))
            .sum::<f32>();
    }
    height += SPACE[4] + Minor::height();
    if !laid.also.is_empty() {
        height += SPACE[2] + lines_of(laid.also.len(), line_height(size::SMALL));
    }
    height
}

/// Draws the column into `rect`, scrolled by `scroll`, for the line
/// `picked` or the sentence that none is; says whether "Zeile kopieren"
/// was pressed.
#[expect(
    clippy::too_many_arguments,
    reason = "the column's place, its line, its scroll and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    scroll: &mut f32,
    picked: Option<&Row>,
    palette: &Palette,
    state: &mut State,
    words: &dyn Words,
) -> bool {
    let inside = crate::shell::child(ui, rect, rect.intersect(ui.clip_rect()));
    let painter = inside.painter();
    let Some(row) = picked else {
        *scroll = 0.0;
        let line = line_height(size::TEXT);
        let mut y = rect.min.y;
        for text in wrapped(
            painter,
            words.log_pick(),
            Face::Body,
            size::TEXT,
            palette.ink_faint,
            rect.width(),
            0.0,
        ) {
            text.paint_in_line(painter, pos2(rect.min.x, y), line);
            y += line;
        }
        return false;
    };
    let fields = fields_of(&row.fields);
    let measure = |width: f32| lay(painter, row, &fields, 0.0, 0.0, width, palette, words);
    let measured = measure(rect.width());
    // The column leaves the scroll bar its strip while it scrolls.
    let room = scroll::reserved(tall(&measured), rect.height(), 0.0);
    let column = Rect::from_min_max(rect.min, pos2(rect.max.x - room, rect.max.y));
    let measured = if room > 0.0 {
        measure(column.width())
    } else {
        measured
    };
    let most = scroll::most(tall(&measured), rect.height());
    if inside.rect_contains_pointer(rect) {
        let delta = inside.input(|input| input.smooth_scroll_delta.y);
        *scroll -= delta;
    }
    *scroll = scroll.clamp(0.0, most);
    let top = rect.min.y - *scroll;
    let laid = lay(
        painter,
        row,
        &fields,
        rect.min.x,
        top,
        column.width(),
        palette,
        words,
    );
    let pressed = paint(&inside, id, column, &laid, row, palette, state, words);
    *scroll = scroll::bar(
        &inside,
        &scroll::Bar {
            id: id.with("bar"),
            layer: inside.layer_id(),
            strip: scroll::strip(rect, scroll::Axis::Down),
            clip: rect.intersect(ui.clip_rect()),
            axis: scroll::Axis::Down,
            length: rect.height(),
            most,
        },
        *scroll,
        palette,
    );
    pressed
}

/// Paints a laid-out column; says whether its button was pressed.
#[expect(
    clippy::too_many_arguments,
    reason = "the column's place, its parts and the frame's state"
)]
fn paint(
    ui: &Ui,
    id: Id,
    rect: Rect,
    laid: &Laid,
    row: &Row,
    palette: &Palette,
    state: &mut State,
    words: &dyn Words,
) -> bool {
    let painter = ui.painter();
    let left = rect.min.x;
    let width = rect.width();
    let caps_line = line_height(size::CAPS);
    let body_line = line_height(size::BODY);
    let note = note_line();

    // The particulars.
    field::paint(ui, &laid.grid, &labels(row, words), palette);
    for (at, lines) in laid.grid.values.iter().zip(&laid.values) {
        let mut y = at.y;
        for text in lines {
            text.paint_in_line(painter, pos2(at.x, y), body_line);
            y += body_line;
        }
    }
    let mut y = laid.top + laid.grid.height + SPACE[4];

    // The message in full, sunk into the card.
    caps(painter, words.log_message(), palette).paint_in_line(painter, pos2(left, y), caps_line);
    y += caps_line + CAPTION_GAP;
    let block = Rect::from_min_size(
        pos2(left, y),
        vec2(
            width,
            2.0 * BLOCK_PAD.0 + lines_of(laid.message.len(), note),
        ),
    );
    painter.rect_filled(
        crate::shell::snapped(ui, block),
        crate::shell::radius(4.0),
        palette.bg_sunken,
    );
    let mut line_y = y + BLOCK_PAD.0;
    for text in &laid.message {
        text.paint_in_line(painter, pos2(left + BLOCK_PAD.1, line_y), note);
        line_y += note;
    }
    y = block.max.y;

    // The fields as pairs, a name and its value to a line.
    if !laid.pairs.is_empty() {
        y += SPACE[4];
        caps(painter, words.log_field_values(), palette).paint_in_line(
            painter,
            pos2(left, y),
            caps_line,
        );
        y += caps_line + CAPTION_GAP;
        for (name, value) in &laid.pairs {
            name.paint_in_line(painter, pos2(left, y), note);
            let x = left + name.width() + SPACE[3];
            let mut line_y = y;
            for text in value {
                text.paint_in_line(painter, pos2(x, line_y), note);
                line_y += note;
            }
            y += lines_of(value.len().max(1), note);
        }
    }

    // What is done with the line.
    y += SPACE[4];
    let copy = Minor::new(painter, words.log_copy_line(), palette);
    let pressed = copy.show(
        ui,
        id.with("copy"),
        Pos2::new(left, y),
        true,
        palette,
        state,
    );
    y += Minor::height();
    if !laid.also.is_empty() {
        y += SPACE[2];
        let small = line_height(size::SMALL);
        for text in &laid.also {
            text.paint_in_line(painter, pos2(left, y), small);
            y += small;
        }
    }
    pressed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    #[test]
    fn the_moment_has_its_day_and_its_thousandths_in_the_catalogue_s_sign() {
        let german = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let said = stamp(1_760_252_400_123, &*german);
        assert!(said.ends_with(",123"), "{said}");
        assert!(said.starts_with("12.10., "), "{said}");
        let english = Speech::new(Locale::restore(Some("en"), None, "en-GB"));
        assert!(stamp(1_760_252_400_123, &*english).ends_with(".123"));
    }
}
