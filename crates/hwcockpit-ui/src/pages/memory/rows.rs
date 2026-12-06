// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the blocks of the memory page's left column share: the label in
//! the capitals this window heads things in, the head of a block with its
//! source at the far end, a note, and the rows of a name and a reading over
//! a hairline.
//!
//! A row's name breaks onto further lines where its column is too narrow
//! for it beside the reading, the reading on the
//! first line's baseline ([`name_lines`]).
//!
//! **Not built yet:** the same for a name with a sentence or a mark behind
//! it, which keeps one line - no such name of the page's rows is that long
//! at the widths the window opens in.

use egui::{Id, Painter, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::ValueQuality;

use crate::components::hint;
use crate::components::trust_tag::TrustTag;
use crate::components::value_mark::ValueMark;
use crate::look::{Palette, SPACE, size};
use crate::quality::figure_why;
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// A label's letters 0.08 em apart, at `size::CAPS`.
const CAPS_SPACING: f32 = 0.08 * size::CAPS;

/// A label in the capitals: `size::CAPS`, semibold, faint.
pub(super) fn caps(painter: &Painter, text: &str, palette: &Palette) -> Text {
    Text::new(
        painter,
        &text.to_uppercase(),
        Face::Semibold,
        size::CAPS,
        CAPS_SPACING,
        palette.ink_faint,
    )
}

/// A note, broken into the lines of its column:
/// `size::NOTE` in the faint ink.
pub(super) fn notes(painter: &Painter, text: &str, width: f32, palette: &Palette) -> Vec<Text> {
    wrapped(
        painter,
        text,
        Face::Body,
        size::NOTE,
        palette.ink_faint,
        width,
        0.0,
    )
}

/// Paints the lines of a note from `top`; says how tall they came out.
pub(super) fn paint_notes(painter: &Painter, lines: &[Text], left: f32, top: f32) -> f32 {
    let line = line_height(size::NOTE);
    let mut y = top;
    for text in lines {
        text.paint_in_line(painter, pos2(left, y), line);
        y += line;
    }
    y - top
}

/// The head of a block: its label, and where its readings come
/// from at the far end with the sentence behind it - on the label's row
/// where both fit with 8 px between them, under it otherwise, rows
/// 2 px apart, each aligned on its baselines. Says how tall it came
/// out.
#[expect(
    clippy::too_many_arguments,
    reason = "the head's place, its words and the frame's state"
)]
pub(super) fn head(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    label: &str,
    when: (&str, &str),
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let caps_line = line_height(size::CAPS);
    let small = line_height(size::SMALL);
    let label = caps(painter, label, palette);
    let source = Text::new(
        painter,
        when.0,
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    // The label has no sentence; the source's dotted line is a pixel under
    // its line.
    let label_above = label.baseline_in(caps_line);
    let label_below = caps_line - label_above;
    let source_above = source.baseline_in(small);
    let source_below = small + 1.0 - source_above;
    let together = label.width() + SPACE[3] + source.width() <= width + 0.01;
    let (label_baseline, source_baseline, tall) = if together {
        let above = label_above.max(source_above);
        (
            top + above,
            top + above,
            above + label_below.max(source_below),
        )
    } else {
        let second = top + caps_line + SPACE[0];
        (
            top + label_above,
            second + source_above,
            caps_line + SPACE[0] + small + 1.0,
        )
    };
    label.paint_on_baseline(painter, left, label_baseline);
    hint::show(
        ui,
        id.with("source"),
        &source,
        left + width - source.width(),
        source_baseline,
        small,
        Some(when.1),
        palette,
        state,
    );
    tall
}

/// The reading of a row as it is drawn (`Shown` in the blocks): the figure
/// in the mono face, or the dash with its sentence on it, and the mark of a
/// stale value after it.
pub(super) struct Figure {
    text: Text,
    why: Option<String>,
    mark: Option<ValueMark>,
}

impl Figure {
    /// The figure `said` of a reading `value` (valid this frame, or none)
    /// with this quality; `drawn` is whether it is a figure and not a dash.
    #[expect(
        clippy::too_many_arguments,
        reason = "the reading, how it is said, the moment and the palette"
    )]
    pub(super) fn new(
        painter: &Painter,
        said: &str,
        value: Option<f64>,
        quality: Option<&ValueQuality>,
        drawn: bool,
        now: u64,
        palette: &Palette,
        words: &dyn Words,
    ) -> Self {
        Self {
            text: Text::new(painter, said, Face::Mono, size::TEXT, 0.0, palette.ink),
            why: (!drawn)
                .then(|| figure_why(None, quality, now, words))
                .flatten(),
            mark: ValueMark::new(painter, value, quality, false, now, true, palette, words),
        }
    }

    fn width(&self) -> f32 {
        self.text.width()
            + self
                .mark
                .as_ref()
                .map_or(0.0, |mark| SPACE_AFTER + mark.width())
    }
}

/// The blank between a figure and its mark: one of the mono face's
/// letters, which are all as wide as one another - Cascadia Mono's advance
/// of 1200 of 2048 units.
const SPACE_AFTER: f32 = size::TEXT * 1200.0 / 2048.0;

/// One row of a block, an item of its list: a name - with its sentence
/// where it has one, and a mark after it where its reading rests on tables
/// alone -, and on the right the reading or the words that stand for it,
/// and under both the sentence that says why there is no figure.
pub(super) struct Row<'a> {
    pub(super) name: Text,
    pub(super) why: Option<&'a str>,
    pub(super) trust: Option<TrustTag>,
    pub(super) figure: Option<Figure>,
    /// Words in place of a reading, quieter.
    pub(super) unread: Option<Text>,
    /// Why there is no figure, across the whole row.
    pub(super) gap: Option<String>,
}

/// A row: padded 3 px above and below, a hairline under every row but the
/// last, 2 px between lines and 10 px between its parts.
const ROW_PAD: f32 = 3.0;
const ROW_GAP: f32 = SPACE[0];

/// How a row's first line reaches over and under its baseline.
fn reach(row: &Row<'_>) -> (f32, f32) {
    let line = line_height(size::TEXT);
    let above_name = row.name.baseline_in(line);
    let mut above = above_name;
    let mut below = line - above_name + if row.why.is_some() { 1.0 } else { 0.0 };
    if let Some(trust) = &row.trust {
        above = above.max(trust.baseline());
        // The mark's dotted line reaches a pixel under its frame.
        below = below.max(trust.height() - trust.baseline() + 1.0);
    }
    if let Some(figure) = &row.figure {
        let mono = figure.text.baseline_in(line);
        above = above.max(mono);
        below = below.max(line - mono + if figure.why.is_some() { 1.0 } else { 0.0 });
        if let Some(mark) = &figure.mark {
            above = above.max(mark.baseline());
            below = below.max(mark.height() - mark.baseline());
        }
    }
    if let Some(unread) = &row.unread {
        let at = unread.baseline_in(line);
        above = above.max(at);
        below = below.max(line - at);
    }
    (above, below)
}

/// The lines a row's name stands in: one where it fits beside what stands
/// at the row's right end, 10 px apart, else broken as running text
/// is - where neither a sentence nor a mark hangs on it, which are drawn on
/// one line.
fn name_lines(painter: &Painter, row: &Row<'_>, width: f32, palette: &Palette) -> Vec<Text> {
    let right = row
        .figure
        .as_ref()
        .map(Figure::width)
        .or_else(|| row.unread.as_ref().map(Text::width))
        .unwrap_or(0.0);
    let room = width - right - SPACE[4];
    if row.why.is_some() || row.trust.is_some() || row.name.width() <= room + 0.01 {
        return Vec::new();
    }
    wrapped(
        painter,
        row.name.text(),
        Face::Body,
        size::TEXT,
        palette.ink_dim,
        room.max(0.0),
        0.0,
    )
}

/// Draws the rows from `top` across `width`; says how tall they came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the rows' place, what they say and the frame's state"
)]
pub(super) fn show_rows(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    rows: &[Row<'_>],
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let line = line_height(size::TEXT);
    let mut y = top;
    for (index, row) in rows.iter().enumerate() {
        let (above, below) = reach(row);
        let baseline = y + ROW_PAD + above;
        let broken = name_lines(painter, row, width, palette);
        if broken.is_empty() {
            hint::show(
                ui,
                id.with(("name", index)),
                &row.name,
                left,
                baseline,
                line,
                row.why,
                palette,
                state,
            );
        } else {
            for (at, text) in broken.iter().enumerate() {
                #[expect(clippy::cast_precision_loss, reason = "a line or two")]
                text.paint_on_baseline(painter, left, baseline + at as f32 * line);
            }
        }
        if let Some(trust) = &row.trust {
            let x = left + row.name.width() + SPACE[2];
            trust.show(
                ui,
                id.with(("trust", index)),
                pos2(x, baseline - trust.baseline()),
                palette,
                state,
            );
        }
        let right = left + width;
        if let Some(figure) = &row.figure {
            let x = right - figure.width();
            hint::show(
                ui,
                id.with(("figure", index)),
                &figure.text,
                x,
                baseline,
                line,
                figure.why.as_deref(),
                palette,
                state,
            );
            if let Some(mark) = &figure.mark {
                mark.show(
                    ui,
                    id.with(("mark", index)),
                    pos2(
                        x + figure.text.width() + SPACE_AFTER,
                        baseline - mark.baseline(),
                    ),
                    palette,
                    state,
                );
            }
        }
        if let Some(unread) = &row.unread {
            unread.paint_on_baseline(painter, right - unread.width(), baseline);
        }
        #[expect(clippy::cast_precision_loss, reason = "a line or two")]
        let more = broken.len().saturating_sub(1) as f32 * line;
        let mut bottom = y + ROW_PAD + above + below + more;
        if let Some(gap) = &row.gap {
            let lines = notes(painter, gap, width, palette);
            bottom += ROW_GAP + paint_notes(painter, &lines, left, bottom + ROW_GAP);
        }
        bottom += ROW_PAD;
        if index + 1 < rows.len() {
            painter.rect_filled(
                crate::shell::snapped(
                    ui,
                    Rect::from_min_size(pos2(left, bottom), vec2(width, 1.0)),
                ),
                0.0,
                palette.line_soft,
            );
            bottom += 1.0;
        }
        y = bottom;
    }
    y - top
}
