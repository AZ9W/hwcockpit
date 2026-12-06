// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the bands of a graphics unit's page are drawn from. Under another
//! name, as a module `graphics` inside `graphics` would say the page twice.
//!
//! The page has the processor's four bands (ADR-0134): the readings
//! somebody comes for with their hour ([`band_of`], [`keys_of`]), the unit's
//! parts as groups ([`engines_of`] and [`folded_of`], [`memory_of`],
//! [`coolers_of`], [`more_of`], and [`abreast_of`] for how many stand in a
//! row), one chart with a switch ([`charts_of`], [`chart_of`]) and what is
//! looked up as a strip at the foot ([`facts_of`]).
//!
//! [`Look`] carries most of it, and it has **three** questions where the
//! other pages' lookups have two: a reading, a name, and whether the layout
//! has the sensor and the frame brought nothing for it ([`Look::blank`]) -
//! the one a reading cannot answer, since it answers nothing both for a
//! sensor the layout lacks and for one that said nothing this cycle.
//!
//! A step of the palette per field, the reading the unit is built round
//! keeping the unit's (the decisions of 2026-10-11): [`band_of`], [`tone_of`].
//! A field of the row is the processor's [`Key`], drawn by the processor's
//! component (`components/processor_key.rs`).
//!
//! Arithmetic and words only; the page (`pages/graphics.rs`) draws.

use std::collections::{HashMap, HashSet};

use hwcockpit_ipc::{ControlInfo, GraphicsInfo, SensorInfo, ValueQuality};

use crate::charts::history::{MAX_LINES, Readings, min_span};
use crate::charts::hourchart::hour_chart_of;
use crate::charts::slots::GRAPHICS_SLOT;
use crate::extent::{Extent, across, along, extent, extent_of};
use crate::pages::overview::figures::{said, short};
use crate::pages::overview::graphics::graphics_headline_of;
use crate::processor::{
    Fact as HourFact, Ink, Key, ROW_LEAST, SPARK, facts_in_words, figure_room_of, hour_scale_of,
};
use crate::quality::last_of;
use crate::words::shared::bytes_per;
use crate::words::{CoolersStand, Words};

/// The hour of one sensor, read in place rather than copied for every field,
/// engine and amount each frame (`HourOf`).
pub(crate) type HourOf<'a> = &'a dyn Fn(&str) -> Readings<'a>;

/// What the frame says of a reading that is not valid (ADR-0117).
pub(crate) type QualityOf<'a> = &'a dyn Fn(&str) -> Option<ValueQuality>;

/// The unit's own colour: the graphics' slot (`TONE`), which the reading the
/// unit is built round keeps and a group whose reading has no field takes.
pub(crate) const TONE: Ink = Ink::Series(GRAPHICS_SLOT);

/// How many fields the row of readings may hold (`BAND`): four, as many as
/// the palette has steps.
const BAND: usize = 4;

/// The floor under the scale an amount of memory is drawn on: a quarter of
/// a gibibyte (`MEMORY_FLOOR`).
const MEMORY_FLOOR: f64 = 256.0 * 1_048_576.0;

/// The floor under the scale a kind of reading is drawn on, on this page.
pub(crate) fn floor_of(kind: &str) -> f64 {
    if kind == "data" {
        MEMORY_FLOOR
    } else {
        min_span(kind)
    }
}

/// Why a value is not on this page (`Missing`): the power needs the
/// service with the driver's rights, Intel's library gave nothing, or the
/// library is there and the unit does not report it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Missing {
    Pawnio,
    Library,
    Silent,
}

/// One reading the unit could report: the sensor where it is read, or why
/// it is not (`Value`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Value {
    pub(crate) kind: &'static str,
    pub(crate) id: Option<String>,
    pub(crate) missing: Option<Missing>,
}

/// One sensor beyond the row, the engines and the memory (`Extra`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Extra {
    pub(crate) id: String,
    /// The quantity where the protocol names the sensor by kind, else its
    /// name without the "GPU" every sensor of the unit begins with.
    pub(crate) name: String,
    pub(crate) kind: String,
}

/// The three ways this page looks a sensor up, bound to one layout's
/// sensors and one frame's readings.
pub(crate) struct Look<'a> {
    sensors: &'a [SensorInfo],
    values: &'a [Option<f64>],
    /// Where each sensor stands; the first place of an identifier the
    /// layout has twice.
    places: HashMap<&'a str, usize>,
}

impl<'a> Look<'a> {
    pub(crate) fn of(sensors: &'a [SensorInfo], values: &'a [Option<f64>]) -> Self {
        let mut places = HashMap::new();
        for (at, sensor) in sensors.iter().enumerate() {
            places.entry(sensor.id.as_str()).or_insert(at);
        }
        Self {
            sensors,
            values,
            places,
        }
    }

    /// A reading in the current frame, if it is one (`now`).
    pub(crate) fn now(&self, id: Option<&str>) -> Option<f64> {
        let at = *self.places.get(id?)?;
        self.values
            .get(at)
            .copied()
            .flatten()
            .filter(|value| value.is_finite())
    }

    /// A sensor's name without the "GPU" every sensor of the unit begins
    /// with; the end of its identifier where the layout does not have it.
    pub(crate) fn sensor_name(&self, id: &str) -> String {
        let Some(sensor) = self.places.get(id).and_then(|at| self.sensors.get(*at)) else {
            return short(id);
        };
        without_gpu(&sensor.name)
    }

    /// Whether the layout has this sensor and the frame brought nothing for
    /// it (`blank`).
    pub(crate) fn blank(&self, id: &str) -> bool {
        self.places
            .get(id)
            .is_some_and(|at| self.values.get(*at).is_some_and(Option::is_none))
    }
}

/// A name without the "GPU" and the blanks after it (`/^GPU\s+/`).
pub(crate) fn without_gpu(name: &str) -> String {
    match name.strip_prefix("GPU") {
        Some(rest) if rest.starts_with(char::is_whitespace) => rest.trim_start().to_owned(),
        _ => name.to_owned(),
    }
}

/// The total: the highest load of any engine (ADR-0024).
pub(crate) fn load_id_of(adapter: Option<&GraphicsInfo>) -> Option<&str> {
    adapter?.sensors.total.as_deref()
}

/// The reading the unit is built round, and the one its chart opens on.
pub(crate) fn headline_id_of(adapter: Option<&GraphicsInfo>) -> Option<&str> {
    adapter.and_then(|adapter| graphics_headline_of(adapter).0)
}

/// Whether the frame has the load and says there is none yet - the first
/// cycle.
pub(crate) fn load_pending_of(adapter: Option<&GraphicsInfo>, look: &Look<'_>) -> bool {
    load_id_of(adapter).is_some_and(|id| look.blank(id))
}

/// Which of the six readings of the row a field is (`BandKey`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BandKey {
    Temperature,
    Speed,
    Load,
    Power,
    Clock,
    Memory,
}

impl BandKey {
    /// The word the row and the chart's switch are keyed by.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Temperature => "temperature",
            Self::Speed => "speed",
            Self::Load => "load",
            Self::Power => "power",
            Self::Clock => "clock",
            Self::Memory => "memory",
        }
    }
}

/// One reading of the row, as far as the unit's description names it
/// (`Banded`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Banded {
    pub(crate) key: BandKey,
    pub(crate) id: String,
    pub(crate) kind: &'static str,
    pub(crate) label: String,
    /// The step of the palette everything that shows it is drawn in.
    pub(crate) slot: usize,
}

/// A reading the row could hold, before its colour is settled.
struct Candidate {
    key: BandKey,
    id: String,
    kind: &'static str,
    label: String,
}

/// Every reading of the unit that could be a field of the row, in the
/// row's order: temperature, speed, load, power, clock, memory.
fn candidates_of(adapter: Option<&GraphicsInfo>, words: &dyn Words) -> Vec<Candidate> {
    let Some(adapter) = adapter else {
        return Vec::new();
    };
    let ids = &adapter.sensors;
    // A card's own memory where its size is known (ADR-0161), else the
    // shared memory, else the own memory without a size.
    let own = ids.dedicated_total.is_some() && ids.dedicated_used.is_some();
    let memory = if own {
        ids.dedicated_used.as_deref()
    } else {
        ids.shared_used.as_deref().or(ids.dedicated_used.as_deref())
    };
    let memory_label = if own || ids.shared_used.is_none() {
        words.dedicated_memory()
    } else {
        words.shared_memory()
    };
    [
        (
            BandKey::Temperature,
            ids.temperature.as_deref(),
            "temperature",
            words.kind_label("temperature"),
        ),
        (
            BandKey::Speed,
            ids.fan_speed.as_deref(),
            "speed",
            words.kind_label("speed"),
        ),
        (
            BandKey::Load,
            load_id_of(Some(adapter)),
            "load",
            words.graphics_load(),
        ),
        (
            BandKey::Power,
            ids.power.as_deref(),
            "power",
            words.kind_label("power"),
        ),
        (
            BandKey::Clock,
            ids.clock.as_deref(),
            "clock",
            words.kind_label("clock"),
        ),
        (BandKey::Memory, memory, "data", memory_label),
    ]
    .into_iter()
    .filter_map(|(key, id, kind, label)| {
        id.map(|id| Candidate {
            key,
            id: id.to_owned(),
            kind,
            label: label.to_owned(),
        })
    })
    .collect()
}

/// The readings somebody comes to this page for: the first four the unit
/// reports, each in a step of the palette of its own - the reading the unit
/// is built round the unit's, the others 1, 2 and 4 in the order they stand
/// (ADR-0134 and the decisions of 2026-10-11).
pub(crate) fn band_of(adapter: Option<&GraphicsInfo>, words: &dyn Words) -> Vec<Banded> {
    let headline = headline_id_of(adapter);
    let mut left = (1..=MAX_LINES).filter(|step| *step != GRAPHICS_SLOT);
    candidates_of(adapter, words)
        .into_iter()
        .take(BAND)
        .map(|entry| Banded {
            slot: if Some(entry.id.as_str()) == headline {
                GRAPHICS_SLOT
            } else {
                left.next().unwrap_or(GRAPHICS_SLOT)
            },
            key: entry.key,
            id: entry.id,
            kind: entry.kind,
            label: entry.label,
        })
        .collect()
}

/// The colour of the field that shows one of the row's readings; nothing
/// where the row has no such field.
pub(crate) fn field_tone_of(band: &[Banded], key: BandKey) -> Option<Ink> {
    band.iter()
        .find(|entry| entry.key == key)
        .map(|entry| Ink::Series(entry.slot))
}

/// The colour a group is drawn in: its field's, else the unit's own.
pub(crate) fn tone_of(band: &[Banded], key: BandKey) -> Ink {
    field_tone_of(band, key).unwrap_or(TONE)
}

/// The fields of the row, as the processor's component draws them: what
/// each reads now, its hour as a small chart, the mean beside the figure.
/// A dash carries its reason; a stale reading is its last
/// value; the hour stands on nought where the quantity has one.
pub(crate) fn keys_of(
    adapter: Option<&GraphicsInfo>,
    band: &[Banded],
    look: &Look<'_>,
    hour_of: HourOf<'_>,
    more_temperatures: bool,
    quality_of: QualityOf<'_>,
    words: &dyn Words,
) -> Vec<Key> {
    let pending = load_pending_of(adapter, look);
    band.iter()
        .map(|entry| {
            let now = look.now(Some(&entry.id));
            let quality = if now.is_none() {
                quality_of(&entry.id)
            } else {
                None
            };
            let shown = now.or_else(|| last_of(quality.as_ref()));
            // The moments in place, the readings copied out once for the
            // small chart, which draws them.
            let hour = hour_of(&entry.id);
            let values = hour.values();
            let span = extent(&values);
            let kind = entry.kind;
            // A kind whose unit changes with the amount: its axis says it.
            let moving = matches!(kind, "data" | "throughput" | "duration");
            let shared = adapter
                .and_then(|adapter| adapter.sensors.shared_used.as_deref())
                .is_some_and(|shared| entry.key == BandKey::Memory && shared == entry.id);
            // What there is of the shared memory, where the field is that
            // amount: the one reading of this row with a stated upper end.
            let whole = if shared {
                look.now(adapter.and_then(|adapter| adapter.sensors.shared_total.as_deref()))
            } else {
                None
            };
            let chart = hour_chart_of(
                &entry.label,
                hour.hour(&values),
                floor_of(kind),
                SPARK,
                hour_scale_of(kind, whole),
                &|value| said(Some(value), kind, words),
                &|value| {
                    if moving {
                        said(Some(value), kind, words)
                    } else {
                        words.reading(Some(value), kind)
                    }
                },
                words,
            );
            let why = match entry.key {
                BandKey::Load => Some(words.load_total_why().to_owned()),
                BandKey::Memory if shared => Some(words.shared_memory_why().to_owned()),
                BandKey::Temperature if more_temperatures => {
                    Some(words.temperature_shown(&look.sensor_name(&entry.id)))
                }
                _ => None,
            };
            let three = span.map_or_else(Vec::new, |span| {
                vec![
                    HourFact {
                        name: words.span_lowest().to_owned(),
                        value: said(Some(span.low), kind, words),
                    },
                    HourFact {
                        name: words.span_highest().to_owned(),
                        value: said(Some(span.high), kind, words),
                    },
                    HourFact {
                        name: words.span_mean().to_owned(),
                        value: said(Some(span.mean), kind, words),
                    },
                ]
            });
            Key {
                key: entry.key.word(),
                label: entry.label.clone(),
                why,
                blank: Some(
                    if entry.key == BandKey::Load && pending {
                        words.load_no_reading()
                    } else {
                        words.no_reading()
                    }
                    .to_owned(),
                ),
                figure: words.reading(shown, kind),
                si: shown.map_or_else(String::new, |shown| words.unit(kind, Some(shown))),
                silent: shown.is_none(),
                quality,
                facts: facts_in_words(three, &chart, words),
                tone: Ink::Series(entry.slot),
                hour: chart,
                plain: true,
            }
        })
        .collect()
}

/// Where the lighter part of a bar begins and how far it runs, in per cent
/// (`Reach`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Reach {
    pub(crate) from: f64,
    pub(crate) width: f64,
}

/// The hour's span on a scale, as the lighter part of a bar.
fn reach_of(hour: Option<Extent>, from: f64, to: f64) -> Option<Reach> {
    hour.map(|hour| Reach {
        from: along(hour.low, from, to) * 100.0,
        width: (along(hour.high, from, to) - along(hour.low, from, to)) * 100.0,
    })
}

/// One engine, in the order the driver counts them (`Engine`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Engine {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) value: Option<f64>,
    pub(crate) figure: String,
    pub(crate) fill: Option<f64>,
    pub(crate) hour: Option<Extent>,
    pub(crate) span: Option<Reach>,
    /// Whether it did nothing in the last hour, as it is written
    /// (`rested`).
    pub(crate) rested: bool,
}

/// Every engine with its reading and its hour; an engine that said nothing
/// and has no hour keeps its row (ADR-0026).
pub(crate) fn engines_of(
    adapter: Option<&GraphicsInfo>,
    look: &Look<'_>,
    hour_of: HourOf<'_>,
    words: &dyn Words,
) -> Vec<Engine> {
    let Some(adapter) = adapter else {
        return Vec::new();
    };
    // Nought as it is written: 0,04 stands as "0,0" (`nought`).
    let nought = |load: f64| words.reading(Some(load), "load") == words.reading(Some(0.0), "load");
    adapter
        .sensors
        .engines
        .iter()
        .map(|id| {
            let value = look.now(Some(id));
            let hour = extent_of(hour_of(id).iter());
            let top = match (hour, value) {
                (None, value) => value,
                (Some(hour), None) => Some(hour.high),
                (Some(hour), Some(value)) => Some(hour.high.max(value)),
            };
            Engine {
                id: id.clone(),
                name: look.sensor_name(id),
                value,
                figure: words.reading(value, "load"),
                fill: value.map(|value| along(value, 0.0, 100.0) * 100.0),
                hour,
                span: reach_of(hour, 0.0, 100.0),
                rested: top.is_some_and(nought),
            }
        })
        .collect()
}

/// The engines with a row of their own, and those behind the one line, both
/// in the driver's order.
pub(crate) fn folded_of(engines: &[Engine]) -> (Vec<&Engine>, Vec<&Engine>) {
    engines.iter().partition(|engine| !engine.rested)
}

/// What the engines covered between them this hour.
pub(crate) fn engine_range_of(engines: &[Engine], words: &dyn Words) -> Option<String> {
    let hours: Vec<Option<Extent>> = engines.iter().map(|engine| engine.hour).collect();
    across(&hours).map(|reach| words.group_range("load", reach.low, reach.high))
}

/// How many characters the engines' figures are held to: those of
/// "100,0" and no fewer than the longest now.
pub(crate) fn engine_figures_of(engines: &[Engine], words: &dyn Words) -> usize {
    figure_room_of(
        &[words.reading(Some(100.0), "load")],
        &engines
            .iter()
            .map(|engine| engine.figure.clone())
            .collect::<Vec<_>>(),
    )
}

/// Whether this unit reads any memory at all.
pub(crate) fn any_memory_of(adapter: Option<&GraphicsInfo>) -> bool {
    adapter.is_some_and(|adapter| {
        adapter.sensors.shared_used.is_some() || adapter.sensors.dedicated_used.is_some()
    })
}

/// What is used of what there is, both of one frame.
pub(crate) fn share_of(used: Option<f64>, total: Option<f64>) -> Option<f64> {
    match (used, total) {
        (Some(used), Some(total)) if total > 0.0 => Some(100.0_f64.min(used / total * 100.0)),
        _ => None,
    }
}

/// One of the two amounts of memory a unit may hold (`Held`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Held {
    /// `shared` or `dedicated`.
    pub(crate) key: &'static str,
    pub(crate) name: String,
    pub(crate) why: Option<String>,
    pub(crate) figure: String,
    pub(crate) si: String,
    pub(crate) silent: bool,
    /// The row said whole, for the tip over its bar.
    pub(crate) about: String,
    pub(crate) fill: Option<f64>,
    pub(crate) span: Option<Reach>,
    /// The hour in words, where the row has no bar.
    pub(crate) range: Option<String>,
}

/// The memory group: the scale of its bars in words, the room of its
/// figures and its rows (`Memory`).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Memory {
    pub(crate) scale: Option<String>,
    pub(crate) figures: usize,
    pub(crate) rows: Vec<Held>,
}

/// The longest figures an amount can be written in on its way from nought
/// to `total`: the end, and the last amount before each change of unit.
fn amounts_up_to(total: f64, words: &dyn Words) -> Vec<String> {
    let mut amounts = vec![total];
    amounts.extend(
        ["GiB", "MiB", "KiB"]
            .iter()
            .map(|named| bytes_per(named))
            .filter(|step| *step <= total)
            .map(|step| step - 1.0),
    );
    amounts
        .into_iter()
        .map(|amount| words.reading(Some(amount), "data"))
        .collect()
}

/// The hour of an amount in words: "letzte Stunde 93 MiB – 121 MiB".
fn range_of(hour: Option<Extent>, words: &dyn Words) -> Option<String> {
    hour.map(|hour| {
        format!(
            "{} {} – {}",
            words.over_the_hour(),
            said(Some(hour.low), "data", words),
            said(Some(hour.high), "data", words)
        )
    })
}

/// One amount's row, against its total where the frame has one.
fn held(
    key: &'static str,
    name: &str,
    why: Option<String>,
    used: Option<f64>,
    total: Option<f64>,
    hour: Option<Extent>,
    words: &dyn Words,
) -> Held {
    let share = share_of(used, total);
    let scale = total.filter(|total| *total > 0.0);
    Held {
        key,
        name: name.to_owned(),
        why,
        figure: words.reading(used, "data"),
        si: words.unit("data", used),
        silent: used.is_none(),
        about: match (used, scale, share) {
            (Some(_), Some(total), Some(share)) => format!(
                "{name}: {} {} {}, {}",
                said(used, "data", words),
                words.of(),
                said(Some(total), "data", words),
                words.memory_share(share)
            ),
            _ => format!("{name}: {}", said(used, "data", words)),
        },
        fill: share,
        span: scale.and_then(|total| reach_of(hour, 0.0, total)),
        range: if scale.is_some() {
            None
        } else {
            range_of(hour, words)
        },
    }
}

/// What memory the unit holds, each with its hour; a bar only against an
/// amount the frame reports, the hour in words elsewhere; a card's own
/// first (ADR-0134, ADR-0161).
pub(crate) fn memory_of(
    adapter: Option<&GraphicsInfo>,
    look: &Look<'_>,
    hour_of: HourOf<'_>,
    words: &dyn Words,
) -> Memory {
    let Some(ids) = adapter.map(|adapter| &adapter.sensors) else {
        return Memory::default();
    };
    let mut rows = Vec::new();
    let mut scale: Option<String> = None;
    let mut widest: Vec<String> = Vec::new();
    if let Some(shared) = ids.shared_used.as_deref() {
        let used = look.now(Some(shared));
        let total = look.now(ids.shared_total.as_deref());
        if let Some(total) = total.filter(|total| *total > 0.0) {
            scale = Some(words.memory_scale(&said(Some(total), "data", words)));
            widest = amounts_up_to(total, words);
        }
        rows.push(held(
            "shared",
            words.shared_memory(),
            Some(words.shared_memory_why().to_owned()),
            used,
            total,
            extent_of(hour_of(shared).iter()),
            words,
        ));
    }
    if let Some(dedicated) = ids.dedicated_used.as_deref() {
        let used = look.now(Some(dedicated));
        let total = look.now(ids.dedicated_total.as_deref());
        if let Some(total) = total.filter(|total| *total > 0.0) {
            // Beside the shared memory's scale, not in its place.
            let own = words.own_memory_scale(&said(Some(total), "data", words));
            scale = Some(match scale {
                None => own,
                Some(shared) => format!("{own} · {shared}"),
            });
            widest.extend(amounts_up_to(total, words));
        }
        let row = held(
            "dedicated",
            words.dedicated_memory(),
            None,
            used,
            total,
            extent_of(hour_of(dedicated).iter()),
            words,
        );
        // A card's own memory first (ADR-0161).
        if ids.dedicated_total.is_none() {
            rows.push(row);
        } else {
            rows.insert(0, row);
        }
    }
    Memory {
        scale,
        figures: figure_room_of(
            &widest,
            &rows
                .iter()
                .map(|row| row.figure.clone())
                .collect::<Vec<_>>(),
        ),
        rows,
    }
}

/// Whether this page can say why a reading is missing: read off the load.
pub(crate) fn explained_of(adapter: Option<&GraphicsInfo>) -> bool {
    load_id_of(adapter).is_some()
}

/// Whether anything comes from the graphics kernel.
pub(crate) fn from_d3dkmt_of(explained: bool, any_memory: bool) -> bool {
    explained || any_memory
}

/// What the vendor's library gives this unit, named by kind.
pub(crate) fn from_library_of<'w>(
    adapter: Option<&GraphicsInfo>,
    words: &'w dyn Words,
) -> Vec<&'w str> {
    let Some(adapter) = adapter.filter(|adapter| adapter.library.is_some()) else {
        return Vec::new();
    };
    let ids = &adapter.sensors;
    [
        ("clock", &ids.clock),
        ("temperature", &ids.temperature),
        ("voltage", &ids.voltage),
        ("speed", &ids.fan_speed),
    ]
    .into_iter()
    .filter(|(_, id)| id.is_some())
    .map(|(kind, _)| words.kind_label(kind))
    .collect()
}

/// The readings beyond the load and the memory, each with its sensor or
/// the reason it is not read.
pub(crate) fn readings_of(adapter: Option<&GraphicsInfo>, explained: bool) -> Vec<Value> {
    let Some(adapter) = adapter else {
        return Vec::new();
    };
    let ids = &adapter.sensors;
    let power = explained.then_some(if adapter.integrated && adapter.power_module.is_none() {
        Missing::Pawnio
    } else {
        Missing::Silent
    });
    let telemetry = explained.then_some(if adapter.library.is_none() {
        Missing::Library
    } else {
        Missing::Silent
    });
    let value = |kind: &'static str, id: &Option<String>, why: Option<Missing>| Value {
        kind,
        id: id.clone(),
        missing: if id.is_none() { why } else { None },
    };
    [
        value("power", &ids.power, power),
        value("clock", &ids.clock, telemetry),
        value("temperature", &ids.temperature, telemetry),
        value("voltage", &ids.voltage, telemetry),
        // Never with a reason: a card without a tachometer has no sensor
        // rather than a silent one.
        value("speed", &ids.fan_speed, None),
    ]
    .into_iter()
    .filter(|entry| entry.id.is_some() || entry.missing.is_some())
    .collect()
}

/// Every sensor the description names by kind.
pub(crate) fn named_of(adapter: Option<&GraphicsInfo>) -> HashSet<String> {
    let Some(adapter) = adapter else {
        return HashSet::new();
    };
    let ids = &adapter.sensors;
    ids.engines
        .iter()
        .cloned()
        .chain(
            [
                &ids.total,
                &ids.shared_used,
                &ids.shared_total,
                &ids.dedicated_used,
                &ids.dedicated_total,
                &ids.power,
                &ids.clock,
                &ids.temperature,
                &ids.voltage,
                &ids.fan_speed,
            ]
            .into_iter()
            .flatten()
            .cloned(),
        )
        .collect()
}

/// What the unit publishes under its prefix beyond the readings named by
/// kind, with the slash so that unit 1 does not collect unit 10's.
pub(crate) fn extras_of(
    adapter: Option<&GraphicsInfo>,
    sensors: &[SensorInfo],
    named: &HashSet<String>,
    look: &Look<'_>,
) -> Vec<Extra> {
    let Some(adapter) = adapter else {
        return Vec::new();
    };
    let start = format!("{}/", adapter.prefix);
    sensors
        .iter()
        .filter(|sensor| sensor.id.starts_with(&start) && !named.contains(&sensor.id))
        .map(|sensor| Extra {
            id: sensor.id.clone(),
            name: look.sensor_name(&sensor.id),
            kind: sensor.kind.clone(),
        })
        .collect()
}

/// Everything without a place of its own: the voltage by its quantity, what
/// the cut of the row left over but the memory, and what the unit
/// publishes besides.
pub(crate) fn more_of(
    adapter: Option<&GraphicsInfo>,
    extras: &[Extra],
    words: &dyn Words,
) -> Vec<Extra> {
    let mut more: Vec<Extra> = adapter
        .and_then(|adapter| adapter.sensors.voltage.clone())
        .map(|id| Extra {
            id,
            name: words.kind_label("voltage").to_owned(),
            kind: "voltage".to_owned(),
        })
        .into_iter()
        .collect();
    more.extend(
        candidates_of(adapter, words)
            .into_iter()
            .skip(BAND)
            .filter(|entry| entry.key != BandKey::Memory)
            .map(|entry| Extra {
                id: entry.id,
                name: entry.label,
                kind: entry.kind.to_owned(),
            }),
    );
    more.extend(extras.iter().cloned());
    more
}

/// The coolers of this unit, by its prefix with the slash.
pub(crate) fn coolers_of<'c>(
    adapter: Option<&GraphicsInfo>,
    controls: &'c [ControlInfo],
) -> Vec<&'c ControlInfo> {
    let Some(adapter) = adapter else {
        return Vec::new();
    };
    let start = format!("{}/", adapter.prefix);
    controls
        .iter()
        .filter(|control| control.id.starts_with(&start))
        .collect()
}

/// Whether a proof by its measured speed is what makes a cooler writable:
/// a graphics card's, offered unwritable and marked (ADR-0188).
pub(crate) fn proof_opens_writing(control: &ControlInfo) -> bool {
    !control.writable
        && control.writing.as_deref() == Some("unproven")
        && control.id.starts_with("gpu/")
}

/// How a card's coolers stand with HardwareCockpit; nothing where it has none.
pub(crate) fn coolers_stand(coolers: &[&ControlInfo]) -> Option<CoolersStand> {
    if coolers.is_empty() {
        None
    } else if coolers.iter().any(|cooler| cooler.writable) {
        Some(CoolersStand::Writable)
    } else if coolers.iter().any(|cooler| proof_opens_writing(cooler)) {
        Some(CoolersStand::Unproven)
    } else {
        Some(CoolersStand::Read)
    }
}

/// Whether the unit answers about more than one temperature.
pub(crate) fn more_temperatures_of<'k>(kinds: impl IntoIterator<Item = &'k str>) -> bool {
    kinds.into_iter().any(|kind| kind == "temperature")
}

/// How many of the unit's groups stand in a row: as many as fit at
/// `ROW_LEAST` each with their hairlines, and never three of four
/// (ADR-0092).
pub(crate) fn abreast_of(across: f32, count: usize) -> usize {
    let mut fit = 1_usize;
    #[expect(clippy::cast_precision_loss, reason = "four groups at the most")]
    while fit < count && across >= (fit + 1) as f32 * ROW_LEAST + fit as f32 {
        fit += 1;
    }
    if count == 4 && fit == 3 { 2 } else { fit }
}

/// How many columns the last group takes: what its row has left.
pub(crate) fn last_span_of(count: usize, columns: usize) -> usize {
    let over = if columns == 0 { 0 } else { count % columns };
    if over == 0 { 1 } else { columns - over + 1 }
}

/// One reading the chart can draw, with the frame it is built with
/// (`Charted`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Charted {
    pub(crate) key: BandKey,
    pub(crate) id: String,
    pub(crate) kind: &'static str,
    /// On the switch's button.
    pub(crate) label: String,
    /// The line's name in the legend.
    pub(crate) series: String,
    pub(crate) slot: usize,
    pub(crate) floor: f64,
    /// A value axis that does not follow the readings; only the load's.
    pub(crate) range: Option<(f64, f64)>,
    /// Where the value axis begins, for a quantity that has a nought.
    pub(crate) base: Option<f64>,
}

/// The readings the chart's switch offers, in the row's order.
pub(crate) fn charts_of(band: &[Banded], words: &dyn Words) -> Vec<Charted> {
    band.iter()
        .map(|entry| Charted {
            key: entry.key,
            id: entry.id.clone(),
            kind: entry.kind,
            label: entry.label.clone(),
            series: if entry.key == BandKey::Load {
                words.load_total().to_owned()
            } else {
                entry.label.clone()
            },
            slot: entry.slot,
            floor: floor_of(entry.kind),
            range: (entry.key == BandKey::Load).then_some((0.0, 100.0)),
            base: hour_scale_of(entry.kind, None).map(|scale| scale.from),
        })
        .collect()
}

/// Which reading the chart draws: the one chosen, else the one the unit is
/// built round, else the first.
pub(crate) fn chart_of<'c>(
    charts: &'c [Charted],
    chosen: Option<BandKey>,
    headline: Option<&str>,
) -> Option<&'c Charted> {
    charts
        .iter()
        .find(|chart| Some(chart.key) == chosen)
        .or_else(|| {
            charts
                .iter()
                .find(|chart| Some(chart.id.as_str()) == headline)
        })
        .or_else(|| charts.first())
}

/// One entry of the strip at the foot (`Fact`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fact {
    pub(crate) key: &'static str,
    pub(crate) name: String,
    pub(crate) value: String,
    /// Whether that is words rather than an identifier or a file's name.
    pub(crate) words: bool,
    /// The sentence behind the entry's mark.
    pub(crate) why: Option<String>,
}

/// Everything about the unit that is looked up rather than watched: its maker,
/// its PCI identifier, where its driver says it throttles, which interface each
/// reading comes through, and once which readings it does not report (ADR-0134,
/// ADR-0215).
#[expect(clippy::too_many_lines, reason = "the entries in the order they stand")]
pub(crate) fn facts_of(adapter: Option<&GraphicsInfo>, words: &dyn Words) -> Vec<Fact> {
    let Some(adapter) = adapter else {
        return Vec::new();
    };
    let explained = explained_of(Some(adapter));
    let readings = readings_of(Some(adapter), explained);
    let missing = |why: Missing| -> Vec<&str> {
        readings
            .iter()
            .filter(|entry| entry.missing == Some(why))
            .map(|entry| words.kind_label(entry.kind))
            .collect()
    };
    let fact = |key, name: &str, value: String, words: bool, why: Option<String>| Fact {
        key,
        name: name.to_owned(),
        value,
        words,
        why,
    };
    let mut found = vec![
        fact(
            "vendor",
            words.vendor(),
            words.vendor_name(&adapter.vendor).to_owned(),
            true,
            None,
        ),
        fact(
            "pci",
            words.pci_id(),
            adapter.pci.clone().unwrap_or_else(|| {
                if explained {
                    words.not_reported()
                } else {
                    words.not_read()
                }
                .to_owned()
            }),
            adapter.pci.is_none(),
            None,
        ),
    ];
    // A fact about the card itself, after what it is and before where its
    // readings come from.
    if let Some(throttle) = adapter.throttle_celsius {
        found.push(fact(
            "throttle",
            words.graphics_throttles(),
            words.celsius(f64::from(throttle)),
            false,
            Some(words.graphics_throttles_why(adapter.highest_celsius.map(f64::from))),
        ));
    }
    if from_d3dkmt_of(explained, any_memory_of(Some(adapter))) {
        found.push(fact(
            "kernel",
            words.source_load_memory(),
            words.d3dkmt().to_owned(),
            false,
            Some(words.d3dkmt_origin().to_owned()),
        ));
    }
    if let Some(module) = &adapter.power_module {
        found.push(fact(
            "power",
            words.kind_label("power"),
            module.name.clone(),
            false,
            Some(words.module_origin(&module.release, module.file.as_deref())),
        ));
    } else if explained && adapter.integrated {
        // The module is the processor's; a card's power is not its to read.
        found.push(fact(
            "power",
            words.kind_label("power"),
            words.not_read().to_owned(),
            true,
            Some(words.power_needs_pawnio().to_owned()),
        ));
    }
    let from_library = from_library_of(Some(adapter), words);
    if let Some(library) = &adapter.library {
        let name = if from_library.is_empty() {
            words.source_telemetry().to_owned()
        } else {
            words.source_from(&from_library)
        };
        found.push(fact(
            "library",
            &name,
            library.clone(),
            false,
            Some(words.library_origin().to_owned()),
        ));
    } else if explained {
        found.push(fact(
            "library",
            words.source_telemetry(),
            words.not_loaded().to_owned(),
            true,
            Some(words.library_missing(&missing(Missing::Library))),
        ));
    }
    let silent = missing(Missing::Silent);
    if !silent.is_empty() {
        found.push(fact(
            "unreported",
            words.graphics_unreported(),
            words.source_from(&silent),
            true,
            None,
        ));
    }
    if !explained {
        found.push(fact(
            "rest",
            words.graphics_rest(),
            words.not_read().to_owned(),
            true,
            Some(words.card_read_so_far().to_owned()),
        ));
    }
    found
}

#[cfg(test)]
mod tests {
    //! What the bands are drawn from, in Celsius and in Fahrenheit.

    use hwcockpit_ipc::ValueState;
    use serde_json::{Value as Json, json};

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    const P: &str = "gpu/intel/0";
    const GIB: f64 = 1_073_741_824.0;
    const MIB: f64 = 1_048_576.0;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// A graphics unit as the service reports one.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "handed the literal it is written with"
    )]
    fn an_adapter(sensors: Json, parts: Json) -> GraphicsInfo {
        let mut unit = json!({
            "vendor": "intel", "name": "Arc Graphics", "integrated": true, "prefix": P,
            "sensors": { "engines": [] },
        });
        if let (Some(into), Some(from)) = (unit["sensors"].as_object_mut(), sensors.as_object()) {
            into.extend(from.clone());
        }
        if let (Some(into), Some(from)) = (unit.as_object_mut(), parts.as_object()) {
            into.extend(from.clone());
        }
        serde_json::from_value(unit).unwrap_or_else(|error| panic!("{error}"))
    }

    fn integrated_sensors() -> Json {
        json!({
            "total": format!("{P}/load/total"),
            "engines": [format!("{P}/load/3d"), format!("{P}/load/copy")],
            "shared_used": format!("{P}/data/shared-used"),
            "shared_total": format!("{P}/data/shared-total"),
            "dedicated_used": format!("{P}/data/dedicated-used"),
            "power": format!("{P}/power/gt"),
            "clock": format!("{P}/clock/core"),
        })
    }

    /// The graphics in a processor, read every way the service reads one.
    fn integrated() -> GraphicsInfo {
        an_adapter(
            integrated_sensors(),
            json!({
                "pci": "8086:7D55",
                "power_module": { "name": "IntelMSR", "release": "0.2.11" },
                "library": "ControlLib.dll",
            }),
        )
    }

    /// The integrated sensors with more of them.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "handed the literal it is written with"
    )]
    fn with(more: Json) -> Json {
        let mut sensors = integrated_sensors();
        if let (Some(into), Some(from)) = (sensors.as_object_mut(), more.as_object()) {
            into.extend(from.clone());
        }
        sensors
    }

    /// A card on the bus: degrees, a fan, neither engines nor memory.
    fn card() -> GraphicsInfo {
        an_adapter(
            json!({ "temperature": "gpu/nvidia/0/temp/core", "fan_speed": "gpu/nvidia/0/fan/0" }),
            json!({ "vendor": "nvidia", "integrated": false, "prefix": "gpu/nvidia/0", "library": "nvapi64.dll" }),
        )
    }

    fn sensor(id: &str, kind: &str, name: &str) -> SensorInfo {
        serde_json::from_value(json!({ "id": id, "kind": kind, "name": name }))
            .unwrap_or_else(|error| panic!("{error}"))
    }

    /// Sensors and readings in this order (`reading`).
    struct Frame {
        sensors: Vec<SensorInfo>,
        values: Vec<Option<f64>>,
    }

    impl Frame {
        fn of(values: &[(&str, Option<f64>)]) -> Self {
            Self {
                sensors: values
                    .iter()
                    .map(|(id, _)| sensor(id, "temperature", id))
                    .collect(),
                values: values.iter().map(|(_, value)| *value).collect(),
            }
        }

        fn named(sensors: Vec<SensorInfo>, values: &[f64]) -> Self {
            Self {
                sensors,
                values: values.iter().copied().map(Some).collect(),
            }
        }

        fn look(&self) -> Look<'_> {
            Look::of(&self.sensors, &self.values)
        }
    }

    /// The record: an hour per sensor, a second apart from 1000 (`Hours`).
    struct Hours(Vec<(String, Vec<f64>, Vec<Option<f64>>)>);

    impl Hours {
        /// One sensor's hour as the page reads the record's; nothing for a
        /// sensor without one.
        fn readings(&self, id: &str) -> Readings<'_> {
            self.0.iter().find(|(each, ..)| each == id).map_or_else(
                || Readings::given(&[], &[]),
                |(_, moments, values)| Readings::given(moments, values),
            )
        }
    }

    fn hours(of: &[(&str, &[Option<f64>])]) -> Hours {
        Hours(
            of.iter()
                .map(|(id, values)| {
                    #[expect(clippy::cast_precision_loss, reason = "a few readings")]
                    let moments = (0..values.len()).map(|at| 1000.0 + at as f64).collect();
                    ((*id).to_owned(), moments, values.to_vec())
                })
                .collect(),
        )
    }

    fn no_quality(_: &str) -> Option<ValueQuality> {
        None
    }

    fn keys(adapter: &GraphicsInfo, frame: &Frame, hours: &Hours, more: bool) -> Vec<Key> {
        let speech = speech();
        let band = band_of(Some(adapter), &*speech);
        keys_of(
            Some(adapter),
            &band,
            &frame.look(),
            &|id: &str| hours.readings(id),
            more,
            &no_quality,
            &*speech,
        )
    }

    fn some(values: &[f64]) -> Vec<Option<f64>> {
        values.iter().copied().map(Some).collect()
    }

    #[test]
    fn the_three_questions_the_layout_and_the_frame_are_asked() {
        let frame = Frame::of(&[
            ("gpu/intel/0/load/3d", Some(15.0)),
            ("gpu/intel/0/load/copy", None),
        ]);
        let look = frame.look();
        assert_eq!(look.now(Some("gpu/intel/0/load/3d")), Some(15.0));
        assert_eq!(look.now(Some("gpu/intel/0/load/copy")), None);
        assert_eq!(look.now(Some("gpu/intel/0/load/nowhere")), None);
        assert_eq!(look.now(None), None);
        // `blank` tells the two apart.
        assert!(look.blank("gpu/intel/0/load/copy"));
        assert!(!look.blank("gpu/intel/0/load/nowhere"));
        let named = Frame::named(
            vec![sensor("gpu/intel/0/load/3d", "load", "GPU 3D")],
            &[15.0],
        );
        assert_eq!(named.look().sensor_name("gpu/intel/0/load/3d"), "3D");
    }

    #[test]
    fn whether_the_headline_reading_is_still_coming() {
        let adapter = an_adapter(json!({ "total": "gpu/intel/0/load/total" }), json!({}));
        let pending = Frame::of(&[("gpu/intel/0/load/total", None)]);
        assert!(load_pending_of(Some(&adapter), &pending.look()));
        let other = Frame::of(&[("other/load/total", Some(5.0))]);
        assert!(!load_pending_of(Some(&adapter), &other.look()));
        let arrived = Frame::of(&[("gpu/intel/0/load/total", Some(15.0))]);
        assert!(!load_pending_of(Some(&adapter), &arrived.look()));
    }

    fn band_keys(adapter: Option<&GraphicsInfo>) -> Vec<&'static str> {
        band_of(adapter, &*speech())
            .iter()
            .map(|entry| entry.key.word())
            .collect()
    }

    #[test]
    fn which_readings_stand_in_the_row_under_the_head() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        assert_eq!(
            band_keys(Some(&integrated())),
            ["load", "power", "clock", "memory"]
        );
        let five = an_adapter(
            with(json!({ "temperature": format!("{P}/temp/core") })),
            json!({}),
        );
        assert_eq!(
            band_keys(Some(&five)),
            ["temperature", "load", "power", "clock"]
        );
        let six = an_adapter(
            with(
                json!({ "temperature": format!("{P}/temp/core"), "fan_speed": format!("{P}/fan/0") }),
            ),
            json!({}),
        );
        assert_eq!(
            band_keys(Some(&six)),
            ["temperature", "speed", "load", "power"]
        );
        let card = band_of(Some(&card()), words);
        assert_eq!(
            card.iter()
                .map(|entry| (
                    entry.key.word(),
                    entry.id.as_str(),
                    entry.kind,
                    entry.label.as_str()
                ))
                .collect::<Vec<_>>(),
            [
                (
                    "temperature",
                    "gpu/nvidia/0/temp/core",
                    "temperature",
                    words.kind_label("temperature")
                ),
                (
                    "speed",
                    "gpu/nvidia/0/fan/0",
                    "speed",
                    words.kind_label("speed")
                ),
            ]
        );
        let bare = an_adapter(
            json!({ "temperature": "gpu/nvidia/0/temp/core" }),
            json!({ "vendor": "nvidia", "integrated": false, "prefix": "gpu/nvidia/0" }),
        );
        assert_eq!(band_keys(Some(&bare)), ["temperature"]);
        assert_eq!(
            band_keys(Some(&an_adapter(
                json!({ "total": format!("{P}/load/total") }),
                json!({})
            ))),
            ["load"]
        );
        assert_eq!(band_keys(Some(&an_adapter(json!({}), json!({})))).len(), 0);
        assert_eq!(band_keys(None).len(), 0);
        let own = band_of(
            Some(&an_adapter(
                json!({ "dedicated_used": "gpu/nvidia/0/data/own" }),
                json!({}),
            )),
            words,
        );
        assert_eq!(own.len(), 1);
        assert_eq!(
            (own[0].key, own[0].id.as_str(), own[0].label.as_str()),
            (
                BandKey::Memory,
                "gpu/nvidia/0/data/own",
                words.dedicated_memory()
            )
        );
        let last = band_of(Some(&integrated()), words)
            .pop()
            .unwrap_or_else(|| panic!("a field"));
        assert_eq!(
            (last.id.as_str(), last.kind, last.label.as_str()),
            (
                "gpu/intel/0/data/shared-used",
                "data",
                words.shared_memory()
            )
        );
        assert_eq!(
            band_of(Some(&integrated()), words)[0].label,
            words.graphics_load()
        );
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the cases of one question, one after the other"
    )]
    fn the_colour_of_a_reading() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let steps = |adapter: &GraphicsInfo| -> Vec<(&'static str, usize)> {
            band_of(Some(adapter), words)
                .iter()
                .map(|entry| (entry.key.word(), entry.slot))
                .collect()
        };
        assert_eq!(
            steps(&integrated()),
            [("load", 3), ("power", 1), ("clock", 2), ("memory", 4)]
        );
        assert_eq!(TONE, Ink::Series(3));
        assert_eq!(
            headline_id_of(Some(&card())),
            Some("gpu/nvidia/0/temp/core")
        );
        assert_eq!(steps(&card()), [("temperature", 3), ("speed", 1)]);
        let six = an_adapter(
            with(
                json!({ "temperature": format!("{P}/temp/core"), "fan_speed": format!("{P}/fan/0") }),
            ),
            json!({}),
        );
        assert_eq!(
            steps(&six),
            [("temperature", 1), ("speed", 2), ("load", 3), ("power", 4)]
        );
        let units = [
            integrated(),
            card(),
            an_adapter(
                with(json!({ "temperature": format!("{P}/temp/core") })),
                json!({}),
            ),
            six,
            an_adapter(json!({ "total": format!("{P}/load/total") }), json!({})),
            an_adapter(
                json!({ "power": "p", "clock": "c", "shared_used": "s" }),
                json!({}),
            ),
            an_adapter(json!({ "dedicated_used": "d" }), json!({})),
            an_adapter(json!({}), json!({})),
        ];
        for unit in &units {
            let taken: Vec<usize> = band_of(Some(unit), words)
                .iter()
                .map(|entry| entry.slot)
                .collect();
            let distinct: HashSet<usize> = taken.iter().copied().collect();
            assert_eq!(distinct.len(), taken.len(), "{taken:?}");
            assert!(taken.iter().all(|slot| (1..=4).contains(slot)));
        }
        // The hour behind each field, the chart and the groups in that step.
        let empty = Frame::of(&[]);
        let none = hours(&[]);
        let tones: Vec<Ink> = keys(&integrated(), &empty, &none, false)
            .iter()
            .map(|key| key.tone)
            .collect();
        assert_eq!(
            tones,
            [
                Ink::Series(3),
                Ink::Series(1),
                Ink::Series(2),
                Ink::Series(4)
            ]
        );
        let tones: Vec<Ink> = keys(&card(), &empty, &none, false)
            .iter()
            .map(|key| key.tone)
            .collect();
        assert_eq!(tones, [Ink::Series(3), Ink::Series(1)]);
        let charts = charts_of(&band_of(Some(&integrated()), words), words);
        assert_eq!(
            charts
                .iter()
                .map(|chart| (chart.key.word(), chart.slot))
                .collect::<Vec<_>>(),
            [("load", 3), ("power", 1), ("clock", 2), ("memory", 4)]
        );
        let unit = integrated();
        let headline = headline_id_of(Some(&unit));
        assert_eq!(
            chart_of(&charts, None, headline).map(|chart| chart.slot),
            Some(3)
        );
        assert_eq!(
            chart_of(&charts, Some(BandKey::Memory), headline).map(|chart| chart.slot),
            Some(4)
        );
        let band = band_of(Some(&integrated()), words);
        assert_eq!(tone_of(&band, BandKey::Load), Ink::Series(3));
        assert_eq!(tone_of(&band, BandKey::Memory), Ink::Series(4));
        assert_eq!(
            field_tone_of(&band_of(Some(&card()), words), BandKey::Speed),
            Some(Ink::Series(1))
        );
        let five = an_adapter(
            with(json!({ "temperature": format!("{P}/temp/core") })),
            json!({}),
        );
        assert!(
            band_of(Some(&five), words)
                .iter()
                .all(|entry| entry.key != BandKey::Memory)
        );
        assert_eq!(tone_of(&band_of(Some(&five), words), BandKey::Memory), TONE);
        let bare = an_adapter(
            json!({ "temperature": "gpu/nvidia/0/temp/core" }),
            json!({}),
        );
        assert_eq!(
            field_tone_of(&band_of(Some(&bare), words), BandKey::Speed),
            None
        );
        assert_eq!(field_tone_of(&[], BandKey::Load), None);
        assert_eq!(tone_of(&[], BandKey::Load), TONE);
    }

    /// Every height of the line of a field's hour, in its box of 34.
    fn heights(key: &Key) -> Vec<f64> {
        key.hour
            .runs
            .iter()
            .flat_map(|run| run.line.iter().map(|point| point.1))
            .collect()
    }

    #[test]
    fn the_scale_of_the_hour_behind_a_field() {
        let drawn =
            |record: &[(&str, &[Option<f64>])], now: &[(&str, Option<f64>)], field: &str| {
                let frame = Frame::of(now);
                let hour_of = hours(record);
                keys(&integrated(), &frame, &hour_of, false)
                    .into_iter()
                    .find(|key| key.key == field)
                    .map(|key| heights(&key))
                    .unwrap_or_default()
            };
        let power = format!("{P}/power/gt");
        let load = format!("{P}/load/total");
        let used = format!("{P}/data/shared-used");
        let total = format!("{P}/data/shared-total");
        let clock = format!("{P}/clock/core");
        assert!((SPARK.height - 34.0).abs() < f64::EPSILON);
        assert_eq!(
            drawn(&[(&power, &some(&[0.0, 0.0, 0.0, 0.0]))], &[], "power"),
            [34.0, 34.0, 34.0, 34.0]
        );
        assert!((floor_of("power") - 5.0).abs() < f64::EPSILON);
        assert_eq!(
            drawn(&[(&power, &some(&[0.0, 0.0, 0.4, 0.0]))], &[], "power"),
            [34.0, 34.0, 31.5, 34.0]
        );
        assert_eq!(
            drawn(&[(&load, &some(&[0.0, 5.0, 50.0, 100.0]))], &[], "load"),
            [34.0, 32.5, 18.5, 3.0]
        );
        assert_eq!(
            drawn(&[(&load, &some(&[2.0, 2.0, 2.0]))], &[], "load"),
            [33.4, 33.4, 33.4]
        );
        let memory = some(&[2.0 * GIB, 4.0 * GIB]);
        assert_eq!(
            drawn(&[(&used, &memory)], &[(&total, Some(8.0 * GIB))], "memory"),
            [26.3, 18.5]
        );
        assert_eq!(drawn(&[(&used, &memory)], &[], "memory"), [18.5, 3.0]);
        assert_eq!(
            drawn(&[(&used, &memory)], &[(&total, Some(0.0))], "memory"),
            [18.5, 3.0]
        );
        let clocked = drawn(&[(&clock, &some(&[350.0, 1150.0, 700.0]))], &[], "clock");
        assert!((clocked[1] - 3.0).abs() < 1e-9);
        assert!((clocked[0] - (34.0 - (350.0 / 1150.0) * 31.0)).abs() < 0.05);
        assert!((clocked[2] - (34.0 - (700.0 / 1150.0) * 31.0)).abs() < 0.05);
        // The card: its temperature through the middle, its fan from nought.
        let record = hours(&[
            ("gpu/nvidia/0/temp/core", &some(&[50.0, 50.0, 50.0])),
            ("gpu/nvidia/0/fan/0", &some(&[0.0, 600.0, 1200.0])),
        ]);
        let fields = keys(&card(), &Frame::of(&[]), &record, false);
        assert_eq!(heights(&fields[0]), [17.0, 17.0, 17.0]);
        assert_eq!(heights(&fields[1]), [34.0, 18.5, 3.0]);
        // A unit's own memory, to its highest reading against a quarter GiB.
        let own = an_adapter(
            json!({ "dedicated_used": format!("{P}/data/dedicated-used") }),
            json!({}),
        );
        let record = hours(&[(
            &format!("{P}/data/dedicated-used"),
            &some(&[64.0 * MIB, 128.0 * MIB]),
        )]);
        assert!((floor_of("data") - 256.0 * MIB).abs() < f64::EPSILON);
        assert_eq!(
            heights(&keys(&own, &Frame::of(&[]), &record, false)[0]),
            [26.3, 18.5]
        );
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the cases of one question, one after the other"
    )]
    fn a_field_of_that_row() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let frame = Frame::of(&[
            (&format!("{P}/load/total"), Some(12.9)),
            (&format!("{P}/power/gt"), Some(2.4)),
            (&format!("{P}/clock/core"), Some(700.0)),
            (&format!("{P}/data/shared-used"), Some(676.0 * MIB)),
        ]);
        let record = hours(&[
            (
                &format!("{P}/load/total"),
                &[Some(0.2), Some(39.2), None, Some(5.6)],
            ),
            (&format!("{P}/clock/core"), &some(&[350.0, 1150.0])),
        ]);
        let fields = keys(&integrated(), &frame, &record, false);
        let pair = |key: &Key| (key.figure.clone(), key.si.clone());
        assert_eq!(pair(&fields[0]), ("12,9".to_owned(), "%".to_owned()));
        assert_eq!(pair(&fields[1]), ("2,4".to_owned(), "W".to_owned()));
        assert_eq!(pair(&fields[2]), ("700".to_owned(), "MHz".to_owned()));
        assert_eq!(pair(&fields[3]), ("676".to_owned(), "MiB".to_owned()));
        let axis = |key: &Key| -> Vec<String> {
            key.hour
                .axis
                .as_ref()
                .map(|axis| {
                    axis.figures
                        .iter()
                        .map(|figure| figure.text.clone())
                        .collect()
                })
                .unwrap_or_default()
        };
        assert_eq!(axis(&fields[0]), ["39,2", "0,0"]);
        assert_eq!(
            fields[0]
                .facts
                .iter()
                .map(|fact| fact.value.as_str())
                .collect::<Vec<_>>(),
            ["15,0 %"]
        );
        assert_eq!(axis(&fields[2]), ["1.150", "0"]);
        assert_eq!(
            fields[2]
                .facts
                .iter()
                .map(|fact| fact.value.as_str())
                .collect::<Vec<_>>(),
            ["750 MHz"]
        );
        // An amount's axis says its unit.
        let own = an_adapter(
            json!({ "dedicated_used": format!("{P}/data/dedicated-used") }),
            json!({}),
        );
        let filled = hours(&[(
            &format!("{P}/data/dedicated-used"),
            &some(&[512.0 * MIB, 1536.0 * MIB]),
        )]);
        assert_eq!(
            axis(&keys(&own, &Frame::of(&[]), &filled, false)[0]),
            ["1,5 GiB", "0 B"]
        );
        // No numbers and no drawing where the record holds nothing.
        assert_eq!(fields[1].facts.len(), 0);
        assert_eq!(fields[1].hour.runs.len(), 0);
        assert_ne!(fields[0].hour.runs.len(), 0);
        assert_eq!(fields[0].tone, TONE);
        assert_eq!(fields[0].why.as_deref(), Some(words.load_total_why()));
        assert_eq!(fields[3].why.as_deref(), Some(words.shared_memory_why()));
        assert_eq!(fields[1].why, None);
        assert_eq!(fields[2].why, None);
        // The speed of a card's fan, in revolutions a minute.
        let card_frame = Frame::named(
            vec![
                sensor("gpu/nvidia/0/temp/core", "temperature", "GPU Core"),
                sensor("gpu/nvidia/0/fan/0", "speed", "GPU Fan"),
            ],
            &[61.0, 1200.0],
        );
        let record = hours(&[("gpu/nvidia/0/fan/0", &some(&[0.0, 900.0, 1500.0]))]);
        let speed = &keys(&card(), &card_frame, &record, false)[1];
        assert_eq!(
            (
                speed.key,
                speed.label.as_str(),
                speed.figure.as_str(),
                speed.si.as_str()
            ),
            ("speed", words.kind_label("speed"), "1.200", "rpm")
        );
        assert_eq!(axis(speed), ["1.500", "0"]);
        assert_eq!(
            speed
                .facts
                .iter()
                .map(|fact| fact.value.as_str())
                .collect::<Vec<_>>(),
            ["800 rpm"]
        );
        assert_eq!(speed.why, None);
        assert_eq!(speed.hour.runs.len(), 1);
        // Which temperature, only where there is more than one.
        let one = Frame::named(
            vec![sensor("gpu/nvidia/0/temp/core", "temperature", "GPU Core")],
            &[61.0],
        );
        let none = hours(&[]);
        assert_eq!(keys(&card(), &one, &none, false)[0].why, None);
        assert_eq!(
            keys(&card(), &one, &none, true)[0].why,
            Some(words.temperature_shown("Core"))
        );
        // A dash and its reason.
        let silent = Frame::of(&[
            (&format!("{P}/load/total"), None),
            (&format!("{P}/power/gt"), None),
        ]);
        let fields = keys(&integrated(), &silent, &none, false);
        assert_eq!(
            (
                fields[0].figure.as_str(),
                fields[0].si.as_str(),
                fields[0].silent
            ),
            ("–", "", true)
        );
        assert_eq!(fields[0].blank.as_deref(), Some(words.load_no_reading()));
        assert_eq!(fields[1].blank.as_deref(), Some(words.no_reading()));
    }

    #[test]
    fn a_stale_reading_is_its_last_value_and_a_valid_one_asks_nothing() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let stale = ValueQuality {
            index: 0,
            state: ValueState::Stale,
            last: Some(3.1),
            since: Some(1),
        };
        let power = format!("{P}/power/gt");
        let silent = Frame::of(&[(&power, None)]);
        let none = hours(&[]);
        let band = band_of(Some(&integrated()), words);
        let quality = |id: &str| (id == power).then(|| stale.clone());
        let fields = keys_of(
            Some(&integrated()),
            &band,
            &silent.look(),
            &|id: &str| none.readings(id),
            false,
            &quality,
            words,
        );
        assert_eq!(
            (
                fields[1].figure.as_str(),
                fields[1].si.as_str(),
                fields[1].silent
            ),
            ("3,1", "W", false)
        );
        assert_eq!(fields[1].quality.as_ref(), Some(&stale));
        let asked = std::cell::Cell::new(0);
        let counting = |_: &str| {
            asked.set(asked.get() + 1);
            None
        };
        let read = Frame::of(&[
            (&format!("{P}/load/total"), Some(12.9)),
            (&power, Some(2.4)),
            (&format!("{P}/clock/core"), Some(700.0)),
            (&format!("{P}/data/shared-used"), Some(676.0 * MIB)),
        ]);
        let got = keys_of(
            Some(&integrated()),
            &band,
            &read.look(),
            &|id: &str| none.readings(id),
            false,
            &counting,
            words,
        );
        assert_eq!(asked.get(), 0);
        assert!(got.iter().all(|key| key.quality.is_none()));
    }

    /// The row of readings, the engines and the memory worked out from the
    /// record's hour read in place say to the last figure what they say worked
    /// out from a copy of it, as the page took one for every field, engine and
    /// amount each frame - and a copy with one reading changed says something
    /// else, so the hour was read at all.
    #[test]
    fn the_unit_read_from_the_record_in_place_says_what_its_copy_says() {
        use crate::charts::history::{Copied, recorded};
        let speech = speech();
        let words: &dyn Words = &*speech;
        let unit = integrated();
        let ids = [
            format!("{P}/load/total"),
            format!("{P}/load/3d"),
            format!("{P}/load/copy"),
            format!("{P}/data/shared-used"),
            format!("{P}/data/dedicated-used"),
            format!("{P}/power/gt"),
            format!("{P}/clock/core"),
        ];
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let record = recorded(&ids, 40, &|at, second| {
            let at = u32::try_from(at).unwrap_or_default();
            ((second + at) % 7 != 0).then(|| 3.0 + f64::from(second) * 0.37 + f64::from(at) * 1.1)
        });
        let frame = Frame::of(&[(ids[0], Some(12.9)), (ids[3], Some(676.0 * MIB))]);
        let look = frame.look();
        let band = band_of(Some(&unit), words);
        let drawn = |hour_of: HourOf<'_>| {
            format!(
                "{:?} {:?} {:?}",
                keys_of(
                    Some(&unit),
                    &band,
                    &look,
                    hour_of,
                    false,
                    &no_quality,
                    words
                ),
                engines_of(Some(&unit), &look, hour_of, words),
                memory_of(Some(&unit), &look, hour_of, words),
            )
        };
        let copied = Copied::of(&record, &ids);
        let in_place = drawn(&|id: &str| record.readings(id));
        assert_eq!(in_place, drawn(&|id: &str| copied.readings(id)));
        // The hour was there to be read: every field says its three facts
        // and every engine its range.
        let fields = keys_of(
            Some(&unit),
            &band,
            &look,
            &|id: &str| record.readings(id),
            false,
            &no_quality,
            words,
        );
        assert!(fields.iter().all(|key| !key.hour.runs.is_empty()));
        let engines = engines_of(Some(&unit), &look, &|id: &str| record.readings(id), words);
        assert!(engines.iter().all(|engine| engine.hour.is_some()));
        for id in [ids[0], ids[1], ids[4]] {
            let changed = copied.clone().with(id, 3, Some(99.0));
            assert_ne!(in_place, drawn(&|id: &str| changed.readings(id)), "{id}");
        }
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the cases of one question, one after the other"
    )]
    fn the_engines_of_a_unit() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let ids = [format!("{P}/load/3d"), format!("{P}/load/copy")];
        let adapter = an_adapter(json!({ "engines": ids }), json!({}));
        let engines_at = |now: &[(&str, Option<f64>)], record: &[(&str, &[Option<f64>])]| {
            let frame = Frame::of(now);
            let hours = hours(record);
            engines_of(
                Some(&adapter),
                &frame.look(),
                &|id: &str| hours.readings(id),
                words,
            )
        };
        let engines = engines_at(
            &[(&ids[0], Some(15.0)), (&ids[1], Some(250.0))],
            &[(&ids[0], &some(&[25.0, 75.0]))],
        );
        assert_eq!(
            engines
                .iter()
                .map(|engine| engine.id.as_str())
                .collect::<Vec<_>>(),
            [ids[0].as_str(), ids[1].as_str()]
        );
        assert_eq!(
            (engines[0].figure.as_str(), engines[0].fill),
            ("15,0", Some(15.0))
        );
        assert_eq!(
            engines[0].span,
            Some(Reach {
                from: 25.0,
                width: 50.0
            })
        );
        assert_eq!(engines[1].fill, Some(100.0));
        let rested = engines_at(
            &[(&ids[0], Some(0.0)), (&ids[1], Some(0.0))],
            &[
                (&ids[0], &some(&[0.0, 0.0, 0.0])),
                (&ids[1], &some(&[0.0, 4.5, 0.0])),
            ],
        );
        assert_eq!(
            rested
                .iter()
                .map(|engine| engine.rested)
                .collect::<Vec<_>>(),
            [true, false]
        );
        assert_eq!(
            rested[1].span,
            Some(Reach {
                from: 0.0,
                width: 4.5
            })
        );
        let busy = engines_at(&[(&ids[0], Some(7.0)), (&ids[1], Some(0.0))], &[]);
        assert_eq!(
            busy.iter().map(|engine| engine.rested).collect::<Vec<_>>(),
            [false, true]
        );
        let woke = engines_at(
            &[(&ids[0], Some(7.0)), (&ids[1], Some(0.0))],
            &[(&ids[0], &some(&[0.0, 0.0]))],
        );
        assert!(!woke[0].rested);
        let written = engines_at(&[(&ids[0], Some(0.04)), (&ids[1], Some(0.06))], &[]);
        assert_eq!(
            written
                .iter()
                .map(|engine| (engine.figure.as_str(), engine.rested))
                .collect::<Vec<_>>(),
            [("0,0", true), ("0,1", false)]
        );
        let quiet = engines_at(&[(&ids[0], None)], &[]);
        assert_eq!(
            quiet
                .iter()
                .map(|engine| (engine.figure.as_str(), engine.rested, engine.fill))
                .collect::<Vec<_>>(),
            [("–", false, None), ("–", false, None)]
        );
        let rested_quiet = engines_at(&[(&ids[0], None)], &[(&ids[0], &some(&[0.0, 0.0]))]);
        assert!(rested_quiet[0].rested);
        let empty = Frame::of(&[]);
        let none = hours(&[]);
        assert_eq!(
            engines_of(
                Some(&an_adapter(json!({}), json!({}))),
                &empty.look(),
                &|id: &str| none.readings(id),
                words
            )
            .len(),
            0
        );
        let nothing = |id: &str| none.readings(id);
        assert_eq!(engines_of(None, &empty.look(), &nothing, words).len(), 0);
        // The two parts, in the driver's order.
        let five: Vec<String> = (0..5).map(|at| format!("{P}/load/e{at}")).collect();
        let readings: Vec<(&str, Option<f64>)> = five
            .iter()
            .enumerate()
            .map(|(at, id)| {
                (
                    id.as_str(),
                    Some(if at % 2 == 0 {
                        0.0
                    } else {
                        20.0 + f64::from(u8::try_from(at).unwrap_or(0))
                    }),
                )
            })
            .collect();
        let frame = Frame::of(&readings);
        let all = engines_of(
            Some(&an_adapter(json!({ "engines": five }), json!({}))),
            &frame.look(),
            &nothing,
            words,
        );
        let (shown, rested) = folded_of(&all);
        assert_eq!(
            shown
                .iter()
                .map(|engine| engine.id.as_str())
                .collect::<Vec<_>>(),
            [five[1].as_str(), five[3].as_str()]
        );
        assert_eq!(
            rested
                .iter()
                .map(|engine| engine.id.as_str())
                .collect::<Vec<_>>(),
            [five[0].as_str(), five[2].as_str(), five[4].as_str()]
        );
        // What they covered between them.
        let covered = engines_at(
            &[],
            &[
                (&ids[0], &some(&[0.2, 39.4])),
                (&ids[1], &some(&[0.0, 2.0])),
            ],
        );
        assert_eq!(engine_range_of(&covered, words).as_deref(), Some("0 – 39"));
        assert_eq!(engine_range_of(&engines_at(&[], &[]), words), None);
        // The room of "100,0".
        let figures = |now: &[(&str, Option<f64>)]| engine_figures_of(&engines_at(now, &[]), words);
        assert_eq!(figures(&[(&ids[0], Some(7.2)), (&ids[1], Some(3.1))]), 5);
        assert_eq!(figures(&[(&ids[0], Some(12.0)), (&ids[1], Some(3.1))]), 5);
        assert_eq!(figures(&[(&ids[0], Some(100.0)), (&ids[1], Some(0.0))]), 5);
        assert_eq!(figures(&[(&ids[0], None)]), 5);
        assert_eq!(engine_figures_of(&[], words), 5);
        assert_eq!(figures(&[(&ids[0], Some(250.0)), (&ids[1], Some(0.0))]), 5);
        assert_eq!(figures(&[(&ids[0], Some(1000.0)), (&ids[1], Some(0.0))]), 7);
    }

    #[test]
    fn the_share_of_the_shared_memory_in_use() {
        assert!((share_of(Some(2000.0), Some(8000.0)).unwrap_or(0.0) - 25.0).abs() < 1e-5);
        assert_eq!(share_of(None, Some(8000.0)), None);
        assert_eq!(share_of(Some(2000.0), None), None);
        assert_eq!(share_of(Some(2000.0), Some(0.0)), None);
        assert_eq!(share_of(Some(0.0), Some(0.0)), None);
        assert_eq!(share_of(Some(9000.0), Some(8000.0)), Some(100.0));
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the cases of one question, one after the other"
    )]
    fn the_memory_a_unit_holds() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let used = format!("{P}/data/shared-used");
        let total = format!("{P}/data/shared-total");
        let own = format!("{P}/data/dedicated-used");
        assert!(any_memory_of(Some(&an_adapter(
            json!({ "shared_used": "gpu/intel/0/data/shared" }),
            json!({})
        ))));
        assert!(any_memory_of(Some(&an_adapter(
            json!({ "dedicated_used": "gpu/nvidia/0/data/own" }),
            json!({})
        ))));
        assert!(!any_memory_of(Some(&an_adapter(json!({}), json!({})))));
        assert!(!any_memory_of(None));
        let memory = |adapter: &GraphicsInfo,
                      now: &[(&str, Option<f64>)],
                      record: &[(&str, &[Option<f64>])]| {
            let frame = Frame::of(now);
            let hours = hours(record);
            memory_of(
                Some(adapter),
                &frame.look(),
                &|id: &str| hours.readings(id),
                words,
            )
        };
        let scaled = memory(
            &integrated(),
            &[(&used, Some(2.0 * GIB)), (&total, Some(8.0 * GIB))],
            &[(&used, &some(&[GIB, 4.0 * GIB]))],
        );
        assert_eq!(scaled.scale, Some(words.memory_scale("8,0 GiB")));
        let shared = &scaled.rows[0];
        assert_eq!(
            (shared.key, shared.name.as_str(), shared.why.as_deref()),
            (
                "shared",
                words.shared_memory(),
                Some(words.shared_memory_why())
            )
        );
        assert_eq!(
            (shared.figure.as_str(), shared.si.as_str(), shared.fill),
            ("2,0", "GiB", Some(25.0))
        );
        assert_eq!(
            shared.span,
            Some(Reach {
                from: 12.5,
                width: 37.5
            })
        );
        assert_eq!(shared.range, None);
        assert_eq!(
            shared.about,
            "Geteilter Speicher: 2,0 GiB von 8,0 GiB, 25 % belegt"
        );
        let unscaled = memory(
            &integrated(),
            &[(&own, Some(99.0 * MIB))],
            &[(&own, &some(&[93.0 * MIB, 121.0 * MIB]))],
        );
        let dedicated = &unscaled.rows[1];
        assert_eq!(
            (
                dedicated.key,
                dedicated.name.as_str(),
                dedicated.figure.as_str(),
                dedicated.si.as_str()
            ),
            ("dedicated", words.dedicated_memory(), "99", "MiB")
        );
        assert_eq!((dedicated.fill, dedicated.span), (None, None));
        assert_eq!(
            dedicated.range.as_deref(),
            Some("letzte Stunde 93 MiB – 121 MiB")
        );
        let alone = memory(
            &an_adapter(json!({ "shared_used": used }), json!({})),
            &[(&used, Some(2.0 * GIB))],
            &[(&used, &some(&[GIB, 3.0 * GIB]))],
        );
        assert_eq!(alone.scale, None);
        assert_eq!((alone.rows[0].fill, alone.rows[0].span), (None, None));
        assert_eq!(
            alone.rows[0].range.as_deref(),
            Some("letzte Stunde 1,0 GiB – 3,0 GiB")
        );
        assert_eq!(alone.rows[0].about, "Geteilter Speicher: 2,0 GiB");
        let nought = memory(
            &integrated(),
            &[(&used, Some(0.0)), (&total, Some(0.0))],
            &[],
        );
        assert_eq!(nought.scale, None);
        assert_eq!(nought.rows[0].fill, None);
        let silent = memory(&integrated(), &[(&used, None), (&own, None)], &[]);
        assert_eq!(
            silent
                .rows
                .iter()
                .map(|row| (
                    row.key,
                    row.figure.as_str(),
                    row.si.as_str(),
                    row.silent,
                    row.range.clone()
                ))
                .collect::<Vec<_>>(),
            [
                ("shared", "–", "", true, None),
                ("dedicated", "–", "", true, None)
            ]
        );
        assert_eq!(memory(&card(), &[], &[]), Memory::default());
        // The room of the longest figure the scale can show.
        let figures = |shared: Option<f64>, dedicated: Option<f64>| {
            memory(
                &integrated(),
                &[
                    (&used, shared),
                    (&total, Some(8.0 * GIB)),
                    (&own, dedicated),
                ],
                &[],
            )
            .figures
        };
        assert_eq!(figures(Some(99.0 * MIB), Some(99.0 * MIB)), 5);
        assert_eq!(figures(Some(100.0 * MIB), Some(121.0 * MIB)), 5);
        assert_eq!(figures(Some(1000.0 * MIB), None), 5);
        assert_eq!(figures(Some(GIB - 1.0), None), 5);
        assert_eq!(figures(Some(2.0 * GIB), None), 5);
        assert_eq!(figures(None, None), 5);
        let rows = memory(
            &integrated(),
            &[
                (&used, Some(GIB - 1.0)),
                (&total, Some(8.0 * GIB)),
                (&own, Some(99.0 * MIB)),
            ],
            &[],
        )
        .rows;
        assert_eq!(
            rows.iter()
                .map(|row| format!("{} {}", row.figure, row.si))
                .collect::<Vec<_>>(),
            ["1.024 MiB", "99 MiB"]
        );
        let ends = |amount: f64| {
            memory(
                &integrated(),
                &[(&used, Some(0.0)), (&total, Some(amount))],
                &[],
            )
            .figures
        };
        assert_eq!(ends(128.0 * GIB), 5);
        assert_eq!(ends(1024.0 * GIB), 7);
        assert_eq!(ends(512.0 * MIB), 5);
        let both = memory(
            &an_adapter(
                json!({ "shared_used": used, "dedicated_used": own }),
                json!({}),
            ),
            &[(&used, Some(2.0 * GIB)), (&own, Some(99.0 * MIB))],
            &[],
        );
        assert_eq!(both.scale, None);
        assert_eq!(
            both.rows
                .iter()
                .map(|row| row.figure.as_str())
                .collect::<Vec<_>>(),
            ["2,0", "99"]
        );
        assert_eq!(both.figures, 3);
        assert_eq!(
            memory(
                &an_adapter(json!({ "dedicated_used": own }), json!({})),
                &[(&own, None)],
                &[]
            )
            .figures,
            1
        );
        let longer = memory(
            &integrated(),
            &[
                (&used, Some(100.0 * MIB)),
                (&total, Some(512.0 * MIB)),
                (&own, Some(1024.0 * GIB)),
            ],
            &[],
        );
        assert_eq!(longer.rows[1].figure, "1.024,0");
        assert_eq!(longer.figures, 7);
    }

    #[test]
    fn what_a_unit_reports_that_has_no_place_of_its_own() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let sensors = vec![
            sensor("gpu/nvidia/0/temp/core", "temperature", "GPU Core"),
            sensor("gpu/nvidia/0/fan/0", "speed", "GPU Fan"),
            sensor("gpu/nvidia/0/temp/memory", "temperature", "GPU Memory"),
            sensor("gpu/nvidia/01/temp/core", "temperature", "GPU Core"),
        ];
        let values = some(&[61.0, 1200.0, 58.0, 40.0]);
        let look = Look::of(&sensors, &values);
        let extras = extras_of(Some(&card()), &sensors, &named_of(Some(&card())), &look);
        let memory = Extra {
            id: "gpu/nvidia/0/temp/memory".to_owned(),
            name: "Memory".to_owned(),
            kind: "temperature".to_owned(),
        };
        assert_eq!(extras, std::slice::from_ref(&memory));
        assert!(
            band_of(Some(&card()), words)
                .iter()
                .any(|entry| entry.id == "gpu/nvidia/0/fan/0")
        );
        assert_eq!(more_of(Some(&card()), &extras, words), [memory]);
        assert_eq!(more_of(Some(&card()), &[], words).len(), 0);
        let voltage = Extra {
            id: format!("{P}/volt/core"),
            name: words.kind_label("voltage").to_owned(),
            kind: "voltage".to_owned(),
        };
        let volted = an_adapter(
            with(json!({ "voltage": format!("{P}/volt/core") })),
            json!({}),
        );
        let board = Extra {
            id: format!("{P}/temp/board"),
            name: "Board".to_owned(),
            kind: "temperature".to_owned(),
        };
        assert_eq!(
            more_of(Some(&volted), std::slice::from_ref(&board), words),
            [voltage.clone(), board]
        );
        assert_eq!(more_of(Some(&volted), &[], words), [voltage]);
        let six = an_adapter(
            with(
                json!({ "temperature": format!("{P}/temp/core"), "fan_speed": format!("{P}/fan/0") }),
            ),
            json!({}),
        );
        assert_eq!(
            more_of(Some(&six), &[], words),
            [Extra {
                id: format!("{P}/clock/core"),
                name: words.kind_label("clock").to_owned(),
                kind: "clock".to_owned(),
            }]
        );
        let five = an_adapter(
            with(json!({ "temperature": format!("{P}/temp/core") })),
            json!({}),
        );
        assert_eq!(more_of(Some(&five), &[], words).len(), 0);
        assert_eq!(more_of(Some(&integrated()), &[], words).len(), 0);
        assert_eq!(more_of(None, &[], words).len(), 0);
    }

    #[test]
    fn how_many_groups_stand_in_a_row() {
        #[expect(clippy::cast_precision_loss, reason = "four groups")]
        let wide = |count: usize| count as f32 * ROW_LEAST + (count as f32 - 1.0);
        assert_eq!(abreast_of(0.0, 4), 1);
        assert_eq!(abreast_of(4000.0, 1), 1);
        assert_eq!(abreast_of(4000.0, 0), 1);
        assert_eq!(abreast_of(wide(2), 2), 2);
        assert_eq!(abreast_of(wide(3), 3), 3);
        assert_eq!(abreast_of(wide(4), 4), 4);
        assert_eq!(abreast_of(4000.0, 2), 2);
        assert_eq!(abreast_of(wide(2) - 1.0, 2), 1);
        assert_eq!(abreast_of(wide(3) - 1.0, 3), 2);
        assert_eq!(abreast_of(wide(2), 3), 2);
        assert_eq!(abreast_of(wide(3), 4), 2);
        assert_eq!(abreast_of(wide(4) - 1.0, 4), 2);
        assert_eq!(abreast_of(wide(2) - 1.0, 4), 1);
        assert_eq!(last_span_of(3, 2), 2);
        assert_eq!(last_span_of(4, 2), 1);
        assert_eq!(last_span_of(3, 3), 1);
        assert_eq!(last_span_of(3, 1), 1);
        assert_eq!(last_span_of(2, 2), 1);
        assert_eq!(last_span_of(1, 1), 1);
    }

    #[test]
    fn the_chart_and_its_switch() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let charts = charts_of(&band_of(Some(&integrated()), words), words);
        assert_eq!(
            charts
                .iter()
                .map(|chart| (chart.key.word(), chart.label.as_str()))
                .collect::<Vec<_>>(),
            [
                ("load", words.graphics_load()),
                ("power", words.kind_label("power")),
                ("clock", words.kind_label("clock")),
                ("memory", words.shared_memory())
            ]
        );
        let unit = integrated();
        let headline = headline_id_of(Some(&unit));
        assert_eq!(
            chart_of(&charts, None, headline).map(|chart| chart.key),
            Some(BandKey::Load)
        );
        let card_charts = charts_of(&band_of(Some(&card()), words), words);
        assert_eq!(
            card_charts
                .iter()
                .map(|chart| chart.key)
                .collect::<Vec<_>>(),
            [BandKey::Temperature, BandKey::Speed]
        );
        let card_unit = card();
        let card_headline = headline_id_of(Some(&card_unit));
        assert_eq!(
            chart_of(&card_charts, None, card_headline).map(|chart| chart.key),
            Some(BandKey::Temperature)
        );
        assert_eq!(
            chart_of(&card_charts, Some(BandKey::Speed), card_headline)
                .map(|chart| chart.id.as_str()),
            Some("gpu/nvidia/0/fan/0")
        );
        let both = an_adapter(
            with(json!({ "temperature": format!("{P}/temp/core") })),
            json!({}),
        );
        assert_eq!(band_of(Some(&both), words)[0].key, BandKey::Temperature);
        let both_charts = charts_of(&band_of(Some(&both), words), words);
        assert_eq!(
            chart_of(&both_charts, None, headline_id_of(Some(&both))).map(|chart| chart.key),
            Some(BandKey::Load)
        );
        assert_eq!(
            chart_of(&charts, Some(BandKey::Clock), headline).map(|chart| chart.id.as_str()),
            Some("gpu/intel/0/clock/core")
        );
        assert_eq!(
            chart_of(&charts, Some(BandKey::Temperature), headline).map(|chart| chart.key),
            Some(BandKey::Load)
        );
        assert_eq!(chart_of(&[], Some(BandKey::Load), None), None);
        assert_eq!(charts[0].range, Some((0.0, 100.0)));
        assert!(charts[1..].iter().all(|chart| chart.range.is_none()));
        assert_eq!(charts[0].series, words.load_total());
        assert_eq!(charts[1].series, words.kind_label("power"));
        assert!((charts[3].floor - 256.0 * MIB).abs() < f64::EPSILON);
        assert!((charts[2].floor - floor_of("clock")).abs() < f64::EPSILON);
        assert!(charts.iter().all(|chart| chart.base == Some(0.0)));
        assert_eq!(
            card_charts
                .iter()
                .map(|chart| (chart.key, chart.base, chart.range))
                .collect::<Vec<_>>(),
            [
                (BandKey::Temperature, None, None),
                (BandKey::Speed, Some(0.0), None)
            ]
        );
    }

    #[test]
    fn a_reading_with_its_unit_as_this_page_writes_one() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        assert_eq!(said(Some(1150.0), "clock", words), "1.150 MHz");
        assert_eq!(said(Some(676.0 * MIB), "data", words), "676 MiB");
        assert_eq!(said(Some(1.1 * GIB), "data", words), "1,1 GiB");
        assert_eq!(said(None, "data", words), "–");
        assert_eq!(said(None, "load", words), "–");
    }

    fn strip(adapter: &GraphicsInfo, words: &dyn Words) -> Vec<(String, String)> {
        facts_of(Some(adapter), words)
            .into_iter()
            .map(|fact| (fact.name, fact.value))
            .collect()
    }

    fn pairs(entries: &[(&str, &str)]) -> Vec<(String, String)> {
        entries
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the cases of one question, one after the other"
    )]
    fn what_is_looked_up_in_the_strip_at_the_foot() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        assert_eq!(
            strip(&integrated(), words),
            pairs(&[
                (words.vendor(), "Intel"),
                (words.pci_id(), "8086:7D55"),
                (words.source_load_memory(), words.d3dkmt()),
                (words.kind_label("power"), "IntelMSR"),
                (words.kind_label("clock"), "ControlLib.dll"),
                (words.graphics_unreported(), "Temperatur und Spannung"),
            ])
        );
        let facts = facts_of(Some(&integrated()), words);
        let why = |key: &str| {
            facts
                .iter()
                .find(|fact| fact.key == key)
                .and_then(|fact| fact.why.clone())
        };
        assert_eq!(why("vendor"), None);
        assert_eq!(why("pci"), None);
        assert!(why("kernel").is_some() && why("power").is_some() && why("library").is_some());
        assert_eq!(why("unreported"), None);
        let all = an_adapter(
            with(
                json!({ "temperature": format!("{P}/temp/core"), "voltage": format!("{P}/volt/core") }),
            ),
            json!({ "power_module": { "name": "IntelMSR", "release": "0.2.11" }, "library": "ControlLib.dll" }),
        );
        assert!(
            facts_of(Some(&all), words)
                .iter()
                .all(|fact| fact.key != "unreported")
        );
        assert_eq!(
            facts.iter().filter(|fact| fact.key == "unreported").count(),
            1
        );
        // The power not read, and why.
        let unmoduled = an_adapter(
            json!({ "total": format!("{P}/load/total") }),
            json!({ "library": "ControlLib.dll" }),
        );
        let power = facts_of(Some(&unmoduled), words)
            .into_iter()
            .find(|fact| fact.key == "power")
            .unwrap_or_else(|| panic!("power"));
        assert_eq!(
            (power.value.as_str(), power.words, power.why.as_deref()),
            (words.not_read(), true, Some(words.power_needs_pawnio()))
        );
        // The library not loaded.
        let unlibrary = an_adapter(json!({ "total": format!("{P}/load/total") }), json!({}));
        let library = facts_of(Some(&unlibrary), words)
            .into_iter()
            .find(|fact| fact.key == "library")
            .unwrap_or_else(|| panic!("library"));
        let three = ["clock", "temperature", "voltage"].map(|kind| words.kind_label(kind));
        assert_eq!(
            (library.name.as_str(), library.value.as_str(), library.words),
            (words.source_telemetry(), words.not_loaded(), true)
        );
        assert_eq!(library.why, Some(words.library_missing(&three)));
        assert!(
            facts_of(Some(&unlibrary), words)
                .iter()
                .all(|fact| fact.key != "unreported")
        );
        // A card: nobody asks it for more.
        assert_eq!(
            strip(&card(), words),
            pairs(&[
                (words.vendor(), "NVIDIA"),
                (words.pci_id(), words.not_read()),
                ("Temperatur und Drehzahl", "nvapi64.dll"),
                (words.graphics_rest(), words.not_read()),
            ])
        );
        let card_facts = facts_of(Some(&card()), words);
        assert_eq!(
            card_facts.last().and_then(|fact| fact.why.as_deref()),
            Some(words.card_read_so_far())
        );
        assert!(card_facts.iter().all(|fact| fact.key != "power"));
        let pci = &facts_of(Some(&unlibrary), words)[1];
        assert_eq!(
            (pci.name.as_str(), pci.value.as_str(), pci.words),
            (words.pci_id(), words.not_reported(), true)
        );
        assert_eq!(
            facts
                .iter()
                .map(|fact| (fact.key, fact.words))
                .collect::<Vec<_>>(),
            [
                ("vendor", true),
                ("pci", false),
                ("kernel", false),
                ("power", false),
                ("library", false),
                ("unreported", true)
            ]
        );
        assert_eq!(facts_of(None, words).len(), 0);
    }

    fn limited(throttle: Option<f64>, highest: Option<f64>) -> GraphicsInfo {
        let mut card = card();
        #[expect(clippy::cast_possible_truncation, reason = "whole degrees")]
        {
            card.throttle_celsius = throttle.map(|value| value as f32);
            card.highest_celsius = highest.map(|value| value as f32);
        }
        card
    }

    #[test]
    fn where_a_card_s_driver_says_it_throttles() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let gtx = limited(Some(83.0), Some(92.0));
        assert_eq!(
            strip(&gtx, words),
            pairs(&[
                (words.vendor(), "NVIDIA"),
                (words.pci_id(), words.not_read()),
                (words.graphics_throttles(), "83 °C"),
                ("Temperatur und Drehzahl", "nvapi64.dll"),
                (words.graphics_rest(), words.not_read()),
            ])
        );
        let throttle = facts_of(Some(&gtx), words)
            .into_iter()
            .find(|fact| fact.key == "throttle")
            .unwrap_or_else(|| panic!("throttle"));
        assert!(!throttle.words);
        let why = throttle.why.unwrap_or_default();
        assert_eq!(why, words.graphics_throttles_why(Some(92.0)));
        assert!(why.contains("92 °C") && why.contains("82 °C") && why.contains("Windows"));
        let only = facts_of(Some(&limited(Some(83.0), None)), words)
            .into_iter()
            .find(|fact| fact.key == "throttle")
            .and_then(|fact| fact.why)
            .unwrap_or_default();
        assert_eq!(only, words.graphics_throttles_why(None));
        assert!(only.contains("Windows") && !only.contains("°C"));
        for adapter in [card(), integrated(), limited(None, Some(92.0))] {
            assert!(
                facts_of(Some(&adapter), words)
                    .iter()
                    .all(|fact| fact.key != "throttle")
            );
        }
    }

    #[test]
    fn where_a_card_s_driver_says_it_throttles_in_fahrenheit() {
        let speech = Speech::new(Locale::restore(Some("de"), Some("fahrenheit"), "de-DE"));
        let words: &dyn Words = &*speech;
        let throttle = facts_of(Some(&limited(Some(83.0), Some(92.0))), words)
            .into_iter()
            .find(|fact| fact.key == "throttle")
            .unwrap_or_else(|| panic!("throttle"));
        assert_eq!(throttle.value, "181,4 °F");
        let why = throttle.why.unwrap_or_default();
        for said in ["197,6 °F", "179,6 °F", "18 °F"] {
            assert!(why.contains(said), "{said} in {why}");
        }
        assert!(!why.contains("°C"));
    }

    #[test]
    fn an_nvidia_card_with_a_load() {
        const C: &str = "gpu/nvidia/0";
        let speech = speech();
        let words: &dyn Words = &*speech;
        let gt = an_adapter(
            json!({
                "total": format!("{C}/load/total"),
                "engines": [format!("{C}/load/3d"), format!("{C}/load/copy")],
                "shared_used": format!("{C}/data/shared-used"),
                "shared_total": format!("{C}/data/shared-total"),
                "dedicated_used": format!("{C}/data/dedicated-used"),
                "dedicated_total": format!("{C}/data/dedicated-total"),
                "clock": format!("{C}/clock/core"),
                "temperature": format!("{C}/temp/core"),
                "voltage": format!("{C}/volt/core"),
            }),
            json!({
                "vendor": "nvidia", "name": "NVIDIA GeForce GT 1030", "integrated": false,
                "prefix": C, "pci": "10DE:1D01", "library": "nvapi64.dll",
            }),
        );
        assert_eq!(headline_id_of(Some(&gt)), Some("gpu/nvidia/0/temp/core"));
        assert_eq!(
            headline_id_of(Some(&integrated())),
            Some("gpu/intel/0/load/total")
        );
        let band = band_of(Some(&gt), words);
        let memory = band
            .iter()
            .find(|entry| entry.key == BandKey::Memory)
            .unwrap_or_else(|| panic!("memory"));
        assert_eq!(
            (memory.id.as_str(), memory.label.as_str()),
            ("gpu/nvidia/0/data/dedicated-used", words.dedicated_memory())
        );
        assert_eq!(
            band.iter()
                .map(|entry| entry.key.word())
                .collect::<Vec<_>>(),
            ["temperature", "load", "clock", "memory"]
        );
        let frame = Frame::of(&[
            (&format!("{C}/data/dedicated-used"), Some(616.0 * MIB)),
            (&format!("{C}/data/dedicated-total"), Some(2.0 * GIB)),
            (&format!("{C}/data/shared-used"), Some(57.0 * MIB)),
            (&format!("{C}/data/shared-total"), Some(8.0 * GIB)),
        ]);
        let none = hours(&[]);
        let held = memory_of(
            Some(&gt),
            &frame.look(),
            &|id: &str| none.readings(id),
            words,
        );
        assert_eq!(
            held.rows.iter().map(|row| row.key).collect::<Vec<_>>(),
            ["dedicated", "shared"]
        );
        assert!((held.rows[0].fill.unwrap_or(0.0) - 30.08).abs() < 0.05);
        assert!(held.rows[0].about.contains("2,0 GiB"));
        let scale = held.scale.unwrap_or_default();
        assert!(scale.contains(words.dedicated_memory()) && scale.contains(words.shared_memory()));
        let facts = facts_of(Some(&gt), words);
        let value = |key: &str| {
            facts
                .iter()
                .find(|fact| fact.key == key)
                .map(|fact| fact.value.clone())
        };
        assert_eq!(value("power"), None);
        assert!(value("unreported").unwrap_or_default().contains("Leistung"));
        assert_eq!(value("kernel").as_deref(), Some(words.d3dkmt()));
        assert_eq!(value("rest"), None);
        assert_eq!(value("pci").as_deref(), Some("10DE:1D01"));
        assert!(named_of(Some(&gt)).contains("gpu/nvidia/0/data/dedicated-total"));
    }

    /// Standing still for a floor above
    /// nought promises a turning fan only where the card measures one.
    #[test]
    fn standing_still_for_a_floor_above_nought() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let measured = words.cooler_standing(false, true, true);
        let unmeasured = words.cooler_standing(false, true, false);
        assert_eq!(unmeasured.0, measured.0);
        assert_ne!(unmeasured.1, measured.1);
        assert_eq!(
            words.cooler_standing(true, true, false),
            words.cooler_standing(true, true, true)
        );
    }

    #[test]
    fn a_card_s_coolers_stand_by_their_controls() {
        let control = |id: &str, writable: bool, writing: Option<&str>| -> ControlInfo {
            serde_json::from_value(json!({
                "id": id, "name": "GPU Fan 1", "min_duty": 30, "supports_zero": false,
                "stopping_needs_release": true, "writable": writable, "writing": writing,
            }))
            .unwrap_or_else(|error| panic!("{error}"))
        };
        let read = control("gpu/nvidia/0/cooler/0", false, None);
        let waits = control("gpu/nvidia/0/cooler/0", false, Some("unproven"));
        let proven = control("gpu/nvidia/0/cooler/0", true, None);
        let board = control("lpc/nct6779d/pwm/0", false, Some("unproven"));
        assert_eq!(coolers_stand(&[]), None);
        assert_eq!(coolers_stand(&[&read]), Some(CoolersStand::Read));
        assert_eq!(coolers_stand(&[&waits]), Some(CoolersStand::Unproven));
        assert_eq!(
            coolers_stand(&[&proven, &waits]),
            Some(CoolersStand::Writable)
        );
        assert!(proof_opens_writing(&waits));
        assert!(!proof_opens_writing(&board));
        let controls = [read, board, control("gpu/nvidia/01/cooler/0", false, None)];
        assert_eq!(coolers_of(Some(&card()), &controls).len(), 1);
        assert_eq!(coolers_of(None, &controls).len(), 0);
    }
}
