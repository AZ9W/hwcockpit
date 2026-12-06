// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The one sensor somebody picked, in full (F-050; `page-layout.md`, 2, 7
//! and 8), from the sentence that asks for a pick downwards - the card and its head are the page's.
//!
//! The reading comes in with the frame. The hour behind the sensor is asked
//! for once, when the pick changes ([`Hour`]), because this column is the
//! only thing that draws it; another frame asks for nothing.
//!
//! The body is one padded column - 10 px above, 14 px beside, 12 px
//! below -, 10 px between its blocks: which sensor it is - its name
//! at `size::GLYPH`, its identifier and its road at `size::SMALL` -; the
//! reading of this cycle in the mono face at 28 px with its unit and, where
//! it is stale, its "Stand"; why it is a dash, where it is one; how far it
//! is to be trusted, said out in full where it is not verified (ADR-0043);
//! and the hour - the window it covers and the moment it ends at, the
//! chart, its lowest, highest and mean, and what they are of. The chart is
//! drawn into the column, its caption without an inset of its own.

use egui::{Id, Rect, Ui, pos2};
use hwcockpit_ipc::methods;
use hwcockpit_ipc::{HistoryResult, SensorInfo, SystemInfo, ValueQuality};
use serde_json::Value;

use super::hour::{DetailHour, span_of};
use super::list::Row;
use crate::charts::axis_unit::axis_unit_of;
use crate::charts::chart::Chart;
use crate::charts::history::{Line, min_span};
use crate::charts::slots::{alone_slot, fixed_slots};
use crate::charts::spans::key;
use crate::components::explain;
use crate::components::span_label;
use crate::components::trust_tag::TrustTag;
use crate::components::value_mark::ValueMark;
use crate::look::{Palette, SPACE, size};
use crate::quality::{Mark, last_of, mark_of, mark_why};
use crate::requests::{Answer, Reply, Requests};
use crate::shell::State;
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::words::Words;

/// The hour of the picked sensor, as it was asked for (`hour`, `refused`).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Hour {
    /// The sensor it was asked for; none before a pick.
    pub(crate) id: Option<String>,
    /// The number of the question, which its answer comes back with.
    number: u64,
    /// The service's answer, once it came.
    pub(crate) answer: Option<HistoryResult>,
    /// Nobody answered.
    pub(crate) refused: bool,
}

impl Hour {
    /// Asks for the hour of `id` where it is another sensor than the one
    /// asked for last; a pick picked again asks for nothing.
    pub(crate) fn follow(&mut self, id: Option<&str>, number: &mut u64, requests: &mut Requests) {
        if self.id.as_deref() == id {
            return;
        }
        *number += 1;
        *self = Self {
            id: id.map(str::to_owned),
            number: *number,
            answer: None,
            refused: false,
        };
        if let Some(id) = id {
            requests.ask::<methods::SensorsHistory>(
                &hwcockpit_ipc::HistoryRequest {
                    ids: vec![id.to_owned()],
                    from: None,
                    to: None,
                },
                Reply::SensorHour(self.number),
            );
        }
    }

    /// An answer to one of the questions; one to an earlier pick is
    /// dropped.
    pub(crate) fn answered(&mut self, number: u64, answer: &Answer) {
        if number != self.number || self.id.is_none() {
            return;
        }
        match answer
            .as_ref()
            .ok()
            .and_then(|value: &Value| serde_json::from_value::<HistoryResult>(value.clone()).ok())
        {
            Some(hour) => self.answer = Some(hour),
            // Nobody answered: the panel says that much and nothing more.
            None => self.refused = true,
        }
    }
}

/// What the column is drawn from.
pub(crate) struct Detail<'a> {
    pub(crate) chosen: Option<Row<'a>>,
    pub(crate) values: &'a [Option<f64>],
    pub(crate) qualities: &'a std::collections::BTreeMap<usize, ValueQuality>,
    /// Whether a frame has come at all.
    pub(crate) framed: bool,
    pub(crate) info: Option<&'a SystemInfo>,
    pub(crate) hour: &'a Hour,
    /// The moment of the page, by the window's clock, in milliseconds.
    pub(crate) now: u64,
    /// The setting `history_minutes`, where the configuration has been
    /// read: how far back the chart's label may reach (ADR-0293).
    pub(crate) kept: Option<u32>,
}

/// Why the picked sensor's reading is a dash, where it is one (`absent`):
/// no frame at all, or the frame's own reason, or listed and not reported.
fn absent(detail: &Detail<'_>, at: usize, words: &dyn Words) -> Option<String> {
    if !detail.framed {
        return Some(words.sensor_no_frame().to_owned());
    }
    let value = detail.values.get(at).copied().flatten();
    if value.is_some() {
        return None;
    }
    let quality = detail.qualities.get(&at);
    Some(match mark_of(value, quality, false) {
        Some(mark @ (Mark::Stale(_) | Mark::Missing(_) | Mark::Invalid)) => {
            mark_why(mark, detail.now, words)
        }
        None => words.sensor_no_reading().to_owned(),
    })
}

/// Where the drawn readings begin, while the service holds less than the
/// span of them; nothing where it holds the span less a minute
/// (decided on 2026-10-24 for the hour, ADR-0293 for any span).
fn since(hour: &DetailHour, span_ms: u64) -> Option<u64> {
    let (first, end) = (hour.begins?, hour.end?);
    (end.saturating_sub(first) < span_ms.saturating_sub(60_000)).then_some(first)
}

/// Draws the column from `top`, across `left` to `left + width`, inside
/// the card's `clip`; says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the column's blocks from top to foot, and the frame's state"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    clip: Rect,
    detail: &Detail<'_>,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let Some(chosen) = detail.chosen else {
        // The sentence that asks for a pick, padded all round.
        let pad = SPACE[5];
        let line = line_height(size::BODY);
        let lines = wrapped(
            painter,
            words.sensor_pick(),
            Face::Body,
            size::BODY,
            palette.ink_faint,
            width - 2.0 * pad,
            0.0,
        );
        let mut y = top + pad;
        for text in &lines {
            text.paint_in_line(painter, pos2(left + pad, y), line);
            y += line;
        }
        return y + pad - top;
    };
    let sensor: &SensorInfo = chosen.sensor;
    let kind = sensor.kind.as_str();
    let x = left + SPACE[6];
    let inner = width - 2.0 * SPACE[6];
    let mut y = top + SPACE[4];
    let gap = SPACE[4];

    // Which sensor this is: its name, its identifier, its road.
    let glyph_line = line_height(size::GLYPH);
    let small = line_height(size::SMALL);
    Text::new(
        painter,
        &sensor.name,
        Face::Body,
        size::GLYPH,
        0.0,
        palette.ink,
    )
    .paint_in_line(painter, pos2(x, y), glyph_line);
    y += glyph_line + SPACE[0];
    Text::new(
        painter,
        &sensor.id,
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink,
    )
    .paint_in_line(painter, pos2(x, y), small);
    y += small + SPACE[0];
    Text::new(
        painter,
        words.sensor_source(&sensor.id),
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    )
    .paint_in_line(painter, pos2(x, y), small);
    y += small + gap;

    // The reading of this cycle, set large, on one baseline with its unit
    // and its "Stand", 5 px apart.
    let value = detail.values.get(chosen.at).copied().flatten();
    let quality = detail.qualities.get(&chosen.at);
    let shown = value.or_else(|| last_of(quality));
    let big_line = (28.0_f32 * 1.1 * 64.0).floor() / 64.0;
    let big_above = baseline_in(Face::Mono, 28.0, big_line);
    let body = line_height(size::BODY);
    let unit_above = baseline_in(Face::Body, size::BODY, body);
    let mark = ValueMark::new(
        painter, value, quality, false, detail.now, false, palette, words,
    );
    let above = big_above
        .max(unit_above)
        .max(mark.as_ref().map_or(0.0, ValueMark::baseline));
    let below = (big_line - big_above).max(body - unit_above).max(
        mark.as_ref()
            .map_or(0.0, |mark| mark.height() - mark.baseline()),
    );
    let baseline = y + above;
    let figure = Text::new(
        painter,
        &words.reading(shown, kind),
        Face::Mono,
        28.0,
        0.0,
        palette.ink,
    );
    figure.paint_on_baseline(painter, x, baseline);
    let mut after = x + figure.width() + 5.0;
    let said = words.unit(kind, shown);
    if !said.is_empty() {
        let unit = Text::new(
            painter,
            &said,
            Face::Body,
            size::BODY,
            0.0,
            palette.ink_faint,
        );
        unit.paint_on_baseline(painter, after, baseline);
        after += unit.width() + 5.0;
    }
    if let Some(mark) = &mark {
        mark.show(
            ui,
            id.with("mark"),
            pos2(after, baseline - mark.baseline()),
            palette,
            state,
        );
    }
    y += above + below + gap;

    // A dash with its reason (ADR-0026).
    if let Some(why) = absent(detail, chosen.at, words) {
        y += paragraph(painter, &why, x, y, inner, palette.ink_faint) + gap;
    }

    // How far the reading is to be trusted, said out in full (ADR-0043).
    if let Some(trust) = TrustTag::new(
        painter,
        sensor.trust.as_deref(),
        false,
        None,
        palette,
        words,
    ) {
        trust.show(ui, id.with("trust"), pos2(x, y), palette, state);
        y += trust.height() + SPACE[1];
        let warns = sensor.trust.as_deref() == Some("contradicted");
        y += paragraph(
            painter,
            words.trust_why(sensor.trust.as_deref()),
            x,
            y,
            inner,
            if warns {
                palette.warn
            } else {
                palette.ink_faint
            },
        ) + SPACE[1];
        y += paragraph(painter, words.trust_help(), x, y, inner, palette.ink_faint) + gap;
    }

    // The span chosen at the chart's label, kept under `sensors/detail`;
    // the hour where nobody chose (ADR-0293).
    let span = state.spans.shown(key::SENSOR, detail.kept);
    let span_ms = u64::from(span) * 60_000;
    let hour = span_of(detail.hour.answer.as_ref(), Some(&sensor.id), span_ms);
    let waiting = if detail.hour.refused {
        Some(words.sensor_hour_failed())
    } else if detail.hour.answer.is_none() {
        Some(words.loading())
    } else if hour.stats.is_none() {
        Some(words.sensor_hour_empty())
    } else {
        None
    };
    if let Some(said) = waiting {
        let line = line_height(size::BODY);
        let lines = wrapped(
            painter,
            said,
            Face::Body,
            size::BODY,
            palette.ink_faint,
            inner,
            0.0,
        );
        for text in &lines {
            text.paint_in_line(painter, pos2(x, y), line);
            y += line;
        }
        return y + SPACE[5] - top;
    }
    let Some(figures) = hour.stats else {
        return y - gap + SPACE[5] - top;
    };

    // The window the picture covers, and the moment it ends at.
    let begins = since(&hour, span_ms);
    let window = begins.map_or_else(
        || words.chart_window(span),
        |at| words.sensor_hour_since(at),
    );
    let locale = *speech.locale();
    let axis = axis_unit_of(
        &locale,
        kind,
        figures
            .high
            .abs()
            .max(figures.low.abs())
            .max(min_span(kind)),
    );
    let when = Text::new(
        painter,
        &window.to_uppercase(),
        Face::Body,
        size::SMALL,
        0.06 * size::SMALL,
        palette.ink_faint,
    );
    let mut pieces = vec![when];
    if axis.named != words.unit(kind, None) {
        pieces.push(Text::new(
            painter,
            &axis.named,
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        ));
    }
    if let Some(end) = hour.end {
        pieces.push(Text::new(
            painter,
            &words.sensor_hour_end(end),
            Face::Mono,
            size::SMALL,
            0.0,
            palette.ink_faint,
        ));
    }
    // On one baseline, 8 px apart: the words in their
    // line boxes, and the mark, 1.15 em of the row's 14 px, standing on the
    // baseline as a box without a baseline of its own does.
    let mark = explain::glyph(size::BODY);
    let (body_above, body_below) = super::cells::reach(Face::Body, size::SMALL);
    let (mono_above, mono_below) = super::cells::reach(Face::Mono, size::SMALL);
    let mut above = body_above.max(mono_above);
    if hour.end.is_some() {
        above = above.max(mark);
    }
    // The row as high as the span's label at its far end, its words on the
    // label's middle.
    let row = above + body_below.max(mono_below);
    let over = span_label::height().max(row);
    span_label::show_for(
        ui,
        id.with("span"),
        key::SENSOR,
        &sensor.name,
        x + inner,
        y + over / 2.0,
        detail.kept,
        palette,
        state,
        words,
    );
    let row_baseline = y + (over - row) / 2.0 + above;
    let mut at = x;
    for text in &pieces {
        text.paint_on_baseline(painter, at, row_baseline);
        at += text.width() + SPACE[3];
    }
    if hour.end.is_some() {
        explain::show(
            ui,
            id.with("age"),
            pos2(at, row_baseline - mark),
            size::BODY,
            &explain::Says::about(words, words.sensor_hour_age_why(), &window),
            palette,
            &mut state.focus,
        );
    }
    y += over + gap;

    // The chart: the readings and the minutes before them, as the other
    // charts of the window draw them.
    let fixed = fixed_slots(detail.info);
    let lines = [Line {
        id: sensor.id.clone(),
        name: sensor.name.clone(),
        slot: alone_slot(Some(&sensor.id), &fixed),
        uncoloured: false,
    }];
    let chart = Chart {
        id: id.with("chart"),
        lines: &lines,
        span: min_span(kind),
        samples: &hour.samples,
        coarse: Some(&hour.minutes),
        kind,
        marks: &[],
        moments: None,
        axis_reaches_marks: false,
        range: None,
        base: None,
        unit_size: axis.per,
        foot: (0.0, gap, 0.0),
    };
    let shown = chart.show(
        ui,
        pos2(x, y),
        inner,
        clip,
        palette,
        &mut state.focus,
        words,
    );
    y += shown.height + gap;

    // The three numbers of the hour, a field each of at most 120 px.
    let field = ((inner - 2.0 * SPACE[3]) / 3.0).clamp(0.0, 120.0);
    let caps = line_height(size::CAPS);
    let glyph = line_height(size::GLYPH);
    for (index, (label, value)) in [
        (words.sensor_lowest(), figures.low),
        (words.sensor_highest(), figures.high),
        (words.sensor_mean(), figures.mean),
    ]
    .into_iter()
    .enumerate()
    {
        #[expect(clippy::cast_precision_loss, reason = "three fields")]
        let fx = x + index as f32 * (field + SPACE[3]);
        Text::new(
            painter,
            &label.to_uppercase(),
            Face::Semibold,
            size::CAPS,
            0.08 * size::CAPS,
            palette.ink_faint,
        )
        .paint_in_line(painter, pos2(fx, y), caps);
        let number = Text::new(
            painter,
            &words.reading(Some(value), kind),
            Face::Mono,
            size::GLYPH,
            0.0,
            palette.ink,
        );
        let base = y + caps + 1.0 + baseline_in(Face::Mono, size::GLYPH, glyph);
        number.paint_on_baseline(painter, fx, base);
        let unit = words.unit(kind, Some(value));
        if !unit.is_empty() {
            let blank = Text::new(painter, "0", Face::Mono, size::GLYPH, 0.0, palette.ink).width();
            Text::new(
                painter,
                &unit,
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink_faint,
            )
            .paint_on_baseline(painter, fx + number.width() + blank, base);
        }
    }
    y += caps + 1.0 + glyph + gap;

    let note = begins.map_or_else(
        || words.sensor_over_hour().to_owned(),
        |at| words.sensor_over_since(at),
    );
    y += paragraph(painter, &note, x, y, inner, palette.ink_faint);
    y + SPACE[5] - top
}

/// A sentence at `size::SMALL`, broken into lines of `width`; says how
/// tall it came out.
fn paragraph(
    painter: &egui::Painter,
    text: &str,
    x: f32,
    top: f32,
    width: f32,
    ink: egui::Color32,
) -> f32 {
    let line = line_height(size::SMALL);
    let lines = wrapped(painter, text, Face::Body, size::SMALL, ink, width, 0.0);
    let mut y = top;
    for text in &lines {
        text.paint_in_line(painter, pos2(x, y), line);
        y += line;
    }
    y - top
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_pick_asks_for_its_hour_once_and_takes_only_its_own_answer() {
        let mut hour = Hour::default();
        let mut number = 0;
        let mut requests = Requests::default();
        hour.follow(Some("cpu/0/temp/package"), &mut number, &mut requests);
        let asked = requests.take();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].method, "sensors.history");
        assert_eq!(asked[0].params, json!({ "ids": ["cpu/0/temp/package"] }));
        // The same pick again asks for nothing.
        hour.follow(Some("cpu/0/temp/package"), &mut number, &mut requests);
        assert_eq!(requests.take(), []);
        // An answer to an earlier pick is dropped.
        let first = asked[0].reply;
        hour.follow(Some("lpc/nct6779d/temp/1"), &mut number, &mut requests);
        let Reply::SensorHour(old) = first else {
            panic!("the hour's reply");
        };
        hour.answered(old, &Ok(json!({ "t": [1000], "series": [] })));
        assert_eq!(hour.answer, None);
        let Reply::SensorHour(new) = requests.take()[0].reply else {
            panic!("the hour's reply");
        };
        hour.answered(
            new,
            &Err(crate::bridge::Failure::of(
                crate::bridge::FailureCode::Timeout,
            )),
        );
        assert!(hour.refused);
    }

    /// The sentences the page's two marks open in their sheets - why the
    /// hour stands still, what hiding does - are in both catalogues.
    #[test]
    fn the_marks_sentences_are_in_both_catalogues() {
        for language in ["de", "en"] {
            let speech = crate::words::Speech::new(crate::words::locale::Locale::restore(
                Some(language),
                None,
                "de-DE",
            ));
            assert!(speech.sensor_hour_age_why().ends_with('.'));
            assert!(speech.sensors_hidden_why().ends_with('.'));
        }
    }
}
