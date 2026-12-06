// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A string to copy - a path, a command - and the button that takes it.
//!
//! The text in the digits' face, as it will be copied, and a small button
//! (`minor.rs`) 8 px after it on its baseline - or under it, 8 px lower,
//! where the line has no room. The text's type is the place's: the info page's rows set it
//! at the body's size, the service page's card "Zuletzt" at `size::TEXT`.
//!
//! What a press does is [`copy`]: the text on the clipboard and the receipt
//! every copy in this window gets. egui hands
//! the text to the window's clipboard and hears of no refusal, so the
//! receipt follows every copy.

use egui::{Color32, Id, Painter, Pos2, Rect, Ui, pos2, vec2};

use crate::components::minor::Minor;
use crate::look::{Palette, SPACE};
use crate::shell::State;
use crate::shell::text::{Face, Text, baseline_in, line_height};
use crate::shell::toasts::ToastKind;

/// The gap between the text and its button, either way (8 px).
const GAP: f32 = SPACE[3];

/// A text to copy and its button, laid out.
pub(crate) struct CopyText {
    code: Text,
    button: Minor,
    /// The text's line, and how far its baseline lies under the line's top.
    line: f32,
    above: f32,
}

impl CopyText {
    /// `text` in the digits' face at `size` in `ink`, and a button saying
    /// `label`.
    pub(crate) fn new(
        painter: &Painter,
        text: &str,
        size: f32,
        ink: Color32,
        label: &str,
        palette: &Palette,
    ) -> Self {
        let line = line_height(size);
        Self {
            code: Text::new(painter, text, Face::Mono, size, 0.0, ink),
            button: Minor::new(painter, label, palette),
            line,
            above: baseline_in(Face::Mono, size, line),
        }
    }

    /// How wide the text and its button stand on one line.
    pub(crate) fn width(&self) -> f32 {
        self.code.width() + GAP + self.button.width()
    }

    /// Whether the two stand on one line in `width`.
    pub(crate) fn fits(&self, width: f32) -> bool {
        self.width() <= width + 0.01
    }

    /// How far the first baseline lies under the top, in `width`: on one
    /// line the text's and the button's, which ever lies lower.
    pub(crate) fn baseline(&self, width: f32) -> f32 {
        if self.fits(width) {
            self.above.max(Minor::baseline())
        } else {
            self.above
        }
    }

    /// How tall it stands in `width`.
    pub(crate) fn height(&self, width: f32) -> f32 {
        if self.fits(width) {
            let baseline = self.baseline(width);
            (baseline - Minor::baseline() + Minor::height()).max(baseline - self.above + self.line)
        } else {
            self.line + GAP + Minor::height()
        }
    }

    /// Where the text's line stands when drawn from `at` in `width`, and its
    /// baseline: for a caller that makes the text itself a control, as the
    /// info page's address is.
    pub(crate) fn text_line(&self, at: Pos2, width: f32) -> (Rect, f32) {
        let top = if self.fits(width) {
            at.y + self.baseline(width) - self.above
        } else {
            at.y
        };
        let line = Rect::from_min_size(pos2(at.x, top), vec2(self.code.width(), self.line));
        (line, top + self.above)
    }

    /// Draws it from `at` in `width`; says whether the button was pressed.
    pub(crate) fn show(
        &self,
        ui: &Ui,
        id: Id,
        at: Pos2,
        width: f32,
        palette: &Palette,
        state: &mut State,
    ) -> bool {
        let painter = ui.painter();
        if self.fits(width) {
            let baseline = at.y + self.baseline(width);
            self.code.paint_on_baseline(painter, at.x, baseline);
            self.button.show(
                ui,
                id,
                pos2(at.x + self.code.width() + GAP, baseline - Minor::baseline()),
                true,
                palette,
                state,
            )
        } else {
            self.code.paint_in_line(painter, at, self.line);
            self.button.show(
                ui,
                id,
                pos2(at.x, at.y + self.line + GAP),
                true,
                palette,
                state,
            )
        }
    }
}

/// Puts `text` on the clipboard and says so.
pub(crate) fn copy(ui: &Ui, state: &mut State, text: String) {
    ui.ctx().copy_text(text);
    let now = ui.input(|input| input.time);
    let said = state.speech.log_copied();
    state.toasts.show(ToastKind::Ok, said, None, now);
}
