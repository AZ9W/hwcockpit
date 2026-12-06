// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One reading: what it is called, what it reads, and a line underneath -
//! the block of the "Leitstand"
//! form (`docs/04-design/page-layout.md`, section 2) that the memory's page
//! and the drives' page set in their row under a card's head.
//!
//! The name small and in capitals with its sentence behind it, the figure
//! large in the mono face with its unit small beside it and the mark of a
//! stale value after them, and under it one faint line saying what the
//! figure is worth. It formats nothing: the figure and its unit come as
//! words, as the component is handed them.
//!
//! Padded 11 above, 14 beside, 12 below, its three lines 1 px apart, the
//! figure 2 px further down, on the panel's ground. Where it stands - the
//! row of readings - is the caller's.

use egui::{Color32, Id, Painter, Rect, Ui, pos2};
use hwcockpit_ipc::ValueQuality;

use crate::components::hint;
use crate::components::value_mark::ValueMark;
use crate::look::{self, Palette, size};
use crate::quality::figure_why;
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// The padding above (11 px), beside (14 px) and below (12 px).
const PAD_TOP: f32 = 11.0;
const PAD_X: f32 = look::SPACE[6];
const PAD_BOTTOM: f32 = look::SPACE[5];

/// The gap between the figure and its unit (6 px).
const BIG_GAP: f32 = look::SPACE[2];

/// The figure's size where it runs long (23 px), and otherwise
/// (`size::BIG`).
const LONG: f32 = 23.0;

/// One reading as the component is handed it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Reading<'a> {
    /// What it is called; set in capitals.
    pub(crate) label: &'a str,
    /// One sentence at the label, where the label is not the whole story.
    pub(crate) says: Option<&'a str>,
    /// The figure, in words; nothing where the block has none.
    pub(crate) value: Option<String>,
    /// Its unit, in words.
    pub(crate) unit: Option<String>,
    /// One line under the figure.
    pub(crate) note: Option<String>,
    /// What stands in place of the figure where there is none.
    pub(crate) missing: Option<&'a str>,
    /// A status the figure carries, in its colour (`tone`).
    pub(crate) tone: Option<Color32>,
    /// What the frame says of a reading that is not valid.
    pub(crate) quality: Option<&'a ValueQuality>,
    /// Whether the figures are long enough to be set a little smaller.
    pub(crate) long: bool,
}

impl Reading<'_> {
    fn big(&self) -> f32 {
        if self.long { LONG } else { size::BIG }
    }

    /// The figure's line box, 1.1 times its size.
    fn big_line(&self) -> f32 {
        (self.big() * 1.1 * 64.0).floor() / 64.0
    }
}

/// The label's line, and one pixel more for the dotted line of a label with
/// a sentence behind it.
fn label_height(reading: &Reading<'_>) -> f32 {
    line_height(size::CAPS) + if reading.says.is_some() { 1.0 } else { 0.0 }
}

/// The label in the small capitals of a reading.
fn label_text(painter: &Painter, label: &str, palette: &Palette) -> Text {
    Text::new(
        painter,
        &label.to_uppercase(),
        Face::Semibold,
        size::CAPS,
        0.08 * size::CAPS,
        palette.ink_faint,
    )
}

/// The figure's row laid out: the figure, its unit, the mark, and how far
/// the row reaches over and under its baseline, which they share.
struct Big {
    figure: Text,
    unit: Option<Text>,
    mark: Option<ValueMark>,
    above: f32,
    below: f32,
}

fn big(
    painter: &Painter,
    reading: &Reading<'_>,
    value: &str,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
) -> Big {
    let line = reading.big_line();
    let figure = Text::new(
        painter,
        value,
        Face::Mono,
        reading.big(),
        0.0,
        reading.tone.unwrap_or(palette.ink),
    );
    let mut above = figure.baseline_in(line);
    let mut below = line - above;
    let unit = reading.unit.as_deref().map(|unit| {
        // A line 1.1 times the unit's own size.
        let small = (size::TEXT * 1.1 * 64.0).floor() / 64.0;
        let text = Text::new(
            painter,
            unit,
            Face::Body,
            size::TEXT,
            0.0,
            palette.ink_faint,
        );
        above = above.max(text.baseline_in(small));
        below = below.max(small - text.baseline_in(small));
        text
    });
    let mark = ValueMark::new(
        painter,
        None,
        reading.quality,
        false,
        now,
        true,
        palette,
        words,
    );
    if let Some(mark) = &mark {
        above = above.max(mark.baseline());
        below = below.max(mark.height() - mark.baseline());
    }
    Big {
        figure,
        unit,
        mark,
        above,
        below,
    }
}

/// The note under the figure, broken into the lines of its column.
fn note_lines(painter: &Painter, note: &str, width: f32, palette: &Palette) -> Vec<Text> {
    wrapped(
        painter,
        note,
        Face::Body,
        size::NOTE,
        palette.ink_faint,
        width,
        0.0,
    )
}

/// How tall the block comes out at `width`, its padding included.
pub(crate) fn height(
    painter: &Painter,
    width: f32,
    reading: &Reading<'_>,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let inner = (width - 2.0 * PAD_X).max(0.0);
    let mut tall = PAD_TOP + label_height(reading);
    if let Some(value) = &reading.value {
        let laid = big(painter, reading, value, now, palette, words);
        tall += 1.0 + look::SPACE[0] + laid.above + laid.below;
    } else if reading.missing.is_some() {
        tall += 1.0 + line_height(size::TEXT);
    }
    if let Some(note) = &reading.note {
        #[expect(clippy::cast_precision_loss, reason = "a line or two")]
        let lines = note_lines(painter, note, inner, palette).len() as f32;
        tall += 1.0 + lines * line_height(size::NOTE);
    }
    tall + PAD_BOTTOM
}

/// Draws the block in `rect`, its ground included, from its top; says how
/// tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the reading, its place, the moment and the frame's state"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    reading: &Reading<'_>,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    painter.rect_filled(crate::shell::snapped(ui, rect), 0.0, palette.bg_panel);
    let left = rect.min.x + PAD_X;
    let inner = (rect.width() - 2.0 * PAD_X).max(0.0);
    let mut y = rect.min.y + PAD_TOP;
    let caps = line_height(size::CAPS);
    let label = label_text(painter, reading.label, palette);
    hint::show(
        ui,
        id.with("label"),
        &label,
        left,
        y + label.baseline_in(caps),
        caps,
        reading.says,
        palette,
        state,
    );
    y += label_height(reading);
    if let Some(value) = &reading.value {
        y += 1.0 + look::SPACE[0];
        let laid = big(painter, reading, value, now, palette, words);
        let baseline = y + laid.above;
        let why = figure_why(None, reading.quality, now, words);
        hint::show(
            ui,
            id.with("figure"),
            &laid.figure,
            left,
            baseline,
            reading.big_line(),
            why.as_deref(),
            palette,
            state,
        );
        let mut x = left + laid.figure.width() + BIG_GAP;
        if let Some(unit) = &laid.unit {
            unit.paint_on_baseline(painter, x, baseline);
            x += unit.width() + BIG_GAP;
        }
        if let Some(mark) = &laid.mark {
            mark.show(
                ui,
                id.with("mark"),
                pos2(x, baseline - mark.baseline()),
                palette,
                state,
            );
        }
        y += laid.above + laid.below;
    } else if let Some(missing) = reading.missing {
        y += 1.0;
        let line = line_height(size::TEXT);
        let text = Text::new(
            painter,
            missing,
            Face::Body,
            size::TEXT,
            0.0,
            palette.ink_faint,
        );
        let why = figure_why(None, reading.quality, now, words);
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
    if let Some(note) = &reading.note {
        y += 1.0;
        let line = line_height(size::NOTE);
        for text in note_lines(painter, note, inner, palette) {
            text.paint_in_line(painter, pos2(left, y), line);
            y += line;
        }
    }
    y + PAD_BOTTOM - rect.min.y
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Measured on 2026-10-31: a block with a
    /// label that has its sentence, a long figure and a note is 85.19 px
    /// high - 11, the label's 16.22, 1, 2, the figure's 25.30, 1, the note's
    /// 16.67 and 12.
    #[test]
    fn a_block_is_as_tall_as_measured() {
        let ctx = crate::charts::testing::context();
        let mut tall = 0.0;
        crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
            let speech = crate::words::Speech::default();
            let reading = Reading {
                label: "Belegung",
                says: Some("Was nicht verfügbar ist."),
                value: Some("54,4".to_owned()),
                unit: Some("%".to_owned()),
                note: Some("8,7 von 15,9 GiB".to_owned()),
                long: true,
                ..Reading::default()
            };
            tall = height(ui.painter(), 975.0, &reading, 0, &look::DARK, &*speech);
        });
        assert!((tall - 85.19).abs() < 0.02, "{tall}");
    }
}
