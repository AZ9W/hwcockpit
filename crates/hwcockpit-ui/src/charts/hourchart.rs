// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The small hour with an axis (decided 2026-10-13): on the overview's cards
//! of the processor and a graphics unit, and under the figure of a field on
//! those two devices' own pages.
//!
//! The courses are `spark.rs`'s; what this adds is the value axis - two
//! hairlines and their figures, the hour's top and floor, or for a drive's
//! activity the ends of the whole scale it is drawn on ([`whole_axis`]) -
//! the time under
//! it, a mark that follows the pointer or the keys with the reading and its
//! moment, and the moments across it (ADR-0210).

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use super::marks::{Moment, moments_within};
use super::spark::{Ends, Frame, Hour, Run, Scale, Stop, traced};
use crate::words::Words;
use crate::words::locale::Moment as Shape;

/// One figure of the axis (`AxisFigure`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AxisFigure {
    /// The highest or the lowest.
    pub(crate) high: bool,
    /// The reading, in words and without its unit.
    pub(crate) text: String,
    /// Where the middle of the figure stands, in per cent of the drawing's
    /// height from its top.
    pub(crate) at: f64,
}

/// The value axis of a small hour (`Axis`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Axis {
    /// The hairlines, from the top, in per cent of the drawing's height:
    /// the highest, the middle, the lowest; one where the hour has one
    /// reading only.
    pub(crate) lines: Vec<f64>,
    /// The figures, highest first; one where both would read the same.
    pub(crate) figures: Vec<AxisFigure>,
    /// How many characters the column of figures is held to.
    pub(crate) room: usize,
}

/// A small hour, worked out (`HourChart`).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct HourChart {
    pub(crate) runs: Vec<Run>,
    pub(crate) stops: Vec<Stop>,
    pub(crate) axis: Option<Axis>,
    /// Under the left end of the drawing: "vor 60 min".
    pub(crate) began: String,
    /// The hour as one sentence; empty where no line is drawn.
    pub(crate) summary: String,
    /// Where the readings begin, where minutes are drawn before them
    /// (ADR-0293): a point before it is a minute's, and its mark says so.
    pub(crate) until: Option<f64>,
}

/// How close the two figures may come, in per cent of the drawing's height:
/// two figures of 10.5 px in a drawing of 40 (`AXIS_APART`).
const AXIS_APART: f64 = 30.0;

/// How many characters the column of figures is held to at the least
/// (`AXIS_ROOM`): "100,0", "1.200".
const AXIS_ROOM: usize = 5;

/// Where the two figures stand, pushed apart evenly and kept inside the
/// drawing where their hairlines are closer than two figures (`apart`).
pub(crate) fn apart(high: f64, low: f64) -> (f64, f64) {
    if low - high >= AXIS_APART {
        return (high, low);
    }
    let middle = f64::midpoint(high, low).clamp(AXIS_APART / 2.0, 100.0 - AXIS_APART / 2.0);
    (middle - AXIS_APART / 2.0, middle + AXIS_APART / 2.0)
}

/// The value axis of a drawn hour.
pub(crate) fn axis_of(reach: Ends, frame: Frame, figure: &dyn Fn(f64) -> String) -> Axis {
    let share = |y: f64| (y / frame.height) * 100.0;
    let top = share(reach.high_at);
    let foot = share(reach.low_at);
    let highest = figure(reach.high);
    let lowest = figure(reach.low);
    let room = AXIS_ROOM
        .max(highest.chars().count())
        .max(lowest.chars().count());
    if (reach.low - reach.high).abs() < f64::EPSILON {
        return Axis {
            lines: vec![top],
            figures: vec![AxisFigure {
                high: true,
                text: highest,
                at: top,
            }],
            room,
        };
    }
    let lines = vec![top, f64::midpoint(top, foot), foot];
    if highest == lowest {
        return Axis {
            lines,
            figures: vec![AxisFigure {
                high: true,
                text: highest,
                at: f64::midpoint(top, foot),
            }],
            room,
        };
    }
    let (upper, lower) = apart(top, foot);
    Axis {
        lines,
        figures: vec![
            AxisFigure {
                high: true,
                text: highest,
                at: upper,
            },
            AxisFigure {
                high: false,
                text: lowest,
                at: lower,
            },
        ],
        room,
    }
}

/// The value axis of an hour drawn on a scale `from` to `to` that the
/// machine states (`Scale` with its `to`), framing the whole scale rather
/// than what the hour reached: its top hairline and figure where the
/// scale's top is drawn - the pad under the top of the box, as `traced`
/// lays a stated top -, its floor at the foot, the middle between them.
/// For a drive's activity (asked for on 2026-11-21): framed by its own
/// highest reading, an idle drive's hour of about 1 % put the three
/// hairlines and the two figures on the foot of the drawing and left the
/// room over them empty, where an hour that reached 80 % stood across it.
pub(crate) fn whole_axis(
    (from, to): (f64, f64),
    frame: Frame,
    figure: &dyn Fn(f64) -> String,
) -> Axis {
    axis_of(
        Ends {
            low: from,
            high: to,
            low_at: frame.height,
            high_at: frame.pad,
        },
        frame,
        figure,
    )
}

/// A small hour: `say` writes a reading with its unit,
/// `figure` without it.
#[expect(
    clippy::too_many_arguments,
    reason = "what a small hour is drawn from, and the catalogue it speaks with"
)]
pub(crate) fn hour_chart_of(
    name: &str,
    hour: Hour<'_>,
    floor_span: f64,
    frame: Frame,
    scale: Option<Scale>,
    say: &dyn Fn(f64) -> String,
    figure: &dyn Fn(f64) -> String,
    words: &dyn Words,
) -> HourChart {
    let trace = traced(hour, floor_span, frame, scale);
    // The newest reading there is: the last point of the line is a mean.
    let now = hour
        .values
        .iter()
        .rev()
        .flatten()
        .copied()
        .find(|value| value.is_finite());
    HourChart {
        axis: trace.ends.map(|ends| axis_of(ends, frame, figure)),
        began: words.hour_began(trace.span),
        // Where minutes stand before the readings, the sentence says
        // so, as a large chart's boundary does (ADR-0056; ADR-0293).
        summary: match (trace.reach, now) {
            (Some(reach), Some(now)) => {
                let said = words.hour_summary(name, &say(reach.low), &say(reach.high), &say(now));
                match trace.until {
                    Some(until) => {
                        format!("{said} {}", words.chart_minutes_said(&clock(words, until)))
                    }
                    None => said,
                }
            }
            _ => String::new(),
        },
        runs: trace.runs,
        stops: trace.stops,
        until: trace.until,
    }
}

/// The point a pointer `x` across the drawing picks: the nearest, the
/// earlier of two equally near.
pub(crate) fn picked_at(stops: &[Stop], x: f64) -> Option<usize> {
    if stops.is_empty() {
        return None;
    }
    let low = stops
        .partition_point(|stop| stop.x < x)
        .min(stops.len() - 1);
    if low > 0 && (stops[low - 1].x - x).abs() <= (stops[low].x - x).abs() {
        return Some(low - 1);
    }
    Some(low)
}

/// The mark on a point (`Mark`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Mark {
    /// Across the drawing, in per cent of its width.
    pub(crate) left: f64,
    /// Down it, in per cent of its height: where the dot stands.
    pub(crate) top: f64,
    /// The reading and its moment: "76,0 °C · 18:40:11".
    pub(crate) said: String,
}

/// The mark on the point of this index, if there is one.
pub(crate) fn mark_of(
    chart: &HourChart,
    frame: Frame,
    index: Option<usize>,
    say: &dyn Fn(f64) -> String,
    words: &dyn Words,
) -> Option<Mark> {
    let stop = chart.stops.get(index?)?;
    let mut said = format!("{} · {}", say(stop.value), clock(words, stop.moment));
    // A point of the minutes before the readings is a minute's mean
    // (ADR-0293).
    if chart.until.is_some_and(|until| stop.moment < until) {
        said = format!("{said} · {}", words.hour_minute());
    }
    Some(Mark {
        left: (stop.x / frame.width) * 100.0,
        top: (stop.y.clamp(0.0, frame.height) / frame.height) * 100.0,
        said,
    })
}

/// A moment in seconds to the second, as the window's clock says it.
pub(crate) fn clock(words: &dyn Words, seconds: f64) -> String {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "milliseconds since 1970"
    )]
    let ms = super::band::round_half_up(seconds * 1000.0).max(0.0) as u64;
    words.locale().moment(ms, Shape::Time)
}

/// Where the label of the mark begins, held inside the drawing.
pub(crate) fn label_left(at: f64, wide: f64, edge: f64) -> f64 {
    (at - wide / 2.0).min(edge - wide).max(0.0)
}

/// A moment across a small hour (`HourMoment`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HourMoment {
    /// Across the drawing, in per cent of its width.
    pub(crate) left: f64,
    pub(crate) label: String,
    /// When, to the second.
    pub(crate) clock: String,
    pub(crate) at: u64,
}

/// The moments across a small hour, placed between the points round them in
/// proportion to their moments.
pub(crate) fn moments_across(
    chart: &HourChart,
    frame: Frame,
    moments: &[Moment],
    words: &dyn Words,
) -> Vec<HourMoment> {
    let (Some(first), Some(last)) = (chart.stops.first(), chart.stops.last()) else {
        return Vec::new();
    };
    if frame.width <= 0.0 {
        return Vec::new();
    }
    moments_within(moments, first.moment, last.moment)
        .into_iter()
        .map(|moment| {
            #[expect(clippy::cast_precision_loss, reason = "milliseconds since 1970")]
            let at = moment.at as f64 / 1000.0;
            let after = chart.stops.iter().position(|stop| stop.moment >= at);
            let next = after
                .and_then(|index| chart.stops.get(index))
                .unwrap_or(last);
            let before = after
                .and_then(|index| index.checked_sub(1))
                .and_then(|index| chart.stops.get(index))
                .unwrap_or(next);
            let length = next.moment - before.moment;
            let x = if length > 0.0 {
                before.x + ((at - before.moment) / length) * (next.x - before.x)
            } else {
                next.x
            };
            HourMoment {
                left: (x / frame.width) * 100.0,
                clock: words.locale().moment(moment.at, Shape::Time),
                label: moment.label,
                at: moment.at,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charts::spark::sparkline;
    use crate::words::{Speech, locale::Locale};

    const CARD: Frame = Frame {
        width: 120.0,
        height: 28.0,
        pad: 2.5,
        points: 120.0,
    };

    const FROM: f64 = 1_700_000_000.0;

    fn moments(count: usize) -> Vec<f64> {
        (0..count)
            .map(|at| {
                #[expect(clippy::cast_precision_loss, reason = "a few thousand")]
                let at = at as f64;
                FROM + at
            })
            .collect()
    }

    fn bare(value: f64) -> String {
        format!("{value:.1}")
    }

    fn degrees(value: f64) -> String {
        format!("{value:.1} °C")
    }

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn chart_of(values: &[Option<f64>]) -> HourChart {
        let t = moments(values.len());
        hour_chart_of(
            "Temperatur",
            Hour {
                moments: &t,
                values,
                span: None,
                before: None,
            },
            10.0,
            CARD,
            None,
            &degrees,
            &bare,
            &*speech(),
        )
    }

    fn trace(values: &[Option<f64>], scale: Option<Scale>) -> crate::charts::spark::Trace {
        let t = moments(values.len());
        traced(
            Hour {
                moments: &t,
                values,
                span: None,
                before: None,
            },
            10.0,
            CARD,
            scale,
        )
    }

    fn somes(values: &[f64]) -> Vec<Option<f64>> {
        values.iter().copied().map(Some).collect()
    }

    #[test]
    fn puts_a_stop_on_every_point_of_the_line_and_draws_what_sparkline_draws() {
        let values = [
            Some(46.0),
            Some(47.5),
            Some(52.0),
            None,
            None,
            Some(49.0),
            Some(48.5),
        ];
        let t = moments(values.len());
        let traced = trace(&values, None);
        assert_eq!(
            traced.runs,
            sparkline(
                Hour {
                    moments: &t,
                    values: &values,
                    span: None,
                    before: None,
                },
                10.0,
                CARD,
                None
            )
        );
        let values: Vec<f64> = traced.stops.iter().map(|stop| stop.value).collect();
        assert_eq!(values, [46.0, 47.5, 52.0, 49.0, 48.5]);
        let at: Vec<f64> = traced.stops.iter().map(|stop| stop.moment - FROM).collect();
        assert_eq!(at, [0.0, 1.0, 2.0, 5.0, 6.0]);
    }

    /// "a point of the minutes says it is a minute's, and so does the
    /// sentence" (ADR-0293).
    #[test]
    fn a_point_of_the_minutes_says_it_is_a_minute_s_and_so_does_the_sentence() {
        use crate::charts::history::{Before, Readings};

        let speech = speech();
        let words: &dyn Words = &*speech;
        let first = 6_000.0;
        let moments: Vec<f64> = (0..120).map(|at| first + f64::from(at)).collect();
        let values: Vec<Option<f64>> = vec![Some(50.0); 120];
        let starts: Vec<f64> = (0..10)
            .map(|at| first - 600.0 + 60.0 * f64::from(at))
            .collect();
        let coarse = vec![[40.0_f32, 30.0, 45.0]; 10];
        let read = Readings::given(&moments, &values).with_before(Before::given(&starts, &coarse));
        let chart = hour_chart_of(
            "Temperatur",
            read.spanned(15).hour(&values),
            10.0,
            CARD,
            None,
            &degrees,
            &bare,
            words,
        );
        assert!(chart.summary.contains("je Minute"), "{}", chart.summary);
        let said =
            |index| mark_of(&chart, CARD, Some(index), &degrees, words).map(|mark| mark.said);
        let oldest = said(0).unwrap_or_default();
        assert!(oldest.ends_with(" · je Minute"), "{oldest}");
        let newest = said(chart.stops.len() - 1).unwrap_or_default();
        assert!(!newest.contains("je Minute"), "{newest}");
    }

    #[test]
    fn names_the_ends_of_the_drawing() {
        let ends = trace(&somes(&[40.0, 50.0, 60.0]), None).ends.expect("ends");
        assert_eq!(
            ends,
            Ends {
                low: 40.0,
                high: 60.0,
                low_at: 25.5,
                high_at: 2.5
            }
        );
        let stood = trace(
            &somes(&[20.0, 40.0, 60.0]),
            Some(Scale {
                from: 0.0,
                to: Some(100.0),
            }),
        )
        .ends
        .expect("ends");
        assert!(stood.low.abs() < f64::EPSILON && (stood.low_at - 28.0).abs() < f64::EPSILON);
        assert!((stood.high_at - (28.0 - 0.6 * 25.5)).abs() < 1e-5);
        let over = trace(
            &somes(&[20.0, 120.0, 40.0]),
            Some(Scale {
                from: 0.0,
                to: Some(100.0),
            }),
        )
        .ends
        .expect("ends");
        assert!(over.high_at.abs() < f64::EPSILON);
        assert!((over.high - (100.0 + (2.5 / 25.5) * 100.0)).abs() < 1e-5);
        assert!((trace(&somes(&[50.0, 51.0, 52.0, 53.0]), None).span - 3.0).abs() < f64::EPSILON);
    }

    #[test]
    fn the_two_figures_stand_on_their_hairlines_or_are_pushed_apart() {
        assert_eq!(apart(9.0, 91.0), (9.0, 91.0));
        assert_eq!(apart(42.0, 58.0), (35.0, 65.0));
        assert_eq!(apart(0.0, 4.0), (0.0, 30.0));
        assert_eq!(apart(96.0, 100.0), (70.0, 100.0));
        let axis = axis_of(
            Ends {
                low: 40.0,
                high: 60.0,
                low_at: 25.5,
                high_at: 2.5,
            },
            CARD,
            &bare,
        );
        let texts: Vec<&str> = axis
            .figures
            .iter()
            .map(|figure| figure.text.as_str())
            .collect();
        assert_eq!(texts, ["60.0", "40.0"]);
        let lines: Vec<f64> = axis
            .lines
            .iter()
            .map(|line| (line * 100.0).round() / 100.0)
            .collect();
        assert_eq!(lines, [8.93, 50.0, 91.07]);
        let one = axis_of(
            Ends {
                low: 38.0,
                high: 38.0,
                low_at: 14.0,
                high_at: 14.0,
            },
            CARD,
            &bare,
        );
        assert_eq!(one.lines, [50.0]);
        assert_eq!(
            axis_of(
                Ends {
                    low: 4.0,
                    high: 6.0,
                    low_at: 20.0,
                    high_at: 5.0
                },
                CARD,
                &|value| format!("{value},25 GiB")
            )
            .room,
            8
        );
    }

    #[test]
    fn says_how_long_the_record_is_and_the_hour_in_one_sentence() {
        assert_eq!(chart_of(&vec![Some(50.0); 181]).began, "vor 3 min");
        assert_eq!(chart_of(&vec![Some(50.0); 41]).began, "vor 40 s");
        assert_eq!(chart_of(&vec![Some(50.0); 3601]).began, "vor 60 min");
        assert_eq!(
            chart_of(&[Some(46.0), Some(61.0), Some(58.0), Some(49.0), None]).summary,
            "Temperatur im Verlauf: niedrigster Wert 46.0 °C, höchster 61.0 °C, jetzt 49.0 °C."
        );
        let empty = chart_of(&[Some(50.0)]);
        assert!(empty.runs.is_empty() && empty.axis.is_none() && empty.summary.is_empty());
    }

    #[test]
    fn the_point_a_pointer_picks_is_the_nearest_the_earlier_of_two() {
        let stops: Vec<Stop> = [0.0, 30.0, 60.0, 90.0, 120.0]
            .iter()
            .enumerate()
            .map(|(at, x)| Stop {
                x: *x,
                y: 10.0,
                #[expect(clippy::cast_precision_loss, reason = "five")]
                moment: FROM + at as f64,
                value: 50.0,
            })
            .collect();
        assert_eq!(picked_at(&stops, 0.0), Some(0));
        assert_eq!(picked_at(&stops, 14.0), Some(0));
        assert_eq!(picked_at(&stops, 16.0), Some(1));
        assert_eq!(picked_at(&stops, 61.0), Some(2));
        assert_eq!(picked_at(&stops, 119.0), Some(4));
        assert_eq!(picked_at(&stops, -40.0), Some(0));
        assert_eq!(picked_at(&stops, 400.0), Some(4));
        assert_eq!(picked_at(&stops, 15.0), Some(0));
        assert_eq!(picked_at(&[], 60.0), None);
    }

    #[test]
    fn the_label_of_the_mark_is_held_inside_the_drawing() {
        assert!((label_left(150.0, 110.0, 300.0) - 95.0).abs() < f64::EPSILON);
        assert!(label_left(54.0, 110.0, 300.0).abs() < f64::EPSILON);
        assert!((label_left(300.0, 110.0, 300.0) - 190.0).abs() < f64::EPSILON);
        assert!((label_left(244.0, 110.0, 300.0) - 189.0).abs() < f64::EPSILON);
        assert!(label_left(60.0, 110.0, 100.0).abs() < f64::EPSILON);
    }

    #[test]
    fn a_moment_stands_between_the_points_round_it_in_proportion() {
        let t = moments(11);
        let values: Vec<Option<f64>> = (0..11).map(|at| Some(2.0 + f64::from(at) / 10.0)).collect();
        let speech = speech();
        let chart = hour_chart_of(
            "Takt",
            Hour {
                moments: &t,
                values: &values,
                span: None,
                before: None,
            },
            1.0,
            CARD,
            None,
            &bare,
            &bare,
            &*speech,
        );
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a test's moment"
        )]
        let ms = |seconds: f64| (seconds * 1000.0) as u64;
        let across = moments_across(
            &chart,
            CARD,
            &[
                Moment {
                    at: ms(FROM + 2.5),
                    label: "Beste Leistung".to_owned(),
                },
                Moment {
                    at: ms(FROM + 10.0),
                    label: "Ausbalanciert".to_owned(),
                },
                Moment {
                    at: ms(FROM + 11.0),
                    label: "after".to_owned(),
                },
            ],
            &*speech,
        );
        assert_eq!(across.len(), 2);
        assert!((across[0].left - 25.0).abs() < 1e-5);
        assert!((across[1].left - 100.0).abs() < 1e-5);
    }

    #[test]
    fn gives_no_stop_to_a_reading_that_stands_alone_between_two_holes() {
        // It is no line and is not drawn, so a mark would stand on nothing.
        let traced = trace(
            &[
                Some(46.0),
                Some(47.0),
                None,
                Some(60.0),
                None,
                Some(48.0),
                Some(49.0),
            ],
            None,
        );
        assert_eq!(traced.runs.len(), 2);
        let values: Vec<f64> = traced.stops.iter().map(|stop| stop.value).collect();
        assert_eq!(values, [46.0, 47.0, 48.0, 49.0]);
        // The reading still counts as one: it is the hour's highest.
        assert_eq!(traced.reach.map(|reach| reach.high), Some(60.0));
    }

    #[test]
    fn takes_the_moment_of_a_condensed_point_from_the_middle_of_its_slab() {
        // Four readings to a point: 480 readings in a box of 120 points.
        let many: Vec<Option<f64>> = (0..480).map(|at| Some(50.0 + f64::from(at % 7))).collect();
        let traced = trace(&many, None);
        assert!(
            traced.stops.len() > 100 && traced.stops.len() < 125,
            "{}",
            traced.stops.len()
        );
        assert!((traced.stops[1].moment - traced.stops[0].moment - 4.0).abs() < f64::EPSILON);
        // And its reading is the mean of the slab, which is what the line is
        // drawn through.
        assert!(traced.stops[0].value > 50.0 && traced.stops[0].value < 56.0);
    }

    #[test]
    fn stands_the_ends_close_together_where_a_hung_hour_moved_less_than_the_least_span() {
        // Two degrees of the ten the scale is never narrower than: a fifth of
        // the 23 the line has, round the middle of the box.
        let ends = trace(&somes(&[45.0, 46.0, 47.0]), None).ends.expect("ends");
        assert_eq!((ends.low, ends.high), (45.0, 47.0));
        assert!((ends.high_at - (14.0 - 2.3)).abs() < 1e-5);
        assert!((ends.low_at - (14.0 + 2.3)).abs() < 1e-5);
    }

    #[test]
    fn names_the_edge_and_what_it_stands_for_where_a_reading_lies_beyond_it() {
        // Condensed, the scale spans the means and a spike reaches past it:
        // the drawing is cut off at the top edge, and the top it names is the
        // reading that edge stands for - not the spike beyond it.
        let spiked: Vec<Option<f64>> = (0..480)
            .map(|at| {
                Some(if at == 200 {
                    95.0
                } else {
                    50.0 + f64::from(at % 3)
                })
            })
            .collect();
        let traced = trace(&spiked, None);
        let ends = traced.ends.expect("ends");
        assert_eq!(traced.reach.map(|reach| reach.high), Some(95.0));
        assert!(ends.high_at.abs() < f64::EPSILON);
        assert!(ends.high < 95.0 && ends.high > 52.0, "{}", ends.high);
        // The scale is hung on the means, over the 23 units of the line's
        // room and never narrower than ten degrees; the edge is 2.5 units
        // over the top of that room.
        let means: Vec<f64> = traced.stops.iter().map(|stop| stop.value).collect();
        let low = means.iter().copied().fold(f64::INFINITY, f64::min);
        let high = means.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let span = (high - low).max(10.0);
        let middle = f64::midpoint(low, high);
        assert!((ends.high - (middle + span / 2.0 + (span / 23.0) * 2.5)).abs() < 1e-5);
    }

    #[test]
    fn puts_the_highest_reading_of_a_scale_drawn_from_nought_without_a_stated_end_at_the_top() {
        // A clock that idled at 1570 MHz and reached 2480: the floor is
        // nought, and the top 2480.
        let t = moments(3);
        let values = somes(&[1570.0, 2000.0, 2480.0]);
        let ends = traced(
            Hour {
                moments: &t,
                values: &values,
                span: None,
                before: None,
            },
            200.0,
            CARD,
            Some(Scale {
                from: 0.0,
                to: None,
            }),
        )
        .ends
        .expect("ends");
        assert_eq!((ends.low, ends.low_at), (0.0, 28.0));
        assert_eq!((ends.high, ends.high_at), (2480.0, 2.5));
    }

    #[test]
    fn has_no_stops_and_no_reach_where_no_line_is_drawn() {
        assert_eq!(
            trace(&[Some(50.0)], None),
            crate::charts::spark::Trace::default()
        );
        // Readings, but no two side by side.
        let apart_ones = trace(&[Some(50.0), None, Some(51.0), None, Some(52.0)], None);
        assert!(apart_ones.runs.is_empty() && apart_ones.stops.is_empty());
        assert!(apart_ones.reach.is_none() && apart_ones.ends.is_none());
    }

    #[test]
    fn the_figures_keep_their_hairlines_where_they_are_when_they_have_to_give_way() {
        // The lines say where the readings stand; only the figures move.
        let axis = axis_of(
            Ends {
                low: 45.0,
                high: 47.0,
                low_at: 16.3,
                high_at: 11.7,
            },
            CARD,
            &bare,
        );
        assert!((axis.lines[0] - (11.7 / 28.0) * 100.0).abs() < 1e-5);
        assert!((axis.lines[2] - (16.3 / 28.0) * 100.0).abs() < 1e-5);
        assert!((axis.figures[1].at - axis.figures[0].at - 30.0).abs() < 1e-9);
    }

    #[test]
    fn the_figures_are_one_where_the_two_readings_are_written_alike() {
        let axis = axis_of(
            Ends {
                low: 38.01,
                high: 38.04,
                low_at: 14.1,
                high_at: 13.9,
            },
            CARD,
            &bare,
        );
        assert_eq!(axis.lines.len(), 3);
        assert_eq!(axis.figures.len(), 1);
        assert_eq!(axis.figures[0].text, "38.0");
        assert!((axis.figures[0].at - 50.0).abs() < 1e-5);
    }

    #[test]
    fn an_hour_as_a_chart_carries_the_courses_the_stops_and_the_axis_of_one_reckoning() {
        let values = somes(&[46.0, 47.5, 52.0, 61.0, 58.0, 49.0]);
        let t = moments(values.len());
        let chart = chart_of(&values);
        assert_eq!(
            chart.runs,
            sparkline(
                Hour {
                    moments: &t,
                    values: &values,
                    span: None,
                    before: None,
                },
                10.0,
                CARD,
                None
            )
        );
        assert_eq!(chart.stops.len(), values.len());
        let texts: Vec<&str> = chart
            .axis
            .iter()
            .flat_map(|axis| axis.figures.iter().map(|figure| figure.text.as_str()))
            .collect();
        assert_eq!(texts, ["61.0", "46.0"]);
    }

    #[test]
    fn the_point_a_pointer_picks_over_a_hole_is_the_nearest_end_of_a_stretch() {
        let holed: Vec<Stop> = [0.0, 30.0, 90.0, 120.0]
            .iter()
            .map(|x| Stop {
                x: *x,
                y: 10.0,
                moment: FROM,
                value: 50.0,
            })
            .collect();
        assert_eq!(picked_at(&holed, 50.0), Some(1));
        assert_eq!(picked_at(&holed, 70.0), Some(2));
    }

    #[test]
    fn the_mark_on_a_point_stands_where_the_point_is_and_says_its_reading_and_moment() {
        let speech = speech();
        let chart = chart_of(&somes(&[46.0, 47.5, 52.0, 61.0, 58.0, 49.0]));
        let stop = chart.stops[3];
        let mark = mark_of(&chart, CARD, Some(3), &degrees, &*speech).expect("a mark");
        assert!((mark.left - (stop.x / CARD.width) * 100.0).abs() < 1e-5);
        assert!((mark.top - (stop.y / CARD.height) * 100.0).abs() < 1e-5);
        // The highest of the hour: at the top of the line's room.
        assert!((mark.top - (2.5 / 28.0) * 100.0).abs() < 1e-5);
        // The reading of that point and its moment, to the second.
        assert_eq!(
            mark.said,
            format!("61.0 °C · {}", clock(&*speech, FROM + 3.0))
        );
        assert_eq!(
            mark_of(&chart, CARD, Some(0), &degrees, &*speech).map(|mark| mark.said),
            Some(format!("46.0 °C · {}", clock(&*speech, FROM)))
        );
        // A clock to the second: "hh:mm:ss".
        let said = clock(&*speech, FROM + 3.0);
        assert_eq!(said.len(), 8, "{said}");
        assert_eq!(said.matches(':').count(), 2, "{said}");
    }

    #[test]
    fn the_mark_is_none_where_there_is_no_such_point() {
        let speech = speech();
        let chart = chart_of(&somes(&[46.0, 47.5, 52.0, 61.0, 58.0, 49.0]));
        assert_eq!(mark_of(&chart, CARD, None, &degrees, &*speech), None);
        assert_eq!(mark_of(&chart, CARD, Some(6), &degrees, &*speech), None);
        assert_eq!(
            mark_of(&HourChart::default(), CARD, Some(0), &degrees, &*speech),
            None
        );
    }

    #[test]
    fn the_label_is_inside_the_drawing_wherever_the_mark_is_in_one_barely_wider() {
        // The case the rule was made for: 182 px of drawing, 130 of label.
        for at in 0..=182 {
            let left = label_left(f64::from(at), 130.0, 182.0);
            assert!(left >= 0.0, "{at}");
            assert!(left + 130.0 <= 182.0, "{at}");
        }
    }
}
