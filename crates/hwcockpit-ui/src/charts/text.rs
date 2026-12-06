// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A chart in words: what a picture cannot say for itself.
//!
//! The arithmetic of two things: [`summarize`] sums each line up over the
//! window shown, and [`steered`] says where a keyboard puts the crosshair
//! next, with [`nearest`] keeping it on the moment it was put on while the
//! readings move on. The sentences are the catalogue's.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::Key;

/// Which way a line went over the window (`Trend`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Trend {
    Rising,
    Falling,
    Steady,
}

/// One line of a chart, summed up; `None` where it read nothing at all
/// (`Summary`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Summary {
    pub(crate) current: Option<f64>,
    pub(crate) min: Option<f64>,
    pub(crate) max: Option<f64>,
    pub(crate) mean: Option<f64>,
    /// None below two readings: one reading goes nowhere.
    pub(crate) trend: Option<Trend>,
}

/// The share of the readings at either end the trend compares: a fifth.
const TREND_SHARE: usize = 5;

/// Sums up every line (`summarize`). `steady` is the difference below which
/// a line counts as not having moved: a tenth of the narrowest axis the
/// chart draws, so that the words and the picture agree.
pub(crate) fn summarize(lines: &[&[Option<f64>]], steady: f64) -> Vec<Summary> {
    lines.iter().map(|column| summary(column, steady)).collect()
}

fn summary(column: &[Option<f64>], steady: f64) -> Summary {
    // The readings that were taken; a hole counts towards nothing.
    let taken: Vec<f64> = column
        .iter()
        .flatten()
        .copied()
        .filter(|value| value.is_finite())
        .collect();
    let Some(&current) = taken.last() else {
        return Summary::default();
    };
    let min = taken.iter().copied().fold(f64::INFINITY, f64::min);
    let max = taken.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    Summary {
        current: Some(current),
        min: Some(min),
        max: Some(max),
        mean: Some(mean_of(&taken)),
        trend: trend_of(&taken, steady),
    }
}

/// The mean of the last fifth against the mean of the first.
fn trend_of(taken: &[f64], steady: f64) -> Option<Trend> {
    if taken.len() < 2 {
        return None;
    }
    let share = (taken.len() / TREND_SHARE).max(1);
    let moved = mean_of(&taken[taken.len() - share..]) - mean_of(&taken[..share]);
    Some(if moved.abs() < steady {
        Trend::Steady
    } else if moved > 0.0 {
        Trend::Rising
    } else {
        Trend::Falling
    })
}

fn mean_of(values: &[f64]) -> f64 {
    #[expect(clippy::cast_precision_loss, reason = "an hour of readings")]
    let count = values.len() as f64;
    values.iter().sum::<f64>() / count
}

/// The index of the reading nearest a moment, or none without readings
/// (`nearest`).
pub(crate) fn nearest(times: &[f64], moment: f64) -> Option<usize> {
    if times.is_empty() {
        return None;
    }
    let low = times
        .partition_point(|at| *at < moment)
        .min(times.len() - 1);
    // `low` is the first reading at or after the moment; the one before may
    // be closer.
    if low > 0 && (times[low - 1] - moment).abs() <= (times[low] - moment).abs() {
        return Some(low - 1);
    }
    Some(low)
}

/// How far Shift and the page keys move the crosshair, in readings.
pub(crate) const BIG_STEP: usize = 10;

/// Where a key puts the crosshair (`steered`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Steer {
    /// Onto the reading of this index.
    To(usize),
    /// Away: Escape.
    Away,
}

/// Where a key puts the crosshair, as the index of a reading; `None` for a
/// key this does not handle, which is left to the window. Without a
/// position yet, every key that moves starts at the newest reading, except
/// Home, which goes to the oldest.
pub(crate) fn steered(key: Key, shift: bool, index: Option<usize>, length: usize) -> Option<Steer> {
    if key == Key::Escape {
        return Some(Steer::Away);
    }
    if length == 0 {
        return None;
    }
    let newest = length - 1;
    let by = if shift { BIG_STEP } else { 1 };
    let back = |step: usize| index.map_or(newest, |at| at.saturating_sub(step));
    let on = |step: usize| index.map_or(newest, |at| (at + step).min(newest));
    let to = match key {
        Key::Home => 0,
        Key::End => newest,
        Key::ArrowLeft | Key::ArrowDown => back(by),
        Key::ArrowRight | Key::ArrowUp => on(by),
        Key::PageDown => back(BIG_STEP),
        Key::PageUp => on(BIG_STEP),
        _ => return None,
    };
    Some(Steer::To(to))
}

/// Takes a key the chart acted on out of the frame's input, so that it
/// does not reach the page: the arrows and the page
/// keys do not scroll the page behind the chart, and the Escape that let go
/// of the crosshair closes nothing else.
pub(crate) fn take_key(ui: &egui::Ui, key: Key) {
    ui.input_mut(|input| {
        let at = input.events.iter().position(|event| {
            matches!(
                event,
                egui::Event::Key {
                    key: pressed,
                    pressed: true,
                    ..
                } if *pressed == key
            )
        });
        if let Some(at) = at {
            input.events.remove(at);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn somes(values: &[f64]) -> Vec<Option<f64>> {
        values.iter().copied().map(Some).collect()
    }

    #[test]
    fn says_where_it_stands_now_its_extremes_and_its_mean() {
        let cpu = summarize(
            &[&[Some(40.0), Some(50.0), None, Some(60.0), Some(45.0)]],
            1.0,
        )[0];
        assert_eq!(cpu.current, Some(45.0));
        assert_eq!(cpu.min, Some(40.0));
        assert_eq!(cpu.max, Some(60.0));
        assert_eq!(cpu.mean, Some(48.75));
    }

    #[test]
    fn takes_the_newest_reading_as_now_even_where_the_newest_cycle_is_a_hole() {
        assert_eq!(
            summarize(&[&[Some(40.0), Some(41.0), None]], 1.0)[0].current,
            Some(41.0)
        );
    }

    #[test]
    fn calls_a_line_that_read_nothing_empty_rather_than_nought() {
        assert_eq!(summarize(&[&[None, None]], 1.0)[0], Summary::default());
    }

    #[test]
    fn tells_rising_from_falling_by_the_ends_of_the_window() {
        let rising: Vec<f64> = (0..50).map(|at| 40.0 + f64::from(at) / 5.0).collect();
        let falling: Vec<f64> = rising.iter().rev().copied().collect();
        let both = summarize(&[&somes(&rising), &somes(&falling)], 1.0);
        assert_eq!(both[0].trend, Some(Trend::Rising));
        assert_eq!(both[1].trend, Some(Trend::Falling));
    }

    #[test]
    fn calls_a_line_steady_while_it_moves_less_than_the_floor_it_is_given() {
        let wandering: Vec<f64> = (0..50).map(|at| 45.0 + f64::from(at % 2) * 0.5).collect();
        assert_eq!(
            summarize(&[&somes(&wandering)], 1.0)[0].trend,
            Some(Trend::Steady)
        );
    }

    #[test]
    fn gives_no_trend_for_a_single_reading() {
        assert_eq!(summarize(&[&[Some(50.0)]], 1.0)[0].trend, None);
    }

    #[test]
    fn does_not_let_one_spike_at_the_end_decide_it() {
        let mut flat = vec![50.0; 49];
        flat.push(55.0);
        assert_eq!(
            summarize(&[&somes(&flat)], 1.0)[0].trend,
            Some(Trend::Steady)
        );
    }

    #[test]
    fn finds_the_reading_nearest_a_moment_clamped_to_the_ends() {
        let times = [10.0, 20.0, 30.0, 40.0];
        assert_eq!(nearest(&times, 30.0), Some(2));
        assert_eq!(nearest(&times, 24.0), Some(1));
        assert_eq!(nearest(&times, 26.0), Some(2));
        assert_eq!(nearest(&times, 3.0), Some(0));
        assert_eq!(nearest(&times, 99.0), Some(3));
        assert_eq!(nearest(&[], 10.0), None);
    }

    #[test]
    fn the_keys_move_the_crosshair_as_a_slider_s_do() {
        assert_eq!(
            steered(Key::ArrowLeft, false, None, 60),
            Some(Steer::To(59))
        );
        assert_eq!(
            steered(Key::ArrowRight, false, None, 60),
            Some(Steer::To(59))
        );
        assert_eq!(
            steered(Key::ArrowLeft, false, Some(30), 60),
            Some(Steer::To(29))
        );
        assert_eq!(
            steered(Key::ArrowRight, false, Some(30), 60),
            Some(Steer::To(31))
        );
        assert_eq!(
            steered(Key::ArrowLeft, true, Some(30), 60),
            Some(Steer::To(30 - BIG_STEP))
        );
        assert_eq!(
            steered(Key::PageUp, false, Some(30), 60),
            Some(Steer::To(30 + BIG_STEP))
        );
        assert_eq!(
            steered(Key::PageDown, false, Some(30), 60),
            Some(Steer::To(30 - BIG_STEP))
        );
        assert_eq!(
            steered(Key::ArrowLeft, true, Some(3), 60),
            Some(Steer::To(0))
        );
        assert_eq!(
            steered(Key::ArrowRight, true, Some(55), 60),
            Some(Steer::To(59))
        );
        assert_eq!(steered(Key::Home, false, Some(30), 60), Some(Steer::To(0)));
        assert_eq!(steered(Key::End, false, Some(30), 60), Some(Steer::To(59)));
        assert_eq!(steered(Key::Escape, false, Some(30), 60), Some(Steer::Away));
        assert_eq!(steered(Key::Tab, false, Some(30), 60), None);
        assert_eq!(steered(Key::A, false, Some(30), 60), None);
        assert_eq!(steered(Key::ArrowLeft, false, None, 0), None);
    }
}
