// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The hour behind the current reading (F-052), and which of it the charts
//! draw.
//!
//! The service records the window and sends it once per layout; every cycle
//! after that arrives as a frame and is appended here. Before the readings,
//! up to the setting `history_minutes`, it keeps a minute at a time - mean,
//! lowest and highest - and sends those too (ADR-0056); a reading that falls
//! out of the back of the window is folded into its minute rather than
//! dropped where the setting keeps more than the hour.
//!
//! **Cut in two.** What was recorded is
//! the [`Record`], which the model keeps and the bridge's listener writes
//! (`model.rs`); which sensors a chart draws, in which colour, is the
//! [`Picks`], which the window's state keeps and the person changes. The
//! record keeps a column for every sensor of the layout, filled
//! from the hour the bridge fetched for all of them, so a line picked later
//! has its hour at once and nothing is asked.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use std::collections::{BTreeMap, BTreeSet};

use hwcockpit_ipc::{Frame, HistoryResult, Layout, SensorInfo};

use super::band::{Span, round_half_up};
use super::spark::Hour;

/// How far back the readings reach, in seconds (`WINDOW_S`).
pub(crate) const WINDOW_S: f64 = 3600.0;

/// How long a minute of the service's coarse tier is, in seconds.
const MINUTE_S: f64 = 60.0;

/// The longest history the configuration allows, in seconds: a day. How far
/// back the minutes may reach while the configuration has not been read.
const LONGEST_S: f64 = 24.0 * 3600.0;

/// The length of a cycle where the configuration names none
/// (`DEFAULT_CYCLE_MS`, NF-003).
pub(crate) const DEFAULT_CYCLE_MS: u32 = 1000;

/// How many cycles two frames may lie apart before the record is broken off
/// between them (`GAP_CYCLES`): a stretch the window called stale is drawn as
/// the gap it was.
pub(crate) const GAP_CYCLES: f64 = 3.0;

/// How many lines one chart may draw: four colours, measured to hold apart
/// for normal vision and the common colour vision deficiencies.
pub(crate) const MAX_LINES: usize = 4;

/// The kinds that get a chart, in the order the charts appear.
pub(crate) const CHART_KINDS: [&str; 2] = ["temperature", "speed"];

/// One line of one chart (`Line`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) id: String,
    pub(crate) name: String,
    /// 1 to [`MAX_LINES`]: which of the palette's colours and dashes the
    /// line is drawn in - the sensor's own for as long as it is drawn.
    pub(crate) slot: usize,
    /// Drawn in the ink of a reading that heads no group in place of its
    /// slot's colour; the slot still gives it its dash. The history charts
    /// never set it.
    pub(crate) uncoloured: bool,
}

/// One sensor a chart could draw, for the sheet that picks four (ADR-0093).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Offer {
    pub(crate) id: String,
    pub(crate) name: String,
}

/// One chart (`Track`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Track {
    pub(crate) kind: &'static str,
    pub(crate) lines: Vec<Line>,
    /// Every sensor of this kind, in the order the service enumerates them.
    pub(crate) offered: Vec<Offer>,
}

/// What a chart is drawn from: the moments in seconds, then one column per
/// line (`Samples`).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Samples {
    pub(crate) t: Vec<f64>,
    pub(crate) lines: Vec<Vec<Option<f64>>>,
}

/// What a chart is drawn from before its readings: the start of each minute,
/// in seconds and oldest first, then one span per line (`Minutes`).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Minutes {
    pub(crate) t: Vec<f64>,
    pub(crate) lines: Vec<Span>,
}

/// The narrowest the value axis of a chart may be: a floor that
/// lets a quiet hour look quiet.
pub(crate) fn min_span(kind: &str) -> f64 {
    match kind {
        "speed" => 400.0,
        "power" | "energy" => 5.0,
        "clock" => 200.0,
        "voltage" => 0.05,
        "throughput" => 128.0 * 1024.0,
        // Temperature, load, level and every kind nothing charts yet.
        _ => 10.0,
    }
}

/// The part of a record of minutes that a chart reaching back `seconds` from
/// `newest` draws: every minute whose mark stands inside
/// that span - at its middle, and the one the readings begin in (`first`)
/// in the middle of its part before them.
pub(crate) fn minutes_within(
    record: &Minutes,
    newest: Option<f64>,
    seconds: f64,
    first: Option<f64>,
) -> Minutes {
    let end = newest.or_else(|| record.t.last().map(|last| last + MINUTE_S));
    let Some(end) = end else {
        return record.clone();
    };
    let oldest = end - seconds;
    let drawn_at = |start: f64| match first {
        Some(first) if start + MINUTE_S > first => f64::midpoint(start, first),
        _ => start + MINUTE_S / 2.0,
    };
    let drop = record
        .t
        .iter()
        .take_while(|start| drawn_at(**start) < oldest)
        .count();
    Minutes {
        t: record.t[drop..].to_vec(),
        lines: record
            .lines
            .iter()
            .map(|line| Span {
                mean: line.mean.get(drop..).unwrap_or_default().to_vec(),
                low: line.low.get(drop..).unwrap_or_default().to_vec(),
                high: line.high.get(drop..).unwrap_or_default().to_vec(),
            })
            .collect(),
    }
}

/// A reading as kept: `NaN` where nothing was measured, which an `f32` holds
/// in a quarter of what an optional `f64` takes - an hour of a hundred
/// sensors is some 1.4 MB this way.
type Kept = f32;

/// One reading as a chart wants it (`sample`): `None` for nothing.
fn sample(value: Kept) -> Option<f64> {
    (!value.is_nan()).then_some(f64::from(value))
}

/// One reading as kept.
fn kept(value: Option<f64>) -> Kept {
    #[expect(clippy::cast_possible_truncation, reason = "readings fit an f32")]
    value.map_or(Kept::NAN, |value| value as Kept)
}

/// One sensor's hour borrowed from the record rather than copied out of it
/// (`Readings`): the moments in seconds and what the sensor read at each,
/// nothing where nothing was measured. What reads an hour without drawing it -
/// a range, a mean, a peak, whether a fan turned - reads it this way, so that a
/// frame does not copy the hour once for every core, field or output; a small
/// chart copies the readings alone ([`Taken`]), and a chart with axes the hour
/// it draws ([`Record::plot`]).
///
/// It carries the minutes kept before the readings as well
/// ([`Before`], ADR-0056), and the span a small hour of it is drawn over
/// where its page chose one ([`Readings::spanned`], ADR-0293). Neither
/// changes what [`Readings::iter`] and [`Readings::values`] give - the
/// readings of the hour - so a figure that names the hour keeps it; only
/// what is drawn of it ([`Readings::hour`], [`Taken`]) takes the span.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Readings<'a> {
    pub(crate) moments: &'a [f64],
    values: Values<'a>,
    /// The minutes before the readings, where the record keeps any.
    before: Option<Before<'a>>,
    /// The span a small hour of it is drawn over; none for all of it.
    span: Option<u32>,
}

/// The minutes before a sensor's readings, borrowed from the record
/// (ADR-0056): each minute's start in seconds, oldest first, and its mean,
/// lowest and highest as kept.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Before<'a> {
    pub(crate) starts: &'a [f64],
    coarse: &'a [[Kept; 3]],
}

impl Before<'_> {
    /// A minute's mean, lowest and highest; nothing for a gap.
    pub(crate) fn minute(self, at: usize) -> [Option<f64>; 3] {
        self.coarse.get(at).map_or([None; 3], |[mean, low, high]| {
            [sample(*mean), sample(*low), sample(*high)]
        })
    }
}

#[cfg(test)]
impl<'a> Before<'a> {
    /// Minutes a test hands in: each start, and its mean, lowest and
    /// highest as the record keeps them.
    pub(crate) fn given(starts: &'a [f64], coarse: &'a [[f32; 3]]) -> Self {
        Self { starts, coarse }
    }
}

/// Where a borrowed hour's readings stand.
#[derive(Debug, Clone, Copy)]
enum Values<'a> {
    /// A column of the record, `NaN` for nothing.
    Kept(&'a [Kept]),
    /// Readings as a chart wants them: an hour a test hands in.
    #[cfg(test)]
    Given(&'a [Option<f64>]),
    /// A sensor the layout does not have: a gap at every moment, as
    /// [`Record::plot`] gives it.
    Gap,
}

impl<'a> Readings<'a> {
    /// An hour handed in as a chart wants it, for the tests.
    #[cfg(test)]
    pub(crate) fn given(moments: &'a [f64], values: &'a [Option<f64>]) -> Self {
        Self {
            moments,
            values: Values::Given(values),
            before: None,
            span: None,
        }
    }

    /// The same with the minutes before them, for the tests.
    #[cfg(test)]
    pub(crate) fn with_before(self, before: Before<'a>) -> Self {
        Self {
            before: Some(before),
            ..self
        }
    }

    /// How many readings there are: one per moment on record.
    pub(crate) fn len(self) -> usize {
        match self.values {
            Values::Kept(values) => values.len(),
            #[cfg(test)]
            Values::Given(values) => values.len(),
            Values::Gap => self.moments.len(),
        }
    }

    /// Whether there is no reading, not even a gap: nothing on record.
    pub(crate) fn is_empty(self) -> bool {
        self.len() == 0
    }

    /// The reading at a place; nothing for nothing measured and past the
    /// end.
    pub(crate) fn get(self, at: usize) -> Option<f64> {
        match self.values {
            Values::Kept(values) => values.get(at).copied().and_then(sample),
            #[cfg(test)]
            Values::Given(values) => values.get(at).copied().flatten(),
            Values::Gap => None,
        }
    }

    /// The readings in order.
    pub(crate) fn iter(self) -> impl Iterator<Item = Option<f64>> + 'a {
        (0..self.len()).map(move |at| self.get(at))
    }

    /// The readings copied out, as [`Record::plot`] gives one line.
    pub(crate) fn values(self) -> Vec<Option<f64>> {
        self.iter().collect()
    }

    /// The span a small hour of them is drawn over, where its page chose
    /// one.
    pub(crate) fn span(self) -> Option<u32> {
        self.span
    }

    /// The same readings, a small hour of them drawn over the last
    /// `minutes` (ADR-0293): what they read stays the hour's.
    pub(crate) fn spanned(self, minutes: u32) -> Self {
        Self {
            span: Some(minutes),
            ..self
        }
    }

    /// What a small hour of them draws, with `values` - these readings as a
    /// chart wants them, or what a caller worked out from them - in place
    /// of the readings: their moments, the span chosen and the minutes
    /// before them.
    pub(crate) fn hour<'b>(self, values: &'b [Option<f64>]) -> Hour<'b>
    where
        'a: 'b,
    {
        Hour {
            moments: self.moments,
            values,
            span: self.span,
            before: self.before,
        }
    }
}

/// One sensor's hour as a small chart draws it (`Taken`): its moments in place,
/// its readings copied out once - an [`Hour`] takes readings as a chart wants
/// them, which the record does not keep.
#[derive(Debug, Clone)]
pub(crate) struct Taken<'a> {
    read: Readings<'a>,
    values: Vec<Option<f64>>,
}

impl<'a> Taken<'a> {
    /// A sensor's hour read in place, its readings copied out.
    pub(crate) fn of(hour: Readings<'a>) -> Self {
        Self {
            read: hour,
            values: hour.values(),
        }
    }

    /// The hour as the charts read it, over the span its page chose.
    pub(crate) fn hour(&self) -> Hour<'_> {
        self.read.hour(&self.values)
    }
}

/// A record of these sensors over `seconds` cycles a second apart, each
/// reading what `reading` says for the sensor's place and the second: the
/// hour the cases read in place and hold to its copy ([`Copied`]).
#[cfg(test)]
pub(crate) fn recorded(
    ids: &[&str],
    seconds: u32,
    reading: &dyn Fn(usize, u32) -> Option<f64>,
) -> Record {
    let layout: Layout = serde_json::from_value(serde_json::json!({
        "layout": 1,
        "sensors": ids
            .iter()
            .map(|id| serde_json::json!({ "id": id, "kind": "temperature", "name": id }))
            .collect::<Vec<_>>(),
        "controls": [],
    }))
    .unwrap_or_else(|error| panic!("a layout: {error}"));
    let mut record = Record::default();
    record.enumerated(&layout);
    for second in 0..seconds {
        let s: Vec<Option<f64>> = (0..ids.len()).map(|at| reading(at, second)).collect();
        let frame: Frame = serde_json::from_value(serde_json::json!({
            "seq": 1,
            "t": 1_700_000_000_000_u64 + u64::from(second) * 1000,
            "layout": 1,
            "s": s,
            "c": [],
        }))
        .unwrap_or_else(|error| panic!("a frame: {error}"));
        record.record(&frame);
    }
    record
}

/// A record's hour copied out sensor by sensor, as the pages took it before
/// they read it in place (`Copied`): what the cases hold the figures read in
/// place to.
#[cfg(test)]
#[derive(Debug, Clone)]
pub(crate) struct Copied {
    t: Vec<f64>,
    lines: Vec<(String, Vec<Option<f64>>)>,
    /// A gap at every moment, for a sensor that was not copied.
    gaps: Vec<Option<f64>>,
}

#[cfg(test)]
impl Copied {
    /// These sensors' hours, copied out of the record as [`Record::plot`]
    /// copies them.
    pub(crate) fn of(record: &Record, ids: &[&str]) -> Self {
        let samples = record.plot(ids);
        Self {
            gaps: vec![None; samples.t.len()],
            lines: ids
                .iter()
                .map(|id| (*id).to_owned())
                .zip(samples.lines)
                .collect(),
            t: samples.t,
        }
    }

    /// One sensor's hour out of the copy, handed over as an hour read in
    /// place is; a sensor that was not copied reads as one the record does
    /// not have.
    pub(crate) fn readings(&self, id: &str) -> Readings<'_> {
        let values = self
            .lines
            .iter()
            .find(|(each, _)| each == id)
            .map_or(self.gaps.as_slice(), |(_, values)| values.as_slice());
        Readings::given(&self.t, values)
    }

    /// The copy with one reading changed: the counter-check that what is
    /// worked out from the hour reads it at all.
    pub(crate) fn with(mut self, id: &str, at: usize, value: Option<f64>) -> Self {
        if let Some(slot) = self
            .lines
            .iter_mut()
            .find(|(each, _)| each == id)
            .and_then(|(_, values)| values.get_mut(at))
        {
            *slot = value;
        }
        self
    }
}

/// One sensor's column: its readings, one per moment, and its minutes, one
/// per minute (`Column`).
#[derive(Debug, Clone, Default)]
struct Column {
    /// Where a frame keeps its reading.
    at: usize,
    values: Vec<Kept>,
    /// Mean, lowest and highest of each kept minute.
    coarse: Vec<[Kept; 3]>,
}

/// What a minute of one column gathers while readings are folded into it.
#[derive(Debug, Clone, Copy)]
struct Fold {
    sum: f64,
    count: u32,
    low: f64,
    high: f64,
}

/// The hour on record, and the minutes before it (`History`, its recording
/// half): written by the bridge's listener, read by the charts.
#[derive(Debug, Default)]
pub(crate) struct Record {
    /// The layout the columns belong to.
    layout: Option<u64>,
    /// Its sensors' identifiers, in its order.
    ids: Vec<String>,
    /// Seconds since the epoch, ascending.
    t: Vec<f64>,
    /// The start of each minute kept before the readings, in seconds.
    minutes: Vec<f64>,
    /// One column per sensor of the layout, in its order.
    columns: Vec<Column>,
    /// The rows that are breaks rather than readings, by their moment.
    breaks: Vec<f64>,
    /// The length of a cycle, as the stored configuration names it.
    cycle_ms: Option<u32>,
    /// How many minutes the setting keeps (`history_minutes`).
    kept_minutes: Option<u32>,
}

impl Record {
    /// Takes the sensors of a layout, and forgets the ones before it
    /// (`enumerated`): the same layout of the same sensors keeps the record.
    pub(crate) fn enumerated(&mut self, layout: &Layout) {
        let same = self.layout == Some(layout.layout)
            && self.ids.len() == layout.sensors.len()
            && self
                .ids
                .iter()
                .zip(&layout.sensors)
                .all(|(id, sensor)| *id == sensor.id);
        if same {
            return;
        }
        self.layout = Some(layout.layout);
        self.ids = layout
            .sensors
            .iter()
            .map(|sensor| sensor.id.clone())
            .collect();
        self.t.clear();
        self.minutes.clear();
        self.breaks.clear();
        self.columns = (0..self.ids.len())
            .map(|at| Column {
                at,
                ..Column::default()
            })
            .collect();
    }

    /// No layout: nothing to draw, and nothing that could be added to
    /// (`forget`).
    pub(crate) fn forget(&mut self) {
        *self = Self {
            cycle_ms: self.cycle_ms,
            kept_minutes: self.kept_minutes,
            ..Self::default()
        };
    }

    /// The configuration the record keeps to: the length of a cycle and how
    /// many minutes the setting keeps, read off the stored configuration at
    /// each frame.
    pub(crate) fn configure(&mut self, cycle_ms: u32, kept_minutes: Option<u32>) {
        self.cycle_ms = Some(cycle_ms);
        self.kept_minutes = kept_minutes;
    }

    /// Takes the window the service recorded, in place of what is here
    /// (`primed`), and the minutes before it where it sent any.
    pub(crate) fn primed(&mut self, result: &HistoryResult) {
        if self.columns.is_empty() {
            return;
        }
        #[expect(clippy::cast_precision_loss, reason = "milliseconds since 1970")]
        let seconds = |ms: &u64| *ms as f64 / 1000.0;
        self.t = result.t.iter().map(seconds).collect();
        self.minutes = result.minutes.iter().map(seconds).collect();
        let length = self.t.len();
        for (id, column) in self.ids.iter().zip(&mut self.columns) {
            let sent = result.series.iter().find(|series| series.id == *id);
            column.values = (0..length)
                .map(|index| {
                    sent.and_then(|series| series.values.get(index).copied())
                        .unwrap_or(Kept::NAN)
                })
                .collect();
            column.coarse = coarse_onto(
                &self.minutes,
                &result.minutes,
                sent.map(|series| series.coarse.as_slice()),
            );
        }
        self.breaks.clear();
        self.trim();
    }

    /// Appends one cycle (`record`), after breaking the record off where the
    /// frames were silent for more than [`GAP_CYCLES`] cycles.
    pub(crate) fn record(&mut self, frame: &Frame) {
        if Some(frame.layout) != self.layout || self.columns.is_empty() {
            return;
        }
        #[expect(clippy::cast_precision_loss, reason = "milliseconds since 1970")]
        let at = frame.t as f64 / 1000.0;
        let last = self.t.last().copied();
        if last.is_some_and(|last| at <= last) {
            return;
        }
        if let Some(last) = last
            && !self.ends_broken()
        {
            let cycle = self.cycle();
            if at - last > GAP_CYCLES * cycle {
                self.break_off(last + cycle);
            }
        }
        self.t.push(at);
        for column in &mut self.columns {
            column
                .values
                .push(kept(frame.s.get(column.at).copied().flatten()));
        }
        self.trim();
    }

    /// Marks the record as broken off at `now` (seconds), where the
    /// connection was lost (`interrupt`): one row of nothing, once.
    pub(crate) fn interrupt(&mut self, now: f64) {
        let Some(last) = self.t.last().copied() else {
            return;
        };
        if self.ends_broken() || self.columns.is_empty() {
            return;
        }
        self.break_off(now.max(last + 1.0));
        self.trim();
    }

    /// The samples of these sensors, in the order given: all gap for a sensor
    /// the layout does not have.
    pub(crate) fn plot(&self, ids: &[&str]) -> Samples {
        Samples {
            t: self.t.clone(),
            lines: ids
                .iter()
                .map(|id| match self.column(id) {
                    Some(column) => column.values.iter().map(|value| sample(*value)).collect(),
                    None => vec![None; self.t.len()],
                })
                .collect(),
        }
    }

    /// One sensor's samples borrowed (`readings`): what [`Record::plot`]
    /// copies out for it, without the copy.
    pub(crate) fn readings(&self, id: &str) -> Readings<'_> {
        let column = self.column(id);
        Readings {
            moments: &self.t,
            values: column.map_or(Values::Gap, |column| Values::Kept(&column.values)),
            before: column.map(|column| Before {
                starts: &self.minutes,
                coarse: &column.coarse,
            }),
            span: None,
        }
    }

    /// The minutes before the samples of these sensors, as far back as
    /// `seconds` from the newest reading.
    pub(crate) fn coarse(&self, ids: &[&str], seconds: f64) -> Minutes {
        let length = self.minutes.len();
        let all = Minutes {
            t: self.minutes.clone(),
            lines: ids
                .iter()
                .map(|id| match self.column(id) {
                    Some(column) => Span {
                        mean: column
                            .coarse
                            .iter()
                            .map(|[mean, _, _]| sample(*mean))
                            .collect(),
                        low: column
                            .coarse
                            .iter()
                            .map(|[_, low, _]| sample(*low))
                            .collect(),
                        high: column
                            .coarse
                            .iter()
                            .map(|[_, _, high]| sample(*high))
                            .collect(),
                    },
                    None => Span::gaps(length),
                })
                .collect(),
        };
        minutes_within(
            &all,
            self.t.last().copied(),
            seconds,
            self.t.first().copied(),
        )
    }

    /// The last sample of each sensor, for the legend (`latest`).
    pub(crate) fn latest(&self, ids: &[&str]) -> Vec<Option<f64>> {
        ids.iter()
            .map(|id| {
                self.column(id)
                    .and_then(|column| column.values.last())
                    .and_then(|value| sample(*value))
            })
            .collect()
    }

    /// These sensors' readings taken out of the record, as a sensor nobody
    /// read this hour has none: for the processor page's head with no range
    /// to state, which the made-up service never shows
    /// (`testing/sweeps/processor.rs`).
    #[cfg(test)]
    #[cfg(feature = "mock")]
    pub(crate) fn silence(&mut self, ids: &[String]) {
        for id in ids {
            if let Some(at) = self.ids.iter().position(|known| known == id)
                && let Some(column) = self.columns.get_mut(at)
            {
                column.values.fill(Kept::NAN);
                column.coarse.fill([Kept::NAN; 3]);
            }
        }
    }

    /// How many cycles are on record (`recorded`).
    pub(crate) fn recorded(&self) -> usize {
        self.t.len()
    }

    fn column(&self, id: &str) -> Option<&Column> {
        self.ids
            .iter()
            .position(|known| known == id)
            .and_then(|at| self.columns.get(at))
    }

    /// Whether the last row is a break rather than a reading.
    fn ends_broken(&self) -> bool {
        self.t
            .last()
            .is_some_and(|last| self.breaks.iter().any(|at| at.total_cmp(last).is_eq()))
    }

    /// Writes one row of nothing at `at`, in every column.
    fn break_off(&mut self, at: f64) {
        self.t.push(at);
        for column in &mut self.columns {
            column.values.push(Kept::NAN);
        }
        self.breaks.push(at);
    }

    /// The length of a cycle, in seconds.
    fn cycle(&self) -> f64 {
        let cycle = self
            .cycle_ms
            .filter(|cycle| *cycle > 0)
            .unwrap_or(DEFAULT_CYCLE_MS);
        f64::from(cycle) / 1000.0
    }

    /// Whether readings that leave the window are folded into minutes
    /// rather than dropped.
    fn folds(&self) -> bool {
        match self.kept_minutes {
            Some(kept) => f64::from(kept) * MINUTE_S > WINDOW_S,
            None => !self.minutes.is_empty(),
        }
    }

    /// Drops or folds what has fallen out of the back of the window, and the
    /// minutes that have fallen out of the back of the setting.
    fn trim(&mut self) {
        let Some(newest) = self.t.last().copied() else {
            return;
        };
        let folds = self.folds();
        // Folded a whole minute at a time, so that every minute has all its
        // readings.
        let oldest = if folds {
            ((newest - WINDOW_S) / MINUTE_S).floor() * MINUTE_S
        } else {
            newest - WINDOW_S
        };
        let drop = self.t.iter().take_while(|at| **at < oldest).count();
        if drop > 0 && folds {
            self.fold(drop);
        }
        self.forget_minutes(newest);
        if drop == 0 {
            return;
        }
        self.t.drain(..drop);
        for column in &mut self.columns {
            let reach = drop.min(column.values.len());
            column.values.drain(..reach);
        }
        self.breaks.retain(|at| *at >= oldest);
    }

    /// Folds the first `drop` rows into the minutes they were taken in, as
    /// the service does with a reading that leaves its fine tier.
    /// The one minute that may be here already is the one the service's
    /// readings began in; its mean is weighed by how many cycles fit between
    /// its start and its first row here.
    fn fold(&mut self, drop: usize) {
        let cycle = self.cycle();
        let mut row = 0;
        while row < drop {
            let first = self.t[row];
            let minute = (first / MINUTE_S).floor() * MINUTE_S;
            let mut end = row;
            while end < drop
                && ((self.t[end] / MINUTE_S).floor() * MINUTE_S)
                    .total_cmp(&minute)
                    .is_eq()
            {
                end += 1;
            }
            let last = self.minutes.last().copied();
            if last.is_some_and(|last| minute < last) {
                // Older than a minute already summed up: the service has it.
                row = end;
                continue;
            }
            let joins = last.is_some_and(|last| last.total_cmp(&minute).is_eq());
            if !joins {
                self.minutes.push(minute);
            }
            let before = round_half_up((first - minute) / cycle).max(1.0);
            for column in &mut self.columns {
                let mut fold: Option<Fold> = None;
                for at in row..end {
                    let Some(value) = column.values.get(at).and_then(|value| sample(*value)) else {
                        continue;
                    };
                    fold = Some(fold.map_or(
                        Fold {
                            sum: value,
                            count: 1,
                            low: value,
                            high: value,
                        },
                        |was| Fold {
                            sum: was.sum + value,
                            count: was.count + 1,
                            low: was.low.min(value),
                            high: was.high.max(value),
                        },
                    ));
                }
                if !joins {
                    column.coarse.push(fold.map_or([Kept::NAN; 3], |fold| {
                        [
                            kept(Some(fold.sum / f64::from(fold.count))),
                            kept(Some(fold.low)),
                            kept(Some(fold.high)),
                        ]
                    }));
                    continue;
                }
                let (Some(fold), Some(minute)) = (fold, column.coarse.last_mut()) else {
                    continue;
                };
                let [mean, low, high] = *minute;
                *minute = match sample(mean) {
                    None => [
                        kept(Some(fold.sum / f64::from(fold.count))),
                        kept(Some(fold.low)),
                        kept(Some(fold.high)),
                    ],
                    Some(mean) => [
                        kept(Some(
                            (mean * before + fold.sum) / (before + f64::from(fold.count)),
                        )),
                        kept(Some(sample(low).map_or(fold.low, |low| low.min(fold.low)))),
                        kept(Some(
                            sample(high).map_or(fold.high, |high| high.max(fold.high)),
                        )),
                    ],
                };
            }
            row = end;
        }
    }

    /// Drops the minutes that end before the history the setting keeps,
    /// counted back from the newest reading.
    fn forget_minutes(&mut self, newest: f64) {
        if self.minutes.is_empty() {
            return;
        }
        let reach = self
            .kept_minutes
            .filter(|kept| *kept > 0)
            .map_or(LONGEST_S, |kept| f64::from(kept) * MINUTE_S);
        let oldest = newest - reach;
        let drop = self
            .minutes
            .iter()
            .take_while(|start| **start + MINUTE_S <= oldest)
            .count();
        if drop == 0 {
            return;
        }
        self.minutes.drain(..drop);
        for column in &mut self.columns {
            let reach = drop.min(column.coarse.len());
            column.coarse.drain(..reach);
        }
    }
}

/// The minutes the service sent for one series, read onto the minutes kept
/// here by the start of each: a minute it sent nothing for is
/// a gap, and so is every minute of a series that came without any.
fn coarse_onto(
    onto: &[f64],
    minutes: &[u64],
    sent: Option<&[hwcockpit_ipc::Minute]>,
) -> Vec<[Kept; 3]> {
    let Some(sent) = sent else {
        return vec![[Kept::NAN; 3]; onto.len()];
    };
    onto.iter()
        .map(|start| {
            minutes
                .iter()
                .position(|ms| {
                    #[expect(clippy::cast_precision_loss, reason = "milliseconds since 1970")]
                    let second = round_half_up(*ms as f64 / 1000.0);
                    second.total_cmp(&round_half_up(*start)).is_eq()
                })
                .and_then(|index| sent.get(index))
                .map_or([Kept::NAN; 3], |(mean, low, high)| {
                    let gap = |value: Option<f32>| {
                        value.filter(|value| !value.is_nan()).unwrap_or(Kept::NAN)
                    };
                    [gap(*mean), gap(*low), gap(*high)]
                })
        })
        .collect()
}

/// Which sensors the charts draw, in which colour, and which none may
/// (`History`, its picking half): the person's pick per kind (ADR-0093), the
/// slot each drawn sensor holds, the devices' fixed slots and the sensors
/// barred (ADR-0159).
#[derive(Debug, Clone, Default)]
pub(crate) struct Picks {
    /// The pick per kind, in the order it was made.
    chosen: BTreeMap<&'static str, Vec<String>>,
    /// The slot of each drawn sensor, per kind.
    slots: BTreeMap<&'static str, Vec<(String, usize)>>,
    /// The sensors drawn in a device's slot (`slots.rs`).
    fixed: Vec<(String, usize)>,
    /// The sensors no chart draws or offers.
    barred: BTreeSet<String>,
}

impl Picks {
    /// The charts this layout gets, one per kind it has sensors of, in
    /// [`CHART_KINDS`] order (`enumerated`).
    pub(crate) fn tracks(&mut self, sensors: &[SensorInfo]) -> Vec<Track> {
        CHART_KINDS
            .iter()
            .filter_map(|kind| {
                let found = self.found(kind, sensors);
                if found.is_empty() {
                    return None;
                }
                let drawn = self.drawn(kind, &found);
                let ids: Vec<&str> = drawn.iter().map(|sensor| sensor.id.as_str()).collect();
                let offered: Vec<&str> = found.iter().map(|sensor| sensor.id.as_str()).collect();
                let slots = self.slotted(kind, &ids, &offered);
                Some(Track {
                    kind,
                    lines: drawn
                        .iter()
                        .enumerate()
                        .map(|(index, sensor)| Line {
                            id: sensor.id.clone(),
                            name: sensor.name.clone(),
                            slot: slots
                                .iter()
                                .find(|(id, _)| *id == sensor.id)
                                .map_or(index + 1, |(_, slot)| *slot),
                            uncoloured: false,
                        })
                        .collect(),
                    offered: found
                        .iter()
                        .map(|sensor| Offer {
                            id: sensor.id.clone(),
                            name: sensor.name.clone(),
                        })
                        .collect(),
                })
            })
            .collect()
    }

    /// Takes a new pick for one chart (`choose`).
    pub(crate) fn choose(&mut self, kind: &'static str, ids: Vec<String>) {
        self.chosen.insert(kind, ids);
    }

    /// Names the sensors no chart may draw or offer (`bar`).
    pub(crate) fn bar(&mut self, ids: BTreeSet<String>) {
        self.barred = ids;
    }

    /// Names the sensors drawn in their device's slot (`fixed`).
    pub(crate) fn fixed(&mut self, slots: Vec<(String, usize)>) {
        self.fixed = slots;
    }

    /// Takes the pick stored in `ui.json`.
    pub(crate) fn restore(&mut self, stored: Option<&str>) {
        self.chosen = chosen_from(stored);
    }

    /// The sensors of one kind a chart may draw and offer, in the layout's
    /// order: all of that kind but the barred ones.
    fn found<'a>(&self, kind: &str, sensors: &'a [SensorInfo]) -> Vec<&'a SensorInfo> {
        sensors
            .iter()
            .filter(|sensor| sensor.kind == kind && !self.barred.contains(&sensor.id))
            .collect()
    }

    /// Which of a kind's sensors are drawn: the pick in its
    /// order, where the layout still has them; where that leaves nothing,
    /// the first few the service enumerates. A shorter pick is not filled up.
    fn drawn<'a>(&self, kind: &str, found: &[&'a SensorInfo]) -> Vec<&'a SensorInfo> {
        let wanted = self.chosen.get(kind).map(Vec::as_slice).unwrap_or_default();
        let taken: Vec<&SensorInfo> = wanted
            .iter()
            .filter_map(|id| found.iter().find(|sensor| sensor.id == *id).copied())
            .take(MAX_LINES)
            .collect();
        if taken.is_empty() {
            found.iter().take(MAX_LINES).copied().collect()
        } else {
            taken
        }
    }

    /// Which slot each drawn sensor of a chart holds: a sensor
    /// keeps its slot while it is drawn, one that comes on takes the lowest
    /// free, and a device's sensor takes its device's - those slots given
    /// last to anybody else on a chart that offers the device's sensor.
    fn slotted(
        &mut self,
        kind: &'static str,
        ids: &[&str],
        offered: &[&str],
    ) -> Vec<(String, usize)> {
        let held = self.slots.get(kind).cloned().unwrap_or_default();
        let mut next: Vec<(String, usize)> = ids
            .iter()
            .filter_map(|id| {
                held.iter()
                    .find(|(known, _)| known == id)
                    .map(|(_, slot)| ((*id).to_owned(), *slot))
            })
            .collect();
        let mut claimed: BTreeSet<usize> = BTreeSet::new();
        for (id, slot) in &self.fixed {
            if !ids.contains(&id.as_str()) || claimed.contains(slot) {
                continue;
            }
            claimed.insert(*slot);
            if next
                .iter()
                .any(|(known, taken)| known == id && taken == slot)
            {
                continue;
            }
            next.retain(|(known, taken)| taken != slot && known != id);
            next.push((id.clone(), *slot));
        }
        let reserved: BTreeSet<usize> = self
            .fixed
            .iter()
            .filter(|(id, _)| offered.contains(&id.as_str()))
            .map(|(_, slot)| *slot)
            .collect();
        let order: Vec<usize> = (1..=MAX_LINES)
            .filter(|slot| !reserved.contains(slot))
            .chain((1..=MAX_LINES).filter(|slot| reserved.contains(slot)))
            .collect();
        for id in ids {
            if next.iter().any(|(known, _)| known == id) {
                continue;
            }
            if let Some(slot) = order
                .iter()
                .find(|candidate| !next.iter().any(|(_, taken)| taken == *candidate))
            {
                next.push(((*id).to_owned(), *slot));
            }
        }
        self.slots.insert(kind, next.clone());
        next
    }
}

/// What the stored preference means (ADR-0093): anything this
/// build cannot read is no pick at all, never a refusal to open.
pub(crate) fn chosen_from(stored: Option<&str>) -> BTreeMap<&'static str, Vec<String>> {
    let mut chosen = BTreeMap::new();
    let Some(read) =
        stored.and_then(|stored| serde_json::from_str::<serde_json::Value>(stored).ok())
    else {
        return chosen;
    };
    let Some(held) = read.as_object() else {
        return chosen;
    };
    for kind in CHART_KINDS {
        let Some(ids) = held.get(kind).and_then(serde_json::Value::as_array) else {
            continue;
        };
        let mut once: Vec<String> = Vec::new();
        for id in ids.iter().filter_map(serde_json::Value::as_str) {
            if !once.iter().any(|known| known == id) {
                once.push(id.to_owned());
            }
        }
        if !once.is_empty() {
            chosen.insert(kind, once);
        }
    }
    chosen
}

/// The pick as the preference holds it: a list of sensor ids per kind, in
/// [`CHART_KINDS`] order - written by hand, because a JSON
/// object of `serde_json` sorts its keys, and the same pick has to be the
/// same file.
pub(crate) fn chosen_to(tracks: &[Track]) -> String {
    let held: Vec<String> = CHART_KINDS
        .iter()
        .filter_map(|kind| {
            let track = tracks.iter().find(|track| track.kind == *kind)?;
            if track.lines.is_empty() {
                return None;
            }
            let ids: Vec<serde_json::Value> = track
                .lines
                .iter()
                .map(|line| serde_json::Value::String(line.id.clone()))
                .collect();
            Some(format!(
                "{}:{}",
                serde_json::Value::String((*kind).to_owned()),
                serde_json::Value::Array(ids)
            ))
        })
        .collect();
    format!("{{{}}}", held.join(","))
}

#[cfg(test)]
mod tests {
    //! The record and the picks.

    use super::*;
    use crate::charts::slots::{GRAPHICS_SLOT, PROCESSOR_SLOT};

    const T0: f64 = 1_700_000_000.0;

    fn sensor(id: &str, kind: &str) -> SensorInfo {
        serde_json::from_value(serde_json::json!({ "id": id, "kind": kind, "name": id }))
            .expect("a sensor")
    }

    /// A layout of `count` temperatures and a fan.
    fn with_temperatures(count: usize, layout: u64) -> Layout {
        let mut sensors: Vec<serde_json::Value> = (0..count)
            .map(|at| serde_json::json!({ "id": format!("temp/{at}"), "kind": "temperature", "name": format!("temp/{at}") }))
            .collect();
        sensors.push(serde_json::json!({ "id": "fan/0", "kind": "speed", "name": "fan/0" }));
        serde_json::from_value(
            serde_json::json!({ "layout": layout, "sensors": sensors, "controls": [] }),
        )
        .expect("a layout")
    }

    fn reading(second: f64, temperatures: &[Option<f64>], layout: u64) -> Frame {
        let mut s: Vec<Option<f64>> = temperatures.to_vec();
        s.push(Some(1000.0));
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a test's seconds"
        )]
        let t = (second * 1000.0) as u64;
        serde_json::from_value(
            serde_json::json!({ "seq": 1, "t": t, "layout": layout, "s": s, "c": [] }),
        )
        .expect("a frame")
    }

    /// The window as the service sends it: `count` seconds from `from`.
    fn a_history(
        from: f64,
        count: usize,
        series: &[(&str, Vec<Option<f64>>)],
        minutes: &[f64],
        coarse: &[(&str, Vec<[Option<f64>; 3]>)],
    ) -> HistoryResult {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a test's seconds"
        )]
        let ms = |second: f64| (second * 1000.0) as u64;
        let t: Vec<u64> = (0..count)
            .map(|at| {
                #[expect(clippy::cast_precision_loss, reason = "a few thousand")]
                let at = at as f64;
                ms(from + at)
            })
            .collect();
        serde_json::from_value(serde_json::json!({
            "t": t,
            "minutes": minutes.iter().map(|minute| ms(*minute)).collect::<Vec<_>>(),
            "series": series.iter().map(|(id, values)| {
                let mut entry = serde_json::json!({ "id": id, "values": values });
                if let Some((_, minutes)) = coarse.iter().find(|(named, _)| named == id) {
                    entry["coarse"] = serde_json::json!(minutes);
                }
                entry
            }).collect::<Vec<_>>(),
        }))
        .expect("a history")
    }

    fn somes(values: &[f64]) -> Vec<Option<f64>> {
        values.iter().copied().map(Some).collect()
    }

    fn primed(count: usize) -> Record {
        let mut record = Record::default();
        record.enumerated(&with_temperatures(count, 1));
        record
    }

    #[test]
    fn keeps_the_record_when_the_same_hardware_is_enumerated_again_and_starts_over_otherwise() {
        let mut record = primed(2);
        record.record(&reading(T0, &[Some(40.0), Some(50.0)], 1));
        record.enumerated(&with_temperatures(2, 1));
        assert_eq!(record.recorded(), 1);
        record.enumerated(&with_temperatures(3, 1));
        assert_eq!(record.recorded(), 0);
        record.record(&reading(T0, &[Some(40.0), Some(50.0), None], 1));
        record.enumerated(&with_temperatures(3, 2));
        assert_eq!(record.recorded(), 0);
        record.forget();
        record.record(&reading(T0 + 1.0, &[Some(40.0)], 2));
        assert_eq!(record.recorded(), 0);
    }

    #[test]
    fn counts_time_in_seconds_and_keeps_each_reading_under_its_own_sensor() {
        let mut record = primed(2);
        record.record(&reading(T0, &[Some(40.0), None], 1));
        // A frame for another order of sensors, and one that would draw the
        // line backwards, are dropped.
        record.record(&reading(T0 + 1.0, &[Some(41.0), Some(51.0)], 2));
        record.record(&reading(T0, &[Some(42.0), Some(52.0)], 1));
        let samples = record.plot(&["temp/0", "temp/1", "nowhere"]);
        assert_eq!(samples.t, [T0]);
        assert_eq!(samples.lines, [vec![Some(40.0)], vec![None], vec![None]]);
    }

    /// A sensor's hour read in place says what its copy says - a gap at every
    /// moment for a sensor the layout does not have -, and reads the record's
    /// own moments rather than a copy of them.
    #[test]
    fn an_hour_read_in_place_says_what_its_copy_says_and_copies_nothing() {
        let mut record = primed(2);
        record.record(&reading(T0, &[Some(40.0), None], 1));
        record.record(&reading(T0 + 1.0, &[Some(40.5), Some(51.0)], 1));
        record.record(&reading(T0 + 9.0, &[None, Some(52.25)], 1));
        for id in ["temp/0", "temp/1", "fan/0", "nowhere"] {
            let copied = record.plot(&[id]);
            let read = record.readings(id);
            assert_eq!(read.moments, copied.t.as_slice(), "{id}");
            assert_eq!(read.len(), copied.lines[0].len(), "{id}");
            assert_eq!(read.values(), copied.lines[0], "{id}");
            assert_eq!(read.get(read.len()), None, "{id}");
            assert!(std::ptr::eq(read.moments, record.t.as_slice()), "{id}");
        }
        assert_eq!(
            record.readings("nowhere").values(),
            [None, None, None, None]
        );
    }

    #[test]
    #[expect(
        clippy::float_cmp_const,
        reason = "timestamps in whole seconds, which an f64 holds exactly; the test holds them exactly"
    )]
    fn drops_what_has_fallen_out_of_the_back_of_the_window() {
        let mut record = primed(1);
        record.primed(&a_history(
            T0,
            3601,
            &[("temp/0", (0..3601).map(|at| Some(f64::from(at))).collect())],
            &[],
            &[],
        ));
        assert_eq!(record.recorded(), 3601);
        record.record(&reading(T0 + 3601.0, &[Some(1.0)], 1));
        assert_eq!(record.recorded(), 3601);
        assert_eq!(record.plot(&["temp/0"]).t[0], T0 + 1.0);
    }

    #[test]
    fn writes_one_row_of_nothing_where_the_connection_was_lost_once() {
        let mut record = primed(1);
        record.interrupt(T0);
        assert_eq!(record.recorded(), 0);
        record.record(&reading(T0, &[Some(40.0)], 1));
        record.interrupt(T0 - 50.0);
        record.interrupt(T0 + 9.0);
        let samples = record.plot(&["temp/0"]);
        // Climbing, whatever the clock says, and once.
        assert_eq!(samples.t, [T0, T0 + 1.0]);
        assert_eq!(samples.lines[0], [Some(40.0), None]);
        record.record(&reading(T0 + 10.0, &[Some(41.0)], 1));
        assert_eq!(
            record.plot(&["temp/0"]).lines[0],
            [Some(40.0), None, Some(41.0)]
        );
    }

    #[test]
    fn breaks_the_record_off_after_a_silence_of_more_than_three_cycles() {
        let mut record = primed(1);
        record.record(&reading(T0, &[Some(40.0)], 1));
        record.record(&reading(T0 + 3.0, &[Some(41.0)], 1));
        assert_eq!(record.recorded(), 2);
        record.record(&reading(T0 + 6.5, &[Some(42.0)], 1));
        let samples = record.plot(&["temp/0"]);
        assert_eq!(samples.t, [T0, T0 + 3.0, T0 + 4.0, T0 + 6.5]);
        assert_eq!(samples.lines[0][2], None);
        // The cycle the configuration names.
        let mut slow = primed(1);
        slow.configure(2000, None);
        slow.record(&reading(T0, &[Some(40.0)], 1));
        slow.record(&reading(T0 + 6.0, &[Some(41.0)], 1));
        assert_eq!(slow.recorded(), 2);
    }

    #[test]
    fn keeps_a_sensor_the_service_sent_nothing_for_as_all_gap() {
        let mut record = primed(2);
        record.primed(&a_history(
            T0,
            3,
            &[("temp/0", vec![Some(40.0), None, Some(42.0)])],
            &[],
            &[],
        ));
        let samples = record.plot(&["temp/0", "temp/1"]);
        assert_eq!(samples.lines[0], [Some(40.0), None, Some(42.0)]);
        assert_eq!(samples.lines[1], [None, None, None]);
        assert_eq!(record.latest(&["temp/0", "temp/1"]), [Some(42.0), None]);
    }

    /// A moment on the minute near `T0`.
    const M0: f64 = 1_699_999_980.0;

    #[test]
    fn keeps_the_minutes_the_service_sent_each_under_its_own_sensor() {
        let mut record = primed(2);
        record.primed(&a_history(
            M0,
            3,
            &[
                ("temp/0", somes(&[40.0, 41.0, 42.0])),
                ("temp/1", somes(&[50.0, 51.0, 52.0])),
            ],
            &[M0 - 120.0, M0 - 60.0],
            &[
                (
                    "temp/0",
                    vec![
                        [Some(45.0), Some(44.0), Some(52.0)],
                        [Some(43.0), Some(42.0), Some(44.0)],
                    ],
                ),
                (
                    "temp/1",
                    vec![[Some(55.0), Some(54.0), Some(56.0)], [None, None, None]],
                ),
            ],
        ));
        let minutes = record.coarse(&["temp/0", "temp/1", "nowhere"], WINDOW_S);
        assert_eq!(minutes.t, [M0 - 120.0, M0 - 60.0]);
        assert_eq!(minutes.lines[0].mean, somes(&[45.0, 43.0]));
        assert_eq!(minutes.lines[0].high, somes(&[52.0, 44.0]));
        assert_eq!(minutes.lines[1].mean, [Some(55.0), None]);
        assert_eq!(minutes.lines[2], Span::gaps(2));
    }

    #[test]
    fn hands_a_chart_the_minutes_of_its_span_and_no_more() {
        let mut record = primed(1);
        let starts: Vec<f64> = (0..10)
            .map(|at| M0 - 600.0 + f64::from(at) * 60.0)
            .collect();
        record.primed(&a_history(
            M0,
            1,
            &[("temp/0", somes(&[40.0]))],
            &starts,
            &[(
                "temp/0",
                (0..10).map(|at| [Some(f64::from(at)); 3]).collect(),
            )],
        ));
        let minutes = record.coarse(&["temp/0"], 300.0);
        assert_eq!(
            minutes.t,
            [M0 - 300.0, M0 - 240.0, M0 - 180.0, M0 - 120.0, M0 - 60.0]
        );
        assert_eq!(minutes.lines[0].mean, somes(&[5.0, 6.0, 7.0, 8.0, 9.0]));
    }

    #[test]
    #[expect(
        clippy::float_cmp_const,
        reason = "timestamps in whole seconds, which an f64 holds exactly; the test holds them exactly"
    )]
    fn folds_a_reading_that_leaves_the_window_into_its_minute() {
        let mut record = primed(2);
        record.configure(1000, Some(180));
        let values: Vec<Option<f64>> = (0..3600)
            .map(|at| Some(if at % 60 == 10 { 90.0 } else { 40.0 }))
            .collect();
        record.primed(&a_history(
            M0,
            3600,
            &[("temp/0", values.clone()), ("temp/1", values)],
            &[],
            &[],
        ));
        for second in 0..=60 {
            record.record(&reading(
                M0 + 3600.0 + f64::from(second),
                &[Some(41.0), Some(51.0)],
                1,
            ));
        }
        let minutes = record.coarse(&["temp/0"], LONGEST_S);
        assert_eq!(minutes.t, [M0]);
        assert_eq!(minutes.lines[0].low, [Some(40.0)]);
        assert_eq!(minutes.lines[0].high, [Some(90.0)]);
        let mean = minutes.lines[0].mean[0].expect("a mean");
        assert!((mean - (59.0 * 40.0 + 90.0) / 60.0).abs() < 1e-5, "{mean}");
        assert_eq!(record.plot(&["temp/0"]).t[0], M0 + 60.0);
    }

    #[test]
    fn joins_the_readings_of_the_minute_the_service_s_readings_began_in_to_its_part() {
        let mut record = primed(2);
        record.configure(1000, Some(180));
        let count = 3600 - 20;
        let values: Vec<Option<f64>> = (0..count)
            .map(|at| Some(if at < 40 { 60.0 } else { 40.0 }))
            .collect();
        record.primed(&a_history(
            M0 + 20.0,
            count,
            &[("temp/0", values)],
            &[M0 - 60.0, M0],
            &[(
                "temp/0",
                vec![
                    [Some(40.0), Some(39.0), Some(41.0)],
                    [Some(30.0), Some(29.0), Some(31.0)],
                ],
            )],
        ));
        for second in 0..=60 {
            record.record(&reading(
                M0 + 3600.0 + f64::from(second),
                &[Some(41.0), Some(51.0)],
                1,
            ));
        }
        let minutes = record.coarse(&["temp/0", "temp/1"], LONGEST_S);
        assert_eq!(minutes.t, [M0 - 60.0, M0]);
        let mean = minutes.lines[0].mean[1].expect("a mean");
        assert!((mean - 50.0).abs() < 1e-5, "{mean}");
        assert_eq!(minutes.lines[0].low[1], Some(29.0));
        assert_eq!(minutes.lines[0].high[1], Some(60.0));
        assert_eq!(minutes.lines[1].mean, [None, None]);
    }

    #[test]
    #[expect(
        clippy::float_cmp_const,
        reason = "timestamps in whole seconds, which an f64 holds exactly; the test holds them exactly"
    )]
    fn forgets_the_minutes_that_fall_out_of_the_back_of_the_setting() {
        let mut record = primed(1);
        record.configure(1000, Some(120));
        let starts: Vec<f64> = (0..121)
            .map(|at| M0 - 7260.0 + f64::from(at) * 60.0)
            .collect();
        record.primed(&a_history(
            M0,
            60,
            &[("temp/0", vec![Some(40.0); 60])],
            &starts,
            &[("temp/0", vec![[Some(1.0); 3]; 121])],
        ));
        let minutes = record.coarse(&["temp/0"], LONGEST_S);
        assert_eq!(minutes.t.len(), 120);
        assert_eq!(minutes.t[0], M0 - 7200.0);
    }

    #[test]
    fn cuts_the_record_as_it_always_did_where_the_setting_keeps_the_hour() {
        let mut record = primed(1);
        record.configure(1000, Some(60));
        record.primed(&a_history(
            T0,
            3700,
            &[("temp/0", (0..3700).map(|at| Some(f64::from(at))).collect())],
            &[],
            &[],
        ));
        assert_eq!(record.recorded(), 3601);
        assert_eq!(record.coarse(&["temp/0"], LONGEST_S).t.len(), 0);
    }

    #[test]
    fn the_minutes_a_chart_is_handed_are_those_whose_mark_lies_in_its_span() {
        let minutes = Minutes {
            t: vec![0.0, 60.0, 120.0],
            lines: vec![Span {
                mean: somes(&[1.0, 2.0, 3.0]),
                low: somes(&[1.0, 2.0, 3.0]),
                high: somes(&[1.0, 2.0, 3.0]),
            }],
        };
        let within = minutes_within(&minutes, Some(180.0), 80.0, None);
        assert_eq!(within.t, [120.0]);
        assert_eq!(within.lines[0].mean, [Some(3.0)]);
        assert_eq!(minutes_within(&minutes, Some(180.0), 3600.0, None), minutes);
        assert_eq!(minutes_within(&minutes, None, 60.0, None).t, [120.0]);
        assert_eq!(
            minutes_within(&minutes, Some(3730.0), 3600.0, Some(130.0))
                .t
                .len(),
            0
        );
        assert_eq!(
            minutes_within(&minutes, Some(3730.0), 3610.0, Some(130.0)).t,
            [120.0]
        );
    }

    #[test]
    fn the_narrowest_a_value_axis_may_be() {
        assert!((min_span("temperature") - 10.0).abs() < f64::EPSILON);
        assert!((min_span("speed") - 400.0).abs() < f64::EPSILON);
        assert!((min_span("throughput") - 131_072.0).abs() < f64::EPSILON);
        assert!((min_span("voltage") - 0.05).abs() < f64::EPSILON);
        assert!((min_span("something") - 10.0).abs() < f64::EPSILON);
        assert!((min_span("power") - 5.0).abs() < f64::EPSILON);
        assert!((min_span("clock") - 200.0).abs() < f64::EPSILON);
        assert!((min_span("load") - 10.0).abs() < f64::EPSILON);
    }

    #[test]
    fn keeps_a_position_the_frame_does_not_reach_as_a_hole_either() {
        // A frame shorter than the layout - a service that answered with
        // fewer readings than it enumerated sensors.
        let mut record = primed(2);
        let short: Frame = serde_json::from_value(serde_json::json!({
            "seq": 1, "t": 1_700_000_000_000_u64, "layout": 1, "s": [40.0], "c": []
        }))
        .expect("a frame");
        record.record(&short);
        assert_eq!(record.latest(&["temp/0", "temp/1"]), [Some(40.0), None]);
    }

    #[test]
    fn takes_the_window_the_service_recorded_in_place_of_what_is_here() {
        // That is what makes a reconnection whole again: the service knows
        // the ten minutes the window was away, and this does not.
        let mut record = primed(2);
        record.record(&reading(T0, &[Some(99.0), Some(99.0)], 1));
        record.primed(&a_history(
            T0 + 100.0,
            3,
            &[
                ("temp/0", somes(&[40.0, 41.0, 42.0])),
                ("temp/1", somes(&[50.0, 51.0, 52.0])),
            ],
            &[],
            &[],
        ));
        assert_eq!(record.recorded(), 3);
        let samples = record.plot(&["temp/0"]);
        assert_eq!(samples.t, [T0 + 100.0, T0 + 101.0, T0 + 102.0]);
        assert_eq!(samples.lines[0], somes(&[40.0, 41.0, 42.0]));
    }

    #[test]
    fn reads_a_series_that_stopped_short_as_holes_to_the_end() {
        let mut record = primed(2);
        record.primed(&a_history(T0, 3, &[("temp/0", somes(&[40.0]))], &[], &[]));
        assert_eq!(record.plot(&["temp/0"]).lines[0], [Some(40.0), None, None]);
    }

    #[test]
    fn files_nothing_while_there_is_no_layout_to_file_it_under() {
        let mut record = primed(2);
        record.forget();
        record.primed(&a_history(
            T0,
            2,
            &[("temp/0", somes(&[40.0, 41.0]))],
            &[],
            &[],
        ));
        assert_eq!(record.recorded(), 0);
    }

    #[test]
    fn forgets_the_minutes_with_the_layout_they_belong_to() {
        let mut record = primed(2);
        record.primed(&a_history(
            M0,
            1,
            &[("temp/0", somes(&[40.0]))],
            &[M0 - 60.0],
            &[("temp/0", vec![[Some(1.0); 3]])],
        ));
        assert_eq!(record.coarse(&["temp/0"], WINDOW_S).t, [M0 - 60.0]);
        record.enumerated(&with_temperatures(3, 2));
        let minutes = record.coarse(&["temp/0"], WINDOW_S);
        assert!(minutes.t.is_empty() && minutes.lines[0].mean.is_empty());
    }

    #[test]
    fn leaves_a_chosen_sensor_the_hardware_no_longer_has_out_of_the_pick() {
        let mut picks = Picks::default();
        picks.tracks(&sensors(6));
        picks.choose(
            "temperature",
            vec!["temp/5".to_owned(), "temp/1".to_owned()],
        );
        picks.tracks(&sensors(6));
        // The board was changed: four temperatures now, under a new number.
        assert_eq!(
            ids(&picks.tracks(&with_temperatures(4, 2).sensors)[0]),
            ["temp/1"]
        );
    }

    #[test]
    fn holds_the_pick_across_an_enumeration_of_the_same_hardware() {
        // A reconnection enumerates again. A pick thrown away there would be
        // a pick that lasts until the service hiccups: the record forgets,
        // the picks are the window's.
        let mut record = primed(6);
        let mut picks = Picks::default();
        picks.tracks(&sensors(6));
        picks.choose(
            "temperature",
            vec!["temp/5".to_owned(), "temp/0".to_owned()],
        );
        picks.tracks(&sensors(6));
        record.forget();
        record.enumerated(&with_temperatures(6, 1));
        assert_eq!(ids(&picks.tracks(&sensors(6))[0]), ["temp/5", "temp/0"]);
    }

    /// The slot of each drawn line of a kind's chart, by sensor.
    fn slots_of(tracks: &[Track], kind: &str) -> BTreeMap<String, usize> {
        tracks
            .iter()
            .find(|track| track.kind == kind)
            .map(|track| {
                track
                    .lines
                    .iter()
                    .map(|line| (line.id.clone(), line.slot))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn slot_map(pairs: &[(&str, usize)]) -> BTreeMap<String, usize> {
        pairs
            .iter()
            .map(|(id, slot)| ((*id).to_owned(), *slot))
            .collect()
    }

    fn pick(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn the_colour_of_a_line_is_kept_across_an_enumeration_of_the_same_hardware() {
        let mut picks = Picks::default();
        picks.tracks(&sensors(6));
        picks.choose("temperature", pick(&["temp/1", "temp/2"]));
        picks.tracks(&sensors(6));
        picks.choose("temperature", pick(&["temp/2"]));
        picks.tracks(&sensors(6));
        // The third colour since the first enumeration drew it there.
        assert_eq!(
            slots_of(&picks.tracks(&sensors(6)), "temperature"),
            slot_map(&[("temp/2", 3)])
        );
    }

    #[test]
    fn the_colour_of_a_line_is_never_the_same_for_two_lines_of_one_chart() {
        let mut picks = Picks::default();
        picks.tracks(&sensors(6));
        for chosen in [
            &["temp/0", "temp/1"][..],
            &["temp/1", "temp/4", "temp/5"],
            &["temp/4", "temp/5", "temp/0", "temp/2"],
            &["temp/2"],
            &["temp/3", "temp/2", "temp/1", "temp/0"],
        ] {
            picks.choose("temperature", pick(chosen));
            let taken: Vec<usize> = slots_of(&picks.tracks(&sensors(6)), "temperature")
                .into_values()
                .collect();
            let apart: BTreeSet<usize> = taken.iter().copied().collect();
            assert_eq!(apart.len(), taken.len(), "{chosen:?}");
            assert!(
                taken.iter().all(|slot| (1..=MAX_LINES).contains(slot)),
                "{chosen:?}"
            );
        }
    }

    const PROCESSOR: &str = "cpu/0/temp/package";

    /// Four board temperatures and the processor's, last as on a real board.
    fn with_processor() -> Vec<SensorInfo> {
        let mut all: Vec<SensorInfo> = (0..4)
            .map(|at| sensor(&format!("temp/{at}"), "temperature"))
            .collect();
        all.push(sensor(PROCESSOR, "temperature"));
        all
    }

    fn processor_only() -> Vec<(String, usize)> {
        vec![(PROCESSOR.to_owned(), PROCESSOR_SLOT)]
    }

    #[test]
    fn the_processor_s_colour_is_given_to_another_only_when_the_other_three_are_taken() {
        let mut picks = Picks::default();
        picks.fixed(processor_only());
        // The first four of the enumeration, all of them the board's.
        assert_eq!(
            slots_of(&picks.tracks(&with_processor()), "temperature"),
            slot_map(&[("temp/0", 2), ("temp/1", 3), ("temp/2", 4), ("temp/3", 1)])
        );
        // The processor ticked: the oldest goes, and whoever held the first
        // colour moves to the one that was freed - the one case a drawn line
        // changes colour - and the processor takes its own back.
        picks.choose(
            "temperature",
            pick(&["temp/1", "temp/2", "temp/3", PROCESSOR]),
        );
        assert_eq!(
            slots_of(&picks.tracks(&with_processor()), "temperature"),
            slot_map(&[("temp/1", 3), ("temp/2", 4), ("temp/3", 2), (PROCESSOR, 1)])
        );
    }

    #[test]
    fn the_processor_s_colour_goes_to_anybody_on_a_chart_that_cannot_draw_it() {
        let mut picks = Picks::default();
        picks.fixed(processor_only());
        let tracks = picks.tracks(&sensors(2));
        assert_eq!(slots_of(&tracks, "speed"), slot_map(&[("fan/0", 1)]));
        // No processor among the temperatures here either.
        assert_eq!(
            slots_of(&tracks, "temperature"),
            slot_map(&[("temp/0", 1), ("temp/1", 2)])
        );
    }

    #[test]
    fn the_processor_takes_the_first_colour_on_charts_already_drawn_when_named_late() {
        // `system.info` can arrive after the layout.
        let mut picks = Picks::default();
        picks.tracks(&with_processor());
        picks.choose("temperature", pick(&["temp/0", PROCESSOR]));
        assert_eq!(
            slots_of(&picks.tracks(&with_processor()), "temperature"),
            slot_map(&[("temp/0", 1), (PROCESSOR, 2)])
        );
        picks.fixed(processor_only());
        assert_eq!(
            slots_of(&picks.tracks(&with_processor()), "temperature"),
            slot_map(&[(PROCESSOR, 1), ("temp/0", 2)])
        );
    }

    const CARD: &str = "gpu/nvidia/0/temp";
    const IGPU: &str = "gpu/intel/0/temp";
    const CARD_FAN: &str = "gpu/nvidia/0/fan";

    /// The board's temperatures, the processor's, two adapters' and a card
    /// fan.
    fn with_graphics() -> Vec<SensorInfo> {
        let mut all: Vec<SensorInfo> = (0..3)
            .map(|at| sensor(&format!("temp/{at}"), "temperature"))
            .collect();
        all.extend([
            sensor(PROCESSOR, "temperature"),
            sensor(CARD, "temperature"),
            sensor(IGPU, "temperature"),
            sensor("fan/0", "speed"),
            sensor(CARD_FAN, "speed"),
        ]);
        all
    }

    /// As `fixed_of` hands them for a processor, a card and an Intel adapter.
    fn devices() -> Vec<(String, usize)> {
        vec![
            (PROCESSOR.to_owned(), PROCESSOR_SLOT),
            (CARD.to_owned(), GRAPHICS_SLOT),
            (CARD_FAN.to_owned(), GRAPHICS_SLOT),
            (IGPU.to_owned(), GRAPHICS_SLOT),
        ]
    }

    #[test]
    fn the_graphics_temperature_is_the_third_wherever_it_stands_in_the_pick() {
        let mut picks = Picks::default();
        picks.fixed(devices());
        picks.tracks(&with_graphics());
        picks.choose("temperature", pick(&[CARD, "temp/0", PROCESSOR]));
        assert_eq!(
            slots_of(&picks.tracks(&with_graphics()), "temperature"),
            slot_map(&[(CARD, 3), ("temp/0", 2), (PROCESSOR, 1)])
        );
    }

    #[test]
    fn the_graphics_slot_goes_to_the_first_adapter_named_where_two_are_drawn() {
        let mut picks = Picks::default();
        picks.fixed(devices());
        picks.tracks(&with_graphics());
        picks.choose("temperature", pick(&[IGPU, CARD]));
        // The card is named first; the Intel adapter is drawn like any
        // sensor.
        assert_eq!(
            slots_of(&picks.tracks(&with_graphics()), "temperature"),
            slot_map(&[(CARD, 3), (IGPU, 2)])
        );
    }

    #[test]
    fn the_card_s_fan_is_drawn_in_the_graphics_slot_on_the_speed_chart() {
        let mut picks = Picks::default();
        picks.fixed(devices());
        picks.tracks(&with_graphics());
        picks.choose("speed", pick(&["fan/0", CARD_FAN]));
        assert_eq!(
            slots_of(&picks.tracks(&with_graphics()), "speed"),
            slot_map(&[("fan/0", 1), (CARD_FAN, 3)])
        );
    }

    #[test]
    fn the_graphics_take_the_third_colour_on_charts_already_drawn_when_named_late() {
        let mut picks = Picks::default();
        picks.tracks(&with_graphics());
        picks.choose("temperature", pick(&[CARD]));
        picks.tracks(&with_graphics());
        picks.choose("temperature", pick(&[CARD, "temp/0", "temp/1"]));
        assert_eq!(
            slots_of(&picks.tracks(&with_graphics()), "temperature"),
            slot_map(&[(CARD, 1), ("temp/0", 2), ("temp/1", 3)])
        );
        picks.fixed(devices());
        // The card takes three; whoever held it is given the free one.
        assert_eq!(
            slots_of(&picks.tracks(&with_graphics()), "temperature"),
            slot_map(&[(CARD, 3), ("temp/0", 2), ("temp/1", 4)])
        );
    }

    #[test]
    fn a_bar_leaves_the_other_kinds_and_the_other_sensors_alone() {
        let mut picks = Picks::default();
        picks.bar(BTreeSet::from(["temp/0".to_owned()]));
        let tracks = picks.tracks(&sensors(2));
        assert_eq!(ids(&tracks[1]), ["fan/0"]);
        assert_eq!(ids(&tracks[0]), ["temp/1"]);
        // A kind whose every sensor is barred has no chart.
        picks.bar(BTreeSet::from(["fan/0".to_owned()]));
        assert_eq!(
            picks
                .tracks(&sensors(2))
                .iter()
                .map(|track| track.kind)
                .collect::<Vec<_>>(),
            ["temperature"]
        );
    }

    fn sensors(count: usize) -> Vec<SensorInfo> {
        with_temperatures(count, 1).sensors
    }

    fn ids(track: &Track) -> Vec<&str> {
        track.lines.iter().map(|line| line.id.as_str()).collect()
    }

    fn slots(track: &Track) -> Vec<usize> {
        track.lines.iter().map(|line| line.slot).collect()
    }

    #[test]
    fn gives_each_kind_with_sensors_a_chart_and_draws_the_first_few() {
        let mut picks = Picks::default();
        let tracks = picks.tracks(&sensors(6));
        assert_eq!(
            tracks.iter().map(|track| track.kind).collect::<Vec<_>>(),
            ["temperature", "speed"]
        );
        assert_eq!(ids(&tracks[0]), ["temp/0", "temp/1", "temp/2", "temp/3"]);
        assert_eq!(tracks[0].offered.len(), 6);
        let none = picks.tracks(&[sensor("fan/0", "speed")]);
        assert_eq!(none.len(), 1);
    }

    #[test]
    fn draws_what_was_picked_in_its_order_and_does_not_fill_it_up() {
        let mut picks = Picks::default();
        picks.choose(
            "temperature",
            vec!["temp/5".to_owned(), "temp/2".to_owned()],
        );
        let tracks = picks.tracks(&sensors(6));
        assert_eq!(ids(&tracks[0]), ["temp/5", "temp/2"]);
        // A pick the hardware no longer has falls back to the service's order.
        picks.choose("temperature", vec!["gone".to_owned()]);
        assert_eq!(ids(&picks.tracks(&sensors(6))[0]).len(), 4);
    }

    #[test]
    fn the_preference_is_read_back_exactly_as_it_was_written() {
        let mut picks = Picks::default();
        picks.choose(
            "temperature",
            vec!["temp/1".to_owned(), "temp/0".to_owned()],
        );
        let stored = chosen_to(&picks.tracks(&sensors(3)));
        assert_eq!(
            stored,
            r#"{"temperature":["temp/1","temp/0"],"speed":["fan/0"]}"#
        );
        let read = chosen_from(Some(&stored));
        assert_eq!(read["temperature"], ["temp/1", "temp/0"]);
        assert!(chosen_from(None).is_empty());
        assert!(chosen_from(Some("not json")).is_empty());
        let mixed = chosen_from(Some(
            r#"{"temperature":["a",3,"a","b"],"voltage":["x"],"speed":[]}"#,
        ));
        assert_eq!(mixed.len(), 1);
        assert_eq!(mixed["temperature"], ["a", "b"]);
    }

    #[test]
    fn a_line_keeps_its_colour_and_one_that_comes_on_takes_the_lowest_free() {
        let mut picks = Picks::default();
        let all: Vec<String> = (0..4).map(|at| format!("temp/{at}")).collect();
        picks.choose("temperature", all.clone());
        assert_eq!(slots(&picks.tracks(&sensors(6))[0]), [1, 2, 3, 4]);
        // The first taken off: the others stay.
        picks.choose("temperature", all[1..].to_vec());
        assert_eq!(slots(&picks.tracks(&sensors(6))[0]), [2, 3, 4]);
        // A fifth comes on and takes the slot that is free.
        let mut more = all[1..].to_vec();
        more.push("temp/5".to_owned());
        picks.choose("temperature", more);
        assert_eq!(slots(&picks.tracks(&sensors(6))[0]), [2, 3, 4, 1]);
    }

    #[test]
    fn the_devices_slots_are_theirs_and_given_last_to_anybody_else() {
        let mut picks = Picks::default();
        picks.fixed(vec![
            ("temp/5".to_owned(), PROCESSOR_SLOT),
            ("temp/4".to_owned(), GRAPHICS_SLOT),
        ]);
        let tracks = picks.tracks(&sensors(6));
        // The first four drawn, with the two devices' slots kept for last.
        assert_eq!(slots(&tracks[0]), [2, 4, 1, 3]);
        picks.choose(
            "temperature",
            vec!["temp/0".to_owned(), "temp/5".to_owned()],
        );
        assert_eq!(slots(&picks.tracks(&sensors(6))[0]), [2, PROCESSOR_SLOT]);
    }

    #[test]
    fn a_barred_sensor_is_neither_drawn_nor_offered_and_comes_back_once_it_is_not() {
        let mut picks = Picks::default();
        picks.bar(BTreeSet::from(["temp/0".to_owned()]));
        let tracks = picks.tracks(&sensors(6));
        assert_eq!(ids(&tracks[0]), ["temp/1", "temp/2", "temp/3", "temp/4"]);
        assert_eq!(tracks[0].offered.len(), 5);
        picks.choose(
            "temperature",
            vec!["temp/0".to_owned(), "temp/2".to_owned()],
        );
        assert_eq!(ids(&picks.tracks(&sensors(6))[0]), ["temp/2"]);
        picks.bar(BTreeSet::new());
        assert_eq!(ids(&picks.tracks(&sensors(6))[0]), ["temp/0", "temp/2"]);
    }
}
