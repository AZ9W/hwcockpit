// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The emergency over every page.
//!
//! Drawn exactly while the emergency rule holds at least one output at 100 %
//! (`status.emergency`, ADR-0139) - and through a gap in a graphics card's
//! or a drive's reading in which its rule stands after it did, which the
//! status says as the emergency all the same while the frame's outputs
//! follow their curves (decided on 2026-11-21) -, at the top of the page's
//! column: the word
//! in capitals beside its glyph, the sentence that says what is happening,
//! the recommended action (ADR-0105) and the way to the processor's page,
//! where the temperature the rule watches and its thresholds stand.
//!
//! **A graphics card's or a drive's own rule** (ADR-0253) draws the same
//! band; while it holds alone, the action names no processor
//! (`emergency_device_action`), and what tripped it is the device
//! (`devices_alone`, `tripping` in `emergency.rs`). Its button leads to the
//! page of the first device holding in place of the processor's - a card's
//! own page, "Zur Grafik", or the drives', "Zu den Datenträgern" (decided on
//! 2026-11-21; `band_page` in `emergency.rs`). While the processor's rule
//! holds, the band is the processor's.
//!
//! **What tripped it** stands under them, in a row of its own: the source
//! the rule's taking hold is put down to with its reading, the rule's entry
//! threshold and since when the emergency holds - "CPU-Paket 107 °C ≥
//! 105 °C · seit 09:05:12" -, each part only where the model has it, and the
//! row left out where it has none (`tripped` in `emergency.rs`). The
//! emergency's notification names the same source (`notify.rs`).
//!
//! **Filled, not outlined**: an edge of `bad` round `bad` mixed 22 % into
//! `bg_panel`; the word in `ink` and only the glyph and the edge in `bad`.
//! A row that wraps, 10 px between its parts and its rows, aligned
//! on their baselines, padded 10 px by 12 px; measured in the mock under
//! `--mock-scenario=emergency` on 2026-10-30 at 977 by 76.30, its
//! second row the action and the button - before the row of what tripped it
//! was put under them on 2026-11-14, a gap and a line lower.
//!
//! The band is an alert: said as it appears, by its words
//! (`access::live`). The row of what tripped it is not part of the alert,
//! and read where it stands: its reading changes as the temperature does,
//! and an alert said again at every degree would drown everything else a
//! screen reader has to say.

use egui::{Id, Rect, Stroke, StrokeKind, Ui, pos2, vec2};

use super::State;
use super::focus::Landing;
use super::icons::{self, Icon};
use super::route::Page;
use super::snapped;
use super::text::{Face, Text, line_height, wrapped};
use crate::components::minor::Minor;
use crate::look::{self, Palette, mix_srgb, size};
use crate::model::Model;
use crate::words::Words;

/// The padding: 10 px above and below, 12 px beside.
const PAD_Y: f32 = look::SPACE[4];
const PAD_X: f32 = look::SPACE[5];

/// The gap between the parts and between the rows (10 px).
const GAP: f32 = look::SPACE[4];

/// The glyph, 1em of the body's 14 px, and how far its foot stands under
/// the baseline: measured 1.95 px.
const GLYPH: f32 = size::BODY;
const GLYPH_BELOW: f32 = 1.95;

/// The space between the word's letters, 0.1 em at 14 px.
const SPACING: f32 = 0.1 * size::BODY;

/// One part of the row, laid out.
enum Piece {
    /// The glyph and the word.
    Word(Text),
    /// A sentence.
    Said(Text),
    /// The button.
    Button(Minor),
}

impl Piece {
    fn width(&self) -> f32 {
        match self {
            Self::Word(text) => GLYPH + text.width(),
            Self::Said(text) => text.width(),
            Self::Button(button) => button.width(),
        }
    }
}

/// Draws the emergency from the top of `column` where the rule holds
/// outputs; says where what follows begins.
#[expect(
    clippy::too_many_lines,
    reason = "the banner's lines and its button, in the document's order"
)]
pub(crate) fn show(
    ui: &Ui,
    column: Rect,
    model: &Model,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    if !model.status.as_ref().is_some_and(|status| status.emergency) {
        return column.min.y;
    }
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter();
    // A graphics card's or a drive's own rule alone (ADR-0253): what to look
    // at without the processor, and the way to the device's page in place of
    // the processor's (decided on 2026-11-21).
    let alone = crate::emergency::devices_alone(model.status.as_ref());
    let action = if alone {
        words.emergency_device_action()
    } else {
        words.emergency_action()
    };
    let to = if alone {
        crate::emergency::band_page(model.info.as_ref(), model.status.as_ref())
    } else {
        Some(Page::Processor)
    };
    let graphics = model.info.as_ref().map_or(0, |info| info.graphics.len());
    let to_word = to.and_then(|page| match page {
        Page::Processor => Some(words.alarm_to_processor().to_owned()),
        Page::Graphics(index) => Some(words.alarm_to_graphics(index, graphics)),
        Page::Drives => Some(words.alarm_to_drives().to_owned()),
        _ => None,
    });
    let mut pieces = vec![
        Piece::Word(Text::new(
            painter,
            &format!(" {}", words.emergency().to_uppercase()),
            Face::Bold,
            size::BODY,
            SPACING,
            palette.ink,
        )),
        Piece::Said(Text::new(
            painter,
            words.emergency_why(),
            Face::Body,
            size::BODY,
            0.0,
            palette.ink,
        )),
        Piece::Said(Text::new(
            painter,
            action,
            Face::Body,
            size::BODY,
            0.0,
            palette.ink,
        )),
    ];
    if let Some(word) = &to_word {
        pieces.push(Piece::Button(Minor::new(painter, word, palette)));
    }
    // Into rows as wide as the band leaves.
    let inner = column.width() - 2.0 * (PAD_X + 1.0);
    let mut rows: Vec<Vec<&Piece>> = vec![Vec::new()];
    let mut used = 0.0;
    for piece in &pieces {
        let wanted = if used > 0.0 {
            GAP + piece.width()
        } else {
            piece.width()
        };
        if used > 0.0 && used + wanted > inner + 0.01 {
            rows.push(Vec::new());
            used = 0.0;
        }
        used += if used > 0.0 {
            GAP + piece.width()
        } else {
            piece.width()
        };
        if let Some(row) = rows.last_mut() {
            row.push(piece);
        }
    }
    let line = line_height(size::BODY);
    let text_baseline = crate::shell::text::baseline_in(Face::Body, size::BODY, line);
    // Each row as high as its tallest, aligned on the baseline.
    let measure = |row: &[&Piece]| -> (f32, f32) {
        let mut above: f32 = 0.0;
        let mut below: f32 = 0.0;
        for piece in row {
            let (up, down) = match piece {
                Piece::Button(_) => (Minor::baseline(), Minor::height() - Minor::baseline()),
                _ => (text_baseline, line - text_baseline),
            };
            above = above.max(up);
            below = below.max(down);
        }
        (above, below)
    };
    let heights: Vec<(f32, f32)> = rows.iter().map(|row| measure(row)).collect();
    #[expect(clippy::cast_precision_loss, reason = "two or three rows")]
    let gaps = GAP * (rows.len() - 1) as f32;
    let alerted = heights.iter().map(|(up, down)| up + down).sum::<f32>() + gaps;
    // What tripped it, under the rest and as wide as the band leaves.
    let tripped = crate::emergency::tripped(model, words).map_or_else(Vec::new, |said| {
        wrapped(
            painter,
            &said,
            Face::Body,
            size::BODY,
            palette.ink,
            inner,
            0.0,
        )
    });
    #[expect(clippy::cast_precision_loss, reason = "a line or two")]
    let tripped_height = if tripped.is_empty() {
        0.0
    } else {
        GAP + line * tripped.len() as f32
    };
    let height = 2.0 * (PAD_Y + 1.0) + alerted + tripped_height;
    let rect = Rect::from_min_size(column.min, vec2(column.width(), height));
    // The band is an alert: said as it appears, its words those drawn
    // in it down to the row of what tripped it, which changes with the
    // temperature and is read where it stands; its button read inside the
    // page.
    let alert = if tripped.is_empty() {
        rect
    } else {
        Rect::from_min_max(
            rect.min,
            pos2(rect.max.x, rect.min.y + 1.0 + PAD_Y + alerted + GAP / 2.0),
        )
    };
    super::access::live(ui, alert, super::access::Tone::Alert);
    let boxed = snapped(ui, rect);
    painter.rect_filled(
        boxed,
        crate::shell::radius(look::RADIUS),
        // A background, `Canvas` in a contrast theme (`Palette::tint`).
        palette.tint(
            mix_srgb(palette.bad, 0.22, palette.bg_panel),
            palette.bg_panel,
        ),
    );
    painter.rect_stroke(
        boxed,
        crate::shell::radius(look::RADIUS),
        Stroke::new(1.0, palette.bad),
        StrokeKind::Inside,
    );
    let mut top = rect.min.y + 1.0 + PAD_Y;
    for (row, (above, below)) in rows.iter().zip(&heights) {
        let baseline = top + above;
        let mut x = rect.min.x + 1.0 + PAD_X;
        for piece in row {
            match piece {
                Piece::Word(text) => {
                    icons::paint(
                        ui,
                        Icon::Emergency,
                        Rect::from_min_size(
                            pos2(x, baseline + GLYPH_BELOW - GLYPH),
                            vec2(GLYPH, GLYPH),
                        ),
                        palette.bad,
                    );
                    text.paint_on_baseline(painter, x + GLYPH, baseline);
                }
                Piece::Said(text) => text.paint_on_baseline(painter, x, baseline),
                Piece::Button(button) => {
                    let at = pos2(x, baseline - Minor::baseline());
                    // The processor's button keeps its key; a device's has
                    // one of its own.
                    let key = if alone {
                        "emergency-to-device"
                    } else {
                        "emergency-to-processor"
                    };
                    if button.show(ui, Id::NULL.with(key), at, true, palette, state)
                        && let Some(page) = to
                        && state.go(page)
                    {
                        state.focus.land(ui, Landing::Title);
                    }
                }
            }
            x += piece.width() + GAP;
        }
        top += above + below + GAP;
    }
    for text in &tripped {
        text.paint_in_line(painter, pos2(rect.min.x + 1.0 + PAD_X, top), line);
        top += line;
    }
    rect.max.y + look::GAP
}
