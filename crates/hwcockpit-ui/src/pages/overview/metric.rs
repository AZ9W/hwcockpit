// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A small reading.
//!
//! Its name in the small capitals of the labels over the reading in the
//! mono face at `size::HEAD`, both cut short to the column with their whole
//! behind them (`Tips::show_full`); a missing reading's dash carries the
//! sentence that says why; a stale one's mark under it; and a
//! small note under all of it: a column with 1 px between its lines.

use egui::{Id, Painter, Rect, Ui, pos2};
use hwcockpit_ipc::ValueQuality;

use crate::components::clipped::Clipped;
use crate::components::hint;
use crate::components::value_mark::ValueMark;
use crate::look::{Palette, size};
use crate::quality::figure_why;
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;

use super::hero::CAPS_SPACING;

/// A small reading.
#[derive(Debug, Clone, Default)]
pub(crate) struct Metric<'a> {
    /// The name of the reading.
    pub(crate) name: &'a str,
    /// The reading in words, with its unit already on it.
    pub(crate) value: &'a str,
    /// The small note under it, where there is one.
    pub(crate) note: Option<&'a str>,
    /// What the frame says of a reading that is not valid.
    pub(crate) quality: Option<&'a ValueQuality>,
}

/// The line of the stale value's mark, where there is one: the body's line
/// round the mark's own box.
fn mark_line(mark: &ValueMark) -> f32 {
    line_height(size::BODY).max(mark.height())
}

/// How wide the reading is at the most - its name or its value, whichever
/// is wider - for a row that sets its readings each as wide as it says
/// (the system state's).
pub(crate) fn width(painter: &Painter, metric: &Metric<'_>, palette: &Palette) -> f32 {
    let name = Text::new(
        painter,
        &metric.name.to_uppercase(),
        Face::Semibold,
        size::SMALL,
        CAPS_SPACING,
        palette.ink_faint,
    );
    let value = Text::new(
        painter,
        metric.value,
        Face::Mono,
        size::HEAD,
        0.0,
        palette.ink,
    );
    let note = metric.note.map_or(0.0, |note| {
        Text::new(
            painter,
            note,
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        )
        .width()
    });
    name.width().max(value.width()).max(note)
}

/// How tall it comes out.
pub(crate) fn height(
    painter: &Painter,
    metric: &Metric<'_>,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let small = line_height(size::SMALL);
    let mut height = small + 1.0 + line_height(size::HEAD);
    if let Some(mark) = ValueMark::new(
        painter,
        None,
        metric.quality,
        false,
        now,
        true,
        palette,
        words,
    ) {
        height += 1.0 + mark_line(&mark);
    }
    if metric.note.is_some() {
        height += 1.0 + small;
    }
    height
}

/// Draws it from the top left of `rect`, no wider than `rect`; says how
/// tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the reading, its place, the moment and the frame's state"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    metric: &Metric<'_>,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let small = line_height(size::SMALL);
    let head = line_height(size::HEAD);
    let left = rect.min.x;
    let mut y = rect.min.y;
    let name = Clipped::new(
        painter,
        &metric.name.to_uppercase(),
        Face::Semibold,
        size::SMALL,
        CAPS_SPACING,
        palette.ink_faint,
        rect.width(),
    );
    name.show(
        ui,
        id.with("name"),
        left,
        y + name.text.baseline_in(small),
        small,
        palette,
        state,
    );
    y += small + 1.0;
    let value = Clipped::new(
        painter,
        metric.value,
        Face::Mono,
        size::HEAD,
        0.0,
        palette.ink,
        rect.width(),
    );
    let baseline = y + value.text.baseline_in(head);
    let why = figure_why(None, metric.quality, now, words);
    if why.is_some() && !value.cut {
        hint::show(
            ui,
            id.with("value"),
            &value.text,
            left,
            baseline,
            head,
            why.as_deref(),
            palette,
            state,
        );
    } else {
        value.show(ui, id.with("value"), left, baseline, head, palette, state);
    }
    // The word of a missing value beside its dash, for a screen reader.
    crate::components::value_mark::said_alone(
        ui,
        id.with("said"),
        Rect::from_min_size(pos2(left, y), egui::vec2(value.text.width(), head)),
        None,
        metric.quality,
        false,
        now,
        words,
    );
    y += head;
    if let Some(mark) = ValueMark::new(
        painter,
        None,
        metric.quality,
        false,
        now,
        true,
        palette,
        words,
    ) {
        y += 1.0;
        let line = mark_line(&mark);
        let body_baseline =
            Text::new(painter, " ", Face::Body, size::BODY, 0.0, palette.ink).baseline_in(line);
        mark.show(
            ui,
            id.with("mark"),
            pos2(left, y + body_baseline - mark.baseline()),
            palette,
            state,
        );
        y += line;
    }
    if let Some(note) = metric.note {
        y += 1.0;
        Text::new(
            painter,
            note,
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        )
        .paint_in_line(painter, pos2(left, y), small);
        y += small;
    }
    y - rect.min.y
}
