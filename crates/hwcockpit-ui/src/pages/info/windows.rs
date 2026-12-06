// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Windows the service runs on: the card "Windows" of the info page
//! (ADR-0210).
//!
//! Which Windows, which build, started by which firmware, whether Secure
//! Boot, memory integrity and the blocklist of vulnerable drivers are on, and
//! how long it has run - as the service said it (`windows_rows` in
//! `facts.rs`), the uptime reckoned to the moment the page was opened, which
//! does not tick. **The button copies and goes nowhere**: the rows as plain
//! text, a row to a line (`windows_report`). **Without a connection the card
//! says so, and nothing else** - not the rows from before the outage. **A
//! service that names no Windows** is said in one sentence, with no rows and
//! no button.
//!
//! Measured on 2026-11-01: the rows 10 under the
//! head in two columns of 464.5 at a card of 977 - 51.52 high, the last row
//! 43.52 -, the button 10 under them.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Id, Ui, pos2};
use hwcockpit_ipc::WindowsInfo;

use super::facts::{windows_report, windows_rows};
use super::link::sentence;
use crate::components::bar_button::{self, BarButton};
use crate::components::{copy_text, field};
use crate::look::{Palette, SPACE};
use crate::shell::State;
use crate::words::Words;

/// Draws the card's body from `left` and `top` inside its edge, `width`
/// wide; `now` is the moment the uptime is reckoned to, in seconds since
/// 1970. Says where it ends.
#[expect(
    clippy::too_many_arguments,
    reason = "the card's place, what it says and the frame's state"
)]
pub(super) fn body(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    connected: bool,
    windows: Option<&WindowsInfo>,
    now: u64,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let x = left + SPACE[6];
    let inner = width - 2.0 * SPACE[6];
    let y = top + SPACE[4];
    if !connected {
        return sentence(ui, words.info_not_connected(), x, y, inner, palette) + SPACE[5];
    }
    let Some(windows) = windows else {
        return sentence(ui, words.info_windows_none(), x, y, inner, palette) + SPACE[5];
    };
    let rows = windows_rows(windows, now, words);
    let (_, wide) = field::columns(inner, rows.len());
    let lines: Vec<_> = rows
        .iter()
        .map(|row| field::text_lines(ui.painter(), &row.value, wide, palette))
        .collect();
    let heights: Vec<f32> = lines
        .iter()
        .map(|lines| field::text_height(lines, None))
        .collect();
    let laid = field::lay(x, y, inner, &heights);
    let labels: Vec<&str> = rows.iter().map(|row| row.label).collect();
    field::paint(ui, &laid, &labels, palette);
    for (at, lines) in lines.iter().enumerate() {
        field::show_text(
            ui,
            id.with(("row", at)),
            lines,
            laid.values[at],
            laid.wide,
            None,
            palette,
            state,
        );
    }
    let button_top = y + laid.height + SPACE[4];
    let (pressed, _) = BarButton {
        word: words.info_windows_copy(),
        primary: false,
        off: false,
        behind: palette.bg_panel,
    }
    .show(
        ui,
        id.with("copy"),
        pos2(x, button_top),
        palette,
        &mut state.focus,
    );
    if pressed {
        copy_text::copy(ui, state, windows_report(&rows, words));
    }
    button_top + bar_button::height() + SPACE[5]
}
