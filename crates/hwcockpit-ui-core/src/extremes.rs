// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The lowest and the highest reading of the last hour, for every sensor of the
//! layout (ADR-0194): the columns "Min (1 h)" and "Max (1 h)" of the sensors
//! page.
//!
//! # Where the hour comes from
//!
//! From the hour the bridge fetches anyway, and from nothing else: its one
//! answer for the sensors of a layout - for 128 of them at most
//! (`HISTORY_IDS` in `bridge.rs`), which on the machines measured so far is
//! every sensor - is read here as the record of the charts reads it
//! ([`Extremes::primed`]), and every frame after it is folded in
//! ([`Extremes::record`]). The model keeps both, as the bridge's listener
//! writes them (`model.rs`).
//!
//! A sensor the answer did not name has only the frames since the window
//! opened, until the sensors page asks for the rest of its hour
//! ([`Completion`]): through `sensors.history`, thirty-two at a time, once
//! per layout, and only for those. The answer comes back to the model
//! through the event loop ([`Extremes::topped_up`], `app.rs`).
//!
//! # A minute at a time
//!
//! What two figures need of an hour is the lowest and the highest of each
//! minute, and that is kept - sixty-one pairs a sensor, the shape the
//! service keeps its own minutes in (ADR-0056). A minute counts while any
//! part of it is inside the hour, which ends at the newest reading's stamp,
//! the service's clock and not the window's.
//!
//! The window draws every frame from what is here, so no revision to
//! redraw by is kept.

use std::collections::BTreeSet;

use hwcockpit_ipc::{Frame, HistoryResult, Layout};

/// How long a minute is, in milliseconds.
const MINUTE_MS: u64 = 60_000;

/// How far back the two figures reach (`HOUR_MS`).
pub const HOUR_MS: u64 = 60 * MINUTE_MS;

/// How many sensors one question to the service may name
/// (`HISTORY_PER_REQUEST` in `bridge.rs`, `PER_REQUEST`).
pub const PER_REQUEST: usize = 32;

/// The lowest and the highest reading of one sensor over the hour
/// (`Extent`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Extent {
    pub low: f64,
    pub high: f64,
}

/// One minute of one sensor: when it began, its lowest and highest reading.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Minute {
    start: u64,
    low: f64,
    high: f64,
}

/// The minute a moment falls in, by its start.
fn minute_of(ms: u64) -> u64 {
    ms / MINUTE_MS * MINUTE_MS
}

/// A reading the figures may take: a finite number, and nothing else.
fn taken(value: Option<f64>) -> Option<f64> {
    value.filter(|value| value.is_finite())
}

/// Puts one reading into a sensor's minutes, kept oldest first (`fold`):
/// nearly always into the newest minute or a new one after it; an answer of
/// the service can bring older ones, and those are put in their place.
fn fold(minutes: &mut Vec<Minute>, start: u64, low: f64, high: f64) {
    match minutes.binary_search_by_key(&start, |minute| minute.start) {
        Ok(at) => {
            if let Some(there) = minutes.get_mut(at) {
                there.low = there.low.min(low);
                there.high = there.high.max(high);
            }
        }
        Err(at) => minutes.insert(at, Minute { start, low, high }),
    }
}

/// The figures of a sensor's minutes; none where there is not one.
fn extent_of(minutes: &[Minute]) -> Option<Extent> {
    if minutes.is_empty() {
        return None;
    }
    Some(minutes.iter().fold(
        Extent {
            low: f64::INFINITY,
            high: f64::NEG_INFINITY,
        },
        |extent, minute| Extent {
            low: extent.low.min(minute.low),
            high: extent.high.max(minute.high),
        },
    ))
}

/// The two figures of every sensor of the layout (`Extremes`).
#[derive(Debug, Default)]
pub struct Extremes {
    /// Whether the hour the bridge fetched has been read for the layout in
    /// hand; until then nothing is missing.
    pub hour_heard: bool,
    /// The layout the minutes below belong to.
    layout: Option<u64>,
    /// The sensors of the layout, by id, in its order.
    ids: Vec<String>,
    /// Each sensor's minutes, oldest first, in the layout's order.
    minutes: Vec<Vec<Minute>>,
    /// Each sensor's figures as they stand.
    extents: Vec<Option<Extent>>,
    /// The newest moment anything was read for, in milliseconds.
    newest: Option<u64>,
    /// The sensors whose hour the service has sent.
    heard: BTreeSet<String>,
    /// Counts the layouts taken, so that an answer can tell it is for an
    /// old one.
    round: u64,
}

impl Extremes {
    /// Takes the sensors of a layout and forgets the ones before it; the
    /// same layout with the same sensors keeps what it has (`enumerated`).
    pub fn enumerated(&mut self, layout: &Layout) {
        let same = self.layout == Some(layout.layout)
            && layout.sensors.len() == self.ids.len()
            && layout
                .sensors
                .iter()
                .zip(&self.ids)
                .all(|(sensor, id)| sensor.id == *id);
        if same {
            return;
        }
        self.layout = Some(layout.layout);
        self.ids = layout
            .sensors
            .iter()
            .map(|sensor| sensor.id.clone())
            .collect();
        self.minutes = vec![Vec::new(); self.ids.len()];
        self.extents = vec![None; self.ids.len()];
        self.newest = None;
        self.heard.clear();
        self.round += 1;
        self.hour_heard = false;
    }

    /// Takes the hour the bridge fetched for this layout; nothing where
    /// there is no layout yet (`primed`).
    pub fn primed(&mut self, result: &HistoryResult) {
        if self.layout.is_none() {
            return;
        }
        self.take(result);
        self.hour_heard = true;
    }

    /// Takes an hour asked for afterwards, for the sensors it names - where
    /// it was asked for the layout still in hand.
    pub fn topped_up(&mut self, round: u64, result: &HistoryResult) {
        if self.layout.is_none() || round != self.round {
            return;
        }
        self.take(result);
    }

    /// Folds one cycle in; a frame of another layout is not this one's
    /// (`record`).
    pub fn record(&mut self, frame: &Frame) {
        if Some(frame.layout) != self.layout || self.minutes.is_empty() {
            return;
        }
        let start = minute_of(frame.t);
        for (at, minutes) in self.minutes.iter_mut().enumerate() {
            let Some(value) = taken(frame.s.get(at).copied().flatten()) else {
                continue;
            };
            fold(minutes, start, value, value);
            if let Some(slot) = self.extents.get_mut(at) {
                *slot = Some(slot.map_or(
                    Extent {
                        low: value,
                        high: value,
                    },
                    |extent| Extent {
                        low: extent.low.min(value),
                        high: extent.high.max(value),
                    },
                ));
            }
        }
        self.advance(frame.t);
    }

    /// The figures of the sensor at this place of the layout; none without
    /// a reading (`of`).
    pub fn of(&self, at: usize) -> Option<Extent> {
        self.extents.get(at).copied().flatten()
    }

    /// Which layout the figures are of, as the answer to a question asked
    /// for them carries it.
    pub fn round(&self) -> u64 {
        self.round
    }

    /// The sensors whose hour the service has not sent - nothing before the
    /// bridge's own answer has been read (`missing`), each once.
    pub fn missing(&self) -> Vec<String> {
        if !self.hour_heard {
            return Vec::new();
        }
        let mut seen = BTreeSet::new();
        self.ids
            .iter()
            .filter(|id| !self.heard.contains(*id) && seen.insert(id.as_str()))
            .cloned()
            .collect()
    }

    /// Reads an answer of the service into the minutes of the sensors it
    /// names.
    fn take(&mut self, result: &HistoryResult) {
        for series in &result.series {
            let Some(at) = self.ids.iter().position(|id| *id == series.id) else {
                continue;
            };
            let Some(minutes) = self.minutes.get_mut(at) else {
                continue;
            };
            self.heard.insert(series.id.clone());
            // The minutes before the readings (ADR-0056): their lowest and
            // highest are what is kept here, so they go in as they came.
            for (index, start) in result.minutes.iter().enumerate() {
                let minute = series.coarse.get(index);
                let low = taken(minute.and_then(|minute| minute.1).map(f64::from));
                let high = taken(minute.and_then(|minute| minute.2).map(f64::from));
                if let (Some(low), Some(high)) = (low, high) {
                    fold(minutes, minute_of(*start), low, high);
                }
            }
            for (index, ms) in result.t.iter().enumerate() {
                let value = series.values.get(index).copied().map(f64::from);
                if let Some(value) = taken(value) {
                    fold(minutes, minute_of(*ms), value, value);
                }
            }
        }
        if let Some(newest) = result.t.last() {
            self.newest = Some(self.newest.map_or(*newest, |was| was.max(*newest)));
        }
        self.trim();
        self.extents = self
            .minutes
            .iter()
            .map(|minutes| extent_of(minutes))
            .collect();
    }

    /// Moves the end of the hour to `ms`, and works the figures out again
    /// where a minute left it.
    fn advance(&mut self, ms: u64) {
        let before = self.newest;
        let newest = before.map_or(ms, |was| was.max(ms));
        self.newest = Some(newest);
        if before.is_some_and(|before| minute_of(before) == minute_of(newest)) {
            return;
        }
        for at in self.trim() {
            if let (Some(slot), Some(minutes)) = (self.extents.get_mut(at), self.minutes.get(at)) {
                *slot = extent_of(minutes);
            }
        }
    }

    /// Drops the minutes that lie wholly before the hour; the places of the
    /// sensors that lost one.
    fn trim(&mut self) -> Vec<usize> {
        let Some(newest) = self.newest else {
            return Vec::new();
        };
        let oldest = newest.saturating_sub(HOUR_MS);
        let mut dropped = Vec::new();
        for (at, minutes) in self.minutes.iter_mut().enumerate() {
            let drop = minutes
                .iter()
                .take_while(|minute| minute.start + MINUTE_MS <= oldest)
                .count();
            if drop > 0 {
                minutes.drain(..drop);
                dropped.push(at);
            }
        }
        dropped
    }
}

/// What the sensors page has asked for of the sensors the bridge's answer
/// did not name, and is waiting for.
///
/// One question of thirty-two sensors at a time; a question that fails is
/// passed over and its sensors may be asked for again the next time the
/// page opens, and an answer for a layout that has gone is dropped by
/// [`Extremes::topped_up`].
#[derive(Debug, Default)]
pub struct Completion {
    /// The layout the sensors below were asked for, by its round.
    round: u64,
    /// The sensors asked for in that round.
    asked: BTreeSet<String>,
    /// The questions on their way, by number: their round and their
    /// sensors.
    waiting: Vec<(u64, u64, Vec<String>)>,
    /// The number of the next question.
    next: u64,
}

impl Completion {
    /// The questions to put now: every sensor `missing` names and nobody
    /// has asked for, thirty-two to a question, each with its number.
    pub fn ask(&mut self, extremes: &Extremes) -> Vec<(u64, Vec<String>)> {
        if extremes.round() != self.round {
            self.round = extremes.round();
            self.asked.clear();
        }
        let wanted: Vec<String> = extremes
            .missing()
            .into_iter()
            .filter(|id| !self.asked.contains(id))
            .collect();
        wanted
            .chunks(PER_REQUEST)
            .map(|batch| {
                self.asked.extend(batch.iter().cloned());
                let number = self.next;
                self.next += 1;
                self.waiting.push((number, self.round, batch.to_vec()));
                (number, batch.to_vec())
            })
            .collect()
    }

    /// A question was answered or failed: the round it was asked in, for
    /// the answer to be taken in, or nothing for one this does not know.
    /// A failed one's sensors are asked for again next time.
    pub fn landed(&mut self, number: u64, failed: bool) -> Option<u64> {
        let at = self
            .waiting
            .iter()
            .position(|(each, _, _)| *each == number)?;
        let (_, round, batch) = self.waiting.remove(at);
        if failed && round == self.round {
            for id in &batch {
                self.asked.remove(id);
            }
        }
        Some(round)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A moment on the minute, so that the minutes below are easy to count.
    const T0: u64 = 1_790_000_040_000;
    const MINUTE: u64 = 60_000;

    fn layout_of(number: u64, ids: &[String]) -> Layout {
        serde_json::from_value(json!({
            "layout": number,
            "sensors": ids.iter().map(|id| json!({ "id": id, "kind": "temperature", "name": id })).collect::<Vec<_>>(),
            "controls": [],
        }))
        .expect("a layout")
    }

    /// Two temperatures, as a layout names them.
    fn two_sensors(number: u64) -> Layout {
        layout_of(number, &["a/temp/0".to_owned(), "a/temp/1".to_owned()])
    }

    fn at(t: u64, s: &[Option<f64>], layout: u64) -> Frame {
        serde_json::from_value(json!({ "seq": 1, "t": t, "layout": layout, "s": s, "c": [] }))
            .expect("a frame")
    }

    fn result(value: serde_json::Value) -> HistoryResult {
        serde_json::from_value(value).expect("an hour")
    }

    fn started() -> Extremes {
        let mut extremes = Extremes::default();
        extremes.enumerated(&two_sensors(1));
        extremes
    }

    #[expect(clippy::unnecessary_wraps, reason = "an extent as `of` says it")]
    fn extent(low: f64, high: f64) -> Option<Extent> {
        Some(Extent { low, high })
    }

    #[test]
    fn they_are_taken_from_the_hour_fetched_the_minutes_before_it_included() {
        let mut extremes = started();
        extremes.primed(&result(json!({
            "t": [T0 + 10 * MINUTE, T0 + 10 * MINUTE + 1000],
            "minutes": [T0, T0 + MINUTE],
            "series": [
                { "id": "a/temp/0", "values": [40, null], "coarse": [[35, 30, 50], [null, null, null]] },
                { "id": "a/temp/1", "values": [null, 61] },
            ],
        })));
        assert!(extremes.hour_heard);
        assert_eq!(extremes.of(0), extent(30.0, 50.0));
        // A null is no reading, not a small one.
        assert_eq!(extremes.of(1), extent(61.0, 61.0));
    }

    #[test]
    fn they_are_of_what_is_held_and_nothing_where_nothing_is() {
        let mut extremes = started();
        extremes.record(&at(T0, &[Some(42.0), None], 1));
        extremes.record(&at(T0 + 1000, &[Some(44.0), None], 1));
        assert_eq!(extremes.of(0), extent(42.0, 44.0));
        assert_eq!(extremes.of(1), None);
    }

    #[test]
    fn the_frames_push_the_lowest_down_and_the_highest_up() {
        let mut extremes = started();
        extremes.primed(&result(json!({
            "t": [T0],
            "series": [{ "id": "a/temp/0", "values": [50] }, { "id": "a/temp/1", "values": [20] }],
        })));
        extremes.record(&at(T0 + 1000, &[Some(48.0), Some(20.0)], 1));
        extremes.record(&at(T0 + 2000, &[Some(55.0), Some(19.0)], 1));
        assert_eq!(extremes.of(0), extent(48.0, 55.0));
        assert_eq!(extremes.of(1), extent(19.0, 20.0));
        extremes.record(&at(T0 + 3000, &[Some(50.0), Some(19.5)], 1));
        assert_eq!(extremes.of(0), extent(48.0, 55.0));
    }

    #[test]
    fn a_reading_goes_once_its_minute_has_left_the_hour_and_not_before() {
        let mut extremes = started();
        extremes.record(&at(T0, &[Some(90.0), Some(10.0)], 1));
        for minute in 1..=60 {
            extremes.record(&at(T0 + minute * MINUTE, &[Some(50.0), Some(20.0)], 1));
        }
        // An hour after the peak: its minute is still partly in the hour.
        assert_eq!(extremes.of(0), extent(50.0, 90.0));
        assert_eq!(extremes.of(1), extent(10.0, 20.0));
        // A minute later the whole of it lies before the hour.
        extremes.record(&at(T0 + HOUR_MS + MINUTE, &[Some(51.0), Some(21.0)], 1));
        assert_eq!(extremes.of(0), extent(50.0, 51.0));
        assert_eq!(extremes.of(1), extent(20.0, 21.0));
    }

    #[test]
    fn the_minutes_of_the_fetched_hour_go_as_the_frames_move_the_hour_on() {
        let mut extremes = started();
        extremes.primed(&result(json!({
            "t": [T0 + 30 * MINUTE],
            "minutes": [T0],
            "series": [
                { "id": "a/temp/0", "values": [40], "coarse": [[80, 75, 99]] },
                { "id": "a/temp/1", "values": [40], "coarse": [[null, null, null]] },
            ],
        })));
        assert_eq!(extremes.of(0).map(|extent| extent.high), Some(99.0));
        extremes.record(&at(T0 + HOUR_MS + MINUTE, &[Some(41.0), Some(41.0)], 1));
        assert_eq!(extremes.of(0), extent(40.0, 41.0));
    }

    #[test]
    fn another_layout_forgets_everything_and_the_same_one_keeps_it() {
        let mut extremes = started();
        extremes.record(&at(T0, &[Some(42.0), Some(43.0)], 1));
        extremes.enumerated(&two_sensors(1));
        assert_eq!(extremes.of(0), extent(42.0, 42.0));
        extremes.enumerated(&two_sensors(2));
        assert_eq!(extremes.of(0), None);
        assert!(!extremes.hour_heard);
        // A frame of the old layout is not this one's.
        extremes.record(&at(T0 + 1000, &[Some(50.0), Some(50.0)], 1));
        assert_eq!(extremes.of(0), None);
    }

    #[test]
    fn no_hour_is_filed_that_came_before_a_layout() {
        let mut extremes = Extremes::default();
        extremes.primed(&result(
            json!({ "t": [T0], "series": [{ "id": "a/temp/0", "values": [40] }] }),
        ));
        assert!(!extremes.hour_heard);
        extremes.enumerated(&two_sensors(1));
        assert_eq!(extremes.of(0), None);
    }

    /// A layout longer than one question to the service holds.
    fn many(count: usize) -> Layout {
        let ids: Vec<String> = (0..count).map(|index| format!("a/temp/{index}")).collect();
        layout_of(1, &ids)
    }

    #[test]
    fn nothing_is_missing_before_the_bridges_answer_and_afterwards_only_what_it_lacked() {
        let mut extremes = Extremes::default();
        extremes.enumerated(&many(3));
        assert_eq!(extremes.missing(), Vec::<String>::new());
        extremes.primed(&result(
            json!({ "t": [T0], "series": [{ "id": "a/temp/0", "values": [40] }] }),
        ));
        assert_eq!(extremes.missing(), ["a/temp/1", "a/temp/2"]);
    }

    #[test]
    fn the_rest_is_asked_for_thirty_two_at_a_time_once_and_taken_in() {
        let mut extremes = Extremes::default();
        extremes.enumerated(&many(PER_REQUEST + 5));
        extremes.primed(&result(json!({ "t": [T0], "series": [] })));
        let mut completion = Completion::default();
        let asked = completion.ask(&extremes);
        assert_eq!(
            asked.iter().map(|(_, ids)| ids.len()).collect::<Vec<_>>(),
            [PER_REQUEST, 5]
        );
        for (number, ids) in &asked {
            let round = completion.landed(*number, false).expect("asked");
            let series: Vec<_> = ids
                .iter()
                .map(|id| {
                    let value: f64 = id
                        .rsplit('/')
                        .next()
                        .and_then(|n| n.parse().ok())
                        .unwrap_or(0.0);
                    json!({ "id": id, "values": [value] })
                })
                .collect();
            extremes.topped_up(round, &result(json!({ "t": [T0], "series": series })));
        }
        assert_eq!(extremes.of(PER_REQUEST + 4), extent(36.0, 36.0));
        assert_eq!(completion.ask(&extremes), []);
    }

    #[test]
    fn a_question_that_failed_is_asked_again_the_next_time() {
        let mut extremes = Extremes::default();
        extremes.enumerated(&many(2));
        extremes.primed(&result(json!({ "t": [T0], "series": [] })));
        let mut completion = Completion::default();
        let asked = completion.ask(&extremes);
        assert_eq!(completion.ask(&extremes), []);
        for (number, _) in asked {
            completion.landed(number, true);
        }
        assert_eq!(extremes.missing(), ["a/temp/0", "a/temp/1"]);
        assert_eq!(completion.ask(&extremes).len(), 1);
    }

    #[test]
    fn an_answer_for_a_layout_that_has_gone_is_dropped() {
        let mut extremes = Extremes::default();
        extremes.enumerated(&many(2));
        extremes.primed(&result(json!({ "t": [T0], "series": [] })));
        let mut completion = Completion::default();
        let asked = completion.ask(&extremes);
        extremes.enumerated(&two_sensors(2));
        let round = completion.landed(asked[0].0, false).expect("asked");
        extremes.topped_up(
            round,
            &result(json!({ "t": [T0], "series": [{ "id": "a/temp/0", "values": [99] }] })),
        );
        assert_eq!(extremes.of(0), None);
    }
}
