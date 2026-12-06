// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The workbench of the curve editor, duty over temperature.
//!
//! A drawing of 760 by 380 units, scaled to the width of its panel: the units
//! multiplied by the panel's width over 760, every stroke and every text with
//! them. What it draws, from the back: the hatched zone the output cannot
//! reach, the band under the stop threshold, the grid and its numbers, the
//! units, an auto curve's dead band, the band of the hysteresis round the held
//! temperature (ADR-0120), the guides, the ghost of what was stored, the area
//! and the effective line, the falling branch, the line as set where the
//! hardware makes something else of it, the start duty, the operating point's
//! guide, target and actual with their label, and the points of a graph.
//!
//! **It draws and reports; it changes nothing.** Every edit leaves as an
//! [`Edit`] and comes back as new points, bounded by `points.rs`. A point is
//! pressed and dragged, or reached with Tab and moved with the arrow keys
//! (Shift for fives), Escape calling either run off; Delete takes the point
//! away, Insert adds one beside it, a double click on the surface adds one
//! there.
//!
//! The start duty's caption says why the fan is started that high, and the
//! label of what runs now says the service's reason at length where it has
//! one: both in the system's tip (`Tips::show_title`).
//!
//! The hint over the hatched zone ends at the right end of its dashed line,
//! under it where there is room and over it where not, and keeps clear of
//! the operating point's marks and its label (decided on 2026-11-21): where
//! they stand in its way it goes on the other side of the line, and where
//! they stand on both sides it begins after them, cut short with "…", its
//! whole in the system's tip ([`hint_place`]).
//!
//! To a screen reader (`shell/access.rs`) the surface is an application named
//! by its title and how it is edited and described by what runs now
//! ([`surface_said`]), its points sliders "Stützpunkt 2 von 5" whose value is
//! their temperature and output, described by the keys that move them.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{
    Color32, CursorIcon, Id, Key, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2,
};

use super::plotting::{Deadband, Guide};
use super::workbench::Marks;
use crate::components::clipped::Clipped;
use crate::components::tip::Tips;
use crate::curves::points::point_beside;
use crate::curves::shape::{
    Shaping, effective, has_unreachable, reshapes, shaped_line, start_ranges,
};
use crate::curves::{MAX_CELSIUS, MIN_CELSIUS, Pair};
use crate::look::Palette;
use crate::shell::access::Told;
use crate::shell::focus::{Focus, Ring};
use crate::shell::text::{Face, Text};
use crate::words::Words;
use crate::words::locale::Locale;

/// The drawing area, in user units (`WIDTH`, `HEIGHT`, the margins).
pub(crate) const WIDTH: f32 = 760.0;
pub(crate) const HEIGHT: f32 = 380.0;
const LEFT: f32 = 52.0;
const RIGHT: f32 = 26.0;
const TOP: f32 = 16.0;
const BOTTOM: f32 = 34.0;
const INNER_W: f32 = WIDTH - LEFT - RIGHT;
const INNER_H: f32 = HEIGHT - TOP - BOTTOM;

/// The value axis in fifths, of a readable step; temperature in tens of the
/// unit shown (`VALUE_STEPS`, `TEMP_STEP`, `READABLE`).
const VALUE_STEPS: f64 = 5.0;
const TEMP_STEP: f64 = 10.0;
const READABLE: [f64; 5] = [1.0, 2.0, 2.5, 5.0, 10.0];

/// The most lines either axis is given, whatever it is handed: a bound on
/// the work of a frame, over twice the 45 lines of the editor's whole range
/// in °F, -58 to 392 (`MIN_CELSIUS`, `MAX_CELSIUS`).
const MOST_TICKS: usize = 100;

/// A point's hit circle, its dot and its focus ring; the operating point's
/// two marks (`HIT`, `DOT`, `RING`, `TARGET_RADIUS`, `ACTUAL_RADIUS`).
const HIT: f32 = 14.0;
const DOT: f32 = 5.0;
const RING: f32 = DOT + 3.0;
const TARGET_RADIUS: f32 = 8.0;
const ACTUAL_RADIUS: f32 = 4.5;

/// How far the arrow keys move a point, plain and with Shift (`STEP`,
/// `BIG_STEP`).
const STEP: f64 = 1.0;
pub(crate) const BIG_STEP: f64 = 5.0;

/// The sizes of the label and the captions (`LABEL_SIZE`, `NOTE_SIZE`), and
/// how far the label's second line stands under its first (`LABEL_LINE`).
const LABEL_SIZE: f32 = 11.0;
const NOTE_SIZE: f32 = 10.5;
const LABEL_LINE: f32 = 14.0;

/// Where the hint over the hatched zone ends - six units before the right
/// end of its dashed line -, and how far it keeps from the operating point's
/// marks and label where it begins after them, in user units.
const HINT_END: f32 = LEFT + INNER_W - 6.0;
const HINT_GAP: f32 = 6.0;

/// What the plot is handed.
pub(crate) struct Plot<'a> {
    pub(crate) points: &'a [Pair],
    pub(crate) ghost: Option<&'a [Pair]>,
    pub(crate) falling: &'a [Pair],
    pub(crate) guides: &'a [Guide],
    pub(crate) band: Option<&'a Deadband>,
    pub(crate) shape: &'a Shaping,
    pub(crate) axis: (f64, &'static str),
    pub(crate) effective_line: Option<&'a [Pair]>,
    pub(crate) now: Option<&'a Marks>,
    pub(crate) selected: Option<usize>,
    pub(crate) editable: bool,
}

/// What the plot asks of the editor: a point moved, added, removed or
/// chosen, a run of keys settled or called off.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Edit {
    Move {
        index: usize,
        celsius: f64,
        percent: f64,
        continuing: bool,
    },
    Add {
        celsius: f64,
        percent: f64,
    },
    Remove(usize),
    Select(usize),
    Settled,
    Cancel,
}

/// What the plot keeps from frame to frame.
#[derive(Debug, Default)]
pub(crate) struct PlotState {
    /// The point being dragged.
    dragging: Option<usize>,
    /// The point whose arrow keys are one run.
    key_run: Option<usize>,
    /// The point to hand the keyboard to next frame, after a Delete or an
    /// Insert.
    focus_next: Option<usize>,
}

impl PlotState {
    /// Ends the run of keys, if one is open.
    fn end_keys(&mut self, edits: &mut Vec<Edit>) {
        if self.key_run.take().is_some() {
            edits.push(Edit::Settled);
        }
    }
}

/// The temperature span, grown to fit whatever is drawn, in the unit shown and
/// rounded out to fives (`degrees`) - but never past the temperatures a point
/// may be put at (`MIN_CELSIUS`, `MAX_CELSIUS`): a reading of a sensor gone
/// wrong, 1e5 or infinite, stretched the axis with it, and the grid's lines
/// with the axis. A reading that is no number grows nothing.
fn degrees(plot: &Plot<'_>, locale: &Locale) -> (f64, f64) {
    let mut low = locale.to_shown(20.0);
    let mut high = locale.to_shown(95.0);
    let mut consider = |celsius: f64| {
        let shown = locale.to_shown(celsius.clamp(MIN_CELSIUS, MAX_CELSIUS));
        low = low.min((shown / 5.0).floor() * 5.0);
        high = high.max((shown / 5.0).ceil() * 5.0);
    };
    for point in plot
        .points
        .iter()
        .chain(plot.ghost.unwrap_or_default())
        .chain(plot.falling)
    {
        consider(point[0]);
    }
    if let Some(band) = plot.band {
        consider(band.from);
        consider(band.to);
    }
    if let Some(now) = plot.now {
        consider(now.celsius);
        if let Some(band) = &now.band {
            consider(band.held);
        }
    }
    (low, high)
}

/// The lines across the surface, five steps of a readable size; none for a
/// reach that is not a number above nought, and never more than [`MOST_TICKS`]:
/// an infinite reach made a step that never got there, and nought a step of
/// nothing.
pub(crate) fn value_ticks(reach: f64) -> Vec<f64> {
    if !(reach.is_finite() && reach > 0.0) {
        return Vec::new();
    }
    let exact = reach / VALUE_STEPS;
    let magnitude = 10f64.powf(exact.log10().floor());
    let step = READABLE
        .iter()
        .find(|factor| *factor * magnitude >= exact)
        .copied()
        .unwrap_or(10.0)
        * magnitude;
    let mut ticks = Vec::new();
    let mut value = 0.0;
    while value <= reach + step / 1000.0 && ticks.len() < MOST_TICKS {
        ticks.push((value * 1000.0).round() / 1000.0);
        value += step;
    }
    ticks
}

/// The temperature grid in the unit shown, from the first multiple of ten; none
/// where either end is not a number, and never more than [`MOST_TICKS`]: past
/// 1e17 a step of ten no longer moves a float, and the grid went on without
/// end.
pub(crate) fn temp_ticks(low: f64, high: f64) -> Vec<f64> {
    if !(low.is_finite() && high.is_finite()) {
        return Vec::new();
    }
    let mut ticks = Vec::new();
    let mut t = (low / TEMP_STEP).ceil() * TEMP_STEP;
    while t <= high && ticks.len() < MOST_TICKS {
        ticks.push(t);
        t += TEMP_STEP;
    }
    ticks
}

/// How tall the surface is drawn at a width: the view box's proportions.
pub(crate) fn height_at(width: f32) -> f32 {
    width * HEIGHT / WIDTH
}

/// The surface's coordinates: user units to the screen and back.
struct Frame {
    origin: Pos2,
    scale: f32,
    low: f64,
    span: f64,
    reach: f64,
}

impl Frame {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.scale
    }

    fn x_shown(&self, shown: f64) -> f32 {
        #[expect(clippy::cast_possible_truncation, reason = "a place on a surface")]
        let x = (f64::from(LEFT) + (shown - self.low) / self.span * f64::from(INNER_W)) as f32;
        x
    }

    fn x_of(&self, celsius: f64, locale: &Locale) -> f32 {
        self.x_shown(locale.to_shown(celsius))
    }

    fn y_of(&self, value: f64) -> f32 {
        #[expect(clippy::cast_possible_truncation, reason = "a place on a surface")]
        let y = (f64::from(TOP + INNER_H) - value / self.reach * f64::from(INNER_H)) as f32;
        y
    }

    /// A point of the curve on the screen.
    fn point(&self, pair: Pair, locale: &Locale) -> Pos2 {
        self.at(self.x_of(pair[0], locale), self.y_of(pair[1]))
    }

    /// Where the pointer is, in the curve's units (`at`).
    fn reading(&self, pos: Pos2, locale: &Locale) -> (f32, f32, f64, f64) {
        let x = (pos.x - self.origin.x) / self.scale;
        let y = (pos.y - self.origin.y) / self.scale;
        let celsius = locale.from_shown(self.low + f64::from((x - LEFT) / INNER_W) * self.span);
        let percent = f64::from((TOP + INNER_H - y) / INNER_H) * self.reach;
        (x, y, celsius, percent)
    }

    fn text(&self, painter: &Painter, said: &str, size: f32, ink: Color32) -> Text {
        Text::new(painter, said, Face::Mono, size * self.scale, 0.0, ink)
    }

    /// A text at user coordinates, anchored at its start, middle or end.
    fn put(&self, painter: &Painter, text: &Text, x: f32, y: f32, anchor: f32) {
        let at = self.at(x, y);
        text.paint_on_baseline(painter, at.x - text.width() * anchor, at.y);
    }

    /// The box of a caption put as [`Frame::put`] puts it, its type `size`
    /// units high, `more` units of lines under its first: from an em over
    /// its first baseline to a quarter of one under its last.
    fn caption(&self, text: &Text, x: f32, y: f32, anchor: f32, size: f32, more: f32) -> Rect {
        let at = self.at(x, y);
        let left = at.x - text.width() * anchor;
        Rect::from_min_max(
            pos2(left, at.y - size * self.scale),
            pos2(
                left + text.width(),
                at.y + (more + 0.25 * size) * self.scale,
            ),
        )
    }

    fn line(&self, painter: &Painter, from: (f32, f32), to: (f32, f32), stroke: Stroke) {
        painter.line_segment(
            [self.at(from.0, from.1), self.at(to.0, to.1)],
            Stroke::new(stroke.width * self.scale, stroke.color),
        );
    }

    fn dashed(
        &self,
        painter: &Painter,
        points: &[Pos2],
        width: f32,
        ink: Color32,
        dash: f32,
        gap: f32,
    ) {
        painter.extend(Shape::dashed_line(
            points,
            Stroke::new(width * self.scale, ink),
            dash * self.scale,
            gap * self.scale,
        ));
    }

    fn rect(&self, left: f32, top: f32, width: f32, height: f32) -> Rect {
        Rect::from_min_size(self.at(left, top), vec2(width, height) * self.scale)
    }
}

/// A colour at an opacity, over what it is painted on.
fn faded(colour: Color32, opacity: f32) -> Color32 {
    colour.gamma_multiply(opacity)
}

/// The surface's coordinates for a plot drawn from `origin` at `scale`, and the
/// warm end of its temperature span in the unit shown: the span grown to fit
/// whatever is drawn (`degrees`), the value axis as the plot was handed it, a
/// hundred where it was handed none - or an infinite one, which passed for a
/// reach.
fn frame_of(plot: &Plot<'_>, origin: Pos2, scale: f32, locale: &Locale) -> (Frame, f64) {
    let (low, high) = degrees(plot, locale);
    let reach = if plot.axis.0.is_finite() && plot.axis.0 > 0.0 {
        plot.axis.0
    } else {
        100.0
    };
    (
        Frame {
            origin,
            scale,
            low,
            span: (high - low).max(1.0),
            reach,
        },
        high,
    )
}

/// What the surface is described by: what runs now, and the band
/// of the hysteresis, which is drawn and not labelled; nothing while
/// nothing runs.
fn surface_said(now: Option<&Marks>, unit: &str, words: &dyn Words) -> Option<String> {
    now.map(|now| {
        let said = words.now_said(
            now.celsius,
            now.target,
            now.actual,
            now.why.as_deref(),
            unit,
        );
        match &now.band {
            Some(band) => format!(
                "{said} {}",
                words.band_said(band.held, band.from, band.to, band.room)
            ),
            None => said,
        }
    })
}

/// Where the middle of a dead band's caption stands: over the band, and no
/// nearer either edge of the surface than half the caption's measured
/// width, `half`, in user units.
fn band_note_middle(left: f32, right: f32, half: f32) -> f32 {
    f32::midpoint(left, right)
        .max(LEFT + half)
        .min(LEFT + INNER_W - half)
}

/// Where the start duty's line is drawn, from and to on the surface, where
/// it is more than the line: none for a curve whose effective line is
/// worked out elsewhere, or with no start duty set.
fn kicks_of(plot: &Plot<'_>, frame: &Frame, locale: &Locale) -> Vec<(f32, f32)> {
    if plot.effective_line.is_some() || plot.shape.start.is_none() {
        return Vec::new();
    }
    start_ranges(plot.points, plot.shape)
        .into_iter()
        .map(|(from, to)| (frame.x_of(from, locale), frame.x_of(to, locale)))
        .collect()
}

/// Where the start duty's caption stands, and its anchor: after the start
/// of the first stretch where its measured `width` fits on the surface,
/// else ending at that stretch's end.
fn kick_note_at(first: (f32, f32), width: f32) -> (f32, f32) {
    let fits = first.0 + 4.0 + width <= LEFT + INNER_W;
    if fits {
        (first.0 + 4.0, 0.0)
    } else {
        (first.1 - 4.0, 1.0)
    }
}

/// The band of the hysteresis on the surface, where the frame says a
/// temperature is held (ADR-0120): from and to, cut off at the surface's
/// edges, and the edges that stand on it.
#[derive(Debug, Clone, PartialEq)]
struct HeldBand {
    left: f32,
    right: f32,
    edges: Vec<f32>,
}

fn held_band(frame: &Frame, now: Option<&Marks>, locale: &Locale) -> Option<HeldBand> {
    let held = now.and_then(|now| now.band.as_ref())?;
    let from = frame.x_of(held.from, locale);
    let to = frame.x_of(held.to, locale);
    let (least, most) = (LEFT, LEFT + INNER_W);
    Some(HeldBand {
        left: from.clamp(least, most),
        right: to.clamp(least, most),
        edges: [from, to]
            .into_iter()
            .filter(|x| (least..=most).contains(x))
            .collect(),
    })
}

/// The two lines of the operating point's label: what runs now, and under it
/// why the marks stand at a held temperature where they do - empty where there
/// is no such second line.
fn label_lines(now: &Marks, unit: &str, words: &dyn Words) -> (String, String) {
    let text = match (now.target, &now.why) {
        (None, _) => now.actual.map_or_else(String::new, |actual| {
            words.right_now(now.celsius, actual, unit)
        }),
        (Some(target), None) => words.right_now(now.celsius, target, unit),
        (Some(target), Some(why)) => {
            words.right_now_apart(now.celsius, target, now.actual, why, unit)
        }
    };
    let note = match (now.band, now.target, &now.why) {
        (Some(band), Some(_), None) => words.hysteresis_holds(band.room),
        _ => String::new(),
    };
    (text, note)
}

/// Where the operating point's guide, its marks and its label stand, in
/// user units.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Placed {
    /// The guide, at the reading.
    guide_x: f32,
    /// The two marks, at the held temperature where the frame says one.
    mark_x: f32,
    target_y: Option<f32>,
    actual_y: Option<f32>,
    /// The label: where it is anchored, at its start (0) or its end (1),
    /// and the baselines of its first line and of its second, if it has one.
    x: f32,
    anchor: f32,
    first_y: f32,
    second_y: Option<f32>,
}

/// Places the marks and the label, the label's longer line `width` user
/// units wide as measured: to the right of the marks, and mirrored where
/// that runs over the surface's edge and runs over less on the left; above
/// the marks, its lines kept on the surface.
fn placed(frame: &Frame, now: &Marks, width: f32, two_lines: bool, locale: &Locale) -> Placed {
    let op_x = frame.x_of(now.celsius, locale);
    let mark_x = frame.x_of(now.band.map_or(now.celsius, |band| band.held), locale);
    let target_y = now.target.map(|target| frame.y_of(target));
    let actual_y = now.actual.map(|actual| frame.y_of(actual));
    let op_y = target_y.or(actual_y).unwrap_or_else(|| frame.y_of(0.0));
    let over_right = mark_x + 14.0 + width - (WIDTH - 4.0);
    let over_left = 4.0 - (mark_x - 14.0 - width);
    let flip = over_right > 0.0 && over_left < over_right;
    let lines = if two_lines { LABEL_LINE } else { 0.0 };
    let label_y = (op_y - 12.0 - lines)
        .max(TOP + 10.0)
        .min(TOP + INNER_H - 4.0 - lines);
    let (x, anchor) = if flip {
        (mark_x - 14.0, 1.0)
    } else {
        (mark_x + 14.0, 0.0)
    };
    Placed {
        guide_x: op_x,
        mark_x,
        target_y,
        actual_y,
        x,
        anchor,
        first_y: label_y,
        second_y: two_lines.then_some(label_y + LABEL_LINE),
    }
}

/// The operating point's label laid out: its two lines measured, and where
/// it and the two marks stand.
struct Label {
    first: Text,
    second: Text,
    at: Placed,
}

/// The label of what runs now, measured and placed before anything is
/// drawn, so that the hint over the hatched zone can keep clear of it.
fn label_of(
    painter: &Painter,
    frame: &Frame,
    now: &Marks,
    unit: &str,
    palette: &Palette,
    locale: &Locale,
    words: &dyn Words,
) -> Label {
    let (text, note) = label_lines(now, unit, words);
    let first = frame.text(painter, &text, LABEL_SIZE, palette.ink);
    let second = frame.text(painter, &note, LABEL_SIZE, palette.ink);
    let width = first.width().max(second.width()) / frame.scale;
    let at = placed(frame, now, width, !note.is_empty(), locale);
    Label { first, second, at }
}

impl Label {
    /// What the hint over the hatched zone keeps clear of, in user units:
    /// the target's ring with its stroke, the actual's dot, and the label's
    /// box as [`Frame::caption`] measures it - from an em over its first
    /// baseline to a quarter of one under its last -, where it says
    /// anything.
    fn obstacles(&self, scale: f32) -> Vec<Rect> {
        let at = &self.at;
        let mut boxes: Vec<Rect> = [
            (at.target_y, TARGET_RADIUS + 1.0),
            (at.actual_y, ACTUAL_RADIUS),
        ]
        .into_iter()
        .filter_map(|(y, radius)| {
            y.map(|y| Rect::from_center_size(pos2(at.mark_x, y), vec2(2.0 * radius, 2.0 * radius)))
        })
        .collect();
        let wide = self.first.width().max(self.second.width()) / scale;
        if wide > 0.0 {
            let left = at.x - wide * at.anchor;
            boxes.push(Rect::from_min_max(
                pos2(left, at.first_y - LABEL_SIZE),
                pos2(
                    left + wide,
                    at.second_y.unwrap_or(at.first_y) + 0.25 * LABEL_SIZE,
                ),
            ));
        }
        boxes
    }
}

/// Where the hint over the hatched zone stands, `width` user units wide as
/// measured, its line at `floor_y` over the surface's floor at `base`
/// (decided on 2026-11-21): its baseline, and how much of the room before
/// [`HINT_END`] it may take - its whole width, or less, and then it is cut
/// short.
///
/// It ends at the right end of its line, under the line where there are 20
/// units to the floor and over it where not, as before. Where `obstacles` -
/// the operating point's marks and label - stand in its way there, it goes
/// on the other side of the line, if it may and is clear of them there.
/// Where neither side is clear, it keeps the side that leaves it the most
/// room after them, [`HINT_GAP`] past the right edge of the last one in its
/// way.
fn hint_place(floor_y: f32, base: f32, width: f32, obstacles: &[Rect]) -> (f32, f32) {
    let above = floor_y - 6.0;
    let sides = if base - floor_y >= 20.0 {
        vec![floor_y + 14.0, above]
    } else {
        vec![above]
    };
    // What a side leaves the hint at the line's end: up to the last of the
    // obstacles in its way on that side.
    let room = |baseline: f32| {
        let (top, bottom) = (baseline - NOTE_SIZE, baseline + 0.25 * NOTE_SIZE);
        obstacles
            .iter()
            .filter(|each| {
                each.min.y < bottom
                    && each.max.y > top
                    && each.min.x < HINT_END
                    && each.max.x > HINT_END - width
            })
            .map(|each| HINT_END - each.max.x - HINT_GAP)
            .fold(width, f32::min)
            .max(0.0)
    };
    let rooms: Vec<(f32, f32)> = sides.iter().map(|side| (*side, room(*side))).collect();
    rooms
        .iter()
        .find(|(_, room)| *room >= width)
        // The first of equals: the side it is drawn on otherwise.
        .or_else(|| rooms.iter().rev().max_by(|a, b| a.1.total_cmp(&b.1)))
        .copied()
        .unwrap_or((above, width))
}

/// Draws the plot at `place`'s top left across its width; says how tall it
/// came out and what it asks of the editor.
#[expect(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    reason = "the surface's layers from the back"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    place: Rect,
    plot: &Plot<'_>,
    state: &mut PlotState,
    palette: &Palette,
    locale: &Locale,
    words: &dyn Words,
    focus: &mut Focus,
    tips: &mut Tips,
) -> (f32, Vec<Edit>) {
    let mut edits = Vec::new();
    let scale = place.width() / WIDTH;
    let height = height_at(place.width());
    let (frame, high) = frame_of(plot, place.min, scale, locale);
    let (low, reach) = (frame.low, frame.reach);
    let unit = plot.axis.1;
    let painter = ui.painter().with_clip_rect(
        Rect::from_min_size(place.min, vec2(place.width(), height)).intersect(ui.clip_rect()),
    );
    let shape = plot.shape;
    let series = palette.series[0];
    let base = frame.y_of(0.0);
    let caption_y = |boundary: f32| {
        if base - boundary >= 20.0 {
            boundary + 14.0
        } else {
            boundary - 6.0
        }
    };

    // The surface: a double click on it adds a point.
    let surface = ui.interact(
        Rect::from_min_size(place.min, vec2(place.width(), height)),
        id.with("surface"),
        Sense::click(),
    );
    // An application, named by its title and how it is edited; what is
    // drawn in it is a picture, its points the sliders under it.
    let title = if plot.axis.1 == words.si_rpm() {
        words.plot_title_rpm()
    } else {
        words.plot_title()
    };
    let surface_name = if plot.editable {
        format!("{title}. {}", words.how_to_edit())
    } else {
        title.to_owned()
    };
    // Described by what runs now: the band is drawn and not
    // labelled, so the description says it as well.
    let now_said = surface_said(plot.now, plot.axis.1, words);
    let told = Told::new(egui::Role::Application)
        .named(&surface_name)
        .container();
    match &now_said {
        Some(said) => told.described(said),
        None => told,
    }
    .on(ui, &surface);

    // The operating point's label, measured and placed first: the hint over
    // the hatched zone keeps clear of it and of the marks.
    let label = plot
        .now
        .map(|now| label_of(&painter, &frame, now, unit, palette, locale, words));

    // What the hardware cannot do, hatched (`has_unreachable`).
    if has_unreachable(shape) {
        let floor_y = frame.y_of(shape.minimum);
        let zone = frame.rect(LEFT, floor_y, INNER_W, base - floor_y);
        hatch(
            &painter.with_clip_rect(zone.intersect(painter.clip_rect())),
            zone,
            &frame,
            faded(palette.line, 0.85),
        );
        frame.dashed(
            &painter,
            &[frame.at(LEFT, floor_y), frame.at(LEFT + INNER_W, floor_y)],
            1.0,
            palette.line_strong,
            4.0,
            4.0,
        );
        // Right-aligned to the line's end, clear of the marks and the label
        // (`hint_place`); cut short where they leave it no room, its whole
        // in the system's tip as the label's reason is.
        let whole = words.unreachable(shape.minimum, shape.may_stop, unit);
        let width = frame
            .text(&painter, &whole, NOTE_SIZE, palette.ink_faint)
            .width();
        let obstacles = label
            .as_ref()
            .map_or_else(Vec::new, |label| label.obstacles(scale));
        let (y, room) = hint_place(floor_y, base, width / scale, &obstacles);
        let note = Clipped::new(
            &painter,
            &whole,
            Face::Mono,
            NOTE_SIZE * scale,
            0.0,
            palette.ink_faint,
            room * scale,
        );
        frame.put(&painter, &note.text, HINT_END, y, 1.0);
        if note.cut {
            let caption = frame.caption(&note.text, HINT_END, y, 1.0, NOTE_SIZE, 0.0);
            let response = ui.interact(caption, id.with("unreachable"), Sense::hover());
            tips.show_title(ui, &response, Some(&whole), palette);
        }
    }

    // Below the stop threshold the fan does not run.
    if let Some(stop) = shape.stop.filter(|stop| *stop > 0.0 && shape.may_stop) {
        let stop_y = frame.y_of(stop);
        painter.rect_filled(
            frame.rect(LEFT, stop_y, INNER_W, base - stop_y),
            0.0,
            faded(palette.ink_faint, 0.07),
        );
        frame.dashed(
            &painter,
            &[frame.at(LEFT, stop_y), frame.at(LEFT + INNER_W, stop_y)],
            1.0,
            palette.line_strong,
            2.0,
            5.0,
        );
        let note = frame.text(
            &painter,
            &words.stops_below(stop, unit),
            NOTE_SIZE,
            palette.ink_faint,
        );
        frame.put(&painter, &note, LEFT + 6.0, caption_y(stop_y), 0.0);
    }

    // The grid and its numbers.
    for value in value_ticks(reach) {
        let y = frame.y_of(value);
        frame.line(
            &painter,
            (LEFT, y),
            (LEFT + INNER_W, y),
            Stroke::new(1.0, palette.line_soft),
        );
        let tick = frame.text(
            &painter,
            &crate::words::shared::as_written(value),
            NOTE_SIZE,
            palette.ink_faint,
        );
        frame.put(&painter, &tick, LEFT - 9.0, y + 3.5, 1.0);
    }
    for shown in temp_ticks(low, high) {
        let x = frame.x_shown(shown);
        frame.line(
            &painter,
            (x, TOP),
            (x, TOP + INNER_H),
            Stroke::new(1.0, palette.line_soft),
        );
        let tick = frame.text(
            &painter,
            &crate::words::shared::as_written(shown),
            NOTE_SIZE,
            palette.ink_faint,
        );
        frame.put(&painter, &tick, x, HEIGHT - 12.0, 0.5);
    }
    let unit_text = frame.text(&painter, unit, NOTE_SIZE, palette.ink_faint);
    frame.put(&painter, &unit_text, LEFT - 9.0, TOP - 7.0, 1.0);
    let axis = frame.text(
        &painter,
        &words.plot_temperature_axis(),
        NOTE_SIZE,
        palette.ink_faint,
    );
    frame.put(&painter, &axis, LEFT + INNER_W, HEIGHT - 1.0, 1.0);

    // An auto curve's dead band, both edges marked.
    if let Some(band) = plot.band {
        let left = frame.x_of(band.from.min(band.to), locale);
        let right = frame.x_of(band.from.max(band.to), locale);
        painter.rect_filled(
            frame.rect(left, TOP, right - left, INNER_H),
            0.0,
            faded(palette.accent, 0.08),
        );
        for x in [left, right] {
            frame.dashed(
                &painter,
                &[frame.at(x, TOP), frame.at(x, TOP + INNER_H)],
                1.0,
                palette.line_strong,
                2.0,
                5.0,
            );
        }
        let note = frame.text(&painter, band.label, NOTE_SIZE, palette.ink_faint);
        let half = note.width() / scale / 2.0;
        let middle = band_note_middle(left, right, half);
        frame.put(&painter, &note, middle, TOP + 12.0, 0.5);
    }

    // The band of the hysteresis round the held temperature (ADR-0120),
    // cut off at the surface's edges.
    if let Some(held) = held_band(&frame, plot.now, locale) {
        painter.rect_filled(
            frame.rect(held.left, TOP, held.right - held.left, INNER_H),
            0.0,
            faded(palette.accent, 0.08),
        );
        for x in held.edges {
            frame.dashed(
                &painter,
                &[frame.at(x, TOP), frame.at(x, TOP + INNER_H)],
                1.0,
                palette.line_strong,
                2.0,
                5.0,
            );
        }
    }

    // The guides an auto curve may not leave.
    for guide in plot.guides {
        let y = frame.y_of(guide.value);
        frame.dashed(
            &painter,
            &[frame.at(LEFT, y), frame.at(LEFT + INNER_W, y)],
            1.0,
            palette.line_strong,
            6.0,
            4.0,
        );
        let note = frame.text(&painter, &guide.label, NOTE_SIZE, palette.ink_faint);
        frame.put(&painter, &note, LEFT + INNER_W - 6.0, y - 5.0, 1.0);
    }

    // What was stored, dashed.
    if let Some(ghost) = plot.ghost.filter(|ghost| !ghost.is_empty()) {
        let line: Vec<Pos2> = ghost
            .iter()
            .map(|pair| frame.point(*pair, locale))
            .collect();
        frame.dashed(&painter, &line, 1.4, palette.ink_faint, 5.0, 4.0);
    }

    // What the hardware is given, and the area under it.
    let shaped: Vec<Pair> = plot
        .effective_line
        .map_or_else(|| shaped_line(plot.points, shape), <[Pair]>::to_vec);
    let on_screen: Vec<Pos2> = shaped
        .iter()
        .map(|pair| frame.point(*pair, locale))
        .collect();
    area(
        &painter,
        &on_screen,
        frame.at(0.0, base).y,
        faded(series, 0.1),
    );
    if !plot.falling.is_empty() {
        let falling: Vec<Pos2> = plot
            .falling
            .iter()
            .map(|pair| {
                let value = if plot.effective_line.is_some() {
                    pair[1]
                } else {
                    effective(pair[1], shape)
                };
                frame.point([pair[0], value], locale)
            })
            .collect();
        frame.dashed(&painter, &falling, 1.3, faded(series, 0.85), 7.0, 4.0);
    }
    if on_screen.len() > 1 {
        painter.add(Shape::line(
            on_screen.clone(),
            Stroke::new(2.4 * scale, series),
        ));
    }
    // What was set, where the hardware makes something else of it.
    let differs = plot.effective_line.map_or_else(
        || reshapes(plot.points, shape),
        |line| {
            plot.points
                .iter()
                .zip(line)
                .any(|(point, applied)| (applied[1] - point[1]).abs() > 0.5)
        },
    );
    if differs {
        let set: Vec<Pos2> = plot
            .points
            .iter()
            .map(|pair| frame.point(*pair, locale))
            .collect();
        frame.dashed(&painter, &set, 1.2, faded(series, 0.55), 3.0, 3.0);
    }

    // The start duty, where it is more than the line, with its caption.
    if let Some(start) = shape.start {
        let kicks = kicks_of(plot, &frame, locale);
        if let Some(first) = kicks.first() {
            let kick_y = frame.y_of(start);
            for (left, right) in &kicks {
                frame.dashed(
                    &painter,
                    &[frame.at(*left, kick_y), frame.at(*right, kick_y)],
                    1.6,
                    series,
                    2.0,
                    3.0,
                );
            }
            let note = frame.text(
                &painter,
                &words.starts_with(start, unit),
                NOTE_SIZE,
                palette.ink_faint,
            );
            let (x, anchor) = kick_note_at(*first, note.width() / scale);
            frame.put(&painter, &note, x, kick_y - 5.0, anchor);
            // Why it is started that high, in its tip.
            let caption = frame.caption(&note, x, kick_y - 5.0, anchor, NOTE_SIZE, 0.0);
            let response = ui.interact(caption, id.with("kick"), Sense::hover());
            tips.show_title(ui, &response, Some(&words.start_why(start, unit)), palette);
        }
    }

    // Target and actual on the reading's vertical.
    if let (Some(now), Some(label)) = (plot.now, &label) {
        let label = marks(&painter, &frame, label, palette);
        // The service's reason at length, in the label's tip.
        let response = ui.interact(label, id.with("label"), Sense::hover());
        tips.show_title(ui, &response, now.why_long.as_deref(), palette);
    }

    // The points of a graph.
    if plot.editable {
        points(
            ui, id, &painter, &frame, plot, state, &surface, palette, locale, words, focus,
            &mut edits,
        );
    }
    (height, edits)
}

/// The hatching of the zone the output cannot reach: the pattern's lines
/// at 45°, seven units apart, as much of each as the tile shows - each line
/// cut to the zone and a line's width round it, the painter's clip cutting
/// the rest, so that no line reaches past the surface: since ADR-0275 the
/// plot can stand at the window's right edge.
fn hatch(painter: &Painter, zone: Rect, frame: &Frame, ink: Color32) {
    let period = 7.0 * std::f32::consts::SQRT_2 * frame.scale;
    let width = 1.5 * frame.scale;
    // The lines `x + y = c`, measured from the surface's origin.
    let from = (zone.min.x - frame.origin.x) + (zone.min.y - frame.origin.y);
    let to = (zone.max.x - frame.origin.x) + (zone.max.y - frame.origin.y);
    let mut c = (from / period).floor() * period + 0.75 * std::f32::consts::SQRT_2 * frame.scale;
    while c <= to + period {
        if let Some(segment) = hatch_line(zone.expand(width), frame.origin, c) {
            painter.line_segment(segment, Stroke::new(width, ink));
        }
        c += period;
    }
}

/// The piece of the line `x + y = c` - measured from `origin` - that lies in
/// `room`, from its lower left end to its upper right one; none where it
/// misses it.
fn hatch_line(room: Rect, origin: Pos2, c: f32) -> Option<[Pos2; 2]> {
    let (x0, x1) = (room.min.x - origin.x, room.max.x - origin.x);
    let (y0, y1) = (room.min.y - origin.y, room.max.y - origin.y);
    let low = y0.max(c - x1);
    let high = y1.min(c - x0);
    (low < high).then(|| {
        [
            pos2(origin.x + c - high, origin.y + high),
            pos2(origin.x + c - low, origin.y + low),
        ]
    })
}

/// The area under a line down to its base, in trapezoids, since egui fills
/// convex shapes only.
fn area(painter: &Painter, line: &[Pos2], base: f32, fill: Color32) {
    let mut mesh = Mesh::default();
    for pair in line.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if b.x <= a.x {
            continue;
        }
        let at = u32::try_from(mesh.vertices.len()).unwrap_or(u32::MAX);
        mesh.colored_vertex(a, fill);
        mesh.colored_vertex(b, fill);
        mesh.colored_vertex(pos2(b.x, base), fill);
        mesh.colored_vertex(pos2(a.x, base), fill);
        mesh.add_triangle(at, at + 1, at + 2);
        mesh.add_triangle(at, at + 2, at + 3);
    }
    painter.add(Shape::mesh(mesh));
}

/// The operating point's guide, its two marks and its label, as
/// [`label_of`] laid them out; says where the label stands.
fn marks(painter: &Painter, frame: &Frame, label: &Label, palette: &Palette) -> Rect {
    let (first, second, at) = (&label.first, &label.second, &label.at);
    let mark_x = at.mark_x;
    frame.dashed(
        painter,
        &[
            frame.at(at.guide_x, TOP),
            frame.at(at.guide_x, TOP + INNER_H),
        ],
        1.0,
        faded(palette.accent, 0.45),
        3.0,
        3.0,
    );
    if let Some(y) = at.target_y {
        painter.circle_stroke(
            frame.at(mark_x, y),
            TARGET_RADIUS * frame.scale,
            // Target and actual point at a moment: `Highlight` in a
            // contrast theme, as their keys are.
            Stroke::new(2.0 * frame.scale, palette.mark(palette.accent)),
        );
    }
    if let Some(y) = at.actual_y {
        painter.circle_filled(
            frame.at(mark_x, y),
            ACTUAL_RADIUS * frame.scale,
            palette.mark(palette.accent),
        );
    }
    frame.put(painter, first, at.x, at.first_y, at.anchor);
    if let Some(y) = at.second_y {
        frame.put(painter, second, at.x, y, at.anchor);
    }
    let wide = if first.width() >= second.width() {
        first
    } else {
        second
    };
    let lines = if at.second_y.is_some() {
        LABEL_LINE
    } else {
        0.0
    };
    frame.caption(wide, at.x, at.first_y, at.anchor, LABEL_SIZE, lines)
}

/// The points of a graph, each a stop of the keyboard, pressed and dragged
/// or moved with the arrow keys.
#[expect(
    clippy::too_many_arguments,
    reason = "the surface, the points, their state and the frame's keyboard"
)]
fn points(
    ui: &Ui,
    id: Id,
    painter: &Painter,
    frame: &Frame,
    plot: &Plot<'_>,
    state: &mut PlotState,
    surface: &egui::Response,
    palette: &Palette,
    locale: &Locale,
    words: &dyn Words,
    focus: &mut Focus,
    edits: &mut Vec<Edit>,
) {
    let series = palette.series[0];
    let hovering = ui.input(|input| input.pointer.latest_pos());
    // A drag hangs on the window, not on the point: the pointer may leave the
    // surface and still carry it. The point moves where the pointer did: a
    // press held still moves
    // nothing.
    if let Some(index) = state.dragging {
        let (down, escape, moved) = ui.input(|input| {
            (
                input.pointer.primary_down(),
                input.key_pressed(Key::Escape),
                input.pointer.delta() != egui::Vec2::ZERO,
            )
        });
        if escape {
            state.dragging = None;
            edits.push(Edit::Cancel);
        } else if !down {
            state.dragging = None;
            edits.push(Edit::Settled);
        } else if moved && let Some(pos) = hovering {
            let (_, _, celsius, percent) = frame.reading(pos, locale);
            edits.push(Edit::Move {
                index,
                celsius,
                percent,
                continuing: true,
            });
        }
    }
    let wanted = state.focus_next.take();
    for (index, point) in plot.points.iter().enumerate() {
        let centre = frame.point(*point, locale);
        let hit = Rect::from_center_size(
            centre,
            vec2(2.0 * HIT * frame.scale, 2.0 * HIT * frame.scale),
        );
        let point_id = id.with(("point", index));
        let response = ui
            .interact(hit, point_id, Sense::click_and_drag())
            .on_hover_cursor(if state.dragging == Some(index) {
                CursorIcon::Grabbing
            } else {
                CursorIcon::Grab
            });
        if wanted == Some(index) {
            response.request_focus();
        }
        let focused = focus.stop(ui, &response, Ring::own());
        // A slider of its own, "Stützpunkt 2 von 5", its value the
        // temperature and the output it stands at, with a description of
        // its role and its value in words. Its top the surface's own
        // (`frame_of`).
        Told::new(egui::Role::Slider)
            .named(&words.plot_point_label(index, plot.points.len()))
            .kind(words.curve_point_role())
            .numeric(point[1].round(), 0.0, frame.reach)
            .value(&words.plot_point_value(point[0], point[1], plot.axis.1))
            .described(&words.curve_point_keys(plot.axis.1 == words.si_rpm(), BIG_STEP))
            .on(ui, &response);

        // Focus selects the point.
        if response.gained_focus() {
            edits.push(Edit::Select(index));
        }
        if response.drag_started()
            || (response.is_pointer_button_down_on()
                && state.dragging.is_none()
                && ui.input(|input| input.pointer.primary_pressed()))
        {
            // A drag is a step of its own, even on the point the keys moved.
            state.end_keys(edits);
            response.request_focus();
            edits.push(Edit::Select(index));
            state.dragging = Some(index);
        }
        if response.lost_focus() && state.key_run == Some(index) {
            state.end_keys(edits);
        }
        if focused && state.dragging.is_none() {
            nudge(ui, index, *point, plot, frame, state, locale, edits);
        }
        let chosen = plot.selected == Some(index);
        painter.circle(
            centre,
            DOT * frame.scale,
            if chosen { series } else { palette.bg_panel },
            Stroke::new(2.0 * frame.scale, series),
        );
        if focus.visible(focused) {
            painter.circle_stroke(
                centre,
                RING * frame.scale,
                Stroke::new(2.0 * frame.scale, palette.ink),
            );
        }
    }
    // A double click on the surface inside the plotting area adds a point.
    if surface.double_clicked()
        && let Some(pos) = surface.interact_pointer_pos()
    {
        let (x, y, celsius, percent) = frame.reading(pos, locale);
        if (LEFT..=LEFT + INNER_W).contains(&x) && (TOP..=TOP + INNER_H).contains(&y) {
            edits.push(Edit::Add { celsius, percent });
        }
    }
}

/// The keyboard on a point (`nudge`): the arrows move it, Shift by fives,
/// sideways in degrees of the unit shown and upwards scaled to the axis;
/// Delete takes it away, Insert adds one beside it, Escape calls the run of
/// keys off.
#[expect(
    clippy::too_many_arguments,
    reason = "the point, the surface and the run of keys"
)]
fn nudge(
    ui: &Ui,
    index: usize,
    point: Pair,
    plot: &Plot<'_>,
    frame: &Frame,
    state: &mut PlotState,
    locale: &Locale,
    edits: &mut Vec<Edit>,
) {
    let events: Vec<(Key, egui::Modifiers)> = ui.input(|input| {
        input
            .events
            .iter()
            .filter_map(|event| match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => Some((*key, *modifiers)),
                _ => None,
            })
            .collect()
    });
    for (key, modifiers) in events {
        let steps = if modifiers.shift { BIG_STEP } else { STEP };
        let sideways = locale.from_shown_delta(steps);
        let upwards = steps * (frame.reach / 100.0);
        if key == Key::Escape {
            if state.key_run.take().is_some() {
                edits.push(Edit::Cancel);
            }
            continue;
        }
        let arrow = matches!(
            key,
            Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight
        );
        if !arrow {
            state.end_keys(edits);
        }
        let moved = match key {
            Key::ArrowUp => Some((point[0], point[1] + upwards)),
            Key::ArrowDown => Some((point[0], point[1] - upwards)),
            Key::ArrowRight => Some((point[0] + sideways, point[1])),
            Key::ArrowLeft => Some((point[0] - sideways, point[1])),
            _ => None,
        };
        if let Some((celsius, percent)) = moved {
            if state.key_run != Some(index) {
                state.end_keys(edits);
                state.key_run = Some(index);
            }
            edits.push(Edit::Move {
                index,
                celsius,
                percent,
                continuing: true,
            });
        } else if matches!(key, Key::Delete | Key::Backspace) {
            edits.push(Edit::Remove(index));
            state.focus_next = Some(index.min(plot.points.len().saturating_sub(2)));
        } else if key == Key::Insert
            && let Some(spot) = point_beside(plot.points, index, locale)
        {
            edits.push(Edit::Add {
                celsius: spot.celsius,
                percent: spot.percent,
            });
            state.focus_next = Some(spot.at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line of the hatching is cut to its room - nothing of it past the
    /// room's edges -, and drawn not at all where it misses the room: the
    /// plot can stand at the window's right edge (ADR-0275).
    #[test]
    fn a_line_of_the_hatching_is_cut_to_its_room() {
        let room = Rect::from_min_max(pos2(10.0, 20.0), pos2(50.0, 40.0));
        assert_eq!(
            hatch_line(room, Pos2::ZERO, 60.0),
            Some([pos2(20.0, 40.0), pos2(40.0, 20.0)])
        );
        assert_eq!(
            hatch_line(room, Pos2::ZERO, 85.0),
            Some([pos2(45.0, 40.0), pos2(50.0, 35.0)])
        );
        assert_eq!(hatch_line(room, Pos2::ZERO, 200.0), None);
        // Measured from another origin, the same line in the same place.
        assert_eq!(
            hatch_line(room, pos2(5.0, 5.0), 50.0),
            Some([pos2(20.0, 40.0), pos2(40.0, 20.0)])
        );
    }

    /// The hint over the hatched zone ends at its line's end, under the
    /// line where there is room: whole where nothing stands in its way; over
    /// the line where the marks stand under it alone; and where they stand
    /// on both sides, cut to begin six units after the last of them, on
    /// the side that leaves it the most (decided on 2026-11-21). Without
    /// room under the line, over it, and cut there if need be.
    #[test]
    fn the_hint_keeps_clear_of_the_marks_and_the_label() {
        let (floor, base) = (250.0, 330.0);
        let below = floor + 14.0;
        let above = floor - 6.0;
        let width = 500.0;
        assert_eq!(hint_place(floor, base, width, &[]), (below, width));
        // A mark far over the line is not in its way.
        let high = Rect::from_center_size(pos2(300.0, 100.0), vec2(18.0, 18.0));
        assert_eq!(hint_place(floor, base, width, &[high]), (below, width));
        // The actual's dot under the line alone: over it, whole.
        let dot = Rect::from_center_size(pos2(300.0, floor + 12.0), vec2(9.0, 9.0));
        assert_eq!(hint_place(floor, base, width, &[dot]), (above, width));
        // The target's ring on the line reaches both sides: under it, cut
        // after the ring - and after the dot, which ends at the same place.
        let ring = Rect::from_center_size(pos2(300.0, floor), vec2(18.0, 18.0));
        let (y, room) = hint_place(floor, base, width, &[ring, dot]);
        assert_eq!(y, below);
        assert!((room - (HINT_END - ring.max.x - HINT_GAP)).abs() < 1e-3);
        // The label over the ring takes more of the side over the line:
        // under it still.
        let label = Rect::from_min_max(pos2(316.0, floor - 37.0), pos2(600.0, floor - 9.0));
        assert_eq!(hint_place(floor, base, width, &[ring, label]).0, below);
        // Without room under the line, over it, cut after the label.
        let (y, room) = hint_place(floor, floor + 10.0, width, &[ring, label]);
        assert_eq!(y, above);
        assert!((room - (HINT_END - label.max.x - HINT_GAP)).abs() < 1e-3);
        // Never less than nothing.
        let wide = Rect::from_min_max(pos2(0.0, 0.0), pos2(WIDTH, HEIGHT));
        assert_eq!(hint_place(floor, base, width, &[wide]).1, 0.0);
    }

    /// A hundred in twenties, two thousand in
    /// five hundreds, the temperatures in tens from the first multiple.
    #[test]
    fn the_grid_is_of_readable_steps() {
        assert_eq!(value_ticks(100.0), vec![0.0, 20.0, 40.0, 60.0, 80.0, 100.0]);
        assert_eq!(
            value_ticks(2000.0),
            vec![0.0, 500.0, 1000.0, 1500.0, 2000.0]
        );
        assert_eq!(value_ticks(1900.0), vec![0.0, 500.0, 1000.0, 1500.0]);
        assert_eq!(
            temp_ticks(15.0, 95.0),
            vec![20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0]
        );
    }

    /// Whatever either axis is handed, its grid ends, and holds at most
    /// `MOST_TICKS` lines - none for what is not a number. The whole range a
    /// point may be put at, in °F, still has every line.
    #[test]
    fn the_grid_ends_whatever_it_is_handed() {
        assert_eq!(temp_ticks(-1e6, 1e6).len(), MOST_TICKS);
        // Past 1e17 a step of ten moves nothing: a grid that never ended.
        assert!(temp_ticks(1e18, 2e18).len() <= MOST_TICKS);
        assert_eq!(temp_ticks(-1e18, 1e18).len(), MOST_TICKS);
        assert_eq!(temp_ticks(0.0, f64::INFINITY), Vec::<f64>::new());
        assert_eq!(temp_ticks(f64::NEG_INFINITY, 95.0), Vec::<f64>::new());
        assert_eq!(temp_ticks(f64::NAN, 95.0), Vec::<f64>::new());
        assert_eq!(temp_ticks(20.0, f64::NAN), Vec::<f64>::new());
        assert_eq!(temp_ticks(-58.0, 392.0).len(), 45);

        assert_eq!(value_ticks(f64::INFINITY), Vec::<f64>::new());
        assert_eq!(value_ticks(f64::NAN), Vec::<f64>::new());
        assert_eq!(value_ticks(0.0), Vec::<f64>::new());
        assert_eq!(value_ticks(-100.0), Vec::<f64>::new());
        let large = value_ticks(1e18);
        assert!((5..=6).contains(&large.len()), "{large:?}");
        assert!(value_ticks(f64::MAX).len() <= MOST_TICKS);
    }

    /// The surface keeps the proportions of the design: 411 px wide, 205.5
    /// high, as measured at 1240 px.
    #[test]
    fn the_surface_keeps_its_proportions() {
        assert!((height_at(411.0) - 205.5).abs() < 1e-3);
    }

    /// The step a key moves a point by, and the run it makes, end with the
    /// point losing the keyboard.
    #[test]
    fn a_run_of_keys_ends_once() {
        let mut state = PlotState {
            key_run: Some(1),
            ..PlotState::default()
        };
        let mut edits = Vec::new();
        state.end_keys(&mut edits);
        state.end_keys(&mut edits);
        assert_eq!(edits, vec![Edit::Settled]);
    }

    /// The plot of the three points
    /// 30 °C/20 %, 50 °C/50 % and 70 °C/100 %, nothing shaping them, drawn
    /// alone at the size of its view box - a unit a point - with somewhere
    /// for everything it reports to go (`a_plot`).
    mod mounted {
        use egui::accesskit::Role;
        use egui::epaint::{CircleShape, ClippedShape};
        use egui::{Context, Event, Modifiers, PointerButton, RawInput};
        use egui_kittest::kittest::{AccessKitNode, State as Tree};

        use super::*;
        use crate::curves::shape::nothing;
        use crate::look;
        use crate::pages::curve_editor::workbench::Band;
        use crate::words::Speech;

        const POINTS: [Pair; 3] = [[30.0, 20.0], [50.0, 50.0], [70.0, 100.0]];

        fn speech() -> Speech {
            Speech::new(Locale::restore(None, None, "de-DE"))
        }

        fn locale() -> Locale {
            *speech().locale()
        }

        /// The plot as the cases hand it over.
        fn a_plot<'a>(
            points: &'a [Pair],
            shape: &'a Shaping,
            now: Option<&'a Marks>,
            selected: Option<usize>,
            editable: bool,
        ) -> Plot<'a> {
            Plot {
                points,
                ghost: None,
                falling: &[],
                guides: &[],
                band: None,
                shape,
                axis: (100.0, "%"),
                effective_line: None,
                now,
                selected,
                editable,
            }
        }

        /// The surface's coordinates for a plot, a unit a point.
        fn frame(plot: &Plot<'_>) -> (Frame, f64) {
            frame_of(plot, Pos2::ZERO, 1.0, &locale())
        }

        /// Where a temperature stands along the axis of 20 to 95 °C: 682
        /// units from 52.
        fn x_of(celsius: f64) -> f32 {
            #[expect(clippy::cast_possible_truncation, reason = "a place on a surface")]
            let x = (52.0 + (celsius - 20.0) * 682.0 / 75.0) as f32;
            x
        }

        fn close(a: f32, b: f32) -> bool {
            (a - b).abs() < 1e-3
        }

        fn marks(celsius: f64, target: Option<f64>, actual: Option<f64>) -> Marks {
            Marks {
                celsius,
                target,
                actual,
                why: None,
                why_long: None,
                band: None,
            }
        }

        /// The curve holds 50 °C with 3 K either way; the sensor reads
        /// 51.5 °C (`HELD`).
        fn held() -> Marks {
            Marks {
                band: Some(Band {
                    held: 50.0,
                    from: 47.0,
                    to: 53.0,
                    room: 1.5,
                }),
                ..marks(51.5, Some(50.0), Some(50.0))
            }
        }

        /// The label placed as the plot places it, its longer line
        /// `advance` units a character, as if every character were set so
        /// wide.
        fn placed_at(now: &Marks, advance: f32) -> (Placed, String, String) {
            let speech = speech();
            let shape = nothing();
            let plot = a_plot(&POINTS, &shape, Some(now), None, false);
            let (text, note) = label_lines(now, SI, &*speech);
            #[expect(clippy::cast_precision_loss, reason = "a few characters")]
            let longest = text.chars().count().max(note.chars().count()) as f32;
            let at = placed(
                &frame(&plot).0,
                now,
                longest * advance,
                !note.is_empty(),
                &locale(),
            );
            (at, text, note)
        }

        const SI: &str = "%";

        /// The widths of one character of the label, in user units, at
        /// 11 px: the first face of the stack, and the widest it names.
        const CASCADIA_MONO: f32 = 6.4453;
        const COURIER_NEW: f32 = 6.6011;

        // target and actual

        #[test]
        fn draws_the_target_hollow_and_the_actual_filled_apart_where_they_part() {
            let speech = speech();
            let now = Marks {
                why: Some("Notfall".to_owned()),
                ..marks(50.0, Some(50.0), Some(100.0))
            };
            let (at, text, _) = placed_at(&now, COURIER_NEW);
            // On one vertical, at their own duties: 50 % is 181, 100 % is 16.
            assert!(close(at.target_y.expect("a target"), 181.0), "{at:?}");
            assert!(close(at.actual_y.expect("an actual"), 16.0), "{at:?}");
            assert_eq!(
                text,
                speech.right_now_apart(50.0, 50.0, Some(100.0), "Notfall", SI)
            );
        }

        #[test]
        fn draws_the_actual_alone_where_a_curve_has_no_target() {
            let speech = speech();
            let now = marks(50.0, None, Some(60.0));
            let (at, text, _) = placed_at(&now, COURIER_NEW);
            assert_eq!(at.target_y, None);
            assert!(at.actual_y.is_some());
            assert_eq!(text, speech.right_now(50.0, 60.0, SI));
            assert!(surface_said(Some(&now), SI, &*speech).is_some_and(|said| {
                said.contains(&speech.now_said(50.0, None, Some(60.0), None, SI))
            }));
        }

        #[test]
        fn draws_no_band_while_no_temperature_is_held() {
            let shape = nothing();
            let now = marks(50.0, Some(50.0), Some(50.0));
            let plot = a_plot(&POINTS, &shape, Some(&now), None, false);
            assert_eq!(held_band(&frame(&plot).0, plot.now, &locale()), None);
            // Guide and marks on the one vertical of the reading, as before.
            let (at, _, _) = placed_at(&now, COURIER_NEW);
            assert_eq!(at.guide_x, at.mark_x);
        }

        // the band of the hysteresis (ADR-0120)

        #[test]
        fn spans_twice_the_hysteresis_around_the_held_temperature_over_the_whole_height() {
            let shape = nothing();
            let now = held();
            let plot = a_plot(&POINTS, &shape, Some(&now), None, false);
            let band = held_band(&frame(&plot).0, plot.now, &locale()).expect("a band");
            assert!(close(band.left, x_of(47.0)), "{band:?}");
            assert!(
                close(band.right - band.left, 6.0 * 682.0 / 75.0),
                "{band:?}"
            );
            // Over the whole height of the surface: from 16, 330 high.
            assert_eq!((TOP, INNER_H), (16.0, 330.0));
        }

        #[test]
        fn puts_both_marks_at_the_held_temperature_and_leaves_the_guide_at_the_reading() {
            let (at, _, _) = placed_at(&held(), COURIER_NEW);
            assert!(close(at.mark_x, x_of(50.0)), "{at:?}");
            assert_eq!(at.target_y, at.actual_y);
            assert!(close(at.guide_x, x_of(51.5)), "{at:?}");
        }

        #[test]
        fn names_hysteresis_alone_with_how_far_the_reading_may_still_move() {
            let speech = speech();
            let (at, text, note) = placed_at(&held(), COURIER_NEW);
            // Two lines: the number as ever, and under it why it is not the
            // reading's.
            assert_eq!(text, speech.right_now(51.5, 50.0, SI));
            assert_eq!(note, speech.hysteresis_holds(1.5));
            assert_eq!(note, "Hysterese, noch 1,5 K bis zur Reaktion");
            assert!(!text.contains("Rampe") && !note.contains("Rampe"));
            // Under the first line, at its left edge.
            assert!(
                at.second_y.is_some_and(|second| second > at.first_y),
                "{at:?}"
            );
        }

        #[test]
        fn keeps_both_lines_of_the_label_on_the_surface_above_the_marks_where_there_is_room() {
            let lines = |now: &Marks| {
                let (at, _, _) = placed_at(now, COURIER_NEW);
                (at.first_y, at.second_y.expect("a second line"))
            };
            // 50 % is at 181: both lines above it.
            assert!(lines(&held()).1 < 181.0);
            // A duty of nought puts the marks on the baseline, at 346.
            let nought = Marks {
                target: Some(0.0),
                actual: Some(0.0),
                ..held()
            };
            assert!(lines(&nought).1 <= 346.0);
            // At the top of the axis, at 16, the first line still has its
            // height.
            let top = Marks {
                target: Some(100.0),
                actual: Some(100.0),
                ..held()
            };
            assert!(lines(&top).0 >= 26.0);
        }

        #[test]
        fn puts_the_label_on_the_side_of_the_marks_it_has_room_on_by_its_longer_line() {
            // Held at 80 °C: the second line would run off the right edge.
            let now = Marks {
                celsius: 81.5,
                band: Some(Band {
                    held: 80.0,
                    from: 77.0,
                    to: 83.0,
                    room: 1.5,
                }),
                ..held()
            };
            let (at, _, _) = placed_at(&now, COURIER_NEW);
            assert_eq!(at.anchor, 1.0);
            assert!(close(at.x, x_of(80.0) - 14.0), "{at:?}");
        }

        #[test]
        fn says_the_band_where_the_surface_is_described() {
            let speech = speech();
            let said = surface_said(Some(&held()), SI, &*speech).expect("a description");
            assert_eq!(
                said,
                format!(
                    "{} {}",
                    speech.now_said(51.5, Some(50.0), Some(50.0), None, SI),
                    speech.band_said(50.0, 47.0, 53.0, 1.5)
                )
            );
            assert!(
                said.contains("Die Kurve hält 50 °C; ihr Hystereseband reicht von 47 °C bis 53 °C"),
                "{said}"
            );
        }

        #[test]
        fn says_both_causes_where_the_output_still_gets_something_else() {
            let speech = speech();
            let now = Marks {
                actual: Some(80.0),
                why: Some(speech.actual_held_and_ramps().to_owned()),
                ..held()
            };
            let (at, text, note) = placed_at(&now, COURIER_NEW);
            assert_eq!(
                text,
                speech.right_now_apart(51.5, 50.0, Some(80.0), speech.actual_held_and_ramps(), SI)
            );
            assert_eq!(note, "");
            // Still one vertical, at the held temperature.
            assert!(close(at.mark_x, x_of(50.0)), "{at:?}");
        }

        #[test]
        fn cuts_the_band_off_at_the_edge_of_the_surface_and_draws_no_edge_there() {
            // Held at 21 °C with 3 K: the band would begin at 18 °C, left of
            // the axis.
            let shape = nothing();
            let now = Marks {
                celsius: 22.0,
                band: Some(Band {
                    held: 21.0,
                    from: 18.0,
                    to: 24.0,
                    room: 2.0,
                }),
                ..held()
            };
            let plot = a_plot(&POINTS, &shape, Some(&now), None, false);
            let (frame, high) = frame(&plot);
            let band = held_band(&frame, plot.now, &locale()).expect("a band");
            assert_eq!(band.left, 52.0);
            assert!(
                close(band.right - band.left, 4.0 * 682.0 / 75.0),
                "{band:?}"
            );
            // One edge of the two: the warm one, on the surface.
            assert_eq!(band.edges.len(), 1);
            assert!(close(band.edges[0], x_of(24.0)), "{band:?}");
            // The axis did not grow for the band: it still begins at 20 °C.
            let ticks = temp_ticks(frame.low, high);
            assert!(ticks.contains(&20.0) && !ticks.contains(&10.0), "{ticks:?}");
        }

        #[test]
        fn grows_the_axis_for_a_held_temperature_off_it_as_for_a_reading() {
            let now = Marks {
                celsius: 96.0,
                band: Some(Band {
                    held: 98.0,
                    from: 95.0,
                    to: 101.0,
                    room: 1.0,
                }),
                ..held()
            };
            let (at, _, _) = placed_at(&now, COURIER_NEW);
            // Rounded out to the next five: the axis ends at 100 °C.
            assert!(close(at.mark_x, 52.0 + 78.0 / 80.0 * 682.0), "{at:?}");
        }

        /// A reading of a sensor gone wrong grows the axis no further than a
        /// point may be put, -50 to 200 °C, in °F as well; one that is no
        /// number grows nothing. An infinite value axis is none.
        #[test]
        fn grows_the_axis_no_further_than_a_point_may_be_put() {
            let shape = nothing();
            let span = |celsius: f64, locale: &Locale| {
                let now = marks(celsius, Some(40.0), None);
                degrees(&a_plot(&POINTS, &shape, Some(&now), None, false), locale)
            };
            assert_eq!(span(1e18, &locale()), (20.0, 200.0));
            assert_eq!(span(f64::INFINITY, &locale()), (20.0, 200.0));
            assert_eq!(span(-1e18, &locale()), (-50.0, 95.0));
            assert_eq!(span(f64::NEG_INFINITY, &locale()), (-50.0, 95.0));
            assert_eq!(span(f64::NAN, &locale()), (20.0, 95.0));
            let fahrenheit = Locale::restore(Some("de"), Some("fahrenheit"), "de-DE");
            assert_eq!(span(1e18, &fahrenheit), (68.0, 395.0));

            let mut endless = a_plot(&POINTS, &shape, None, None, false);
            endless.axis = (f64::INFINITY, "%");
            assert_eq!(frame(&endless).0.reach, 100.0);
        }

        // the effective line as it is drawn

        #[test]
        fn draws_no_start_duty_where_none_is_set() {
            let shape = nothing();
            let plot = a_plot(&POINTS, &shape, None, None, true);
            assert_eq!(kicks_of(&plot, &frame(&plot).0, &locale()), Vec::new());
        }

        // the place of a label, by its measured width

        /// The curve holds a temperature with 4 K either way; the sensor
        /// reads 2 K over it.
        fn holding(held: f64) -> Marks {
            Marks {
                band: Some(Band {
                    held,
                    from: held - 4.0,
                    to: held + 4.0,
                    room: 2.0,
                }),
                ..marks(held + 2.0, Some(55.0), Some(55.0))
            }
        }

        #[test]
        fn mirrors_the_operating_point_s_label_where_its_measured_width_no_longer_fits() {
            // "Hysterese, noch 2 K bis zur Reaktion": 36 characters, 232.0
            // units in Cascadia Mono. To the right of the marks it begins 14
            // units after them and may end at 756.
            assert_eq!(speech().hysteresis_holds(2.0).chars().count(), 36);
            // 70 °C stands at 506.7: 506.7 + 14 + 232.0 = 752.7, which fits.
            let (fits, _, _) = placed_at(&holding(70.0), CASCADIA_MONO);
            assert_eq!(fits.anchor, 0.0);
            assert!(close(fits.x, x_of(70.0) + 14.0), "{fits:?}");
            // 71 °C stands at 515.8: 761.8, which does not. Both lines go
            // over: the second is put at the first's place and anchor.
            let (over, _, _) = placed_at(&holding(71.0), CASCADIA_MONO);
            assert_eq!(over.anchor, 1.0);
            assert!(close(over.x, x_of(71.0) - 14.0), "{over:?}");
            assert!(over.second_y.is_some());
        }

        /// The half of "mirrors sooner in a wider face, and goes by the
        /// widest where nothing measures" that a measurement holds: egui
        /// measures every text, so there is no reckoning without one.
        #[test]
        fn mirrors_sooner_in_a_wider_face() {
            // Courier New, the widest the stack names: 36 characters are
            // 237.6 units, and 506.7 + 14 + 237.6 = 758.3 no longer fits at
            // 70 °C.
            assert_eq!(placed_at(&holding(70.0), COURIER_NEW).0.anchor, 1.0);
            assert_eq!(placed_at(&holding(69.0), COURIER_NEW).0.anchor, 0.0);
        }

        #[test]
        fn stands_on_the_side_that_cuts_off_less_where_a_label_has_room_on_neither() {
            // The one-line labels that say why the output gets something
            // else are long: this one is 64 characters, 412.5 units in
            // Cascadia Mono.
            let speech = speech();
            let line = speech.right_now_apart(55.0, 40.0, Some(47.0), speech.actual_lags(), SI);
            assert_eq!(line.chars().count(), 64, "{line}");
            let at = |celsius: f64| {
                let now = Marks {
                    why: Some(speech.actual_lags().to_owned()),
                    ..marks(celsius, Some(40.0), Some(47.0))
                };
                placed_at(&now, CASCADIA_MONO).0.anchor
            };
            // Room on the right: 279.3 + 14 + 412.5 = 705.8.
            assert_eq!(at(45.0), 0.0);
            // None on either side at 55 °C, and less lost on the right.
            assert_eq!(at(55.0), 0.0);
            assert_eq!(at(52.0), 0.0);
            // Marks right of the middle: less lost on the left.
            assert_eq!(at(57.0), 1.0);
            // And room on the left from 61.2 °C.
            assert_eq!(at(62.0), 1.0);
        }

        #[test]
        fn ends_the_caption_of_the_start_duty_at_its_line_where_its_measured_width_does_not_fit() {
            // Points at 82.04 °C/0 % and 92.04 °C/100 %, stop at 25 %, start
            // at 45 %: the start line begins at 84.54 °C, which is 638.9, and
            // the caption may end at 734 - the right edge of the surface.
            let speech = speech();
            let shape = Shaping {
                stop: Some(25.0),
                start: Some(45.0),
                ..nothing()
            };
            let points = [[82.04, 0.0], [92.04, 100.0]];
            let plot = a_plot(&points, &shape, None, None, false);
            let kicks = kicks_of(&plot, &frame(&plot).0, &locale());
            let first = *kicks.first().expect("a start line");
            assert!((first.0 - 638.9).abs() < 0.05, "{first:?}");
            assert_eq!(speech.starts_with(45.0, SI).chars().count(), 15);
            // Fifteen characters at 6.15 units, the caption's size in
            // Cascadia Mono: 638.9 + 4 + 92.3 = 735.2, a unit too far.
            assert_eq!(kick_note_at(first, 15.0 * 6.1523).1, 1.0);
            // At six units: 732.9, which fits.
            assert_eq!(kick_note_at(first, 15.0 * 6.0).1, 0.0);
        }

        #[test]
        fn keeps_the_caption_of_a_band_on_the_surface_by_its_measured_half() {
            // A band at the warm end of the axis, and a caption of twenty
            // characters: its middle may stand no nearer the right edge of
            // the surface (734) than half its width.
            let (left, right) = (x_of(92.0), x_of(95.0));
            assert!(close(
                band_note_middle(left, right, 20.0 * 7.0 / 2.0),
                734.0 - 70.0
            ));
            assert!(close(
                band_note_middle(left, right, 20.0 * 6.0 / 2.0),
                734.0 - 60.0
            ));
        }

        #[test]
        #[expect(
            clippy::float_cmp_const,
            reason = "the plot's sizes are the same literals as the look's, and the test holds them equal exactly"
        )]
        fn reckons_with_the_sizes_the_labels_are_set_at() {
            assert_eq!(LABEL_SIZE, look::size::SMALL);
            assert_eq!(NOTE_SIZE, look::size::CAPS);
        }

        /// The plot drawn alone, frame by frame, on egui's own input, with
        /// the window's keyboard round it (`Focus`), a screen reader asking,
        /// and what it reported kept.
        struct Bench {
            ctx: Context,
            state: PlotState,
            focus: Focus,
            tips: Tips,
            /// The words the plot is drawn in.
            speech: Speech,
            time: f64,
            edits: Vec<Edit>,
            shapes: Vec<ClippedShape>,
            tree: Option<Tree>,
        }

        fn plot_id() -> Id {
            Id::NULL.with("plot")
        }

        fn point_id(index: usize) -> Id {
            plot_id().with(("point", index))
        }

        fn key_event(key: Key, modifiers: Modifiers, pressed: bool) -> Event {
            Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }
        }

        fn button(at: Pos2, pressed: bool) -> Event {
            Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }
        }

        impl Bench {
            fn new() -> Self {
                let ctx = crate::charts::testing::context();
                ctx.enable_accesskit();
                Self {
                    ctx,
                    state: PlotState::default(),
                    focus: Focus::default(),
                    tips: Tips::default(),
                    speech: speech(),
                    time: 0.0,
                    edits: Vec::new(),
                    shapes: Vec::new(),
                    tree: None,
                }
            }

            fn frame(&mut self, plot: &Plot<'_>, events: Vec<Event>) {
                self.time += 0.05;
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 420.0))),
                    time: Some(self.time),
                    events,
                    ..RawInput::default()
                };
                let speech = self.speech;
                let locale = *speech.locale();
                let (state, focus, tips, edits) = (
                    &mut self.state,
                    &mut self.focus,
                    &mut self.tips,
                    &mut self.edits,
                );
                let mut output = self.ctx.run_ui(input, |ui| {
                    crate::shell::access::begin(ui.ctx());
                    focus.begin(ui);
                    let place = Rect::from_min_size(Pos2::ZERO, vec2(WIDTH, HEIGHT));
                    let (_, made) = show(
                        ui,
                        plot_id(),
                        place,
                        plot,
                        state,
                        &look::DARK,
                        &locale,
                        &*speech,
                        focus,
                        tips,
                    );
                    edits.extend(made);
                    focus.end(ui, &look::DARK);
                    crate::shell::access::finish(ui.ctx());
                });
                output.textures_delta.clear();
                if let Some(update) = output.platform_output.accesskit_update.take() {
                    match &mut self.tree {
                        Some(tree) => tree.update(update),
                        None => self.tree = Some(Tree::new(update)),
                    }
                }
                self.shapes = output.shapes;
            }

            /// A key pressed and let go of, a frame each.
            fn key(&mut self, plot: &Plot<'_>, key: Key) {
                self.frame(plot, vec![key_event(key, Modifiers::NONE, true)]);
                self.frame(plot, vec![key_event(key, Modifiers::NONE, false)]);
            }

            /// The keyboard handed to a point, as a script focuses it.
            fn focus_point(&mut self, plot: &Plot<'_>, index: usize) {
                self.ctx
                    .memory_mut(|memory| memory.request_focus(point_id(index)));
                self.frame(plot, Vec::new());
            }

            /// The keyboard taken off a point (`blur`).
            fn blur(&mut self, plot: &Plot<'_>, index: usize) {
                self.ctx
                    .memory_mut(|memory| memory.surrender_focus(point_id(index)));
                self.frame(plot, Vec::new());
            }

            /// The primary button pressed on a point, and held.
            fn grab(&mut self, plot: &Plot<'_>, index: usize) {
                let at = frame(plot).0.point(plot.points[index], &locale());
                self.frame(plot, vec![Event::PointerMoved(at)]);
                self.frame(plot, vec![button(at, true)]);
            }

            fn moved(&self) -> Vec<bool> {
                self.edits
                    .iter()
                    .filter_map(|edit| match edit {
                        Edit::Move { continuing, .. } => Some(*continuing),
                        _ => None,
                    })
                    .collect()
            }

            fn count(&self, wanted: Edit) -> usize {
                self.edits.iter().filter(|edit| **edit == wanted).count()
            }

            /// The circles painted of this radius, in the order painted.
            fn circles(&self, radius: f32) -> Vec<CircleShape> {
                self.shapes
                    .iter()
                    .filter_map(|clipped| match &clipped.shape {
                        Shape::Circle(circle) if close(circle.radius, radius) => Some(*circle),
                        _ => None,
                    })
                    .collect()
            }

            /// The points as a screen reader is told them: their role, how
            /// that role is said, and their description.
            fn sliders(&self) -> Vec<(Option<String>, Option<String>)> {
                fn walk(
                    node: &AccessKitNode<'_>,
                    into: &mut Vec<(Option<String>, Option<String>)>,
                ) {
                    for child in node.children() {
                        if child.role() == Role::Slider {
                            into.push((
                                child.data().role_description().map(str::to_owned),
                                child.description(),
                            ));
                        }
                        walk(&child, into);
                    }
                }
                let mut sliders = Vec::new();
                if let Some(tree) = &self.tree {
                    walk(&tree.root(), &mut sliders);
                }
                sliders
            }
        }

        // the points of the plot

        #[test]
        fn gives_every_point_a_focus_ring_of_its_own_apart_from_the_dot() {
            // Three units clear of the dot, which is five: a mark of
            // its own rather than a thicker edge, drawn only on focus.
            assert_eq!((DOT, RING), (5.0, 8.0));
            let shape = nothing();
            let plot = a_plot(&POINTS, &shape, None, None, true);
            let mut bench = Bench::new();
            bench.frame(&plot, Vec::new());
            bench.frame(&plot, Vec::new());
            assert_eq!(bench.circles(DOT).len(), 3);
            assert_eq!(bench.circles(RING).len(), 0);
            bench.key(&plot, Key::Tab);
            let rings = bench.circles(RING);
            assert_eq!(rings.len(), 1);
            let first = frame(&plot).0.point(POINTS[0], &locale());
            assert!(rings[0].center.distance(first) < 1e-3, "{rings:?}");
        }

        #[test]
        fn marks_the_selected_point_as_selected_and_no_other() {
            let shape = nothing();
            let plot = a_plot(&POINTS, &shape, None, Some(1), true);
            let mut bench = Bench::new();
            bench.frame(&plot, Vec::new());
            let filled: Vec<bool> = bench
                .circles(DOT)
                .iter()
                .map(|dot| dot.fill == look::DARK.series[0])
                .collect();
            assert_eq!(filled, [false, true, false]);
        }

        #[test]
        fn adds_a_point_beside_the_focused_one_on_insert() {
            let shape = nothing();
            let plot = a_plot(&POINTS, &shape, None, None, true);
            let mut bench = Bench::new();
            bench.frame(&plot, Vec::new());
            bench.focus_point(&plot, 1);
            bench.key(&plot, Key::Insert);
            // On the line between 50 °C/50 % and 70 °C/100 %.
            let added: Vec<Edit> = bench
                .edits
                .iter()
                .copied()
                .filter(|edit| matches!(edit, Edit::Add { .. }))
                .collect();
            assert_eq!(
                added,
                [Edit::Add {
                    celsius: 60.0,
                    percent: 75.0
                }]
            );
        }

        #[test]
        fn calls_a_drag_off_on_escape_and_lets_go_of_the_point() {
            let shape = nothing();
            let plot = a_plot(&POINTS, &shape, None, None, true);
            let mut bench = Bench::new();
            bench.frame(&plot, Vec::new());
            bench.grab(&plot, 0);
            bench.frame(&plot, Vec::new());
            bench.key(&plot, Key::Escape);
            assert_eq!(bench.count(Edit::Cancel), 1);
            // The gesture is over: letting go afterwards closes no run.
            let at = frame(&plot).0.point(POINTS[0], &locale());
            bench.frame(&plot, vec![button(at, false)]);
            bench.frame(&plot, Vec::new());
            assert_eq!(bench.count(Edit::Settled), 0);
            assert_eq!(bench.moved(), Vec::<bool>::new());
        }

        #[test]
        fn calls_nothing_off_on_escape_without_a_drag() {
            let shape = nothing();
            let plot = a_plot(&POINTS, &shape, None, None, true);
            let mut bench = Bench::new();
            bench.frame(&plot, Vec::new());
            bench.key(&plot, Key::Escape);
            assert_eq!(bench.count(Edit::Cancel), 0);
        }

        // a run of arrow keys

        #[test]
        fn reports_every_arrow_key_as_part_of_a_run_and_closes_it_once_on_blur() {
            let shape = nothing();
            let plot = a_plot(&POINTS, &shape, None, None, true);
            let mut bench = Bench::new();
            bench.frame(&plot, Vec::new());
            bench.focus_point(&plot, 0);
            for key in [Key::ArrowUp, Key::ArrowRight, Key::ArrowDown] {
                bench.key(&plot, key);
            }
            assert_eq!(bench.moved(), [true, true, true]);
            assert_eq!(bench.count(Edit::Settled), 0);
            bench.blur(&plot, 0);
            bench.blur(&plot, 0);
            assert_eq!(bench.count(Edit::Settled), 1);
        }

        #[test]
        fn closes_the_run_when_another_point_s_key_is_pressed() {
            let shape = nothing();
            let plot = a_plot(&POINTS, &shape, None, None, true);
            let mut bench = Bench::new();
            bench.frame(&plot, Vec::new());
            bench.focus_point(&plot, 0);
            bench.key(&plot, Key::ArrowUp);
            bench.focus_point(&plot, 1);
            bench.key(&plot, Key::ArrowUp);
            assert_eq!(bench.count(Edit::Settled), 1);
        }

        /// A modifier pressed alone is no key of egui's own: it comes as
        /// the modifiers changing, as egui-winit reports Shift.
        #[test]
        fn closes_the_run_on_any_other_key_and_not_on_a_modifier() {
            let shape = nothing();
            let plot = a_plot(&POINTS, &shape, None, None, true);
            let mut bench = Bench::new();
            bench.frame(&plot, Vec::new());
            bench.focus_point(&plot, 0);
            bench.key(&plot, Key::ArrowUp);
            let shift = Modifiers {
                shift: true,
                ..Modifiers::NONE
            };
            bench.frame(&plot, vec![Event::ModifiersChanged(shift)]);
            bench.frame(&plot, vec![Event::ModifiersChanged(Modifiers::NONE)]);
            assert_eq!(bench.count(Edit::Settled), 0);
            bench.key(&plot, Key::Tab);
            assert_eq!(bench.count(Edit::Settled), 1);
        }

        #[test]
        fn calls_the_run_off_on_escape_and_escape_after_it_calls_nothing() {
            let shape = nothing();
            let plot = a_plot(&POINTS, &shape, None, None, true);
            let mut bench = Bench::new();
            bench.frame(&plot, Vec::new());
            bench.focus_point(&plot, 0);
            bench.key(&plot, Key::ArrowUp);
            bench.key(&plot, Key::ArrowUp);
            bench.key(&plot, Key::Escape);
            assert_eq!(bench.count(Edit::Cancel), 1);
            assert_eq!(bench.count(Edit::Settled), 0);

            bench.key(&plot, Key::Escape);
            bench.blur(&plot, 0);
            assert_eq!(bench.count(Edit::Cancel), 1);
            assert_eq!(bench.count(Edit::Settled), 0);
        }

        #[test]
        fn closes_the_run_before_a_drag_on_the_same_point_begins() {
            let shape = nothing();
            let plot = a_plot(&POINTS, &shape, None, None, true);
            let mut bench = Bench::new();
            bench.frame(&plot, Vec::new());
            bench.focus_point(&plot, 0);
            bench.key(&plot, Key::ArrowUp);
            bench.grab(&plot, 0);
            assert_eq!(bench.count(Edit::Settled), 1);
        }

        // what a point says about itself

        #[test]
        fn is_a_support_point_and_not_a_plain_slider() {
            let speech = speech();
            let shape = nothing();
            let plot = a_plot(&POINTS, &shape, None, None, true);
            let mut bench = Bench::new();
            bench.frame(&plot, Vec::new());
            bench.frame(&plot, Vec::new());
            let sliders = bench.sliders();
            assert_eq!(sliders.len(), 3);
            for (kind, _) in sliders {
                assert_eq!(kind.as_deref(), Some(speech.curve_point_role()));
            }
        }

        #[test]
        fn names_the_keys_that_move_it_both_axes_and_the_two_that_add_and_remove() {
            // The value of the slider is the duty; that Left and Right
            // change the temperature has to be said, because the role says
            // otherwise.
            let speech = speech();
            let shape = nothing();
            let plot = a_plot(&POINTS, &shape, None, None, true);
            let mut bench = Bench::new();
            bench.frame(&plot, Vec::new());
            bench.frame(&plot, Vec::new());
            let keys = bench.sliders()[0].1.clone().expect("a description");
            assert_eq!(keys, speech.curve_point_keys(false, 5.0));
            for part in ["←/→: Temperatur", "Einfg", "Entf"] {
                assert!(keys.contains(part), "{keys}");
            }
        }

        // the graph in °F (ADR-0115)

        fn fahrenheit() -> Locale {
            Locale::restore(Some("de"), Some("fahrenheit"), "de-DE")
        }

        impl Bench {
            /// The same, in German in °F.
            fn in_fahrenheit() -> Self {
                Self {
                    speech: Speech::new(fahrenheit()),
                    ..Self::new()
                }
            }

            /// Every text the last frame painted.
            fn texts(&self) -> Vec<String> {
                crate::charts::testing::texts(&self.shapes)
                    .into_iter()
                    .map(|(text, _)| text)
                    .collect()
            }

            /// What each point says as its value in words.
            fn values(&self) -> Vec<Option<String>> {
                fn walk(node: &AccessKitNode<'_>, into: &mut Vec<Option<String>>) {
                    for child in node.children() {
                        if child.role() == Role::Slider {
                            into.push(child.value());
                        }
                        walk(&child, into);
                    }
                }
                let mut values = Vec::new();
                if let Some(tree) = &self.tree {
                    walk(&tree.root(), &mut values);
                }
                values
            }

            /// A key pressed with Shift held, the modifiers changing round
            /// it as egui-winit reports them.
            fn shifted(&mut self, plot: &Plot<'_>, key: Key) {
                let shift = Modifiers {
                    shift: true,
                    ..Modifiers::NONE
                };
                self.frame(
                    plot,
                    vec![Event::ModifiersChanged(shift), key_event(key, shift, true)],
                );
                self.frame(
                    plot,
                    vec![
                        key_event(key, shift, false),
                        Event::ModifiersChanged(Modifiers::NONE),
                    ],
                );
            }

            /// Where the moves it reported put the point, by index.
            fn moves(&self) -> Vec<(usize, f64, f64)> {
                self.edits
                    .iter()
                    .filter_map(|edit| match edit {
                        Edit::Move {
                            index,
                            celsius,
                            percent,
                            ..
                        } => Some((*index, *celsius, *percent)),
                        _ => None,
                    })
                    .collect()
            }
        }

        /// The plot of the file: its operating point at 60 °C asking 40 %,
        /// the second point chosen.
        fn now_at_60() -> Marks {
            marks(60.0, Some(40.0), None)
        }

        #[test]
        fn spans_68_to_203_f_and_draws_a_line_every_ten_of_them() {
            let shape = nothing();
            let now = now_at_60();
            let plot = a_plot(&POINTS, &shape, Some(&now), Some(1), true);
            let (low, high) = degrees(&plot, &fahrenheit());
            assert!((low - 68.0).abs() < 1e-9 && (high - 203.0).abs() < 1e-9);
            let ticks = temp_ticks(low, high);
            assert_eq!(
                ticks,
                [
                    70.0, 80.0, 90.0, 100.0, 110.0, 120.0, 130.0, 140.0, 150.0, 160.0, 170.0,
                    180.0, 190.0, 200.0
                ]
            );
            let mut bench = Bench::in_fahrenheit();
            bench.frame(&plot, Vec::new());
            let texts = bench.texts();
            for tick in ticks {
                assert!(texts.contains(&format!("{tick}")), "{tick} in {texts:?}");
            }
        }

        #[test]
        fn names_its_axis_its_operating_point_and_its_points_in_fahrenheit() {
            let speech = Speech::new(fahrenheit());
            assert_eq!(speech.plot_temperature_axis(), "Temperatur in °F");
            let hot = fahrenheit().from_shown(130.0);
            let points = [[30.0, 20.0], [hot, 50.0], [70.0, 100.0]];
            let shape = nothing();
            let now = now_at_60();
            let plot = a_plot(&points, &shape, Some(&now), Some(1), true);
            let mut bench = Bench::in_fahrenheit();
            bench.frame(&plot, Vec::new());
            bench.frame(&plot, Vec::new());
            let texts = bench.texts();
            assert!(texts.contains(&speech.plot_temperature_axis()), "{texts:?}");
            assert!(
                texts.iter().any(|text| text.contains("jetzt 140 °F")),
                "{texts:?}"
            );
            assert_eq!(bench.values()[1].as_deref(), Some("130 °F, 50 Prozent"));
            assert!(!texts.iter().any(|text| text.contains("°C")), "{texts:?}");
        }

        #[test]
        fn moves_a_point_by_one_f_on_an_arrow_key_by_five_with_shift() {
            let shape = nothing();
            let now = now_at_60();
            let plot = a_plot(&POINTS, &shape, Some(&now), Some(1), true);
            let mut bench = Bench::in_fahrenheit();
            bench.frame(&plot, Vec::new());
            bench.focus_point(&plot, 1);
            bench.key(&plot, Key::ArrowRight);
            bench.shifted(&plot, Key::ArrowLeft);
            let moves = bench.moves();
            assert_eq!(moves.len(), 2, "{moves:?}");
            assert!((moves[0].1 - (50.0 + 5.0 / 9.0)).abs() < 1e-9, "{moves:?}");
            assert!((moves[1].1 - (50.0 - 25.0 / 9.0)).abs() < 1e-9, "{moves:?}");
            // And where `moved_point` puts them: on 123 °F and 117 °F,
            // stored exactly.
            let locale = fahrenheit();
            let landed = |celsius: f64| {
                crate::curves::points::moved_point(&POINTS, 1, celsius, 50.0, 100.0, &locale)[1][0]
            };
            assert!((locale.to_field(landed(moves[0].1)) - 123.0).abs() < 1e-9);
            assert!((locale.to_field(landed(moves[1].1)) - 117.0).abs() < 1e-9);
        }

        #[test]
        fn moves_a_point_up_without_touching_its_temperature() {
            let points = [[30.0, 20.0], [54.0, 50.0], [70.0, 100.0]];
            let shape = nothing();
            let now = now_at_60();
            let plot = a_plot(&points, &shape, Some(&now), Some(1), true);
            let mut bench = Bench::in_fahrenheit();
            bench.frame(&plot, Vec::new());
            bench.focus_point(&plot, 1);
            bench.key(&plot, Key::ArrowUp);
            assert_eq!(bench.moves(), [(1, 54.0, 51.0)]);
        }
    }
}
