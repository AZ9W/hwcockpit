// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a record covered, and how a scale is ruled.
//!
//! A number on its own does not say whether a machine is warm or got warm;
//! the lowest, the highest and the mean of the hour do. The processor's page
//! prints them beside its headline readings and draws them behind every bar
//! of its groups (`processor.rs`). Arithmetic only: a reading that is not
//! there counts for nothing - it is not divided by, and it neither raises
//! the highest nor lowers the lowest (ADR-0026).

/// What a run of readings covered (`Extent`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Extent {
    pub low: f64,
    pub high: f64,
    pub mean: f64,
    /// How many readings it was worked out from, which weighs it in
    /// [`across`].
    pub count: usize,
}

/// The lowest, the highest and the mean of the readings that are there;
/// nothing where none is (`extent`).
pub fn extent(values: &[Option<f64>]) -> Option<Extent> {
    extent_of(values.iter().copied())
}

/// [`extent`] of readings handed over one at a time, as an hour read in
/// place hands them (`extent_of`): nothing has to be copied into a slice
/// first.
pub fn extent_of(values: impl IntoIterator<Item = Option<f64>>) -> Option<Extent> {
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    let mut total = 0.0;
    let mut count = 0_usize;
    for value in values
        .into_iter()
        .flatten()
        .filter(|value| value.is_finite())
    {
        low = low.min(value);
        high = high.max(value);
        total += value;
        count += 1;
    }
    #[expect(clippy::cast_precision_loss, reason = "a count of readings")]
    (count > 0).then(|| Extent {
        low,
        high,
        mean: total / count as f64,
        count,
    })
}

/// Several extents taken together: the lowest low, the highest high, and
/// the mean weighted by how many readings each was worked out from
/// (`across`).
pub fn across(extents: &[Option<Extent>]) -> Option<Extent> {
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    let mut total = 0.0;
    let mut count = 0_usize;
    for one in extents.iter().flatten() {
        low = low.min(one.low);
        high = high.max(one.high);
        #[expect(clippy::cast_precision_loss, reason = "a count of readings")]
        {
            total += one.mean * one.count as f64;
        }
        count += one.count;
    }
    #[expect(clippy::cast_precision_loss, reason = "a count of readings")]
    (count > 0).then(|| Extent {
        low,
        high,
        mean: total / count as f64,
        count,
    })
}

/// How far along a scale from `from` to `to` a value stands, held inside
/// it: nought to one, and nought for a scale that has collapsed (`along`).
pub fn along(value: f64, from: f64, to: f64) -> f64 {
    if to.is_nan() || from.is_nan() || to <= from {
        return 0.0;
    }
    ((value - from) / (to - from)).clamp(0.0, 1.0)
}

/// A rule over a scale: its round step and the lines inside it (`steps`).
#[derive(Debug, Clone, PartialEq)]
pub struct Ruled {
    pub step: f64,
    pub at: Vec<f64>,
}

/// The round step - one, two or five of a power of ten - whose count of
/// parts comes closest to `parts`, and the lines it draws strictly inside
/// the scale (`steps`). Neither end is a line: the floor is the foot of a
/// band and the ceiling a line of its own.
pub fn steps(from: f64, to: f64, parts: u32) -> Ruled {
    if to.is_nan() || from.is_nan() || to <= from || parts < 1 {
        return Ruled {
            step: 0.0,
            at: Vec::new(),
        };
    }
    let rough = (to - from) / f64::from(parts);
    let decade = 10.0_f64.powf(rough.log10().floor());
    let mut step = decade;
    let mut nearest = f64::INFINITY;
    for factor in [1.0, 2.0, 5.0, 10.0] {
        let candidate = factor * decade;
        let off = if candidate > rough {
            candidate / rough
        } else {
            rough / candidate
        };
        if off < nearest {
            nearest = off;
            step = candidate;
        }
    }
    let mut at = Vec::new();
    let mut index = (from / step).floor() + 1.0;
    let mut value = index * step;
    while value < to {
        at.push(value);
        index += 1.0;
        value = index * step;
    }
    Ruled { step, at }
}

#[cfg(test)]
mod tests {
    //! What a record covered, and how a scale is ruled.

    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-10
    }

    #[test]
    fn the_lowest_the_highest_and_the_mean_of_the_readings() {
        assert_eq!(
            extent(&[Some(10.0), Some(20.0), Some(30.0)]),
            Some(Extent {
                low: 10.0,
                high: 30.0,
                mean: 20.0,
                count: 3
            })
        );
        // The mean of the readings, not of the two ends.
        let mut sat = vec![Some(60.0); 9];
        sat.push(Some(90.0));
        let covered = extent(&sat).map(|covered| (covered.mean, covered.high));
        assert_eq!(covered, Some((63.0, 90.0)));
        // A reading that is not there counts for nothing.
        assert_eq!(
            extent(&[Some(10.0), None, Some(30.0), Some(f64::NAN), None]),
            Some(Extent {
                low: 10.0,
                high: 30.0,
                mean: 20.0,
                count: 2
            })
        );
        assert_eq!(extent(&[]), None);
        assert_eq!(extent(&[None, None]), None);
        assert_eq!(extent(&[Some(f64::NAN)]), None);
        assert_eq!(
            extent(&[Some(42.0)]),
            Some(Extent {
                low: 42.0,
                high: 42.0,
                mean: 42.0,
                count: 1
            })
        );
        assert_eq!(
            extent(&[Some(-5.0), Some(5.0)]),
            Some(Extent {
                low: -5.0,
                high: 5.0,
                mean: 0.0,
                count: 2
            })
        );
    }

    /// Readings handed over one at a time
    /// cover what the same readings in a slice cover, to the last bit.
    #[test]
    fn readings_handed_over_one_at_a_time_cover_what_a_slice_of_them_covers() {
        let runs: [&[Option<f64>]; 5] = [
            &[Some(10.0), None, Some(30.0), Some(f64::NAN), None],
            &[Some(0.1), Some(0.2), Some(0.7), Some(1e-9), Some(-3.3)],
            &[],
            &[None, Some(f64::INFINITY)],
            &[Some(42.0)],
        ];
        for run in runs {
            assert_eq!(extent_of(run.iter().copied()), extent(run), "{run:?}");
        }
    }

    #[test]
    fn extents_are_taken_together_weighted_by_their_counts() {
        let one = |low, high, mean, count| {
            Some(Extent {
                low,
                high,
                mean,
                count,
            })
        };
        let together = across(&[one(10.0, 20.0, 15.0, 10), one(5.0, 15.0, 10.0, 10)]);
        assert_eq!(together.map(|it| (it.low, it.high)), Some((5.0, 20.0)));
        let together = across(&[one(0.0, 0.0, 100.0, 99), one(0.0, 0.0, 0.0, 1)]);
        assert_eq!(together.map(|it| (it.mean, it.count)), Some((99.0, 100)));
        assert_eq!(
            across(&[None, one(1.0, 2.0, 1.5, 4), None]),
            one(1.0, 2.0, 1.5, 4)
        );
        assert_eq!(across(&[]), None);
        assert_eq!(across(&[None, None]), None);
    }

    #[test]
    fn a_value_is_placed_between_the_ends_and_held_inside_them() {
        assert!(close(along(30.0, 30.0, 92.0), 0.0));
        assert!(close(along(92.0, 30.0, 92.0), 1.0));
        assert!(close(along(61.0, 30.0, 92.0), 0.5));
        assert!(close(along(100.0, 30.0, 92.0), 1.0));
        assert!(close(along(0.0, 30.0, 92.0), 0.0));
        assert!(close(along(50.0, 40.0, 40.0), 0.0));
        assert!(close(along(50.0, 90.0, 40.0), 0.0));
    }

    #[test]
    fn the_four_scales_are_ruled_in_round_numbers() {
        assert_eq!(
            steps(30.0, 92.0, 5),
            Ruled {
                step: 10.0,
                at: vec![40.0, 50.0, 60.0, 70.0, 80.0, 90.0]
            }
        );
        assert_eq!(
            steps(0.0, 100.0, 5),
            Ruled {
                step: 20.0,
                at: vec![20.0, 40.0, 60.0, 80.0]
            }
        );
        assert_eq!(
            steps(0.0, 4800.0, 5),
            Ruled {
                step: 1000.0,
                at: vec![1000.0, 2000.0, 3000.0, 4000.0]
            }
        );
        let volts = steps(0.0, 1.2, 5);
        assert!(close(volts.step, 0.2));
        assert_eq!(volts.at.len(), 5);
        assert!(close(volts.at[0], 0.2));
        assert!(close(volts.at[4], 1.0));
        // Neither end is a line.
        assert!(!steps(0.0, 100.0, 5).at.contains(&0.0));
        assert!(!steps(0.0, 100.0, 5).at.contains(&100.0));
        // No rule where there is no scale.
        for (from, to, parts) in [(40.0, 40.0, 5), (92.0, 30.0, 5), (0.0, 100.0, 0)] {
            assert_eq!(
                steps(from, to, parts),
                Ruled {
                    step: 0.0,
                    at: Vec::new()
                }
            );
        }
    }
}
