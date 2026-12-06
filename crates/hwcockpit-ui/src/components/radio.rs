// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The radio button, in its plain look: the setup's presets and the
//! dialogue "Neues Profil".

use egui::{Rect, Stroke, Ui};

use crate::look::Palette;

/// The radio's box at 100 % (13 px), and its margin: 3 px above and at
/// its right, 5 px at its left.
pub(crate) const SIZE: f32 = 13.0;
pub(crate) const MARGIN_TOP: f32 = 3.0;
pub(crate) const MARGIN_RIGHT: f32 = 3.0;
pub(crate) const MARGIN_LEFT: f32 = 5.0;

/// Where the ring stands, and the dot's radius, in a contrast theme: a ring
/// one pixel wide at 6 from the middle and a dot of 3.85 inside it, both in
/// `Highlight` where it is checked - measured on 2026-11-08 in the mock
/// under a contrast theme, the dialogue "Neues Profil" in both themes, pixel by pixel:
/// the ring's pixels whole at 6 and none at 5 or 7, the dot's edge pixel
/// 36 % covered at 4.
const FORCED_RING: f32 = 6.0;
const FORCED_DOT: f32 = 3.85;

/// The radio in a contrast theme: on `Canvas`, its ring in `CanvasText`,
/// in `Highlight` with its dot where it is checked, in `GrayText` where it
/// is switched off (the saved copies' damaged one, measured the same day).
fn paint_forced(ui: &Ui, rect: Rect, on: bool, off: bool, system: &crate::look::System) {
    let painter = ui.painter();
    let centre = rect.center();
    painter.circle_filled(centre, SIZE / 2.0, system.canvas);
    let ring = if off {
        system.gray_text
    } else if on {
        system.highlight
    } else {
        system.canvas_text
    };
    painter.circle_stroke(centre, FORCED_RING, Stroke::new(1.0, ring));
    if on {
        painter.circle_filled(centre, FORCED_DOT, system.highlight);
    }
}

/// The radio button switched off, and not checked: its
/// ground a shade off and its edge faded - measured off its pictures on
/// 2026-11-02, the ground #3b3b3b dark and #f8f8f8 light, the edge about
/// #686868 and #cdcdcd. The saved copies' damaged one.
pub(crate) fn paint_disabled(ui: &Ui, rect: Rect, palette: &Palette, dark: bool) {
    if let Some(system) = &palette.forced {
        paint_forced(ui, rect, false, true, system);
        return;
    }
    let painter = ui.painter();
    let centre = rect.center();
    let controls = crate::look::controls(dark);
    painter.circle_filled(centre, 6.5, controls.field_off);
    painter.circle_stroke(centre, 6.0, Stroke::new(1.0, controls.edge_off));
}

/// The radio button at 100 %: 13 px, off like the checkbox's box,
/// on in the accent with its dot.
pub(crate) fn paint(ui: &Ui, rect: Rect, on: bool, palette: &Palette, dark: bool) {
    if let Some(system) = &palette.forced {
        paint_forced(ui, rect, on, false, system);
        return;
    }
    let painter = ui.painter();
    let centre = rect.center();
    let crate::look::Controls {
        field: ground,
        edge,
        ..
    } = crate::look::controls(dark);
    painter.circle_filled(centre, 6.5, ground);
    if on {
        painter.circle_stroke(centre, 5.75, Stroke::new(1.5, palette.accent));
        painter.circle_filled(centre, 3.5, palette.accent);
    } else {
        painter.circle_stroke(centre, 6.0, Stroke::new(1.0, edge));
    }
}
