// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A tick box of the settings page: a setting in force the moment it is
//! ticked, kept by the window rather than the service - starting with
//! Windows (`window.rs`) and the two notifications (`notifications.rs`).
//!
//! A checkbox in the accent, 13 px square at the top of its row's control
//! column (`tick::themed_box`); here only
//! how a box shows that it is unknown, locked or being written. **Unknown**:
//! nobody has read the setting yet, shown as neither on
//! nor off (ADR-0026) - the accent with a bar across. **Locked**:
//! at 45 %, the pointer "not allowed", and a press
//! swallowed - but the box keeps the keyboard, for the reason the page's
//! head gives: it is locked while it is held. **Busy**: the one thing
//! happening, so not dimmed, the pointer waiting.
//!
//! The row's name is the box's label: a press on the name is a press on
//! the box.

use egui::{CornerRadius, CursorIcon, Id, Rect, Sense, Ui, pos2, vec2};

use crate::components::tick::{BOX_SIDE, themed_box};
use crate::look::Palette;
use crate::shell::State;
use crate::shell::focus::{Ring, activated};
use crate::shell::snapped;

/// How the box stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the four states of the box, each its own"
)]
pub(super) struct Tick {
    /// Whether it shows as ticked.
    pub(super) checked: bool,
    /// Whether nobody has read the setting yet.
    pub(super) unknown: bool,
    /// Whether a press is swallowed: nothing read to change, or a change on
    /// its way.
    pub(super) locked: bool,
    /// Whether a change is being written.
    pub(super) busy: bool,
}

/// The box's side.
pub(super) const SIDE: f32 = BOX_SIDE;

/// Draws the box with its top left at `at`, its row's name in `label` taken
/// as part of it; says the state a press asked for, where one went through.
pub(super) fn show(
    ui: &Ui,
    id: Id,
    at: egui::Pos2,
    label: Rect,
    tick: Tick,
    palette: &Palette,
    state: &mut State,
) -> Option<bool> {
    let square = Rect::from_min_size(at, vec2(SIDE, SIDE));
    let cursor = if tick.busy {
        CursorIcon::Progress
    } else if tick.locked {
        CursorIcon::NotAllowed
    } else {
        CursorIcon::PointingHand
    };
    let response = ui
        .interact(square, id, Sense::click())
        .on_hover_cursor(cursor);
    let named = ui
        .interact(label, id.with("label"), Sense::click())
        .on_hover_cursor(cursor);
    // A check box named by its label beside it, which a press ticks as
    // well; refused while locked. Reaching no lower than the box: the line
    // a row lays under the box (`settings_row::lay_shaped`) begins within
    // the label's line box, and would be read as part of the name.
    crate::shell::access::ground(&named);
    crate::shell::access::Told::of_content(egui::Role::CheckBox)
        .reaching(Rect::from_min_max(
            label.min,
            pos2(label.max.x, label.max.y.min(square.max.y)),
        ))
        .checked(tick.checked)
        .disabled(tick.locked || tick.busy)
        .on(ui, &response);
    state.focus.stop(ui, &response, Ring::around(square, 2.0));
    let pressed = activated(ui, &response, false) || named.clicked();
    // Dimmed while locked and not being written.
    let opacity = if tick.locked && !tick.busy { 0.45 } else { 1.0 };
    if tick.unknown {
        unknown(ui, square, opacity, palette);
    } else {
        themed_box(ui, square, tick.checked, opacity, palette);
    }
    (pressed && !tick.locked).then_some(!tick.checked)
}

/// The box neither on nor off: the accent with a
/// bar across its middle, in the tick's colour.
fn unknown(ui: &Ui, square: Rect, opacity: f32, palette: &Palette) {
    let painter = ui.painter();
    let fade = |colour: egui::Color32| colour.gamma_multiply(opacity);
    let boxed = snapped(ui, square);
    painter.rect_filled(boxed, CornerRadius::same(2), fade(palette.accent));
    let mark = palette.controls.mark;
    painter.rect_filled(
        Rect::from_min_max(
            pos2(boxed.min.x + 3.0, boxed.min.y + 5.5),
            pos2(boxed.max.x - 3.0, boxed.min.y + 7.5),
        ),
        0.0,
        fade(mark),
    );
}
