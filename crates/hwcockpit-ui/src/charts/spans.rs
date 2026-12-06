// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How far back each chart looks (ADR-0293).
//!
//! The spans on offer - the four of an hour and less always ([`SHORT_SPANS`]),
//! and past the hour as far as the setting `history_minutes` keeps (ADR-0056):
//! six hours and a day where it keeps that much, and a setting of whole hours
//! between them as the last ([`ranges_for`]) - and which of them a chart draws
//! ([`Spans`]).
//!
//! **A chart is chosen by its place, not by a device** (ADR-0293): every
//! interface's chart shares one choice, every graphics unit's another, so
//! nothing is left behind in `ui.json` by a card taken out. What is kept is the
//! choice alone - minutes under a chart's key, nothing of the readings - and
//! only where somebody chose: a chart that is not in the map opens on its
//! starting span ([`starting`]), today's, so that an update changes nothing
//! until somebody chooses.

use std::collections::BTreeMap;

use super::history::{Minutes, Record, Samples};
use crate::model::Model;

/// The spans of an hour and less, in minutes: offered whatever the setting.
pub(crate) const SHORT_SPANS: [u32; 4] = [1, 5, 15, 60];

/// The spans past the hour (`LONG_SPANS`).
const LONG_SPANS: [u32; 2] = [360, 1440];

/// The setting where the configuration has not been read (`DEFAULT_KEPT`).
const DEFAULT_KEPT: u32 = 60;

/// The keys the charts are kept under in `ui.json` (`chart_spans`), by the
/// chart's place.
pub(crate) mod key {
    /// The overview's temperature chart.
    pub(crate) const OVERVIEW_TEMPERATURE: &str = "overview/temperature";
    /// The overview's speed chart.
    pub(crate) const OVERVIEW_SPEED: &str = "overview/speed";
    /// The processor's temperature across its card.
    pub(crate) const PROCESSOR: &str = "processor/history";
    /// A graphics unit's chart, whichever reading its switch shows
    /// (ADR-0134).
    pub(crate) const GRAPHICS: &str = "graphics/history";
    /// The memory's hour.
    pub(crate) const MEMORY: &str = "memory/hour";
    /// An interface's hour on the network page.
    pub(crate) const NETWORK: &str = "network/hour";
    /// The battery's chart.
    pub(crate) const BATTERY: &str = "battery/history";
    /// The picked sensor's chart.
    pub(crate) const SENSOR: &str = "sensors/detail";
    /// The overview's small hours: the processor's card, every graphics
    /// adapter's, every drive's, the network's and every held output's.
    pub(crate) const OVERVIEW_SMALL: &str = "overview/small";
    /// The small hours of the processor's page: the band of readings.
    pub(crate) const PROCESSOR_SMALL: &str = "processor/small";
    /// The small hours of a graphics unit's page: the band of readings.
    pub(crate) const GRAPHICS_SMALL: &str = "graphics/small";
    /// The small hours of the drives' page: each drive's temperature and
    /// activity.
    pub(crate) const STORAGE_SMALL: &str = "storage/small";
    /// The small hours of the network page: a wireless card's signal.
    pub(crate) const NETWORK_SMALL: &str = "network/small";
    /// The small hour of the wireless page: the connection's signal.
    pub(crate) const WIRELESS_SMALL: &str = "wireless/small";
    /// The small hours of the control page: each row's and the opened
    /// row's.
    pub(crate) const CONTROL_SMALL: &str = "control/small";
}

/// The span a chart opens on while nobody chose one: five minutes for the
/// overview's two charts, the span in which "what is going on right now?"
/// is answered, and the hour for every other - what each drew before it
/// could be chosen.
pub(crate) fn starting(key: &str) -> u32 {
    match key {
        key::OVERVIEW_TEMPERATURE | key::OVERVIEW_SPEED => 5,
        _ => 60,
    }
}

/// The overview's chart of a kind of sensor, by its key.
pub(crate) fn overview_key(kind: &str) -> &'static str {
    if kind == "speed" {
        key::OVERVIEW_SPEED
    } else {
        key::OVERVIEW_TEMPERATURE
    }
}

/// The setting `history_minutes`, where the configuration has been read.
pub(crate) fn kept_of(model: &Model) -> Option<u32> {
    model
        .profiles
        .as_ref()
        .and_then(|profiles| profiles.history_minutes)
}

/// The readings of the last so many minutes, counted back from the newest
/// (`clip`).
pub(crate) fn clip(samples: Samples, minutes: u32) -> Samples {
    let Some(&newest) = samples.t.last() else {
        return samples;
    };
    let oldest = newest - f64::from(minutes) * 60.0;
    let drop = samples.t.iter().take_while(|at| **at < oldest).count();
    if drop == 0 {
        return samples;
    }
    Samples {
        t: samples.t.get(drop..).unwrap_or_default().to_vec(),
        lines: samples
            .lines
            .into_iter()
            .map(|line| line.get(drop..).unwrap_or_default().to_vec())
            .collect(),
    }
}

/// What a large chart over `minutes` is drawn from: the readings of the span,
/// and the minutes before them as far as the span reaches (ADR-0056). A cut of
/// what the window holds - nothing is asked of the service.
pub(crate) fn cut(record: &Record, ids: &[&str], minutes: u32) -> (Samples, Minutes) {
    (
        clip(record.plot(ids), minutes),
        record.coarse(ids, f64::from(minutes) * 60.0),
    )
}

/// The minutes of a record in another unit, each of their three numbers
/// multiplied by `by`: the memory's bytes as GiB.
pub(crate) fn scaled(minutes: Minutes, by: f64) -> Minutes {
    let times = |values: Vec<Option<f64>>| {
        values
            .into_iter()
            .map(|value| value.map(|value| value * by))
            .collect()
    };
    Minutes {
        t: minutes.t,
        lines: minutes
            .lines
            .into_iter()
            .map(|span| super::band::Span {
                high: times(span.high),
                low: times(span.low),
                mean: times(span.mean),
            })
            .collect(),
    }
}

/// The spans on offer for a setting.
pub(crate) fn ranges_for(kept: Option<u32>) -> Vec<u32> {
    let setting = kept.filter(|kept| *kept > 0).unwrap_or(DEFAULT_KEPT);
    let mut offered: Vec<u32> = SHORT_SPANS.to_vec();
    offered.extend(LONG_SPANS.iter().copied().filter(|long| *long <= setting));
    let longest = offered.last().copied().unwrap_or(DEFAULT_KEPT);
    if setting > longest && setting.is_multiple_of(60) {
        offered.push(setting);
    }
    offered
}

/// The span drawn for one chosen: itself where it is offered, else the
/// longest offered below it.
pub(crate) fn range_in(chosen: u32, offered: &[u32]) -> u32 {
    if offered.contains(&chosen) {
        return chosen;
    }
    offered
        .iter()
        .copied()
        .rfind(|span| *span <= chosen)
        .or_else(|| offered.first().copied())
        .unwrap_or(chosen)
}

/// Which span each chart was given, as `ui.json` keeps it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Spans {
    /// The minutes chosen, by the chart's key: only what somebody chose,
    /// and a key this build does not know as it came.
    chosen: BTreeMap<String, u32>,
}

impl Spans {
    /// The spans as the window opens, from what `ui.json` keeps.
    pub(crate) fn restored(stored: Option<&BTreeMap<String, u32>>) -> Self {
        Self {
            chosen: stored.cloned().unwrap_or_default(),
        }
    }

    /// The span chosen for a chart: what was chosen, else its starting one.
    /// Not always what is drawn, where the setting was lowered since
    /// ([`Spans::shown`]).
    pub(crate) fn chosen(&self, key: &str) -> u32 {
        self.chosen
            .get(key)
            .copied()
            .filter(|minutes| *minutes > 0)
            .unwrap_or_else(|| starting(key))
    }

    /// The span a chart draws under a setting: the one chosen where it is
    /// offered, the longest offered below it where the setting was lowered
    /// under it. The choice is kept either way, and drawn again once the
    /// setting keeps it.
    pub(crate) fn shown(&self, key: &str, kept: Option<u32>) -> u32 {
        range_in(self.chosen(key), &ranges_for(kept))
    }

    /// A span chosen for a chart: the whole map to store where it changed
    /// anything, nothing where it was the one already chosen.
    pub(crate) fn choose(&mut self, key: &str, minutes: u32) -> Option<BTreeMap<String, u32>> {
        if self.chosen.get(key) == Some(&minutes) {
            return None;
        }
        self.chosen.insert(key.to_owned(), minutes);
        Some(self.chosen.clone())
    }
}

#[cfg(test)]
mod tests {
    //! How far back the charts may look, by the setting, and what is kept.

    use super::*;

    #[test]
    fn offers_the_four_of_an_hour_where_the_history_keeps_an_hour_or_is_not_read() {
        assert_eq!(ranges_for(Some(60)), [1, 5, 15, 60]);
        assert_eq!(ranges_for(Some(30)), [1, 5, 15, 60]);
        assert_eq!(ranges_for(None), [1, 5, 15, 60]);
    }

    #[test]
    fn goes_on_past_the_hour_as_far_as_the_setting_keeps() {
        assert_eq!(ranges_for(Some(360)), [1, 5, 15, 60, 360]);
        assert_eq!(ranges_for(Some(1440)), [1, 5, 15, 60, 360, 1440]);
        assert_eq!(ranges_for(Some(180)), [1, 5, 15, 60, 180]);
        assert_eq!(ranges_for(Some(720)), [1, 5, 15, 60, 360, 720]);
        assert_eq!(ranges_for(Some(90)), [1, 5, 15, 60]);
        assert_eq!(ranges_for(Some(400)), [1, 5, 15, 60, 360]);
    }

    #[test]
    fn falls_back_to_the_longest_one_below_where_the_setting_was_lowered() {
        assert_eq!(range_in(360, &[1, 5, 15, 60, 360]), 360);
        assert_eq!(range_in(1440, &[1, 5, 15, 60, 360]), 360);
        assert_eq!(range_in(360, &[1, 5, 15, 60]), 60);
    }

    #[test]
    fn a_span_is_cut_back_from_the_newest_reading() {
        let samples = Samples {
            t: vec![0.0, 60.0, 120.0, 180.0],
            lines: vec![vec![Some(1.0), Some(2.0), Some(3.0), Some(4.0)]],
        };
        let cut = clip(samples.clone(), 1);
        assert_eq!(cut.t, [120.0, 180.0]);
        assert_eq!(cut.lines, [vec![Some(3.0), Some(4.0)]]);
        assert_eq!(clip(samples.clone(), 5), samples);
    }

    #[test]
    fn the_minutes_are_said_in_another_unit_each_of_their_three_numbers() {
        let minutes = Minutes {
            t: vec![0.0, 60.0],
            lines: vec![super::super::band::Span {
                high: vec![Some(4.0), None],
                low: vec![Some(2.0), None],
                mean: vec![Some(3.0), None],
            }],
        };
        let halved = scaled(minutes, 0.5);
        assert_eq!(halved.t, [0.0, 60.0]);
        assert_eq!(halved.lines[0].high, [Some(2.0), None]);
        assert_eq!(halved.lines[0].low, [Some(1.0), None]);
        assert_eq!(halved.lines[0].mean, [Some(1.5), None]);
    }

    #[test]
    fn a_chart_nobody_chose_for_opens_on_todays_span() {
        let spans = Spans::default();
        assert_eq!(spans.chosen(key::OVERVIEW_TEMPERATURE), 5);
        assert_eq!(spans.chosen(key::OVERVIEW_SPEED), 5);
        assert_eq!(spans.chosen(key::PROCESSOR), 60);
        assert_eq!(spans.chosen(key::SENSOR), 60);
        assert_eq!(spans.chosen(key::OVERVIEW_SMALL), 60);
        assert_eq!(spans.chosen("a/key/of/a/later/build"), 60);
    }

    #[test]
    fn two_charts_are_chosen_apart_and_a_second_press_on_the_same_stores_nothing() {
        let mut spans = Spans::default();
        let stored = spans.choose(key::OVERVIEW_TEMPERATURE, 15);
        assert_eq!(
            stored,
            Some(BTreeMap::from([(key::OVERVIEW_TEMPERATURE.to_owned(), 15)]))
        );
        assert_eq!(spans.chosen(key::OVERVIEW_TEMPERATURE), 15);
        assert_eq!(spans.chosen(key::OVERVIEW_SPEED), 5);
        assert_eq!(spans.choose(key::OVERVIEW_TEMPERATURE, 15), None);
    }

    #[test]
    fn keeps_a_choice_the_setting_no_longer_offers_and_draws_the_longest_below() {
        let spans = Spans::restored(Some(&BTreeMap::from([(key::NETWORK.to_owned(), 1440)])));
        assert_eq!(spans.shown(key::NETWORK, Some(360)), 360);
        assert_eq!(spans.shown(key::NETWORK, Some(60)), 60);
        assert_eq!(spans.shown(key::NETWORK, Some(1440)), 1440);
        assert_eq!(spans.chosen(key::NETWORK), 1440);
    }

    #[test]
    fn a_key_this_build_does_not_know_is_written_back_with_the_rest() {
        let mut spans = Spans::restored(Some(&BTreeMap::from([("later/chart".to_owned(), 15)])));
        let stored = spans.choose(key::MEMORY, 5).unwrap_or_default();
        assert_eq!(stored.get("later/chart"), Some(&15));
        assert_eq!(stored.get(key::MEMORY), Some(&5));
    }

    #[test]
    fn a_span_of_nought_is_read_as_none_chosen() {
        let spans = Spans::restored(Some(&BTreeMap::from([(key::MEMORY.to_owned(), 0)])));
        assert_eq!(spans.chosen(key::MEMORY), 60);
    }
}
