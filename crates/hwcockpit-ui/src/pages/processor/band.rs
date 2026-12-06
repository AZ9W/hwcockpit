// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One group of the cores drawn as a band.
//!
//! One lane per core, 14 px wide and 2 apart, 72 px high: a column on the
//! sunken field as high as the core stands on the group's scale, its number
//! turned at its foot in the ink of what it stands on (`lane_number` in
//! `pages/overview/processor.rs`). Over the lanes the rule it is read
//! against - a faint line at each round step with its figure at the far
//! end in a veil, where it stands clear of the top edge - and the
//! throttling point as one more line in the second ink, without a figure.
//! A band prints no reading; the reading of a lane, and of the throttling
//! point's line, is its tip (`Tips::show_value`). Under the band the
//! classes of the cores, once per run of equally ranked ones, where a lane
//! has no room for a badge (ADR-0050).

use egui::{CornerRadius, Id, Painter, Rect, Sense, Ui, pos2, vec2};

use crate::cores::core_class_caption;
use crate::look::{self, Palette, SPACE, size};
use crate::pages::overview::processor::{
    RULE_DARK, RULE_LIGHT, TINY, VEIL_DARK, VEIL_LIGHT, lane_number,
};
use crate::processor::Group;
use crate::shell::State;
use crate::shell::scroll::{self, Axis, Scroller};
use crate::shell::snapped;
use crate::shell::text::{Face, Text, wrapped};
use crate::words::Words;

/// A lane's width and the gap between two (`LANE`, `LANE_GAP`).
pub(super) const LANE: f32 = 14.0;
pub(super) const LANE_GAP: f32 = 2.0;

/// The lanes' height.
const LANES: f32 = 72.0;

/// How wide a band of so many lanes is: the lanes and what stands between
/// them, nought for none.
pub(super) fn band_width(lanes: usize) -> f32 {
    if lanes == 0 {
        return 0.0;
    }
    #[expect(clippy::cast_precision_loss, reason = "a few dozen cores")]
    let lanes = lanes as f32;
    lanes * LANE + (lanes - 1.0) * LANE_GAP
}

/// The line of the classes' caption, 1.5 times its size.
fn caption_line() -> f32 {
    (size::SMALL * 1.5 * 64.0).floor() / 64.0
}

/// The classes of the cores, once per run.
fn caption(group: &Group, words: &dyn Words) -> String {
    let classes: Vec<_> = group.rows.iter().map(|row| row.grade.clone()).collect();
    core_class_caption(&classes, words)
}

fn caption_lines(
    painter: &Painter,
    width: f32,
    group: &Group,
    palette: &Palette,
    words: &dyn Words,
) -> Vec<Text> {
    let said = caption(group, words);
    if said.is_empty() {
        return Vec::new();
    }
    wrapped(
        painter,
        &said,
        Face::Body,
        size::SMALL,
        palette.ink_dim,
        width,
        0.0,
    )
}

/// How high the band's box is in a card `width` wide: the lanes, and under
/// them the scroll bar's strip where the band is wider than the card and
/// scrolls sideways (`scroll.rs`).
fn lanes_box(width: f32, group: &Group) -> f32 {
    LANES + scroll::reserved(band_width(group.rows.len()), width, 0.0)
}

/// How tall the band comes out, its caption included.
pub(super) fn height(
    painter: &Painter,
    width: f32,
    group: &Group,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let lines = caption_lines(painter, width, group, palette, words);
    let boxed = lanes_box(width, group);
    if lines.is_empty() {
        boxed
    } else {
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let tall = lines.len() as f32 * caption_line();
        boxed + SPACE[3] + tall
    }
}

/// Draws the band from `left`, `top`, within `width`.
#[expect(
    clippy::too_many_arguments,
    reason = "the band's place, the group and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    group: &Group,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) {
    let tone = group.tone.colour(palette);
    // Wider than the group, the band scrolls sideways in its box:
    // Shift and the wheel over it, or a
    // sideways wheel, push it along (`scroll.rs`).
    let view = Rect::from_min_size(pos2(left, top), vec2(width, lanes_box(width, group)));
    let wide = band_width(group.rows.len());
    let scroller = Scroller::kept(
        ui,
        id.with("sideways"),
        view,
        wide,
        Axis::Across,
        &mut state.focus,
    );
    let outer = ui;
    let ui = &scroll::inside(outer, id.with("sideways box"), view);
    let painter = ui.painter();
    let left = left - scroller.offset();
    let band = Rect::from_min_size(pos2(left, top), vec2(wide, LANES));
    let clip = painter;
    for (at, row) in group.rows.iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "a few dozen cores")]
        let x = left + at as f32 * (LANE + LANE_GAP);
        let lane = Rect::from_min_size(pos2(x, top), vec2(LANE, LANES));
        clip.rect_filled(snapped(ui, lane), CornerRadius::same(2), palette.bg_sunken);
        if let Some(share) = row.share {
            #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
            let tall = LANES * (share / 100.0) as f32;
            let column = snapped(ui, Rect::from_min_max(pos2(x, lane.max.y - tall), lane.max));
            clip.rect_filled(column, CornerRadius::same(2), tone);
            // The number, turned to read upwards from the column's foot, in
            // the ink of what it stands on, as on the overview's band.
            lane_number(clip, row.number, lane, (column, tone), palette);
        }
        let says = match &row.grade {
            None => row.about.clone(),
            Some(grade) => format!("{} {}", row.about, grade.title),
        };
        let response = ui.interact(lane, id.with(("lane", at)), Sense::hover());
        state.tips.show_value(ui, &response, &says, palette);
    }

    // The rule over the lanes.
    // In a contrast theme the lines of the rule are lines of a scale,
    // `GrayText`, and the veil `Canvas` at its alpha.
    let dark = palette.is_dark();
    let faint = palette.secondary(if dark { RULE_DARK } else { RULE_LIGHT });
    let veil = if dark { VEIL_DARK } else { VEIL_LIGHT };
    let veil = palette.forced.map_or(veil, |system| {
        egui::Color32::from_rgba_unmultiplied(
            system.canvas.r(),
            system.canvas.g(),
            system.canvas.b(),
            veil.a(),
        )
    });
    for mark in &group.marks {
        #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
        let bottom = band.max.y - LANES * (mark.share / 100.0) as f32;
        let line = Rect::from_min_max(pos2(band.min.x, bottom - 1.0), pos2(band.max.x, bottom));
        clip.rect_filled(snapped(ui, line), CornerRadius::ZERO, faint);
        if mark.said {
            let text = Text::new(
                painter,
                &mark.figure,
                Face::Mono,
                TINY,
                0.0,
                palette.ink_dim,
            );
            let tall = (TINY * 1.15 * 64.0).floor() / 64.0;
            let wide = text.width() + 2.0 * SPACE[0];
            let label = Rect::from_min_size(
                pos2(band.max.x - wide, bottom - 0.5 - tall / 2.0),
                vec2(wide, tall),
            );
            painter.rect_filled(label, CornerRadius::same(2), veil);
            text.paint_in_line(painter, pos2(label.min.x + SPACE[0], label.min.y), tall);
        }
    }
    if let Some(mark) = &group.throttle {
        #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
        let bottom = band.max.y - LANES * (mark.share / 100.0) as f32;
        let line = Rect::from_min_max(pos2(band.min.x, bottom), pos2(band.max.x, bottom + 1.0));
        clip.rect_filled(snapped(ui, line), CornerRadius::ZERO, palette.ink_dim);
        // A pixel of `Canvas` round it in a contrast theme.
        look::lifted(clip, snapped(ui, line), palette);
        let reach = line.expand2(vec2(0.0, 3.0));
        let response = ui.interact(reach, id.with("throttle"), Sense::hover());
        state.tips.show_value(ui, &response, &mark.said, palette);
    }
    let _ = scroller.end(ui, palette, &mut state.focus);

    // The classes, once per run, under the band: they keep the card's width
    // and stand still while the lanes move.
    let (ui, left) = (outer, view.min.x);
    let painter = ui.painter();
    let mut y = view.max.y + SPACE[3];
    for text in caption_lines(painter, width, group, palette, words) {
        text.paint_in_line(painter, pos2(left, y), caption_line());
        y += caption_line();
    }
}

#[cfg(test)]
mod tests {
    //! The band's lanes, its rule and its classes.

    use super::*;

    #[test]
    fn a_band_is_its_lanes_and_what_stands_between_them() {
        assert!((band_width(4) - (4.0 * LANE + 3.0 * LANE_GAP)).abs() < f32::EPSILON);
        assert!((band_width(1) - LANE).abs() < f32::EPSILON);
        assert!(band_width(0).abs() < f32::EPSILON);
        for lanes in 1..64 {
            assert!((band_width(lanes + 1) - band_width(lanes) - (LANE + LANE_GAP)).abs() < 1e-3);
        }
    }
}
