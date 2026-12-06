// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Words with a sentence behind them, a tip round running words - the
//! dotted line under them, a stop of the
//! keyboard, and the tip ([`super::tip`]). Words with nothing behind them
//! are drawn bare, with no line, no stop and no tip (`unsaid`).

use egui::{CursorIcon, Id, Rect, Sense, Ui, pos2};

use crate::look::Palette;
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::Ring;
use crate::shell::text::Text;
use crate::shell::{dotted, tip_line};

use super::tip::Side;

/// Draws `text` with its baseline at `baseline`, beginning at `x`, in a
/// line box `line` tall, with `says` behind it where there is something to
/// say; says the box the words take, the dotted line under it included.
#[expect(
    clippy::too_many_arguments,
    reason = "the words, their place, what is behind them and the frame's state"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    text: &Text,
    x: f32,
    baseline: f32,
    line: f32,
    says: Option<&str>,
    palette: &Palette,
    state: &mut State,
) -> Rect {
    text.paint_on_baseline(ui.painter(), x, baseline);
    let top = baseline - text.baseline_in(line);
    around(
        ui,
        id,
        Rect::from_min_max(pos2(x, top), pos2(x + text.width(), top + line)),
        says,
        palette,
        state,
    )
}

/// The dotted line, the stop and the tip round words already painted in
/// `words` - their line box, from the first of them to the last -, where
/// there is something to say: for words of two faces under one tip (the
/// firmware revision's word and its code in a drive's head). Says the box
/// the words take, the dotted line under it included.
pub(crate) fn around(
    ui: &Ui,
    id: Id,
    words: Rect,
    says: Option<&str>,
    palette: &Palette,
    state: &mut State,
) -> Rect {
    around_in(ui, id, words, says, None, palette, state)
}

/// The same inside a grid that keeps the keyboard to itself and walks it
/// with the arrows (the sensors' tree): no stop of Tab's, the grid's ring
/// round it, and its tip open while `here` - while the grid's keyboard is
/// on it.
#[expect(
    clippy::too_many_arguments,
    reason = "the words, their place, what is behind them, the grid's keyboard and the frame's state"
)]
pub(crate) fn show_here(
    ui: &Ui,
    id: Id,
    text: &Text,
    x: f32,
    baseline: f32,
    line: f32,
    says: Option<&str>,
    here: bool,
    palette: &Palette,
    state: &mut State,
) -> Rect {
    text.paint_on_baseline(ui.painter(), x, baseline);
    let top = baseline - text.baseline_in(line);
    around_in(
        ui,
        id,
        Rect::from_min_max(pos2(x, top), pos2(x + text.width(), top + line)),
        says,
        Some(here),
        palette,
        state,
    )
}

/// Words broken over lines, one under the other from `x` - each laid out
/// with its baseline `line` under the one before, the first's at
/// `baseline` -, with `says` behind them all: one stop and one tip, and a
/// dotted line under each line of them, not one under the whole. Says the
/// box the words take, their dotted lines included.
#[expect(
    clippy::too_many_arguments,
    reason = "the words, their place, what is behind them and the frame's state"
)]
pub(crate) fn show_lines(
    ui: &Ui,
    id: Id,
    lines: &[Text],
    x: f32,
    baseline: f32,
    line: f32,
    says: Option<&str>,
    palette: &Palette,
    state: &mut State,
) -> Rect {
    let mut boxes = Vec::new();
    for (at, text) in lines.iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let on = baseline + line * at as f32;
        text.paint_on_baseline(ui.painter(), x, on);
        let top = on - text.baseline_in(line);
        boxes.push(Rect::from_min_max(
            pos2(x, top),
            pos2(x + text.width(), top + line),
        ));
    }
    lines_in(ui, id, &boxes, says, None, palette, state)
}

fn around_in(
    ui: &Ui,
    id: Id,
    words: Rect,
    says: Option<&str>,
    here: Option<bool>,
    palette: &Palette,
    state: &mut State,
) -> Rect {
    lines_in(ui, id, &[words], says, here, palette, state)
}

/// The stop, the tip and the dotted lines round words in the line boxes
/// `boxes`, one under the other.
fn lines_in(
    ui: &Ui,
    id: Id,
    boxes: &[Rect],
    says: Option<&str>,
    here: Option<bool>,
    palette: &Palette,
    state: &mut State,
) -> Rect {
    let line_box = boxes
        .iter()
        .copied()
        .reduce(Rect::union)
        .unwrap_or(Rect::NOTHING);
    let Some(says) = says.filter(|says| !says.is_empty()) else {
        return line_box;
    };
    let words = Rect::from_min_max(line_box.min, line_box.max + egui::vec2(0.0, 1.0));
    let response = ui
        .interact(words, id, Sense::click())
        .on_hover_cursor(CursorIcon::Help);
    if here.is_none() {
        state.focus.stop(ui, &response, Ring::around(words, 0.0));
    }
    // A button named by its words, what is behind them its description:
    // the words of its line box, and
    // not those of the line under it that its dotted line reaches into.
    Told::of_content(egui::Role::Button)
        .described(says)
        .standing(line_box)
        .on(ui, &response);
    if let Some(here) = here {
        state
            .tips
            .show_here(ui, &response, Some(says), palette, here);
    } else {
        let keyboard = state.focus.visible(true);
        state
            .tips
            .show(ui, &response, Some(says), Side::Top, palette, keyboard);
    }
    for each in boxes {
        dotted(
            ui,
            each.min.x,
            each.max.x,
            each.max.y,
            tip_line(palette, response.hovered()),
        );
    }
    words
}
