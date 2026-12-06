// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What HardwareCockpit can do to the hardware, to be read again: the card of the
//! info page with the notice of ADR-0286.
//!
//! The four paragraphs the setup shows before its first step
//! (`pages/setup_wizard/notice.rs`) and the setup package on its page, here
//! for whoever wants to read them again - the notice itself is shown once
//! per account. Nothing to press: reading it again confirms nothing.

use egui::Ui;

use super::link::sentence;
use crate::look::{Palette, SPACE};
use crate::words::Words;

/// Draws the card's body from `left` and `top` inside its edge, `width`
/// wide; says where it ends.
pub(super) fn body(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    words: &dyn Words,
    palette: &Palette,
) -> f32 {
    let x = left + SPACE[6];
    let inner = width - 2.0 * SPACE[6];
    let mut y = top + SPACE[4];
    for (at, paragraph) in words.notice_paragraphs().into_iter().enumerate() {
        if at > 0 {
            y += SPACE[4];
        }
        y = sentence(ui, paragraph, x, y, inner, palette);
    }
    y + SPACE[5]
}
