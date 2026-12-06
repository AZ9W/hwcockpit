// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The small hour with an axis, on the
//! overview's cards of the processor and a graphics unit and under the
//! figure of a field on those devices' pages (decided 2026-10-13).
//!
//! A column of two figures at the left, the drawing beside it over its
//! hairlines, and the time under it - "vor 60 min" at the left, "jetzt" at
//! the right, and the newest moment's label between them where it fits. A
//! pointer over the drawing, or the keys of a slider with the focus on it,
//! put a mark on the nearest point - a hairline, a dot, and the reading with
//! its moment in a label under the drawing, which takes the place of the
//! time while it stands.
//!
//! A further line on the same axis ([`Also`], [`show_with`]): the overview's
//! network card draws both directions of an interface in one small hour,
//! the received with its fills and the sent as a dashed line over it (asked
//! for on 2026-11-22).

use egui::{
    Color32, CornerRadius, CursorIcon, Id, Key, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use super::hourchart::{HourChart, HourMoment, clock, label_left, mark_of, picked_at};
use super::marks::Moment;
use super::spark::{Frame, Stop};
use super::sparkline::{self, Look};
use super::text::{Steer, nearest, steered};
use crate::look::{self, Palette, size};
use crate::shell::focus::{Focus, Ring};
use crate::shell::text::{Face, Text};
use crate::words::Words;
use crate::words::shared::MISSING;

/// How high the drawing is where nothing else is set.
pub(crate) const HEIGHT: f32 = 40.0;

/// How tall the line of time under the drawing stands (`show_lines`
/// draws it there, `times`): what a caller that reckons its own box
/// needs beside the drawing's own height.
pub(crate) fn times_line() -> f32 {
    (size::CAPS * 1.2 * 64.0).floor() / 64.0
}

/// How far the newest moment's label keeps off the two ends of the time
/// (`MOMENT_AIR`).
const MOMENT_AIR: f32 = 8.0;

/// Where the mark stands, kept from frame to frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Held {
    #[default]
    Nothing,
    /// By the pointer, at a share of the drawing's width.
    Pointer(f32),
    /// By the keys, on a moment.
    Key(f64),
}

/// What is handed in besides the chart.
pub(crate) struct Spec<'a> {
    pub(crate) id: Id,
    pub(crate) chart: &'a HourChart,
    pub(crate) frame: Frame,
    pub(crate) colour: Color32,
    pub(crate) moments: &'a [Moment],
    /// Writes a reading with its unit, for the mark's label.
    pub(crate) say: &'a dyn Fn(f64) -> String,
}

/// A further line on the drawing of a small hour (`Also`), drawn on the
/// spec's axis - its chart worked out on the same scale, which the caller
/// sees to - as a line without its fills, in its colour and its dash: the
/// overview's network card draws what was sent beside what was received
/// (asked for on 2026-11-22). The mark puts a dot on it as well, and its
/// label says its reading after the spec's, a dash where it has none at
/// that moment; a screen reader is told its hour after the spec's.
pub(crate) struct Also<'a> {
    pub(crate) chart: &'a HourChart,
    pub(crate) colour: Color32,
    pub(crate) dash: &'static [f32],
    /// Writes a reading with its unit, for the mark's label.
    pub(crate) say: &'a dyn Fn(f64) -> String,
}

/// Draws the small hour in `rect`'s width from its top, and says how tall it
/// came out; nothing at all for an hour without a line.
pub(crate) fn show(
    ui: &Ui,
    rect: Rect,
    spec: &Spec<'_>,
    palette: &Palette,
    focus: &mut Focus,
    words: &dyn Words,
) -> f32 {
    show_drawn(ui, rect, spec, (HEIGHT, &[]), palette, focus, words)
}

/// The same, the drawing `drawn.0` high and its line in the dash
/// `drawn.1`: the opened row of the outputs' page draws its two hours 72 px
/// high, the speed's dashed.
pub(crate) fn show_drawn(
    ui: &Ui,
    rect: Rect,
    spec: &Spec<'_>,
    drawn: (f32, &'static [f32]),
    palette: &Palette,
    focus: &mut Focus,
    words: &dyn Words,
) -> f32 {
    show_lines(ui, rect, spec, drawn, &[], palette, focus, words)
}

/// The same with further lines on its drawing ([`Also`]), the spec's line
/// in the dash `dash`.
#[expect(
    clippy::too_many_arguments,
    reason = "the hour's place, its lines and the frame's state"
)]
pub(crate) fn show_with(
    ui: &Ui,
    rect: Rect,
    spec: &Spec<'_>,
    dash: &'static [f32],
    also: &[Also<'_>],
    palette: &Palette,
    focus: &mut Focus,
    words: &dyn Words,
) -> f32 {
    show_lines(ui, rect, spec, (HEIGHT, dash), also, palette, focus, words)
}

#[expect(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    reason = "the axis, the drawing, the mark and the time in the order they stand"
)]
fn show_lines(
    ui: &Ui,
    rect: Rect,
    spec: &Spec<'_>,
    drawn: (f32, &'static [f32]),
    also: &[Also<'_>],
    palette: &Palette,
    focus: &mut Focus,
    words: &dyn Words,
) -> f32 {
    let (height, dash) = drawn;
    let chart = spec.chart;
    if chart.runs.is_empty() {
        return 0.0;
    }
    let painter = ui.painter();
    // The column of figures, `room` characters of the mono type wide.
    let zero = Text::new(painter, "0", Face::Mono, size::CAPS, 0.0, palette.ink_faint);
    #[expect(clippy::cast_precision_loss, reason = "a handful of characters")]
    let axis_wide = chart
        .axis
        .as_ref()
        .map_or(0.0, |axis| axis.room as f32 * zero.width());
    let hour = Rect::from_min_size(
        pos2(rect.min.x + axis_wide + look::SPACE[2], rect.min.y),
        vec2((rect.width() - axis_wide - look::SPACE[2]).max(0.0), height),
    );
    let response = ui
        .interact(hour, spec.id, Sense::click())
        .on_hover_cursor(CursorIcon::Crosshair);
    let focused = focus.stop(ui, &response, Ring::around(hour, 0.0));
    // Its drawing is read no further: the slider says it (below). Nor is
    // the column of figures beside it, hidden from a screen reader: the
    // sentence the slider is described by has both with their unit.
    crate::shell::access::hidden(ui, hour);
    crate::shell::access::hidden(
        ui,
        Rect::from_min_max(
            pos2(rect.min.x, hour.min.y - size::CAPS),
            pos2(hour.min.x, hour.max.y + size::CAPS),
        ),
    );
    let mut held: Held = ui.data(|data| data.get_temp(spec.id)).unwrap_or_default();
    let moments_of = |chart: &HourChart| {
        chart
            .stops
            .iter()
            .map(|stop| stop.moment)
            .collect::<Vec<f64>>()
    };
    if let Some(pointer) = response.hover_pos() {
        held = Held::Pointer(((pointer.x - hour.min.x) / hour.width().max(1.0)).clamp(0.0, 1.0));
    } else if matches!(held, Held::Pointer(_)) {
        held = Held::Nothing;
    }
    if focused {
        let index = match held {
            Held::Key(moment) => nearest(&moments_of(chart), moment),
            _ => None,
        };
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
        // A key it acts on is the chart's alone: a key that moves where there is a stop to
        // move to, and Escape only while there is a mark to let go of -
        // otherwise it is the window's, which closes things with it.
        if let Some((key, shift)) = pressed {
            match steered(key, shift, index, chart.stops.len()) {
                Some(Steer::Away) => {
                    if held != Held::Nothing {
                        crate::charts::text::take_key(ui, key);
                    }
                    held = Held::Nothing;
                }
                Some(Steer::To(to)) => {
                    if let Some(stop) = chart.stops.get(to) {
                        held = Held::Key(stop.moment);
                        crate::charts::text::take_key(ui, key);
                    }
                }
                None => {}
            }
        }
    } else if matches!(held, Held::Key(_)) {
        held = Held::Nothing;
    }
    ui.data_mut(|data| data.insert_temp(spec.id, held));
    let index = match held {
        Held::Nothing => None,
        Held::Pointer(share) => picked_at(&chart.stops, f64::from(share) * spec.frame.width),
        Held::Key(moment) => nearest(&moments_of(chart), moment),
    };
    let mut mark = mark_of(chart, spec.frame, index, spec.say, words);
    // The further lines' points at the mark's moment - the same slab of the
    // same moments, where the line has a reading there - and the mark's
    // label with their readings after the spec's.
    let picked = index.and_then(|index| chart.stops.get(index)).copied();
    let beside: Vec<Option<Stop>> = also
        .iter()
        .map(|line| {
            picked.and_then(|stop| {
                line.chart
                    .stops
                    .iter()
                    .find(|other| (other.moment - stop.moment).abs() < 1e-6)
                    .copied()
            })
        })
        .collect();
    if let (Some(mark), Some(stop)) = (mark.as_mut(), picked)
        && !also.is_empty()
    {
        let mut parts = vec![(spec.say)(stop.value)];
        parts.extend(also.iter().zip(&beside).map(|(line, other)| {
            other.map_or_else(|| MISSING.to_owned(), |other| (line.say)(other.value))
        }));
        parts.push(clock(words, stop.moment));
        mark.said = parts.join(" · ");
    }

    // The figures, right-aligned in their column, each centred on its place.
    if let Some(axis) = &chart.axis {
        for line in &axis.lines {
            #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
            let y = hour.min.y + hour.height() * (*line / 100.0) as f32;
            painter.rect_filled(
                Rect::from_min_max(pos2(hour.min.x, y - 0.5), pos2(hour.max.x, y + 0.5)),
                0.0,
                // The rules: lines of a scale, `GrayText` in a contrast theme.
                palette.secondary(palette.rule),
            );
        }
        for figure in &axis.figures {
            #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
            let middle = hour.min.y + hour.height() * (figure.at / 100.0) as f32;
            let text = Text::new(
                painter,
                &figure.text,
                Face::Mono,
                size::CAPS,
                0.0,
                palette.ink_faint,
            );
            text.paint_in_line(
                painter,
                pos2(
                    rect.min.x + axis_wide - text.width(),
                    middle - size::CAPS / 2.0,
                ),
                size::CAPS,
            );
        }
    }
    sparkline::paint(
        painter,
        hour,
        &chart.runs,
        spec.frame,
        Look {
            base: 0.22,
            band: 0.12,
            stroke: 2.0,
            dash,
            ..Look::plain(spec.colour, true)
        },
    );
    // The newest reading, where the line reaches "jetzt": a small dot, so the
    // end that follows the figure every second is seen as the end - smaller
    // than the mark's dot (3.5 px), which can stand on the same point.
    if let Some(at) = newest_at(chart, spec.frame, hour) {
        painter.circle_filled(at, NEWEST_DOT + 1.0, palette.bg_panel);
        painter.circle_filled(at, NEWEST_DOT, palette.mark(spec.colour));
    }
    for line in also {
        sparkline::paint(
            painter,
            hour,
            &line.chart.runs,
            spec.frame,
            Look {
                stroke: 2.0,
                dash: line.dash,
                ..Look::plain(line.colour, false)
            },
        );
    }
    let across = super::hourchart::moments_across(chart, spec.frame, spec.moments, words);
    // A slider along the hour, named `CHART_READ`: described by the hour in
    // words with the moments across it, and by the keys that move it; its
    // value the mark a key put on a reading, and where it stands among them.
    let described = std::iter::once(chart.summary.clone())
        .chain(also.iter().map(|line| line.chart.summary.clone()))
        .chain(
            across
                .iter()
                .map(|moment| words.chart_moment(&moment.clock, &moment.label)),
        )
        .chain(std::iter::once(words.chart_keys().to_owned()))
        .filter(|said| !said.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let keyed = matches!(held, Held::Key(_));
    #[expect(clippy::cast_precision_loss, reason = "a few thousand readings")]
    let (now, last) = (
        index.filter(|_| keyed).unwrap_or_default() as f64,
        chart.stops.len().saturating_sub(1) as f64,
    );
    crate::shell::access::Told::new(egui::Role::Slider)
        .named(words.chart_read())
        .value(
            mark.as_ref()
                .filter(|_| keyed)
                .map_or(words.chart_read_none(), |mark| mark.said.as_str()),
        )
        .numeric(now, 0.0, last)
        .described(&described)
        .on(ui, &response);
    for moment in &across {
        let x = share_x(hour, moment.left);
        painter.rect_filled(
            Rect::from_min_max(pos2(x - 0.5, hour.min.y), pos2(x + 0.5, hour.max.y)),
            0.0,
            // A moment: a line that frames the readings, `GrayText` there.
            palette.secondary(palette.ink_faint),
        );
    }

    // The time under the drawing, out of sight while the mark's label is in
    // its place.
    let times_line = times_line();
    let times_top = hour.max.y + look::SPACE[1];
    if mark.is_none() {
        times(
            ui,
            hour,
            times_top,
            times_line,
            chart,
            across.last(),
            palette,
            words,
        );
    }
    if let Some(mark) = mark {
        let x = share_x(hour, mark.left);
        #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
        let y = hour.min.y + hour.height() * (mark.top / 100.0) as f32;
        painter.rect_filled(
            Rect::from_min_max(pos2(x - 0.5, hour.min.y), pos2(x + 0.5, hour.max.y)),
            0.0,
            // The mark's line: it points at a moment, `Highlight` in a
            // contrast theme.
            palette.mark(palette.ink_dim),
        );
        // The dot: `Highlight` there too, with its 1.5 px of `Canvas` round
        // it - the ring the panel's colour draws here already.
        painter.circle_filled(pos2(x, y), 3.5 + 1.5, palette.bg_panel);
        painter.circle_filled(pos2(x, y), 3.5, palette.mark(spec.colour));
        for (line, other) in also.iter().zip(&beside) {
            if let Some(other) = other {
                #[expect(clippy::cast_possible_truncation, reason = "a pixel position")]
                let at = pos2(
                    hour.min.x + hour.width() * (other.x / spec.frame.width) as f32,
                    hour.min.y
                        + hour.height()
                            * (other.y.clamp(0.0, spec.frame.height) / spec.frame.height) as f32,
                );
                painter.circle_filled(at, 3.5 + 1.5, palette.bg_panel);
                painter.circle_filled(at, 3.5, palette.mark(line.colour));
            }
        }
        let said = Text::new(
            painter,
            &mark.said,
            Face::Mono,
            size::SMALL,
            0.0,
            palette.ink,
        );
        let line = (size::SMALL * 1.2 * 64.0).floor() / 64.0;
        let wide = said.width() + 2.0 * look::SPACE[2] + 2.0;
        #[expect(clippy::cast_possible_truncation, reason = "a pixel position")]
        let left = label_left(
            f64::from(x - hour.min.x),
            f64::from(wide),
            f64::from(hour.width()),
        ) as f32;
        let label = Rect::from_min_size(
            pos2(hour.min.x + left, hour.max.y + 1.0),
            vec2(wide, line + 2.0),
        );
        painter.rect_filled(label, CornerRadius::same(6), palette.bg_sunken);
        painter.rect_stroke(
            label,
            CornerRadius::same(6),
            Stroke::new(1.0, palette.line),
            StrokeKind::Inside,
        );
        said.paint_in_line(
            painter,
            pos2(label.min.x + 1.0 + look::SPACE[2], label.min.y + 1.0),
            line,
        );
        // Inside the slider, whose children a screen
        // reader does not read: the slider's value says it, where a key put
        // the mark.
        crate::shell::access::hidden(ui, label);
    }
    height + look::SPACE[1] + times_line
}

/// A share in per cent of the drawing's width, as a position across.
/// The radius of the dot on the newest reading, in pixels.
const NEWEST_DOT: f32 = 2.0;

/// Where the newest reading stands in the drawing `hour`: the line's last
/// point, where it reaches the right edge - nothing where the hour ends in
/// a gap, whose last point stands short of "jetzt".
fn newest_at(chart: &HourChart, frame: Frame, hour: Rect) -> Option<egui::Pos2> {
    let last = chart.stops.last()?;
    (last.x >= frame.width - 0.5).then(|| {
        #[expect(clippy::cast_possible_truncation, reason = "a pixel position")]
        let at = pos2(
            hour.min.x + hour.width() * (last.x / frame.width) as f32,
            hour.min.y + hour.height() * (last.y.clamp(0.0, frame.height) / frame.height) as f32,
        );
        at
    })
}

fn share_x(hour: Rect, left: f64) -> f32 {
    #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
    let share = (left / 100.0) as f32;
    hour.min.x + hour.width() * share
}

/// The line of time under the drawing: how long ago it began, now, and the
/// newest moment's label between them where it fits.
#[expect(
    clippy::too_many_arguments,
    reason = "the line's place and what it says"
)]
fn times(
    ui: &Ui,
    hour: Rect,
    top: f32,
    line: f32,
    chart: &HourChart,
    newest: Option<&HourMoment>,
    palette: &Palette,
    words: &dyn Words,
) {
    let painter = ui.painter();
    let began = Text::new(
        painter,
        &chart.began,
        Face::Body,
        size::CAPS,
        0.0,
        palette.ink_faint,
    );
    let now = Text::new(
        painter,
        words.hour_now(),
        Face::Body,
        size::CAPS,
        0.0,
        palette.ink_faint,
    );
    began.paint_in_line(painter, pos2(hour.min.x, top), line);
    now.paint_in_line(painter, pos2(hour.max.x - now.width(), top), line);
    let Some(newest) = newest else {
        return;
    };
    let said = Text::new(
        painter,
        &newest.label,
        Face::Body,
        size::CAPS,
        0.0,
        palette.ink_faint,
    );
    let wide = hour.width();
    let x = share_x(hour, newest.left) - hour.min.x;
    #[expect(clippy::cast_possible_truncation, reason = "a pixel position")]
    let centred = label_left(f64::from(x), f64::from(said.width()), f64::from(wide)) as f32;
    let at = centred
        .max(began.width() + MOMENT_AIR)
        .min(wide - now.width() - MOMENT_AIR - said.width());
    let fits = at >= began.width() + MOMENT_AIR
        && at + said.width() <= wide - now.width() - MOMENT_AIR
        && at <= x
        && x <= at + said.width();
    if fits {
        said.paint_in_line(painter, pos2(hour.min.x + at, top), line);
        // Hidden from a screen reader, which is told
        // every moment in the sentence the slider is described by.
        crate::shell::access::hidden(
            ui,
            Rect::from_min_size(pos2(hour.min.x + at, top), vec2(said.width(), line)),
        );
    }
}

#[cfg(test)]
mod tests {
    //! What is painted round the picture, the mark under the pointer and the
    //! keys, and what a screen reader is told. The column of figures is
    //! `room` figures wide; `hourchart.rs` holds the room.

    use egui::{Event, Key};

    use super::*;
    use crate::charts::hourchart::hour_chart_of;
    use crate::charts::spark::Hour;
    use crate::charts::testing::{context, frame, key};
    use crate::look::DARK;
    use crate::words::{Speech, locale::Locale};

    const CARD: Frame = Frame {
        width: 120.0,
        height: 28.0,
        pad: 2.5,
        points: 120.0,
    };

    fn bare(value: f64) -> String {
        format!("{value:.1}")
    }

    fn id() -> Id {
        Id::NULL.with("hour")
    }

    /// Draws a small hour of six readings at the top left and says where its
    /// mark is held.
    /// The hour of the tests: six readings a second apart.
    fn the_hour(speech: &Speech) -> HourChart {
        let moments: Vec<f64> = (0..6).map(|at| 1_700_000_000.0 + f64::from(at)).collect();
        let values: Vec<Option<f64>> = [46.0, 47.5, 52.0, 61.0, 58.0, 49.0]
            .into_iter()
            .map(Some)
            .collect();
        hour_chart_of(
            "Temperatur",
            Hour {
                moments: &moments,
                values: &values,
                span: None,
                before: None,
            },
            10.0,
            CARD,
            None,
            &degrees,
            &bare,
            &**speech,
        )
    }

    /// Draws that hour at the top left; says how tall it came out.
    fn draw(ui: &Ui, chart: &HourChart, speech: &Speech) -> f32 {
        draw_with(ui, chart, &[], &bare, speech)
    }

    /// The same with these moments across it, its readings said by `say`.
    fn draw_with(
        ui: &Ui,
        chart: &HourChart,
        moments: &[Moment],
        say: &dyn Fn(f64) -> String,
        speech: &Speech,
    ) -> f32 {
        let mut focus = Focus::default();
        // egui lets go of the keyboard on Escape as the frame begins; the
        // window gives it back to what held it (`Focus::begin`).
        let escape = ui.input(|input| input.key_pressed(Key::Escape));
        ui.memory_mut(|memory| {
            if escape && memory.focused().is_none() && memory.had_focus_last_frame(id()) {
                memory.request_focus(id());
            }
        });
        let spec = Spec {
            id: id(),
            chart,
            frame: CARD,
            colour: look::SERIES[0],
            moments,
            say,
        };
        show(
            ui,
            Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 80.0)),
            &spec,
            &DARK,
            &mut focus,
            &**speech,
        )
    }

    fn drawn(ctx: &egui::Context, time: f64, events: Vec<Event>) -> Held {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let chart = the_hour(&speech);
        let mut tall = 0.0;
        let shapes = frame(ctx, time, events, |ui| {
            tall = draw(ui, &chart, &speech);
            let left = ui.input(|input| {
                input
                    .events
                    .iter()
                    .filter(|event| matches!(event, Event::Key { pressed: true, .. }))
                    .count()
            });
            ui.data_mut(|data| data.insert_temp(Id::NULL.with("left"), left));
        });
        assert!(!shapes.is_empty() && tall > HEIGHT);
        ctx.data(|data| data.get_temp(id())).unwrap_or_default()
    }

    /// A slider named, described by the hour in
    /// words and the keys that move it, its value the reading a key put the
    /// mark on and where that stands among them.
    #[test]
    fn the_slider_says_the_hour_its_keys_and_the_reading_the_key_chose() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::AccessKitNode;
        /// What the slider says: its value, its description, where it
        /// stands and its last place.
        type Said = (Option<String>, Option<String>, Option<f64>, Option<f64>);
        fn find(node: &AccessKitNode<'_>, into: &mut Option<Said>) {
            for child in node.children() {
                if child.role() == Role::Slider {
                    *into = Some((
                        child.value(),
                        child.description(),
                        child.numeric_value(),
                        child.max_numeric_value(),
                    ));
                }
                find(&child, into);
            }
        }
        let ctx = context();
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        drawn(&ctx, 0.0, vec![]);
        ctx.memory_mut(|memory| memory.request_focus(id()));
        drawn(&ctx, 0.1, vec![]);
        drawn(&ctx, 0.2, vec![key(Key::ArrowLeft)]);
        let chart = the_hour(&speech);
        let tree = crate::shell::access::tests::tree_of(&ctx, |ui| {
            draw(ui, &chart, &speech);
        });
        let mut slider = None;
        find(&tree.root(), &mut slider);
        let (value, description, now, last) = slider.expect("the slider");
        let description = description.expect("described");
        assert!(description.starts_with(&chart.summary), "{description}");
        assert!(description.ends_with(speech.chart_keys()), "{description}");
        assert_eq!(last, Some(5.0));
        // The arrow from nothing went to the newest reading, the fifth.
        assert_eq!(now, Some(5.0));
        let value = value.expect("a value");
        assert_ne!(value, speech.chart_read_none());
        assert!(value.contains("49"), "{value}");
    }

    #[test]
    fn starts_at_the_newest_reading_moves_a_reading_at_a_time_and_lets_go_on_escape() {
        let ctx = context();
        drawn(&ctx, 0.0, vec![]);
        ctx.memory_mut(|memory| memory.request_focus(id()));
        drawn(&ctx, 0.1, vec![]);
        assert_eq!(
            drawn(&ctx, 0.2, vec![key(Key::ArrowLeft)]),
            Held::Key(1_700_000_005.0)
        );
        assert_eq!(
            drawn(&ctx, 0.3, vec![key(Key::ArrowLeft)]),
            Held::Key(1_700_000_004.0)
        );
        assert_eq!(
            drawn(&ctx, 0.4, vec![key(Key::Home)]),
            Held::Key(1_700_000_000.0)
        );
        // The keys it acts on are its own.
        let left = || -> usize {
            ctx.data(|data| data.get_temp(Id::NULL.with("left")))
                .unwrap_or_default()
        };
        assert_eq!(left(), 0);
        assert_eq!(drawn(&ctx, 0.5, vec![key(Key::Escape)]), Held::Nothing);
        assert_eq!(left(), 0, "Escape let go of the mark");
        // With no mark to let go of, Escape is the window's.
        assert_eq!(drawn(&ctx, 0.6, vec![key(Key::Escape)]), Held::Nothing);
        assert_eq!(left(), 1, "Escape with nothing held");
    }

    /// A further line (`Also`, asked for on 2026-11-22): a dot of the mark
    /// on it at the mark's moment, its reading in the mark's label after the
    /// spec's - a dash where it has none at that moment, and no dot -, and
    /// its hour told to a screen reader after the spec's.
    #[test]
    fn a_further_line_is_marked_and_said_after_the_first() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::AccessKitNode;
        fn described(node: &AccessKitNode<'_>, into: &mut Option<String>) {
            for child in node.children() {
                if child.role() == Role::Slider {
                    *into = child.description();
                }
                described(&child, into);
            }
        }
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let chart = the_hour(&speech);
        let moments: Vec<f64> = (0..6).map(|at| 1_700_000_000.0 + f64::from(at)).collect();
        let whole = [30.0, 31.0, 32.0, 33.0, 34.0, 35.0].map(Some);
        let gap = [
            Some(30.0),
            Some(31.0),
            Some(32.0),
            Some(33.0),
            Some(34.0),
            None,
        ];
        for (values, said, dots) in [(whole, "35.0 °C", 2), (gap, "–", 1)] {
            let second = hour_chart_of(
                "Zweite",
                Hour {
                    moments: &moments,
                    values: &values,
                    span: None,
                    before: None,
                },
                10.0,
                CARD,
                None,
                &degrees,
                &bare,
                &*speech,
            );
            let draw = |ui: &Ui| {
                let mut focus = Focus::default();
                show_with(
                    ui,
                    Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 80.0)),
                    &Spec {
                        id: id(),
                        chart: &chart,
                        frame: CARD,
                        colour: look::SERIES[0],
                        moments: &[],
                        say: &degrees,
                    },
                    &[],
                    &[Also {
                        chart: &second,
                        colour: look::SERIES[1],
                        dash: look::SERIES_DASH[1],
                        say: &degrees,
                    }],
                    &DARK,
                    &mut focus,
                    &*speech,
                );
            };
            let ctx = context();
            let _ = frame(&ctx, 0.0, vec![], draw);
            let shapes = frame(
                &ctx,
                0.1,
                vec![Event::PointerMoved(pos2(290.0, 20.0))],
                draw,
            );
            let label = crate::charts::testing::texts(&shapes)
                .into_iter()
                .map(|(text, _)| text)
                .find(|text| text.starts_with("49.0 °C"))
                .unwrap_or_else(|| panic!("the mark's label"));
            assert!(
                label.starts_with(&format!("49.0 °C · {said} · ")),
                "{label}"
            );
            let marked = shapes
                .iter()
                .filter(|shape| {
                    matches!(&shape.shape, egui::Shape::Circle(circle)
                        if (circle.radius - 3.5).abs() < 0.01)
                })
                .count();
            assert_eq!(marked, dots, "{said}");
            let tree = crate::shell::access::tests::tree_of(&ctx, |ui: &mut Ui| draw(ui));
            let mut description = None;
            described(&tree.root(), &mut description);
            let description = description.unwrap_or_default();
            assert!(
                description.starts_with(&format!("{} {}", chart.summary, second.summary)),
                "{description}"
            );
        }
    }

    #[test]
    fn follows_the_pointer_and_goes_when_it_leaves() {
        let ctx = context();
        drawn(&ctx, 0.0, vec![]);
        let held = drawn(&ctx, 0.1, vec![Event::PointerMoved(pos2(290.0, 20.0))]);
        assert!(
            matches!(held, Held::Pointer(share) if share > 0.9),
            "{held:?}"
        );
        assert_eq!(drawn(&ctx, 0.2, vec![Event::PointerGone]), Held::Nothing);
    }

    // The cases of the hour drawn: what it paints round its picture and
    // what it tells a screen reader.

    const FROM: f64 = 1_700_000_000.0;

    fn degrees(value: f64) -> String {
        format!("{value:.1} °C")
    }

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// What the label of the mark says for the reading with this index.
    fn said_at(at: usize, speech: &Speech) -> String {
        let values = [46.0, 47.5, 52.0, 61.0, 58.0, 49.0];
        #[expect(clippy::cast_precision_loss, reason = "six readings")]
        let moment = FROM + at as f64;
        format!("{} · {}", degrees(values[at]), clock(&**speech, moment))
    }

    /// One frame of the hour of the tests, with these moments, its readings
    /// in degrees: what was painted and what a screen reader was told.
    fn hour_told(
        ctx: &egui::Context,
        time: f64,
        events: Vec<Event>,
        moments: &[Moment],
    ) -> (
        Vec<egui::epaint::ClippedShape>,
        egui_kittest::kittest::State,
    ) {
        let speech = speech();
        let chart = the_hour(&speech);
        crate::charts::testing::told(ctx, time, events, |ui| {
            draw_with(ui, &chart, moments, &degrees, &speech);
        })
    }

    /// The drawing's box: where its hairlines run.
    fn drawing(shapes: &[egui::epaint::ClippedShape]) -> Rect {
        shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if (rect.rect.height() - 1.0).abs() < 0.01 => {
                    Some(rect.rect)
                }
                _ => None,
            })
            .map(|rule| Rect::from_min_max(pos2(rule.min.x, 0.0), pos2(rule.max.x, HEIGHT)))
            .expect("a hairline")
    }

    fn painted(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        crate::charts::testing::texts(shapes)
            .into_iter()
            .map(|(text, _)| text)
            .collect()
    }

    /// The names and values a screen reader reads, the hidden left out.
    fn read(state: &egui_kittest::kittest::State) -> Vec<String> {
        crate::charts::testing::read(state)
            .into_iter()
            .map(|(_, said, _)| said)
            .collect()
    }

    /// Where the dot of the mark stands, if there is one.
    fn dot(shapes: &[egui::epaint::ClippedShape]) -> Option<egui::Pos2> {
        shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Circle(circle) if (circle.radius - 3.5).abs() < 0.01 => {
                Some(circle.center)
            }
            _ => None,
        })
    }

    #[test]
    fn draws_the_picture_with_its_axis_at_the_left_and_the_time_under_it() {
        let (shapes, tree) = hour_told(&context(), 0.0, vec![], &[]);
        let texts = painted(&shapes);
        // The highest over the lowest, each on a hairline, and one between.
        let figures: Vec<&String> = texts.iter().filter(|text| text.ends_with(".0")).collect();
        assert_eq!(figures, ["61.0", "46.0"]);
        let rules = shapes
            .iter()
            .filter(|shape| {
                matches!(&shape.shape, egui::Shape::Rect(rect) if (rect.rect.height() - 1.0).abs() < 0.01)
            })
            .count();
        assert_eq!(rules, 3);
        // Five seconds on record, and "jetzt" at the right end.
        assert!(texts.contains(&"vor 5 s".to_owned()) && texts.contains(&"jetzt".to_owned()));
        // No mark until somebody asks for one.
        assert_eq!(dot(&shapes), None);
        assert!(!texts.iter().any(|text| text.contains(" · ")), "{texts:?}");
        // The axis is hidden from a screen reader, which has both figures in
        // the sentence with their unit.
        let read = read(&tree);
        assert!(
            !read.iter().any(|said| said == "61.0" || said == "46.0"),
            "{read:?}"
        );
    }

    #[test]
    fn names_nought_and_the_top_of_the_drawing_for_an_hour_drawn_from_nought() {
        // A load that never fell under twenty per cent, on a scale from
        // nought to a hundred: the floor is nought, at the lower edge, and
        // the top the highest reading - not 20 beside 60 near the top.
        let speech = speech();
        let moments = [FROM, FROM + 1.0, FROM + 2.0];
        let load = hour_chart_of(
            "Auslastung",
            Hour {
                moments: &moments,
                values: &[Some(20.0), Some(60.0), Some(40.0)],
                span: None,
                before: None,
            },
            10.0,
            CARD,
            Some(crate::charts::spark::Scale {
                from: 0.0,
                to: Some(100.0),
            }),
            &|value| format!("{value:.1} %"),
            &bare,
            &*speech,
        );
        let axis = load.axis.clone().expect("an axis");
        let figures: Vec<&str> = axis
            .figures
            .iter()
            .map(|figure| figure.text.as_str())
            .collect();
        assert_eq!(figures, ["60.0", "0.0"]);
        assert!((axis.figures[1].at - 100.0).abs() < f64::EPSILON);
        assert_eq!(axis.lines.len(), 3);
        assert!((axis.lines[2] - 100.0).abs() < f64::EPSILON);
        // What a screen reader is told is still about the readings.
        assert!(
            load.summary
                .contains("niedrigster Wert 20.0 %, höchster 60.0 %, jetzt 40.0 %."),
            "{}",
            load.summary
        );
        // And the drawing puts nought's figure at the foot of the drawing.
        let shapes = frame(&context(), 0.0, vec![], |ui| {
            draw(ui, &load, &speech);
        });
        let nought = crate::charts::testing::texts(&shapes)
            .into_iter()
            .find(|(text, _)| text == "0.0")
            .map(|(_, rect)| rect)
            .expect("nought");
        assert!((nought.center().y - HEIGHT).abs() < 2.0, "{nought:?}");
    }

    #[test]
    fn draws_nothing_at_all_for_an_hour_without_a_line() {
        let speech = speech();
        let mut tall = None;
        let shapes = frame(&context(), 0.0, vec![], |ui| {
            tall = Some(draw(ui, &HourChart::default(), &speech));
        });
        assert_eq!(tall, Some(0.0));
        assert!(shapes.is_empty(), "{shapes:?}");
    }

    #[test]
    fn tells_a_screen_reader_the_hour_in_one_sentence_and_the_keys_that_read_it() {
        let speech = speech();
        let (_, tree) = hour_told(&context(), 0.0, vec![], &[]);
        let slider = crate::charts::testing::slider(&tree).expect("the slider");
        assert_eq!(slider.name.as_deref(), Some(speech.chart_read()));
        assert_eq!(
            slider.description.as_deref(),
            Some(
                format!(
                    "Temperatur im Verlauf: niedrigster Wert 46.0 °C, höchster 61.0 °C, jetzt 49.0 °C. {}",
                    speech.chart_keys()
                )
                .as_str()
            )
        );
        assert!(speech.chart_keys().contains("Pfeiltasten"));
        // Nothing chosen yet.
        assert_eq!(slider.value.as_deref(), Some(speech.chart_read_none()));
    }

    #[test]
    fn stands_on_the_point_nearest_the_pointer_and_says_its_reading_and_moment() {
        let speech = speech();
        let ctx = context();
        let (shapes, _) = hour_told(&ctx, 0.0, vec![], &[]);
        let hour = drawing(&shapes);
        // Three fifths of the way across: the fourth of six points.
        let x = hour.min.x + 0.6 * hour.width();
        let (shapes, tree) = hour_told(&ctx, 0.1, vec![Event::PointerMoved(pos2(x, 20.0))], &[]);
        assert!(
            painted(&shapes).contains(&said_at(3, &speech)),
            "{:?}",
            painted(&shapes)
        );
        let at = dot(&shapes).expect("a dot");
        assert!((at.x - x).abs() < 0.01, "{at:?}");
        // On the line: the highest reading, at the top of the line's room.
        assert!((at.y - HEIGHT * 2.5 / 28.0).abs() < 0.01, "{at:?}");
        // And says nothing to the slider: a value read out under a moving
        // mouse is noise - nor is its label read where it stands.
        let slider = crate::charts::testing::slider(&tree).expect("the slider");
        assert_eq!(slider.value.as_deref(), Some(speech.chart_read_none()));
        assert!(!read(&tree).contains(&said_at(3, &speech)));
    }

    /// A window with the hour drawn and the keyboard on it.
    fn keyboard_on_it() -> egui::Context {
        let ctx = context();
        hour_told(&ctx, 0.0, vec![], &[]);
        ctx.memory_mut(|memory| memory.request_focus(id()));
        hour_told(&ctx, 0.1, vec![], &[]);
        ctx
    }

    #[test]
    fn reports_what_it_chose_as_the_slider_s_value() {
        let speech = speech();
        let ctx = keyboard_on_it();
        hour_told(&ctx, 0.2, vec![key(Key::Home)], &[]);
        let (_, tree) = hour_told(&ctx, 0.3, vec![key(Key::ArrowRight)], &[]);
        let slider = crate::charts::testing::slider(&tree).expect("the slider");
        assert_eq!(slider.value, Some(said_at(1, &speech)));
        assert_eq!((slider.now, slider.last), (Some(1.0), Some(5.0)));
    }

    #[test]
    fn lets_go_when_the_focus_leaves() {
        let speech = speech();
        let ctx = keyboard_on_it();
        let (shapes, _) = hour_told(&ctx, 0.2, vec![key(Key::ArrowLeft)], &[]);
        assert!(painted(&shapes).contains(&said_at(5, &speech)));
        ctx.memory_mut(|memory| memory.request_focus(Id::NULL.with("elsewhere")));
        let (shapes, _) = hour_told(&ctx, 0.3, vec![], &[]);
        assert_eq!(dot(&shapes), None);
        assert!(!painted(&shapes).iter().any(|text| text.contains(" · ")));
    }

    #[test]
    fn gives_the_mark_to_a_pointer_that_comes_and_loses_it_when_that_pointer_leaves() {
        let speech = speech();
        let ctx = keyboard_on_it();
        let (shapes, _) = hour_told(&ctx, 0.2, vec![key(Key::Home)], &[]);
        assert!(painted(&shapes).contains(&said_at(0, &speech)));
        let hour = drawing(&shapes);
        let (shapes, _) = hour_told(
            &ctx,
            0.3,
            vec![Event::PointerMoved(pos2(hour.max.x - 0.5, 20.0))],
            &[],
        );
        assert!(
            painted(&shapes).contains(&said_at(5, &speech)),
            "{:?}",
            painted(&shapes)
        );
        let (shapes, _) = hour_told(&ctx, 0.4, vec![Event::PointerGone], &[]);
        assert!(!painted(&shapes).iter().any(|text| text.contains(" · ")));
    }

    /// Half way between the third point and the fourth, and a minute before
    /// the hour.
    fn inside() -> Moment {
        Moment {
            at: 1_700_000_002_500,
            label: "Beste Leistung".to_owned(),
        }
    }

    fn outside() -> Moment {
        Moment {
            at: 1_699_999_940_000,
            label: "Ausbalanciert".to_owned(),
        }
    }

    #[test]
    fn writes_the_newest_moment_s_label_in_the_line_of_time_hidden_from_a_screen_reader() {
        let (shapes, tree) = hour_told(&context(), 0.0, vec![], &[inside()]);
        assert!(painted(&shapes).contains(&"Beste Leistung".to_owned()));
        let read = read(&tree);
        assert!(
            !read.iter().any(|said| said == "Beste Leistung"),
            "{read:?}"
        );
    }

    #[test]
    fn tells_a_screen_reader_every_moment_inside_the_hour_after_the_hour_itself() {
        let speech = speech();
        let (_, tree) = hour_told(&context(), 0.0, vec![], &[outside(), inside()]);
        let said = crate::charts::testing::slider(&tree)
            .and_then(|slider| slider.description)
            .unwrap_or_default();
        let clock = speech
            .locale()
            .moment(1_700_000_002_500, crate::words::locale::Moment::Time);
        assert!(
            said.contains(&speech.chart_moment(&clock, "Beste Leistung")),
            "{said}"
        );
        assert!(!said.contains("Ausbalanciert"), "{said}");
        assert!(said.starts_with(&the_hour(&speech).summary), "{said}");
    }

    #[test]
    fn draws_the_hour_as_before_where_it_is_handed_no_moment_inside_it() {
        let speech = speech();
        let (plain, _) = hour_told(&context(), 0.0, vec![], &[]);
        let (away, tree) = hour_told(&context(), 0.0, vec![], &[outside()]);
        assert_eq!(away, plain);
        assert!(painted(&away).contains(&"vor 5 s".to_owned()));
        let said = crate::charts::testing::slider(&tree)
            .and_then(|slider| slider.description)
            .unwrap_or_default();
        assert_eq!(
            said,
            format!("{} {}", the_hour(&speech).summary, speech.chart_keys())
        );
    }
}
