// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The unit a chart's value axis counts in, where the readings' own would
//! not fit beside it (decided 2026-10-10).
//!
//! The value axis is 48 px wide on every chart (`AXIS_WIDE` in `chart.rs`), and
//! a line carrying a mebibyte a second would be ticks of "1.000.000". So a rate
//! and an amount are said in a larger binary unit, one per chart, and the
//! chart's head names it. Three questions, nothing drawn: which unit
//! ([`axis_unit_of`]), where its ticks may stand ([`axis_steps`]) and to how
//! many places a tick is written ([`step_digits`]).

use crate::words::locale::Locale;
use crate::words::shared::{bytes_in, bytes_per, unit};

/// The unit a value axis counts in (`AxisUnit`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AxisUnit {
    /// How many of the readings' unit one of the axis' is: 1024 for an axis
    /// in KiB/s over readings in bytes a second.
    pub(crate) per: f64,
    /// What the axis' unit is called, as the page writes it: "KiB/s".
    pub(crate) named: String,
}

/// The unit the value axis of a chart counts in: for a rate
/// and an amount by the size of `reach`, how far the axis goes; for every
/// other kind the kind's own.
pub(crate) fn axis_unit_of(locale: &Locale, kind: &str, reach: f64) -> AxisUnit {
    if kind != "throughput" && kind != "data" {
        return AxisUnit {
            per: 1.0,
            named: unit(locale, kind, None),
        };
    }
    let size = if reach.is_finite() { reach.abs() } else { 0.0 };
    AxisUnit {
        per: bytes_per(bytes_in(size)),
        named: unit(locale, kind, Some(size)),
    }
}

/// The largest of some readings, without regard to sign; nought where none of
/// them is one. Handed over one at a time, as an hour read in place hands them,
/// so that nothing has to be copied into a column first.
pub(crate) fn peak_of(values: impl IntoIterator<Item = Option<f64>>) -> f64 {
    values
        .into_iter()
        .flatten()
        .filter(|value| value.is_finite())
        .fold(0.0, |peak: f64, value| peak.max(value.abs()))
}

/// One, two and five, by the power of ten: the steps a scale is read in.
const ROUND: [f64; 3] = [1.0, 2.0, 5.0];

/// From a thousandth of the unit to five thousand of it.
const POWERS: [i32; 7] = [-3, -2, -1, 0, 1, 2, 3];

/// The spacings the ticks of an axis in a unit of its own may have, in the
/// unit of the readings and ascending - what the chart takes
/// as the axis' increments, so that ticks stand at round numbers of the
/// unit. No 2.5 among them: a quarter needs a place more than the half.
pub(crate) fn axis_steps(per: f64) -> Vec<f64> {
    POWERS
        .iter()
        .flat_map(|power| {
            ROUND
                .iter()
                .map(move |round| round * 10_f64.powi(*power) * per)
        })
        .collect()
}

/// How many places after the comma a tick is written to, for the spacing
/// the ticks have, both in the axis' own unit: as many as the
/// spacing has itself, three at most.
pub(crate) fn step_digits(step: f64) -> usize {
    if !step.is_finite() || step <= 0.0 || step >= 1.0 {
        return 0;
    }
    // A hair off before rounding up: 0,1 is one place, and its logarithm is
    // not always the whole number it should be.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a few places"
    )]
    let places = (-step.log10() - 1e-9).ceil() as usize;
    places.min(3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charts::history::min_span;
    use crate::words::locale::Locale;

    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * KIB;
    const GIB: f64 = MIB * KIB;

    fn german() -> Locale {
        Locale::restore(Some("de"), None, "de-DE")
    }

    fn of(kind: &str, reach: f64) -> (f64, String) {
        let unit = axis_unit_of(&german(), kind, reach);
        (unit.per, unit.named)
    }

    #[test]
    fn is_the_binary_unit_its_reach_reads_in() {
        assert_eq!(of("throughput", 500.0), (1.0, "B/s".to_owned()));
        assert_eq!(of("throughput", 410_000.0), (KIB, "KiB/s".to_owned()));
        assert_eq!(of("throughput", 2_500_000.0), (MIB, "MiB/s".to_owned()));
        assert_eq!(of("throughput", 3.0 * GIB), (GIB, "GiB/s".to_owned()));
    }

    #[test]
    fn changes_at_the_step_itself_as_the_readings_beside_it_do() {
        assert_eq!(of("throughput", MIB - 1.0).1, "KiB/s");
        assert_eq!(of("throughput", MIB).1, "MiB/s");
        assert_eq!(of("throughput", KIB - 1.0).1, "B/s");
        assert_eq!(of("throughput", KIB).1, "KiB/s");
    }

    #[test]
    fn counts_a_quiet_line_in_the_unit_of_the_floor_under_its_axis() {
        let reach = 300_f64.max(min_span("throughput"));
        assert_eq!(of("throughput", reach), (KIB, "KiB/s".to_owned()));
    }

    #[test]
    fn keeps_the_largest_tick_short_below_1024_of_its_unit() {
        for reach in [KIB, 999.0 * KIB, MIB - 1.0, MIB, 512.0 * MIB, GIB] {
            let (per, _) = of("throughput", reach);
            assert!(reach / per >= 1.0 && reach / per < 1024.0, "{reach}");
        }
    }

    #[test]
    fn takes_a_reach_that_is_no_number_for_nought() {
        assert_eq!(of("throughput", f64::NAN), (1.0, "B/s".to_owned()));
        assert_eq!(of("throughput", -3.0 * MIB).1, "MiB/s");
    }

    #[test]
    fn an_amount_is_chosen_the_same_way_without_the_second() {
        assert_eq!(of("data", 13.0 * GIB), (GIB, "GiB".to_owned()));
        assert_eq!(of("data", 800.0 * MIB), (MIB, "MiB".to_owned()));
    }

    #[test]
    fn every_other_axis_is_the_kind_s_own_whatever_the_size() {
        assert_eq!(of("speed", 12_000.0), (1.0, "rpm".to_owned()));
        assert_eq!(of("clock", 5_700.0), (1.0, "MHz".to_owned()));
        assert!((of("temperature", 95.0).0 - 1.0).abs() < f64::EPSILON);
        assert_eq!(of("load", 100.0), (1.0, "%".to_owned()));
    }

    #[test]
    fn the_largest_reading_is_taken_over_every_column_by_size() {
        let peak = |columns: &[&[Option<f64>]]| {
            peak_of(columns.iter().flat_map(|column| column.iter().copied()))
        };
        assert!(
            (peak(&[
                &[Some(1.0), None, Some(7.0), Some(3.0)],
                &[Some(2.0), Some(9.0), None]
            ]) - 9.0)
                .abs()
                < f64::EPSILON
        );
        assert!(peak(&[&[None, None], &[]]).abs() < f64::EPSILON);
        assert!(peak(&[]).abs() < f64::EPSILON);
        assert!((peak(&[&[Some(-12.0), Some(4.0)]]) - 12.0).abs() < f64::EPSILON);
        // What is no number is no reading.
        assert!(
            (peak(&[&[Some(f64::NAN), Some(f64::INFINITY), Some(-2.5)]]) - 2.5).abs()
                < f64::EPSILON
        );
    }

    #[test]
    fn the_steps_are_one_two_and_five_of_the_unit_ascending_without_a_quarter() {
        let steps: Vec<f64> = axis_steps(MIB).iter().map(|step| step / MIB).collect();
        let first: Vec<f64> = steps[..4]
            .iter()
            .map(|step| (step * 1000.0).round() / 1000.0)
            .collect();
        assert_eq!(first, [0.001, 0.002, 0.005, 0.01]);
        assert!(steps.iter().any(|step| (step - 0.5).abs() < 1e-12));
        assert!(steps.iter().any(|step| (step - 1.0).abs() < 1e-12));
        assert!((steps[steps.len() - 1] - 5000.0).abs() < 1e-9);
        assert!(steps.windows(2).all(|pair| pair[0] < pair[1]));
        let plain = axis_steps(1.0);
        for quarter in [0.25, 2.5, 25.0] {
            assert!(!plain.iter().any(|step| (step - quarter).abs() < 1e-9));
        }
        assert!(
            axis_steps(MIB)
                .iter()
                .any(|step| (step - 524_288.0).abs() < 1e-6)
        );
        assert!(
            axis_steps(KIB)
                .iter()
                .any(|step| (step - 51_200.0).abs() < 1e-6)
        );
    }

    #[test]
    fn a_tick_is_written_to_as_many_places_as_its_spacing_has_three_at_most() {
        for (step, places) in [
            (1000.0, 0),
            (50.0, 0),
            (1.0, 0),
            (0.5, 1),
            (0.2, 1),
            (0.1, 1),
            (0.05, 2),
            (0.01, 2),
            (0.005, 3),
            (0.001, 3),
        ] {
            assert_eq!(step_digits(step), places, "{step}");
        }
        for step in axis_steps(1.0) {
            let places = step_digits(step);
            assert_ne!(
                format!("{:.*}", places, 3.0 * step),
                format!("{:.*}", places, 4.0 * step)
            );
        }
        assert_eq!(step_digits(0.0), 0);
        assert_eq!(step_digits(f64::NAN), 0);
        assert_eq!(step_digits(-1.0), 0);
        assert_eq!(step_digits(0.000_01), 3);
    }
}
