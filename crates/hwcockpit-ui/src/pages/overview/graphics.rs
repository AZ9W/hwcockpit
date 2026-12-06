// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A graphics adapter's card (ADR-0024), with what [`adapter_of`],
//! [`engine_room_of`], [`ENGINES_SHOWN`] and [`graphics_headline_of`] work
//! out for it.
//!
//! The head leads to the adapter's page with its own long name at the far
//! end; the one reading the card is built round - the load where the
//! adapter has engines to load, its temperature where it is a card of its
//! own (ADR-0041, ADR-0044) - as the big reading; then the body: that
//! reading's hour in the graphics' slot, the first four engines in the
//! driver's order with how many there are beside the heading where that is
//! more, and the power, the memory and the fan's speed, each only where the
//! service reads it.

use egui::{CornerRadius, Id, Painter, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::{GraphicsInfo, ValueQuality};

use crate::charts::history::Readings;
use crate::charts::hour_chart::{self, Spec};
use crate::charts::hourchart::HourChart;
use crate::charts::slots::GRAPHICS_SLOT;
use crate::components::clipped::Clipped;
use crate::look::{self, Palette, size};
use crate::shell::State;
use crate::shell::route::Page;
use crate::shell::snapped;
use crate::shell::text::{Face, Text};
use crate::words::Words;

use super::figures::{Lookup, said};
use super::head::{self, Head};
use super::hero::{self, Hero};
use super::hours::{self, figure_room_of};
use super::metric::Metric;
use super::metrics::{self, Flow};
use super::processor::{chart_height, rail_line};
use super::{Cx, Overview, panel};

/// How many of an adapter's engines the card shows (`ENGINES_SHOWN`).
const ENGINES_SHOWN: usize = 4;

/// Below this an engine counts as idle, in per cent (`ENGINE_IDLE_BELOW`).
const ENGINE_IDLE_BELOW: f64 = 1.0;

/// The body's padding and the gap between its parts, as on the processor's
/// card.
const BODY_TOP: f32 = look::SPACE[4];
const BODY_SIDE: f32 = look::SPACE[5];
const BODY_GAP: f32 = look::SPACE[3];

/// The least the bar's column is wide (it takes the rest), and the gap
/// between the columns of an engine's row (8 px).
const BAR_LEAST: f32 = 24.0;
const ENGINE_GAP: f32 = look::SPACE[3];

/// The one reading an adapter is built round: a card's temperature, the processor's graphics'
/// load.
pub(crate) fn graphics_headline_of(adapter: &GraphicsInfo) -> (Option<&str>, &'static str) {
    let sensors = &adapter.sensors;
    if !adapter.integrated && sensors.temperature.is_some() {
        return (sensors.temperature.as_deref(), "temperature");
    }
    match &sensors.total {
        Some(total) => (Some(total), "load"),
        None => (sensors.temperature.as_deref(), "temperature"),
    }
}

/// One engine as the card lists it (`Engine`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Engine {
    pub(crate) id: String,
    /// Its name without the "GPU" every sensor of the adapter begins with.
    pub(crate) name: String,
    pub(crate) value: Option<f64>,
    /// Idle as far as anybody looking at it is concerned.
    pub(crate) idle: bool,
}

/// How many characters the figures of the engines are held to: those of
/// "100,0 %", the end of the one scale an engine has, and no fewer than the
/// longest figure now.
pub(crate) fn engine_room_of(engines: &[Engine], words: &dyn Words) -> usize {
    figure_room_of(
        &[said(Some(100.0), "load", words)],
        &engines
            .iter()
            .map(|engine| said(engine.value, "load", words))
            .collect::<Vec<_>>(),
    )
}

/// One adapter as its card draws it (`Adapter`).
#[derive(Debug, Clone)]
pub(crate) struct Adapter {
    pub(crate) page: Page,
    /// What this window calls it.
    pub(crate) name: String,
    /// Its own long name, for the head's remark.
    pub(crate) device: String,
    /// What the headline is called: "Auslastung" or "Temperatur".
    pub(crate) headline_name: String,
    /// And which quantity.
    pub(crate) kind: &'static str,
    pub(crate) value: Option<f64>,
    pub(crate) quality: Option<ValueQuality>,
    pub(crate) hour: HourChart,
    pub(crate) power: Option<String>,
    pub(crate) power_now: Option<f64>,
    pub(crate) speed: Option<String>,
    pub(crate) speed_now: Option<f64>,
    pub(crate) memory: Option<String>,
    pub(crate) memory_now: Option<f64>,
    pub(crate) memory_name: &'static str,
    pub(crate) engines: Vec<Engine>,
    pub(crate) engine_room: usize,
    pub(crate) engine_count: usize,
}

/// A sensor's hour on record, read in place.
type Column<'a> = &'a dyn Fn(&str) -> Readings<'a>;

/// The card of the `index`th of `count` adapters, in the service's order;
/// `column` is a sensor's hour on record. Worked out for its own card alone: a
/// card drawn does not work out its neighbours' hours as well.
fn adapter_of(
    index: usize,
    adapter: &GraphicsInfo,
    count: usize,
    look: &Lookup<'_>,
    column: Column<'_>,
    words: &dyn Words,
) -> Adapter {
    let sensors = &adapter.sensors;
    let dedicated = sensors.dedicated_used.as_deref();
    let (headline, kind) = graphics_headline_of(adapter);
    let headline_name = if kind == "load" {
        words.graphics_load()
    } else {
        words.kind_label("temperature")
    };
    // The first few in the driver's order, not the busiest few: a
    // list that reordered itself by load would jump every cycle.
    let engines: Vec<Engine> = sensors
        .engines
        .iter()
        .take(ENGINES_SHOWN)
        .map(|id| {
            let value = look.now(Some(id));
            Engine {
                id: id.clone(),
                name: look.engine_name(id),
                value,
                idle: value.is_none_or(|value| value < ENGINE_IDLE_BELOW),
            }
        })
        .collect();
    let memory = dedicated.or(sensors.shared_used.as_deref());
    let hour = match headline {
        None => HourChart::default(),
        Some(id) => {
            // The moments in place, the readings copied out once for the
            // small chart, which draws them.
            let hour = column(id);
            let values = hour.values();
            hours::hour_of(headline_name, kind, hour.hour(&values), words)
        }
    };
    Adapter {
        page: Page::Graphics(index),
        name: words.graphics_label(index, count),
        device: adapter.name.clone(),
        headline_name: headline_name.to_owned(),
        kind,
        value: look.now(headline),
        quality: look.quality(headline).cloned(),
        hour,
        power: sensors.power.clone(),
        power_now: look.now(sensors.power.as_deref()),
        speed: sensors.fan_speed.clone(),
        speed_now: look.now(sensors.fan_speed.as_deref()),
        memory: memory.map(str::to_owned),
        memory_now: look.now(memory),
        memory_name: if dedicated.is_none() {
            words.shared_memory()
        } else {
            words.dedicated_memory()
        },
        engine_room: engine_room_of(&engines, words),
        engines,
        engine_count: sensors.engines.len(),
    }
}

/// How many adapters there are, a card each.
pub(crate) fn count(cx: &Cx<'_>) -> usize {
    cx.model.info.as_ref().map_or(0, |info| info.graphics.len())
}

/// The adapter of the `index`th card.
fn adapter(cx: &Cx<'_>, index: usize, words: &dyn Words) -> Option<Adapter> {
    let graphics = &cx.model.info.as_ref()?.graphics;
    let model = cx.model;
    let span = cx.small_span();
    let column = |id: &str| model.record.readings(id).spanned(span);
    let one = graphics.get(index)?;
    Some(adapter_of(
        index,
        one,
        graphics.len(),
        &cx.look,
        &column,
        words,
    ))
}

/// The small readings at the foot: each only where the service reads it.
fn readings(adapter: &Adapter, words: &dyn Words) -> Vec<(String, String)> {
    let mut readings = Vec::new();
    if adapter.power.is_some() {
        readings.push((
            words.kind_label("power").to_owned(),
            said(adapter.power_now, "power", words),
        ));
    }
    if adapter.memory.is_some() {
        readings.push((
            adapter.memory_name.to_owned(),
            said(adapter.memory_now, "data", words),
        ));
    }
    if adapter.speed.is_some() {
        readings.push((
            words.kind_label("speed").to_owned(),
            said(adapter.speed_now, "speed", words),
        ));
    }
    readings
}

fn metrics_of(readings: &[(String, String)]) -> Vec<Metric<'_>> {
    readings
        .iter()
        .map(|(name, value)| Metric {
            name,
            value,
            note: None,
            quality: None,
        })
        .collect()
}

fn head_of(adapter: &Adapter) -> Head<'_> {
    Head {
        name: &adapter.name,
        glyph: Some(adapter.page.glyph()),
        page: Some(adapter.page),
        aside: Some(&adapter.device),
        ..Head::default()
    }
}

fn hero_of(adapter: &Adapter) -> Hero<'_> {
    Hero {
        name: &adapter.headline_name,
        value: adapter.value,
        kind: adapter.kind,
        quality: adapter.quality.as_ref(),
        ..Hero::default()
    }
}

/// The line of an engine's row: 1.3 times `size::SMALL`.
fn row_line() -> f32 {
    (size::SMALL * 1.3 * 64.0).floor() / 64.0
}

/// How tall the body comes out inside the card's frame.
fn body_height(
    painter: &Painter,
    inner: f32,
    adapter: &Adapter,
    cx: &Cx<'_>,
    words: &dyn Words,
) -> f32 {
    let mut parts = Vec::new();
    let chart = chart_height(&adapter.hour);
    if chart > 0.0 {
        parts.push(chart);
    }
    if !adapter.engines.is_empty() {
        #[expect(clippy::cast_precision_loss, reason = "four rows at the most")]
        let rows = adapter.engines.len() as f32 * row_line();
        parts.push(rail_line() + 3.0 + rows);
    }
    let readings = readings(adapter, words);
    if !readings.is_empty() {
        parts.push(metrics::height(
            painter,
            inner - 2.0 * BODY_SIDE,
            &metrics_of(&readings),
            Flow::Fit,
            cx.now,
            &cx.palette,
            words,
        ));
    }
    #[expect(clippy::cast_precision_loss, reason = "three parts at the most")]
    let gaps = parts.len().saturating_sub(1) as f32 * BODY_GAP;
    BODY_TOP + parts.iter().sum::<f32>() + gaps + BODY_SIDE
}

/// How tall the card of the `index`th adapter comes out at `width`, its
/// frame included.
pub(crate) fn height(ui: &Ui, index: usize, width: f32, cx: &Cx<'_>, _overview: &Overview) -> f32 {
    let speech = cx.words();
    let words: &dyn Words = &*speech;
    let Some(adapter) = adapter(cx, index, words) else {
        return 0.0;
    };
    let painter = ui.painter();
    let inner = width - 2.0;
    2.0 + head::height(painter, inner, &head_of(&adapter), &cx.palette)
        + hero::height(painter, &hero_of(&adapter), cx.now, &cx.palette, words)
        + body_height(painter, inner, &adapter, cx, words)
}

/// Draws the card of the `index`th adapter in `rect`.
pub(crate) fn show(ui: &Ui, index: usize, rect: Rect, cx: &mut Cx<'_>, _overview: &mut Overview) {
    let speech = cx.words();
    let words: &dyn Words = &*speech;
    let Some(adapter) = adapter(cx, index, words) else {
        return;
    };
    let palette = cx.palette;
    let id = Id::NULL.with(("overview-gpu", index));
    let inner = panel(ui, rect, &palette);
    let placed = head::show(ui, id, inner, &head_of(&adapter), &palette, cx.state);
    let mut y = inner.min.y + placed.height;
    y += hero::show(
        ui,
        id.with("hero"),
        Rect::from_min_max(pos2(inner.min.x, y), inner.max),
        &hero_of(&adapter),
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
    if !adapter.hour.runs.is_empty() {
        gap(&mut y);
        let kind = adapter.kind;
        let say = |value: f64| said(Some(value), kind, words);
        y += hour_chart::show(
            ui,
            Rect::from_min_size(pos2(left, y), vec2(width, hour_chart::HEIGHT)),
            &Spec {
                id: id.with("hour"),
                chart: &adapter.hour,
                frame: hours::SPARK,
                colour: palette.series[GRAPHICS_SLOT - 1],
                moments: &[],
                say: &say,
            },
            &palette,
            &mut cx.state.focus,
            words,
        );
    }
    if !adapter.engines.is_empty() {
        gap(&mut y);
        y = engines(
            ui, id, inner, left, y, width, &adapter, &palette, words, cx.state,
        );
    }
    let readings = readings(&adapter, words);
    if !readings.is_empty() {
        gap(&mut y);
        metrics::show(
            ui,
            id.with("metrics"),
            Rect::from_min_size(pos2(left, y), vec2(width, 0.0)),
            &metrics_of(&readings),
            Flow::Fit,
            cx.now,
            &palette,
            words,
            cx.state,
        );
    }
}

/// The rail and the list of engines; says where it ends. The rows reach out
/// to the card's edges, 12 px past the body's padding, so that an even
/// row's field is a band across it.
#[expect(
    clippy::too_many_arguments,
    reason = "the list's place, what it draws and the frame's state"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the rail, the columns and the rows in the order they stand"
)]
fn engines(
    ui: &Ui,
    id: Id,
    inner: Rect,
    left: f32,
    top: f32,
    width: f32,
    adapter: &Adapter,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let rail = rail_line();
    let name = hero::caps(painter, words.graphics_engines(), palette);
    let baseline = top + name.baseline_in(rail);
    name.paint_on_baseline(painter, left, baseline);
    if adapter.engine_count > adapter.engines.len() {
        let aside_x = left + name.width() + look::SPACE[3];
        let share = Clipped::new(
            painter,
            &words.engine_share(adapter.engines.len(), adapter.engine_count),
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
            (left + width - aside_x).max(0.0),
        );
        share.show(
            ui,
            id.with("share"),
            aside_x,
            baseline,
            rail,
            palette,
            state,
        );
    }
    let line = row_line();
    let mut y = top + rail + 3.0;
    // The columns: the names as wide as the widest of them while the bar
    // keeps its least, the bars what is left, the figures as wide as the
    // widest of them and no narrower than the room they are held to.
    let zero = Text::new(painter, "0", Face::Mono, size::SMALL, 0.0, palette.ink);
    #[expect(clippy::cast_precision_loss, reason = "a handful of characters")]
    let room = adapter.engine_room as f32 * zero.width();
    let figures: Vec<Text> = adapter
        .engines
        .iter()
        .map(|engine| {
            let ink = if engine.idle {
                palette.ink_faint
            } else {
                palette.ink
            };
            Text::new(
                painter,
                &said(engine.value, "load", words),
                Face::Mono,
                size::SMALL,
                0.0,
                ink,
            )
        })
        .collect();
    let figure_wide = figures.iter().map(Text::width).fold(room, f32::max);
    let widest_name = adapter
        .engines
        .iter()
        .map(|engine| {
            Text::new(
                painter,
                &engine.name,
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink,
            )
            .width()
        })
        .fold(0.0, f32::max);
    let name_wide = widest_name
        .min(width - 2.0 * ENGINE_GAP - figure_wide - BAR_LEAST)
        .max(0.0);
    let bar_wide = (width - 2.0 * ENGINE_GAP - figure_wide - name_wide).max(0.0);
    for (at, (engine, figure)) in adapter.engines.iter().zip(&figures).enumerate() {
        let row = Rect::from_min_size(pos2(inner.min.x, y), vec2(inner.width(), line));
        if at % 2 == 1 {
            painter.rect_filled(snapped(ui, row), CornerRadius::ZERO, palette.bg_row);
        }
        let ink = if engine.idle {
            palette.ink_faint
        } else {
            palette.ink
        };
        let label = Clipped::new(
            painter,
            &engine.name,
            Face::Body,
            size::SMALL,
            0.0,
            ink,
            name_wide,
        );
        let baseline = y + label.text.baseline_in(line);
        label.show(
            ui,
            id.with(("engine", at)),
            left,
            baseline,
            line,
            palette,
            state,
        );
        let bar_x = left + name_wide + ENGINE_GAP;
        let track = Rect::from_min_size(pos2(bar_x, y + (line - 4.0) / 2.0), vec2(bar_wide, 4.0));
        painter.rect_filled(snapped(ui, track), CornerRadius::same(2), palette.bg_sunken);
        // The bar's edge in a contrast theme.
        look::track_edge(painter, snapped(ui, track), 2.0, palette);
        #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
        let share = (engine.value.unwrap_or(0.0).clamp(0.0, 100.0) / 100.0) as f32;
        if share > 0.0 {
            let fill = Rect::from_min_size(track.min, vec2(bar_wide * share, 4.0));
            painter.with_clip_rect(snapped(ui, track)).rect_filled(
                snapped(ui, fill),
                CornerRadius::ZERO,
                palette.series[GRAPHICS_SLOT - 1],
            );
        }
        figure.paint_on_baseline(painter, left + width - figure.width(), baseline);
        y += line;
    }
    y
}

#[cfg(test)]
mod tests {
    //! The room an engine's figure is given on a unit's card, and the card's
    //! figures.

    use super::*;
    use crate::pages::overview::cores::tests::machine;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    const P: &str = "gpu/intel/0";

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn engines(loads: &[Option<f64>]) -> Vec<Engine> {
        loads
            .iter()
            .enumerate()
            .map(|(at, value)| Engine {
                id: format!("{P}/load/{at}"),
                name: format!("Engine {at}"),
                value: *value,
                idle: value.is_none_or(|value| value < 1.0),
            })
            .collect()
    }

    fn a_unit(sensors: serde_json::Value) -> GraphicsInfo {
        let mut unit = serde_json::json!({
            "vendor": "intel",
            "name": "Arc Graphics",
            "integrated": true,
            "prefix": P,
        });
        unit["sensors"] = sensors;
        serde_json::from_value(unit).expect("a unit")
    }

    #[test]
    fn the_room_of_an_engine_s_figure_is_that_of_a_hundred() {
        let speech = speech();
        let room = |loads: &[Option<f64>]| engine_room_of(&engines(loads), &*speech);
        assert_eq!(room(&[Some(7.2), Some(0.0), Some(3.1), Some(0.4)]), 7);
        assert_eq!(room(&[Some(100.0); 4]), 7);
        assert_eq!(room(&[None, None]), 7);
        assert_eq!(room(&[]), 7);
        assert_eq!(room(&[Some(250.0), Some(0.0)]), 7);
        assert_eq!(room(&[Some(1000.0), Some(0.0)]), 9);
        assert_eq!(said(Some(100.0), "load", &*speech), "100,0 %");
        assert_eq!(said(Some(7.2), "load", &*speech), "7,2 %");
        assert_eq!(said(None, "load", &*speech), "–");
        assert_eq!(said(Some(1000.0), "load", &*speech), "1.000,0 %");
    }

    #[test]
    fn the_room_is_handed_to_the_card_with_the_engines_it_was_counted_over() {
        let speech = speech();
        let ids: Vec<String> = ["3d", "node-1", "video-decode", "video-decode-2", "node-4"]
            .iter()
            .map(|slug| format!("{P}/load/{slug}"))
            .collect();
        let unit =
            a_unit(serde_json::json!({ "engines": ids, "total": format!("{P}/load/total") }));
        let card = |loads: [Option<f64>; 5]| {
            let readings: Vec<(&str, Option<f64>)> =
                ids.iter().map(String::as_str).zip(loads).collect();
            let model = machine(&readings, "load");
            let none = |_: &str| Readings::given(&[], &[]);
            adapter_of(0, &unit, 1, &Lookup::of(&model), &none, &*speech)
        };
        let busy = card([Some(7.2), Some(0.0), Some(3.1), Some(0.4), Some(0.0)]);
        assert_eq!(busy.engine_room, 7);
        assert_eq!(busy.engines.len(), 4);
        assert_eq!(busy.engine_count, 5);
        assert_eq!(
            busy.engines
                .iter()
                .map(|engine| engine.idle)
                .collect::<Vec<_>>(),
            [false, true, false, true]
        );
        assert_eq!(card([None; 5]).engine_room, 7);
        assert_eq!(
            card([Some(1000.0), Some(0.0), Some(3.1), Some(0.4), Some(0.0)]).engine_room,
            9
        );
        // Over the four the card lists and no others: a fifth engine has no
        // row here, and its figure is nowhere to need room.
        let fifth = card([Some(7.2), Some(0.0), Some(3.1), Some(0.4), Some(1000.0)]);
        assert_eq!(fifth.engines.len(), 4);
        assert_eq!(fifth.engine_room, 7);
    }

    /// "The one reading each graphics adapter is built
    /// round": "prefers the load where the graphics in a processor report
    /// both".
    #[test]
    fn prefers_the_load_where_the_graphics_in_a_processor_report_both() {
        let both = a_unit(serde_json::json!({
            "engines": [],
            "total": "gpu/nvidia/0/load/total",
            "temperature": "gpu/nvidia/0/temp/core",
        }));
        assert!(both.integrated);
        assert_eq!(
            graphics_headline_of(&both),
            (Some("gpu/nvidia/0/load/total"), "load")
        );
    }

    #[test]
    fn a_unit_is_built_round_its_load_or_its_temperature() {
        let speech = speech();
        let loaded =
            a_unit(serde_json::json!({ "engines": [], "total": format!("{P}/load/total") }));
        let on_the_bus =
            a_unit(serde_json::json!({ "engines": [], "temperature": format!("{P}/temp/0") }));
        assert_eq!(graphics_headline_of(&loaded).1, "load");
        assert_eq!(graphics_headline_of(&on_the_bus).1, "temperature");
        let mut card = on_the_bus.clone();
        card.integrated = false;
        card.sensors.total = Some(format!("{P}/load/total"));
        assert_eq!(
            graphics_headline_of(&card),
            (Some(format!("{P}/temp/0").as_str()), "temperature")
        );
        // A unit that reports neither draws no hour.
        let neither = a_unit(serde_json::json!({ "engines": [] }));
        let model = machine(&[], "load");
        let hour = |_: &str| Readings::given(&[1.0, 2.0, 3.0], &[Some(1.0), Some(2.0), Some(3.0)]);
        let adapter = adapter_of(0, &neither, 1, &Lookup::of(&model), &hour, &*speech);
        assert_eq!(adapter.hour.runs, []);
        assert_eq!(adapter.memory_name, "Geteilter Speicher");
    }

    /// A card worked out from the record's hour read in place says what it says
    /// worked out from a copy of the hour, and the card of each adapter is
    /// worked out alone - as it was among all of them, named by its place among
    /// them -, while a copy with one reading changed draws another hour.
    #[test]
    fn a_card_read_from_the_record_in_place_says_what_its_copy_says() {
        use crate::charts::history::{Copied, recorded};
        let speech = speech();
        let loaded = a_unit(serde_json::json!({
            "engines": [format!("{P}/load/3d")],
            "total": format!("{P}/load/total"),
        }));
        let card = a_unit(serde_json::json!({
            "engines": [],
            "temperature": "gpu/nvidia/0/temp/core",
        }));
        let units = [
            loaded,
            GraphicsInfo {
                integrated: false,
                ..card
            },
        ];
        let ids = [
            format!("{P}/load/total"),
            "gpu/nvidia/0/temp/core".to_owned(),
        ];
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let record = recorded(&ids, 30, &|at, second| {
            let warmer = if at == 1 { 15.0 } else { 0.0 };
            (second % 5 != 2).then(|| 20.0 + f64::from(second) * 1.3 + warmer)
        });
        let model = machine(&[(ids[0], Some(12.5))], "load");
        let look = Lookup::of(&model);
        let copied = Copied::of(&record, &ids);
        let in_place = |id: &str| record.readings(id);
        let from_copy = |id: &str| copied.readings(id);
        for (index, unit) in units.iter().enumerate() {
            let read = adapter_of(index, unit, units.len(), &look, &in_place, &*speech);
            let copy = adapter_of(index, unit, units.len(), &look, &from_copy, &*speech);
            assert_eq!(format!("{read:?}"), format!("{copy:?}"));
            assert!(!read.hour.runs.is_empty(), "{index}");
            assert_eq!(read.name, speech.graphics_label(index, 2));
            let changed = copied.clone().with(ids[index], 4, Some(80.0));
            let other = adapter_of(
                index,
                unit,
                units.len(),
                &look,
                &|id: &str| changed.readings(id),
                &*speech,
            );
            assert_ne!(format!("{read:?}"), format!("{other:?}"), "{index}");
        }
    }
}
