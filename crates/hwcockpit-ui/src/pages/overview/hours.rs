// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The small hour on the processor's card and a graphics unit's: [`SPARK`]
//! and [`hour_of`].

use crate::charts::history::min_span;
use crate::charts::hourchart::{HourChart, hour_chart_of};
use crate::charts::spark::{Frame, Hour};
use crate::words::Words;

use crate::pages::overview::figures::said;

/// The box a small hour is worked out in (`SPARK`): 120 by 28, 2.5 kept
/// clear, condensed to some 120 columns.
pub(crate) const SPARK: Frame = Frame {
    width: 120.0,
    height: 28.0,
    pad: 2.5,
    points: 120.0,
};

/// The scale a small hour of a kind is drawn on and the room a column of
/// figures is held to,
/// shared with the processor's page.
pub(crate) use crate::processor::{figure_room_of, hour_scale_of};

/// The hour behind the reading a card is built round, as its small chart:
/// the axis's figures written by `reading`, the mark's by
/// `said`, on the kind's scale.
pub(crate) fn hour_of(name: &str, kind: &str, hour: Hour<'_>, words: &dyn Words) -> HourChart {
    hour_chart_of(
        name,
        hour,
        min_span(kind),
        SPARK,
        hour_scale_of(kind, None),
        &|value| said(Some(value), kind, words),
        &|value| words.reading(Some(value), kind),
        words,
    )
}

#[cfg(test)]
mod tests {
    //! The hour on the card of a graphics unit.

    use super::*;
    use crate::charts::spark::Scale;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn hour_of_values(kind: &str, values: &[Option<f64>]) -> HourChart {
        #[expect(clippy::cast_precision_loss, reason = "a handful of moments")]
        let moments: Vec<f64> = (0..values.len()).map(|at| 1_000.0 + at as f64).collect();
        hour_of(
            "Auslastung",
            kind,
            Hour {
                moments: &moments,
                values,
                span: None,
                before: None,
            },
            &*speech(),
        )
    }

    /// The heights of a hour's line, as `heights` reads them off the runs.
    fn heights(chart: &HourChart) -> Vec<f64> {
        chart
            .runs
            .iter()
            .flat_map(|run| run.line.iter().map(|(_, y)| (y * 10.0).round() / 10.0))
            .collect()
    }

    fn some(values: &[f64]) -> Vec<Option<f64>> {
        values.iter().map(|value| Some(*value)).collect()
    }

    #[test]
    fn a_load_is_drawn_against_a_hundred_and_a_temperature_round_itself() {
        assert_eq!(
            hour_scale_of("load", None),
            Some(Scale {
                from: 0.0,
                to: Some(100.0)
            })
        );
        assert_eq!(hour_scale_of("temperature", None), None);
        // A load that idles lies along the foot of its strip, not through
        // its middle.
        assert_eq!(
            heights(&hour_of_values("load", &some(&[2.0; 6]))),
            [27.5; 6]
        );
        assert_eq!(
            heights(&hour_of_values("load", &some(&[0.0, 20.0, 0.0]))),
            [28.0, 22.9, 28.0]
        );
        assert_eq!(
            heights(&hour_of_values("load", &some(&[0.0, 20.0, 100.0]))),
            [28.0, 22.9, 2.5]
        );
        // A temperature is hung round its own readings.
        assert_eq!(
            heights(&hour_of_values("temperature", &some(&[38.0; 6]))),
            [14.0; 6]
        );
    }

    #[test]
    fn no_hour_is_drawn_for_a_unit_that_reports_nothing() {
        let none = hour_of_values("load", &[None, None]);
        assert_eq!(none.runs, []);
    }

    #[test]
    fn a_column_is_as_wide_as_its_widest_figure() {
        let scale = vec!["100,0 %".to_owned()];
        assert_eq!(figure_room_of(&scale, &["0,0 %".to_owned()]), 7);
        assert_eq!(figure_room_of(&scale, &["1.000,0 %".to_owned()]), 9);
    }
}
