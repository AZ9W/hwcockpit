// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An hour drawn small: a line and the spread it is the middle of.
//!
//! A point is the mean of the slab of time it covers, worked out by
//! `condense` (`band.rs`), not one reading picked out of the slab: picked,
//! every point jumped on its own account from cycle to cycle (measured: 1.81
//! px per point and cycle against 0.07). Each run carries three courses,
//! drawn from the bottom up: a fill from the foot of the box to the lowest
//! reading of each slab, a lighter band from the lowest to the highest, and
//! the mean as a line over both.
//!
//! Two scales, and which one is the caller's to say: an hour is *hung* round
//! the middle of its own means, never narrower than a floor - right for a
//! temperature -, or *stands* on a reading ([`Scale`]) - right for a quantity
//! that has a nought. The points are written to a tenth of the box's unit.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use std::borrow::Cow;

use super::band::{condense, round_half_up};
use super::history::Before;

/// How long a minute of the service's coarse tier is, in seconds.
const MINUTE_S: f64 = 60.0;

/// One sensor's hour: the moments on record, in seconds, and what it read
/// at each (`Hour`); the span a small hour of it is drawn over, and the
/// minutes kept before the readings (ADR-0293).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Hour<'a> {
    pub(crate) moments: &'a [f64],
    pub(crate) values: &'a [Option<f64>],
    /// The span drawn, ending at the newest reading; none for all of it.
    pub(crate) span: Option<u32>,
    /// The minutes kept before the readings (ADR-0056), drawn where the
    /// span reaches past the readings; none where nothing is kept or the
    /// hour is worked out of several sensors.
    pub(crate) before: Option<Before<'a>>,
}

/// The lowest and the highest at each moment of a course (`Spread`).
type Spread = (Vec<Option<f64>>, Vec<Option<f64>>);

/// What a small hour draws (`Course`): its readings over the span, and the
/// minutes before them where the span reaches past them - each minute's
/// mean in the place of a reading, its lowest and highest beside it.
struct Course<'a> {
    moments: Cow<'a, [f64]>,
    values: Cow<'a, [Option<f64>]>,
    /// The lowest and the highest at each moment, where minutes stand
    /// among the readings: a reading is its own lowest and highest.
    spread: Option<Spread>,
    /// Where the readings begin, where minutes stand before them.
    until: Option<f64>,
}

/// The course an hour draws over its span: the readings of the span,
/// still borrowed, and before them - where the span reaches past the
/// readings - every minute kept whose mark stands inside the span, at its
/// middle, or the one the readings begin in at the middle of its part
/// before them, as a large chart marks them (`minutes_within`).
///
/// **With minutes before them, the readings are taken a minute at a time
/// as well** ([`by_minute`]): a slab of the drawing is a stretch of time,
/// and minutes a minute apart among readings a second apart would leave
/// every slab between two minutes empty - a line of holes. The newest
/// minute ends at the newest reading, as a condensed hour's newest slab
/// does.
fn course_of(hour: Hour<'_>) -> Course<'_> {
    let whole = |moments, values| Course {
        moments: Cow::Borrowed(moments),
        values: Cow::Borrowed(values),
        spread: None,
        until: None,
    };
    let Some(span) = hour.span else {
        return whole(hour.moments, hour.values);
    };
    let newest = hour.moments.last().copied().or_else(|| {
        hour.before
            .and_then(|before| before.starts.last().map(|start| start + MINUTE_S))
    });
    let Some(newest) = newest else {
        return whole(hour.moments, hour.values);
    };
    let oldest = newest - f64::from(span) * 60.0;
    let from = hour.moments.partition_point(|at| *at < oldest);
    let moments = hour.moments.get(from..).unwrap_or_default();
    let values = hour.values.get(from..).unwrap_or_default();
    let first = moments.first().copied();
    let mut early: Vec<(f64, [Option<f64>; 3])> = Vec::new();
    if let Some(before) = hour.before {
        for (at, start) in before.starts.iter().enumerate() {
            if first.is_some_and(|first| *start >= first) {
                continue;
            }
            let drawn = match first {
                Some(first) if start + MINUTE_S > first => f64::midpoint(*start, first),
                _ => start + MINUTE_S / 2.0,
            };
            if drawn >= oldest {
                early.push((drawn, before.minute(at)));
            }
        }
    }
    if early.is_empty() {
        return whole(moments, values);
    }
    early.extend(by_minute(moments, values));
    Course {
        moments: Cow::Owned(early.iter().map(|(at, _)| *at).collect()),
        values: Cow::Owned(early.iter().map(|(_, minute)| minute[0]).collect()),
        spread: Some((
            early.iter().map(|(_, minute)| minute[1]).collect(),
            early.iter().map(|(_, minute)| minute[2]).collect(),
        )),
        until: Some(first.unwrap_or(newest)),
    }
}

/// Readings a minute at a time, by the minute of the clock they fall in:
/// each minute at the middle of its readings with their mean, lowest and
/// highest, a gap where none of them is valid; the newest at the newest
/// reading, with that reading as its mean.
fn by_minute(moments: &[f64], values: &[Option<f64>]) -> Vec<(f64, [Option<f64>; 3])> {
    let mut minutes: Vec<(f64, [Option<f64>; 3])> = Vec::new();
    let mut at = 0;
    while let Some(&start) = moments.get(at) {
        let minute = (start / MINUTE_S).floor();
        let end = at
            + moments
                .get(at..)
                .unwrap_or_default()
                .iter()
                .take_while(|moment| (**moment / MINUTE_S).floor().total_cmp(&minute).is_eq())
                .count();
        let stamps = moments.get(at..end).unwrap_or_default();
        let read: Vec<f64> = values
            .get(at..end)
            .unwrap_or_default()
            .iter()
            .flatten()
            .copied()
            .filter(|value| value.is_finite())
            .collect();
        let middle = match (stamps.first(), stamps.last()) {
            (Some(first), Some(last)) => f64::midpoint(*first, *last),
            _ => start,
        };
        #[expect(clippy::cast_precision_loss, reason = "a minute of readings")]
        let mean = (!read.is_empty()).then(|| read.iter().sum::<f64>() / read.len() as f64);
        let low = read.iter().copied().reduce(f64::min);
        let high = read.iter().copied().reduce(f64::max);
        minutes.push((middle, [mean, low, high]));
        at = end.max(at + 1);
    }
    // The newest minute ends at the newest reading.
    let newest = values
        .last()
        .copied()
        .flatten()
        .filter(|value| value.is_finite());
    if let (Some(last), Some(&moment), Some(newest)) = (minutes.last_mut(), moments.last(), newest)
    {
        last.0 = moment;
        last.1[0] = Some(newest);
    }
    minutes
}

/// The box one sparkline is drawn in, in its own coordinates (`Box`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Frame {
    pub(crate) width: f64,
    pub(crate) height: f64,
    /// The room the line keeps clear of the top and bottom edge - of the top
    /// alone where the scale stands on a reading.
    pub(crate) pad: f64,
    /// How many columns the hour is condensed to, roughly.
    pub(crate) points: f64,
}

/// A point of a course, in the box's coordinates.
pub(crate) type Point = (f64, f64);

/// One unbroken stretch of readings, drawn as three shapes, in the order
/// they are drawn (`Run`).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Run {
    /// The lowest reading of every slab, closed down to the foot of the box.
    pub(crate) base: Vec<Point>,
    /// The lowest to the highest of every slab, as one closed shape: out
    /// along the highest and home along the lowest.
    pub(crate) band: Vec<Point>,
    /// The mean of every slab: the points of the line.
    pub(crate) line: Vec<Point>,
}

/// The two ends of the scale an hour is drawn on where it is not hung on its
/// own readings (`Scale`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Scale {
    /// The reading the lower edge of the box stands for.
    pub(crate) from: f64,
    /// The reading the line's room ends at, where the machine states one;
    /// otherwise the highest reading over the floor.
    pub(crate) to: Option<f64>,
}

/// One point of the drawn line, as something a pointer or a key can stand on
/// (`Stop`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Stop {
    pub(crate) x: f64,
    pub(crate) y: f64,
    /// The moment, in seconds: the middle of its slab.
    pub(crate) moment: f64,
    /// What the line reads there.
    pub(crate) value: f64,
}

/// The lowest and the highest reading of a drawn hour (`Extremes`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Extremes {
    pub(crate) low: f64,
    pub(crate) high: f64,
}

/// The floor and the top of what is drawn, with the reading each stands for
/// and where it is in the box (`Ends`, decided on 2026-10-14).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Ends {
    pub(crate) low: f64,
    pub(crate) high: f64,
    pub(crate) low_at: f64,
    pub(crate) high_at: f64,
}

/// An hour drawn small, with what a chart needs beside the courses
/// (`Trace`).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Trace {
    pub(crate) runs: Vec<Run>,
    /// Every point of every drawn line, oldest first.
    pub(crate) stops: Vec<Stop>,
    pub(crate) reach: Option<Extremes>,
    pub(crate) ends: Option<Ends>,
    /// How long the record is, in seconds, from its first moment to its last.
    pub(crate) span: f64,
    /// Where the readings begin, where minutes are drawn before them
    /// (ADR-0293): a point before it is a minute's.
    pub(crate) until: Option<f64>,
}

/// One hour, as one run per unbroken stretch of readings (`sparkline`).
pub(crate) fn sparkline(
    hour: Hour<'_>,
    floor_span: f64,
    frame: Frame,
    scale: Option<Scale>,
) -> Vec<Run> {
    traced(hour, floor_span, frame, scale).runs
}

/// A scale both ways: where a reading is drawn, down from the top of the
/// box, and which reading a height stands for - hung round the hour's means
/// or standing on a reading. A range of nought lays everything on the foot.
#[derive(Debug, Clone, Copy)]
struct Way {
    /// The reading the foot of the line's room stands for.
    from: f64,
    range: f64,
    /// Where that foot is, down from the top.
    foot: f64,
    /// How tall the line's room is.
    room: f64,
}

impl Way {
    fn down(self, value: f64) -> f64 {
        if self.range > 0.0 {
            self.foot - ((value - self.from) / self.range) * self.room
        } else {
            self.foot
        }
    }

    fn up(self, y: f64) -> f64 {
        if self.range > 0.0 {
            self.from + ((self.foot - y) / self.room) * self.range
        } else {
            self.from
        }
    }
}

/// A coordinate written to a tenth.
fn tenth(value: f64) -> f64 {
    round_half_up(value * 10.0) / 10.0
}

/// One hour as `sparkline` draws it, and what stands on the drawing
/// (`traced`).
#[expect(
    clippy::too_many_lines,
    reason = "the courses and the stops are written from one number"
)]
pub(crate) fn traced(hour: Hour<'_>, floor_span: f64, frame: Frame, scale: Option<Scale>) -> Trace {
    // The span chosen at the page's label, with the minutes before the
    // readings where it reaches past them (ADR-0293).
    let course = course_of(hour);
    let until = course.until;
    let hour = Hour {
        moments: &course.moments,
        values: &course.values,
        span: None,
        before: None,
    };
    let span = match (hour.moments.first(), hour.moments.last()) {
        (Some(first), Some(last)) => (last - first).max(0.0),
        _ => 0.0,
    };
    let spans = match &course.spread {
        Some((low, high)) => condense(hour.moments, &[hour.values, low, high], frame.points),
        None => condense(hour.moments, &[hour.values], frame.points),
    };
    let whens: Vec<f64> = spans
        .as_ref()
        .map_or_else(|| hour.moments.to_vec(), |spans| spans.t.clone());
    // Fewer readings than points: nothing to condense, and every reading is
    // its own lowest, highest and mean.
    let line = spans.as_ref().map(|spans| &spans.lines[0]);
    let mut means = line.map_or_else(|| hour.values.to_vec(), |line| line.mean.clone());
    // The newest slab ends at the newest reading, not at the mean of the
    // seconds it has gathered so far: a mean of up to a slab's worth of
    // readings barely moves, and the line stood still under a figure that
    // changed every second. The slab's band still spans all it holds.
    if spans.is_some()
        && let (Some(newest), Some(end)) = (
            hour.values
                .last()
                .copied()
                .flatten()
                .filter(|value| value.is_finite()),
            means.last_mut(),
        )
        && end.is_some()
    {
        *end = Some(newest);
    }
    // A minute's lowest and highest stand beside its mean; condensed,
    // the slab's lowest is the lowest of the lowest, its highest the
    // highest of the highest.
    let lowest = match (&spans, &course.spread) {
        (Some(spans), Some(_)) => spans.lines[1].low.clone(),
        (Some(spans), None) => spans.lines[0].low.clone(),
        (None, Some((low, _))) => low.clone(),
        (None, None) => hour.values.to_vec(),
    };
    let highest = match (&spans, &course.spread) {
        (Some(spans), Some(_)) => spans.lines[2].high.clone(),
        (Some(spans), None) => spans.lines[0].high.clone(),
        (None, Some((_, high))) => high.clone(),
        (None, None) => hour.values.to_vec(),
    };
    let measured: Vec<f64> = means.iter().flatten().copied().collect();
    if measured.len() < 2 {
        return Trace {
            span,
            ..Trace::default()
        };
    }
    let way = match scale {
        None => {
            // The span of the means, not of the extremes.
            let low = measured.iter().copied().fold(f64::INFINITY, f64::min);
            let high = measured.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let range = (high - low).max(floor_span);
            Way {
                from: f64::midpoint(low, high) - range / 2.0,
                range,
                foot: frame.height - frame.pad,
                room: frame.height - 2.0 * frame.pad,
            }
        }
        Some(ends) => {
            // The highest reading and not the highest mean.
            let upper = ends.to.filter(|to| *to > ends.from).unwrap_or_else(|| {
                highest
                    .iter()
                    .flatten()
                    .copied()
                    .fold(ends.from + floor_span, f64::max)
            });
            Way {
                from: ends.from,
                range: upper - ends.from,
                foot: frame.height,
                room: frame.height - frame.pad,
            }
        }
    };
    let down = |value: f64| way.down(value);
    let up = |y: f64| way.up(y);

    let mut runs = Vec::new();
    let mut stops = Vec::new();
    let mut line: Vec<Point> = Vec::new();
    let mut top: Vec<Point> = Vec::new();
    let mut foot: Vec<Point> = Vec::new();
    let mut points: Vec<Stop> = Vec::new();
    let mut close = |line: &mut Vec<Point>,
                     top: &mut Vec<Point>,
                     foot: &mut Vec<Point>,
                     points: &mut Vec<Stop>| {
        if line.len() > 1 {
            let (from, to) = (line[0].0, line[line.len() - 1].0);
            let mut base = vec![(from, frame.height)];
            base.extend(foot.iter().copied());
            base.push((to, frame.height));
            let mut band = top.clone();
            band.extend(foot.iter().rev().copied());
            runs.push(Run {
                base,
                band,
                line: line.clone(),
            });
            stops.append(points);
        }
        line.clear();
        top.clear();
        foot.clear();
        points.clear();
    };
    #[expect(clippy::cast_precision_loss, reason = "a few hundred points")]
    let final_index = (means.len() - 1) as f64;
    for (index, mean) in means.iter().enumerate() {
        let (Some(mean), Some(least), Some(most)) = (
            *mean,
            lowest.get(index).copied().flatten(),
            highest.get(index).copied().flatten(),
        ) else {
            close(&mut line, &mut top, &mut foot, &mut points);
            continue;
        };
        #[expect(clippy::cast_precision_loss, reason = "a few hundred points")]
        let across = (index as f64 / final_index) * frame.width;
        let x = tenth(across);
        line.push((x, tenth(down(mean))));
        top.push((x, tenth(down(most))));
        foot.push((x, tenth(down(least))));
        points.push(Stop {
            x: across,
            y: down(mean),
            moment: whens.get(index).copied().unwrap_or(0.0),
            value: mean,
        });
    }
    close(&mut line, &mut top, &mut foot, &mut points);
    if runs.is_empty() {
        return Trace {
            span,
            ..Trace::default()
        };
    }
    let low = lowest
        .iter()
        .flatten()
        .copied()
        .fold(f64::INFINITY, f64::min);
    let high = highest
        .iter()
        .flatten()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    // A reading as the drawing has it: or, beyond an edge of the box, the
    // edge and the reading the edge stands for.
    let drawn = |value: f64| -> (f64, f64) {
        let y = down(value);
        if y < 0.0 {
            (up(0.0), 0.0)
        } else if y > frame.height {
            (up(frame.height), frame.height)
        } else {
            (value, y)
        }
    };
    let upper = drawn(high);
    let lower = match scale {
        None => drawn(low),
        Some(ends) => (ends.from, frame.height),
    };
    Trace {
        runs,
        stops,
        reach: Some(Extremes { low, high }),
        ends: Some(Ends {
            low: lower.0,
            high: upper.0,
            low_at: lower.1,
            high_at: upper.1,
        }),
        span,
        until,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charts::history::{Before, Readings};

    /// "a small hour is drawn over the span its page chose" (ADR-0293):
    /// ten minutes of readings a second apart, five of them drawn - and
    /// all of them where no span is chosen.
    #[test]
    fn a_small_hour_is_drawn_over_the_span_its_page_chose() {
        let moments: Vec<f64> = (0..600).map(|at| 1_000.0 + f64::from(at)).collect();
        let values: Vec<Option<f64>> = (0..600).map(|at| Some(f64::from(at % 7))).collect();
        let read = Readings::given(&moments, &values);
        let five = traced(read.spanned(5).hour(&values), 10.0, CARD, None);
        assert!((five.span - 300.0).abs() < 1e-9, "{}", five.span);
        assert_eq!(five.until, None);
        let all = traced(read.hour(&values), 10.0, CARD, None);
        assert!((all.span - 599.0).abs() < 1e-9, "{}", all.span);
    }

    /// "a span past the readings draws the minutes before them, their
    /// peaks kept" (ADR-0293; ADR-0056): two minutes of
    /// readings at 50, and before them ten minutes kept, one of which
    /// reached 90 and fell to 10 - a quarter of an hour drawn reaches both,
    /// and says where the readings begin.
    #[test]
    fn a_span_past_the_readings_draws_the_minutes_before_them_their_peaks_kept() {
        let first = 6_000.0;
        let moments: Vec<f64> = (0..120).map(|at| first + f64::from(at)).collect();
        let values: Vec<Option<f64>> = vec![Some(50.0); 120];
        let starts: Vec<f64> = (0..10)
            .map(|at| first - 600.0 + 60.0 * f64::from(at))
            .collect();
        let mut coarse = vec![[50.0_f32, 49.0, 51.0]; 10];
        coarse[4] = [50.0, 10.0, 90.0];
        let read = Readings::given(&moments, &values).with_before(Before::given(&starts, &coarse));

        let quarter = traced(read.spanned(15).hour(&values), 10.0, CARD, None);
        assert_eq!(quarter.until, Some(first));
        let reach = quarter.reach.expect("a reach");
        assert!((reach.low - 10.0).abs() < 1e-9, "{reach:?}");
        assert!((reach.high - 90.0).abs() < 1e-9, "{reach:?}");
        assert!(quarter.stops.iter().any(|stop| stop.moment < first));
        assert!(quarter.span > 600.0, "{}", quarter.span);

        // A minute drawn takes no minute.
        let one = traced(read.spanned(1).hour(&values), 10.0, CARD, None);
        assert_eq!(one.until, None);
        assert!(one.span <= 60.0, "{}", one.span);
    }

    const CARD: Frame = Frame {
        width: 120.0,
        height: 28.0,
        pad: 2.5,
        points: 120.0,
    };

    const STRIP: Frame = Frame {
        width: 240.0,
        height: 34.0,
        pad: 3.0,
        points: 120.0,
    };

    const FROM: f64 = 1_700_000_000.0;

    pub(super) fn moments(count: usize) -> Vec<f64> {
        (0..count)
            .map(|at| {
                #[expect(clippy::cast_precision_loss, reason = "a few thousand")]
                let at = at as f64;
                FROM + at
            })
            .collect()
    }

    fn runs(values: &[Option<f64>], floor: f64, frame: Frame, scale: Option<Scale>) -> Vec<Run> {
        let t = moments(values.len());
        sparkline(
            Hour {
                moments: &t,
                values,
                span: None,
                before: None,
            },
            floor,
            frame,
            scale,
        )
    }

    fn somes(values: &[f64]) -> Vec<Option<f64>> {
        values.iter().copied().map(Some).collect()
    }

    fn heights(values: &[f64], floor: f64, to: Option<f64>) -> Vec<f64> {
        runs(&somes(values), floor, STRIP, Some(Scale { from: 0.0, to }))
            .iter()
            .flat_map(|run| run.line.iter().map(|(_, y)| *y))
            .collect()
    }

    #[test]
    fn draws_nothing_from_a_record_with_less_than_a_line_in_it() {
        assert_eq!(runs(&[], 10.0, CARD, None).len(), 0);
        assert_eq!(runs(&[Some(50.0)], 10.0, CARD, None).len(), 0);
        assert_eq!(runs(&[Some(50.0), None], 10.0, CARD, None).len(), 0);
        assert_eq!(
            runs(&somes(&[50.0, 60.0]), 10.0, CARD, None)[0].line.len(),
            2
        );
    }

    #[test]
    fn breaks_a_record_in_two_where_the_connection_was_lost() {
        let drawn = runs(
            &[
                Some(50.0),
                Some(52.0),
                Some(54.0),
                None,
                None,
                Some(60.0),
                Some(62.0),
                Some(64.0),
            ],
            10.0,
            CARD,
            None,
        );
        assert_eq!(drawn.len(), 2);
        assert_eq!(drawn[0].line.len(), 3);
        assert_eq!(drawn[1].line.len(), 3);
    }

    #[test]
    fn lets_a_quiet_hour_lie_flat_and_hangs_a_flat_one_through_the_middle() {
        let spread = |values: &[f64]| {
            let ys: Vec<f64> = runs(&somes(values), 10.0, CARD, None)[0]
                .line
                .iter()
                .map(|(_, y)| *y)
                .collect();
            ys.iter().copied().fold(f64::NEG_INFINITY, f64::max)
                - ys.iter().copied().fold(f64::INFINITY, f64::min)
        };
        assert!(spread(&[46.0, 46.5, 47.0, 46.5, 46.0]) < 4.0);
        assert!(spread(&[40.0, 45.0, 50.0, 45.0, 40.0]) > 15.0);
        for (_, y) in &runs(&somes(&[50.0; 4]), 10.0, CARD, None)[0].line {
            assert!((y - 14.0).abs() < 0.5);
        }
    }

    #[test]
    fn closes_the_fill_on_the_foot_of_the_box_and_gives_three_courses_off_one_slab() {
        let drawn = runs(&somes(&[50.0, 60.0, 55.0, 65.0, 52.0]), 10.0, CARD, None);
        let run = &drawn[0];
        assert!((run.base[0].1 - 28.0).abs() < f64::EPSILON);
        assert!((run.base[run.base.len() - 1].1 - 28.0).abs() < f64::EPSILON);
        assert_eq!(run.band.len(), run.line.len() * 2);
    }

    #[test]
    fn condenses_an_hour_rather_than_drawing_every_reading() {
        let values: Vec<Option<f64>> = (0..3600).map(|at| Some(50.0 + f64::from(at % 9))).collect();
        let drawn = runs(&values, 10.0, CARD, None)[0].line.len();
        assert!(drawn > 100 && drawn < 130, "{drawn}");
    }

    /// The line ends at the newest reading, not at the mean of the slab it
    /// falls into: a figure that changes every second moves the end with it,
    /// while the slab's band still reaches every reading it holds.
    #[test]
    fn a_condensed_hour_ends_at_its_newest_reading() {
        let t = moments(3600);
        let mut values: Vec<Option<f64>> = vec![Some(50.0); 3600];
        // The last slab: readings at 50 and a newest one at 70.
        values[3599] = Some(70.0);
        let trace = traced(
            Hour {
                moments: &t,
                values: &values,
                span: None,
                before: None,
            },
            10.0,
            CARD,
            None,
        );
        let last = trace.stops.last().expect("a point");
        assert!((last.value - 70.0).abs() < 1e-9, "{}", last.value);
        assert!((last.x - CARD.width).abs() < 1e-9);
        let before = &trace.stops[trace.stops.len() - 2];
        assert!((before.value - 50.0).abs() < 1e-9, "{}", before.value);

        // A newest reading that is missing leaves the slab's mean in place.
        values[3599] = None;
        let gap = traced(
            Hour {
                moments: &t,
                values: &values,
                span: None,
                before: None,
            },
            10.0,
            CARD,
            None,
        );
        let last = gap.stops.last().expect("a point");
        assert!((last.value - 50.0).abs() < 1e-9, "{}", last.value);
    }

    #[test]
    fn draws_a_processor_s_hour_with_a_hole_in_it_as_it_did() {
        let drawn = runs(
            &[
                Some(46.0),
                Some(47.5),
                Some(52.0),
                Some(61.0),
                Some(58.0),
                None,
                None,
                Some(49.0),
                Some(48.5),
                Some(47.0),
            ],
            10.0,
            CARD,
            None,
        );
        assert_eq!(
            drawn[0].line,
            [
                (0.0, 25.5),
                (13.3, 23.2),
                (26.7, 16.3),
                (40.0, 2.5),
                (53.3, 7.1)
            ]
        );
        assert_eq!(drawn[1].line, [(93.3, 20.9), (106.7, 21.7), (120.0, 24.0)]);
        assert_eq!(drawn[1].base[0], (93.3, 28.0));
    }

    #[test]
    fn stands_an_hour_on_nought_where_it_is_told_to() {
        assert_eq!(heights(&[0.0; 6], 5.0, None), [34.0; 6]);
        assert_eq!(
            heights(&[0.0, 0.0, 0.4, 0.0, 0.0], 5.0, None),
            [34.0, 34.0, 31.5, 34.0, 34.0]
        );
        assert_eq!(
            heights(&[50.0, 50.0, 50.0], 10.0, Some(100.0)),
            [18.5, 18.5, 18.5]
        );
        assert_eq!(
            heights(&[0.0, 5.0, 100.0], 10.0, Some(100.0)),
            [34.0, 32.5, 3.0]
        );
        assert_eq!(heights(&[0.0, 0.0, 0.0], 0.0, None), [34.0, 34.0, 34.0]);
        let stood: Vec<f64> = runs(
            &somes(&[30.0, 65.0, 100.0]),
            10.0,
            STRIP,
            Some(Scale {
                from: 30.0,
                to: Some(100.0),
            }),
        )
        .iter()
        .flat_map(|run| run.line.iter().map(|(_, y)| *y))
        .collect();
        assert_eq!(stood, [34.0, 18.5, 3.0]);
    }

    /// A run's three courses written out as pairs:
    /// every pair to a tenth, and the fill's two ends on the foot
    /// of the box written as the number it is.
    fn written(run: &Run, frame: Frame) -> [String; 3] {
        let pair = |(x, y): &Point| format!("{x:.1},{y:.1}");
        let course = |points: &[Point]| points.iter().map(pair).collect::<Vec<_>>().join(" ");
        let inner = &run.base[1..run.base.len() - 1];
        let base = format!(
            "{:.1},{} {} {:.1},{}",
            run.base[0].0,
            frame.height,
            course(inner),
            run.base[run.base.len() - 1].0,
            frame.height
        );
        [base, course(&run.band), course(&run.line)]
    }

    /// The runs written out as one JSON text, for the digest.
    fn json(runs: &[Run], frame: Frame) -> String {
        let each: Vec<String> = runs
            .iter()
            .map(|run| {
                let [base, band, line] = written(run, frame);
                format!(r#"{{"base":"{base}","band":"{band}","line":"{line}"}}"#)
            })
            .collect();
        format!("[{}]", each.join(","))
    }

    /// FNV-1a over a text, in 32-bit arithmetic.
    fn digest(text: &str) -> String {
        let mut hash: u32 = 0x811c_9dc5;
        for letter in text.encode_utf16() {
            hash = (hash ^ u32::from(letter)).wrapping_mul(0x0100_0193);
        }
        format!("{hash:08x}")
    }

    #[test]
    fn draws_a_drive_that_held_38_degrees_through_the_middle_of_its_strip() {
        let drawn = runs(&somes(&[38.0; 6]), 10.0, STRIP, None);
        assert_eq!(drawn.len(), 1);
        assert_eq!(
            written(&drawn[0], STRIP),
            [
                "0.0,34 0.0,17.0 48.0,17.0 96.0,17.0 144.0,17.0 192.0,17.0 240.0,17.0 240.0,34",
                "0.0,17.0 48.0,17.0 96.0,17.0 144.0,17.0 192.0,17.0 240.0,17.0 240.0,17.0 192.0,17.0 144.0,17.0 96.0,17.0 48.0,17.0 0.0,17.0",
                "0.0,17.0 48.0,17.0 96.0,17.0 144.0,17.0 192.0,17.0 240.0,17.0",
            ]
        );
    }

    #[test]
    fn draws_a_load_hung_on_its_own_readings_as_the_overview_s_card_of_a_unit_did() {
        // Nought stands 2.5 over the foot of the box here, not on it, and an
        // hour that reached 12,5 per cent fills the box to its top.
        let drawn = runs(
            &somes(&[0.0, 0.0, 0.4, 0.0, 12.5, 3.0, 0.0, 0.0]),
            10.0,
            CARD,
            None,
        );
        assert_eq!(drawn.len(), 1);
        assert_eq!(
            written(&drawn[0], CARD),
            [
                "0.0,28 0.0,25.5 17.1,25.5 34.3,24.8 51.4,25.5 68.6,2.5 85.7,20.0 102.9,25.5 120.0,25.5 120.0,28",
                "0.0,25.5 17.1,25.5 34.3,24.8 51.4,25.5 68.6,2.5 85.7,20.0 102.9,25.5 120.0,25.5 120.0,25.5 102.9,25.5 85.7,20.0 68.6,2.5 51.4,25.5 34.3,24.8 17.1,25.5 0.0,25.5",
                "0.0,25.5 17.1,25.5 34.3,24.8 51.4,25.5 68.6,2.5 85.7,20.0 102.9,25.5 120.0,25.5",
            ]
        );
    }

    #[test]
    fn draws_a_whole_hour_condensed_as_it_did_in_both_boxes() {
        // 3600 readings come to some 120 points and three courses of them:
        // the whole answer is held by its length and a digest of it, and the
        // ends of the line are written out so that a failure says something.
        let wandering: Vec<Option<f64>> = (0..3600)
            .map(|at| {
                let at = f64::from(at);
                Some(45.0 + 8.0 * (at / 400.0).sin() + ((at * 7.0) % 13.0) / 10.0)
            })
            .collect();

        let strip = runs(&wandering, 10.0, STRIP, None);
        assert_eq!(strip.len(), 1);
        let [base, _, line] = written(&strip[0], STRIP);
        assert_eq!(
            line.get(..44),
            Some("0.0,16.9 2.0,16.1 4.0,15.1 6.0,14.1 8.0,13.0")
        );
        assert_eq!(
            line.get(line.len() - 40..),
            Some("34.0,8.4 236.0,9.2 238.0,10.2 240.0,10.1")
        );
        assert_eq!(base.get(..26), Some("0.0,34 0.0,18.1 2.0,17.6 4"));
        let whole = json(&strip, STRIP);
        assert_eq!(whole.len(), 4932);
        assert_eq!(digest(&whole), "9ddff510");

        let card = runs(&wandering, 10.0, CARD, None);
        assert_eq!(card.len(), 1);
        let [_, _, line] = written(&card[0], CARD);
        assert_eq!(
            line.get(..44),
            Some("0.0,13.9 1.0,13.3 2.0,12.5 3.0,11.6 4.0,10.7")
        );
        assert_eq!(
            line.get(line.len() - 39..),
            Some("117.0,6.9 118.0,7.6 119.0,8.4 120.0,8.4")
        );
        let whole = json(&card, CARD);
        assert_eq!(whole.len(), 4678);
        assert_eq!(digest(&whole), "9e9fc454");
    }

    #[test]
    fn ends_at_the_highest_reading_of_the_hour_where_that_is_more_than_the_floor() {
        // A clock between 350 and 1150 MHz with a floor of 200: the top of
        // the line's room is 1150, and 350 stands where 350 of 1150 is.
        let ys = heights(&[350.0, 1150.0, 700.0], 200.0, None);
        assert!((ys[1] - 3.0).abs() < f64::EPSILON);
        assert!((ys[0] - (34.0 - (350.0 / 1150.0) * 31.0)).abs() < 0.05);
        assert!((ys[2] - (34.0 - (700.0 / 1150.0) * 31.0)).abs() < 0.05);
    }

    #[test]
    fn takes_the_highest_reading_and_not_the_highest_mean_so_no_band_leaves_the_box() {
        // An hour of 3600 readings: nought, with a short spike to 40 every
        // five minutes. A slab's mean is far under its highest reading; the
        // top of the band is what touches the top of the line's room.
        let spiky: Vec<Option<f64>> = (0..3600)
            .map(|at| Some(if at % 300 < 3 { 40.0 } else { 0.0 }))
            .collect();
        let drawn = runs(
            &spiky,
            5.0,
            STRIP,
            Some(Scale {
                from: 0.0,
                to: None,
            }),
        );
        let band: Vec<f64> = drawn[0].band.iter().map(|(_, y)| *y).collect();
        let line: Vec<f64> = drawn[0].line.iter().map(|(_, y)| *y).collect();
        assert!((band.iter().copied().fold(f64::INFINITY, f64::min) - 3.0).abs() < f64::EPSILON);
        assert!(line.iter().copied().fold(f64::INFINITY, f64::min) > 20.0);
        for y in band {
            assert!((3.0..=34.0).contains(&y), "{y}");
        }
    }

    #[test]
    fn draws_an_amount_of_memory_against_the_amount_there_is() {
        const GIB: f64 = 1_073_741_824.0;
        const FLOOR: f64 = 256.0 * 1_048_576.0;
        // Two of eight gibibytes: a quarter of the way up, although the
        // hour's own readings span nothing at all.
        assert_eq!(
            heights(&[2.0 * GIB, 2.0 * GIB], FLOOR, Some(8.0 * GIB)),
            [26.3, 26.3]
        );
        // An amount of nought is no scale: the hour's highest reading is.
        assert_eq!(heights(&[2.0 * GIB, GIB], FLOOR, Some(0.0)), [3.0, 18.5]);
    }

    #[test]
    fn still_breaks_at_a_hole_and_still_draws_nothing_from_less_than_a_line_on_a_scale() {
        let from_nought = Some(Scale {
            from: 0.0,
            to: None,
        });
        assert_eq!(
            runs(
                &[Some(0.0), Some(1.0), None, Some(1.0), Some(0.0)],
                5.0,
                STRIP,
                from_nought
            )
            .len(),
            2
        );
        assert_eq!(runs(&[Some(0.0)], 5.0, STRIP, from_nought).len(), 0);
        let to_a_hundred = Some(Scale {
            from: 0.0,
            to: Some(100.0),
        });
        assert_eq!(runs(&[], 5.0, STRIP, to_a_hundred).len(), 0);
    }

    #[test]
    fn draws_a_unit_s_load_on_the_overview_s_card_from_nought_in_the_overview_s_box() {
        // Nought lies on the foot of the box where it stood 2.5 over it, and
        // the 12,5 per cent that reached the top of the box stand an eighth
        // of the way up - 24.8, where they were 2.5.
        let drawn = runs(
            &somes(&[0.0, 0.0, 0.4, 0.0, 12.5, 3.0, 0.0, 0.0]),
            10.0,
            CARD,
            Some(Scale {
                from: 0.0,
                to: Some(100.0),
            }),
        );
        assert_eq!(drawn.len(), 1);
        assert_eq!(
            written(&drawn[0], CARD),
            [
                "0.0,28 0.0,28.0 17.1,28.0 34.3,27.9 51.4,28.0 68.6,24.8 85.7,27.2 102.9,28.0 120.0,28.0 120.0,28",
                "0.0,28.0 17.1,28.0 34.3,27.9 51.4,28.0 68.6,24.8 85.7,27.2 102.9,28.0 120.0,28.0 120.0,28.0 102.9,28.0 85.7,27.2 68.6,24.8 51.4,28.0 34.3,27.9 17.1,28.0 0.0,28.0",
                "0.0,28.0 17.1,28.0 34.3,27.9 51.4,28.0 68.6,24.8 85.7,27.2 102.9,28.0 120.0,28.0",
            ]
        );
    }
}
