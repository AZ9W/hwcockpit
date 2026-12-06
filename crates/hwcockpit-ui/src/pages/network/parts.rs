// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The pieces of the network card's form that the battery's card uses as
//! well: the row of readings - each a label, a figure large and its unit -,
//! the faint line under a reading, the heading over a group or a chart with
//! its remark, a mark and a swatch, the bar and the foot.

use egui::{Color32, CornerRadius, Id, Painter, Rect, Ui, pos2, vec2};

use crate::charts::swatch;
use crate::components::explain;
use crate::look::{self, Palette, SPACE, size};
use crate::shell::State;
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height, wrapped};

/// A reading's least width in the row; the readings share the rest.
const HERO_LEAST: f32 = 180.0;

/// A reading's padding: 11 above, 14 px beside, 12 px below.
pub(crate) const HERO_TOP: f32 = 11.0;
pub(crate) const HERO_SIDE: f32 = SPACE[6];
pub(crate) const HERO_BOTTOM: f32 = SPACE[5];

/// The gap between a label's swatch and its words (7 px).
const SWATCH_GAP: f32 = 7.0;

/// The gap between a figure and its unit (6 px).
const BIG_GAP: f32 = SPACE[2];

/// The gap between a heading's words and what follows them (8 px).
const SUB_GAP: f32 = SPACE[3];

/// How far apart the letters of a heading (0.06 em) and of a label
/// (0.08 em) stand.
const SUB_SPACING: f32 = 0.06 * size::SMALL;
const LABEL_SPACING: f32 = 0.08 * size::CAPS;

/// How high a bar is.
pub(crate) const TRACK: f32 = 6.0;

/// The foot's padding: 9 above, 11 below, 14 px beside.
const FOOT_TOP: f32 = 9.0;
const FOOT_BOTTOM: f32 = 11.0;

/// How many readings of a row stand abreast and how wide each is: as many
/// of at least 180 px as fit, a pixel apart, sharing the width; columns no
/// reading fills collapse.
pub(crate) fn hero_tracks(width: f32, count: usize) -> (usize, f32) {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a handful of tracks"
    )]
    let fit = (((width + 1.0) / (HERO_LEAST + 1.0)).floor() as usize).max(1);
    let abreast = fit.min(count.max(1));
    #[expect(clippy::cast_precision_loss, reason = "a handful of tracks")]
    let wide = (width - (abreast as f32 - 1.0)) / abreast as f32;
    (abreast, wide)
}

/// The row of readings' ground: `line_soft` behind the readings, which
/// shows in their one-pixel gaps and in the line under them, `rows` tall
/// each; each reading on the panel's ground. Says how tall it is.
#[expect(
    clippy::too_many_arguments,
    reason = "the row's place, its tracks and its rows"
)]
pub(crate) fn heroes_ground(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    abreast: usize,
    wide: f32,
    count: usize,
    rows: &[f32],
    palette: &Palette,
) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "a row or two")]
    let total = rows.iter().sum::<f32>() + (rows.len() as f32 - 1.0).max(0.0) + 1.0;
    let painter = ui.painter();
    painter.rect_filled(
        snapped(ui, Rect::from_min_size(pos2(left, top), vec2(width, total))),
        0.0,
        palette.line_soft,
    );
    let mut row_top = top;
    for (row, tall) in rows.iter().enumerate() {
        for column in 0..abreast {
            if row * abreast + column >= count {
                break;
            }
            #[expect(clippy::cast_precision_loss, reason = "a handful of tracks")]
            let x = left + column as f32 * (wide + 1.0);
            painter.rect_filled(
                snapped(ui, Rect::from_min_size(pos2(x, row_top), vec2(wide, *tall))),
                0.0,
                palette.bg_panel,
            );
        }
        row_top += tall + 1.0;
    }
    total
}

/// A label's line, at `size::CAPS`.
pub(crate) fn label_height() -> f32 {
    line_height(size::CAPS)
}

/// Draws a reading's label from `x` and `top`: its swatch where the reading
/// has a line in a chart, and its name in the small capitals.
pub(crate) fn label(
    painter: &Painter,
    x: f32,
    top: f32,
    name: &str,
    slot: Option<usize>,
    palette: &Palette,
) {
    let line = label_height();
    let mut at = x;
    if let Some(slot) = slot {
        swatch::paint(
            painter,
            pos2(at, top + (line - swatch::HIGH) / 2.0),
            slot,
            false,
            palette,
        );
        at += swatch::WIDE + SWATCH_GAP;
    }
    Text::new(
        painter,
        &name.to_uppercase(),
        Face::Semibold,
        size::CAPS,
        LABEL_SPACING,
        palette.ink_faint,
    )
    .paint_in_line(painter, pos2(at, top), line);
}

/// A figure large in the mono face with its unit small beside it, on one
/// baseline, its line 1.1 times its size.
pub(crate) struct Big {
    figure: Text,
    unit: Option<Text>,
    above: f32,
    below: f32,
}

impl Big {
    /// The figure, in the faint ink where it is a dash, and
    /// its unit where it has one.
    pub(crate) fn new(
        painter: &Painter,
        figure: &str,
        unit: &str,
        none: bool,
        palette: &Palette,
    ) -> Self {
        let line = (size::BIG * 1.1 * 64.0).floor() / 64.0;
        let figure = Text::new(
            painter,
            figure,
            Face::Mono,
            size::BIG,
            0.0,
            if none { palette.ink_faint } else { palette.ink },
        );
        let mut above = figure.baseline_in(line);
        let mut below = line - above;
        let unit = (!unit.is_empty()).then(|| {
            let small = (size::TEXT * 1.1 * 64.0).floor() / 64.0;
            let text = Text::new(
                painter,
                unit,
                Face::Body,
                size::TEXT,
                0.0,
                palette.ink_faint,
            );
            above = above.max(text.baseline_in(small));
            below = below.max(small - text.baseline_in(small));
            text
        });
        Self {
            figure,
            unit,
            above,
            below,
        }
    }

    pub(crate) fn height(&self) -> f32 {
        self.above + self.below
    }

    /// Paints it from `x` and `top`.
    pub(crate) fn paint(&self, painter: &Painter, x: f32, top: f32) {
        let baseline = top + self.above;
        self.figure.paint_on_baseline(painter, x, baseline);
        if let Some(unit) = &self.unit {
            unit.paint_on_baseline(painter, x + self.figure.width() + BIG_GAP, baseline);
        }
    }
}

/// The line of a faint note: `size::CAPS`, 1.5 times its size.
pub(crate) fn note_line() -> f32 {
    (size::CAPS * 1.5 * 64.0).floor() / 64.0
}

/// A faint note broken into the lines of its column.
pub(crate) fn notes(painter: &Painter, said: &str, width: f32, palette: &Palette) -> Vec<Text> {
    wrapped(
        painter,
        said,
        Face::Body,
        size::CAPS,
        palette.ink_faint,
        width,
        0.0,
    )
}

/// Paints lines one under the other from `x` and `top`, each `line` tall;
/// says how tall they came out.
pub(crate) fn paint_lines(painter: &Painter, lines: &[Text], x: f32, top: f32, line: f32) -> f32 {
    let mut y = top;
    for text in lines {
        text.paint_in_line(painter, pos2(x, y), line);
        y += line;
    }
    y - top
}

/// A heading over a group or a chart: its words in the capitals,
/// and with them the mark that opens more, the swatch of
/// the chart's line before them and a remark at the far end out of the
/// capitals - each where the heading has it.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Sub<'a> {
    pub(crate) words: &'a str,
    pub(crate) when: Option<&'a str>,
    pub(crate) explain: bool,
    pub(crate) swatch: Option<usize>,
}

/// The heading's words, and how far its row reaches over and under their
/// baseline: the mark's glyph stands on the
/// baseline, and the swatch's group stands with the swatch's foot on it,
/// its words in the middle of the group.
fn sub_laid(painter: &Painter, sub: &Sub<'_>, palette: &Palette) -> (Text, f32, f32) {
    let line = line_height(size::SMALL);
    let text = Text::new(
        painter,
        &sub.words.to_uppercase(),
        Face::Semibold,
        size::SMALL,
        SUB_SPACING,
        palette.ink_faint,
    );
    let baseline = text.baseline_in(line);
    let mut above = baseline;
    let mut below = line - baseline;
    if sub.explain {
        above = above.max(explain::glyph(size::SMALL));
    }
    if sub.swatch.is_some() {
        let foot = f32::midpoint(line, swatch::HIGH);
        above = above.max(foot);
        below = below.max(line - foot);
    }
    (text, above, below)
}

/// Draws a heading from `left` to `right` at `top`; says how tall it is.
#[expect(
    clippy::too_many_arguments,
    reason = "the heading's place, what it says and the frame's state"
)]
pub(crate) fn sub(
    ui: &Ui,
    id: Id,
    left: f32,
    right: f32,
    top: f32,
    sub: &Sub<'_>,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let line = line_height(size::SMALL);
    let (text, above, below) = sub_laid(painter, sub, palette);
    let baseline = top + above;
    let mut x = left;
    if let Some(slot) = sub.swatch {
        // The group's top lies where its swatch's foot meets the baseline.
        let group = baseline - f32::midpoint(line, swatch::HIGH);
        swatch::paint(
            painter,
            pos2(x, group + (line - swatch::HIGH) / 2.0),
            slot,
            false,
            palette,
        );
        x += swatch::WIDE + SWATCH_GAP;
        text.paint_in_line(painter, pos2(x, group), line);
    } else {
        text.paint_on_baseline(painter, x, baseline);
    }
    x += text.width();
    if sub.explain {
        let glyph = explain::glyph(size::SMALL);
        explain::show(
            ui,
            id.with("explain"),
            pos2(x + SUB_GAP, baseline - glyph),
            size::SMALL,
            &explain::Says::about(
                &*state.speech,
                state.speech.network_load_why(),
                state.speech.network_load(),
            ),
            palette,
            &mut state.focus,
        );
    }
    if let Some(when) = sub.when {
        let when = Text::new(
            painter,
            when,
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        );
        when.paint_on_baseline(painter, right - when.width(), baseline);
    }
    above + below
}

/// A bar from `x` at `top`, `width` wide: `line` round at both
/// ends, filled from the left to `share` per cent in `colour` where there is
/// a share to fill - an empty track would read as nought.
pub(crate) fn track(
    ui: &Ui,
    x: f32,
    top: f32,
    width: f32,
    share: Option<f64>,
    colour: Color32,
    palette: &Palette,
) {
    let painter = ui.painter();
    let round = CornerRadius::same(3);
    let rect = Rect::from_min_size(pos2(x, top), vec2(width, TRACK));
    // In a contrast theme the ground is `Canvas` and the edge says the
    // scale's length, here and on the battery's bar.
    if palette.forced.is_some() {
        painter.rect_filled(rect, round, palette.bg);
        look::track_edge(painter, rect, 3.0, palette);
    } else {
        painter.rect_filled(rect, round, palette.line);
    }
    if let Some(share) = share {
        #[expect(clippy::cast_possible_truncation, reason = "a share of a bar")]
        let filled = (width * (share / 100.0) as f32).max(0.0);
        if filled > 0.0 {
            // Inside the track, which clips it.
            painter.with_clip_rect(rect).rect_filled(
                Rect::from_min_size(rect.min, vec2(filled, TRACK)),
                round,
                colour,
            );
        }
    }
}

/// The foot of a card: how old what stands on it can be, in the
/// faint ink on `bg_sunken` over a line of `line_soft`, in the card's
/// lower corners. Draws it from `top` across the card inside its frame;
/// says how tall it is, its line included.
pub(crate) fn foot(ui: &Ui, left: f32, width: f32, top: f32, said: &str, palette: &Palette) -> f32 {
    let painter = ui.painter();
    let line = (size::CAPS * 1.6 * 64.0).floor() / 64.0;
    let lines = notes(painter, said, width - 2.0 * HERO_SIDE, palette);
    #[expect(clippy::cast_precision_loss, reason = "a line or two")]
    let tall = 1.0 + FOOT_TOP + lines.len() as f32 * line + FOOT_BOTTOM;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the window's corner is a few points"
    )]
    let corner = (look::RADIUS - 1.0).max(0.0) as u8;
    painter.rect_filled(
        snapped(ui, Rect::from_min_size(pos2(left, top), vec2(width, tall))),
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: corner,
            se: corner,
        },
        palette.bg_sunken,
    );
    painter.rect_filled(
        snapped(ui, Rect::from_min_size(pos2(left, top), vec2(width, 1.0))),
        0.0,
        palette.line_soft,
    );
    paint_lines(
        painter,
        &lines,
        left + HERO_SIDE,
        top + 1.0 + FOOT_TOP,
        line,
    );
    tall
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Measured on 2026-10-31: two readings of
    /// 487 px in a card of 975, three of 324.33, two of 717 at 1435.
    #[test]
    fn the_readings_lay_out_as_many_abreast_as_there_are_and_fit() {
        assert_eq!(hero_tracks(975.0, 2), (2, 487.0));
        let (three, wide) = hero_tracks(975.0, 3);
        assert_eq!(three, 3);
        assert!((wide - 324.33).abs() < 0.01, "{wide}");
        assert_eq!(hero_tracks(1435.0, 2), (2, 717.0));
        assert_eq!(hero_tracks(300.0, 3).0, 1);
    }

    /// A heading 15.94 px of `size::SMALL`'s line; 16.58 with the mark,
    /// whose glyph stands on the baseline; 17.97 with a swatch, whose foot
    /// stands on it.
    #[test]
    fn a_heading_is_as_tall_as_measured() {
        let ctx = crate::charts::testing::context();
        let mut state = State::from_preferences(&crate::preferences::Preferences::default());
        let mut heights = (0.0, 0.0, 0.0);
        crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
            let mut drawn = |explain, swatch| {
                sub(
                    ui,
                    Id::NULL,
                    0.0,
                    900.0,
                    0.0,
                    &Sub {
                        words: "Auslastung",
                        explain,
                        swatch,
                        when: Some("MiB/s"),
                    },
                    &look::DARK,
                    &mut state,
                )
            };
            heights = (drawn(false, None), drawn(true, None), drawn(false, Some(1)));
        });
        assert!((heights.0 - 15.94).abs() < 0.01, "{heights:?}");
        assert!((heights.1 - 16.58).abs() < 0.01, "{heights:?}");
        assert!((heights.2 - 17.97).abs() < 0.01, "{heights:?}");
    }
}
