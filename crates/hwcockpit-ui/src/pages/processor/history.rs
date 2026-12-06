// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The hour of the processor's temperature across the whole card.
//!
//! Under a hairline, a heading in the small capitals, the chart - the
//! processor's slot, or the ink of no group where each core's power has the
//! first step (`temperature_tone_of`) - with the rule's entry and exit and
//! the throttling point as lines where the hour reaches them
//! (`hour_marks_of`; the axis is left to the readings) and Windows' power
//! mode's switches across its time axis (ADR-0210), and the sentence that
//! the emergency rule watches the same temperature. At the far end of the
//! heading's line the label that chooses how far back the chart reaches
//! (ADR-0293), kept under `processor/history`; the hour where nobody chose.

use egui::{Id, Ui, pos2};

use super::Seen;
use crate::charts::chart::Chart;
use crate::charts::history::{Line, min_span};
use crate::charts::slots::PROCESSOR_SLOT;
use crate::charts::spans::{cut, kept_of, key};
use crate::components::span_label;
use crate::look::{Palette, SPACE, size};
use crate::model::Model;
use crate::processor::{Ink, hour_marks_of, temperature_tone_of};
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// The heading's letters 0.06 em apart, at `size::SMALL`.
const SUB_SPACING: f32 = 0.06 * size::SMALL;

/// The hour: 10 px above and 12 px below, 8 px between its
/// parts; the heading and the sentences padded 14 px at the sides.
const TOP: f32 = SPACE[4];
const BOTTOM: f32 = SPACE[5];
const GAP: f32 = SPACE[3];
const SIDE: f32 = SPACE[6];

/// A sentence's line, 1.5 times its size.
fn note_line() -> f32 {
    (size::SMALL * 1.5 * 64.0).floor() / 64.0
}

/// Draws the hour from `top` across `width`; says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the hour's place, what it draws and the frame's state; the heading with its label, the chart and the sentence in their order"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    model: &Model,
    left: f32,
    width: f32,
    top: f32,
    seen: &Seen,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let cpu = &seen.cpu;
    painter.rect_filled(
        crate::shell::snapped(
            ui,
            egui::Rect::from_min_size(pos2(left, top), egui::vec2(width, 1.0)),
        ),
        0.0,
        palette.line_soft,
    );
    let mut y = top + 1.0 + TOP;
    let small = line_height(size::SMALL);
    // The heading's line as high as the span's label at its far end.
    let over = span_label::height().max(small);
    let heading_top = y + (over - small) / 2.0;
    // The heading says the span drawn: "Letzte Stunde" where nobody chose.
    let kept = kept_of(model);
    let shown = state.spans.shown(key::PROCESSOR, kept);
    let heading = words.span_entry(shown);
    let sub = Text::new(
        painter,
        &heading.to_uppercase(),
        Face::Semibold,
        size::SMALL,
        SUB_SPACING,
        palette.ink_faint,
    );
    sub.paint_in_line(painter, pos2(left + SIDE, heading_top), small);
    // A heading of the third level: the hour headed under the processor's,
    // in the catalogue's words.
    crate::shell::access::Told::heading(&heading, 3).at(
        ui,
        id.with("heading"),
        egui::Rect::from_min_size(
            pos2(left + SIDE, heading_top),
            egui::vec2(sub.width(), small),
        ),
    );
    span_label::show_for(
        ui,
        id.with("span"),
        key::PROCESSOR,
        words.processor(),
        left + width - SIDE,
        y + over / 2.0,
        kept,
        palette,
        state,
        words,
    );
    y += over + GAP;

    let note = |y: &mut f32, said: &str| {
        for text in wrapped(
            painter,
            said,
            Face::Body,
            size::SMALL,
            palette.ink_faint,
            width - 2.0 * SIDE,
            0.0,
        ) {
            text.paint_in_line(painter, pos2(left + SIDE, *y), note_line());
            *y += note_line();
        }
    };
    if model.record.recorded() == 0 {
        note(&mut y, words.no_history());
    } else {
        let lines = [Line {
            id: cpu.sensor.clone(),
            name: words.reading_name(&cpu.reading).to_owned(),
            slot: PROCESSOR_SLOT,
            uncoloured: temperature_tone_of(cpu) == Ink::Uncoloured,
        }];
        let (samples, coarse) = cut(&model.record, &[&cpu.sensor], shown);
        let marks = hour_marks_of(cpu, seen.emergency.as_ref(), words);
        let chart = Chart {
            id: id.with("chart"),
            lines: &lines,
            span: min_span("temperature"),
            samples: &samples,
            coarse: Some(&coarse),
            kind: "temperature",
            marks: &marks,
            moments: Some(&seen.moments),
            axis_reaches_marks: false,
            range: None,
            base: None,
            unit_size: 1.0,
            foot: (SPACE[5], GAP, GAP),
        };
        let shown = chart.show(
            ui,
            pos2(left, y),
            width,
            ui.clip_rect(),
            palette,
            &mut state.focus,
            words,
        );
        y += shown.height;
    }
    y += GAP;
    note(&mut y, words.same_source());
    y + BOTTOM - top
}
