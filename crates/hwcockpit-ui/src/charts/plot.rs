// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where a chart's plotting area lies and where its ticks stand: the room
//! round the plotting area, the scales, and the ticks of both axes - on the
//! value axis at round numbers ([`value_ticks`]), on the time axis at the
//! moments a clock is read at, counted from the local midnight
//! ([`time_ticks`]). Nothing here draws.

/// How wide the value axis is, in pixels: fixed, so that the charts of a
/// page line up at the left.
pub(crate) const AXIS_WIDE: f32 = 48.0;

/// How long a tick of an axis is.
pub(crate) const TICK_LONG: f32 = 4.0;

/// How far the numbers keep off the ticks.
pub(crate) const AXIS_GAP: f32 = 5.0;

/// How tall the time axis is.
pub(crate) const TIME_AXIS: f32 = 50.0;

/// The room left above the plotting area and right of it, where no axis
/// stands (17 and 25 px). Above it the number on the topmost tick, set on
/// its middle, reaches over the top edge; right of it the label of a tick at
/// the end of the time axis, centred on the tick, hangs half past it - a
/// moment to the second, about 40 px wide, needs 20 of the 25. The kept
/// pictures are drawn to these measures.
pub(crate) const PAD_TOP: f32 = 17.0;
pub(crate) const PAD_RIGHT: f32 = 25.0;

/// The type the axes are numbered in, in pixels.
pub(crate) const AXIS_TYPE: f32 = 11.0;

/// The least room between two ticks of the value axis, in pixels: close
/// enough for the 101 px a chart's value axis has to carry three ticks or
/// four, far enough apart for their numbers in 11 px type to read as apart.
const VALUE_ROOM: f64 = 30.0;

/// The least room between two ticks of the time axis, in pixels: a moment to
/// the second, "10:45:30" in 11 px type, is about 40 px wide, and two of them
/// keep some air between them.
const TIME_ROOM: f64 = 50.0;

/// The most ticks one axis is given, whatever it is handed: a bound on the
/// work, far above what the least room lets any window carry.
const MOST_TICKS: usize = 1000;

/// A scale: what the two ends of an axis stand for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Scale {
    pub(crate) min: f64,
    pub(crate) max: f64,
}

impl Scale {
    /// Where a value stands along an axis `dim` long from `off`, from the
    /// left.
    pub(crate) fn across(self, value: f64, off: f64, dim: f64) -> f64 {
        off + dim * (value - self.min) / (self.max - self.min)
    }

    /// Where a value stands along an axis `dim` long from `off`, from the
    /// top.
    pub(crate) fn down(self, value: f64, off: f64, dim: f64) -> f64 {
        off + dim * (1.0 - (value - self.min) / (self.max - self.min))
    }

    /// Which value stands at a position from the left.
    pub(crate) fn at(self, position: f64, off: f64, dim: f64) -> f64 {
        self.min + (position - off) / dim * (self.max - self.min)
    }

    /// How much of the quantity the scale spans; none where that is no
    /// width a tick could be laid out on - nought, negative or no number.
    fn width(self) -> Option<f64> {
        let width = self.max - self.min;
        (width.is_finite() && width > 0.0).then_some(width)
    }
}

/// The time scale of the readings handed in: from the first
/// moment to the last; a single moment reaches a day on.
pub(crate) fn time_scale(t: &[f64]) -> Option<Scale> {
    let (&min, &max) = (t.first()?, t.last()?);
    let max = if (max - min).abs() < f64::EPSILON {
        min + DAY
    } else {
        max
    };
    Some(Scale { min, max })
}

/// The value axis hung round the readings, with a floor under how narrow it
/// may become and reaching every level handed in (`headroom`).
pub(crate) fn headroom(
    narrowest: f64,
    levels: &[f64],
    low: Option<f64>,
    high: Option<f64>,
) -> Scale {
    let measured = low
        .zip(high)
        .filter(|(low, high)| low.is_finite() && high.is_finite());
    if measured.is_none() && levels.is_empty() {
        return Scale {
            min: 0.0,
            max: narrowest,
        };
    }
    let (mut min, mut max) = measured.unwrap_or((f64::INFINITY, f64::NEG_INFINITY));
    for level in levels {
        min = min.min(*level);
        max = max.max(*level);
    }
    let middle = f64::midpoint(min, max);
    let half = ((max - min) / 2.0).max(narrowest / 2.0);
    let pad = half * 0.12;
    let bottom = middle - half - pad;
    Scale {
        // Readings that never went below zero get no axis that does.
        min: if min >= 0.0 && bottom < 0.0 {
            0.0
        } else {
            bottom
        },
        max: middle + half + pad,
    }
}

/// The value axis of a quantity that has a nought: from `base` up to the
/// highest reading, never to less than the floor above it, with the same air
/// over the line as [`headroom`] leaves (`grounded`).
pub(crate) fn grounded(narrowest: f64, base: f64, levels: &[f64], high: Option<f64>) -> Scale {
    let top = levels
        .iter()
        .copied()
        .chain(high.filter(|high| high.is_finite()))
        .fold(base + narrowest, f64::max);
    Scale {
        min: base,
        max: top + ((top - base) / 2.0) * 0.12,
    }
}

/// The ticks of one axis: how far apart they stand, how many places after
/// the point a number at that spacing needs, and where each stands, lowest
/// or earliest first.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Ticks {
    pub(crate) step: f64,
    pub(crate) places: usize,
    pub(crate) at: Vec<f64>,
}

/// The steps a value axis may space its ticks by.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Steps<'a> {
    /// An axis in the readings' own unit: one, two, two and a half and five
    /// by any power of ten. Two and a half is among them so that no step is
    /// more than twice the one before - from two straight to five the 101 px
    /// of a chart's value axis would lose more ticks at once than they can
    /// spare - and twenty-five reads as a quarter of a hundred.
    Round,
    /// An axis in a unit of its own: these steps, in the readings' unit and
    /// ascending (`axis_steps` in `axis_unit.rs`).
    Listed(&'a [f64]),
}

/// The mantissas of [`Steps::Round`], ascending.
const ROUND: [f64; 4] = [1.0, 2.0, 2.5, 5.0];

/// The ticks of a value axis `length` pixels long: spaced by the smallest of
/// the steps that keeps them [`VALUE_ROOM`] apart, at every multiple of it
/// the scale holds. None where the axis has no length, the scale no width,
/// or no step of a list is wide enough.
pub(crate) fn value_ticks(scale: Scale, length: f64, steps: Steps<'_>) -> Option<Ticks> {
    let width = scale.width()?;
    if !(length.is_finite() && length > 0.0) {
        return None;
    }
    let fits = |step: f64| length * step / width >= VALUE_ROOM;
    let step = match steps {
        Steps::Round => round_step(width * VALUE_ROOM / length, fits)?,
        Steps::Listed(list) => list.iter().copied().find(|step| fits(*step))?,
    };
    let places = places_of(step);
    let first = whole_from(scale.min / step);
    let last = whole_to(scale.max / step);
    Some(Ticks {
        step,
        places,
        at: counted(first, last)
            .map(|multiple| tidy(multiple * step, places))
            .collect(),
    })
}

/// The smallest round step, one of [`ROUND`] by a power of ten, that `fits`;
/// `least` is the spacing at which two ticks stand exactly the least room
/// apart, so the step looked for lies in its decade or the next. The decade
/// below is tried too, for a logarithm that came out a hair high.
fn round_step(least: f64, fits: impl Fn(f64) -> bool) -> Option<f64> {
    if !(least.is_finite() && least > 0.0) {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the decade of a finite positive number, within ±324"
    )]
    let decade = least.log10().floor() as i32;
    (decade - 1..=decade + 1)
        .flat_map(|power| ROUND.iter().map(move |mantissa| by_power(*mantissa, power)))
        .find(|step| fits(*step))
}

/// A mantissa times ten to a power, divided rather than multiplied where the
/// power is negative: 2.5 / 1000 is the number nearest 0.0025, and 2.5 times
/// a power of ten below one is not always.
fn by_power(mantissa: f64, power: i32) -> f64 {
    if power >= 0 {
        mantissa * 10_f64.powi(power)
    } else {
        mantissa / 10_f64.powi(-power)
    }
}

/// How many places after the point a multiple of `step` is written to: as
/// many as the step itself has - none for 25, one for 2.5, three for 1.024.
fn places_of(step: f64) -> usize {
    if !(step.is_finite() && step > 0.0) {
        return 0;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "places after the point of a finite positive number, within 324"
    )]
    let from = (-step.log10().floor()).max(0.0) as usize;
    // A step of the window's has at most two significant digits; a few more
    // are looked at for a listed one, then the search gives up.
    (from..from + 8)
        .find(|places| {
            let scaled = step * 10_f64.powi(i32::try_from(*places).unwrap_or(i32::MAX));
            (scaled - scaled.round()).abs() <= scaled * 1e-9
        })
        .unwrap_or(from + 8)
}

/// Whether a quotient is a whole number but for float noise: 0.3 / 0.1 is
/// 2.9999999999999996 and stands for three.
fn whole_near(quotient: f64) -> Option<f64> {
    let whole = quotient.round();
    ((quotient - whole).abs() <= 1e-9 * quotient.abs().max(1.0)).then_some(whole)
}

/// The first whole number at or above a quotient.
fn whole_from(quotient: f64) -> f64 {
    whole_near(quotient).unwrap_or_else(|| quotient.ceil())
}

/// The last whole number at or below a quotient.
fn whole_to(quotient: f64) -> f64 {
    whole_near(quotient).unwrap_or_else(|| quotient.floor())
}

/// The whole numbers from `first` to `last`, both counted, as floats; at
/// most [`MOST_TICKS`] of them, and none where they are no numbers.
fn counted(first: f64, last: f64) -> impl Iterator<Item = f64> {
    let count = if first.is_finite() && last.is_finite() && last >= first {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a count, bounded right after"
        )]
        let count = ((last - first) as usize).saturating_add(1);
        count.min(MOST_TICKS)
    } else {
        0
    };
    (0..count).map(move |index| {
        #[expect(clippy::cast_precision_loss, reason = "at most a thousand")]
        let index = index as f64;
        first + index
    })
}

/// A tick's value without float noise: rounded to the places its step has,
/// so 3 × 0.1 is 0.3, and nought always positive, so no axis reads "-0".
fn tidy(value: f64, places: usize) -> f64 {
    let power = 10_f64.powi(i32::try_from(places).unwrap_or(i32::MAX));
    let scaled = value * power;
    let tidied = if scaled.is_finite() {
        scaled.round() / power
    } else {
        value
    };
    if tidied == 0.0 { 0.0 } else { tidied }
}

/// Seconds in a minute, an hour and a day.
const MINUTE: f64 = 60.0;
const HOUR: f64 = 3600.0;
const DAY: f64 = 86_400.0;

/// The steps of a time axis in seconds, ascending: the seconds and minutes a
/// clock face is read in - one, five, ten, a quarter and a half -, every
/// number of hours that divides the day, so that the ticks fall on the same
/// hours every day, and whole days. The record reaches a day at most
/// (`history_minutes`, 1440), so the days are for narrow charts.
const TIME_STEPS: [f64; 20] = [
    1.0,
    5.0,
    10.0,
    15.0,
    30.0,
    MINUTE,
    5.0 * MINUTE,
    10.0 * MINUTE,
    15.0 * MINUTE,
    30.0 * MINUTE,
    HOUR,
    2.0 * HOUR,
    3.0 * HOUR,
    4.0 * HOUR,
    6.0 * HOUR,
    8.0 * HOUR,
    12.0 * HOUR,
    DAY,
    2.0 * DAY,
    7.0 * DAY,
];

/// The ticks of a time axis `length` pixels long: spaced by the smallest of
/// [`TIME_STEPS`] that keeps them [`TIME_ROOM`] apart, on whole multiples of
/// it counted from the local midnight before the scale's start - a tick
/// every ten minutes stands at 10:20, never at 10:17. A step of days puts
/// its ticks on local midnights. `since_midnight` says how many seconds a
/// moment lies after its own local midnight; it is handed in, so that the
/// machine's zone stays out of the arithmetic. None where the axis has no
/// length or the scale no width, or a week is too close.
pub(crate) fn time_ticks(
    scale: Scale,
    length: f64,
    since_midnight: impl Fn(f64) -> f64,
) -> Option<Ticks> {
    let width = scale.width()?;
    if !(length.is_finite() && length > 0.0) {
        return None;
    }
    let step = TIME_STEPS
        .iter()
        .copied()
        .find(|step| length * step / width >= TIME_ROOM)?;
    let midnight = scale.min - since_midnight(scale.min);
    // Under a day the ticks count the step from midnight; a step of days
    // begins at the first midnight inside the scale.
    let first = midnight + whole_from((scale.min - midnight) / step.min(DAY)) * step.min(DAY);
    let at = counted(0.0, whole_to((scale.max - first) / step))
        .map(|multiple| {
            let moment = first + multiple * step;
            if step < DAY {
                return moment;
            }
            // A day across a change of the clock is 23 or 25 hours long:
            // back onto that day's own midnight.
            let after = since_midnight(moment);
            if after < DAY / 2.0 {
                moment - after
            } else {
                moment + DAY - after
            }
        })
        .filter(|moment| (scale.min..=scale.max).contains(moment))
        .collect();
    Some(Ticks {
        step,
        places: 0,
        at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two hours ahead of UTC.
    fn plus_two(at: f64) -> f64 {
        (at + 2.0 * HOUR).rem_euclid(DAY)
    }

    fn round(scale: Scale, length: f64) -> Ticks {
        value_ticks(scale, length, Steps::Round).expect("ticks")
    }

    fn scale(min: f64, max: f64) -> Scale {
        Scale { min, max }
    }

    /// The overview's temperatures, five minutes at 1240 by 760 in the
    /// mock: an axis of 101 px with ticks at 30, 40 and 50 (measured on
    /// 2026-10-30).
    #[test]
    fn a_quiet_hour_of_temperatures_has_its_ticks_ten_apart() {
        let scale = headroom(10.0, &[], Some(31.0), Some(56.0));
        let ticks = round(scale, 101.0);
        assert!((ticks.step - 10.0).abs() < 1e-9);
        assert_eq!(ticks.at, [30.0, 40.0, 50.0]);
        assert_eq!(ticks.places, 0);
    }

    #[test]
    fn five_minutes_have_a_tick_a_minute_on_the_local_clock() {
        let scale = scale(1_760_252_486.0, 1_760_252_786.0);
        let ticks = time_ticks(scale, 408.0, plus_two).expect("ticks");
        assert!((ticks.step - MINUTE).abs() < 1e-9);
        assert_eq!(ticks.at.len(), 5);
        assert!(
            ticks
                .at
                .iter()
                .all(|at| plus_two(*at).rem_euclid(MINUTE) == 0.0)
        );
        assert!(ticks.at[0] >= scale.min && ticks.at[4] <= scale.max);
    }

    #[test]
    fn a_value_axis_steps_by_one_two_two_and_a_half_and_five_the_smallest_that_leaves_the_room() {
        // A hundred on an axis this long wants a step of 3000 / length.
        for (length, step) in [
            (3000.0, 1.0),
            (2999.0, 2.0),
            (1500.0, 2.0),
            (1499.0, 2.5),
            (1200.0, 2.5),
            (1199.0, 5.0),
            (600.0, 5.0),
            (599.0, 10.0),
            (101.0, 50.0),
            (30.0, 100.0),
            (29.0, 200.0),
        ] {
            let ticks = round(scale(0.0, 100.0), length);
            assert!((ticks.step - step).abs() < 1e-9, "{length}: {}", ticks.step);
            let room = length * ticks.step / 100.0;
            assert!(room >= VALUE_ROOM, "{length}: {room}");
        }
    }

    #[test]
    fn every_tick_is_a_multiple_of_the_step_inside_the_scale_and_none_is_left_out() {
        for (min, max, length) in [
            (31.0, 56.0, 101.0),
            (0.0, 112.0, 101.0),
            (-7.3, 12.9, 101.0),
            (1180.0, 1730.0, 101.0),
            (0.0, 3.3, 260.0),
        ] {
            let ticks = round(scale(min, max), length);
            assert!(
                ticks.at.iter().all(|at| (min..=max).contains(at)),
                "{ticks:?}"
            );
            for pair in ticks.at.windows(2) {
                assert!((pair[1] - pair[0] - ticks.step).abs() < 1e-9, "{ticks:?}");
            }
            let first = ticks.at[0];
            let last = ticks.at[ticks.at.len() - 1];
            assert!(
                first - ticks.step < min && last + ticks.step > max,
                "{ticks:?}"
            );
            assert!((first / ticks.step - (first / ticks.step).round()).abs() < 1e-9);
        }
    }

    #[test]
    fn a_number_is_written_to_as_many_places_as_its_step_has() {
        for (step, places) in [
            (25.0, 0),
            (2.5, 1),
            (0.25, 2),
            (0.05, 2),
            (5e-10, 10),
            (1e20, 0),
            (1.024, 3),
            (2097.152, 3),
        ] {
            assert_eq!(places_of(step), places, "{step}");
        }
    }

    #[test]
    fn float_noise_is_left_out_of_the_ticks_and_nought_has_no_sign() {
        let ticks = round(scale(0.0, 0.35), 120.0);
        assert_eq!(ticks.at, [0.0, 0.1, 0.2, 0.3]);
        assert_eq!(ticks.places, 1);
        // The multiple of nought here is -0, the ceiling of -0.5.
        let across = round(scale(-0.05, 0.35), 120.0);
        assert_eq!(across.at, [0.0, 0.1, 0.2, 0.3]);
        assert!(across.at[0].is_sign_positive());
        let below = round(scale(-0.35, 0.05), 120.0);
        assert_eq!(below.at, [-0.3, -0.2, -0.1, 0.0]);
        assert!(below.at[3].is_sign_positive());
        // An end that is a tick but for its last bit is still one.
        let noisy = round(scale(0.1 + 0.2, 0.9), 200.0);
        assert!((noisy.at[0] - 0.3).abs() < f64::EPSILON, "{noisy:?}");
    }

    #[test]
    fn tiny_and_huge_values_have_their_ticks_as_well() {
        let tiny = round(scale(1e-9, 2e-9), 101.0);
        assert!((tiny.step - 5e-10).abs() < 1e-24);
        assert_eq!(tiny.at, [1e-9, 1.5e-9, 2e-9]);
        assert_eq!(tiny.places, 10);
        let huge = round(scale(0.0, 3e20), 101.0);
        assert!((huge.step - 1e20).abs() < 1.0);
        assert_eq!(huge.at, [0.0, 1e20, 2e20, 3e20]);
    }

    #[test]
    fn a_negative_range_counts_down_from_nought_as_a_positive_one_counts_up() {
        let ticks = round(scale(-12.5, -2.0), 101.0);
        assert!((ticks.step - 5.0).abs() < 1e-9);
        assert_eq!(ticks.at, [-10.0, -5.0]);
        let both = round(scale(-1.0, 1.0), 101.0);
        assert_eq!(both.at, [-1.0, 0.0, 1.0]);
    }

    #[test]
    fn a_scale_without_width_or_an_axis_without_length_has_no_ticks() {
        assert_eq!(value_ticks(scale(5.0, 5.0), 101.0, Steps::Round), None);
        assert_eq!(value_ticks(scale(6.0, 5.0), 101.0, Steps::Round), None);
        assert_eq!(value_ticks(scale(0.0, f64::NAN), 101.0, Steps::Round), None);
        assert_eq!(
            value_ticks(scale(0.0, f64::INFINITY), 101.0, Steps::Round),
            None
        );
        assert_eq!(value_ticks(scale(0.0, 10.0), 0.0, Steps::Round), None);
        assert_eq!(value_ticks(scale(0.0, 10.0), -5.0, Steps::Round), None);
        assert_eq!(time_ticks(scale(60.0, 60.0), 408.0, plus_two), None);
        assert_eq!(time_ticks(scale(0.0, 300.0), 0.0, plus_two), None);
        // An axis longer than any window gets a bounded number of them.
        let endless = round(scale(0.0, 1e10), 1e300);
        assert_eq!(endless.at.len(), MOST_TICKS);
    }

    #[test]
    fn an_axis_in_a_unit_of_its_own_takes_the_smallest_of_its_steps_that_leaves_the_room() {
        let listed = [512.0, 1024.0, 2048.0, 5120.0];
        let ticks = value_ticks(scale(0.0, 4096.0), 101.0, Steps::Listed(&listed)).expect("ticks");
        assert!((ticks.step - 2048.0).abs() < 1e-9);
        assert_eq!(ticks.at, [0.0, 2048.0, 4096.0]);
        // None of them wide enough: no ticks rather than crowded ones.
        assert_eq!(
            value_ticks(scale(0.0, 100_000.0), 101.0, Steps::Listed(&listed)),
            None
        );
        let fractions = [0.001 * 1024.0, 0.002 * 1024.0, 0.005 * 1024.0];
        let fine = value_ticks(scale(0.0, 10.0), 101.0, Steps::Listed(&fractions)).expect("ticks");
        assert_eq!(fine.places, 2);
        assert_eq!(fine.at, [0.0, 5.12]);
    }

    #[test]
    fn a_time_axis_steps_as_a_clock_is_read_and_never_by_less_than_a_second() {
        for (seconds, length, step) in [
            (300.0, 408.0, MINUTE),
            (300.0, 1500.0, 10.0),
            (300.0, 1400.0, 15.0),
            (3600.0, 527.0, 10.0 * MINUTE),
            (3600.0, 250.0, 15.0 * MINUTE),
            (DAY, 527.0, 3.0 * HOUR),
            (DAY, 300.0, 4.0 * HOUR),
            (DAY, 180.0, 8.0 * HOUR),
            (3.0, 527.0, 1.0),
        ] {
            let ticks =
                time_ticks(scale(36_000.0, 36_000.0 + seconds), length, plus_two).expect("ticks");
            assert!((ticks.step - step).abs() < 1e-9, "{seconds} on {length}");
            assert!(ticks.at.iter().all(|at| at.fract() == 0.0), "{ticks:?}");
        }
    }

    #[test]
    fn the_ticks_count_from_the_local_midnight_and_not_from_the_one_in_greenwich() {
        // Three hours in a zone five hours and three quarters ahead: the ticks
        // fall on its whole and half hours, which are a quarter of an hour
        // off UTC's.
        let nepal = |at: f64| (at + 5.75 * HOUR).rem_euclid(DAY);
        let ticks =
            time_ticks(scale(36_100.0, 36_100.0 + 3.0 * HOUR), 527.0, nepal).expect("ticks");
        assert!((ticks.step - 30.0 * MINUTE).abs() < 1e-9);
        assert!(
            ticks
                .at
                .iter()
                .all(|at| nepal(*at).rem_euclid(1800.0) == 0.0)
        );
        assert!(
            ticks
                .at
                .iter()
                .all(|at| (at.rem_euclid(1800.0) - 900.0).abs() < 1e-9)
        );
        assert!(ticks.at[0] >= 36_100.0 && ticks.at[0] - 1800.0 < 36_100.0);
    }

    #[test]
    fn a_step_of_a_day_puts_its_ticks_on_the_local_midnights() {
        let start = 1_760_252_486.0;
        let ticks = time_ticks(scale(start, start + 3.0 * DAY), 150.0, plus_two).expect("ticks");
        assert!((ticks.step - DAY).abs() < 1e-9);
        assert_eq!(ticks.at.len(), 3);
        assert!(ticks.at.iter().all(|at| plus_two(*at) == 0.0), "{ticks:?}");
        assert!(ticks.at[0] > start && ticks.at[0] - DAY < start);
        // A day of 25 hours, as the clock goes back: each tick still on its
        // own midnight.
        let autumn = |at: f64| {
            let shift = if at < ticks.at[1] - HOUR { 2.0 } else { 1.0 };
            (at + shift * HOUR).rem_euclid(DAY)
        };
        let after = time_ticks(scale(start, start + 3.0 * DAY), 150.0, autumn).expect("ticks");
        assert!(after.at.iter().all(|at| autumn(*at) == 0.0), "{after:?}");
        assert!((after.at[2] - after.at[1] - DAY).abs() < 1e-9);
    }

    #[test]
    fn the_axis_reaches_the_floor_and_never_below_nought_for_readings_that_never_went_there() {
        let quiet = headroom(10.0, &[], Some(45.0), Some(46.0));
        assert!((quiet.max - quiet.min - 11.2).abs() < 1e-9);
        let low = headroom(10.0, &[], Some(1.0), Some(2.0));
        assert!(low.min.abs() < f64::EPSILON);
        let empty = headroom(10.0, &[], None, None);
        assert_eq!(
            empty,
            Scale {
                min: 0.0,
                max: 10.0
            }
        );
        let reaching = headroom(10.0, &[90.0], Some(45.0), Some(50.0));
        assert!(reaching.max > 90.0);
        let stood = grounded(5.0, 0.0, &[], Some(0.4));
        assert!(stood.min.abs() < f64::EPSILON && (stood.max - 5.3).abs() < 1e-9);
    }
}
