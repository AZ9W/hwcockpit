// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Everything the service has about an interface, in rows: the six
//! readings and the
//! two things it says of itself, each direction on a line of its own, and
//! on a connected wireless card the signal with its hour, the channel and
//! the standard after the medium (ADR-0157). It repeats what the card draws
//! elsewhere, deliberately: those answer at a glance, this is where the
//! number is read off (`page-layout.md`, 5).
//!
//! The rows flow into columns as every list of rows does
//! (`components/field.rs`).

use egui::{Id, Painter, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::NetworkInfo;

use super::parts::{self, Sub};
use super::reckoning::{Radio, Seen};
use crate::charts::hour_chart::{self, Spec};
use crate::charts::hourchart::HourChart;
use crate::components::{field, hint};
use crate::look::{Palette, SPACE, size};
use crate::pages::overview::figures::said;
use crate::pages::overview::processor::chart_height;
use crate::processor::SPARK;
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// The column's padding (10 px above, 14 px beside,
/// 12 px below) and the gap under its heading (8 px).
pub(super) const PAD_TOP: f32 = SPACE[4];
pub(super) const PAD_SIDE: f32 = SPACE[6];
pub(super) const PAD_BOTTOM: f32 = SPACE[5];
const GAP: f32 = SPACE[3];

/// The room over the signal's hour (6 px), after the pixel between the
/// lines of a stacked value.
const HOUR_ABOVE: f32 = 1.0 + SPACE[2];

/// What a row says.
enum Value<'a> {
    /// One direction each way (`ways`): its name and its figure.
    Ways(String, String),
    /// One figure, with a sentence behind it where it has one (`plain`).
    Plain(String, Option<&'static str>),
    /// The signal, with its hour under it where the hour has a line.
    Signal(String, &'a HourChart),
    /// Why there is no standard: a sentence, not a reading.
    Withheld(&'a str),
}

/// The rows of a card, in their order.
fn rows_of<'a>(
    link: &NetworkInfo,
    seen: &Seen,
    air: Option<&'a Radio>,
    words: &dyn Words,
) -> Vec<(&'static str, Value<'a>)> {
    let ways = |into: Option<f64>, out: Option<f64>, kind: &str| {
        Value::Ways(said(into, kind, words), said(out, kind, words))
    };
    let mut rows = vec![
        (
            words.network_throughput(),
            ways(seen.into, seen.out, "throughput"),
        ),
        (
            words.network_load(),
            ways(seen.load_in, seen.load_out, "load"),
        ),
        (
            words.network_transferred(),
            ways(seen.data_in, seen.data_out, "data"),
        ),
        (
            words.network_link(),
            Value::Ways(
                words.network_speed(link.link_in),
                words.network_speed(link.link_out),
            ),
        ),
        (
            words.network_medium(),
            Value::Plain(words.medium_name(&link.medium).to_owned(), None),
        ),
    ];
    if let Some(air) = air {
        rows.push((
            words.network_signal(),
            Value::Signal(said(air.signal, "signal", words), &air.chart),
        ));
        rows.push((
            words.network_channel(),
            Value::Plain(air.channel.clone(), Some(words.network_channel_why())),
        ));
        rows.push((
            words.network_standard(),
            if air.standard.withheld {
                Value::Withheld(&air.standard.text)
            } else {
                Value::Plain(air.standard.text.clone(), None)
            },
        ));
    }
    rows
}

/// A way's two parts on one baseline, the figure against the right edge,
/// and how far the row reaches over and under the baseline.
fn way_texts(
    painter: &Painter,
    name: &str,
    figure: &str,
    palette: &Palette,
) -> (Text, Text, f32, f32) {
    let name = Text::new(painter, name, Face::Body, size::NOTE, 0.0, palette.ink_dim);
    let figure = Text::new(painter, figure, Face::Mono, size::BODY, 0.0, palette.ink);
    let (small, line) = (line_height(size::NOTE), line_height(size::BODY));
    let above = name.baseline_in(small).max(figure.baseline_in(line));
    let below = (small - name.baseline_in(small)).max(line - figure.baseline_in(line));
    (name, figure, above, below)
}

/// The lines of a reason, at `size::TEXT`.
fn withheld_lines(painter: &Painter, said: &str, width: f32, palette: &Palette) -> Vec<Text> {
    wrapped(
        painter,
        said,
        Face::Body,
        size::TEXT,
        palette.ink_faint,
        width,
        0.0,
    )
}

/// How tall a row's value comes out at `width`.
fn value_height(painter: &Painter, value: &Value<'_>, width: f32, palette: &Palette) -> f32 {
    let line = line_height(size::BODY);
    match value {
        Value::Ways(into, out) => {
            let (_, _, above, below) = way_texts(painter, "", into, palette);
            let (_, _, more, less) = way_texts(painter, "", out, palette);
            above + below + 1.0 + more + less
        }
        Value::Plain(_, says) => line + if says.is_some() { 1.0 } else { 0.0 },
        Value::Signal(_, chart) => {
            line + if chart.runs.is_empty() {
                0.0
            } else {
                HOUR_ABOVE + chart_height(chart)
            }
        }
        Value::Withheld(said) => {
            #[expect(clippy::cast_precision_loss, reason = "a line or two")]
            let lines = withheld_lines(painter, said, width, palette).len() as f32;
            lines * line_height(size::TEXT)
        }
    }
}

fn heading(words: &dyn Words) -> Sub<'_> {
    Sub {
        words: words.network_all(),
        ..Sub::default()
    }
}

/// Draws the column from `left` and `top`, `width` wide; says how tall it
/// came out, its padding included.
#[expect(
    clippy::too_many_arguments,
    reason = "the column's place, what it draws and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    link: &NetworkInfo,
    seen: &Seen,
    air: Option<&Radio>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let x = left + PAD_SIDE;
    let inner = width - 2.0 * PAD_SIDE;
    let mut y = top + PAD_TOP;
    y += parts::sub(
        ui,
        id.with("sub"),
        x,
        x + inner,
        y,
        &heading(words),
        palette,
        state,
    );
    y += GAP;
    let rows = rows_of(link, seen, air, words);
    let (_, wide) = field::columns(inner, rows.len());
    let values: Vec<f32> = rows
        .iter()
        .map(|(_, value)| value_height(&painter, value, wide, palette))
        .collect();
    let laid = field::lay(x, y, inner, &values);
    let labels: Vec<&str> = rows.iter().map(|(label, _)| *label).collect();
    field::paint(ui, &laid, &labels, palette);
    let body = line_height(size::BODY);
    for (index, ((_, value), at)) in rows.iter().zip(&laid.values).enumerate() {
        let id = id.with(("row", index));
        match value {
            Value::Ways(into, out) => {
                let mut top = at.y;
                for (name, figure) in [(words.network_in(), into), (words.network_out(), out)] {
                    let (name, figure, above, below) = way_texts(&painter, name, figure, palette);
                    name.paint_on_baseline(&painter, at.x, top + above);
                    figure.paint_on_baseline(
                        &painter,
                        at.x + laid.wide - figure.width(),
                        top + above,
                    );
                    top += above + below + 1.0;
                }
            }
            Value::Plain(figure, says) => {
                let text = Text::new(&painter, figure, Face::Mono, size::BODY, 0.0, palette.ink);
                hint::show(
                    ui,
                    id,
                    &text,
                    at.x,
                    at.y + text.baseline_in(body),
                    body,
                    *says,
                    palette,
                    state,
                );
            }
            Value::Signal(figure, chart) => {
                Text::new(&painter, figure, Face::Mono, size::BODY, 0.0, palette.ink)
                    .paint_in_line(&painter, *at, body);
                if !chart.runs.is_empty() {
                    let say = |value: f64| said(Some(value), "signal", words);
                    hour_chart::show(
                        ui,
                        Rect::from_min_size(
                            pos2(at.x, at.y + body + HOUR_ABOVE),
                            vec2(laid.wide, hour_chart::HEIGHT),
                        ),
                        &Spec {
                            id: id.with("hour"),
                            chart,
                            frame: SPARK,
                            // The fourth colour: the first and the second are
                            // the two directions on this card.
                            colour: palette.series[3],
                            moments: &[],
                            say: &say,
                        },
                        palette,
                        &mut state.focus,
                        words,
                    );
                }
            }
            Value::Withheld(said) => {
                let lines = withheld_lines(&painter, said, laid.wide, palette);
                parts::paint_lines(&painter, &lines, at.x, at.y, line_height(size::TEXT));
            }
        }
    }
    y + laid.height + PAD_BOTTOM - top
}
