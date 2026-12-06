// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The second column of a connected interface's line on the network card
//! (F-036, asked for on 2026-11-22): the last hour of both directions,
//! beside the interface's name, rates and amounts where the card is wide
//! enough and under them where it is not (`network.rs`), as a drive's card
//! has its second column (`drives/column.rs`).
//!
//! **One small hour, two lines** ([`hours_of`]): what came in, in the first of
//! the window's series colours with the fills every small hour of the overview
//! has, and what went out, in the second and dashed, over it - the colour and
//! the dash name the direction, as the swatches before the two rates say, never
//! a value (`page-layout.md`, 4). Both stand on nought and on one scale, up to
//! the larger of the two directions' highest reading and never under the floor
//! `min_span("throughput")`; the axis frames that scale - the top's figure over
//! "0" -, its figures count in the unit of the top, and the heading names that
//! unit at its far end, as the network page's hour names its axis' unit
//! (decided 2026-10-10). Under the drawing "vor 60 min" and "jetzt", as on the
//! processor's and the drives' cards; the mark of the pointer or the keys puts
//! a dot on both lines and says both readings, received first
//! (`hour_chart::Also`).
//!
//! An interface whose hour holds no line yet has no column at all: nothing
//! stands beside its line or under it, as a drive without an activity has
//! no block.
//!
//! Laid out so: the heading "LETZTE STUNDE" in the capitals and the unit at
//! its far end on one baseline, the hour 8 px under it.

use egui::{Id, Painter, Rect, Ui, pos2, vec2};

use crate::charts::axis_unit::peak_of;
use crate::charts::history::{Readings, min_span};
use crate::charts::hour_chart::{self, Also, Spec};
use crate::charts::hourchart::{HourChart, hour_chart_of, whole_axis};
use crate::charts::paint::{dash_of, series_of};
use crate::charts::spark::Scale;
use crate::look::{Palette, SPACE, size};
use crate::pages::network::reckoning::network_sensors;
use crate::pages::overview::figures::said;
use crate::pages::overview::processor::chart_height;
use crate::pages::storage::rows;
use crate::processor::SPARK;
use crate::shell::State;
use crate::shell::text::{Face, Text, baseline_in, line_height};
use crate::words::Words;

/// The gap over the hour (8 px).
const CHART_GAP: f32 = SPACE[3];

/// The slots of the two directions: received the first, sent the second,
/// as the network page's chart has them (`lines_of` in
/// `pages/network/reckoning.rs`).
pub(crate) const INTO: usize = 1;
pub(crate) const OUT: usize = 2;

/// The hour of both directions of one interface, worked out (`Hours`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Hours {
    /// What came in, and what went out, each a small hour on one scale.
    pub(crate) into: HourChart,
    pub(crate) out: HourChart,
    /// The unit the axis' figures count in: "KiB/s".
    pub(crate) unit: String,
    /// The span drawn, in minutes: what the heading says (ADR-0293).
    pub(crate) span: u32,
}

/// The hour of the interface at `prefix`, both directions on nought and on
/// one scale, read from `column` - a sensor's hour, read in place; nothing
/// where neither direction has a line to draw.
pub(crate) fn hours_of<'a>(
    prefix: &str,
    column: &dyn Fn(&str) -> Readings<'a>,
    words: &dyn Words,
) -> Option<Hours> {
    let ids = network_sensors(prefix);
    let (into, out) = (column(&ids.into), column(&ids.out));
    let span = into.span().unwrap_or(60);
    let floor = min_span("throughput");
    let top = peak_of(into.iter().chain(out.iter())).max(floor);
    let scale = Scale {
        from: 0.0,
        to: Some(top),
    };
    let say = |value: f64| said(Some(value), "throughput", words);
    let figure = |value: f64| words.reading(Some(value), "throughput");
    let chart = |name: &str, hour: Readings<'_>| {
        let values = hour.values();
        hour_chart_of(
            name,
            hour.hour(&values),
            floor,
            SPARK,
            Some(scale),
            &say,
            &figure,
            words,
        )
    };
    let mut into = chart(words.network_in(), into);
    let mut out = chart(words.network_out(), out);
    if into.runs.is_empty() && out.runs.is_empty() {
        return None;
    }
    // One axis for both: the whole scale, whichever line reached its top.
    let axis = whole_axis((0.0, top), SPARK, &figure);
    for chart in [&mut into, &mut out] {
        if chart.axis.is_some() {
            chart.axis = Some(axis.clone());
        }
    }
    Some(Hours {
        into,
        out,
        unit: words.unit("throughput", Some(top)),
        span,
    })
}

/// The column, laid out: its heading and the hour.
pub(crate) struct Column<'a> {
    label: Text,
    unit: Text,
    hours: &'a Hours,
}

impl<'a> Column<'a> {
    pub(crate) fn new(
        painter: &Painter,
        hours: &'a Hours,
        palette: &Palette,
        words: &dyn Words,
    ) -> Self {
        Self {
            label: rows::caps(painter, &words.span_entry(hours.span), palette),
            unit: Text::new(
                painter,
                &hours.unit,
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink_faint,
            ),
            hours,
        }
    }

    /// How far the heading reaches over its baseline and under it.
    fn reach() -> (f32, f32) {
        let (caps, small) = (line_height(size::CAPS), line_height(size::SMALL));
        let label = baseline_in(Face::Semibold, size::CAPS, caps);
        let unit = baseline_in(Face::Body, size::SMALL, small);
        (label.max(unit), (caps - label).max(small - unit))
    }

    /// The line the axis and the mark are drawn on, with its slot, and the
    /// other: what came in, where it has a line; what went out otherwise.
    fn lines(&self) -> ((&HourChart, usize), (&HourChart, usize)) {
        let (into, out) = ((&self.hours.into, INTO), (&self.hours.out, OUT));
        if self.hours.into.runs.is_empty() {
            (out, into)
        } else {
            (into, out)
        }
    }

    /// How tall it comes out.
    pub(crate) fn height(&self) -> f32 {
        let (above, below) = Self::reach();
        above + below + CHART_GAP + chart_height(self.lines().0.0)
    }

    /// Draws it from `x` and `top`, `width` wide.
    #[expect(
        clippy::too_many_arguments,
        reason = "the column, its place and the frame's state"
    )]
    pub(crate) fn show(
        &self,
        ui: &Ui,
        id: Id,
        x: f32,
        top: f32,
        width: f32,
        palette: &Palette,
        state: &mut State,
        words: &dyn Words,
    ) {
        let painter = ui.painter();
        let (above, below) = Self::reach();
        let baseline = top + above;
        self.label.paint_on_baseline(painter, x, baseline);
        self.unit
            .paint_on_baseline(painter, x + width - self.unit.width(), baseline);
        let y = top + above + below + CHART_GAP;
        let ((first, slot), (second, other)) = self.lines();
        let say = |value: f64| said(Some(value), "throughput", words);
        hour_chart::show_with(
            ui,
            Rect::from_min_size(pos2(x, y), vec2(width, hour_chart::HEIGHT)),
            &Spec {
                id: id.with("hour"),
                chart: first,
                frame: SPARK,
                colour: series_of(slot, palette),
                moments: &[],
                say: &say,
            },
            dash_of(slot),
            &[Also {
                chart: second,
                colour: series_of(other, palette),
                dash: dash_of(other),
                say: &say,
            }],
            palette,
            &mut state.focus,
            words,
        );
    }
}
