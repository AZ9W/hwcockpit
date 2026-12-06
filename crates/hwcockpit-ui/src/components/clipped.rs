// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A line cut short with an ellipsis where its column is too narrow, with
//! the whole of it behind it in a tip, which stands only where anything
//! was swallowed.
//!
//! The tip exists only while something was: a line that fits is drawn bare,
//! with no stop of the keyboard and nothing to open (`idle`).

use egui::{Color32, CursorIcon, Id, Painter, Rect, Sense, Ui, pos2};

use crate::look::Palette;
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::Ring;
use crate::shell::text::{Face, Text};

/// The ellipsis a cut line ends with.
const ELLIPSIS: &str = "…";

/// A line laid out to a width: the whole of it, or as much as fits before
/// an ellipsis.
pub(crate) struct Clipped {
    /// What is drawn.
    pub(crate) text: Text,
    /// Whether anything was swallowed.
    pub(crate) cut: bool,
    /// The whole line.
    pub(crate) whole: String,
}

impl Clipped {
    /// `words` in a face, size, letter spacing and colour, in no more than
    /// `width`: cut after the last letter that leaves room for the ellipsis.
    pub(crate) fn new(
        painter: &Painter,
        words: &str,
        face: Face,
        size: f32,
        spacing: f32,
        colour: Color32,
        width: f32,
    ) -> Self {
        let whole = Text::new(painter, words, face, size, spacing, colour);
        if whole.width() <= width + 0.01 {
            return Self {
                text: whole,
                cut: false,
                whole: words.to_owned(),
            };
        }
        let letters: Vec<(usize, char)> = words.char_indices().collect();
        // The longest beginning that fits with the ellipsis behind it.
        let (mut low, mut high) = (0, letters.len());
        while low < high {
            let middle = (low + high).div_ceil(2);
            let end = letters.get(middle).map_or(words.len(), |(at, _)| *at);
            let candidate = format!("{}{ELLIPSIS}", words.get(..end).unwrap_or(words));
            if Text::new(painter, &candidate, face, size, spacing, colour).width() <= width + 0.01 {
                low = middle;
            } else {
                high = middle - 1;
            }
        }
        let end = letters.get(low).map_or(words.len(), |(at, _)| *at);
        let shown = format!("{}{ELLIPSIS}", words.get(..end).unwrap_or(words).trim_end());
        Self {
            text: Text::new(painter, &shown, face, size, spacing, colour),
            cut: true,
            whole: words.to_owned(),
        }
    }

    /// How wide it is drawn.
    pub(crate) fn width(&self) -> f32 {
        self.text.width()
    }

    /// Draws it with its baseline at `baseline`, from `x`, in a line box
    /// `line` tall; where it was cut, its whole is behind it as a tip the
    /// pointer and the keyboard reach. Says the box it takes.
    #[expect(
        clippy::too_many_arguments,
        reason = "the line, its place and the frame's state"
    )]
    pub(crate) fn show(
        &self,
        ui: &Ui,
        id: Id,
        x: f32,
        baseline: f32,
        line: f32,
        palette: &Palette,
        state: &mut State,
    ) -> Rect {
        self.text.paint_on_baseline(ui.painter(), x, baseline);
        let top = baseline - self.text.baseline_in(line);
        let rect = Rect::from_min_max(pos2(x, top), pos2(x + self.width(), top + line));
        if self.cut {
            let response = ui
                .interact(rect, id, Sense::click())
                .on_hover_cursor(CursorIcon::Default);
            state.focus.stop(ui, &response, Ring::around(rect, 0.0));
            // Read whole, not as far as it is cut.
            Told::new(egui::Role::Label)
                .value(&self.whole)
                .on(ui, &response);
            let keyboard = state.focus.visible(true);
            state
                .tips
                .show_full(ui, &response, Some(&self.whole), palette, keyboard);
        }
        rect
    }

    /// The same as a link with a tip: a stop
    /// of the keyboard whether cut or not, named by the whole line, taking
    /// a press and Enter; the whole behind it as a tip where it was cut.
    /// Says the box it takes and whether it was followed.
    #[expect(
        clippy::too_many_arguments,
        reason = "the line, its place and the frame's state"
    )]
    pub(crate) fn show_link(
        &self,
        ui: &Ui,
        id: Id,
        x: f32,
        baseline: f32,
        line: f32,
        palette: &Palette,
        state: &mut State,
    ) -> (Rect, bool) {
        self.text.paint_on_baseline(ui.painter(), x, baseline);
        let top = baseline - self.text.baseline_in(line);
        let rect = Rect::from_min_max(pos2(x, top), pos2(x + self.width(), top + line));
        let response = ui
            .interact(rect, id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        state.focus.stop(ui, &response, Ring::around(rect, 0.0));
        Told::link(&self.whole).on(ui, &response);
        if self.cut {
            let keyboard = state.focus.visible(true);
            state
                .tips
                .show_full(ui, &response, Some(&self.whole), palette, keyboard);
        }
        (rect, crate::shell::focus::activated(ui, &response, true))
    }
}
