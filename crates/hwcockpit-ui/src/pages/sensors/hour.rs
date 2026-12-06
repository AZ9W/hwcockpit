// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The hour of the picked sensor, out of the service's answer: what the
//! chart of the detail column draws, the lowest, the highest and the mean
//! under it, and where it begins and ends.
//!
//! # The minutes before the readings
//!
//! The service keeps every reading for at most an hour and before them, up to
//! `history_minutes`, a minute at a time (ADR-0056). Both are taken here by the
//! rule the table's "Min (1 h)" and "Max (1 h)" keep (`extremes.rs`): **a
//! minute counts while any part of it is inside the hour** that ends at the
//! newest reading's stamp, and the readings likewise, by the minute they fall
//! in. A minute that begins on or after the first reading is left out, as the
//! chart leaves it out of the picture.
//!
//! # The mean
//!
//! Weighted by time: a minute counts for its sixty seconds - the one the
//! readings begin in for the part of it before them -, a reading for the
//! spacing of the readings, their span over their number.

use hwcockpit_ipc::HistoryResult;

use crate::charts::band::Span;
use crate::charts::history::{Minutes, Samples};
#[cfg(test)]
use crate::extremes::HOUR_MS;

/// How long a minute is, in milliseconds.
const MINUTE_MS: u64 = 60_000;

/// How long a reading counts for in the mean where there is one alone and
/// no spacing to read: the shortest cycle the service runs at.
const LONE_READING_MS: f64 = 1000.0;

/// The lowest, the highest and the mean of the hour (`HourStats`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct HourStats {
    pub(crate) low: f64,
    pub(crate) high: f64,
    pub(crate) mean: f64,
}

/// The hour of one sensor, as the detail column draws and sums it up
/// (`DetailHour`).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct DetailHour {
    /// The readings, in seconds.
    pub(crate) samples: Samples,
    /// The minutes before them, in seconds, one line.
    pub(crate) minutes: Minutes,
    /// The newest moment of the hour, in milliseconds.
    pub(crate) end: Option<u64>,
    /// The oldest moment of the hour - the first minute's start, or the
    /// first reading where no minute stands before it.
    pub(crate) begins: Option<u64>,
    /// None where the hour holds not one valid value.
    pub(crate) stats: Option<HourStats>,
}

/// One value of the answer as a chart wants it: a `NaN` is how a `null`
/// came back over the wire, and is made a gap here.
fn sample(value: Option<f32>) -> Option<f64> {
    value.map(f64::from).filter(|value| !value.is_nan())
}

/// The minute a moment falls in, by its start.
fn minute_of(ms: u64) -> u64 {
    ms / MINUTE_MS * MINUTE_MS
}

/// Milliseconds as the seconds a chart counts in.
#[expect(clippy::cast_precision_loss, reason = "milliseconds since 1970")]
fn seconds(ms: u64) -> f64 {
    ms as f64 / 1000.0
}

/// The hour of the sensor `id` in the service's answer, cut and summed up
/// as the module comment says.
#[cfg(test)]
pub(crate) fn hour_of(answer: Option<&HistoryResult>, id: Option<&str>) -> DetailHour {
    span_of(answer, id, HOUR_MS)
}

/// The same over a span of `span_ms` that ends at the newest reading, the
/// span chosen at the chart's label (ADR-0293): the hour's rule with the
/// span in place of the hour.
pub(crate) fn span_of(
    answer: Option<&HistoryResult>,
    id: Option<&str>,
    span_ms: u64,
) -> DetailHour {
    let (Some(answer), Some(id)) = (answer, id) else {
        return DetailHour::default();
    };
    let series = answer.series.iter().find(|entry| entry.id == id);
    let end = answer
        .t
        .last()
        .copied()
        .or_else(|| answer.minutes.last().map(|start| start + MINUTE_MS));
    let Some(end) = end else {
        return DetailHour::default();
    };
    let oldest = end.saturating_sub(span_ms);
    let in_hour = |ms: u64| minute_of(ms) + MINUTE_MS > oldest;

    // The readings, from the first whose minute reaches into the hour.
    let from = answer
        .t
        .iter()
        .position(|ms| in_hour(*ms))
        .unwrap_or(answer.t.len());
    let stamps = answer.t.get(from..).unwrap_or_default();
    let values: Vec<Option<f64>> = (0..stamps.len())
        .map(|index| {
            sample(
                series
                    .and_then(|series| series.values.get(from + index))
                    .copied(),
            )
        })
        .collect();
    let first = stamps.first().copied();

    // The minutes inside the hour and before the readings.
    let mut kept: Vec<u64> = Vec::new();
    let mut line = Span::default();
    for (index, start) in answer.minutes.iter().enumerate() {
        if !in_hour(*start) || first.is_some_and(|first| *start >= first) {
            continue;
        }
        let minute = series.and_then(|series| series.coarse.get(index));
        kept.push(*start);
        line.mean.push(sample(minute.and_then(|minute| minute.0)));
        line.low.push(sample(minute.and_then(|minute| minute.1)));
        line.high.push(sample(minute.and_then(|minute| minute.2)));
    }

    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    let mut weighed = 0.0;
    let mut weight = 0.0;
    for (index, start) in kept.iter().enumerate() {
        if let Some(bottom) = line.low.get(index).copied().flatten() {
            low = low.min(bottom);
        }
        if let Some(top) = line.high.get(index).copied().flatten() {
            high = high.max(top);
        }
        if let Some(mean) = line.mean.get(index).copied().flatten() {
            // The part of the minute before the readings; all of it where
            // they begin after it has ended.
            #[expect(clippy::cast_precision_loss, reason = "a minute in milliseconds")]
            let lasts = first.map_or(MINUTE_MS, |first| MINUTE_MS.min(first - start)) as f64;
            weighed += mean * lasts;
            weight += lasts;
        }
    }
    let spacing = match (first, stamps.last()) {
        (Some(first), Some(last)) if stamps.len() > 1 => {
            #[expect(clippy::cast_precision_loss, reason = "an hour in milliseconds")]
            let spacing = (last - first) as f64 / (stamps.len() - 1) as f64;
            spacing
        }
        _ => LONE_READING_MS,
    };
    for value in values.iter().copied().flatten() {
        low = low.min(value);
        high = high.max(value);
        weighed += value * spacing;
        weight += spacing;
    }

    DetailHour {
        samples: Samples {
            t: stamps.iter().map(|ms| seconds(*ms)).collect(),
            lines: vec![values],
        },
        minutes: Minutes {
            t: kept.iter().map(|ms| seconds(*ms)).collect(),
            lines: vec![line],
        },
        end: Some(end),
        begins: kept.first().copied().or(first),
        stats: (low.is_finite() && high.is_finite() && weight > 0.0).then(|| HourStats {
            low,
            high,
            mean: weighed / weight,
        }),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::extremes::Extremes;

    /// A moment on the minute, so that the minutes below are easy to count.
    const T0: u64 = 1_790_000_040_000;
    const MINUTE: u64 = 60_000;
    const ID: &str = "a/temp/0";

    /// Readings a second apart from `from` to `to`.
    fn readings(from: u64, to: u64, value: impl Fn(u64) -> Value) -> (Vec<u64>, Vec<Value>) {
        let t: Vec<u64> = (from..=to).step_by(1000).collect();
        let values = t.iter().map(|at| value(*at)).collect();
        (t, values)
    }

    fn answer(value: Value) -> HistoryResult {
        serde_json::from_value(value).expect("an hour")
    }

    /// What `--mock-history=minutes` sends, in small: readings for the last twenty
    /// minutes, and before them a minute at a time back to three hours -
    /// mean 30, from 28 to 32 - with a peak 32 minutes back, a gap 45
    /// minutes back, and a lowest and a highest two hours back.
    fn thinned() -> HistoryResult {
        let (t, values) = readings(T0 - 20 * MINUTE, T0, |_| json!(60));
        let mut minutes = Vec::new();
        let mut coarse = Vec::new();
        for back in (20..=180).rev() {
            minutes.push(T0 - back * MINUTE);
            coarse.push(match back {
                32 => json!([31, 28, 75]),
                45 => json!([null, null, null]),
                120 => json!([30, -5, 99]),
                _ => json!([30, 28, 32]),
            });
        }
        answer(
            json!({ "t": t, "minutes": minutes, "series": [{ "id": ID, "values": values, "coarse": coarse }] }),
        )
    }

    #[test]
    fn nothing_without_an_answer_or_a_pick() {
        assert_eq!(hour_of(None, Some(ID)).stats, None);
        let thinned = thinned();
        assert_eq!(hour_of(Some(&thinned), None).samples.t, Vec::<f64>::new());
    }

    #[test]
    fn the_readings_alone_where_the_service_keeps_no_minutes() {
        let (t, values) = readings(T0 - 3 * MINUTE, T0, |at| {
            json!(if at == T0 { 70 } else { 40 })
        });
        let result = answer(json!({ "t": t, "series": [{ "id": ID, "values": values }] }));
        let hour = hour_of(Some(&result), Some(ID));
        assert_eq!(
            hour.samples.t.first().copied(),
            Some(seconds(T0 - 3 * MINUTE))
        );
        assert_eq!(hour.minutes.t, Vec::<f64>::new());
        assert_eq!(hour.begins, Some(T0 - 3 * MINUTE));
        assert_eq!(hour.end, Some(T0));
        assert_eq!(
            hour.stats.map(|stats| (stats.low, stats.high)),
            Some((40.0, 70.0))
        );
    }

    #[test]
    fn the_minutes_before_the_readings_that_reach_into_the_hour_are_taken() {
        let thinned = thinned();
        let hour = hour_of(Some(&thinned), Some(ID));
        // Sixty minutes back to the twenty-first; the twentieth begins with
        // the first reading, and the readings say it.
        assert_eq!(hour.minutes.t.len(), 40);
        assert_eq!(
            hour.minutes.t.first().copied(),
            Some(seconds(T0 - 60 * MINUTE))
        );
        assert_eq!(
            hour.minutes.t.last().copied(),
            Some(seconds(T0 - 21 * MINUTE))
        );
        assert_eq!(hour.minutes.lines[0].high[60 - 45], None);
        assert_eq!(hour.begins, Some(T0 - 60 * MINUTE));
        assert_eq!(
            hour.end.zip(hour.begins).map(|(end, begins)| end - begins),
            Some(HOUR_MS)
        );
        // The peak inside the hour counts, the figures two hours back do not.
        assert_eq!(
            hour.stats.map(|stats| (stats.low, stats.high)),
            Some((28.0, 75.0))
        );
    }

    #[test]
    fn the_lowest_and_the_highest_are_the_tables() {
        let thinned = thinned();
        let mut extremes = Extremes::default();
        let layout: hwcockpit_ipc::Layout = serde_json::from_value(json!({
            "layout": 1,
            "sensors": [{ "id": ID, "kind": "temperature", "name": "eins" }],
            "controls": [],
        }))
        .expect("a layout");
        extremes.enumerated(&layout);
        extremes.primed(&thinned);
        let stats = hour_of(Some(&thinned), Some(ID)).stats.expect("figures");
        let extent = extremes.of(0).expect("an extent");
        assert_eq!((extent.low, extent.high), (stats.low, stats.high));
    }

    #[test]
    fn the_mean_weighs_a_minute_for_its_minute_and_a_reading_for_its_cycle() {
        let thinned = thinned();
        let hour = hour_of(Some(&thinned), Some(ID));
        // 39 minutes of mean 30, one of 31, one gap; 1201 readings of 60 a
        // second apart.
        let minute = 60_000.0;
        let minutes = 38.0 * 30.0 * minute + 31.0 * minute;
        let fine = 60.0 * 1201.0 * 1000.0;
        let mean = (minutes + fine) / (39.0 * minute + 1201.0 * 1000.0);
        assert!((hour.stats.expect("figures").mean - mean).abs() < 1e-6);
    }

    #[test]
    fn the_minute_the_readings_begin_in_counts_for_its_part_before_them() {
        let (t, values) = readings(T0 - 10 * MINUTE + 15_000, T0, |_| json!(60));
        let count = t.len();
        let result = answer(json!({
            "t": t,
            "minutes": [T0 - 11 * MINUTE, T0 - 10 * MINUTE],
            "series": [{ "id": ID, "values": values, "coarse": [[20, 20, 20], [0, 0, 0]] }],
        }));
        let hour = hour_of(Some(&result), Some(ID));
        assert_eq!(hour.minutes.t.len(), 2);
        let stats = hour.stats.expect("figures");
        assert!(stats.low.abs() < f64::EPSILON);
        #[expect(clippy::cast_precision_loss, reason = "a count of readings")]
        let readings = count as f64;
        let weight = 60_000.0 + 15_000.0 + readings * 1000.0;
        let mean = (20.0 * 60_000.0 + 60.0 * readings * 1000.0) / weight;
        assert!((stats.mean - mean).abs() < 1e-6);
    }

    #[test]
    fn a_reading_that_came_back_as_null_is_a_gap() {
        let (t, values) = readings(T0 - 2000, T0, |at| {
            if at == T0 { Value::Null } else { json!(50) }
        });
        let result = answer(json!({ "t": t, "series": [{ "id": ID, "values": values }] }));
        let hour = hour_of(Some(&result), Some(ID));
        assert_eq!(hour.samples.lines[0], [Some(50.0), Some(50.0), None]);
        assert_eq!(
            hour.stats,
            Some(HourStats {
                low: 50.0,
                high: 50.0,
                mean: 50.0
            })
        );
    }
}
