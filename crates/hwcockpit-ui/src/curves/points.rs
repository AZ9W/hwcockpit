// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A graph's points moved, added, taken out and placed.
//!
//! Points are placed on whole degrees of the unit the window shows and
//! stored in °C unrounded (ADR-0115); the order of a graph is kept, never
//! repaired by sorting afterwards, and a whole degree of room is left
//! between two points, because two at one temperature are a document the
//! service refuses.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use super::math::clamp;
use super::{MAX_CELSIUS, MIN_CELSIUS, Pair};
use crate::words::locale::Locale;

/// A shown temperature on a whole degree between two bounds:
/// rounded first and bounded after.
fn whole_within(shown: f64, low: f64, high: f64) -> f64 {
    let rounded = shown.round();
    let floor = (low - 1e-9).ceil();
    let ceiling = (high + 1e-9).floor();
    if floor > ceiling {
        clamp(shown, low, high)
    } else {
        clamp(rounded, floor, ceiling)
    }
}

/// Points with one moved, clamped so it can never pass a neighbour.
/// A temperature that did not move is kept to the last
/// place; `ceiling` is how high the value may go (a hundred, or the most
/// revolutions).
pub(crate) fn moved_point(
    points: &[Pair],
    index: usize,
    celsius: f64,
    percent: f64,
    ceiling: f64,
    locale: &Locale,
) -> Vec<Pair> {
    let Some(point) = points.get(index) else {
        return points.to_vec();
    };
    let low = index
        .checked_sub(1)
        .and_then(|left| points.get(left))
        .map_or(locale.to_shown(MIN_CELSIUS), |left| {
            locale.to_shown(left[0]) + 1.0
        });
    let high = points
        .get(index + 1)
        .map_or(locale.to_shown(MAX_CELSIUS), |right| {
            locale.to_shown(right[0]) - 1.0
        });
    let duty = clamp(percent, 0.0, ceiling).round();
    #[expect(clippy::float_cmp, reason = "a temperature that did not move at all")]
    let unmoved = celsius == point[0];
    let moved = if low > high || unmoved {
        [point[0], duty]
    } else {
        [
            locale.from_shown(whole_within(locale.to_shown(celsius), low, high)),
            duty,
        ]
    };
    points
        .iter()
        .enumerate()
        .map(|(at, each)| if at == index { moved } else { *each })
        .collect()
}

/// Points with one added, in order: on a whole degree, after
/// a point at the same temperature.
pub(crate) fn added_point(
    points: &[Pair],
    celsius: f64,
    percent: f64,
    ceiling: f64,
    locale: &Locale,
) -> Vec<Pair> {
    let added = [
        locale.from_shown(whole_within(
            locale.to_shown(celsius),
            locale.to_shown(MIN_CELSIUS),
            locale.to_shown(MAX_CELSIUS),
        )),
        clamp(percent, 0.0, ceiling).round(),
    ];
    let mut next = points.to_vec();
    let at = points
        .iter()
        .position(|point| point[0] > added[0])
        .unwrap_or(points.len());
    next.insert(at, added);
    next
}

/// Points with one taken out, never below two.
pub(crate) fn removed_point(points: &[Pair], index: usize) -> Vec<Pair> {
    if points.len() <= 2 || index >= points.len() {
        return points.to_vec();
    }
    let mut next = points.to_vec();
    next.remove(index);
    next
}

/// Where a point added by key or button goes, and the place it will take.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct NewPoint {
    pub(crate) at: usize,
    pub(crate) celsius: f64,
    pub(crate) percent: f64,
}

/// How far past an end a point is put, in degrees of the unit shown
/// (`BEYOND`).
const BEYOND: f64 = 5.0;

/// The middle of a segment, if a whole degree fits on either side of it
/// (`middle`).
fn middle(left: Option<&Pair>, right: Option<&Pair>, locale: &Locale) -> Option<Pair> {
    let (left, right) = (left?, right?);
    let from = locale.to_shown(left[0]);
    let to = locale.to_shown(right[0]);
    let low = (from + 1.0 - 1e-9).ceil();
    let high = (to - 1.0 + 1e-9).floor();
    if low > high {
        return None;
    }
    Some([
        locale.from_shown(whole_within(f64::midpoint(from, to), low, high)),
        f64::midpoint(left[1], right[1]).round(),
    ])
}

/// A point beside the one at `index`, for Insert on a focused point:
/// after it first, before it where there is no room.
pub(crate) fn point_beside(points: &[Pair], index: usize, locale: &Locale) -> Option<NewPoint> {
    let point = points.get(index)?;
    let shifted = |shown: f64| locale.from_shown(locale.to_shown(point[0]) + shown);
    if let Some(next) = middle(Some(point), points.get(index + 1), locale) {
        return Some(NewPoint {
            at: index + 1,
            celsius: next[0],
            percent: next[1],
        });
    }
    let further = shifted(BEYOND);
    if index + 1 == points.len() && further <= MAX_CELSIUS {
        return Some(NewPoint {
            at: index + 1,
            celsius: further,
            percent: point[1],
        });
    }
    let before = index.checked_sub(1).and_then(|before| points.get(before));
    if let Some(found) = middle(before, Some(point), locale) {
        return Some(NewPoint {
            at: index,
            celsius: found[0],
            percent: found[1],
        });
    }
    let nearer = shifted(-BEYOND);
    (index == 0 && nearer >= MIN_CELSIUS).then_some(NewPoint {
        at: 0,
        celsius: nearer,
        percent: point[1],
    })
}

/// Where "+ Punkt" in the point table puts a point: beside
/// the selected point, else in the middle of the widest gap.
pub(crate) fn point_to_add(
    points: &[Pair],
    selected: Option<usize>,
    locale: &Locale,
) -> Option<NewPoint> {
    if let Some(selected) = selected.filter(|selected| *selected < points.len()) {
        return point_beside(points, selected, locale);
    }
    let mut widest = None;
    let mut span = 0.0;
    for (at, pair) in points.windows(2).enumerate() {
        if pair[1][0] - pair[0][0] > span {
            span = pair[1][0] - pair[0][0];
            widest = Some(at);
        }
    }
    if let Some(widest) = widest
        && let Some(found) = middle(points.get(widest), points.get(widest + 1), locale)
    {
        return Some(NewPoint {
            at: widest + 1,
            celsius: found[0],
            percent: found[1],
        });
    }
    point_beside(points, points.len().checked_sub(1)?, locale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::locale::Unit;

    fn celsius() -> Locale {
        Locale::restore(None, None, "de-DE")
    }

    /// A point never passes its neighbour, lands on
    /// a whole degree, and its duty is rounded and held to the ceiling.
    #[test]
    fn a_moved_point_stays_between_its_neighbours() {
        let points = [[30.0, 20.0], [50.0, 40.0], [70.0, 80.0]];
        let locale = celsius();
        assert_eq!(
            moved_point(&points, 1, 90.4, 120.0, 100.0, &locale)[1],
            [69.0, 100.0]
        );
        assert_eq!(
            moved_point(&points, 1, 44.6, 33.4, 100.0, &locale)[1],
            [45.0, 33.0]
        );
        assert_eq!(
            moved_point(&points, 1, 50.0, 41.0, 100.0, &locale)[1],
            [50.0, 41.0]
        );
    }

    /// "Keeps its temperature to
    /// the last place when only its duty moves": 54 °C is 129.2 °F, no whole
    /// °F, and a duty edit does not round it to 129.
    #[test]
    fn keeps_its_temperature_to_the_last_place_when_only_its_duty_moves() {
        let locale = celsius().in_unit(Unit::Fahrenheit);
        let points = [[30.0, 20.0], [54.0, 50.0], [70.0, 100.0]];
        assert_eq!(
            moved_point(&points, 1, 54.0, 60.0, 100.0, &locale)[1],
            [54.0, 60.0]
        );
    }

    #[test]
    fn a_point_in_fahrenheit_lands_on_a_whole_degree_fahrenheit() {
        let locale = celsius().in_unit(Unit::Fahrenheit);
        let moved = moved_point(&[[30.0, 20.0], [70.0, 80.0]], 0, 54.0, 20.0, 100.0, &locale);
        let shown = locale.to_shown(moved[0][0]);
        assert!((shown - shown.round()).abs() < 1e-9, "{shown}");
    }

    #[test]
    fn points_are_added_in_order_and_never_taken_below_two() {
        let locale = celsius();
        let points = [[30.0, 20.0], [70.0, 80.0]];
        assert_eq!(
            added_point(&points, 49.7, 50.2, 100.0, &locale),
            vec![[30.0, 20.0], [50.0, 50.0], [70.0, 80.0]]
        );
        assert_eq!(removed_point(&points, 0), points.to_vec());
        assert_eq!(
            point_to_add(&points, None, &locale),
            Some(NewPoint {
                at: 1,
                celsius: 50.0,
                percent: 50.0
            })
        );
        assert_eq!(
            point_beside(&points, 1, &locale),
            Some(NewPoint {
                at: 2,
                celsius: 75.0,
                percent: 80.0
            })
        );
    }

    /// The points of the graph most of the arithmetic is tried on.
    const SLOPE: [Pair; 3] = [[30.0, 20.0], [50.0, 50.0], [70.0, 100.0]];

    /// "Holds the outermost points to what the
    /// service accepts".
    #[test]
    fn the_outermost_points_stay_within_what_the_service_accepts() {
        let locale = celsius();
        assert_eq!(
            moved_point(&SLOPE, 0, -500.0, 20.0, 100.0, &locale)[0],
            [-50.0, 20.0]
        );
        assert_eq!(
            moved_point(&SLOPE, 2, 500.0, 100.0, 100.0, &locale)[2],
            [200.0, 100.0]
        );
    }

    /// "leaves the temperature alone where there is no room for it".
    #[test]
    fn a_point_without_room_keeps_its_temperature() {
        let tight = [[30.0, 10.0], [31.0, 20.0], [32.0, 30.0]];
        assert_eq!(
            moved_point(&tight, 1, 50.0, 60.0, 100.0, &celsius())[1],
            [31.0, 60.0]
        );
    }

    /// "holds the duty to the ceiling it was given, which is not always a
    /// hundred": a graph in rpm holds speeds (F-017).
    #[test]
    fn a_duty_is_held_to_the_ceiling_it_was_given() {
        let locale = celsius();
        assert_eq!(
            moved_point(&SLOPE, 1, 50.0, 1200.0, 2000.0, &locale)[1],
            [50.0, 1200.0]
        );
        assert_eq!(
            moved_point(&SLOPE, 1, 50.0, 1200.0, 100.0, &locale)[1],
            [50.0, 100.0]
        );
    }

    /// "changes nothing for a point that is not there", moved and taken
    /// out. A place before the first has no `usize` to be.
    #[test]
    fn a_point_that_is_not_there_changes_nothing() {
        assert_eq!(
            moved_point(&SLOPE, 9, 50.0, 50.0, 100.0, &celsius()),
            SLOPE.to_vec()
        );
        assert_eq!(removed_point(&SLOPE, 9), SLOPE.to_vec());
    }

    /// "puts it at the end when it is warmer than everything" and "puts it
    /// after a point whose temperature is already taken", so that the new
    /// one is the one that can then be dragged clear.
    #[test]
    fn an_added_point_goes_after_what_it_is_not_colder_than() {
        let locale = celsius();
        assert_eq!(
            added_point(&SLOPE, 90.0, 100.0, 100.0, &locale).last(),
            Some(&[90.0, 100.0])
        );
        let added = added_point(&SLOPE, 50.0, 60.0, 100.0, &locale);
        assert_eq!((added[1], added[2]), ([50.0, 50.0], [50.0, 60.0]));
    }

    /// "goes before it where there is no room after", also for the last
    /// point at the edge of what the service accepts.
    #[test]
    fn a_point_beside_goes_before_where_there_is_no_room_after() {
        let locale = celsius();
        let tight = [[30.0, 20.0], [50.0, 50.0], [51.0, 60.0]];
        assert_eq!(
            point_beside(&tight, 1, &locale),
            Some(NewPoint {
                at: 1,
                celsius: 40.0,
                percent: 35.0
            })
        );
        let edge = [[190.0, 40.0], [200.0, 80.0]];
        assert_eq!(
            point_beside(&edge, 1, &locale),
            Some(NewPoint {
                at: 1,
                celsius: 195.0,
                percent: 60.0
            })
        );
    }

    /// "finds no room where no whole degree is free".
    #[test]
    fn no_room_is_found_where_no_whole_degree_is_free() {
        let locale = celsius();
        let full = [[199.0, 10.0], [200.0, 20.0]];
        assert_eq!(point_beside(&full, 1, &locale), None);
        assert_eq!(point_to_add(&full, None, &locale), None);
    }

    /// "takes out the one named".
    #[test]
    fn the_point_named_is_taken_out() {
        assert_eq!(removed_point(&SLOPE, 1), vec![[30.0, 20.0], [70.0, 100.0]]);
    }

    /// German in °F.
    fn fahrenheit() -> Locale {
        celsius().in_unit(Unit::Fahrenheit)
    }

    /// The temperatures of points as the fields show them.
    fn shown(points: &[Pair], locale: &Locale) -> Vec<f64> {
        points
            .iter()
            .map(|point| locale.to_field(point[0]))
            .collect()
    }

    /// 86, 122 and 158 °F.
    const POINTS: [Pair; 3] = [[30.0, 20.0], [50.0, 50.0], [70.0, 100.0]];

    /// "keeps a whole °F clear of its neighbours": 157 °F, one degree below
    /// the neighbour at 158 °F, not one kelvin.
    #[test]
    fn a_point_in_fahrenheit_keeps_a_whole_degree_fahrenheit_clear() {
        let locale = fahrenheit();
        let moved = moved_point(&POINTS, 1, 80.0, 50.0, 100.0, &locale);
        assert_eq!(shown(&moved, &locale), [86.0, 157.0, 158.0]);
    }

    /// "is added on a whole °F": 41.2 °C is 106.16 °F, added on 106 °F.
    #[test]
    fn a_point_in_fahrenheit_is_added_on_a_whole_degree_fahrenheit() {
        let locale = fahrenheit();
        let added = added_point(&POINTS, 41.2, 30.0, 100.0, &locale);
        assert_eq!(added[1][0], locale.from_shown(106.0));
        assert_eq!(shown(&added, &locale), [86.0, 106.0, 122.0, 158.0]);
    }

    /// "is put five °F beyond the last point on Insert".
    #[test]
    fn a_point_in_fahrenheit_is_put_five_degrees_fahrenheit_beyond_the_last() {
        let locale = fahrenheit();
        let beside = point_beside(&POINTS, 2, &locale).expect("room");
        assert_eq!(beside.at, 3);
        assert_eq!(locale.to_field(beside.celsius), 163.0);
    }

    /// "is put in the middle of the widest gap, on a whole °F": 86 to 130 °F
    /// is the wider gap, its middle 108 °F.
    #[test]
    fn a_point_in_fahrenheit_goes_into_the_widest_gap_on_a_whole_degree() {
        let locale = fahrenheit();
        let gaps = [
            [30.0, 20.0],
            [locale.from_shown(130.0), 50.0],
            [70.0, 100.0],
        ];
        let added = point_to_add(&gaps, None, &locale).expect("room");
        assert_eq!(added.at, 1);
        assert_eq!(locale.to_field(added.celsius), 108.0);
    }

    /// "finds no room between two points a degree Fahrenheit apart": beyond
    /// the last, then, or five degrees before the first where the first is
    /// the one asked about.
    #[test]
    fn no_room_is_found_between_points_a_degree_fahrenheit_apart() {
        let locale = fahrenheit();
        let tight = [
            [locale.from_shown(130.0), 20.0],
            [locale.from_shown(131.0), 50.0],
        ];
        assert_eq!(
            point_to_add(&tight, None, &locale).map(|new| new.at),
            Some(2)
        );
        let before = point_beside(&tight, 0, &locale).expect("room");
        assert_eq!(before.at, 0);
        assert_eq!(locale.to_field(before.celsius), 125.0);
    }
}
