// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A slider in the accent, as the hysteresis of the curve editor draws it -
//! drawn by hand, as egui's slider does not look like this.
//!
//! Measured on 2026-10-31, at 274 by 16 px: a
//! track 8 px high and the box's width less a pixel at either end, fully
//! rounded, edged in grey - `#858585` on `#3b3b3b` in the dark theme,
//! `#b2b2b2` on `#efefef` in the light one -, filled in the accent from its
//! start to the thumb, whose edge is `#40767f` there in the light theme; the
//! thumb a disc of 16 px in the accent, its middle travelling from 8 px
//! inside one end of the box to 8 px inside the other.
//!
//! The value moves while the thumb is dragged or the track pressed (`oninput`
//! of the hysteresis), a step at a time; the arrow keys step it while it has
//! the keyboard, Home and End go to the ends.

use egui::{Color32, CornerRadius, CursorIcon, Id, Key, Rect, Sense, Stroke, StrokeKind, Ui, pos2};

use crate::look::Palette;
use crate::shell::access::Told;
use crate::shell::focus::{Focus, Ring};

/// The box's height.
pub(crate) const HEIGHT: f32 = 16.0;

/// The track's height and the thumb's diameter.
const TRACK: f32 = 8.0;
const THUMB: f32 = 16.0;

/// The track's colours: its edge, its ground, and the edge of the part the
/// accent fills - the theme's controls' (`look::Controls`).
///
/// In a contrast theme the track's edge is `CanvasText` round `Canvas`, its
/// filled part and the thumb `Highlight` (measured on 2026-11-02 in the
/// mock, both of its palettes).
fn track_colours(palette: &Palette) -> (Color32, Color32, Color32) {
    if let Some(system) = palette.forced {
        return (system.canvas_text, system.canvas, system.highlight);
    }
    let controls = &palette.controls;
    (controls.track_edge, controls.track, controls.track_filled)
}

/// Where the thumb's middle stands for `value` between `low` and `high` in
/// a box from `left` of `width`.
pub(crate) fn thumb_x(left: f32, width: f32, value: f64, low: f64, high: f64) -> f32 {
    let share = if high > low {
        ((value - low) / (high - low)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a share of a few hundred pixels"
    )]
    let share = share as f32;
    left + THUMB / 2.0 + share * (width - THUMB)
}

/// The value a pointer at `x` stands for, on the steps of `step`.
pub(crate) fn value_at(x: f32, left: f32, width: f32, low: f64, high: f64, step: f64) -> f64 {
    let travel = (width - THUMB).max(1.0);
    let share = f64::from(((x - left - THUMB / 2.0) / travel).clamp(0.0, 1.0));
    let raw = low + share * (high - low);
    if step > 0.0 {
        (low + ((raw - low) / step).round() * step).clamp(low, high)
    } else {
        raw
    }
}

/// Draws the slider in `rect` at `value` between `low` and `high`; says the
/// value it moved to in this frame, if it moved.
#[expect(
    clippy::too_many_arguments,
    reason = "the slider's place, its range and the frame's keyboard"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    value: f64,
    low: f64,
    high: f64,
    step: f64,
    palette: &Palette,
    focus: &mut Focus,
) -> Option<f64> {
    let response = ui
        .interact(rect, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::Default);
    let focused = focus.stop(ui, &response, Ring::around(rect, 0.0));
    // A slider, its value between its ends; named by its label where the
    // caller says it (`crate::components::number_field::name`).
    Told::new(egui::Role::Slider)
        .numeric(value, low, high)
        .on(ui, &response);
    let mut next = None;
    if (response.dragged() || response.clicked() || response.drag_started())
        && let Some(at) = response.interact_pointer_pos()
    {
        next = Some(value_at(at.x, rect.min.x, rect.width(), low, high, step));
    }
    if focused {
        let keyed = ui.input(|input| {
            if input.key_pressed(Key::ArrowRight) || input.key_pressed(Key::ArrowUp) {
                Some((value + step).min(high))
            } else if input.key_pressed(Key::ArrowLeft) || input.key_pressed(Key::ArrowDown) {
                Some((value - step).max(low))
            } else if input.key_pressed(Key::Home) {
                Some(low)
            } else if input.key_pressed(Key::End) {
                Some(high)
            } else {
                None
            }
        });
        next = keyed.or(next);
    }
    let shown = next.unwrap_or(value);
    let painter = ui.painter();
    let (edge, ground, filled_edge) = track_colours(palette);
    let centre = rect.center().y;
    let track = Rect::from_min_max(
        pos2(rect.min.x + 1.0, centre - TRACK / 2.0),
        pos2(rect.max.x - 1.0, centre + TRACK / 2.0),
    );
    let corner = CornerRadius::same(4);
    painter.rect_filled(track, corner, ground);
    painter.rect_stroke(track, corner, Stroke::new(1.0, edge), StrokeKind::Inside);
    let thumb = thumb_x(rect.min.x, rect.width(), shown, low, high);
    let filled = Rect::from_min_max(track.min, pos2(thumb, track.max.y));
    painter.rect_filled(filled, corner, palette.mark(palette.accent));
    painter.rect_stroke(
        filled,
        corner,
        Stroke::new(1.0, filled_edge),
        StrokeKind::Inside,
    );
    // The thumb covers the fill's rounded end.
    painter.circle_filled(
        pos2(thumb, centre),
        THUMB / 2.0,
        palette.mark(palette.accent),
    );
    next.filter(|next| (next - value).abs() > f64::EPSILON)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The thumb travels between 8 px inside either end, as measured: four
    /// of ten on a box of 274 px from 924 stands at 1035.2.
    #[test]
    fn the_thumb_stands_where_measured() {
        assert!((thumb_x(924.0, 274.0, 4.0, 0.0, 10.0) - 1035.2).abs() < 0.01);
        assert!((thumb_x(924.0, 274.0, 0.0, 0.0, 10.0) - 932.0).abs() < 0.01);
        assert!((thumb_x(924.0, 274.0, 10.0, 0.0, 10.0) - 1190.0).abs() < 0.01);
        assert!((value_at(1035.2, 924.0, 274.0, 0.0, 10.0, 1.0) - 4.0).abs() < 1e-9);
        assert!((value_at(2000.0, 924.0, 274.0, 0.0, 10.0, 1.0) - 10.0).abs() < 1e-9);
        assert!((value_at(0.0, 924.0, 274.0, 0.0, 18.0, 1.0)).abs() < 1e-9);
    }
}
