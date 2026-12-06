// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Before the setup's first step: what HardwareCockpit can do to the hardware
//! (ADR-0286).
//!
//! The setup's second step drives every output down to a standstill, so
//! this stands before the first: a heading, four paragraphs - that HardwareCockpit
//! can drive fans and pumps and drives none until a curve is assigned, that
//! it is an early version, that handing the fans back is no guarantee, and
//! that it comes without warranty as far as the law allows - and the bar
//! with "Verstanden". The setup package's page says the same four
//! paragraphs (`windows/installer.nsi`, `NoticeShow`).
//!
//! Shown while this account has not read the text as it is now
//! (`State::notice_due`): once per Windows account, and once more when the
//! text's number is raised (`setup::NOTICE`). "Verstanden" stores the number
//! and goes on to the first step; "Einrichtung später fortsetzen" closes the
//! setup and stores nothing, so the notice stands there again next time.
//! No step indicator above it: it is no step.

use egui::Ui;

use super::{Did, Look, Part, STAGE_GAP, bar, bar_height, say, stage_head};
use crate::look::{self, Palette, size};
use crate::shell::State;
use crate::shell::text::Face;
use crate::words::Words;

/// How wide the paragraphs run at most, so that a line stays one a reader
/// finds the next of: about ninety characters of the body's face.
const MEASURE: f32 = 720.0;

/// Draws the notice from `top`; says how tall it came out and what was
/// pressed.
pub(super) fn show(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Vec<Did>) {
    let painter = ui.painter().clone();
    let measure = width.min(MEASURE);
    let mut y = top;
    y += stage_head(ui, left, y, measure, words.notice_title(), &[], palette);
    for paragraph in words.notice_paragraphs() {
        y += STAGE_GAP;
        y += say(
            &painter,
            paragraph,
            Face::Body,
            size::BODY,
            palette.ink,
            left,
            y,
            measure,
        );
    }

    let natural = y + look::GAP;
    let parts = [
        Part::Button {
            id: "later",
            word: words.setup_later(),
            look: Look::Ghost,
            enabled: true,
            did: Did::Later,
        },
        Part::Hint(String::new()),
        Part::Button {
            id: "understood",
            word: words.notice_understood(),
            look: Look::Primary,
            enabled: true,
            did: Did::Understood,
        },
    ];
    let did = bar(ui, left, natural, width, &parts, palette, state);
    (
        natural + bar_height(&painter, &parts, width, palette) - top,
        did,
    )
}
