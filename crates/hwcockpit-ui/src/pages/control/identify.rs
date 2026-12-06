// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! "Erkennen" on an output's opened row: which speed sensor follows when this
//! output is driven (F-003, ADR-0016).
//!
//! The window's one identification (`crate::identify`), fed by the
//! service's word, so a run started anywhere shows here. Nothing of the run
//! is worked out in this file: the button, the reason it cannot be pressed,
//! what the run says, and the sentence of what it does. The press goes back
//! to the view, which starts it or stops it through the store.

use egui::{Id, Pos2, Ui, pos2};
use hwcockpit_ipc::ControlInfo;

use super::calibrate::{Bench, GAP, mark};
use crate::components::minor::Minor;
use crate::identify::describe;
use crate::look::{Palette, size};
use crate::shell::State;
use crate::shell::text::{Face, line_height, wrapped};
use crate::words::Words;

/// What was pressed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Pressed {
    Begin(String),
    Stop,
}

/// Draws the button, what the run says, the sentence under them and a
/// refused cancel, from `at` across `width`; says how tall it came out and
/// what was pressed.
#[expect(
    clippy::too_many_arguments,
    reason = "the output, what holds the bench and the frame's state"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the button, what the run says and why, in the order they stand"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    at: Pos2,
    width: f32,
    control: &ControlInfo,
    bench: &Bench<'_>,
    (consent, unproven): (bool, bool),
    sensor_name: &dyn Fn(&str) -> String,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Option<Pressed>) {
    let painter = ui.painter().clone();
    let runs = bench.identifications;
    let identifying = runs
        .run
        .as_ref()
        .filter(|run| runs.busy() && run.control == control.id);
    let blocked = if consent {
        Some(words.consent_first())
    } else if unproven {
        Some(words.unproven_why())
    } else if !bench.can_operate {
        Some(words.needs_operate_identify())
    } else if bench.calibrating().is_some() || runs.busy_elsewhere(&control.id) {
        Some(words.another_running())
    } else if bench.proving().is_some() {
        Some(words.proof_holds_bench())
    } else {
        None
    };
    let mut pressed = None;
    let mut x = at.x;
    if identifying.is_none() {
        let button = Minor::new(&painter, words.identify(), palette);
        if button.show(
            ui,
            id.with("begin"),
            at,
            blocked.is_none() && !bench.busy(),
            palette,
            state,
        ) {
            pressed = Some(Pressed::Begin(control.id.clone()));
        }
        x += button.width();
        if let Some(blocked) = blocked {
            x += GAP;
            mark(
                ui,
                id.with("why not"),
                pos2(x, at.y),
                (blocked, words.identify()),
                palette,
                state,
            );
            x += crate::components::explain::glyph(size::BODY);
        }
    } else {
        let button = Minor::new(&painter, words.identify_stop(), palette);
        if button.show(ui, id.with("stop"), at, true, palette, state) {
            pressed = Some(Pressed::Stop);
        }
        x += button.width();
    }
    // What the run says, under way or ended: beside the button, and broken
    // under it where the row is too narrow.
    let said = identifying
        .or_else(|| runs.last.get(&control.id))
        .map(|run| describe(run, sensor_name, words));
    let row = Minor::height();
    let note = line_height(size::NOTE);
    let mut y = at.y + row;
    if let Some(said) = said {
        let room = at.x + width - x - GAP;
        let lines = wrapped(
            &painter,
            &said,
            Face::Body,
            size::NOTE,
            palette.ink_dim,
            room.max(80.0),
            0.0,
        );
        let mut line_y = at.y + (row - note) / 2.0;
        // A status region: what the run says, read as it changes.
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let told = egui::Rect::from_min_size(
            pos2(x + GAP, line_y),
            egui::vec2(room.max(80.0), note * lines.len() as f32),
        );
        crate::shell::access::region(
            ui,
            id.with("identify said"),
            told,
            crate::shell::access::Tone::Status,
            &said,
        );
        for text in &lines {
            text.paint_in_line(&painter, pos2(x + GAP, line_y), note);
            line_y += note;
        }
        y = y.max(line_y);
    }
    y += 3.0;
    let caps = line_height(size::CAPS);
    for text in wrapped(
        &painter,
        words.identify_why(),
        Face::Body,
        size::CAPS,
        palette.ink_faint,
        width,
        0.0,
    ) {
        text.paint_in_line(&painter, pos2(at.x, y), caps);
        y += caps;
    }
    if let Some(failure) = runs.cancel_failure.as_ref().filter(|_| {
        runs.run
            .as_ref()
            .is_some_and(|run| run.control == control.id)
    }) {
        y += 3.0;
        let said = words.identify_refusal(&failure.code.to_string(), failure.data.as_ref());
        // The problem is an alert.
        crate::shell::access::live(
            ui,
            egui::Rect::from_min_size(pos2(at.x, y), egui::vec2(width, 3.0 * note)),
            crate::shell::access::Tone::Alert,
        );
        for text in wrapped(
            &painter,
            &said,
            Face::Body,
            size::NOTE,
            palette.bad,
            width,
            0.0,
        ) {
            text.paint_in_line(&painter, pos2(at.x, y), note);
            y += note;
        }
    }
    (y - at.y, pressed)
}
