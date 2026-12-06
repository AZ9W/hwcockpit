// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The processor's card.
//!
//! Its head leads to the processor's page with the processor's brand at the
//! far end; under it the temperature as the card's big reading (ADR-0020);
//! then the body - the hour behind that figure as a small chart, the band of
//! the cores where the service reads them and the processor reports a limit
//! to draw them against (ADR-0150), and a row of small readings: the
//! package's power where it is read, the warmest core and the spread down to
//! the coldest, or the same two of the chiplets on AMD (ADR-0045).
//!
//! **The band**: one lane per core in the processor's order, 60 px
//! high and 2 px apart, each a bar on the sunken field as high as
//! its core stands between [`cores::CORE_FLOOR`] and the ceiling, in
//! `SERIES[0]`, the accent for the warmest and amber at or past the
//! throttling point; the core's number turned at its foot where the lane is
//! 8 px wide or more, in the ink of what it stands on ([`lane_number`]).
//! Over the lanes the rule it is read against: a faint line every ten
//! degrees, the ceiling in amber at the top edge, the throttling point in
//! `ink_dim`, and their numbers at the far end in a veil. Each lane's
//! reading and the throttling point's are tips (`Tips::show_value`).

use egui::epaint::TextShape;
use egui::{Color32, CornerRadius, Id, Painter, Rect, Ui, pos2, vec2};

use crate::charts::hour_chart::{self, Spec};
use crate::charts::hourchart::HourChart;
use crate::charts::slots::PROCESSOR_SLOT;
use crate::components::clipped::Clipped;
use crate::look::{self, Palette, size};
use crate::quality::last_of;
use crate::shell::route::Page;
use crate::shell::snapped;
use crate::shell::text::{Face, Text};
use crate::words::Words;

use super::cores::{self, CoreMark, Cores, Tone};
use super::figures::said;
use super::head::{self, Head};
use super::hero::{self, Hero};
use super::hours;
use super::metric::Metric;
use super::metrics::{self, Flow};
use super::{Cx, Overview, panel};

/// The band's height.
const BAND: f32 = 60.0;

/// The type of a lane's number and of the rule's (9 px).
pub(crate) const TINY: f32 = 9.0;

/// The rule's faint lines, an overlay over the bars: thin ink over a dark
/// ground, thin dark over a light one.
pub(crate) const RULE_DARK: Color32 = Color32::from_rgba_unmultiplied_const(221, 228, 234, 41);
pub(crate) const RULE_LIGHT: Color32 = Color32::from_rgba_unmultiplied_const(18, 24, 31, 26);

/// The veil behind the rule's numbers.
pub(crate) const VEIL_DARK: Color32 = Color32::from_rgba_unmultiplied_const(9, 11, 14, 199);
pub(crate) const VEIL_LIGHT: Color32 = Color32::from_rgba_unmultiplied_const(238, 241, 245, 217);

/// The body's padding: 10 px above, 12 px beside and below, and
/// 8 px between its parts.
const BODY_TOP: f32 = look::SPACE[4];
const BODY_SIDE: f32 = look::SPACE[5];
const BODY_GAP: f32 = look::SPACE[3];

/// The line of a rail over a block, 1.3 times its size.
pub(crate) fn rail_line() -> f32 {
    (size::SMALL * 1.3 * 64.0).floor() / 64.0
}

/// Whether the card is drawn at all: while the service can read the
/// processor's temperature (ADR-0020).
pub(crate) fn shown(cx: &Cx<'_>) -> bool {
    cx.model
        .info
        .as_ref()
        .is_some_and(|info| info.processor.is_some())
}

/// What the card draws, worked out from the model.
struct Facts {
    brand: String,
    temperature: Option<f64>,
    temperature_quality: Option<hwcockpit_ipc::ValueQuality>,
    chart: HourChart,
    cores: Cores,
    ceiling: Option<f64>,
    throttle: Option<f64>,
    scale: Vec<CoreMark>,
    /// The small readings: name, figure, quality.
    readings: Vec<(String, String, Option<hwcockpit_ipc::ValueQuality>)>,
}

impl Facts {
    fn of(cx: &Cx<'_>, words: &dyn Words) -> Option<Self> {
        let processor = cx.model.info.as_ref()?.processor.as_ref()?;
        let look = &cx.look;
        let ceiling = cores::core_ceiling_of(Some(processor));
        let throttle = cores::core_throttle_of(Some(processor));
        let cores = cores::cores_of(Some(processor), look, ceiling);
        let chiplets = cores::chiplets_of(Some(processor), look);
        let hour = cx
            .model
            .record
            .readings(&processor.sensor)
            .spanned(cx.small_span());
        let values = hour.values();
        let chart = hours::hour_of(
            words.cpu_temperature(),
            "temperature",
            hour.hour(&values),
            words,
        );
        let mut readings = Vec::new();
        if let Some(power) = &processor.power {
            let quality = look.quality(Some(power)).cloned();
            let value = look.now(Some(power)).or_else(|| last_of(quality.as_ref()));
            readings.push((
                words.cpu_power().to_owned(),
                said(value, "power", words),
                quality,
            ));
        }
        if !cores.lanes.is_empty() {
            readings.push((
                words.cpu_peak().to_owned(),
                said(cores.peak, "temperature", words),
                None,
            ));
            // A difference between two temperatures, so kelvin; a dash
            // while only one core has answered.
            readings.push((
                words.cpu_spread().to_owned(),
                cores.spread.map_or_else(
                    || words.reading(None, "temperature"),
                    |spread| words.spread(spread),
                ),
                None,
            ));
        }
        if chiplets.count > 0 {
            readings.push((
                words.chiplet_peak().to_owned(),
                said(chiplets.peak, "temperature", words),
                None,
            ));
            readings.push((
                words.chiplet_spread().to_owned(),
                chiplets.spread.map_or_else(
                    || words.reading(None, "temperature"),
                    |spread| words.spread(spread),
                ),
                None,
            ));
        }
        Some(Self {
            brand: processor.brand.clone(),
            temperature: look.now(Some(&processor.sensor)),
            temperature_quality: look.quality(Some(&processor.sensor)).cloned(),
            chart,
            scale: cores::core_scale_of(ceiling, throttle),
            cores,
            ceiling,
            throttle,
            readings,
        })
    }

    /// Whether the band is drawn: cores, and a ceiling to draw them against.
    fn banded(&self) -> bool {
        !self.cores.lanes.is_empty() && self.ceiling.is_some()
    }

    /// The scale beside the band's name.
    fn band_said(&self, words: &dyn Words) -> String {
        let ceiling = self.ceiling.unwrap_or(cores::CORE_FLOOR);
        match self.throttle {
            None => words.core_band(cores::CORE_FLOOR, ceiling),
            Some(mark) => words.core_band_marked(cores::CORE_FLOOR, ceiling, mark),
        }
    }

    fn metrics(&self) -> Vec<Metric<'_>> {
        self.readings
            .iter()
            .map(|(name, value, quality)| Metric {
                name,
                value,
                note: None,
                quality: quality.as_ref(),
            })
            .collect()
    }

    /// Abreast only where the band stands above them.
    fn flow(&self) -> Flow {
        if self.cores.lanes.is_empty() {
            Flow::Fit
        } else {
            Flow::Abreast
        }
    }

    fn head<'a>(&'a self, words: &'a dyn Words) -> Head<'a> {
        Head {
            name: words.processor(),
            glyph: Some(Page::Processor.glyph()),
            page: Some(Page::Processor),
            aside: Some(&self.brand),
            ..Head::default()
        }
    }

    fn hero<'a>(&'a self, words: &'a dyn Words) -> Hero<'a> {
        Hero {
            name: words.cpu_temperature(),
            value: self.temperature,
            kind: "temperature",
            quality: self.temperature_quality.as_ref(),
            ..Hero::default()
        }
    }
}

/// How tall the small hour comes out: nothing for an hour without a line,
/// which puts no box in the column.
pub(crate) fn chart_height(chart: &HourChart) -> f32 {
    if chart.runs.is_empty() {
        0.0
    } else {
        hour_chart::HEIGHT + look::SPACE[1] + (size::CAPS * 1.2 * 64.0).floor() / 64.0
    }
}

/// How tall the body comes out at a width inside the card's frame.
fn body_height(
    painter: &Painter,
    inner: f32,
    facts: &Facts,
    cx: &Cx<'_>,
    words: &dyn Words,
) -> f32 {
    let width = inner - 2.0 * BODY_SIDE;
    let mut parts = Vec::new();
    let chart = chart_height(&facts.chart);
    if chart > 0.0 {
        parts.push(chart);
    }
    if facts.banded() {
        parts.push(rail_line() + 3.0 + BAND);
    }
    let metrics = facts.metrics();
    if !metrics.is_empty() {
        parts.push(metrics::height(
            painter,
            width,
            &metrics,
            facts.flow(),
            cx.now,
            &cx.palette,
            words,
        ));
    }
    #[expect(clippy::cast_precision_loss, reason = "three parts at the most")]
    let gaps = parts.len().saturating_sub(1) as f32 * BODY_GAP;
    BODY_TOP + parts.iter().sum::<f32>() + gaps + BODY_SIDE
}

/// How tall the card comes out at `width`, its frame included.
pub(crate) fn height(ui: &Ui, width: f32, cx: &Cx<'_>, _overview: &Overview) -> f32 {
    let speech = cx.words();
    let words: &dyn Words = &*speech;
    let Some(facts) = Facts::of(cx, words) else {
        return 0.0;
    };
    let painter = ui.painter();
    let inner = width - 2.0;
    2.0 + head::height(painter, inner, &facts.head(words), &cx.palette)
        + hero::height(painter, &facts.hero(words), cx.now, &cx.palette, words)
        + body_height(painter, inner, &facts, cx, words)
}

/// Draws the card in `rect`, which may be taller than it needs: its row's
/// height.
pub(crate) fn show(ui: &Ui, rect: Rect, cx: &mut Cx<'_>, _overview: &mut Overview) {
    let speech = cx.words();
    let words: &dyn Words = &*speech;
    let Some(facts) = Facts::of(cx, words) else {
        return;
    };
    let palette = cx.palette;
    let id = Id::NULL.with("overview-cpu");
    let inner = panel(ui, rect, &palette);
    let placed = head::show(ui, id, inner, &facts.head(words), &palette, cx.state);
    let mut y = inner.min.y + placed.height;
    y += hero::show(
        ui,
        id.with("hero"),
        Rect::from_min_max(pos2(inner.min.x, y), inner.max),
        &facts.hero(words),
        cx.now,
        &palette,
        words,
        cx.state,
    );
    let left = inner.min.x + BODY_SIDE;
    let width = inner.width() - 2.0 * BODY_SIDE;
    y += BODY_TOP;
    let mut first = true;
    let mut gap = |y: &mut f32| {
        if !first {
            *y += BODY_GAP;
        }
        first = false;
    };
    if !facts.chart.runs.is_empty() {
        gap(&mut y);
        let say = |value: f64| said(Some(value), "temperature", words);
        y += hour_chart::show(
            ui,
            Rect::from_min_size(pos2(left, y), vec2(width, hour_chart::HEIGHT)),
            &Spec {
                id: id.with("hour"),
                chart: &facts.chart,
                frame: hours::SPARK,
                colour: palette.series[PROCESSOR_SLOT - 1],
                moments: &[],
                say: &say,
            },
            &palette,
            &mut cx.state.focus,
            words,
        );
    }
    if facts.banded() {
        gap(&mut y);
        y = band(ui, id, left, y, width, &facts, &palette, words, cx);
    }
    let metrics = facts.metrics();
    if !metrics.is_empty() {
        gap(&mut y);
        metrics::show(
            ui,
            id.with("metrics"),
            Rect::from_min_size(pos2(left, y), vec2(width, 0.0)),
            &metrics,
            facts.flow(),
            cx.now,
            &palette,
            words,
            cx.state,
        );
    }
}

/// The rail and the band of the cores; says where it ends.
#[expect(
    clippy::too_many_arguments,
    reason = "the band's place, what it draws and the frame's state"
)]
fn band(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    facts: &Facts,
    palette: &Palette,
    words: &dyn Words,
    cx: &mut Cx<'_>,
) -> f32 {
    let painter = ui.painter();
    let line = rail_line();
    let name = hero::caps(painter, words.cpu_cores(), palette);
    let baseline = top + name.baseline_in(line);
    name.paint_on_baseline(painter, left, baseline);
    let aside_x = left + name.width() + look::SPACE[3];
    let aside = Clipped::new(
        painter,
        &facts.band_said(words),
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
        (left + width - aside_x).max(0.0),
    );
    aside.show(
        ui,
        id.with("band-aside"),
        aside_x,
        baseline,
        line,
        palette,
        cx.state,
    );
    let band = Rect::from_min_size(pos2(left, top + line + 3.0), vec2(width, BAND));
    lanes(ui, band, &facts.cores, palette);
    rule(ui, band, &facts.scale, palette);
    readings(ui, id, band, facts, palette, words, cx);
    band.max.y
}

/// The reading of each lane and of the throttling point's line, as tips
/// (`Tips::show_value`): open at once under the pointer, no stop for Tab.
fn readings(
    ui: &Ui,
    id: Id,
    band: Rect,
    facts: &Facts,
    palette: &Palette,
    words: &dyn Words,
    cx: &mut Cx<'_>,
) {
    let count = facts.cores.lanes.len().max(1);
    let gap = look::SPACE[0];
    #[expect(clippy::cast_precision_loss, reason = "a few dozen cores")]
    let each = (band.width() - gap * (count - 1) as f32) / count as f32;
    for (at, lane) in facts.cores.lanes.iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "a few dozen cores")]
        let x = band.min.x + at as f32 * (each + gap);
        let rect = Rect::from_min_size(pos2(x, band.min.y), vec2(each, BAND));
        let response = ui.interact(rect, id.with(("lane", at)), egui::Sense::hover());
        let says = format!("{}: {}", lane.name, said(lane.value, "temperature", words));
        cx.state.tips.show_value(ui, &response, &says, palette);
    }
    if let Some(mark) = facts.scale.iter().find(|mark| mark.throttle) {
        #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
        let bottom = band.max.y - BAND * (mark.share / 100.0) as f32;
        let reach = Rect::from_min_max(
            pos2(band.min.x, bottom - 4.0),
            pos2(band.max.x, bottom + 3.0),
        );
        let response = ui.interact(reach, id.with("throttle"), egui::Sense::hover());
        let says = format!("{} {}", words.throttle_point(), words.celsius(mark.value));
        cx.state.tips.show_value(ui, &response, &says, palette);
    }
}

/// One lane per core, each with its bar and its number.
fn lanes(ui: &Ui, band: Rect, cores: &Cores, palette: &Palette) {
    let painter = ui.painter();
    let count = cores.lanes.len().max(1);
    let gap = look::SPACE[0];
    #[expect(clippy::cast_precision_loss, reason = "a few dozen cores")]
    let each = (band.width() - gap * (count - 1) as f32) / count as f32;
    for (at, lane) in cores.lanes.iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "a few dozen cores")]
        let x = band.min.x + at as f32 * (each + gap);
        let field = snapped(
            ui,
            Rect::from_min_size(pos2(x, band.min.y), vec2(each, BAND)),
        );
        painter.rect_filled(field, CornerRadius::same(2), palette.bg_sunken);
        let Some(height) = lane.height else {
            continue;
        };
        #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
        let tall = BAND * (height / 100.0) as f32;
        let bar = snapped(
            ui,
            Rect::from_min_max(pos2(x, band.max.y - tall), pos2(x + each, band.max.y)),
        );
        // The warmest core and a hot one in `Highlight` in a contrast
        // theme.
        let colour = match lane.tone {
            Some(Tone::Hot) => palette.mark(palette.warn),
            Some(Tone::Top) => palette.mark(palette.accent),
            None => palette.series[0],
        };
        painter.rect_filled(bar, CornerRadius::same(2), colour);
        // The number, where the lane has room for a line of 9 px.
        if each >= 8.0 {
            let lane_box = Rect::from_min_size(pos2(x, band.min.y), vec2(each, BAND));
            lane_number(painter, lane.number, lane_box, (bar, colour), palette);
        }
    }
}

/// A lane's number, turned to read upwards from the lane's foot, 3 px off
/// it - a pixel more here: egui's turned glyph stands that much lower in
/// its box (measured in the pictures on 2026-10-30) -, in the ink of what
/// it stands on: the part over the bar `Palette::ink_on` the bar's colour,
/// the part over the sunken field above the bar the page's ink, each cut
/// at the bar's top (`look/contrast.rs`). The overview's band and the
/// processor page's paint their numbers with it.
pub(crate) fn lane_number(
    painter: &Painter,
    number: impl std::fmt::Display,
    lane: Rect,
    (bar, colour): (Rect, Color32),
    palette: &Palette,
) {
    let galley = painter.layout_no_wrap(number.to_string(), look::mono(TINY), palette.ink);
    let thick = galley.size().y;
    let at = pos2(lane.center().x - thick / 2.0, lane.max.y - 4.0);
    let turned = TextShape::new(at, galley, palette.ink).with_angle(-std::f32::consts::FRAC_PI_2);
    let reach = turned.visual_bounding_rect();
    if reach.min.y < bar.min.y {
        painter
            .with_clip_rect(Rect::everything_above(bar.min.y))
            .add(turned.clone());
    }
    if reach.max.y > bar.min.y {
        painter
            .with_clip_rect(Rect::everything_below(bar.min.y))
            .add(turned.with_override_text_color(palette.ink_on(colour)));
    }
}

/// The rule over the lanes: its lines and their numbers.
fn rule(ui: &Ui, band: Rect, scale: &[CoreMark], palette: &Palette) {
    let painter = ui.painter();
    let dark = palette.is_dark();
    // In a contrast theme the tens are lines of a scale, `GrayText`, and
    // the veil a background, `Canvas` at its alpha.
    let faint = palette.secondary(if dark { RULE_DARK } else { RULE_LIGHT });
    let veil = if dark { VEIL_DARK } else { VEIL_LIGHT };
    let veil = palette.forced.map_or(veil, |system| {
        Color32::from_rgba_unmultiplied(
            system.canvas.r(),
            system.canvas.g(),
            system.canvas.b(),
            veil.a(),
        )
    });
    for mark in scale {
        #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
        let up = BAND * (mark.share / 100.0) as f32;
        // A line of one pixel whose lower edge stands at its share; the
        // ceiling's moved down by its own height, into the band.
        let bottom = band.max.y - up + if mark.limit { 1.0 } else { 0.0 };
        let colour = if mark.throttle {
            palette.ink_dim
        } else if let (true, Some(system)) = (mark.limit, palette.forced) {
            // The ceiling is a limit: `Highlight`.
            system.highlight
        } else if mark.limit {
            // `warn` at 55 % over nothing, in Oklab: mixed with
            // nothing, the colour keeps its hue and takes the share as its
            // opacity.
            Color32::from_rgba_unmultiplied(
                palette.warn.r(),
                palette.warn.g(),
                palette.warn.b(),
                140,
            )
        } else {
            faint
        };
        let line = snapped(
            ui,
            Rect::from_min_max(pos2(band.min.x, bottom - 1.0), pos2(band.max.x, bottom)),
        );
        painter.rect_filled(line, CornerRadius::ZERO, colour);
        // The throttling point's line and the ceiling with a pixel of
        // `Canvas` round them, over bars of their colour.
        if mark.throttle || mark.limit {
            look::lifted(painter, line, palette);
        }
        if mark.said {
            // As a number is written: no places where it
            // has none.
            let figure = if mark.value.fract() == 0.0 {
                format!("{}", mark.value)
            } else {
                format!("{:.1}", mark.value)
            };
            let text = Text::new(painter, &figure, Face::Mono, TINY, 0.0, palette.ink_dim);
            let tall = (TINY * 1.3 * 64.0).floor() / 64.0;
            let wide = text.width() + 2.0 * look::SPACE[0];
            let middle = if mark.throttle { bottom } else { bottom - 0.5 };
            let label = Rect::from_min_size(
                pos2(band.max.x - wide, middle - tall / 2.0),
                vec2(wide, tall),
            );
            painter.rect_filled(label, CornerRadius::same(2), veil);
            text.paint_in_line(
                painter,
                pos2(label.min.x + look::SPACE[0], label.min.y),
                tall,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    //! The card's words.

    use crate::words::Speech;
    use crate::words::locale::Locale;

    #[test]
    fn the_band_says_its_scale_and_its_mark_beside_its_name() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        assert_eq!(speech.core_band(40.0, 110.0), "40 – 110 °C");
        assert_eq!(
            speech.core_band_marked(40.0, 110.0, 92.0),
            "40 – 110 °C · Drosselpunkt 92 °C"
        );
        let english = Speech::new(Locale::restore(Some("en"), None, "en-GB"));
        assert_eq!(
            english.core_band_marked(40.0, 110.0, 92.0),
            "40 – 110 °C · throttle point 92 °C"
        );
    }

    /// The processor's two places: the power stands
    /// on the card only where the processor counts energy - a field of
    /// dashes would claim a reading that was never taken - and the card
    /// only where the service reports a processor at all.
    #[test]
    fn the_card_reads_a_power_only_where_the_processor_counts_energy() {
        use super::super::{Cx, figures::Lookup};
        use crate::model::Model;
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let model_with = |processor: Option<serde_json::Value>| -> Model {
            let mut info = serde_json::json!({
                "service": "0.1.0", "protocol": 1, "driver": { "usable": true },
                "chips": [], "warnings": [],
            });
            if let (Some(info), Some(processor)) = (info.as_object_mut(), processor) {
                info.insert("processor".to_owned(), processor);
            }
            Model {
                sensors: serde_json::from_value(serde_json::json!([
                    { "id": "cpu/0/temp/package", "kind": "temperature", "name": "CPU Package" },
                    { "id": "cpu/0/power/package", "kind": "power", "name": "CPU Package Power" },
                ]))
                .expect("sensors"),
                now: vec![Some(50.0), Some(30.0)],
                info: Some(serde_json::from_value(info).expect("a description")),
                ..Model::default()
            }
        };
        let processor = |power: Option<&str>| {
            let mut described = serde_json::json!({
                "vendor": "intel", "brand": "Core", "family": 6, "model": 1,
                "sensor": "cpu/0/temp/package", "reading": "package",
                "module": { "name": "IntelMSR", "release": "PawnIO.Modules 0.2.3" },
            });
            if let (Some(described), Some(power)) = (described.as_object_mut(), power) {
                described.insert("power".to_owned(), power.into());
            }
            described
        };
        let readings = |model: &Model| -> Option<Vec<(String, String)>> {
            let mut state =
                crate::shell::State::from_preferences(&crate::preferences::Preferences::default());
            let cx = Cx {
                model,
                look: Lookup::of(model),
                palette: crate::look::DARK,
                now: 0,
                state: &mut state,
                drives: Vec::new(),
                interfaces: Vec::new(),
            };
            super::Facts::of(&cx, &*speech).map(|facts| {
                facts
                    .readings
                    .into_iter()
                    .map(|(name, figure, _)| (name, figure))
                    .collect()
            })
        };
        let power = speech.cpu_power().to_owned();
        let without = readings(&model_with(Some(processor(None)))).expect("a card");
        assert!(
            without.iter().all(|(name, _)| *name != power),
            "{without:?}"
        );
        let with =
            readings(&model_with(Some(processor(Some("cpu/0/power/package"))))).expect("a card");
        let said = with
            .iter()
            .find(|(name, _)| *name == power)
            .map(|(_, figure)| figure.clone())
            .unwrap_or_default();
        assert!(said.starts_with("30"), "{with:?}");
        // No processor at all: no card, and so neither reading.
        assert!(readings(&model_with(None)).is_none());
    }

    /// "has no line of its own for a throttling point that is the band's
    /// ceiling": no offset, the throttling point the limit, one number; and
    /// a throttling point that is all the processor reports.
    #[test]
    fn has_no_line_of_its_own_for_a_throttling_point_that_is_the_band_s_ceiling() {
        use super::super::cores::tests::{a_processor, machine};
        use super::super::{Cx, figures::Lookup};
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let card = |parts: serde_json::Value| -> (Option<f64>, bool, String) {
            let processor = a_processor(4, parts);
            let readings: Vec<(&str, Option<f64>)> = processor
                .cores
                .iter()
                .map(|id| (id.as_str(), Some(60.0)))
                .collect();
            let mut model = machine(&readings, "temperature");
            let mut info = serde_json::json!({
                "service": "0.1.0", "protocol": 1, "driver": { "usable": true },
                "chips": [], "warnings": [],
            });
            info["processor"] = serde_json::to_value(&processor).expect("a processor");
            model.info = Some(serde_json::from_value(info).expect("a description"));
            let mut state =
                crate::shell::State::from_preferences(&crate::preferences::Preferences::default());
            let cx = Cx {
                model: &model,
                look: Lookup::of(&model),
                palette: crate::look::DARK,
                now: 0,
                state: &mut state,
                drives: Vec::new(),
                interfaces: Vec::new(),
            };
            let facts = super::Facts::of(&cx, &*speech).expect("a card");
            (
                facts.ceiling,
                facts.scale.iter().any(|mark| mark.throttle),
                facts.band_said(&*speech),
            )
        };
        let (ceiling, throttle, said) =
            card(serde_json::json!({ "throttle_celsius": 100, "tj_max_celsius": 100 }));
        assert_eq!(ceiling, Some(100.0));
        assert!(!throttle);
        assert_eq!(said, "40 – 100 °C");
        let (ceiling, throttle, said) = card(serde_json::json!({ "throttle_celsius": 92 }));
        assert_eq!(ceiling, Some(92.0));
        assert!(!throttle);
        assert_eq!(said, "40 – 92 °C");
    }
}
