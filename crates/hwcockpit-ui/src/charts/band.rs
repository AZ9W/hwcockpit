// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! More readings than there are pixel columns, condensed into one band each.
//!
//! A chart 550 pixels wide drawing an hour at a reading per second has six
//! readings for every column it can draw. Put on the canvas one after the
//! other they are a forest of spikes, so each column is condensed into three
//! numbers - the lowest and the highest reading that fell into it, and their
//! mean - which the chart draws as a filled span with the mean as a line
//! through it. The spikes are not lost: they are the height of the span.
//!
//! Plain arithmetic on plain slices, so that what the picture claims can be
//! read off here and checked. Moments are **seconds**, as the record keeps
//! them (`history.rs`); read as milliseconds, they would cost every chart
//! its movement past a few minutes.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
/// One line, condensed: three columns, each as long as the chart is wide
/// (`Span`). `None` where nothing was measured.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Span {
    /// The highest reading of each column.
    pub(crate) high: Vec<Option<f64>>,
    /// The lowest reading of each column.
    pub(crate) low: Vec<Option<f64>>,
    /// Their mean - a number that was computed, not one that was measured.
    pub(crate) mean: Vec<Option<f64>>,
}

impl Span {
    /// A span of `length` gaps.
    pub(crate) fn gaps(length: usize) -> Self {
        Self {
            high: vec![None; length],
            low: vec![None; length],
            mean: vec![None; length],
        }
    }

    /// A reading drawn as it was measured: its own lowest, highest and mean.
    fn of_readings(values: &[Option<f64>]) -> Self {
        Self {
            high: values.to_vec(),
            low: values.to_vec(),
            mean: values.to_vec(),
        }
    }
}

/// A whole chart, condensed (`Spans`).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Spans {
    /// One moment per column: the middle of the stretch of time it covers,
    /// never the mean of what fell into it, which moved whenever a reading
    /// joined the column or left it.
    pub(crate) t: Vec<f64>,
    /// One entry per line, in the order the lines were given.
    pub(crate) lines: Vec<Span>,
}

/// How long a minute of the service's coarse tier is, in seconds (ADR-0056).
const MINUTE_S: f64 = 60.0;

/// Condenses a record to one band per column, or says there is no need
/// (`condense`).
///
/// `None` for a record that has no more readings than the chart has columns:
/// then every reading has a column to itself and drawing them as they were
/// measured is the honest picture. Readings that are not there count for
/// nothing; a column without a single reading stays a gap in all three lines.
///
/// The columns are slabs of absolute time, not shares of the record: cut as
/// shares, both edges moved every cycle and the whole line shivered once a
/// second. The step is rounded to a whole second, and the slabs are anchored
/// to that grid rather than to the first reading, which moves.
pub(crate) fn condense(t: &[f64], lines: &[&[Option<f64>]], columns: f64) -> Option<Spans> {
    let count = t.len();
    let width = columns.floor();
    let (&first, &last) = (t.first()?, t.last()?);
    #[expect(
        clippy::cast_precision_loss,
        reason = "a record is a few thousand readings"
    )]
    if width < 1.0 || count as f64 <= width || last <= first {
        return None;
    }
    let span = last - first;
    let step = round_half_up(span / width).max(1.0);
    let anchor = (first / step).floor() * step;
    let slabs = ((last - anchor) / step).floor() + 1.0;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "about as many slabs as the chart is wide"
    )]
    let slab_count = slabs as usize;
    // The column each row falls into, worked out once for every line.
    let at: Vec<usize> = t
        .iter()
        .map(|moment| {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "clamped to the slabs"
            )]
            let column = ((moment - anchor) / step).floor().clamp(0.0, slabs - 1.0) as usize;
            column
        })
        .collect();
    let moments = (0..slab_count)
        .map(|column| {
            #[expect(clippy::cast_precision_loss, reason = "a few hundred slabs")]
            let column = column as f64;
            anchor + (column + 0.5) * step
        })
        .collect();
    let lines = lines
        .iter()
        .map(|values| {
            let mut span = Span::gaps(slab_count);
            let mut sum = vec![0.0; slab_count];
            let mut seen = vec![0_u32; slab_count];
            for (row, value) in values.iter().enumerate().take(count) {
                let Some(value) = *value else {
                    continue;
                };
                let column = at[row];
                span.high[column] = Some(span.high[column].map_or(value, |top| top.max(value)));
                span.low[column] = Some(span.low[column].map_or(value, |bottom| bottom.min(value)));
                sum[column] += value;
                seen[column] += 1;
            }
            span.mean = sum
                .iter()
                .zip(&seen)
                .map(|(total, taken)| (*taken > 0).then(|| total / f64::from(*taken)))
                .collect();
            span
        })
        .collect();
    Some(Spans { t: moments, lines })
}

/// A record whose minutes reach back before its readings, as a chart draws
/// it (`Joined`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Joined {
    /// The columns, minutes first.
    pub(crate) spans: Spans,
    /// The moment the readings begin, in seconds: before it every column is a
    /// minute. Where the chart marks the boundary (ADR-0056).
    pub(crate) boundary: f64,
    /// Whether anything had to be condensed - the readings, or the minutes
    /// where there are more of them than columns left - and only then does
    /// the chart say "per pixel" under itself.
    pub(crate) condensed: bool,
}

/// The minutes before the readings and the readings after them, as one band
/// per line, or `None` where no minute stands before the first reading
/// (`joined`).
///
/// A minute stands at its middle, as a column does; the one the readings
/// begin in at the middle of its part before them. A minute without a valid
/// reading is a gap, and so is a minute that is not there at all and a
/// stretch of more than a minute before readings that begin late. The
/// readings are condensed into the share of the columns their time takes;
/// the minutes take the rest, one each where they fit and condensed where
/// they do not ([`slabbed`]).
pub(crate) fn joined(
    t: &[f64],
    lines: &[&[Option<f64>]],
    minutes: &[f64],
    coarse: &[Option<&Span>],
    columns: f64,
) -> Option<Joined> {
    let first = t.first().copied();
    // The minutes before the readings: the front of the list.
    let count = minutes
        .iter()
        .take_while(|start| first.is_none_or(|first| **start < first))
        .count();
    if count == 0 {
        return None;
    }
    let oldest = minutes[0];
    let latest = minutes[count - 1];
    let newest = t.last().copied().unwrap_or(latest + MINUTE_S);

    let mut condensed = false;
    let mut taken = 0.0;
    let fine = match first {
        None => Spans {
            t: Vec::new(),
            lines: lines.iter().map(|_| Span::default()).collect(),
        },
        Some(first) => {
            let share = if newest > oldest {
                (newest - first) / (newest - oldest)
            } else {
                1.0
            };
            taken = (columns * share).floor().max(1.0);
            if let Some(spans) = condense(t, lines, taken) {
                condensed = true;
                spans
            } else {
                Spans {
                    t: t.to_vec(),
                    lines: lines
                        .iter()
                        .map(|values| Span::of_readings(values))
                        .collect(),
                }
            }
        }
    };

    // Nothing of the minutes on or after the first column of the readings.
    let limit = fine.t.first().copied().unwrap_or(f64::INFINITY);
    let end = first.unwrap_or(latest + MINUTE_S);
    let room = (columns.floor() - taken).max(1.0);
    #[expect(clippy::cast_precision_loss, reason = "a day is 1440 minutes")]
    let many = count as f64 > room;
    let head = if many {
        slabbed(minutes, count, coarse, lines.len(), end, room, limit)
    } else {
        placed(minutes, count, coarse, lines.len(), first, limit)
    };

    let mut moments = head.t;
    moments.extend(fine.t);
    let lines = head
        .lines
        .into_iter()
        .zip(fine.lines)
        .map(|(mut minuted, read)| {
            minuted.high.extend(read.high);
            minuted.low.extend(read.low);
            minuted.mean.extend(read.mean);
            minuted
        })
        .collect();
    Some(Joined {
        spans: Spans { t: moments, lines },
        boundary: end,
        condensed: condensed || many,
    })
}

/// The first `count` minutes, one place each (`placed`): each at its middle,
/// the one the readings begin in at the middle of its part before them, and
/// a gap where minutes are missing or the readings begin more than a minute
/// after the last of them. Only what stands before `limit`.
fn placed(
    minutes: &[f64],
    count: usize,
    coarse: &[Option<&Span>],
    line_count: usize,
    first: Option<f64>,
    limit: f64,
) -> Spans {
    // Where each minute stands, and which minute it is - none for a gap.
    let mut places: Vec<(f64, Option<usize>)> = Vec::new();
    for row in 0..count {
        let start = minutes[row];
        if row > 0 {
            let previous = minutes[row - 1];
            if start - previous > MINUTE_S {
                places.push((previous + MINUTE_S, None));
            }
        }
        let x = match first {
            Some(first) if start + MINUTE_S > first => f64::midpoint(start, first),
            _ => start + MINUTE_S / 2.0,
        };
        places.push((x, Some(row)));
    }
    let latest = minutes[count - 1];
    if let Some(first) = first
        && first - (latest + MINUTE_S) > MINUTE_S
    {
        places.push((latest + MINUTE_S, None));
    }
    places.retain(|(x, _)| *x < limit);
    let edge = |span: Option<&Span>, pick: fn(&Span) -> &Vec<Option<f64>>| -> Vec<Option<f64>> {
        places
            .iter()
            .map(|(_, row)| {
                row.and_then(|row| span.and_then(|span| pick(span).get(row).copied().flatten()))
            })
            .collect()
    };
    Spans {
        t: places.iter().map(|(x, _)| *x).collect(),
        lines: (0..line_count)
            .map(|line| {
                let span = coarse.get(line).copied().flatten();
                Span {
                    high: edge(span, |span| &span.high),
                    low: edge(span, |span| &span.low),
                    mean: edge(span, |span| &span.mean),
                }
            })
            .collect(),
    }
}

/// The first `count` minutes, condensed into at most `room` columns
/// (`slabbed`): what [`condense`] does with the readings, done with minutes.
/// Each column a slab of whole minutes anchored to a grid of its own width,
/// drawn at the middle of its slab or of its part before the readings
/// (`end`); its highest the highest of its minutes' highest, its lowest the
/// lowest of their lowest, its mean the mean of their means. A slab with no
/// valid minute, or no minute at all, is a gap.
fn slabbed(
    minutes: &[f64],
    count: usize,
    coarse: &[Option<&Span>],
    line_count: usize,
    end: f64,
    room: f64,
    limit: f64,
) -> Spans {
    let oldest = minutes.first().copied().unwrap_or(end);
    // Whole minutes, so that a slab never cuts one in two.
    let step = ((end - oldest) / room / MINUTE_S).ceil().max(1.0) * MINUTE_S;
    let anchor = (oldest / step).floor() * step;
    let slabs = ((end - anchor) / step).ceil().max(1.0);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "at most as many slabs as columns"
    )]
    let slab_count = slabs as usize;
    let at: Vec<usize> = (0..count)
        .map(|row| {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "clamped to the slabs"
            )]
            let column = ((minutes[row] - anchor) / step)
                .floor()
                .clamp(0.0, slabs - 1.0) as usize;
            column
        })
        .collect();
    let middles: Vec<f64> = (0..slab_count)
        .map(|column| {
            #[expect(clippy::cast_precision_loss, reason = "a few hundred slabs")]
            let from = anchor + column as f64 * step;
            f64::midpoint(from, (from + step).min(end))
        })
        .collect();
    let kept = middles.iter().filter(|x| **x < limit).count();
    Spans {
        t: middles[..kept].to_vec(),
        lines: (0..line_count)
            .map(|line| {
                let span = coarse.get(line).copied().flatten();
                let mut high: Vec<Option<f64>> = vec![None; slab_count];
                let mut low: Vec<Option<f64>> = vec![None; slab_count];
                let mut sum = vec![0.0; slab_count];
                let mut seen = vec![0_u32; slab_count];
                if let Some(span) = span {
                    for (row, &column) in at.iter().enumerate().take(count) {
                        if let Some(top) = span.high.get(row).copied().flatten() {
                            high[column] = Some(high[column].map_or(top, |was| was.max(top)));
                        }
                        if let Some(bottom) = span.low.get(row).copied().flatten() {
                            low[column] = Some(low[column].map_or(bottom, |was| was.min(bottom)));
                        }
                        if let Some(mean) = span.mean.get(row).copied().flatten() {
                            sum[column] += mean;
                            seen[column] += 1;
                        }
                    }
                }
                high.truncate(kept);
                low.truncate(kept);
                Span {
                    high,
                    low,
                    mean: sum[..kept]
                        .iter()
                        .zip(&seen)
                        .map(|(total, taken)| (*taken > 0).then(|| total / f64::from(*taken)))
                        .collect(),
                }
            })
            .collect(),
    }
}

/// A value rounded half up, towards positive infinity, where Rust's own
/// rounds half away from zero.
pub(crate) fn round_half_up(value: f64) -> f64 {
    (value + 0.5).floor()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An hour of readings at one a second, as the record holds them:
    /// seconds.
    fn an_hour(from: f64, count: usize) -> Vec<f64> {
        (0..count)
            .map(|at| {
                #[expect(clippy::cast_precision_loss, reason = "a few thousand")]
                let at = at as f64;
                from + at
            })
            .collect()
    }

    fn all(t: &[f64], value: f64) -> Vec<Option<f64>> {
        t.iter().map(|_| Some(value)).collect()
    }

    const FROM: f64 = 1_700_000_000.0;

    #[test]
    fn cuts_an_hour_into_about_as_many_slabs_as_it_was_asked_for() {
        let t = an_hour(FROM, 3600);
        let values: Vec<Option<f64>> = (0..3600)
            .map(|at| Some(50.0 + f64::from(at % 10)))
            .collect();
        for columns in [120.0, 240.0, 550.0] {
            let spans = condense(&t, &[&values], columns).expect("condensed");
            #[expect(clippy::cast_precision_loss, reason = "a few hundred")]
            let length = spans.t.len() as f64;
            assert!(
                length > columns * 0.9 && length < columns + 3.0,
                "{columns}"
            );
        }
    }

    #[test]
    fn cuts_an_hour_exactly_where_the_count_divides_it() {
        let t = an_hour(FROM, 3600);
        let values = all(&t, 1.0);
        for (columns, slabs) in [(60.0, 61), (120.0, 121), (240.0, 241)] {
            assert_eq!(
                condense(&t, &[&values], columns).expect("cut").t.len(),
                slabs
            );
        }
    }

    #[test]
    fn does_not_read_the_seconds_it_is_given_as_milliseconds() {
        let t = an_hour(FROM, 3600);
        let spans = condense(&t, &[&all(&t, 60.0)], 120.0).expect("cut");
        assert!(spans.t.len() > 100);
    }

    #[test]
    fn says_there_is_nothing_to_condense_when_every_reading_has_a_column() {
        let t = an_hour(FROM, 100);
        let values = all(&t, 1.0);
        assert!(condense(&t, &[&values], 120.0).is_none());
        assert!(condense(&t, &[&values], 100.0).is_none());
        assert!(condense(&t, &[&values], 99.0).is_some());
    }

    #[test]
    fn gives_every_slab_its_highest_its_lowest_and_their_mean() {
        let t = an_hour(1000.0, 10);
        let values: Vec<Option<f64>> = [0.0, 10.0, 5.0, 5.0, 5.0, 100.0, 0.0, 50.0, 50.0, 50.0]
            .into_iter()
            .map(Some)
            .collect();
        let spans = condense(&t, &[&values], 2.0).expect("cut");
        assert_eq!(spans.t.len(), 2);
        assert_eq!(spans.lines[0].high, [Some(10.0), Some(100.0)]);
        assert_eq!(spans.lines[0].low, [Some(0.0), Some(0.0)]);
        assert_eq!(spans.lines[0].mean, [Some(5.0), Some(50.0)]);
    }

    #[test]
    fn counts_a_reading_that_is_not_there_for_nothing() {
        let t = an_hour(1000.0, 10);
        let mut values = vec![None; 10];
        values[0] = Some(42.0);
        let line = &condense(&t, &[&values], 2.0).expect("cut").lines[0];
        assert_eq!(line.high, [Some(42.0), None]);
        assert_eq!(line.low, [Some(42.0), None]);
        assert_eq!(line.mean, [Some(42.0), None]);
    }

    #[test]
    fn puts_a_slab_s_moment_in_the_middle_of_the_time_it_covers() {
        let t = an_hour(1000.0, 10);
        let spans = condense(&t, &[&all(&t, 1.0)], 2.0).expect("cut");
        assert!((spans.t[1] - spans.t[0] - 5.0).abs() < 1e-9);
    }

    #[test]
    fn keeps_the_same_grid_when_the_record_gains_a_reading() {
        let values = |count: usize| -> Vec<Option<f64>> {
            (0..count)
                .map(|at| {
                    #[expect(clippy::cast_precision_loss, reason = "below seven")]
                    let at = (at % 7) as f64;
                    Some(at)
                })
                .collect()
        };
        let before = condense(&an_hour(FROM, 1200), &[&values(1200)], 120.0).expect("cut");
        let after = condense(&an_hour(FROM, 1201), &[&values(1201)], 120.0).expect("cut");
        assert_ne!(before.t.len(), 0);
        for moment in &before.t {
            assert!(after.t.contains(moment), "{moment}");
        }
    }

    #[test]
    fn refuses_a_record_it_cannot_cut() {
        let t = an_hour(FROM, 10);
        assert!(condense(&t, &[&all(&t, 1.0)], 0.0).is_none());
        assert!(condense(&[], &[&[]], 10.0).is_none());
        assert!(condense(&[5.0, 5.0, 5.0], &[&[Some(1.0), Some(2.0), Some(3.0)]], 2.0).is_none());
    }

    #[test]
    fn condenses_several_lines_against_one_column_of_time() {
        let t = an_hour(1000.0, 10);
        let spans = condense(&t, &[&all(&t, 1.0), &all(&t, 2.0)], 2.0).expect("cut");
        assert_eq!(spans.lines.len(), 2);
        assert_eq!(spans.lines[0].mean, [Some(1.0), Some(1.0)]);
        assert_eq!(spans.lines[1].mean, [Some(2.0), Some(2.0)]);
        assert_eq!(spans.t.len(), 2);
    }

    /// A run of minutes, as the record keeps their starts.
    fn minutes_from(from: f64, count: usize) -> Vec<f64> {
        (0..count)
            .map(|at| {
                #[expect(clippy::cast_precision_loss, reason = "a day of minutes")]
                let at = at as f64;
                from + at * 60.0
            })
            .collect()
    }

    /// Minutes of one line as the service sends them: mean, lowest, highest.
    fn span_of(minutes: &[[Option<f64>; 3]]) -> Span {
        Span {
            mean: minutes.iter().map(|[mean, _, _]| *mean).collect(),
            low: minutes.iter().map(|[_, low, _]| *low).collect(),
            high: minutes.iter().map(|[_, _, high]| *high).collect(),
        }
    }

    fn level(count: usize) -> Span {
        span_of(&vec![[Some(50.0), Some(49.0), Some(51.0)]; count])
    }

    const T0: f64 = 1_700_000_040.0;

    fn somes(values: &[f64]) -> Vec<Option<f64>> {
        values.iter().copied().map(Some).collect()
    }

    #[test]
    fn leaves_a_record_without_minutes_before_its_readings_to_condense() {
        let t = an_hour(T0, 10);
        let values = all(&t, 1.0);
        assert!(joined(&t, &[&values], &[], &[], 550.0).is_none());
        let one = span_of(&[[Some(1.0), Some(1.0), Some(1.0)]]);
        assert!(joined(&t, &[&values], &[T0], &[Some(&one)], 550.0).is_none());
    }

    #[test]
    fn draws_each_minute_at_its_middle_and_the_readings_as_they_were() {
        let minutes = minutes_from(T0 - 180.0, 3);
        let t = an_hour(T0, 10);
        let values: Vec<Option<f64>> = (0..10).map(|at| Some(40.0 + f64::from(at))).collect();
        let coarse = span_of(&[
            [Some(45.0), Some(44.0), Some(46.0)],
            [Some(47.0), Some(46.0), Some(52.0)],
            [Some(48.0), Some(47.0), Some(49.0)],
        ]);
        let drawn = joined(&t, &[&values], &minutes, &[Some(&coarse)], 550.0).expect("joined");
        let mut moments = vec![T0 - 150.0, T0 - 90.0, T0 - 30.0];
        moments.extend(&t);
        assert_eq!(drawn.spans.t, moments);
        let line = &drawn.spans.lines[0];
        let with = |head: [f64; 3]| {
            let mut all = somes(&head);
            all.extend(&values);
            all
        };
        assert_eq!(line.mean, with([45.0, 47.0, 48.0]));
        assert_eq!(line.low, with([44.0, 46.0, 47.0]));
        assert_eq!(line.high, with([46.0, 52.0, 49.0]));
        assert!((drawn.boundary - T0).abs() < 1e-9);
        assert!(!drawn.condensed);
    }

    #[test]
    fn stops_the_minutes_where_the_readings_begin() {
        let first = T0 + 20.0;
        let t = an_hour(first, 5);
        let coarse = span_of(&[
            [Some(40.0), Some(39.0), Some(41.0)],
            [Some(42.0), Some(41.0), Some(43.0)],
        ]);
        let drawn = joined(
            &t,
            &[&all(&t, 50.0)],
            &minutes_from(T0 - 60.0, 2),
            &[Some(&coarse)],
            550.0,
        )
        .expect("joined");
        let moments = &drawn.spans.t;
        assert_eq!(moments[..2], [T0 - 30.0, T0 + 10.0]);
        assert!((moments[2] - first).abs() < 1e-9);
        assert!(moments.windows(2).all(|pair| pair[1] > pair[0]));
        assert!((drawn.boundary - first).abs() < 1e-9);
    }

    #[test]
    fn draws_a_minute_without_a_valid_reading_as_a_gap() {
        let t = an_hour(T0, 5);
        let coarse = span_of(&[
            [Some(45.0), Some(44.0), Some(46.0)],
            [None, None, None],
            [Some(48.0), Some(47.0), Some(49.0)],
        ]);
        let drawn = joined(
            &t,
            &[&all(&t, 50.0)],
            &minutes_from(T0 - 180.0, 3),
            &[Some(&coarse)],
            550.0,
        )
        .expect("joined");
        let line = &drawn.spans.lines[0];
        assert_eq!(line.mean[..3], [Some(45.0), None, Some(48.0)]);
        assert_eq!(line.low[..3], [Some(44.0), None, Some(47.0)]);
        assert_eq!(line.high[..3], [Some(46.0), None, Some(49.0)]);
    }

    #[test]
    fn breaks_the_line_where_minutes_are_missing_and_before_readings_that_come_late() {
        let minutes = [T0 - 900.0, T0 - 840.0, T0 - 360.0];
        let t = an_hour(T0, 5);
        let coarse = span_of(&[
            [Some(40.0), Some(40.0), Some(40.0)],
            [Some(41.0), Some(41.0), Some(41.0)],
            [Some(42.0), Some(42.0), Some(42.0)],
        ]);
        let drawn =
            joined(&t, &[&all(&t, 50.0)], &minutes, &[Some(&coarse)], 550.0).expect("joined");
        let back: Vec<f64> = drawn.spans.t[..5]
            .iter()
            .map(|moment| moment - T0)
            .collect();
        assert_eq!(back, [-870.0, -810.0, -780.0, -330.0, -300.0]);
        assert_eq!(
            drawn.spans.lines[0].mean[..5],
            [Some(40.0), Some(41.0), None, Some(42.0), None]
        );
        assert!(drawn.spans.t[5] >= T0);
        assert_eq!(drawn.spans.lines[0].mean[5], Some(50.0));
    }

    #[test]
    fn condenses_the_readings_into_their_share_of_the_width() {
        let minutes = minutes_from(T0 - 7200.0, 120);
        let coarse = level(120);
        let t = an_hour(T0, 3600);
        let drawn =
            joined(&t, &[&all(&t, 50.0)], &minutes, &[Some(&coarse)], 600.0).expect("joined");
        assert!(drawn.condensed);
        let readings = drawn.spans.t.len() - 120;
        assert!(readings > 180 && readings < 203, "{readings}");
    }

    #[test]
    fn draws_a_line_that_has_no_minutes_as_gaps_before_its_readings() {
        let t = an_hour(T0, 3);
        let coarse = span_of(&[[Some(5.0), Some(4.0), Some(6.0)]]);
        let drawn = joined(
            &t,
            &[&all(&t, 1.0), &all(&t, 2.0)],
            &minutes_from(T0 - 60.0, 1),
            &[Some(&coarse)],
            550.0,
        )
        .expect("joined");
        assert_eq!(drawn.spans.lines[0].mean, somes(&[5.0, 1.0, 1.0, 1.0]));
        assert_eq!(
            drawn.spans.lines[1].mean,
            [None, Some(2.0), Some(2.0), Some(2.0)]
        );
    }

    #[test]
    fn draws_minutes_alone_where_there_are_no_readings_yet() {
        let coarse = span_of(&[
            [Some(1.0), Some(1.0), Some(1.0)],
            [Some(2.0), Some(2.0), Some(2.0)],
        ]);
        let drawn =
            joined(&[], &[&[]], &minutes_from(T0, 2), &[Some(&coarse)], 550.0).expect("joined");
        assert_eq!(drawn.spans.t, [T0 + 30.0, T0 + 90.0]);
        assert!((drawn.boundary - (T0 + 120.0)).abs() < 1e-9);
    }

    /// A day of minutes before an hour of readings, every minute at 50.
    const DAY_T0: f64 = 1_700_006_400.0;
    const DAY: usize = 23 * 60;

    fn a_day() -> (Vec<f64>, Vec<f64>, Span) {
        #[expect(clippy::cast_precision_loss, reason = "a day of minutes")]
        let back = DAY as f64 * 60.0;
        (
            an_hour(DAY_T0, 3600),
            minutes_from(DAY_T0 - back, DAY),
            level(DAY),
        )
    }

    #[test]
    fn condenses_minutes_that_outnumber_the_columns_left_for_them() {
        let (t, minutes, level) = a_day();
        let drawn =
            joined(&t, &[&all(&t, 50.0)], &minutes, &[Some(&level)], 480.0).expect("joined");
        assert!(drawn.spans.t.len() <= 481 && drawn.spans.t.len() > 400);
        assert!(drawn.condensed);
        assert!((drawn.boundary - DAY_T0).abs() < 1e-9);
        assert!(drawn.spans.t.windows(2).all(|pair| pair[1] > pair[0]));
    }

    #[test]
    fn keeps_a_peak_the_height_of_its_column_and_the_mean_of_the_means() {
        let (t, minutes, mut level) = a_day();
        let peak = DAY - 60;
        level.high[peak] = Some(66.0);
        level.mean[peak] = Some(50.8);
        let drawn =
            joined(&t, &[&all(&t, 50.0)], &minutes, &[Some(&level)], 480.0).expect("joined");
        let line = &drawn.spans.lines[0];
        let column = line
            .high
            .iter()
            .position(|high| *high == Some(66.0))
            .expect("the peak");
        assert_eq!(line.low[column], Some(49.0));
        assert!((line.mean[column].expect("a mean") - 150.8 / 3.0).abs() < 1e-5);
        assert_eq!(line.high[column - 1], Some(51.0));
        assert_eq!(line.mean[column + 1], Some(50.0));
    }

    #[test]
    fn leaves_a_gap_where_a_column_holds_no_valid_minute_or_no_minute_at_all() {
        let (t, minutes, mut level) = a_day();
        for at in 600..610 {
            level.mean[at] = None;
            level.low[at] = None;
            level.high[at] = None;
        }
        let keep = |at: usize| !(300..320).contains(&at);
        let kept: Vec<f64> = minutes
            .iter()
            .enumerate()
            .filter(|(at, _)| keep(*at))
            .map(|(_, minute)| *minute)
            .collect();
        let thin = |column: &[Option<f64>]| -> Vec<Option<f64>> {
            column
                .iter()
                .enumerate()
                .filter(|(at, _)| keep(*at))
                .map(|(_, value)| *value)
                .collect()
        };
        let thinned = Span {
            mean: thin(&level.mean),
            low: thin(&level.low),
            high: thin(&level.high),
        };
        let drawn = joined(&t, &[&all(&t, 50.0)], &kept, &[Some(&thinned)], 480.0).expect("joined");
        let mean = &drawn.spans.lines[0].mean;
        let times = &drawn.spans.t;
        let gap_at = |from: f64, to: f64| {
            times
                .iter()
                .zip(mean)
                .any(|(moment, value)| *moment > from && *moment < to && value.is_none())
        };
        assert!(gap_at(minutes[600], minutes[609] + 60.0));
        assert!(gap_at(minutes[300], minutes[319] + 60.0));
        assert!(mean.iter().filter(|value| value.is_none()).count() < 15);
    }

    #[test]
    fn draws_the_minutes_one_each_where_they_fit_as_before() {
        let minutes = minutes_from(DAY_T0 - 300.0 * 60.0, 300);
        let t = an_hour(DAY_T0, 3600);
        let drawn =
            joined(&t, &[&all(&t, 50.0)], &minutes, &[Some(&level(300))], 550.0).expect("joined");
        let before: Vec<f64> = drawn
            .spans
            .t
            .iter()
            .copied()
            .filter(|moment| *moment < DAY_T0)
            .collect();
        assert_eq!(before.len(), 300);
        assert!((before[0] - (DAY_T0 - 300.0 * 60.0 + 30.0)).abs() < 1e-9);
    }
}
