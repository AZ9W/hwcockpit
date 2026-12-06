// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One chart with axes: the picture and the words beside it.
//!
//! - **The picture** (`plot.rs` has where it lies and where its ticks stand):
//!   168 px high and as wide as the chart's place, a value axis of 48 px at
//!   the left and a time axis of 50 under the plotting area, 17 px of room
//!   over it and 25 right of it. Each axis' numbers, then its ticks, then
//!   its grid; then each line - its band where the readings are condensed or
//!   minutes stand before them, then its mean - at whole pixels, 1.6 wide;
//!   then the moments across the time axis (ADR-0210), the marks across the
//!   value axis, and the boundary where the minutes end (ADR-0056).
//! - **The crosshair**, on the reading nearest the pointer over the plotting
//!   area, with the box of words beside it - the moment and each line's
//!   reading. To the keyboard the chart is a slider along its time axis:
//!   the arrows move the crosshair a reading at a time, Shift and
//!   the page keys ten, Home and End to the ends, Escape takes it away; a
//!   pointer moving over the chart takes it over from the keyboard.
//! - **The caption** under a chart that condensed its readings into bands,
//!   with the mark that says why.
//!
//! **To a screen reader** (`shell/access.rs`) the chart is its slider: named
//! `CHART_READ`, its value the moment and the readings the keyboard last
//! chose, described by the keys that move it; before it the picture
//! in words - the summary of each line, from when on it is a minute at a
//! time, and the moments the time axis reaches -, and the drawing is read no
//! further.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{
    Color32, CursorIcon, Id, Key, LayerId, Order, Painter, Pos2, Rect, Sense, Ui, pos2, vec2,
};

use crate::shell::access::Told;

use super::axis_unit::{axis_steps, step_digits};
use super::band::{Span, condense, joined, round_half_up};
use super::history::{Line, Minutes, Samples};
use super::marks::{
    Across, Beside, Moment, Placing, Room, Side, Stretch, Upright, beside_of, label_sides,
    moments_within, upright_sides,
};
use super::paint::{Frame, dash_of, series_of, veiled};
use super::plot::{
    self, AXIS_GAP, AXIS_TYPE, AXIS_WIDE, PAD_RIGHT, PAD_TOP, Scale, Steps, TICK_LONG, TIME_AXIS,
    grounded, headroom,
};
use super::sparkline::{polyline, strip};
use super::swatch;
use super::text::{Steer, nearest, steered};
use crate::components::explain;
use crate::look::{self, Palette, size};
use crate::shell::focus::{Focus, Ring};
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;
use crate::words::locale::{Digits, Moment as Shape};

/// How high the picture is.
pub(crate) const PLOT_HEIGHT: f32 = 168.0;

/// How wide a line is drawn.
const LINE_WIDTH: f32 = 1.6;

/// Below how wide a span the ticks are labelled to the second (`FINE_S`).
const FINE_S: f64 = 300.0;

/// How far the box beside the crosshair keeps off it, and how far below the
/// top of the plotting area it sits (`AT_GAP`, `AT_TOP`).
const AT_GAP: f32 = 12.0;
const AT_TOP: f32 = 6.0;

/// How wide the box is, border and padding within.
const BOX_WIDE: f32 = 186.0;

/// Where the canvas's `top`, `middle` and `bottom` baselines lie from the
/// alphabetic one, in type of 11 px and of 10: Segoe UI Variable's
/// typographic ascent and descent (1491 and 431 of 2048) made one em
/// between them and rounded - 9 and 2 at 11 px, 8 and 2 at 10.
fn em_ascent(size: f32) -> f32 {
    (size * 1491.0 / 1922.0).round()
}

/// A level drawn across the chart: a threshold, not a series (`Mark`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Mark {
    pub(crate) value: f64,
    pub(crate) label: String,
    pub(crate) tone: Tone,
    /// Whether the label may be moved where its usual place is taken
    /// (`label_sides` in `marks.rs`).
    pub(crate) yields: bool,
}

/// What a mark is: where something happens, everything else,
/// and a fact of the scale - dotted in the ink the axis is numbered in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Bad,
    Dim,
    Faint,
}

/// What a chart is handed.
pub(crate) struct Chart<'a> {
    /// Where its state is kept from frame to frame.
    pub(crate) id: Id,
    pub(crate) lines: &'a [Line],
    /// The narrowest the value axis may be, in the unit of the chart.
    pub(crate) span: f64,
    /// The record, cut to the window shown.
    pub(crate) samples: &'a Samples,
    /// The minutes before it, cut to the same span; none for a chart that
    /// draws no past of a sensor's.
    pub(crate) coarse: Option<&'a Minutes>,
    /// What the readings are, for the box at the crosshair.
    pub(crate) kind: &'a str,
    pub(crate) marks: &'a [Mark],
    /// Moments across the time axis; none for a chart handed none.
    pub(crate) moments: Option<&'a [Moment]>,
    /// Whether the value axis has to reach the marks.
    pub(crate) axis_reaches_marks: bool,
    /// A value axis that does not follow the readings.
    pub(crate) range: Option<(f64, f64)>,
    /// The reading the value axis begins at, for a quantity with a nought.
    pub(crate) base: Option<f64>,
    /// How many of the readings' unit the value axis counts in.
    pub(crate) unit_size: f64,
    /// How far the caption under the picture stands in from the chart's
    /// sides, how far under the picture it stands and how much room it
    /// keeps under it: 12 px, nought and 8 px where the chart runs to the
    /// sides of its card; in the sensors page's padded column no inset and
    /// no room of its own, the column's
    /// gap above and below it instead, as the caption is a block of that
    /// column.
    pub(crate) foot: (f32, f32, f32),
}

/// What a chart draws, and whether that is a band or the readings
/// (`Drawn`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Drawn {
    pub(crate) t: Vec<f64>,
    /// One span per line: its highest, lowest and mean, the three alike
    /// where the readings are drawn as they were.
    pub(crate) lines: Vec<Span>,
    pub(crate) band: bool,
    /// Whether the readings themselves had to be condensed: what the caption
    /// says.
    pub(crate) condensed: bool,
    /// Where the readings begin, where minutes stand before them.
    pub(crate) boundary: Option<f64>,
}

/// The samples as the chart draws them, condensed if they do not fit, after
/// the minutes before them where there are any in view (`drawn`).
pub(crate) fn drawn(samples: &Samples, columns: f64, minutes: Option<&Minutes>) -> Drawn {
    let lines: Vec<&[Option<f64>]> = samples.lines.iter().map(Vec::as_slice).collect();
    if let Some(minutes) = minutes {
        let coarse: Vec<Option<&Span>> = (0..lines.len())
            .map(|line| minutes.lines.get(line))
            .collect();
        if let Some(both) = joined(&samples.t, &lines, &minutes.t, &coarse, columns) {
            return Drawn {
                t: both.spans.t,
                lines: both.spans.lines,
                band: true,
                condensed: both.condensed,
                boundary: Some(both.boundary),
            };
        }
    }
    match condense(&samples.t, &lines, columns) {
        Some(spans) => Drawn {
            t: spans.t,
            lines: spans.lines,
            band: true,
            condensed: true,
            boundary: None,
        },
        None => Drawn {
            t: samples.t.clone(),
            lines: samples
                .lines
                .iter()
                .map(|values| Span {
                    high: values.clone(),
                    low: values.clone(),
                    mean: values.clone(),
                })
                .collect(),
            band: false,
            condensed: false,
            boundary: None,
        },
    }
}

/// The crosshair a keyboard put, kept from frame to frame: a moment rather
/// than an index, because the readings move under it (`keyed`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Keyed(Option<f64>);

/// The geometry of one chart as it stands, in the window's points.
struct Geometry {
    /// The canvas: the chart's place, its width in whole pixels.
    canvas: Rect,
    /// The plotting area.
    plot: Rect,
    x: Scale,
    y: Scale,
}

impl Geometry {
    fn x_of(&self, value: f64) -> f64 {
        self.x.across(
            value,
            f64::from(self.plot.min.x - self.canvas.min.x),
            f64::from(self.plot.width()),
        )
    }

    fn y_of(&self, value: f64) -> f64 {
        self.y.down(
            value,
            f64::from(self.plot.min.y - self.canvas.min.y),
            f64::from(self.plot.height()),
        )
    }

    /// A position on the canvas, rounded to whole pixels, in the window.
    #[expect(clippy::cast_possible_truncation, reason = "a pixel position")]
    fn at(&self, x: f64, y: f64) -> Pos2 {
        pos2(
            self.canvas.min.x + round_half_up(x) as f32,
            self.canvas.min.y + round_half_up(y) as f32,
        )
    }
}

/// Where a chart came to stand: how tall it is with its caption.
pub(crate) struct Shown {
    pub(crate) height: f32,
}

impl Chart<'_> {
    /// Draws the chart from `top_left`, `width` wide, inside `clip` (the
    /// panel, which clips what hangs over it). Says how tall it came out.
    #[expect(
        clippy::too_many_lines,
        clippy::too_many_arguments,
        reason = "the picture's parts in the order they are drawn, and its place, look and words"
    )]
    pub(crate) fn show(
        &self,
        ui: &Ui,
        top_left: Pos2,
        width: f32,
        clip: Rect,
        palette: &Palette,
        focus: &mut Focus,
        words: &dyn Words,
    ) -> Shown {
        // The canvas is as wide as the place in whole pixels.
        #[expect(clippy::cast_possible_truncation, reason = "a width in pixels")]
        let wide = (round_half_up(f64::from(width)) as f32).max(1.0);
        let place = Rect::from_min_size(top_left, vec2(width, PLOT_HEIGHT));
        // The canvas's bitmap is put on whole pixels:
        // a chart at 727.5 draws from 728.
        #[expect(clippy::cast_possible_truncation, reason = "a pixel position")]
        let snapped = pos2(
            round_half_up(f64::from(top_left.x)) as f32,
            round_half_up(f64::from(top_left.y)) as f32,
        );
        let canvas = Rect::from_min_size(snapped, vec2(wide, PLOT_HEIGHT));
        let plot = Rect::from_min_max(
            pos2(canvas.min.x + AXIS_WIDE, canvas.min.y + PAD_TOP),
            pos2(canvas.max.x - PAD_RIGHT, canvas.max.y - TIME_AXIS),
        );
        let shown = drawn(self.samples, f64::from(wide), self.coarse);
        let painter = ui.painter().with_clip_rect(clip.intersect(place));
        let frame = Frame::themed(palette);

        // The slider the keyboard reads the picture with.
        let response = ui.interact(place, self.id, Sense::hover() | Sense::click());
        let focused = focus.stop(ui, &response, Ring::inset(place, 2.0));

        let Some(x) = plot::time_scale(&shown.t) else {
            Told::new(egui::Role::Slider)
                .named(words.chart_read())
                .value(words.chart_read_none())
                .described(words.chart_keys())
                .on(ui, &response);
            return Shown {
                height: PLOT_HEIGHT
                    + self.caption(ui, top_left, place, &shown, palette, focus, words),
            };
        };
        let y = self.value_scale(&shown);
        let geometry = Geometry { canvas, plot, x, y };

        Self::time_axis(&painter, &geometry, &frame, words);
        self.value_axis(&painter, &geometry, &frame, words);
        for (index, line) in self.lines.iter().enumerate() {
            let Some(span) = shown.lines.get(index) else {
                continue;
            };
            let colour = if line.uncoloured {
                palette.ink_dim
            } else {
                series_of(line.slot, palette)
            };
            series(
                &painter,
                &geometry,
                &shown.t,
                span,
                shown.band,
                colour,
                dash_of(line.slot),
            );
        }
        let boundary = shown.boundary.filter(|_| self.coarse.is_some());
        if let Some(moments) = self.moments {
            self.timing(&painter, &geometry, moments, boundary, &frame, words);
        }
        if !self.marks.is_empty() {
            self.marking(&painter, &geometry, &frame);
        }
        if let Some(at) = boundary {
            bounding(&painter, &geometry, at, &frame, words);
        }

        // The crosshair: the keyboard's moment, or the reading under the
        // pointer, which takes it over from the keyboard as it moves.
        let mut keyed: Keyed = ui.data(|data| data.get_temp(self.id)).unwrap_or_default();
        let hover = ui.input(|input| input.pointer.hover_pos());
        let over = hover.filter(|at| plot.contains(*at) && response.contains_pointer());
        if over.is_some() && ui.input(|input| input.pointer.delta() != egui::Vec2::ZERO) {
            keyed = Keyed(None);
        }
        let mut spoken = None;
        if focused {
            let index = keyed.0.and_then(|moment| nearest(&shown.t, moment));
            let pressed = ui.input(|input| {
                [
                    Key::ArrowLeft,
                    Key::ArrowRight,
                    Key::ArrowUp,
                    Key::ArrowDown,
                    Key::Home,
                    Key::End,
                    Key::PageUp,
                    Key::PageDown,
                    Key::Escape,
                ]
                .into_iter()
                .find(|key| input.key_pressed(*key))
                .map(|key| (key, input.modifiers.shift))
            });
            // A key it acts on is the chart's alone (taken from the input
            // where `steer` says it took it): Escape always, a key that
            // moves where there is a reading to move to.
            if let Some((key, shift)) = pressed {
                match steered(key, shift, index, shown.t.len()) {
                    Some(Steer::Away) => {
                        self.release(ui, keyed);
                        keyed = Keyed(None);
                        crate::charts::text::take_key(ui, key);
                    }
                    Some(Steer::To(to)) => {
                        keyed = Keyed(shown.t.get(to).copied());
                        spoken = Some(to);
                        if keyed.0.is_some() {
                            crate::charts::text::take_key(ui, key);
                        }
                    }
                    None => {}
                }
            }
        } else if response.lost_focus() || !response.has_focus() {
            // The focus went elsewhere, and the crosshair a key put with it.
            self.release(ui, keyed);
            keyed = Keyed(None);
        }
        ui.data_mut(|data| data.insert_temp(self.id, keyed));
        let index = match (keyed.0, over) {
            (Some(moment), _) => nearest(&shown.t, moment),
            (None, Some(at)) => {
                let value = x.at(f64::from(at.x - plot.min.x), 0.0, f64::from(plot.width()));
                nearest(&shown.t, value)
            }
            (None, None) => None,
        };
        if over.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Default);
        }
        if let Some(index) = index
            && let Some(&moment) = shown.t.get(index)
        {
            let left = x.across(moment, 0.0, f64::from(plot.width()));
            self.crosshair(
                ui, &geometry, left, moment, index, &shown, clip, palette, words,
            );
            if let Some(to) = spoken {
                let readings: Vec<(&str, Option<f64>, &str)> = self
                    .lines
                    .iter()
                    .enumerate()
                    .map(|(line, named)| {
                        let value = shown
                            .lines
                            .get(line)
                            .and_then(|span| span.mean.get(to).copied().flatten());
                        (named.name.as_str(), value, self.kind)
                    })
                    .collect();
                let said =
                    words.chart_at_said(&moment_label(words, moment, shown.boundary), &readings);
                // Kept until the next key: the slider's value is what the
                // keyboard last chose (`spoken`), not what the pointer is on.
                ui.data_mut(|data| data.insert_temp(self.id.with("spoken"), (to, said)));
            }
        }
        // The slider the keyboard reads the picture with, named
        // `CHART_READ` and its value said in words, and before it the
        // picture in words, a sentence per line, as its description: the
        // drawing itself is read no further.
        let spoken: Option<(usize, String)> = ui.data(|data| data.get_temp(self.id.with("spoken")));
        let means: Vec<&[Option<f64>]> = shown.lines.iter().map(|span| &span.mean[..]).collect();
        // The picture in words, before the chart, for a screen
        // reader alone: each line's reading now and over the window;
        // the boundary the canvas draws, before which it is a minute at a
        // time (ADR-0056); and the moments it draws across its time
        // axis, only those the axis reaches (ADR-0210).
        let clock = |seconds: f64| {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "milliseconds since 1970"
            )]
            let ms = (seconds * 1000.0).round().max(0.0) as u64;
            words.locale().moment(ms, Shape::ShortTime)
        };
        let mut said: Vec<String> = std::iter::once(words.chart_summary().to_owned())
            .chain(
                super::text::summarize(&means, self.span / 10.0)
                    .iter()
                    .zip(self.lines.iter())
                    .map(|(summary, line)| {
                        words.chart_line_summary(&line.name, summary, self.kind)
                    }),
            )
            .collect();
        if let Some(at) = boundary {
            said.push(words.chart_minutes_said(&clock(at)));
        }
        if let (Some(moments), Some(first), Some(last)) =
            (self.moments, shown.t.first(), shown.t.last())
        {
            for moment in moments_within(moments, *first, *last) {
                #[expect(clippy::cast_precision_loss, reason = "milliseconds since 1970")]
                let at = moment.at as f64 / 1000.0;
                said.push(words.chart_moment(&clock(at), &moment.label));
            }
        }
        let summary = said.join(" ");
        Told::new(egui::Role::Label)
            .named(&summary)
            .at(ui, self.id.with("in words"), place);
        #[expect(clippy::cast_precision_loss, reason = "a few thousand readings")]
        let (at, last) = (
            spoken.as_ref().map_or(0.0, |(at, _)| *at as f64),
            shown.t.len().saturating_sub(1) as f64,
        );
        Told::new(egui::Role::Slider)
            .named(words.chart_read())
            .value(
                spoken
                    .as_ref()
                    .map_or(words.chart_read_none(), |(_, said)| said),
            )
            .numeric(at, 0.0, last)
            // Which keys move it, described by the keys' sentence.
            .described(words.chart_keys())
            .on(ui, &response);
        crate::shell::access::hidden(ui, place);
        Shown {
            height: PLOT_HEIGHT + self.caption(ui, top_left, place, &shown, palette, focus, words),
        }
    }

    /// The time axis: its numbers centred under each tick,
    /// the ticks hanging under the plotting area, the grid up through it.
    fn time_axis(painter: &Painter, geometry: &Geometry, frame: &Frame, words: &dyn Words) {
        let Some(ticks) =
            plot::time_ticks(geometry.x, f64::from(geometry.plot.width()), since_midnight)
        else {
            return;
        };
        let shape = clock_for(geometry.x, ticks.step);
        let bottom = geometry.plot.max.y - geometry.canvas.min.y;
        let label_top = bottom + TICK_LONG + AXIS_GAP;
        for tick in &ticks.at {
            #[expect(clippy::cast_possible_truncation, reason = "a pixel position")]
            let x = round_half_up(geometry.x_of(*tick)) as f32;
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "milliseconds since 1970"
            )]
            let said = words.locale().moment((tick * 1000.0).round() as u64, shape);
            let text = Text::new(painter, &said, Face::Body, AXIS_TYPE, 0.0, frame.ink);
            text.paint_on_baseline(
                painter,
                geometry.canvas.min.x + x - text.width() / 2.0,
                geometry.canvas.min.y + label_top + em_ascent(AXIS_TYPE),
            );
        }
        for tick in &ticks.at {
            #[expect(clippy::cast_possible_truncation, reason = "a pixel position")]
            let x = geometry.canvas.min.x + round_half_up(geometry.x_of(*tick)) as f32;
            upright(
                painter,
                x,
                geometry.plot.max.y,
                geometry.plot.max.y + TICK_LONG,
                frame.ticks,
            );
        }
        for tick in &ticks.at {
            #[expect(clippy::cast_possible_truncation, reason = "a pixel position")]
            let x = geometry.canvas.min.x + round_half_up(geometry.x_of(*tick)) as f32;
            upright(
                painter,
                x,
                geometry.plot.min.y,
                geometry.plot.max.y,
                frame.grid,
            );
        }
    }

    /// Lets go of what a key chose and of what it said (`release`): after
    /// Escape and when the focus leaves, and only where a key holds the
    /// crosshair - one the pointer took over keeps what was said last.
    fn release(&self, ui: &Ui, keyed: Keyed) {
        if keyed.0.is_some() {
            ui.data_mut(|data| data.remove::<(usize, String)>(self.id.with("spoken")));
        }
    }

    /// The value axis' scale: the range
    /// handed in, else from the reading it begins at up over the highest,
    /// else hung round the readings - reaching the marks where it is told to.
    fn value_scale(&self, shown: &Drawn) -> Scale {
        let levels: Vec<f64> = if self.axis_reaches_marks {
            self.marks.iter().map(|mark| mark.value).collect()
        } else {
            Vec::new()
        };
        let (low, high) = extremes(shown);
        match (self.range, self.base) {
            (Some((min, max)), _) => Scale { min, max },
            (None, Some(base)) => grounded(self.span, base, &levels, high),
            (None, None) => headroom(self.span, &levels, low, high),
        }
    }

    /// The value axis' ticks on a plotting area `height` high, lowest first:
    /// where each stands and what its number says.
    fn value_ticks(&self, y: Scale, height: f64, words: &dyn Words) -> Vec<(f64, String)> {
        let per = self.unit_size;
        let own_unit = (per - 1.0).abs() >= f64::EPSILON;
        let listed = if own_unit {
            axis_steps(per)
        } else {
            Vec::new()
        };
        let steps = if own_unit {
            Steps::Listed(&listed)
        } else {
            Steps::Round
        };
        let Some(ticks) = plot::value_ticks(y, height, steps) else {
            return Vec::new();
        };
        let locale = words.locale();
        // In the readings' unit, as many places as the step has, and one at
        // least: a tick at a whole degree Celsius is 1.8 °F from the next, so
        // a temperature shown in Fahrenheit needs the place its step lacks.
        // On any other axis the place offered writes nothing, as a multiple
        // of the step has no more places than the step.
        let places = if own_unit {
            step_digits(ticks.step / per)
        } else {
            ticks.places.max(1)
        };
        ticks
            .at
            .into_iter()
            .map(|tick| {
                let shown = if own_unit {
                    tick / per
                } else if self.kind == "temperature" {
                    locale.to_shown(tick)
                } else {
                    tick
                };
                (tick, locale.figure(shown, Digits::most(places)))
            })
            .collect()
    }

    /// The value axis: its numbers flush right before the
    /// ticks, the ticks left of the plotting area, the grid across it - in
    /// °C carried and the unit chosen shown, and where the axis
    /// counts in a unit of its own, at round numbers of it.
    fn value_axis(&self, painter: &Painter, geometry: &Geometry, frame: &Frame, words: &dyn Words) {
        let ticks = self.value_ticks(geometry.y, f64::from(geometry.plot.height()), words);
        for (tick, said) in &ticks {
            #[expect(clippy::cast_possible_truncation, reason = "a pixel position")]
            let y = round_half_up(geometry.y_of(*tick)) as f32;
            let text = Text::new(painter, said, Face::Body, AXIS_TYPE, 0.0, frame.ink);
            let right = geometry.plot.min.x - TICK_LONG - AXIS_GAP;
            // Set on their middle: half the em above the baseline.
            let middle = (em_ascent(AXIS_TYPE) - (AXIS_TYPE - em_ascent(AXIS_TYPE))) / 2.0;
            text.paint_on_baseline(
                painter,
                right - text.width(),
                geometry.canvas.min.y + y + middle,
            );
        }
        for (tick, _) in &ticks {
            #[expect(clippy::cast_possible_truncation, reason = "a pixel position")]
            let y = geometry.canvas.min.y + round_half_up(geometry.y_of(*tick)) as f32;
            flat(
                painter,
                geometry.plot.min.x - TICK_LONG,
                geometry.plot.min.x,
                y,
                frame.ticks,
            );
        }
        for (tick, _) in &ticks {
            #[expect(clippy::cast_possible_truncation, reason = "a pixel position")]
            let y = geometry.canvas.min.y + round_half_up(geometry.y_of(*tick)) as f32;
            flat(
                painter,
                geometry.plot.min.x,
                geometry.plot.max.x,
                y,
                frame.grid,
            );
        }
    }

    /// The marks, over everything else (`marking`): a dashed line across the
    /// plotting area at each level the axis reaches - dotted in the faint
    /// tone - with its label above the right-hand end, or where it yields,
    /// where there is room for it.
    fn marking(&self, painter: &Painter, geometry: &Geometry, frame: &Frame) {
        let right = geometry.plot.max.x;
        #[expect(clippy::cast_possible_truncation, reason = "a pixel position")]
        let lines: Vec<f32> = self
            .marks
            .iter()
            .map(|mark| round_half_up(geometry.y_of(mark.value)) as f32)
            .collect();
        let texts: Vec<Text> = self
            .marks
            .iter()
            .map(|mark| {
                Text::new(
                    painter,
                    &mark.label,
                    Face::Body,
                    AXIS_TYPE,
                    0.0,
                    tint(frame, mark.tone),
                )
            })
            .collect();
        let bottom_below = AXIS_TYPE - em_ascent(AXIS_TYPE);
        let places = if self.marks.iter().any(|mark| mark.yields) {
            let top = f64::from(geometry.plot.min.y - geometry.canvas.min.y);
            label_sides(
                &self
                    .marks
                    .iter()
                    .zip(&lines)
                    .zip(&texts)
                    .map(|((mark, y), text)| {
                        let (up, down) = text.ink();
                        Placing {
                            y: f64::from(*y) + 0.5,
                            yields: mark.yields,
                            tall: f64::from(up + down.max(0.0)),
                            lift: f64::from(3.0 - (down - bottom_below)),
                        }
                    })
                    .collect::<Vec<_>>(),
                Room {
                    gap: 3.0,
                    tight: 1.5,
                    top,
                    bottom: top + f64::from(geometry.plot.height()),
                },
            )
        } else {
            Vec::new()
        };
        for (at, mark) in self.marks.iter().enumerate() {
            let y = geometry.canvas.min.y + lines[at];
            if y + 0.5 < geometry.plot.min.y || y + 0.5 > geometry.plot.max.y {
                // Outside the plotting area: nothing rather than something
                // at the edge.
                continue;
            }
            let colour = tint(frame, mark.tone);
            let pattern: &[f32] = if mark.tone == Tone::Faint {
                &[1.0, 3.0]
            } else {
                &[4.0, 3.0]
            };
            let dashes: Vec<Rect> = swatch::dashes(right - geometry.plot.min.x, pattern)
                .into_iter()
                .map(|(from, to)| {
                    Rect::from_min_max(
                        pos2(geometry.plot.min.x + from, y),
                        pos2(geometry.plot.min.x + to, y + 1.0),
                    )
                })
                .collect();
            pixels(painter, &dashes, colour);
            let text = &texts[at];
            let x = right - 4.0 - text.width();
            match places.get(at).filter(|_| mark.yields) {
                Some(place) => {
                    let (up, down) = text.ink();
                    #[expect(clippy::cast_possible_truncation, reason = "a pixel offset")]
                    let off = place.off as f32;
                    let line = y + 0.5;
                    let baseline = match place.side {
                        Side::Above => line - off - down.max(0.0),
                        Side::Under => line + off + up,
                    };
                    text.paint_on_baseline(painter, x, baseline);
                }
                None => text.paint_on_baseline(painter, x, y + 0.5 - 3.0 - bottom_below),
            }
        }
    }

    /// The moments across the time axis (`timing`, ADR-0210): a hairline at
    /// each the axis reaches, in the stronger rule, with its label small in a
    /// band at the head - after the line where there is room, before it where
    /// there is not, left out where neither is free.
    fn timing(
        &self,
        painter: &Painter,
        geometry: &Geometry,
        moments: &[Moment],
        boundary: Option<f64>,
        frame: &Frame,
        words: &dyn Words,
    ) {
        let shown = moments_within(moments, geometry.x.min, geometry.x.max);
        if shown.is_empty() {
            return;
        }
        let plot = geometry.plot;
        let head = plot.min.y + 3.0;
        let foot = head + 12.0;
        let room = Across {
            gap: 3.0,
            tight: 2.0,
            left: f64::from(plot.min.x),
            right: f64::from(plot.max.x),
        };
        let mut taken: Vec<Stretch> = Vec::new();
        if let Some(at) = boundary {
            let x = f64::from(geometry.canvas.min.x) + round_half_up(geometry.x_of(at)) + 0.5;
            if x > f64::from(plot.min.x) && x <= f64::from(plot.max.x) {
                let wide = f64::from(
                    Text::new(
                        painter,
                        words.chart_minutes(),
                        Face::Body,
                        AXIS_TYPE,
                        0.0,
                        frame.ink,
                    )
                    .width(),
                );
                taken.push(if x - 4.0 - wide >= f64::from(plot.min.x) {
                    (x - 4.0 - wide, x - 4.0)
                } else {
                    (x + 4.0, x + 4.0 + wide)
                });
            }
        }
        for mark in self.marks {
            let y =
                f64::from(geometry.canvas.min.y) + round_half_up(geometry.y_of(mark.value)) + 0.5;
            if y >= f64::from(plot.min.y)
                && y <= f64::from(plot.max.y)
                && y - 14.0 < f64::from(foot)
            {
                let wide = f64::from(
                    Text::new(painter, &mark.label, Face::Body, AXIS_TYPE, 0.0, frame.ink).width(),
                );
                taken.push((
                    f64::from(plot.max.x) - 4.0 - wide,
                    f64::from(plot.max.x) - 4.0,
                ));
            }
        }
        let labels: Vec<Text> = shown
            .iter()
            .map(|moment| Text::new(painter, &moment.label, Face::Body, 10.0, 0.0, frame.ink))
            .collect();
        let lines: Vec<Upright> = shown
            .iter()
            .zip(&labels)
            .map(|(moment, label)| {
                #[expect(clippy::cast_precision_loss, reason = "milliseconds since 1970")]
                let at = moment.at as f64 / 1000.0;
                Upright {
                    x: f64::from(geometry.canvas.min.x) + round_half_up(geometry.x_of(at)) + 0.5,
                    wide: f64::from(label.width()),
                }
            })
            .collect();
        let sides = upright_sides(&lines, &taken, room);
        let written: Vec<Option<Stretch>> = lines
            .iter()
            .zip(&sides)
            .map(|(line, side)| side.map(|side| beside_of(*line, side, room)))
            .collect();
        for line in &lines {
            #[expect(clippy::cast_possible_truncation, reason = "a pixel position")]
            let x = line.x as f32;
            if x < plot.min.x || x > plot.max.x {
                continue;
            }
            let crossed = written
                .iter()
                .flatten()
                .any(|(from, to)| *from <= line.x && line.x <= *to);
            let top = if crossed { foot + 2.0 } else { plot.min.y };
            upright(painter, x - 0.5, top, plot.max.y, frame.ticks);
        }
        for ((line, side), label) in lines.iter().zip(&sides).zip(&labels) {
            let Some(side) = side else {
                continue;
            };
            #[expect(clippy::cast_possible_truncation, reason = "a pixel position")]
            let x = line.x as f32;
            let left = match side {
                Beside::After => x + 3.0,
                Beside::Before => x - 3.0 - label.width(),
            };
            label.paint_on_baseline(painter, left, head + em_ascent(10.0));
        }
    }

    /// The caption under a chart whose readings are condensed into bands,
    /// with the mark that says why. Says how tall it is.
    #[expect(
        clippy::too_many_arguments,
        reason = "the caption's place and what it says"
    )]
    fn caption(
        &self,
        ui: &Ui,
        top_left: Pos2,
        place: Rect,
        shown: &Drawn,
        palette: &Palette,
        focus: &mut Focus,
        words: &dyn Words,
    ) -> f32 {
        if !shown.condensed {
            return 0.0;
        }
        // Inset by the sixth space beside and the fourth below; a row of the
        // words and the mark, centred on one another, 5 px apart.
        let line = line_height(size::SMALL);
        let mark = explain::glyph(size::SMALL);
        let tall = line.max(mark);
        let top = top_left.y + PLOT_HEIGHT + self.foot.1;
        let middle = top + tall / 2.0;
        let painter = ui.painter();
        let text = Text::new(
            painter,
            words.chart_band(),
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        );
        let left = place.min.x + self.foot.0;
        text.paint_in_line(painter, pos2(left, middle - line / 2.0), line);
        explain::show(
            ui,
            self.id.with("band-why"),
            pos2(left + text.width() + 5.0, middle - mark / 2.0),
            size::SMALL,
            &explain::Says::about(words, words.chart_band_why(), words.chart_band()),
            palette,
            focus,
        );
        self.foot.1 + tall + self.foot.2
    }

    /// The crosshair at `left` across the plotting area, and the box of words
    /// beside it: the moment, and each line's swatch, name and
    /// reading. Over the chart, clipped by the panel; the box takes no
    /// pointer.
    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "the crosshair's place and what it says, the box's parts in their order"
    )]
    fn crosshair(
        &self,
        ui: &Ui,
        geometry: &Geometry,
        left: f64,
        moment: f64,
        index: usize,
        shown: &Drawn,
        clip: Rect,
        palette: &Palette,
        words: &dyn Words,
    ) {
        let plot = geometry.plot;
        let layer = LayerId::new(Order::Middle, self.id.with("readout"));
        let painter = ui.ctx().layer_painter(layer).with_clip_rect(clip);
        #[expect(clippy::cast_possible_truncation, reason = "a pixel position")]
        let line_x = plot.min.x + round_half_up(left) as f32;
        pixels(
            &painter,
            &[Rect::from_min_max(
                pos2(line_x, plot.min.y),
                pos2(line_x + 1.0, plot.max.y),
            )],
            palette.ink_dim,
        );
        // Where the box goes: right of the line where it fits, else left of
        // it - reckoned with its width inside its border.
        #[expect(clippy::cast_possible_truncation, reason = "a pixel position")]
        let at_x = AXIS_WIDE + left as f32;
        let inner = BOX_WIDE - 2.0;
        let edge = geometry.canvas.width();
        let box_left = if at_x + AT_GAP + inner <= edge {
            at_x + AT_GAP
        } else {
            (at_x - AT_GAP - inner).max(0.0)
        };
        let note = line_height(size::NOTE);
        let rows = self.lines.len();
        #[expect(clippy::cast_precision_loss, reason = "four lines")]
        let tall = 2.0 * (1.0 + look::SPACE[3]) + note + look::SPACE[1] + rows as f32 * note;
        let rect = Rect::from_min_size(
            pos2(geometry.canvas.min.x + box_left, plot.min.y + AT_TOP),
            vec2(BOX_WIDE, tall),
        );
        // None in a contrast theme, which draws no shadows.
        let shadow = if palette.forced.is_some() {
            [0, 0, 0, 0]
        } else if palette.is_dark() {
            [0, 0, 0, 128]
        } else {
            [16, 24, 32, 46]
        };
        crate::shell::shadow(
            &painter,
            rect,
            look::RADIUS,
            &[look::Shadow {
                x: 0,
                y: 10,
                blur: 26,
                spread: 0,
                colour: shadow,
            }],
        );
        painter.rect_filled(rect, crate::shell::radius(look::RADIUS), palette.bg_sunken);
        painter.rect_stroke(
            rect,
            crate::shell::radius(look::RADIUS),
            egui::Stroke::new(1.0, palette.line),
            egui::StrokeKind::Inside,
        );
        let content = rect.shrink2(vec2(1.0 + look::SPACE[3], 1.0 + look::SPACE[2]));
        let when = Text::new(
            &painter,
            &moment_label(words, moment, shown.boundary),
            Face::Mono,
            size::NOTE,
            0.0,
            palette.ink_faint,
        );
        when.paint_in_line(&painter, content.min, note);
        let mut top = content.min.y + note + look::SPACE[1];
        for (at, line) in self.lines.iter().enumerate() {
            let value = shown
                .lines
                .get(at)
                .and_then(|span| span.mean.get(index).copied().flatten());
            swatch::paint(
                &painter,
                pos2(content.min.x, top + (note - swatch::HIGH) / 2.0),
                line.slot,
                line.uncoloured,
                palette,
            );
            let reading = Text::new(
                &painter,
                &format!("{} ", words.reading(value, self.kind)),
                Face::Mono,
                size::NOTE,
                0.0,
                palette.ink,
            );
            let unit = Text::new(
                &painter,
                &words.unit(self.kind, value),
                Face::Mono,
                size::CAPS,
                0.0,
                palette.ink_faint,
            );
            let baseline = top + reading.baseline_in(note);
            let value_left = content.max.x - unit.width() - reading.width();
            reading.paint_on_baseline(&painter, value_left, baseline);
            unit.paint_on_baseline(&painter, value_left + reading.width(), baseline);
            let name = Text::new(
                &painter,
                &line.name,
                Face::Body,
                size::NOTE,
                0.0,
                palette.ink_dim,
            );
            let name_left = content.min.x + swatch::WIDE + look::SPACE[2];
            name.paint_on_baseline(
                &painter.with_clip_rect(clip.intersect(Rect::from_min_max(
                    pos2(name_left, top),
                    pos2(value_left - look::SPACE[2], top + note),
                ))),
                name_left,
                baseline,
            );
            top += note;
        }
    }
}

/// The lowest and the highest of everything drawn, over every line of the
/// value scale.
fn extremes(shown: &Drawn) -> (Option<f64>, Option<f64>) {
    let mut low: Option<f64> = None;
    let mut high: Option<f64> = None;
    for span in &shown.lines {
        for value in span
            .high
            .iter()
            .chain(&span.low)
            .chain(&span.mean)
            .flatten()
        {
            low = Some(low.map_or(*value, |low| low.min(*value)));
            high = Some(high.map_or(*value, |high| high.max(*value)));
        }
    }
    (low, high)
}

/// The colour a mark of this tone is drawn in.
fn tint(frame: &Frame, tone: Tone) -> Color32 {
    match tone {
        Tone::Bad => frame.bad,
        Tone::Dim => frame.dim,
        Tone::Faint => frame.ink,
    }
}

/// How the ticks of a time axis are read: to the second where
/// they are under a minute apart or the span is under five minutes.
fn clock_for(scale: Scale, step: f64) -> Shape {
    if step < 60.0 || scale.max - scale.min < FINE_S {
        Shape::Time
    } else {
        Shape::ShortTime
    }
}

/// The moment the crosshair stands on, in words: to the
/// second among the readings, to the minute before them.
fn moment_label(words: &dyn Words, moment: f64, boundary: Option<f64>) -> String {
    let shape = if boundary.is_some_and(|boundary| moment < boundary) {
        Shape::ShortTime
    } else {
        Shape::Time
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "milliseconds since 1970"
    )]
    let ms = (moment * 1000.0).round().max(0.0) as u64;
    words.locale().moment(ms, shape)
}

/// How many seconds a moment lies after its own local midnight, as this
/// machine's clock reads it.
fn since_midnight(at: f64) -> f64 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "milliseconds since 1970"
    )]
    let ms = (at * 1000.0).round().max(0.0) as u64;
    let local = crate::words::locale::local_moment(ms);
    let fraction = at - at.floor();
    local.map_or_else(
        || at.rem_euclid(86_400.0),
        |local| {
            f64::from(local.hour) * 3600.0
                + f64::from(local.minute) * 60.0
                + f64::from(local.second)
                + fraction
        },
    )
}

/// One line drawn: its band first where it has
/// one, between its highest and its lowest, see-through in its colour; then
/// its mean, 1.6 wide and dashed by its slot, at whole pixels moved by the
/// stroke's odd part. A gap breaks both; the dash goes on across it, as the
/// canvas dashes the one path the gap is cut out of.
fn series(
    painter: &Painter,
    geometry: &Geometry,
    t: &[f64],
    span: &Span,
    band: bool,
    colour: Color32,
    dash: &[f32],
) {
    let plot = geometry.plot.expand(LINE_WIDTH / 2.0);
    let painter = painter.with_clip_rect(painter.clip_rect().intersect(plot));
    if band {
        let mut top = Vec::new();
        let mut bottom = Vec::new();
        for (at, moment) in t.iter().enumerate() {
            if let (Some(high), Some(low)) = (
                span.high.get(at).copied().flatten(),
                span.low.get(at).copied().flatten(),
            ) {
                let x = geometry.x_of(*moment);
                top.push(geometry.at(x, geometry.y_of(high)));
                bottom.push(geometry.at(x, geometry.y_of(low)));
            } else {
                painter.add(strip(&top, &bottom, veiled(colour)));
                top.clear();
                bottom.clear();
            }
        }
        painter.add(strip(&top, &bottom, veiled(colour)));
    }
    // `(width % 2) / 2`: the line moved by 0.8 px both ways.
    let shift = vec2(LINE_WIDTH % 2.0 / 2.0, LINE_WIDTH % 2.0 / 2.0);
    let mut run: Vec<Pos2> = Vec::new();
    let mut phase = 0.0;
    let mut last: Option<Pos2> = None;
    for (at, moment) in t.iter().enumerate() {
        let Some(value) = span.mean.get(at).copied().flatten() else {
            if let Some(end) = run.last() {
                last = Some(*end);
            }
            phase = polyline(&painter, &run, LINE_WIDTH, colour, dash, phase);
            run.clear();
            continue;
        };
        let point = geometry.at(geometry.x_of(*moment), geometry.y_of(value)) + shift;
        if run.is_empty()
            && let Some(before) = last
            && !dash.is_empty()
        {
            // Across the gap the path ran on, cut out: its length still
            // counts against the dash.
            let period: f32 =
                dash.iter().sum::<f32>() * if dash.len() % 2 == 1 { 2.0 } else { 1.0 };
            phase = (phase + before.distance(point)).rem_euclid(period.max(f32::EPSILON));
        }
        run.push(point);
    }
    polyline(&painter, &run, LINE_WIDTH, colour, dash, phase);
}

/// Where the readings begin and the minutes before them end (`bounding`): a
/// dotted line down the plotting area in the axis' ink, with its words at
/// its head - before it where the minutes leave room, after it where not.
fn bounding(painter: &Painter, geometry: &Geometry, at: f64, frame: &Frame, words: &dyn Words) {
    let plot = geometry.plot;
    #[expect(clippy::cast_possible_truncation, reason = "a pixel position")]
    let x = geometry.canvas.min.x + round_half_up(geometry.x_of(at)) as f32;
    if x + 0.5 <= plot.min.x || x + 0.5 > plot.max.x {
        return;
    }
    let mut dots = Vec::new();
    let mut y = plot.min.y;
    while y < plot.max.y {
        dots.push(Rect::from_min_max(
            pos2(x, y),
            pos2(x + 1.0, (y + 1.0).min(plot.max.y)),
        ));
        y += 4.0;
    }
    pixels(painter, &dots, frame.ink);
    let text = Text::new(
        painter,
        words.chart_minutes(),
        Face::Body,
        AXIS_TYPE,
        0.0,
        frame.ink,
    );
    let line = x + 0.5;
    let before = line - 4.0 - text.width() >= plot.min.x;
    let left = if before {
        line - 4.0 - text.width()
    } else {
        line + 4.0
    };
    text.paint_on_baseline(painter, left, plot.min.y + 3.0 + em_ascent(AXIS_TYPE));
}

/// A hairline down from `top` to `bottom` in the pixel column at `x`, as a
/// canvas strokes one pixel wide at `x + 0.5`: half a pixel past either end,
/// so the two end pixels are covered by half.
fn upright(painter: &Painter, x: f32, top: f32, bottom: f32, colour: Color32) {
    let half = colour.gamma_multiply(0.5);
    pixels(
        painter,
        &[Rect::from_min_max(
            pos2(x, top + 1.0),
            pos2(x + 1.0, bottom),
        )],
        colour,
    );
    pixels(
        painter,
        &[
            Rect::from_min_max(pos2(x, top), pos2(x + 1.0, top + 1.0)),
            Rect::from_min_max(pos2(x, bottom), pos2(x + 1.0, bottom + 1.0)),
        ],
        half,
    );
}

/// A hairline across from `left` to `right` in the pixel row at `y`, as a
/// canvas strokes it at `y + 0.5`: half a pixel past either end.
fn flat(painter: &Painter, left: f32, right: f32, y: f32, colour: Color32) {
    let half = colour.gamma_multiply(0.5);
    pixels(
        painter,
        &[Rect::from_min_max(
            pos2(left + 1.0, y),
            pos2(right, y + 1.0),
        )],
        colour,
    );
    pixels(
        painter,
        &[
            Rect::from_min_max(pos2(left, y), pos2(left + 1.0, y + 1.0)),
            Rect::from_min_max(pos2(right, y), pos2(right + 1.0, y + 1.0)),
        ],
        half,
    );
}

/// Rectangles on whole pixels, filled exactly: one mesh, because egui draws
/// a rectangle a pixel thin as a line shortened by a quarter pixel at either
/// end, which leaves nothing of a dot.
fn pixels(painter: &Painter, rects: &[Rect], colour: Color32) {
    let mut mesh = egui::Mesh::default();
    for rect in rects {
        if rect.is_positive() {
            mesh.add_colored_rect(*rect, colour);
        }
    }
    if !mesh.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Role;
    use egui::epaint::ClippedShape;

    use super::*;
    use crate::charts::history::Line;
    use crate::charts::testing::{Slider, context, key, read, slider, texts, told};
    use crate::words::Speech;

    fn samples(count: usize) -> Samples {
        Samples {
            t: (0..count)
                .map(|at| {
                    #[expect(clippy::cast_precision_loss, reason = "a few thousand")]
                    let at = at as f64;
                    1_700_000_000.0 + at
                })
                .collect(),
            lines: vec![
                (0..count)
                    .map(|at| Some(f64::from(u32::try_from(at % 7).unwrap_or(0))))
                    .collect(),
            ],
        }
    }

    /// Drawn as measured: one column of the canvas per reading or more, and
    /// condensed only where the readings outnumber the columns.
    #[test]
    fn draws_the_readings_as_they_were_until_they_outnumber_the_columns() {
        let few = drawn(&samples(300), 481.0, None);
        assert!(!few.band && !few.condensed && few.t.len() == 300);
        let many = drawn(&samples(3600), 481.0, None);
        assert!(many.band && many.condensed && many.t.len() < 600);
    }

    /// Minutes in view make a band without calling it a span per pixel.
    #[test]
    fn minutes_before_the_readings_are_a_band_with_a_boundary() {
        let readings = samples(60);
        let minutes = Minutes {
            t: vec![1_700_000_000.0 - 120.0, 1_700_000_000.0 - 60.0],
            lines: vec![Span {
                mean: vec![Some(1.0), Some(2.0)],
                low: vec![Some(0.0), Some(1.0)],
                high: vec![Some(2.0), Some(3.0)],
            }],
        };
        let both = drawn(&readings, 481.0, Some(&minutes));
        assert!(both.band && !both.condensed);
        assert_eq!(both.boundary, Some(1_700_000_000.0));
        assert_eq!(both.t.len(), 62);
    }

    /// The chart of [`shown`], drawn on `ui`.
    fn show_the_chart(ui: &Ui) {
        use crate::charts::history::Line;
        use crate::words::{Speech, locale::Locale};
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let readings = samples(300);
        let minutes = Minutes {
            t: vec![1_700_000_000.0 - 120.0, 1_700_000_000.0 - 60.0],
            lines: vec![Span {
                mean: vec![Some(1.0), Some(2.0)],
                low: vec![Some(0.0), Some(1.0)],
                high: vec![Some(2.0), Some(3.0)],
            }],
        };
        let lines = [Line {
            id: "temp/0".to_owned(),
            name: "SYSTIN".to_owned(),
            slot: 2,
            uncoloured: false,
        }];
        let marks = [
            Mark {
                value: 6.0,
                label: "Notfall".to_owned(),
                tone: Tone::Bad,
                yields: true,
            },
            Mark {
                value: 5.5,
                label: "Ende".to_owned(),
                tone: Tone::Dim,
                yields: true,
            },
            Mark {
                value: 5.0,
                label: "Drosselt".to_owned(),
                tone: Tone::Faint,
                yields: false,
            },
        ];
        let moments = [Moment {
            at: 1_700_000_100_000,
            label: "Beste Leistung".to_owned(),
        }];
        let id = Id::NULL.with("chart");
        {
            let mut focus = Focus::default();
            hold_through_escape(ui, id);
            let chart = Chart {
                id,
                lines: &lines,
                span: 10.0,
                samples: &readings,
                coarse: Some(&minutes),
                kind: "temperature",
                marks: &marks,
                moments: Some(&moments),
                axis_reaches_marks: true,
                range: None,
                base: None,
                unit_size: 1.0,
                foot: (look::SPACE[5], 0.0, look::SPACE[3]),
            };
            let place = Rect::from_min_size(pos2(0.0, 0.0), vec2(480.5, 300.0));
            chart.show(
                ui,
                place.min,
                480.5,
                place,
                &look::DARK,
                &mut focus,
                &*speech,
            );
        }
    }

    /// The slider says which keys move it, and the
    /// picture is said in words before it - the summary, from when on it is
    /// a minute at a time, and the moments the time axis reaches.
    #[test]
    fn the_chart_says_its_keys_its_minutes_and_its_moments() {
        use egui::accesskit::Role;
        fn walk(
            node: &egui_kittest::kittest::AccessKitNode<'_>,
            into: &mut Vec<(Role, String, Option<String>)>,
        ) {
            for child in node.children() {
                into.push((
                    child.role(),
                    child.label().unwrap_or_default(),
                    child.description(),
                ));
                walk(&child, into);
            }
        }
        let ctx = context();
        let tree = crate::shell::access::tests::tree_of(&ctx, |ui| show_the_chart(ui));
        let mut nodes = Vec::new();
        walk(&tree.root(), &mut nodes);
        let speech = Speech::new(crate::words::locale::Locale::restore(
            Some("de"),
            None,
            "de-DE",
        ));
        let slider = nodes
            .iter()
            .find(|(role, _, _)| *role == Role::Slider)
            .unwrap_or_else(|| panic!("the slider in {nodes:#?}"));
        assert_eq!(slider.2.as_deref(), Some(speech.chart_keys()));
        let words = nodes
            .iter()
            .find(|(role, name, _)| {
                *role == Role::Label && name.starts_with(speech.chart_summary())
            })
            .map_or_else(
                || panic!("the chart in words in {nodes:#?}"),
                |(_, name, _)| name.clone(),
            );
        assert!(words.contains("je Minute zusammengefasst"), "{words}");
        assert!(words.contains("Markiert um "), "{words}");
        assert!(words.contains(": Beste Leistung."), "{words}");
    }

    /// A chart of five minutes with three marks, a moment and minutes before
    /// it, drawn at the top left; says what the keyboard put the crosshair
    /// on and how many shapes the box beside the crosshair took.
    fn shown(ctx: &egui::Context, time: f64, events: Vec<egui::Event>) -> (Keyed, usize) {
        use crate::charts::testing::frame;
        let id = Id::NULL.with("chart");
        let shapes = frame(ctx, time, events, |ui| {
            show_the_chart(ui);
            left_after(ui);
        });
        let readout = shapes
            .iter()
            .filter(|shape| {
                shape.clip_rect.max.x > 0.0 && matches!(shape.shape, egui::Shape::Rect(_))
            })
            .count();
        (
            ctx.data(|data| data.get_temp(id)).unwrap_or_default(),
            readout,
        )
    }

    /// egui lets go of the keyboard on Escape as the frame begins; the
    /// window gives it back to what held it (`Focus::begin`), and so does
    /// this, for a chart that held it the frame before.
    fn hold_through_escape(ui: &Ui, id: Id) {
        let escape = ui.input(|input| input.key_pressed(Key::Escape));
        ui.memory_mut(|memory| {
            if escape && memory.focused().is_none() && memory.had_focus_last_frame(id) {
                memory.request_focus(id);
            }
        });
    }

    /// Notes how many presses the frame's input still holds after the chart,
    /// for [`left`].
    fn left_after(ui: &Ui) {
        let left = ui.input(|input| {
            input
                .events
                .iter()
                .filter(|event| matches!(event, egui::Event::Key { pressed: true, .. }))
                .count()
        });
        ui.data_mut(|data| data.insert_temp(Id::NULL.with("left"), left));
    }

    /// How many presses the last frame left to what comes after the chart.
    fn left(ctx: &egui::Context) -> usize {
        ctx.data(|data| data.get_temp(Id::NULL.with("left")))
            .unwrap_or_default()
    }

    /// Where the crosshair's line is drawn among these shapes: the mesh one
    /// pixel wide and as tall as the plotting area.
    fn crosshair_at(shapes: &[ClippedShape]) -> Option<f32> {
        shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Mesh(mesh) => {
                let bounds = mesh.calc_bounds();
                ((bounds.width() - 1.0).abs() < 0.01 && (bounds.height() - 101.0).abs() < 0.01)
                    .then_some(bounds.min.x)
            }
            _ => None,
        })
    }

    #[test]
    fn the_crosshair_stands_on_the_reading_under_the_pointer() {
        use crate::charts::history::Line;
        use crate::charts::testing::{context, frame};
        use crate::words::{Speech, locale::Locale};
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let readings = samples(300);
        let lines = [Line {
            id: "temp/0".to_owned(),
            name: "SYSTIN".to_owned(),
            slot: 1,
            uncoloured: false,
        }];
        let ctx = context();
        for x in [100.0_f32, 250.0, 400.0] {
            // Twice: egui finds the chart under the pointer by where it
            // stood the frame before.
            let mut draw = |ui: &Ui| {
                let mut focus = Focus::default();
                let chart = Chart {
                    id: Id::NULL.with("under"),
                    lines: &lines,
                    span: 10.0,
                    samples: &readings,
                    coarse: None,
                    kind: "temperature",
                    marks: &[],
                    moments: None,
                    axis_reaches_marks: true,
                    range: None,
                    base: None,
                    unit_size: 1.0,
                    foot: (look::SPACE[5], 0.0, look::SPACE[3]),
                };
                let place = Rect::from_min_size(pos2(0.0, 0.0), vec2(480.5, 300.0));
                chart.show(
                    ui,
                    place.min,
                    480.5,
                    place,
                    &look::DARK,
                    &mut focus,
                    &*speech,
                );
            };
            frame(
                &ctx,
                f64::from(x),
                vec![egui::Event::PointerMoved(pos2(x, 60.0))],
                &mut draw,
            );
            let shapes = frame(&ctx, f64::from(x) + 0.01, vec![], &mut draw);
            let line = crosshair_at(&shapes).expect("a crosshair");
            // A reading every 1.37 px: the nearest is under the pointer to
            // within one.
            assert!((line - x).abs() <= 1.5, "{line} under {x}");
        }
    }

    #[test]
    fn the_keys_move_the_crosshair_a_reading_at_a_time_and_escape_takes_it_away() {
        use crate::charts::testing::{context, key};
        let ctx = context();
        shown(&ctx, 0.0, vec![]);
        ctx.memory_mut(|memory| memory.request_focus(Id::NULL.with("chart")));
        shown(&ctx, 0.1, vec![]);
        let (keyed, _) = shown(&ctx, 0.2, vec![key(Key::ArrowLeft)]);
        assert_eq!(keyed, Keyed(Some(1_700_000_299.0)));
        let (keyed, _) = shown(&ctx, 0.3, vec![key(Key::PageDown)]);
        assert_eq!(keyed, Keyed(Some(1_700_000_289.0)));
        // The keys it acts on are its own: nothing after
        // the chart in the frame reads them again.
        assert_eq!(left(&ctx), 0);
        let (keyed, _) = shown(&ctx, 0.4, vec![key(Key::Escape)]);
        assert_eq!(keyed, Keyed(None));
        assert_eq!(left(&ctx), 0, "Escape is the chart's");
        // A key it does nothing with stays the window's.
        shown(&ctx, 0.5, vec![key(Key::Enter)]);
        assert_eq!(left(&ctx), 1);
    }

    #[test]
    fn the_pointer_over_the_plotting_area_brings_the_box_of_words() {
        use crate::charts::testing::context;
        let ctx = context();
        let (_, without) = shown(&ctx, 0.0, vec![]);
        let (_, with) = shown(
            &ctx,
            0.1,
            vec![egui::Event::PointerMoved(pos2(200.0, 60.0))],
        );
        assert!(with > without, "{with} against {without}");
    }

    #[test]
    fn the_ticks_say_seconds_where_minutes_would_say_too_little() {
        let short = Scale {
            min: 0.0,
            max: 120.0,
        };
        let long = Scale {
            min: 0.0,
            max: 3600.0,
        };
        assert_eq!(clock_for(short, 60.0), Shape::Time);
        assert_eq!(clock_for(long, 30.0), Shape::Time);
        assert_eq!(clock_for(long, 600.0), Shape::ShortTime);
        assert_eq!(em_ascent(11.0), 9.0);
        assert_eq!(em_ascent(10.0), 8.0);
    }

    // The cases of a chart drawn: what it paints and what it tells a screen reader.

    fn speech() -> Speech {
        Speech::new(crate::words::locale::Locale::restore(
            Some("de"),
            None,
            "de-DE",
        ))
    }

    fn line(id: &str, name: &str, slot: usize) -> Line {
        Line {
            id: id.to_owned(),
            name: name.to_owned(),
            slot,
            uncoloured: false,
        }
    }

    /// A minute of readings from 10:00 on the first day of 1970, one per
    /// second, each line from its own reckoning.
    fn minute(lines: &[&dyn Fn(f64) -> f64]) -> Samples {
        Samples {
            t: (0..60).map(|at| 36_000.0 + f64::from(at)).collect(),
            lines: lines
                .iter()
                .map(|value| (0..60).map(|at| Some(value(f64::from(at)))).collect())
                .collect(),
        }
    }

    /// What a test hands a chart, owned.
    struct Props {
        lines: Vec<Line>,
        span: f64,
        samples: Samples,
        coarse: Option<Minutes>,
        kind: &'static str,
        marks: Vec<Mark>,
        moments: Option<Vec<Moment>>,
        axis_reaches_marks: bool,
        range: Option<(f64, f64)>,
        base: Option<f64>,
        unit_size: f64,
    }

    impl Props {
        /// The processor climbing from
        /// 40 degrees by half a degree a second, the graphics card idle at 35.
        fn climbing() -> Self {
            Self::of(
                vec![line("cpu", "Prozessor", 1), line("gpu", "Grafik", 2)],
                minute(&[&|at| 40.0 + at / 2.0, &|_| 35.0]),
                "temperature",
                10.0,
            )
        }

        fn of(lines: Vec<Line>, samples: Samples, kind: &'static str, span: f64) -> Self {
            Self {
                lines,
                span,
                samples,
                coarse: None,
                kind,
                marks: Vec::new(),
                moments: None,
                axis_reaches_marks: true,
                range: None,
                base: None,
                unit_size: 1.0,
            }
        }

        fn chart(&self) -> Chart<'_> {
            Chart {
                id: Id::NULL.with("props"),
                lines: &self.lines,
                span: self.span,
                samples: &self.samples,
                coarse: self.coarse.as_ref(),
                kind: self.kind,
                marks: &self.marks,
                moments: self.moments.as_deref(),
                axis_reaches_marks: self.axis_reaches_marks,
                range: self.range,
                base: self.base,
                unit_size: self.unit_size,
                foot: (look::SPACE[5], 0.0, look::SPACE[3]),
            }
        }

        /// Draws the chart 600 wide at the top left.
        fn draw(&self, ui: &Ui, words: &dyn Words) {
            let chart = self.chart();
            hold_through_escape(ui, chart.id);
            let mut focus = Focus::default();
            let place = Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 300.0));
            chart.show(ui, place.min, 600.0, place, &look::DARK, &mut focus, words);
            left_after(ui);
        }

        /// The labels of its value axis, lowest first.
        fn ticks(&self, words: &dyn Words) -> Vec<String> {
            let chart = self.chart();
            let shown = drawn(chart.samples, 600.0, chart.coarse);
            let y = chart.value_scale(&shown);
            chart
                .value_ticks(y, f64::from(PLOT_HEIGHT - PAD_TOP - TIME_AXIS), words)
                .into_iter()
                .map(|(_, said)| said)
                .collect()
        }
    }

    /// A German number back as one: "1.500,5" is 1500.5.
    fn number(text: &str) -> f64 {
        text.replace('.', "")
            .replace(',', ".")
            .parse()
            .unwrap_or(f64::NAN)
    }

    /// The chart drawn once on a fresh window: what it painted, and the
    /// tree a screen reader was told.
    fn once(props: &Props) -> (Vec<ClippedShape>, egui_kittest::kittest::State) {
        let speech = speech();
        told(&context(), 0.0, vec![], |ui| props.draw(ui, &*speech))
    }

    /// The picture in words before the chart.
    fn in_words(tree: &egui_kittest::kittest::State, words: &dyn Words) -> String {
        read(tree)
            .into_iter()
            .find(|(role, name, _)| *role == Role::Label && name.starts_with(words.chart_summary()))
            .map(|(_, name, _)| name)
            .unwrap_or_default()
    }

    /// How often `words` was painted.
    fn times(shapes: &[ClippedShape], words: &str) -> usize {
        texts(shapes)
            .iter()
            .filter(|(text, _)| text == words)
            .count()
    }

    /// The meshes painted in `colour` that lie in one row of pixels: the
    /// dashes of a mark, as the rectangles they are made of, left to right.
    fn level_in(shapes: &[ClippedShape], colour: Color32) -> Vec<Vec<Rect>> {
        shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Mesh(mesh)
                    if mesh.vertices.iter().all(|vertex| vertex.color == colour)
                        && (mesh.calc_bounds().height() - 1.0).abs() < 0.01 =>
                {
                    let mut rects: Vec<Rect> = mesh
                        .vertices
                        .chunks(4)
                        .map(|corners| {
                            Rect::from_points(
                                &corners.iter().map(|vertex| vertex.pos).collect::<Vec<_>>(),
                            )
                        })
                        .collect();
                    rects.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
                    Some(rects)
                }
                _ => None,
            })
            .collect()
    }

    /// Where egui's galley of a text puts its baseline under its top
    /// (`Text::galley_baseline`).
    fn baseline_of(shapes: &[ClippedShape], words: &str) -> Option<(Pos2, f32, f32)> {
        shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == words => {
                let own = text
                    .galley
                    .rows
                    .first()
                    .and_then(|row| row.glyphs.first().map(|glyph| row.pos.y + glyph.pos.y))
                    .unwrap_or_default();
                Some((text.pos, text.pos.y + own, text.galley.size().x))
            }
            _ => None,
        })
    }

    /// The plotting area of a chart drawn 600 wide at the top left.
    fn plotting_area() -> Rect {
        Rect::from_min_max(
            pos2(AXIS_WIDE, PAD_TOP),
            pos2(600.0 - PAD_RIGHT, PLOT_HEIGHT - TIME_AXIS),
        )
    }

    #[test]
    fn sums_up_every_line_for_a_screen_reader_and_is_no_live_region() {
        fn quiet(node: &egui_kittest::kittest::AccessKitNode<'_>) {
            for child in node.children() {
                assert_eq!(child.live(), egui::accesskit::Live::Off, "{child:?}");
                assert!(
                    !matches!(child.role(), Role::Status | Role::Alert),
                    "{child:?}"
                );
                quiet(&child);
            }
        }
        let speech = speech();
        let props = Props::climbing();
        let (_, tree) = once(&props);
        let said = in_words(&tree, &*speech);
        let means: Vec<&[Option<f64>]> = props.samples.lines.iter().map(Vec::as_slice).collect();
        let summaries = crate::charts::text::summarize(&means, props.span / 10.0);
        assert!(said.starts_with(speech.chart_summary()), "{said}");
        for (summary, name) in summaries.iter().zip(["Prozessor", "Grafik"]) {
            let line = speech.chart_line_summary(name, summary, "temperature");
            assert!(said.contains(&line), "{line} in {said}");
        }
        // The words say the direction the picture shows.
        assert!(
            said.contains("steigend") && said.contains("gleichbleibend"),
            "{said}"
        );
        // A summary that changed every cycle would be read every cycle: no
        // node of the chart is a live region.
        quiet(&tree.root());
    }

    /// The chart with the keyboard on it, a frame drawn after `events`: what
    /// its slider tells.
    fn keyed_slider(
        ctx: &egui::Context,
        props: &Props,
        time: f64,
        events: Vec<egui::Event>,
    ) -> Slider {
        let speech = speech();
        let (_, tree) = told(ctx, time, events, |ui| props.draw(ui, &*speech));
        slider(&tree).expect("the slider")
    }

    /// A window with the chart drawn and the keyboard on it.
    fn focused(props: &Props) -> egui::Context {
        let ctx = context();
        keyed_slider(&ctx, props, 0.0, vec![]);
        ctx.memory_mut(|memory| memory.request_focus(Id::NULL.with("props")));
        keyed_slider(&ctx, props, 0.1, vec![]);
        ctx
    }

    #[test]
    fn reads_out_the_crosshair_after_a_key_and_goes_quiet_again_on_escape() {
        let speech = speech();
        let props = Props::climbing();
        let ctx = focused(&props);
        let at_rest = keyed_slider(&ctx, &props, 0.2, vec![]);
        assert_eq!(at_rest.name.as_deref(), Some(speech.chart_read()));
        assert_eq!(at_rest.value.as_deref(), Some(speech.chart_read_none()));

        let end = keyed_slider(&ctx, &props, 0.3, vec![key(Key::End)]);
        // The newest reading: the moment, then each line by name.
        let said = end.value.unwrap_or_default();
        assert!(said.contains("Prozessor 69,5 °C"), "{said}");
        assert!(said.contains("Grafik 35,0 °C"), "{said}");
        assert_eq!(end.now, Some(59.0));

        let home = keyed_slider(&ctx, &props, 0.4, vec![key(Key::Home)]);
        let said = home.value.unwrap_or_default();
        assert!(said.contains("Prozessor 40,0 °C"), "{said}");
        assert_eq!(home.now, Some(0.0));

        let away = keyed_slider(&ctx, &props, 0.5, vec![key(Key::Escape)]);
        assert_eq!(away.value.as_deref(), Some(speech.chart_read_none()));
        assert_eq!(away.now, Some(0.0));
    }

    #[test]
    fn lets_go_of_what_a_key_chose_when_the_focus_leaves() {
        let speech = speech();
        let props = Props::climbing();
        let ctx = focused(&props);
        let end = keyed_slider(&ctx, &props, 0.2, vec![key(Key::End)]);
        assert_ne!(end.value.as_deref(), Some(speech.chart_read_none()));
        ctx.memory_mut(|memory| memory.request_focus(Id::NULL.with("elsewhere")));
        let left = keyed_slider(&ctx, &props, 0.3, vec![]);
        assert_eq!(left.value.as_deref(), Some(speech.chart_read_none()));
    }

    #[test]
    fn takes_the_key_that_moves_it_away_from_the_window() {
        let props = Props::climbing();
        let ctx = focused(&props);
        let speech = speech();
        crate::charts::testing::frame(&ctx, 0.2, vec![key(Key::End)], |ui| {
            props.draw(ui, &*speech);
        });
        assert_eq!(left(&ctx), 0);
    }

    #[test]
    fn says_nothing_new_when_the_pointer_moves_only_when_a_key_does() {
        let props = Props::climbing();
        let ctx = focused(&props);
        let said = keyed_slider(&ctx, &props, 0.2, vec![key(Key::End)]).value;
        let moved = keyed_slider(
            &ctx,
            &props,
            0.3,
            vec![egui::Event::PointerMoved(pos2(200.0, 60.0))],
        );
        let moved_on = keyed_slider(
            &ctx,
            &props,
            0.4,
            vec![egui::Event::PointerMoved(pos2(400.0, 60.0))],
        );
        // A value text that followed the mouse would be read out under it.
        assert_eq!(moved.value, said);
        assert_eq!(moved_on.value, said);
    }

    #[test]
    fn has_room_for_five_digits_and_a_point_and_no_more() {
        // 48 px of axis, less the tick and the gap (`AXIS_ROOM`): the room a
        // label is right-aligned in, before the tick.
        assert!((AXIS_WIDE - TICK_LONG - AXIS_GAP - 39.0).abs() < f32::EPSILON);
    }

    const MIB: f64 = 1_048_576.0;

    /// A minute of a line: received climbing to 2,4 MiB/s, sent a trickle.
    fn rates(unit: Option<f64>) -> Props {
        let mut props = Props::of(
            vec![line("in", "Empfangen", 1), line("out", "Gesendet", 2)],
            minute(&[&|at| round_half_up(at / 59.0 * 2.4 * MIB), &|_| 3_000.0]),
            "throughput",
            128.0 * 1024.0,
        );
        if let Some(per) = unit {
            props.unit_size = per;
        }
        props
    }

    #[test]
    fn labels_its_ticks_in_bytes_where_it_is_handed_no_unit() {
        let speech = speech();
        let ticks = rates(None).ticks(&*speech);
        // The state this guards: the top of the axis is a number
        // of seven digits and two points.
        let top = ticks
            .iter()
            .map(|tick| number(tick))
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(top >= 2_000_000.0, "{ticks:?}");
        assert!(
            ticks.iter().map(String::len).max().unwrap_or_default() >= 9,
            "{ticks:?}"
        );
    }

    #[test]
    fn labels_them_in_the_unit_it_is_handed_at_round_numbers_of_it() {
        let speech = speech();
        let unit = crate::charts::axis_unit::axis_unit_of(speech.locale(), "throughput", 2.4 * MIB);
        assert_eq!(unit.named, "MiB/s");
        let ticks = rates(Some(unit.per)).ticks(&*speech);
        // Nought to two and a half mebibytes in halves, not 0, 0,48, 0,95.
        assert!(ticks.len() >= 3, "{ticks:?}");
        assert_eq!(ticks[0], "0");
        for tick in &ticks {
            let halves = number(tick) * 2.0;
            assert!((halves - halves.round()).abs() < 1e-9, "{tick} is no half");
            assert!(tick.chars().count() <= 3, "{tick}");
        }
        assert!(
            ticks
                .iter()
                .map(|tick| number(tick))
                .all(|tick| tick <= 3.0)
        );
        // And no two of them alike.
        let mut alike = ticks.clone();
        alike.dedup();
        assert_eq!(alike.len(), ticks.len());
    }

    #[test]
    fn keeps_the_summary_and_the_crosshair_in_each_reading_s_own_unit() {
        let speech = speech();
        let unit = crate::charts::axis_unit::axis_unit_of(speech.locale(), "throughput", 2.4 * MIB);
        let props = rates(Some(unit.per));
        let ctx = focused(&props);
        // One moment and one line at a time: the unit beside each number says
        // what it is, and a trickle is not rounded away to "0 MiB/s".
        let said = keyed_slider(&ctx, &props, 0.2, vec![key(Key::End)])
            .value
            .unwrap_or_default();
        assert!(said.contains("Empfangen 2,4 MiB/s"), "{said}");
        assert!(said.contains("Gesendet 3 KiB/s"), "{said}");
        let (_, tree) = told(&ctx, 0.3, vec![], |ui| props.draw(ui, &*speech));
        let summary = in_words(&tree, &*speech);
        assert!(summary.contains("Gesendet: jetzt 3 KiB/s"), "{summary}");
    }

    /// A minute of a clock that lies between these two, as a graphics
    /// unit's page draws one.
    fn between(low: f64, high: f64, span: f64) -> Props {
        Props::of(
            vec![line("clock", "Takt", 2)],
            minute(&[&move |at| low + ((high - low) * (at % 20.0)) / 19.0]),
            "clock",
            span,
        )
    }

    #[test]
    fn begins_at_the_reading_it_is_handed_and_ends_over_the_highest() {
        let speech = speech();
        let mut props = between(350.0, 1150.0, 200.0);
        props.base = Some(0.0);
        let ticks: Vec<f64> = props
            .ticks(&*speech)
            .iter()
            .map(|tick| number(tick))
            .collect();
        assert!(ticks[0].abs() < f64::EPSILON, "{ticks:?}");
        // Up to the highest reading and a little air, not far past it.
        let top = ticks.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert!((1000.0..=1300.0).contains(&top), "{ticks:?}");
    }

    #[test]
    fn gives_way_to_a_range_that_states_both_ends() {
        let speech = speech();
        let mut props = between(2.0, 9.0, 10.0);
        props.base = Some(0.0);
        props.range = Some((0.0, 100.0));
        let ticks: Vec<f64> = props
            .ticks(&*speech)
            .iter()
            .map(|tick| number(tick))
            .collect();
        assert!(ticks[0].abs() < f64::EPSILON, "{ticks:?}");
        let top = ticks.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert!((top - 100.0).abs() < f64::EPSILON, "{ticks:?}");
    }

    /// A rail at 3.3 V that wanders by a few hundredths: its ticks stand
    /// five hundredths apart and say so, rather than "3,3" and "3,4" for 3.3
    /// and 3.35.
    #[test]
    fn writes_a_tick_to_as_many_places_as_the_step_between_the_ticks_has() {
        let speech = speech();
        let props = between(3.28, 3.36, 0.1);
        assert_eq!(props.ticks(&*speech), ["3,3", "3,35"]);
        let degrees = Props::climbing();
        assert_eq!(degrees.ticks(&*speech), ["40", "60"]);
    }

    /// A minute between 50 and 100 (an axis from about 44 to 106) with
    /// these marks, which the axis need not reach.
    fn hot(marks: Vec<Mark>) -> Props {
        let mut props = Props::of(
            vec![line("cpu", "Prozessor", 1)],
            minute(&[&|at| 50.0 + (50.0 * at) / 59.0]),
            "temperature",
            10.0,
        );
        props.marks = marks;
        props.axis_reaches_marks = false;
        props
    }

    fn mark(value: f64, label: &str, tone: Tone, yields: bool) -> Mark {
        Mark {
            value,
            label: label.to_owned(),
            tone,
            yields,
        }
    }

    #[test]
    fn draws_a_mark_that_does_not_yield_dashed_its_label_above_the_right_hand_end() {
        let props = hot(vec![
            mark(95.0, "Eintritt 95 °C", Tone::Bad, false),
            mark(85.0, "Austritt 85 °C", Tone::Dim, false),
        ]);
        let (shapes, _) = once(&props);
        let plot = plotting_area();
        let bottom_below = AXIS_TYPE - em_ascent(AXIS_TYPE);
        for (label, colour) in [
            ("Eintritt 95 °C", look::DARK.bad),
            ("Austritt 85 °C", look::DARK.ink_dim),
        ] {
            assert_eq!(times(&shapes, label), 1, "{label}");
            // Dashed four and three, a level line from the left edge to the
            // right.
            let levels = level_in(&shapes, colour);
            assert_eq!(levels.len(), 1, "{label}");
            let dashes = &levels[0];
            assert!((dashes[0].min.x - plot.min.x).abs() < 0.01, "{label}");
            assert!((dashes[0].width() - 4.0).abs() < 0.01, "{label}");
            assert!(
                (dashes[1].min.x - dashes[0].max.x - 3.0).abs() < 0.01,
                "{label}"
            );
            assert!(
                dashes[dashes.len() - 1].max.x <= plot.max.x + 0.01,
                "{label}"
            );
            assert!(dashes[dashes.len() - 1].max.x > plot.max.x - 7.0, "{label}");
            // The label: the foot of its line box three above the line, its
            // right end four in from the line's.
            let line = dashes[0].center().y;
            let (at, baseline, wide) = baseline_of(&shapes, label).expect("written");
            assert!((at.x + wide - (plot.max.x - 4.0)).abs() < 0.01, "{label}");
            assert!(
                (baseline + bottom_below - (line - 3.0)).abs() < 0.01,
                "{label}"
            );
        }
    }

    #[test]
    fn draws_no_mark_the_axis_does_not_reach_and_stretches_no_axis_for_one() {
        let props = hot(vec![
            mark(100.0, "inside", Tone::Dim, false),
            mark(140.0, "far above", Tone::Bad, false),
            mark(10.0, "far below", Tone::Dim, false),
        ]);
        let (shapes, _) = once(&props);
        assert_eq!(times(&shapes, "inside"), 1);
        assert_eq!(times(&shapes, "far above"), 0);
        assert_eq!(times(&shapes, "far below"), 0);
        let chart = props.chart();
        let scale = chart.value_scale(&drawn(chart.samples, 600.0, None));
        assert!(scale.max < 140.0 && scale.min > 10.0, "{scale:?}");
    }

    /// The processor's hour on a notebook that throttles at 92 °C, with
    /// the rule entering at 105 and leaving at 95: the marks as
    /// `hour_marks_of` gives them, the axis left to
    /// the readings, a minute from `from` to `to`.
    fn processor_hour(from: f64, to: f64) -> Props {
        let speech = speech();
        let cpu: hwcockpit_ipc::ProcessorInfo = serde_json::from_value(serde_json::json!({
            "vendor": "intel", "brand": "Core", "family": 6, "model": 1,
            "sensor": "cpu/0/temp/package", "reading": "package",
            "throttle_celsius": 92, "tj_max_celsius": 110,
            "module": { "name": "IntelMSR", "release": "PawnIO.Modules 0.2.3" },
        }))
        .unwrap_or_else(|error| panic!("{error}"));
        let rule: hwcockpit_ipc::EmergencyInfo = serde_json::from_value(serde_json::json!({
            "sources": ["cpu/0/temp/package"], "basis": "near_limit",
            "enter_celsius": 105, "exit_celsius": 95, "hold_s": 10,
        }))
        .unwrap_or_else(|error| panic!("{error}"));
        let mut props = Props::of(
            vec![line("cpu", "Paket", 1)],
            minute(&[&|at| from + (to - from) * at / 59.0]),
            "temperature",
            10.0,
        );
        props.marks = crate::processor::hour_marks_of(&cpu, Some(&rule), &*speech);
        props.axis_reaches_marks = false;
        props
    }

    /// "Draws none in an idle hour, and
    /// leaves the axis to the readings": nowhere near the rule, and not
    /// squeezed under it.
    #[test]
    fn draws_none_of_the_processor_s_marks_in_an_idle_hour_and_leaves_the_axis_to_the_readings() {
        let speech = speech();
        let props = processor_hour(45.0, 60.0);
        let ticks: Vec<f64> = props
            .ticks(&*speech)
            .iter()
            .map(|tick| number(tick))
            .collect();
        assert!(
            ticks.iter().all(|tick| (40.0..=70.0).contains(tick)),
            "{ticks:?}"
        );
        let (shapes, _) = once(&props);
        for label in ["Eintritt 105 °C", "Austritt 95 °C", "Drosselpunkt 92 °C"] {
            assert_eq!(times(&shapes, label), 0, "{label}");
        }
    }

    /// "draws the throttling point alone in an hour that reaches it and not
    /// the rule": up to 92,5 °C the axis ends under 94,5, so the rule's exit
    /// at 95 is off the picture.
    #[test]
    fn draws_the_throttling_point_alone_in_an_hour_that_reaches_it_and_not_the_rule() {
        let speech = speech();
        let props = processor_hour(60.0, 92.5);
        let (shapes, _) = once(&props);
        assert_eq!(times(&shapes, "Drosselpunkt 92 °C"), 1);
        assert_eq!(times(&shapes, "Eintritt 105 °C"), 0);
        let top = props
            .ticks(&*speech)
            .iter()
            .map(|tick| number(tick))
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(top <= 100.0, "{top}");
    }

    #[test]
    fn dots_a_mark_in_the_faint_tone() {
        let props = hot(vec![mark(92.0, "Drosselpunkt 92 °C", Tone::Faint, true)]);
        let (shapes, _) = once(&props);
        let levels = level_in(&shapes, look::DARK.ink_faint);
        assert_eq!(levels.len(), 1);
        let dots = &levels[0];
        assert!((dots[0].width() - 1.0).abs() < 0.01);
        assert!((dots[1].min.x - dots[0].max.x - 3.0).abs() < 0.01);
    }

    /// Three minutes before the climbing minute, which begins on the minute;
    /// or none at all, as from a service that keeps none.
    fn minuted(kept: bool) -> Props {
        let mut props = Props::climbing();
        props.coarse = Some(if kept {
            Minutes {
                t: vec![35_820.0, 35_880.0, 35_940.0],
                lines: vec![
                    Span {
                        mean: vec![Some(38.0), Some(39.0), Some(40.0)],
                        low: vec![Some(37.0), Some(38.0), Some(39.0)],
                        high: vec![Some(39.0), Some(52.0), Some(41.0)],
                    },
                    Span {
                        mean: vec![Some(35.0), None, Some(35.0)],
                        low: vec![Some(35.0), None, Some(35.0)],
                        high: vec![Some(35.0), None, Some(35.0)],
                    },
                ],
            }
        } else {
            Minutes {
                t: Vec::new(),
                lines: vec![Span::default(), Span::default()],
            }
        });
        props
    }

    #[test]
    fn marks_the_boundary_on_the_canvas_and_says_from_when_on_it_is_minutes() {
        let speech = speech();
        let (shapes, tree) = once(&minuted(true));
        assert_eq!(times(&shapes, speech.chart_minutes()), 1);
        let clock = speech.locale().moment(36_000_000, Shape::ShortTime);
        assert_eq!(clock.len(), 5, "{clock}");
        let said = in_words(&tree, &*speech);
        assert!(said.contains(&speech.chart_minutes_said(&clock)), "{said}");
        // The minutes are a band of their own, no span per pixel.
        assert_eq!(times(&shapes, speech.chart_band()), 0);
    }

    #[test]
    fn says_and_draws_nothing_of_minutes_where_none_are_in_view() {
        let speech = speech();
        let (shapes, tree) = once(&minuted(false));
        assert_eq!(times(&shapes, speech.chart_minutes()), 0);
        let after = speech.chart_minutes_said("@");
        let tail = after.split('@').nth(1).unwrap_or("@");
        let said = in_words(&tree, &*speech);
        assert!(!said.is_empty() && !said.contains(tail), "{said}");
    }

    /// Half a minute into the climbing minute, and an hour before it.
    fn inside() -> Moment {
        Moment {
            at: 36_030_000,
            label: "Beste Leistung".to_owned(),
        }
    }

    fn outside() -> Moment {
        Moment {
            at: 32_400_000,
            label: "Ausbalanciert".to_owned(),
        }
    }

    fn momented(moments: Option<Vec<Moment>>) -> Props {
        let mut props = Props::climbing();
        props.moments = moments;
        props
    }

    #[test]
    fn draws_a_moment_inside_the_time_axis_as_an_upright_line_with_its_label_at_the_head() {
        let (shapes, _) = once(&momented(Some(vec![inside()])));
        let (plain, _) = once(&momented(None));
        let plot = plotting_area();
        assert_eq!(times(&shapes, "Beste Leistung"), 1);
        // Upright: one column of pixels in the stronger rule, from the top of
        // the plotting area down to its foot - the one the chart without the
        // moment does not draw, as the grid of the time axis is the same
        // colour here and one of its lines stands where the moment does.
        let uprights = |shapes: &[ClippedShape]| -> Vec<Rect> {
            shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Mesh(mesh)
                        if mesh
                            .vertices
                            .iter()
                            .all(|vertex| vertex.color == look::DARK.rule) =>
                    {
                        let bounds = mesh.calc_bounds();
                        ((bounds.width() - 1.0).abs() < 0.01 && bounds.height() > 50.0)
                            .then_some(bounds)
                    }
                    _ => None,
                })
                .collect()
        };
        let mut upright = uprights(&shapes);
        for grid in uprights(&plain) {
            if let Some(at) = upright.iter().position(|each| *each == grid) {
                upright.remove(at);
            }
        }
        assert_eq!(upright.len(), 1, "{upright:?}");
        let column = upright[0];
        assert!((column.min.y - 1.0 - plot.min.y).abs() < 0.01, "{column:?}");
        assert!((column.max.y - plot.max.y).abs() < 0.01, "{column:?}");
        // The label at the head, the top of its line box three under the
        // top, three after the line.
        let (at, baseline, _) = baseline_of(&shapes, "Beste Leistung").expect("written");
        assert!((at.x - (column.center().x + 3.0)).abs() < 0.01, "{at:?}");
        assert!((baseline - em_ascent(10.0) - (plot.min.y + 3.0)).abs() < 0.01);
    }

    #[test]
    fn names_the_moments_it_draws_for_a_screen_reader_and_only_those() {
        let speech = speech();
        let (shapes, tree) = once(&momented(Some(vec![inside(), outside()])));
        assert_eq!(times(&shapes, "Beste Leistung"), 1);
        assert_eq!(times(&shapes, "Ausbalanciert"), 0);
        let clock = |ms: u64| speech.locale().moment(ms, Shape::ShortTime);
        let said = in_words(&tree, &*speech);
        assert!(
            said.contains(&speech.chart_moment(&clock(36_030_000), "Beste Leistung")),
            "{said}"
        );
        assert!(
            !said.contains(&speech.chart_moment(&clock(32_400_000), "Ausbalanciert")),
            "{said}"
        );
    }

    #[test]
    fn draws_a_chart_handed_no_moments_or_none_inside_its_time_call_for_call_as_before() {
        let speech = speech();
        let (plain, tree) = once(&momented(None));
        let (none, _) = once(&momented(Some(Vec::new())));
        let (away, _) = once(&momented(Some(vec![outside()])));
        assert_eq!(none, plain);
        assert_eq!(away, plain);
        let prefix = speech.chart_moment("@", "");
        let before = prefix.split('@').next().unwrap_or("@");
        assert!(!in_words(&tree, &*speech).contains(before));
    }

    /// Each line in the colour of its slot,
    /// and nothing in a slot that was not asked for.
    #[test]
    fn paints_each_line_in_the_colour_of_its_slot() {
        let mut props = Props::climbing();
        props.lines[1].slot = 3;
        let (shapes, _) = once(&props);
        let stroked: Vec<Color32> = shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Path(path) => match path.stroke.color {
                    egui::epaint::ColorMode::Solid(colour) => Some(colour),
                    egui::epaint::ColorMode::UV(_) => None,
                },
                egui::Shape::LineSegment { stroke, .. } => Some(stroke.color),
                _ => None,
            })
            .collect();
        let series = |slot: usize| series_of(slot, &look::DARK);
        assert!(stroked.contains(&series(1)));
        assert!(stroked.contains(&series(3)));
        assert!(!stroked.contains(&series(2)));
    }
}
