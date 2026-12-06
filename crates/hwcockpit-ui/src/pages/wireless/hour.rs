// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! This connection's signal over the last hour, under the table (ADR-0284; put
//! there on 2026-11-23).
//!
//! **Nothing is measured for it.** The service reads every sensor in one cycle
//! and keeps the last hour of all of them in memory
//! (`crates/hwcockpitd/src/history.rs`); a connected wireless interface's
//! signal is such a sensor, `<prefix>/signal` (ADR-0157). No search, no
//! consent, nothing stored, nothing of anybody else - which is what sets this
//! apart from the neighbours over time, where a curve would be ten minutes of
//! scanning (ADR-0284).
//!
//! **The same hour stands on the network page** (`radio_of` and
//! `Value::Signal` there), hung round its own readings. Here it is
//! fixed to the spectra's own scale, -30 to -95 dBm: a shape in the
//! pictures over the table and this line under it then mean the same
//! strength at the same height. The scale is the chart's own and not
//! the place's, so it holds at the foot of the card as it held in the
//! row of pictures, where this stood until it was moved.
//!
//! **A strip, not a picture.** It takes the whole width of the card,
//! its line drawn 72 px high as the opened row of the outputs' page
//! draws one that wide, and the hour is condensed to some 240 columns
//! rather than a headline's 120, which across the whole width would
//! stand ten pixels apart.

use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_ui_core::wireless::{STRONGEST_DBM, WEAKEST_DBM};

use crate::charts::history::{Readings, min_span};
use crate::charts::hour_chart::{self, Spec};
use crate::charts::hourchart::{HourChart, hour_chart_of};
#[cfg(test)]
use crate::charts::spark::Hour;
use crate::charts::spark::{Frame, Scale};
use crate::look::{SPACE, size};
use crate::model::Model;
use crate::pages::network::reckoning::network_sensors;
use crate::pages::overview::figures::said;
use crate::shell::State;
use crate::shell::text::line_height;
use crate::words::Words;

/// The box the strip is worked out in: 600 by 34, 3 kept clear,
/// condensed to some 240 columns. The strip is the card's whole width,
/// where a headline's 120 columns (`SPARK`) would stand ten pixels
/// apart; 240 is what the outputs' page uses for a drawing of this
/// width (`pages/control/hour.rs`, `OPEN_BOX`).
const STRIP: Frame = Frame {
    width: 600.0,
    height: 34.0,
    pad: 3.0,
    points: 240.0,
};

/// How high the line itself is drawn - the height the outputs' page
/// draws an hour of this width.
const DRAWN: f32 = 72.0;

/// How tall the strip stands: its caption, the unit over the drawing,
/// the drawing, and the line of time the chart puts under it.
pub(crate) fn height() -> f32 {
    crate::components::span_label::small_row_height()
        + super::picture::caption_line()
        + SPACE[0]
        + line_height(size::NOTE)
        + DRAWN
        + SPACE[1]
        + hour_chart::times_line()
        + SPACE[3]
}

/// The hour of the interface at `prefix`, on the spectra's scale;
/// nothing where the record holds no reading of it yet.
pub(crate) fn chart_of(
    prefix: &str,
    model: &Model,
    span: u32,
    words: &dyn Words,
) -> Option<HourChart> {
    let id = network_sensors(prefix).signal;
    let hour: Readings<'_> = model.record.readings(&id).spanned(span);
    let values = hour.values();
    let chart = hour_chart_of(
        &words.wireless_hour(span),
        hour.hour(&values),
        min_span("signal"),
        STRIP,
        // Fixed, and not hung round its own readings as the network
        // page's is: the whole point here is one scale with the spectra.
        Some(Scale {
            from: f64::from(WEAKEST_DBM),
            to: Some(f64::from(STRONGEST_DBM)),
        }),
        &|value| said(Some(value), "signal", words),
        &|value| words.reading(Some(value), "signal"),
        words,
    );
    (!chart.runs.is_empty()).then_some(chart)
}

/// Draws the hour into `place`, framed as the pictures over the table
/// are.
pub(crate) fn show(ui: &Ui, place: Rect, chart: &HourChart, kept: Option<u32>, state: &mut State) {
    let palette = state.palette();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    // The label of its span over it, at the far end (ADR-0293).
    let span = state
        .spans
        .shown(crate::charts::spans::key::WIRELESS_SMALL, kept);
    let row = crate::components::span_label::small_row(
        ui,
        Id::NULL.with("wireless-small"),
        crate::charts::spans::key::WIRELESS_SMALL,
        place.min.x,
        place.width(),
        0.0,
        place.min.y,
        kept,
        &palette,
        state,
        words,
    );
    let place = Rect::from_min_max(pos2(place.min.x, place.min.y + row), place.max);
    let box_of = super::picture::framed(
        ui,
        place,
        &words.wireless_hour(span).to_uppercase(),
        &palette,
    );
    // The unit over the figures, as the spectra put it over theirs
    // (ADR-0281) - and over the drawing, not beside it, where it would
    // land on the lowest figure of the scale.
    let note = line_height(size::NOTE);
    crate::shell::text::Text::new(
        ui.painter(),
        words.wireless_signal_unit(),
        crate::shell::text::Face::Body,
        size::NOTE,
        0.0,
        palette.ink_faint,
    )
    .paint_in_line(
        ui.painter(),
        pos2(box_of.min.x + SPACE[3], box_of.min.y + SPACE[0]),
        note,
    );
    let top = box_of.min.y + note + SPACE[0];
    let say = |value: f64| said(Some(value), "signal", words);
    hour_chart::show_drawn(
        ui,
        Rect::from_min_size(
            pos2(box_of.min.x + SPACE[3], top),
            vec2(box_of.width() - 2.0 * SPACE[3], DRAWN),
        ),
        &Spec {
            id: Id::NULL.with("wireless-hour"),
            chart,
            frame: STRIP,
            // The key palette is for the neighbourhood and means
            // nothing (ADR-0281); this line is a reading of one entity,
            // so it takes the series colour the network page gives the
            // same hour - the fourth.
            colour: palette.series[3],
            moments: &[],
            say: &say,
        },
        (DRAWN, &[]),
        &palette,
        &mut state.focus,
        words,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hour is fixed to the spectra's scale and not hung round its
    /// own readings: a shape over the table and a line under it at the
    /// same height mean the same strength, which is why it is drawn
    /// this way (ADR-0284). The axis therefore names the band's own
    /// ends even where every reading of the hour sits between them.
    #[test]
    fn the_hour_stands_on_the_spectra_s_own_scale() {
        let speech = crate::words::Speech::new(crate::words::locale::Locale::restore(
            Some("de"),
            None,
            "de-DE",
        ));
        let words: &dyn Words = &*speech;
        let moments: Vec<f64> = (0..8).map(|at| f64::from(at) * 1000.0).collect();
        let values: Vec<Option<f64>> = (0..8)
            .map(|at| Some(if at % 2 == 0 { -60.0 } else { -50.0 }))
            .collect();
        let made = |scale| {
            hour_chart_of(
                &words.wireless_hour(60),
                Hour {
                    moments: &moments,
                    values: &values,
                    span: None,
                    before: None,
                },
                min_span("signal"),
                STRIP,
                scale,
                &|value| said(Some(value), "signal", words),
                &|value| words.reading(Some(value), "signal"),
                words,
            )
        };
        let fixed = made(Some(Scale {
            from: f64::from(WEAKEST_DBM),
            to: Some(f64::from(STRONGEST_DBM)),
        }));
        let figures = |chart: &HourChart| {
            chart
                .axis
                .as_ref()
                .expect("an axis")
                .figures
                .iter()
                .map(|figure| figure.text.clone())
                .collect::<Vec<_>>()
        };
        // The floor is the band's, whatever the hour reached.
        assert_eq!(
            figures(&fixed).last().map(String::as_str),
            Some(
                words
                    .reading(Some(f64::from(WEAKEST_DBM)), "signal")
                    .as_str()
            ),
            "the foot is the band's own"
        );
        // And the highest reading stands where -50 falls on a scale
        // that runs to -30, well down from the top - where an hour hung
        // round its own readings puts it (the network page's).
        let at = |chart: &HourChart| chart.axis.as_ref().expect("an axis").figures[0].at;
        let (fixed_at, own) = (at(&fixed), at(&made(None)));
        assert!(
            fixed_at > 20.0,
            "-50 should sit low on a scale that runs to -30: {fixed_at}"
        );
        assert!(
            fixed_at > own + 15.0,
            "hung round its own readings it stands at {own}, on the band's at {fixed_at}"
        );
    }
}
