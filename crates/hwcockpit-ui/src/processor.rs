// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The shapes the processor's page is drawn from, and the ways it says a
//! reading.
//!
//! [`drawn_of`] works out everything the row of readings and the groups of
//! the cores are drawn from, once per frame and in one reckoning: the span
//! behind every bar is read over the whole hour, and four measurements of as
//! many as sixteen cores is sixty-four columns of a few thousand readings
//! each. Beside it the rule's state ([`rule_of`]), the chip's limit
//! ([`limits_of`], [`limit_why_of`]), the power facts, the regulator's and
//! the SMU table's rows, the width a group wants ([`fold_of`]) and how many
//! stand abreast ([`columns_of`]), and the lines and moments across the
//! processor's hour ([`hour_marks_of`], [`power_moments_of`]).
//!
//! Arithmetic and words only; the page (`pages/processor.rs`) draws. The
//! overview asks [`temperature_end_of`], [`hour_scale_of`] and
//! [`figure_room_of`] too, so that the two cannot draw the same cores against
//! different ends.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use hwcockpit_ipc::{EmergencyInfo, PowerPlanInfo, ProcessorInfo, SystemStatus, ValueQuality};

use crate::charts::chart::{Mark, Tone};
use crate::charts::history::{Readings, min_span};
use crate::charts::hourchart::{HourChart, hour_chart_of};
use crate::charts::marks::Moment;
use crate::charts::spark::{Frame, Hour, Scale};
use crate::cores::{CoreClass, core_classes};
use crate::emergency::Hold;
use crate::extent::{Extent, across, along, extent, extent_of, steps};
use crate::look::Palette;
use crate::quality::last_of;
use crate::words::{GroupShape, Words};

/// The box the hour of a headline reading is worked out in (`SPARK`): 240 by
/// 34, 3 kept clear, condensed to some 120 columns. Drawn 40 px high, the
/// picture stretched to the room and its line keeping its width.
pub(crate) const SPARK: Frame = Frame {
    width: 240.0,
    height: 34.0,
    pad: 3.0,
    points: 120.0,
};

/// The scale the hour behind a field is drawn on, by its kind
/// (`hour_scale_of`, decided on 2026-10-11): a quantity that has a nought
/// stands on it at the lower edge - a load against a hundred, an amount
/// against `whole` where the caller has it, the rest against the hour's own
/// highest -, and a temperature, which has no nought to stand on, is hung
/// round its own readings as before.
pub(crate) fn hour_scale_of(kind: &str, whole: Option<f64>) -> Option<Scale> {
    match kind {
        "load" => Some(Scale {
            from: 0.0,
            to: Some(100.0),
        }),
        "power" | "clock" | "data" | "speed" | "voltage" => Some(Scale {
            from: 0.0,
            to: whole,
        }),
        _ => None,
    }
}

/// One fact of an hour in words: its name and its value (`{ name, value }`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fact {
    pub(crate) name: String,
    pub(crate) value: String,
}

/// What of an hour's three facts is said beside its chart: the mean, where
/// the chart's axis says the lowest and the highest; all three where the hour
/// has no chart.
pub(crate) fn facts_in_words(three: Vec<Fact>, chart: &HourChart, words: &dyn Words) -> Vec<Fact> {
    if chart.axis.is_none() {
        three
    } else {
        three
            .into_iter()
            .filter(|fact| fact.name == words.span_mean())
            .collect()
    }
}

/// One line of the rule a band is read against (`GroupMark`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GroupMark {
    pub(crate) value: f64,
    /// How far up the band, in per cent, from the floor as the columns are.
    pub(crate) share: f64,
    /// Whether the line carries its number, or stands too near the top.
    pub(crate) said: bool,
    pub(crate) figure: String,
}

/// The throttling point as a mark on the temperature scale (`ScaleMark`,
/// ADR-0150): no figure on the picture - the group's sentence names it -
/// and its name and degrees for the tip of the line.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ScaleMark {
    pub(crate) value: f64,
    pub(crate) share: f64,
    /// "Drosselpunkt 92 °C".
    pub(crate) said: String,
}

/// One core in one group, the same core in all four by its place
/// (`GroupRow`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GroupRow {
    pub(crate) id: String,
    /// "#3".
    pub(crate) label: String,
    /// 3, for the foot of a column in a band.
    pub(crate) number: usize,
    /// The core's class, on the clock group alone (ADR-0050).
    pub(crate) grade: Option<CoreClass>,
    /// What the layout calls the core, where that is not the label: for a
    /// screen reader.
    pub(crate) name: Option<String>,
    /// The core's name and its reading, for the tip of either shape.
    pub(crate) about: String,
    pub(crate) value: Option<f64>,
    /// The reading in words, or a dash.
    pub(crate) figure: String,
    /// How far the solid part of a row's bar reaches, in per cent.
    pub(crate) fill: Option<f64>,
    /// How far up its lane a column stands, held above a floor of its own.
    pub(crate) share: Option<f64>,
    /// Where the lighter part of a row's bar begins and how wide it is, in
    /// per cent: the lowest and the highest of the hour.
    pub(crate) span: Option<(f64, f64)>,
}

/// The ink a measurement is drawn in: a step of the palette, or the second
/// ink of a reading that heads no group (`UNCOLOURED`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ink {
    /// The `n`th of the series' colours (`look::SERIES`), from one.
    Series(usize),
    /// `ink_dim`.
    Uncoloured,
}

impl Ink {
    pub(crate) fn colour(self, palette: &Palette) -> egui::Color32 {
        match self {
            Self::Series(step) => palette.series[step.clamp(1, 4) - 1],
            Self::Uncoloured => palette.ink_dim,
        }
    }
}

/// One group of the cores: the same cores read one way, with the scale its
/// bars stand on and what that scale is, in words (`Group`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Group {
    /// Which measurement: `temperature`, `clock`, `load`, `voltage`, `power`.
    pub(crate) key: &'static str,
    pub(crate) name: String,
    /// The sheet beside the name, where the name alone would mislead.
    pub(crate) why: Option<String>,
    pub(crate) tone: Ink,
    pub(crate) si: String,
    /// Whether the scale has an upper end; without one no bar is drawn and
    /// the group keeps its rows while the others are bands.
    pub(crate) scaled: bool,
    pub(crate) marks: Vec<GroupMark>,
    pub(crate) throttle: Option<ScaleMark>,
    /// The scale in words, for the sentence in the group's head.
    pub(crate) scale: String,
    /// What the cores covered this hour.
    pub(crate) range: Option<String>,
    /// How many characters the column of figures is held to.
    pub(crate) figures: usize,
    pub(crate) rows: Vec<GroupRow>,
}

/// One chiplet, as its card says it (`Chiplet`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Chiplet {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) value: Option<f64>,
}

/// A reading written on this page, without its unit: the clock in gigahertz,
/// every other kind as the window writes it.
pub(crate) fn figure_of(value: f64, kind: &str, words: &dyn Words) -> String {
    if kind == "clock" {
        words.gigahertz_figure(value)
    } else {
        words.reading(Some(value), kind)
    }
}

/// The unit that figure is in.
pub(crate) fn si_of(kind: &str, words: &dyn Words) -> String {
    if kind == "clock" {
        words.si_gigahertz().to_owned()
    } else {
        words.unit(kind, None)
    }
}

/// A reading with its unit, or a dash and nothing else (`said`).
pub(crate) fn said(value: Option<f64>, kind: &str, words: &dyn Words) -> String {
    match value {
        None => words.reading(None, kind),
        Some(value) => format!("{} {}", figure_of(value, kind, words), si_of(kind, words))
            .trim()
            .to_owned(),
    }
}

/// How many characters a column of figures is held to: the longest of the
/// scale's ends and of what stands in it now, counted by character
/// (`figure_room_of`).
pub(crate) fn figure_room_of(scale: &[String], shown: &[String]) -> usize {
    scale
        .iter()
        .chain(shown)
        .map(|figure| figure.chars().count())
        .max()
        .unwrap_or(0)
}

/// Where a temperature scale starts (`SCALE_FROM`).
const SCALE_FROM: f64 = 30.0;

/// How many parts a band's rule tries to cut its scale into (`BAND_PARTS`).
const BAND_PARTS: u32 = 5;

/// The share of a band a column is drawn at at the least (`BAND_MIN_SHARE`).
const BAND_MIN_SHARE: f64 = 4.0;

/// How close to the ceiling a line may stand and keep its number
/// (`BAND_MARK_CLEAR`).
const BAND_MARK_CLEAR: f64 = 0.12;

/// Where a temperature scale of the cores ends, and what stands on it as a
/// mark (`TemperatureEnd`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct TemperatureEnd {
    pub(crate) ceiling: Option<f64>,
    /// The throttling point, where it is a mark inside the scale.
    pub(crate) throttle: Option<f64>,
}

/// `temperature_end_of` (ADR-0150): `TjMax` where the processor reports one,
/// with the throttling point inside it as the mark; a throttling point
/// reported alone as the end, without a mark; nothing where neither is
/// reported. A throttling point above `TjMax` gets no mark.
pub(crate) fn temperature_end_of(processor: Option<&ProcessorInfo>) -> TemperatureEnd {
    let throttle = processor
        .and_then(|processor| processor.throttle_celsius)
        .map(f64::from);
    let Some(limit) = processor
        .and_then(|processor| processor.tj_max_celsius)
        .map(f64::from)
    else {
        return TemperatureEnd {
            ceiling: throttle,
            throttle: None,
        };
    };
    TemperatureEnd {
        ceiling: Some(limit),
        throttle: throttle.filter(|throttle| *throttle < limit),
    }
}

/// Whether each core's power takes the first place among the groups: where
/// the cores report no temperature and do report a power (`power_leads_of`,
/// AMD since ADR-0183).
pub(crate) fn power_leads_of(cpu: &ProcessorInfo) -> bool {
    cpu.cores.is_empty() && !cpu.powers.is_empty()
}

/// The ink the processor's own temperature is drawn in on its page
/// (`temperature_tone_of`): the first step, or the second ink where the power
/// per core has that step - one colour names one thing on a page.
pub(crate) fn temperature_tone_of(cpu: &ProcessorInfo) -> Ink {
    if power_leads_of(cpu) {
        Ink::Uncoloured
    } else {
        Ink::Series(1)
    }
}

/// One sensor's moments and readings, as the record keeps them.
pub(crate) type Column = (Vec<f64>, Vec<Option<f64>>);

/// What [`drawn_of`] needs of the page (`Reads`): the two headline readings
/// of the frame, and the ways a sensor is looked up.
pub(crate) struct Reads<'a> {
    /// The processor's own temperature in the current frame.
    pub(crate) value: Option<f64>,
    /// The package's power in the current frame, where it is read.
    pub(crate) watts: Option<f64>,
    /// A reading in the current frame, if it is one.
    pub(crate) now: &'a dyn Fn(&str) -> Option<f64>,
    /// A sensor's name as the layout gives it.
    pub(crate) name_of: &'a dyn Fn(&str) -> String,
    /// The hour of one sensor, read in place.
    pub(crate) samples_of: &'a dyn Fn(&str) -> Readings<'a>,
    /// What the frame says of a reading that is not valid (ADR-0117).
    pub(crate) quality_of: &'a dyn Fn(&str) -> Option<ValueQuality>,
}

/// One field of the row of readings under the head (`Key`).
#[derive(Debug, Clone)]
#[expect(
    clippy::struct_field_names,
    reason = "`key` is the field's name in `Key`, which reading it is"
)]
pub(crate) struct Key {
    /// Which reading: `temperature`, `clock`, `load`, `power`, `npu`.
    pub(crate) key: &'static str,
    pub(crate) label: String,
    /// The tip on its name, where it has one.
    pub(crate) why: Option<String>,
    /// What is said where there is neither a reading nor an hour.
    pub(crate) blank: Option<String>,
    pub(crate) figure: String,
    /// The unit, empty where there is no reading to put one on.
    pub(crate) si: String,
    pub(crate) silent: bool,
    pub(crate) quality: Option<ValueQuality>,
    /// The hour's facts in words: the mean beside the figure, or all three
    /// in the chart's place.
    pub(crate) facts: Vec<Fact>,
    pub(crate) tone: Ink,
    pub(crate) hour: HourChart,
    /// Whether a reading at the chart's crosshair is written as the sensor
    /// carries it - a clock in megahertz - as a graphics unit's page writes
    /// it, and not as this page writes it.
    pub(crate) plain: bool,
}

/// One row about the processor's power, regulator or SMU table
/// (`PowerRow`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PowerRow {
    pub(crate) name: String,
    pub(crate) value: String,
    pub(crate) why: Option<String>,
}

/// Everything the processor's card is drawn from (`Drawn`).
#[derive(Debug, Clone, Default)]
pub(crate) struct Drawn {
    pub(crate) keys: Vec<Key>,
    /// The NPU's load as a field of its own (ADR-0215).
    pub(crate) npu: Option<Key>,
    pub(crate) groups: Vec<Group>,
    /// The mean voltage over the cores now.
    pub(crate) volts: Option<f64>,
    pub(crate) regulators: Vec<PowerRow>,
    pub(crate) smu: Vec<PowerRow>,
    pub(crate) limited: Option<PowerRow>,
}

/// One core of one list: what it reads now, and its hour.
struct Core {
    id: String,
    label: String,
    number: usize,
    value: Option<f64>,
    span: Option<Extent>,
}

/// The mean over the cores that answered; nothing where none did
/// (`mean_now`).
fn mean_now(rows: &[Core]) -> Option<f64> {
    let read: Vec<f64> = rows.iter().filter_map(|row| row.value).collect();
    #[expect(clippy::cast_precision_loss, reason = "a handful of cores")]
    (!read.is_empty()).then(|| read.iter().sum::<f64>() / read.len() as f64)
}

/// The highest any core read, over the hour and in this frame.
fn top_of(rows: &[Core]) -> Option<f64> {
    let spans: Vec<Option<Extent>> = rows.iter().map(|row| row.span).collect();
    let recorded = across(&spans).map(|reach| reach.high);
    let seen = rows.iter().filter_map(|row| row.value).reduce(f64::max);
    match (recorded, seen) {
        (None, seen) => seen,
        (Some(recorded), None) => Some(recorded),
        (Some(recorded), Some(seen)) => Some(recorded.max(seen)),
    }
}

/// Everything the row of readings and the groups of the cores are drawn
/// from, worked out once.
#[expect(
    clippy::too_many_lines,
    reason = "the groups and the fields in the order they are built"
)]
pub(crate) fn drawn_of(cpu: &ProcessorInfo, reads: &Reads<'_>, words: &dyn Words) -> Drawn {
    let span_of = |id: &str| extent_of((reads.samples_of)(id).iter());
    let classes = core_classes(&cpu.core_classes, &cpu.vendor, words);
    let read = |ids: &[String]| -> Vec<Core> {
        ids.iter()
            .enumerate()
            .map(|(index, id)| Core {
                id: id.clone(),
                label: words.core_label(index),
                number: index + 1,
                value: (reads.now)(id),
                span: span_of(id),
            })
            .collect()
    };
    let temperature = read(&cpu.cores);
    let clock = read(&cpu.clocks);
    let load = read(&cpu.loads);
    let voltage = read(&cpu.voltages);
    let power = read(&cpu.powers);

    // The hour of the mean over the cores: one reading per moment, a moment
    // no core answered at a hole.
    let mean_hour = |ids: &[String]| -> Column {
        let Some(first) = ids.first() else {
            return (Vec::new(), Vec::new());
        };
        let moments = (reads.samples_of)(first).moments.to_vec();
        let columns: Vec<Readings<'_>> = ids.iter().map(|id| (reads.samples_of)(id)).collect();
        let values = (0..moments.len())
            .map(|at| {
                let read: Vec<f64> = columns
                    .iter()
                    .filter_map(|column| column.get(at))
                    .filter(|sample| sample.is_finite())
                    .collect();
                #[expect(clippy::cast_precision_loss, reason = "a handful of cores")]
                (!read.is_empty()).then(|| read.iter().sum::<f64>() / read.len() as f64)
            })
            .collect();
        (moments, values)
    };

    let TemperatureEnd { ceiling, throttle } = temperature_end_of(Some(cpu));
    let fastest = top_of(&clock);
    let highest = top_of(&voltage);
    let strongest = top_of(&power);

    // The rule a band is read against (`rule_of` inside `drawn_of`).
    let rule = |measurement: &str, from: f64, to: f64| -> Vec<GroupMark> {
        let ruled = steps(from, to, BAND_PARTS);
        ruled
            .at
            .iter()
            .map(|value| GroupMark {
                value: *value,
                share: along(*value, from, to) * 100.0,
                said: (to - value) / (to - from) >= BAND_MARK_CLEAR,
                figure: words.group_mark(measurement, *value, ruled.step),
            })
            .collect()
    };

    let build = |measurement: &'static str,
                 rows: &[Core],
                 name: String,
                 tone: Ink,
                 from: f64,
                 to: Option<f64>,
                 mark: Option<f64>,
                 why: Option<String>|
     -> Group {
        let spans: Vec<Option<Extent>> = rows.iter().map(|row| row.span).collect();
        let reach = across(&spans);
        let marked = match (mark, to) {
            (Some(mark), Some(to)) if mark > from && mark <= to => Some(ScaleMark {
                value: mark,
                share: along(mark, from, to) * 100.0,
                said: format!("{} {}", words.throttle_point(), words.celsius(mark)),
            }),
            _ => None,
        };
        let figures: Vec<String> = rows
            .iter()
            .map(|row| match row.value {
                None => words.reading(None, measurement),
                Some(value) => figure_of(value, measurement, words),
            })
            .collect();
        let scale = match (&marked, to) {
            (Some(marked), Some(to)) if marked.value < to => {
                words.group_scale_marked(from, to, marked.value)
            }
            _ => words.group_scale(measurement, from, to),
        };
        Group {
            key: measurement,
            name,
            why,
            tone,
            si: si_of(measurement, words),
            scaled: to.is_some(),
            marks: to.map_or_else(Vec::new, |to| rule(measurement, from, to)),
            throttle: marked,
            scale,
            range: reach.map(|reach| words.group_range(measurement, reach.low, reach.high)),
            figures: figure_room_of(
                &to.map(|to| figure_of(to, measurement, words))
                    .into_iter()
                    .collect::<Vec<_>>(),
                &figures,
            ),
            rows: rows
                .iter()
                .enumerate()
                .map(|(index, row)| {
                    let named = (reads.name_of)(&row.id);
                    let fill = to
                        .zip(row.value)
                        .map(|(to, value)| along(value, from, to) * 100.0);
                    GroupRow {
                        id: row.id.clone(),
                        label: row.label.clone(),
                        number: row.number,
                        grade: if measurement == "clock" {
                            classes.get(index).cloned().flatten()
                        } else {
                            None
                        },
                        about: format!("{named}: {}", said(row.value, measurement, words)),
                        name: (named != row.label).then_some(named),
                        value: row.value,
                        figure: figures
                            .get(index)
                            .cloned()
                            .unwrap_or_else(|| words.reading(None, measurement)),
                        fill,
                        share: fill.map(|fill| fill.max(BAND_MIN_SHARE)),
                        span: to.zip(row.span).map(|(to, span)| {
                            let low = along(span.low, from, to);
                            let high = along(span.high, from, to);
                            (low * 100.0, (high - low) * 100.0)
                        }),
                    }
                })
                .collect(),
        }
    };

    // The groups in the order a person asks about them: how warm - or, where
    // each core's power stands in its place, how much power -, how fast, how
    // busy, at what voltage. A measurement the processor does not report is
    // left out rather than drawn empty (ADR-0044).
    let (volt_name, volt_why) = voltage_words_of(cpu, words);
    let first = if temperature.is_empty() {
        build(
            "power",
            &power,
            words.cpu_core_power().to_owned(),
            Ink::Series(1),
            0.0,
            strongest,
            None,
            Some(words.cpu_core_power_why().to_owned()),
        )
    } else {
        // The throttling point as a mark inside the scale, or at its end
        // where it is the end (decided on 2026-10-17).
        let at_end = cpu
            .throttle_celsius
            .map(f64::from)
            .filter(|point| Some(*point) == ceiling);
        build(
            "temperature",
            &temperature,
            words.cpu_temperature().to_owned(),
            Ink::Series(1),
            SCALE_FROM,
            ceiling,
            throttle.or(at_end),
            None,
        )
    };
    let groups: Vec<Group> = [
        first,
        build(
            "clock",
            &clock,
            words.cpu_clock().to_owned(),
            Ink::Series(2),
            0.0,
            fastest,
            None,
            Some(words.cpu_clock_why().to_owned()),
        ),
        build(
            "load",
            &load,
            words.cpu_load().to_owned(),
            Ink::Series(3),
            0.0,
            Some(100.0),
            None,
            None,
        ),
        build(
            "voltage",
            &voltage,
            volt_name,
            Ink::Series(4),
            0.0,
            highest,
            None,
            volt_why,
        ),
    ]
    .into_iter()
    .filter(|group| !group.rows.is_empty())
    .collect();

    // The hour's three facts, written by the same `said` as the figure.
    let facts = |span: Option<Extent>, kind: &str| -> Vec<Fact> {
        span.map_or_else(Vec::new, |span| {
            vec![
                Fact {
                    name: words.span_lowest().to_owned(),
                    value: said(Some(span.low), kind, words),
                },
                Fact {
                    name: words.span_highest().to_owned(),
                    value: said(Some(span.high), kind, words),
                },
                Fact {
                    name: words.span_mean().to_owned(),
                    value: said(Some(span.mean), kind, words),
                },
            ]
        })
    };

    let field = |key: &'static str,
                 label: String,
                 kind: &str,
                 value: Option<f64>,
                 hour: Hour<'_>,
                 tone: Ink,
                 three: Vec<Fact>,
                 why: Option<String>,
                 blank: Option<String>,
                 sensor: Option<&str>|
     -> Key {
        let quality = match (value, sensor) {
            (None, Some(sensor)) => (reads.quality_of)(sensor),
            _ => None,
        };
        // A stale reading is drawn as its last value, with its sign beside it.
        let shown = value.or_else(|| last_of(quality.as_ref()));
        let chart = hour_chart_of(
            &label,
            hour,
            min_span(kind),
            SPARK,
            hour_scale_of(kind, None),
            &|value| said(Some(value), kind, words),
            &|value| figure_of(value, kind, words),
            words,
        );
        Key {
            key,
            label,
            why,
            blank,
            figure: shown.map_or_else(
                || words.reading(None, kind),
                |shown| figure_of(shown, kind, words),
            ),
            si: if shown.is_some() {
                si_of(kind, words)
            } else {
                String::new()
            },
            silent: shown.is_none(),
            quality,
            facts: facts_in_words(three, &chart, words),
            tone,
            hour: chart,
            plain: false,
        }
    };

    // A field of one sensor draws its hour, read out once: its moments in
    // place, its readings as the chart wants them.
    // Its hour drawn over the span the page chose (ADR-0293), with the
    // minutes before its readings; its facts stay the hour's.
    let single = |id: &str| {
        let hour = (reads.samples_of)(id);
        (hour, hour.values())
    };
    // A field worked out of several sensors draws the same span, without
    // minutes of its own.
    let span = (reads.samples_of)(&cpu.sensor).span();
    let clock_hour = mean_hour(&cpu.clocks);
    let load_hour = mean_hour(&cpu.loads);
    let (read, values) = single(&cpu.sensor);
    let mut keys = vec![field(
        "temperature",
        words.cpu_temperature().to_owned(),
        "temperature",
        reads.value,
        read.hour(&values),
        temperature_tone_of(cpu),
        facts(extent(&values), "temperature"),
        None,
        Some(words.cpu_no_reading().to_owned()),
        Some(&cpu.sensor),
    )];
    if !cpu.clocks.is_empty() {
        keys.push(field(
            "clock",
            words.cpu_clock().to_owned(),
            "clock",
            mean_now(&clock),
            Hour {
                moments: &clock_hour.0,
                values: &clock_hour.1,
                span,
                before: None,
            },
            Ink::Series(2),
            facts(extent(&clock_hour.1), "clock"),
            Some(words.cpu_clock_mean_why().to_owned()),
            None,
            None,
        ));
    }
    if !cpu.loads.is_empty() {
        keys.push(field(
            "load",
            words.cpu_load().to_owned(),
            "load",
            mean_now(&load),
            Hour {
                moments: &load_hour.0,
                values: &load_hour.1,
                span,
                before: None,
            },
            Ink::Series(3),
            facts(extent(&load_hour.1), "load"),
            None,
            None,
            None,
        ));
    }
    if let Some(watts) = &cpu.power {
        let (read, values) = single(watts);
        keys.push(field(
            "power",
            words.cpu_power().to_owned(),
            "power",
            reads.watts,
            read.hour(&values),
            Ink::Uncoloured,
            facts(extent(&values), "power"),
            Some(words.power_source(&cpu.vendor, &cpu.module.name)),
            None,
            Some(watts),
        ));
    }

    // The NPU's load: one sensor with its hour, uncoloured - the third step is
    // the cores' load group's (ADR-0215).
    let npu = cpu.npu.as_deref().map(|npu| {
        let (read, values) = single(npu);
        field(
            "npu",
            words.cpu_npu().to_owned(),
            "load",
            (reads.now)(npu),
            read.hour(&values),
            Ink::Uncoloured,
            facts(extent(&values), "load"),
            Some(words.cpu_npu_why().to_owned()),
            None,
            Some(npu),
        )
    });

    Drawn {
        keys,
        npu,
        groups,
        volts: mean_now(&voltage),
        regulators: regulators_of(cpu, reads.now, words),
        smu: smu_rows_of(cpu, reads.now, words),
        limited: limited_of(cpu, reads.now, words),
    }
}

/// How many groups of the cores stand in a row: one, two or four, never
/// three (`columns_of`, ADR-0092). The hairlines between the columns count
/// against the width.
pub(crate) fn columns_of(across: f32, fold: f32) -> usize {
    if across >= 4.0 * fold + 3.0 {
        4
    } else if across >= 2.0 * fold + 1.0 {
        2
    } else {
        1
    }
}

/// What a group pads itself by on both sides (`GROUP_SIDES`).
const GROUP_SIDES: f32 = 28.0;

/// The bands' floor: a group's head and its longest scale on a line, with
/// the sides (`BAND_LEAST`, measured on 2026-10-04).
const BAND_LEAST: f32 = 248.0;

/// The rows' floor: less leaves a row too short a bar to read a spread out
/// of (`ROW_LEAST`).
pub(crate) const ROW_LEAST: f32 = 320.0;

/// The least width a group of the cores wants: the rows' floor,
/// or for the bands the widest band and its padding, and never less than
/// the writing wants.
pub(crate) fn fold_of(shape: GroupShape, band: f32) -> f32 {
    match shape {
        GroupShape::Bands => BAND_LEAST.max(band + GROUP_SIDES),
        GroupShape::Rows => ROW_LEAST,
    }
}

/// The colour the dot beside the rule's state is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RuleTone {
    Good,
    Warn,
    Bad,
}

/// The emergency rule as one entry of the strip at the foot (`Rule`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Rule {
    pub(crate) tone: RuleTone,
    /// The state as a word; none where there is no rule.
    pub(crate) word: Option<String>,
    /// The thresholds, or the sentence that says there are none.
    pub(crate) says: String,
    /// The sentence behind the name.
    pub(crate) why: Option<String>,
}

/// `rule_of`: without a source the warning and nothing else; with one armed,
/// active - an emergency (ADR-0139) - or ready with nothing to move; and on a
/// machine with no output HardwareCockpit may write, the threshold and that there
/// is nothing to move, unless the service reports an emergency.
pub(crate) fn rule_of(
    emergency: Option<&EmergencyInfo>,
    hold: Option<Hold>,
    controllable: bool,
    words: &dyn Words,
) -> Rule {
    let Some(emergency) = emergency else {
        return Rule {
            tone: RuleTone::Warn,
            word: None,
            says: words.warning("emergency_unarmed"),
            why: words
                .warning_why("emergency_unarmed")
                .map(ToOwned::to_owned),
        };
    };
    let says = words.rule_handover(
        f64::from(emergency.enter_celsius),
        f64::from(emergency.hold_s),
        f64::from(emergency.exit_celsius),
    );
    let basis = words.rule_basis(
        &emergency.basis,
        emergency
            .by_itself
            .as_ref()
            .map(|by_itself| f64::from(by_itself.enter_celsius)),
    );
    if !controllable && hold != Some(Hold::Outputs) {
        return Rule {
            tone: RuleTone::Good,
            word: Some(words.rule_armed().to_owned()),
            says: words.rule_with_nothing_to_move(f64::from(emergency.enter_celsius)),
            why: Some(if hold == Some(Hold::Nothing) {
                format!("{} {basis}", words.rule_nothing_to_move_why())
            } else {
                basis
            }),
        };
    }
    match hold {
        Some(Hold::Outputs) => Rule {
            tone: RuleTone::Bad,
            word: Some(words.rule_active().to_owned()),
            says,
            why: Some(format!("{} {basis}", words.rule_active_why())),
        },
        Some(Hold::Nothing) => Rule {
            tone: RuleTone::Good,
            word: Some(words.rule_armed().to_owned()),
            says: words.rule_nothing_to_move().to_owned(),
            why: Some(format!(
                "{} {says}. {basis}",
                words.rule_nothing_to_move_why()
            )),
        },
        None => Rule {
            tone: RuleTone::Good,
            word: Some(words.rule_armed().to_owned()),
            says,
            why: Some(basis),
        },
    }
}

/// Whether HardwareCockpit regulates no output right now, as the service says it.
pub(crate) fn nothing_to_move(status: Option<&SystemStatus>) -> bool {
    status.is_some_and(|status| !status.regulating)
}

/// Whether the machine has no output HardwareCockpit may write at all.
pub(crate) fn nothing_to_control(status: Option<&SystemStatus>) -> bool {
    matches!(
        status.and_then(|status| status.holding.as_deref()),
        Some("no_control" | "no_writable_control")
    )
}

/// Where Windows changed its power plan or mode in the hour (ADR-0210), as
/// moments across the processor's charts, named by the mode it went to, or
/// by the plan where the mode was not heard.
pub(crate) fn power_moments_of(power: Option<&PowerPlanInfo>, words: &dyn Words) -> Vec<Moment> {
    power.map_or_else(Vec::new, |power| {
        power
            .changes
            .iter()
            .map(|change| Moment {
                at: change.at,
                label: match change.mode.as_deref().filter(|mode| !mode.is_empty()) {
                    Some(mode) => words.power_mode(mode).to_owned(),
                    None => change
                        .plan
                        .clone()
                        .unwrap_or_else(|| words.power_plan().to_owned()),
                },
            })
            .collect()
    })
}

/// The plan and the mode now, for the badge in the head; nothing where the
/// service says nothing.
pub(crate) fn power_now_of(power: Option<&PowerPlanInfo>, words: &dyn Words) -> Option<String> {
    let power = power?;
    let said = words.power_plan_said(power.plan.as_deref(), power.mode.as_deref());
    (!said.is_empty()).then_some(said)
}

/// The levels across the hour of the processor's temperature
/// (`hour_marks_of`): the rule's entry and exit, and the throttling point
/// where it is a third number; none without a rule.
#[expect(
    clippy::float_cmp,
    reason = "the thresholds as the service sent them, compared exactly"
)]
pub(crate) fn hour_marks_of(
    cpu: &ProcessorInfo,
    emergency: Option<&EmergencyInfo>,
    words: &dyn Words,
) -> Vec<Mark> {
    let Some(emergency) = emergency else {
        return Vec::new();
    };
    let enter = f64::from(emergency.enter_celsius);
    let exit = f64::from(emergency.exit_celsius);
    let mut marks = vec![
        Mark {
            value: enter,
            label: format!("{} {}", words.rule_enter(), words.celsius(enter)),
            tone: Tone::Bad,
            yields: false,
        },
        Mark {
            value: exit,
            label: format!("{} {}", words.rule_exit(), words.celsius(exit)),
            tone: Tone::Dim,
            yields: true,
        },
    ];
    if let Some(point) = cpu.throttle_celsius.map(f64::from)
        && point != enter
        && point != exit
    {
        marks.push(Mark {
            value: point,
            label: format!("{} {}", words.throttle_point(), words.celsius(point)),
            tone: Tone::Faint,
            yields: true,
        });
    }
    marks
}

/// One entry about the chip's own limit (`Limit`): "nicht gemeldet" is a
/// word and keeps the body face.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Limit {
    pub(crate) name: String,
    pub(crate) value: String,
    pub(crate) unreported: bool,
}

/// The throttling point, `TjMax` and the offset, the last two only where
/// `TjMax` is reported.
pub(crate) fn limits_of(processor: Option<&ProcessorInfo>, words: &dyn Words) -> Vec<Limit> {
    let Some(cpu) = processor else {
        return Vec::new();
    };
    let entry = |name: &str, value: Option<f32>| Limit {
        name: name.to_owned(),
        value: value.map_or_else(
            || words.not_reported().to_owned(),
            |value| words.celsius(f64::from(value)),
        ),
        unreported: value.is_none(),
    };
    let mut rows = vec![
        entry(words.throttle_point(), cpu.throttle_celsius),
        entry(words.tj_max(), cpu.tj_max_celsius),
    ];
    if cpu.tj_max_celsius.is_some() {
        rows.push(Limit {
            name: words.tcc_offset().to_owned(),
            value: words.kelvin(f64::from(cpu.tcc_offset_kelvin.unwrap_or(0.0))),
            unreported: false,
        });
    }
    rows
}

/// The two power limits, the design power and the highest turbo clock, as
/// far as the processor states them.
pub(crate) fn power_facts_of(
    processor: Option<&ProcessorInfo>,
    words: &dyn Words,
) -> Vec<PowerRow> {
    let Some(processor) = processor else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    if let Some(limits) = &processor.power_limits {
        let why = words.power_limits_why(limits.locked);
        for (name, limit) in [
            (words.power_limit_pl1(), &limits.pl1),
            (words.power_limit_pl2(), &limits.pl2),
        ] {
            if let Some(limit) = limit {
                rows.push(PowerRow {
                    name: name.to_owned(),
                    value: words.power_limit(
                        f64::from(limit.watts),
                        f64::from(limit.window_s),
                        limit.enabled,
                    ),
                    why: Some(why.clone()),
                });
            }
        }
    }
    if let Some(design) = processor
        .power_info
        .as_ref()
        .and_then(|info| info.design_watts)
    {
        rows.push(PowerRow {
            name: words.design_power().to_owned(),
            value: words.watts_figure(f64::from(design)),
            why: None,
        });
    }
    let turbo: Vec<f64> = processor.turbo_mhz.iter().copied().map(f64::from).collect();
    if let Some(top) = turbo.iter().copied().reduce(f64::max) {
        rows.push(PowerRow {
            name: words.turbo_clock().to_owned(),
            value: words.turbo_up_to(top),
            why: Some(words.turbo_steps_why(&turbo)),
        });
    }
    rows
}

/// The share of the last interval a power limit held the processor back:
/// the package's, or the cores' where the package has none.
pub(crate) fn limited_of(
    cpu: &ProcessorInfo,
    now: &dyn Fn(&str) -> Option<f64>,
    words: &dyn Words,
) -> Option<PowerRow> {
    let sensor = cpu
        .limited_package
        .as_deref()
        .or(cpu.limited_cores.as_deref())?;
    Some(PowerRow {
        name: words.power_limited().to_owned(),
        value: said(now(sensor), "load", words),
        why: Some(words.power_limited_why().to_owned()),
    })
}

/// What the cores' voltage is called, and the sheet behind it
/// (`voltage_words_of`): a request on AMD, a voltage on Intel.
pub(crate) fn voltage_words_of(cpu: &ProcessorInfo, words: &dyn Words) -> (String, Option<String>) {
    if cpu.voltages_requested {
        (
            words.cpu_voltage_requested().to_owned(),
            Some(words.cpu_voltage_requested_why().to_owned()),
        )
    } else {
        (words.cpu_voltage().to_owned(), None)
    }
}

/// The core and SoC voltage the regulator reports, the sheet on the first
/// (`regulators_of`, ADR-0183).
pub(crate) fn regulators_of(
    cpu: &ProcessorInfo,
    now: &dyn Fn(&str) -> Option<f64>,
    words: &dyn Words,
) -> Vec<PowerRow> {
    let mut rows: Vec<PowerRow> = Vec::new();
    for (name, sensor) in [
        (words.regulator_core(), &cpu.regulator_core),
        (words.regulator_soc(), &cpu.regulator_soc),
    ] {
        if let Some(sensor) = sensor {
            rows.push(PowerRow {
                name: name.to_owned(),
                value: said(now(sensor), "voltage", words),
                why: rows.is_empty().then(|| words.regulator_why().to_owned()),
            });
        }
    }
    rows
}

/// What the SMU's power table says while the service reads it, in the order it
/// offers them; the sheet on the first current (`smu_rows_of`, ADR-0183).
pub(crate) fn smu_rows_of(
    cpu: &ProcessorInfo,
    now: &dyn Fn(&str) -> Option<f64>,
    words: &dyn Words,
) -> Vec<PowerRow> {
    let Some(smu) = cpu.smu.as_ref().filter(|smu| smu.state == "reading") else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    let mut explained = false;
    for (name, sensor, kind) in [
        (words.smu_tdc(), &smu.tdc, "current"),
        (words.smu_edc(), &smu.edc, "current"),
        (words.smu_fabric_clock(), &smu.fabric_clock, "clock"),
        (words.smu_uncore_clock(), &smu.uncore_clock, "clock"),
        (words.smu_memory_clock(), &smu.memory_clock, "clock"),
        (
            words.smu_soc_temperature(),
            &smu.soc_temperature,
            "temperature",
        ),
    ] {
        let Some(sensor) = sensor else {
            continue;
        };
        let value = now(sensor);
        let current = kind == "current";
        rows.push(PowerRow {
            name: name.to_owned(),
            // The clocks in megahertz, as the sensors page reads them.
            value: match value {
                Some(value) if kind == "clock" => format!(
                    "{} {}",
                    words.reading(Some(value), kind),
                    words.unit(kind, None)
                ),
                _ => said(value, kind, words),
            },
            why: (current && !explained).then(|| words.smu_currents_why().to_owned()),
        });
        explained |= current;
    }
    rows
}

/// Why that limit is what it is.
pub(crate) fn limit_why_of(processor: Option<&ProcessorInfo>, words: &dyn Words) -> Option<String> {
    let processor = processor?;
    Some(
        if processor.tj_max_celsius.is_some() {
            words.limit_why_intel()
        } else if processor.vendor == "amd" {
            words.limit_why_amd()
        } else {
            words.limit_why_unreported()
        }
        .to_owned(),
    )
}

/// Every chiplet with what it reads now (`chiplets`).
pub(crate) fn chiplets_of(
    cpu: &ProcessorInfo,
    now: &dyn Fn(&str) -> Option<f64>,
    name_of: &dyn Fn(&str) -> String,
) -> Vec<Chiplet> {
    cpu.chiplets
        .iter()
        .map(|id| Chiplet {
            id: id.clone(),
            name: name_of(id),
            value: now(id),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    //! A reading nobody took is never a nought, and a scale nobody measured
    //! is never invented.

    use std::collections::BTreeMap;

    use serde_json::{Value, json};

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn close(a: Option<f64>, b: f64) -> bool {
        a.is_some_and(|a| (a - b).abs() < 1e-5)
    }

    /// A processor as the service reports one, with so many cores
    /// (`a_processor`): throttling at 100, `TjMax` 110. A `null` in `parts`
    /// takes a field away.
    fn a_processor(cores: usize, parts: Value) -> ProcessorInfo {
        let ids = |what: &str| {
            (0..cores)
                .map(|at| format!("cpu/0/{what}/{at}"))
                .collect::<Vec<_>>()
        };
        let mut processor = json!({
            "vendor": "intel",
            "brand": "Core",
            "family": 6,
            "model": 1,
            "sensor": "cpu/0/temp/package",
            "reading": "package",
            "throttle_celsius": 100,
            "tj_max_celsius": 110,
            "module": { "name": "IntelMSR", "release": "PawnIO.Modules 0.2.3" },
            "cores": ids("temp/core"),
            "clocks": ids("clock/core"),
            "loads": ids("load/core"),
            "voltages": ids("volt/core"),
            "core_classes": [],
            "chiplets": [],
        });
        if let (Some(into), Value::Object(from)) = (processor.as_object_mut(), parts) {
            for (key, value) in from {
                if value.is_null() {
                    into.remove(&key);
                } else {
                    into.insert(key, value);
                }
            }
        }
        serde_json::from_value(processor).unwrap_or_else(|error| panic!("a processor: {error}"))
    }

    /// What the page hands in: the processor's own reading, this frame's
    /// readings by id, and an hour by id (`reads`).
    struct Given {
        value: Option<f64>,
        now: BTreeMap<String, f64>,
        hours: BTreeMap<String, Column>,
    }

    impl Given {
        fn new(value: Option<f64>, now: &[(&str, f64)]) -> Self {
            Self {
                value,
                now: now
                    .iter()
                    .map(|(id, value)| ((*id).to_owned(), *value))
                    .collect(),
                hours: BTreeMap::new(),
            }
        }

        fn hour(mut self, id: &str, values: &[Option<f64>]) -> Self {
            #[expect(clippy::cast_precision_loss, reason = "a handful of moments")]
            let moments = (0..values.len()).map(|at| at as f64).collect();
            self.hours.insert(id.to_owned(), (moments, values.to_vec()));
            self
        }

        fn drawn(&self, cpu: &ProcessorInfo, words: &dyn Words) -> Drawn {
            let now = |id: &str| self.now.get(id).copied();
            let name_of = |id: &str| id.to_owned();
            let samples_of = |id: &str| {
                self.hours.get(id).map_or_else(
                    || Readings::given(&[], &[]),
                    |(moments, values)| Readings::given(moments, values),
                )
            };
            let quality_of = |_: &str| None;
            drawn_of(
                cpu,
                &Reads {
                    value: self.value,
                    watts: None,
                    now: &now,
                    name_of: &name_of,
                    samples_of: &samples_of,
                    quality_of: &quality_of,
                },
                words,
            )
        }
    }

    fn group<'a>(drawn: &'a Drawn, key: &str) -> &'a Group {
        drawn
            .groups
            .iter()
            .find(|group| group.key == key)
            .unwrap_or_else(|| panic!("no group {key}"))
    }

    #[test]
    fn the_temperature_group_is_read_against_tj_max() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        // A core without a reading has no bar.
        let drawn = Given::new(None, &[]).drawn(&a_processor(4, json!({})), words);
        let warmth = &drawn.groups[0];
        assert_eq!(warmth.key, "temperature");
        assert_eq!(warmth.rows[0].share, None);
        assert!(warmth.scaled);
        // 70 of 30 to 110 is half the way.
        let drawn = Given::new(None, &[("cpu/0/temp/core/0", 70.0)])
            .drawn(&a_processor(4, json!({})), words);
        assert!(close(drawn.groups[0].rows[0].share, 50.0));
        assert!(close(drawn.groups[0].rows[0].fill, 50.0));
        // No ceiling, no bars; the reading still said.
        let amd = a_processor(
            4,
            json!({ "vendor": "amd", "reading": "tctl", "throttle_celsius": null, "tj_max_celsius": null }),
        );
        let drawn = Given::new(None, &[("cpu/0/temp/core/0", 65.0)]).drawn(&amd, words);
        assert!(!drawn.groups[0].scaled);
        assert_eq!(drawn.groups[0].rows[0].share, None);
        assert_eq!(drawn.groups[0].rows[0].value, Some(65.0));
        // TjMax over the throttling point.
        let cpu = a_processor(4, json!({ "throttle_celsius": 90 }));
        let drawn = Given::new(None, &[("cpu/0/temp/core/0", 60.0)]).drawn(&cpu, words);
        assert!(close(drawn.groups[0].rows[0].share, 37.5));
        // A throttling point reported alone is the end, its mark at the end.
        let cpu = a_processor(4, json!({ "throttle_celsius": 90, "tj_max_celsius": null }));
        let drawn = Given::new(None, &[("cpu/0/temp/core/0", 60.0)]).drawn(&cpu, words);
        assert!(close(drawn.groups[0].rows[0].share, 50.0));
        let mark = drawn.groups[0]
            .throttle
            .as_ref()
            .map(|mark| (mark.value, mark.share));
        assert_eq!(mark, Some((90.0, 100.0)));
        // TjMax reported alone.
        let cpu = a_processor(4, json!({ "throttle_celsius": null }));
        let drawn = Given::new(None, &[("cpu/0/temp/core/0", 70.0)]).drawn(&cpu, words);
        assert!(close(drawn.groups[0].rows[0].share, 50.0));
    }

    #[test]
    fn the_throttling_point_is_a_mark_on_the_scale_and_named() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let notebook = a_processor(4, json!({ "throttle_celsius": 92 }));
        assert_eq!(
            temperature_end_of(Some(&notebook)),
            TemperatureEnd {
                ceiling: Some(110.0),
                throttle: Some(92.0)
            }
        );
        let plain = a_processor(4, json!({ "throttle_celsius": 110 }));
        assert_eq!(temperature_end_of(Some(&plain)).throttle, None);
        let above = a_processor(4, json!({ "throttle_celsius": 115 }));
        assert_eq!(temperature_end_of(Some(&above)).throttle, None);
        let neither = a_processor(
            4,
            json!({ "throttle_celsius": null, "tj_max_celsius": null }),
        );
        assert_eq!(
            temperature_end_of(Some(&neither)),
            TemperatureEnd::default()
        );

        let drawn = Given::new(None, &[("cpu/0/temp/core/0", 95.0)]).drawn(&notebook, words);
        let warmth = &drawn.groups[0];
        // A core above the throttling point reads above it.
        assert!(close(warmth.rows[0].fill, (95.0 - 30.0) / 80.0 * 100.0));
        let mark = warmth
            .throttle
            .as_ref()
            .map(|mark| (mark.value, mark.share, mark.said.clone()));
        assert_eq!(
            mark,
            Some((
                92.0,
                (92.0 - 30.0) / 80.0 * 100.0,
                format!("{} {}", words.throttle_point(), words.celsius(92.0))
            ))
        );
        assert_eq!(warmth.scale, words.group_scale_marked(30.0, 110.0, 92.0));
        // The figures' column held to the end's figure: "110,0".
        assert_eq!(warmth.figures, 5);
        // No other group is marked.
        assert!(
            drawn
                .groups
                .iter()
                .skip(1)
                .all(|group| group.throttle.is_none())
        );
        // Where the end is the throttling point, one number, and the mark at
        // the end.
        let drawn = Given::new(None, &[]).drawn(&plain, words);
        assert_eq!(
            drawn.groups[0].scale,
            words.group_scale("temperature", 30.0, Some(110.0))
        );
        assert!(
            drawn.groups[0]
                .throttle
                .as_ref()
                .is_some_and(|mark| (mark.share - 100.0).abs() < 1e-9)
        );
    }

    fn a_rule(parts: Value) -> EmergencyInfo {
        let mut rule = json!({
            "sources": ["cpu/0/temp/package"],
            "enter_celsius": 105, "exit_celsius": 95, "hold_s": 10, "basis": "near_limit",
        });
        if let (Some(into), Value::Object(from)) = (rule.as_object_mut(), parts) {
            into.extend(from);
        }
        serde_json::from_value(rule).unwrap_or_else(|error| panic!("a rule: {error}"))
    }

    #[test]
    fn the_lines_across_the_hour_are_the_rule_s_two_and_the_throttling_point() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let rule = a_rule(json!({}));
        let cpu = a_processor(4, json!({ "throttle_celsius": 92 }));
        let marks = hour_marks_of(&cpu, Some(&rule), words);
        assert_eq!(
            marks
                .iter()
                .map(|mark| (mark.value, mark.tone, mark.yields))
                .collect::<Vec<_>>(),
            [
                (105.0, Tone::Bad, false),
                (95.0, Tone::Dim, true),
                (92.0, Tone::Faint, true)
            ]
        );
        assert_eq!(
            marks[0].label,
            format!("{} {}", words.rule_enter(), words.celsius(105.0))
        );
        // A throttling point at one of the rule's two is not a third line.
        let at_entry = a_processor(4, json!({ "throttle_celsius": 105 }));
        assert_eq!(hour_marks_of(&at_entry, Some(&rule), words).len(), 2);
        let unreported = a_processor(4, json!({ "throttle_celsius": null }));
        assert_eq!(hour_marks_of(&unreported, Some(&rule), words).len(), 2);
        assert_eq!(hour_marks_of(&cpu, None, words), Vec::new());
    }

    #[test]
    fn a_field_for_a_counter_the_machine_does_not_have_is_gone() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let bare = a_processor(4, json!({ "clocks": [], "loads": [], "voltages": [] }));
        let drawn = Given::new(Some(60.0), &[]).drawn(&bare, words);
        let keys: Vec<&str> = drawn.keys.iter().map(|key| key.key).collect();
        assert_eq!(keys, ["temperature"]);
        assert!(drawn.groups.iter().all(|group| group.key != "load"));
        let full = a_processor(4, json!({ "power": "cpu/0/power/package" }));
        let drawn = Given::new(Some(60.0), &[]).drawn(&full, words);
        let keys: Vec<&str> = drawn.keys.iter().map(|key| key.key).collect();
        assert_eq!(keys, ["temperature", "clock", "load", "power"]);
        // The power heads no group and has its source behind its name.
        let power = &drawn.keys[3];
        assert_eq!(power.tone, Ink::Uncoloured);
        assert_eq!(power.why, Some(words.power_source("intel", "IntelMSR")));
        // The temperature says why it is empty where it is.
        let temperature = Given::new(None, &[]).drawn(&full, words).keys[0].clone();
        assert!(temperature.silent);
        assert_eq!(temperature.figure, words.reading(None, "temperature"));
        assert_eq!(temperature.si, "");
        assert_eq!(temperature.blank.as_deref(), Some(words.cpu_no_reading()));
    }

    #[test]
    fn the_hour_of_a_field_stands_on_nought_where_its_kind_has_one() {
        assert_eq!(
            hour_scale_of("load", None),
            Some(Scale {
                from: 0.0,
                to: Some(100.0)
            })
        );
        for kind in ["power", "clock", "data", "speed", "voltage"] {
            assert_eq!(
                hour_scale_of(kind, Some(8.0)),
                Some(Scale {
                    from: 0.0,
                    to: Some(8.0)
                })
            );
        }
        assert_eq!(hour_scale_of("temperature", None), None);
        assert_eq!(hour_scale_of("something", None), None);
        // The mean alone beside a chart.
        let speech = speech();
        let words: &dyn Words = &*speech;
        let cpu = a_processor(1, json!({}));
        let drawn = Given::new(Some(60.0), &[])
            .hour("cpu/0/temp/package", &[Some(50.0), Some(60.0), Some(70.0)])
            .drawn(&cpu, words);
        let names: Vec<&str> = drawn.keys[0]
            .facts
            .iter()
            .map(|fact| fact.name.as_str())
            .collect();
        assert_eq!(names, [words.span_mean()]);
    }

    #[test]
    fn the_mean_over_the_cores_counts_the_ones_that_read() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let cpu = a_processor(4, json!({}));
        let drawn = Given::new(
            Some(60.0),
            &[("cpu/0/volt/core/0", 1.0), ("cpu/0/volt/core/1", 0.8)],
        )
        .drawn(&cpu, words);
        assert!(close(drawn.volts, 0.9));
        assert_eq!(Given::new(Some(60.0), &[]).drawn(&cpu, words).volts, None);
        let none = a_processor(4, json!({ "voltages": [] }));
        assert_eq!(Given::new(Some(60.0), &[]).drawn(&none, words).volts, None);
    }

    #[test]
    fn a_shorter_list_of_voltages_pairs_each_with_its_core() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let voltages: Vec<String> = (0..14).map(|at| format!("cpu/0/volt/core/{at}")).collect();
        let cpu = a_processor(16, json!({ "voltages": voltages }));
        let drawn = Given::new(Some(60.0), &[("cpu/0/volt/core/13", 0.9)]).drawn(&cpu, words);
        assert_eq!(group(&drawn, "temperature").rows.len(), 16);
        let volts = &group(&drawn, "voltage").rows;
        assert_eq!(volts.len(), 14);
        assert_eq!(
            volts.iter().map(|row| row.number).collect::<Vec<_>>(),
            (1..=14).collect::<Vec<_>>()
        );
        assert_eq!(volts[13].label, group(&drawn, "temperature").rows[13].label);
        assert!(close(drawn.volts, 0.9));
    }

    #[test]
    fn a_measured_scale_reaches_as_high_as_the_hour_and_this_frame() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let cpu = a_processor(2, json!({}));
        let both = [
            ("cpu/0/clock/core/0", 2500.0),
            ("cpu/0/clock/core/1", 1200.0),
        ];
        let drawn = Given::new(Some(60.0), &both)
            .hour("cpu/0/clock/core/0", &[Some(2000.0), Some(4200.0)])
            .hour("cpu/0/clock/core/1", &[Some(1000.0), Some(1500.0)])
            .drawn(&cpu, words);
        let rows = &group(&drawn, "clock").rows;
        assert!(close(rows[0].fill, 2500.0 / 4200.0 * 100.0));
        assert!(close(rows[1].fill, 1200.0 / 4200.0 * 100.0));
        // Right after a restart: this frame's highest.
        let drawn = Given::new(Some(60.0), &both).drawn(&cpu, words);
        let rows = &group(&drawn, "clock").rows;
        assert!(close(rows[0].fill, 100.0));
        assert!(close(rows[1].fill, 1200.0 / 2500.0 * 100.0));
        // A core that read nothing keeps its row and has no bar.
        let drawn = Given::new(Some(60.0), &both[..1]).drawn(&cpu, words);
        let rows = &group(&drawn, "clock").rows;
        assert_eq!(rows.len(), 2);
        assert_eq!(
            (rows[1].value, rows[1].fill, rows[1].share),
            (None, None, None)
        );
        // The thinnest column stays to be seen.
        let drawn = Given::new(
            Some(60.0),
            &[("cpu/0/clock/core/0", 4000.0), ("cpu/0/clock/core/1", 40.0)],
        )
        .drawn(&cpu, words);
        let rows = &group(&drawn, "clock").rows;
        assert!(close(rows[1].fill, 1.0));
        assert!(rows[1].share > rows[1].fill);
        // The load needs nothing measured.
        let drawn = Given::new(Some(60.0), &[("cpu/0/load/core/0", 25.0)]).drawn(&cpu, words);
        assert!(close(group(&drawn, "load").rows[0].fill, 25.0));
    }

    #[test]
    fn the_figures_are_held_to_what_the_scale_can_show() {
        assert_eq!(
            figure_room_of(&["110,0".to_owned()], &["7,2".to_owned()]),
            5
        );
        assert_eq!(figure_room_of(&["99".to_owned()], &["100,0".to_owned()]), 5);
        assert_eq!(figure_room_of(&["°°".to_owned()], &[]), 2);
        assert_eq!(figure_room_of(&[], &[]), 0);
        let speech = speech();
        let words: &dyn Words = &*speech;
        let cpu = a_processor(2, json!({}));
        let drawn = Given::new(Some(60.0), &[("cpu/0/load/core/0", 5.0)]).drawn(&cpu, words);
        assert_eq!(group(&drawn, "load").figures, 5);
        let drawn = Given::new(Some(60.0), &[("cpu/0/clock/core/0", 4570.0)]).drawn(&cpu, words);
        assert_eq!(group(&drawn, "clock").figures, 4);
        // Without a scale, what the rows show.
        let open = a_processor(
            2,
            json!({ "throttle_celsius": null, "tj_max_celsius": null }),
        );
        let drawn = Given::new(Some(60.0), &[("cpu/0/temp/core/0", 65.0)]).drawn(&open, words);
        assert_eq!(group(&drawn, "temperature").figures, 4);
    }

    #[test]
    fn a_processor_with_no_cores_invents_no_group() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let drawn = Given::new(Some(60.0), &[]).drawn(&a_processor(0, json!({})), words);
        assert_eq!(drawn.groups, Vec::new());
        assert_eq!(
            drawn.keys.iter().map(|key| key.key).collect::<Vec<_>>(),
            ["temperature"]
        );
    }

    #[test]
    fn one_two_or_four_groups_stand_abreast_and_never_three() {
        assert_eq!(columns_of(10_000.0, 320.0), 4);
        assert_eq!(columns_of(3.0 * 320.0 + 2.0, 320.0), 2);
        assert_eq!(columns_of(4.0 * 320.0 + 3.0, 320.0), 4);
        assert_eq!(columns_of(4.0 * 320.0 + 2.0, 320.0), 2);
        assert_eq!(columns_of(2.0 * 320.0 + 1.0, 320.0), 2);
        assert_eq!(columns_of(2.0 * 320.0, 320.0), 1);
        assert_eq!(columns_of(0.0, 320.0), 1);
        assert_eq!(columns_of(500.0, 1022.0), 1);
        let mut last = 1;
        for width in 0..3000_u16 {
            let now = columns_of(f32::from(width), 300.0);
            assert!(now >= last);
            last = now;
        }
        // The width one wants.
        assert!((fold_of(GroupShape::Rows, 1022.0) - ROW_LEAST).abs() < f32::EPSILON);
        assert!((fold_of(GroupShape::Bands, 254.0) - 282.0).abs() < f32::EPSILON);
        assert!((fold_of(GroupShape::Bands, 62.0) - 248.0).abs() < f32::EPSILON);
    }

    #[test]
    fn the_rule_s_state_is_said_as_the_service_holds_it() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let unarmed = rule_of(None, None, true, words);
        assert_eq!(
            (unarmed.tone, unarmed.word.as_deref()),
            (RuleTone::Warn, None)
        );
        assert_eq!(unarmed.says, words.warning("emergency_unarmed"));
        let set = a_rule(json!({ "enter_celsius": 97, "exit_celsius": 88 }));
        let armed = rule_of(Some(&set), None, true, words);
        assert_eq!(
            (armed.tone, armed.word.as_deref()),
            (RuleTone::Good, Some(words.rule_armed()))
        );
        assert!(armed.says.contains("97") && armed.says.contains("88"));
        let rule = a_rule(json!({}));
        let armed = rule_of(Some(&rule), None, true, words);
        let active = rule_of(Some(&rule), Some(Hold::Outputs), true, words);
        assert_eq!(
            (active.tone, active.word.as_deref()),
            (RuleTone::Bad, Some(words.rule_active()))
        );
        assert_eq!(active.says, armed.says);
        assert_eq!(
            active.why,
            Some(format!(
                "{} {}",
                words.rule_active_why(),
                armed.why.clone().unwrap_or_default()
            ))
        );
        let quiet = rule_of(Some(&rule), Some(Hold::Nothing), true, words);
        assert_eq!(
            (quiet.tone, quiet.word.as_deref()),
            (RuleTone::Good, Some(words.rule_armed()))
        );
        assert_eq!(quiet.says, "auf diesem Rechner nichts zu bewegen");
        assert_eq!(
            quiet.why,
            Some(format!(
                "{} {}. {}",
                words.rule_nothing_to_move_why(),
                armed.says,
                armed.why.clone().unwrap_or_default()
            ))
        );
        assert_eq!(
            armed.says,
            "Übernahme ab 105 °C nach 10 s, zurück unter 95 °C"
        );
        assert_eq!(
            armed.why.as_deref(),
            Some(
                "Eintritt 5 K unter der Grenze, die der Prozessor meldet – seine Firmware lässt ihn schon früher drosseln."
            )
        );
        let set = a_rule(json!({
            "basis": "set", "enter_celsius": 98, "exit_celsius": 86, "hold_s": 20,
            "by_itself": { "enter_celsius": 105, "exit_celsius": 95, "hold_s": 10, "basis": "near_limit" },
        }));
        let said = rule_of(Some(&set), None, true, words);
        assert_eq!(
            said.says,
            "Übernahme ab 98 °C nach 20 s, zurück unter 86 °C"
        );
        assert_eq!(
            said.why.as_deref(),
            Some(
                "Eintritt eingestellt, unter Einstellungen › Notfallregel. Von selbst läge er bei 105 °C."
            )
        );
        // Nothing to control: the threshold and that there is nothing to
        // move, armed or holding alike, unless the service reports an
        // emergency.
        for hold in [None, Some(Hold::Nothing)] {
            let said = rule_of(Some(&rule), hold, false, words);
            assert_eq!(said.tone, RuleTone::Good);
            assert_eq!(said.says, words.rule_with_nothing_to_move(105.0));
            assert!(!said.why.clone().unwrap_or_default().contains("Übernahme"));
        }
        assert_eq!(
            rule_of(Some(&rule), Some(Hold::Outputs), false, words).tone,
            RuleTone::Bad
        );
        assert_eq!(
            rule_of(None, Some(Hold::Outputs), false, words).says,
            words.warning("emergency_unarmed")
        );
    }

    #[test]
    fn the_power_facts_are_what_the_processor_states() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let stated = a_processor(
            0,
            json!({
                "power_limits": {
                    "pl1": { "watts": 28, "window_s": 28, "enabled": true, "clamped": false },
                    "pl2": { "watts": 64, "window_s": 0.002_441_406_25, "enabled": true, "clamped": false },
                    "locked": true,
                },
                "power_info": { "design_watts": 28 },
                "turbo_mhz": [4800, 4800, 4500, 4500],
            }),
        );
        let rows = power_facts_of(Some(&stated), words);
        assert_eq!(
            rows.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(),
            [
                words.power_limit_pl1(),
                words.power_limit_pl2(),
                words.design_power(),
                words.turbo_clock()
            ]
        );
        assert_eq!(
            rows.iter().map(|row| row.value.clone()).collect::<Vec<_>>(),
            [
                words.power_limit(28.0, 28.0, true),
                words.power_limit(64.0, 0.002_441_406_25, true),
                words.watts_figure(28.0),
                words.turbo_up_to(4800.0)
            ]
        );
        assert_eq!(rows[0].why, Some(words.power_limits_why(true)));
        assert_eq!(rows[2].why, None);
        assert_eq!(
            rows[3].why,
            Some(words.turbo_steps_why(&[4800.0, 4800.0, 4500.0, 4500.0]))
        );
        let steps = a_processor(0, json!({ "turbo_mhz": [3700, 3900, 3800] }));
        assert_eq!(
            power_facts_of(Some(&steps), words)
                .iter()
                .map(|row| row.value.clone())
                .collect::<Vec<_>>(),
            [words.turbo_up_to(3900.0)]
        );
        assert_eq!(
            power_facts_of(Some(&a_processor(0, json!({}))), words),
            Vec::new()
        );
        assert_eq!(power_facts_of(None, words), Vec::new());
        // The time held by power: the package's, else the cores'.
        let both = a_processor(0, json!({ "limited_package": "p", "limited_cores": "c" }));
        let now = |id: &str| match id {
            "p" => Some(12.0),
            "c" => Some(40.0),
            _ => None,
        };
        assert_eq!(
            limited_of(&both, &now, words),
            Some(PowerRow {
                name: words.power_limited().to_owned(),
                value: format!("{} %", words.reading(Some(12.0), "load")),
                why: Some(words.power_limited_why().to_owned()),
            })
        );
        let cores = a_processor(0, json!({ "limited_cores": "c" }));
        assert_eq!(
            limited_of(&cores, &now, words).map(|row| row.value),
            Some(format!("{} %", words.reading(Some(40.0), "load")))
        );
        let silent = a_processor(0, json!({ "limited_package": "x" }));
        assert_eq!(
            limited_of(&silent, &now, words).map(|row| row.value),
            Some(words.reading(None, "load"))
        );
        assert_eq!(limited_of(&a_processor(0, json!({})), &now, words), None);
    }

    #[test]
    fn the_chip_s_own_limit_is_said_and_explained() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let limits = limits_of(
            Some(&a_processor(0, json!({ "tcc_offset_kelvin": 5 }))),
            words,
        );
        assert_eq!(
            limits
                .iter()
                .map(|limit| limit.name.as_str())
                .collect::<Vec<_>>(),
            [words.throttle_point(), words.tj_max(), words.tcc_offset()]
        );
        assert_eq!(limits[2].value, words.kelvin(5.0));
        let none = limits_of(Some(&a_processor(0, json!({}))), words);
        assert_eq!(none[2].value, words.kelvin(0.0));
        let amd = a_processor(
            0,
            json!({ "vendor": "amd", "throttle_celsius": null, "tj_max_celsius": null }),
        );
        let limits = limits_of(Some(&amd), words);
        assert_eq!(limits.len(), 2);
        assert!(
            limits
                .iter()
                .all(|limit| limit.unreported && limit.value == words.not_reported())
        );
        assert_eq!(limits_of(None, words), Vec::new());
        assert_eq!(
            limit_why_of(Some(&a_processor(0, json!({}))), words).as_deref(),
            Some(words.limit_why_intel())
        );
        assert_eq!(
            limit_why_of(Some(&amd), words).as_deref(),
            Some(words.limit_why_amd())
        );
        let other = a_processor(0, json!({ "tj_max_celsius": null }));
        assert_eq!(
            limit_why_of(Some(&other), words).as_deref(),
            Some(words.limit_why_unreported())
        );
        assert_eq!(limit_why_of(None, words), None);
    }

    /// A Ryzen as the service describes one (ADR-0183).
    fn ryzen() -> ProcessorInfo {
        let ids = |what: &str| {
            (0..4)
                .map(|at| format!("cpu/0/{what}/core-{at}"))
                .collect::<Vec<_>>()
        };
        a_processor(
            0,
            json!({
                "vendor": "amd",
                "reading": "tctl",
                "sensor": "cpu/0/temp/tctl",
                "throttle_celsius": null,
                "tj_max_celsius": null,
                "power": "cpu/0/power/package",
                "chiplets": ["cpu/0/temp/ccd-0"],
                "voltages": ids("volt"),
                "clocks": ids("clock"),
                "loads": ids("load"),
                "powers": ids("power"),
                "voltages_requested": true,
                "regulator_core": "cpu/0/volt/svi2-core",
                "regulator_soc": "cpu/0/volt/svi2-soc",
            }),
        )
    }

    #[test]
    fn an_amd_processor_puts_each_core_s_power_first() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let cpu = ryzen();
        let drawn = Given::new(
            Some(60.0),
            &[
                ("cpu/0/power/core-0", 6.0),
                ("cpu/0/power/core-1", 3.0),
                ("cpu/0/volt/svi2-core", 1.05),
            ],
        )
        .hour("cpu/0/power/core-0", &[Some(2.0), Some(9.0)])
        .drawn(&cpu, words);
        assert_eq!(
            drawn
                .groups
                .iter()
                .map(|group| group.key)
                .collect::<Vec<_>>(),
            ["power", "clock", "load", "voltage"]
        );
        let power = &drawn.groups[0];
        assert_eq!(
            (power.tone, power.why.as_deref()),
            (Ink::Series(1), Some(words.cpu_core_power_why()))
        );
        assert!(close(power.rows[0].fill, 6.0 / 9.0 * 100.0));
        assert_eq!(temperature_tone_of(&cpu), Ink::Uncoloured);
        assert_eq!(drawn.keys[0].tone, Ink::Uncoloured);
        let voltage = group(&drawn, "voltage");
        assert_eq!(voltage.name, words.cpu_voltage_requested());
        assert_eq!(
            voltage.why.as_deref(),
            Some(words.cpu_voltage_requested_why())
        );
        assert_eq!(
            drawn.regulators,
            [
                PowerRow {
                    name: words.regulator_core().to_owned(),
                    value: said(Some(1.05), "voltage", words),
                    why: Some(words.regulator_why().to_owned()),
                },
                PowerRow {
                    name: words.regulator_soc().to_owned(),
                    value: words.reading(None, "voltage"),
                    why: None,
                }
            ]
        );
        // Nothing measured, no scale for the power.
        assert!(!Given::new(Some(60.0), &[]).drawn(&cpu, words).groups[0].scaled);
        // No power read per core: no power group, and Tctl keeps the step.
        let without = a_processor(0, json!({ "vendor": "amd", "powers": [], "clocks": ["c"] }));
        assert!(!power_leads_of(&without));
        assert_eq!(temperature_tone_of(&without), Ink::Series(1));
        assert!(
            Given::new(Some(60.0), &[])
                .drawn(&without, words)
                .groups
                .iter()
                .all(|group| group.key != "power")
        );
        // An Intel as it was: the temperature first, the voltage a voltage.
        let intel = Given::new(Some(60.0), &[]).drawn(&a_processor(2, json!({})), words);
        assert_eq!(intel.groups[0].key, "temperature");
        assert_eq!(group(&intel, "voltage").name, words.cpu_voltage());
        assert_eq!(group(&intel, "voltage").why, None);
        assert_eq!(
            group(&intel, "clock").why.as_deref(),
            Some(words.cpu_clock_why())
        );
        assert_eq!(intel.regulators, Vec::new());
        // Only the plane the processor offers, with the sheet.
        let soc = a_processor(0, json!({ "regulator_soc": "s" }));
        let rows = regulators_of(&soc, &|_| None, words);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].why.as_deref(), Some(words.regulator_why()));
    }

    #[test]
    fn the_smu_table_is_read_off_the_frame_while_it_is_read() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let reading = a_processor(
            0,
            json!({ "smu": {
                "offered": true, "state": "reading", "code_name": "matisse",
                "tdc": "t", "edc": "e", "fabric_clock": "f", "uncore_clock": "u",
                "memory_clock": "m", "soc_temperature": "s",
            }}),
        );
        let now = |id: &str| match id {
            "t" => Some(31.5),
            "f" | "u" | "m" => Some(1600.0),
            "s" => Some(42.25),
            _ => None,
        };
        let rows = smu_rows_of(&reading, &now, words);
        assert_eq!(
            rows.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(),
            [
                words.smu_tdc(),
                words.smu_edc(),
                words.smu_fabric_clock(),
                words.smu_uncore_clock(),
                words.smu_memory_clock(),
                words.smu_soc_temperature()
            ]
        );
        assert_eq!(rows[0].value, said(Some(31.5), "current", words));
        assert_eq!(rows[1].value, words.reading(None, "current"));
        assert_eq!(
            rows[2].value,
            format!(
                "{} {}",
                words.reading(Some(1600.0), "clock"),
                words.unit("clock", None)
            )
        );
        assert_eq!(rows[5].value, said(Some(42.25), "temperature", words));
        assert_eq!(rows[0].why.as_deref(), Some(words.smu_currents_why()));
        assert!(rows.iter().skip(1).all(|row| row.why.is_none()));
        // A value the layout does not name has no row; the sheet moves with
        // the currents.
        let fewer = a_processor(
            0,
            json!({ "smu": { "offered": true, "state": "reading", "edc": "e" }}),
        );
        let rows = smu_rows_of(&fewer, &now, words);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].why.as_deref(), Some(words.smu_currents_why()));
        let off = a_processor(0, json!({ "smu": { "offered": true, "state": "off" }}));
        assert_eq!(smu_rows_of(&off, &now, words), Vec::new());
        assert_eq!(
            smu_rows_of(&a_processor(0, json!({})), &now, words),
            Vec::new()
        );
    }

    #[test]
    fn a_row_names_its_core_in_the_tip_in_every_group() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let cpu = a_processor(2, json!({}));
        let drawn = Given::new(Some(60.0), &[("cpu/0/temp/core/0", 44.0)]).drawn(&cpu, words);
        let row = &drawn.groups[0].rows[0];
        assert_eq!(
            row.about,
            format!(
                "cpu/0/temp/core/0: {}",
                said(Some(44.0), "temperature", words)
            )
        );
        assert_eq!(row.label, "#1");
        assert_eq!(row.name.as_deref(), Some("cpu/0/temp/core/0"));
        for group in &drawn.groups {
            assert!(
                group.rows[1]
                    .about
                    .ends_with(&words.reading(None, group.key))
            );
        }
    }

    #[test]
    fn the_npu_is_a_field_of_its_own() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let cpu = a_processor(
            4,
            json!({ "npu": "cpu/0/load/npu", "power": "cpu/0/power/package" }),
        );
        let drawn = Given::new(Some(60.0), &[("cpu/0/load/npu", 34.4)])
            .hour("cpu/0/load/npu", &[Some(30.0), Some(40.0), Some(35.0)])
            .drawn(&cpu, words);
        assert_eq!(drawn.keys.len(), 4);
        let npu = drawn.npu.unwrap_or_else(|| panic!("an NPU"));
        assert_eq!((npu.key, npu.tone), ("npu", Ink::Uncoloured));
        assert_eq!(npu.why.as_deref(), Some(words.cpu_npu_why()));
        assert_eq!(npu.figure, words.reading(Some(34.4), "load"));
        assert!(
            Given::new(Some(60.0), &[])
                .drawn(&a_processor(4, json!({})), words)
                .npu
                .is_none()
        );
    }

    /// The heights of the line of each field's hour on a processor of two
    /// cores that reads its power as well, each rounded to a tenth as the
    /// path writes it (`heights`).
    fn heights(record: &[(&str, &[f64])]) -> BTreeMap<&'static str, Vec<f64>> {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let cpu = a_processor(2, json!({ "power": "cpu/0/power/package" }));
        let mut given = Given::new(Some(60.0), &[]);
        for (id, values) in record {
            let values: Vec<Option<f64>> = values.iter().copied().map(Some).collect();
            given = given.hour(id, &values);
        }
        given
            .drawn(&cpu, words)
            .keys
            .into_iter()
            .map(|key| {
                (
                    key.key,
                    key.hour
                        .runs
                        .iter()
                        .flat_map(|run| run.line.iter().map(|(_, y)| (y * 10.0).round() / 10.0))
                        .collect(),
                )
            })
            .collect()
    }

    /// "draws the load against a hundred, from the lower edge": the mean
    /// over the two cores, 0, 5, 50 and 100 per cent.
    #[test]
    fn draws_the_load_against_a_hundred_from_the_lower_edge() {
        let drawn = heights(&[
            ("cpu/0/load/core/0", &[0.0, 4.0, 40.0, 100.0]),
            ("cpu/0/load/core/1", &[0.0, 6.0, 60.0, 100.0]),
        ]);
        assert_eq!(drawn["load"], [34.0, 32.5, 18.5, 3.0]);
    }

    /// "lays a processor that did nothing all hour near the foot of its
    /// field, not through its middle": two per cent of the 31 the line
    /// has.
    #[test]
    fn lays_a_processor_that_did_nothing_all_hour_near_the_foot_of_its_field() {
        let drawn = heights(&[
            ("cpu/0/load/core/0", &[2.0, 2.0, 2.0]),
            ("cpu/0/load/core/1", &[2.0, 2.0, 2.0]),
        ]);
        assert_eq!(drawn["load"], [33.4, 33.4, 33.4]);
    }

    /// "draws the power from nought to the highest reading of its hour".
    #[test]
    fn draws_the_power_from_nought_to_the_highest_reading_of_its_hour() {
        let drawn = heights(&[("cpu/0/power/package", &[10.0, 65.0, 30.0])]);
        assert!((drawn["power"][1] - 3.0).abs() < 1e-9);
        assert!((drawn["power"][0] - (34.0 - (10.0 / 65.0) * 31.0)).abs() < 0.05);
        // An hour of a watt or two against the floor of five, not stretched
        // over the field.
        let quiet = heights(&[("cpu/0/power/package", &[0.0, 1.0, 0.0])]);
        assert_eq!(quiet["power"], [34.0, 27.8, 34.0]);
    }

    /// "draws the clock from nought to the highest mean of its hour".
    #[test]
    fn draws_the_clock_from_nought_to_the_highest_mean_of_its_hour() {
        let drawn = heights(&[
            ("cpu/0/clock/core/0", &[1600.0, 4800.0, 3200.0]),
            ("cpu/0/clock/core/1", &[1600.0, 4800.0, 3200.0]),
        ]);
        assert_eq!(drawn["clock"], [23.7, 3.0, 13.3]);
    }

    /// "draws the temperature as it was: hung round its own readings".
    #[test]
    fn draws_the_temperature_as_it_was_hung_round_its_own_readings() {
        let drawn = heights(&[("cpu/0/temp/package", &[60.0, 70.0, 65.0])]);
        assert_eq!(drawn["temperature"], [31.0, 3.0, 17.0]);
        let still = heights(&[("cpu/0/temp/package", &[45.0, 45.0, 45.0])]);
        assert_eq!(still["temperature"], [17.0, 17.0, 17.0]);
    }

    /// "leaves a machine with outputs as it was, whatever else holds
    /// them": wherever the status holds the outputs short of having none
    /// to write, and before the service has said anything, the rule's entry
    /// is the one of a machine with outputs.
    #[test]
    fn leaves_a_machine_with_outputs_as_it_was_whatever_else_holds_them() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let notebook = a_rule(json!({}));
        for holding in [
            None,
            Some("nothing_assigned"),
            Some("released"),
            Some("unguarded"),
            Some("data_directory_unsafe"),
            Some("starting"),
        ] {
            let mut status = json!({
                "regulating": true, "emergency": false, "emergency_state": "armed",
                "uptime_s": 60, "cycles": 60,
            });
            if let Some(holding) = holding {
                status["regulating"] = json!(false);
                status["holding"] = json!(holding);
            }
            let status: SystemStatus =
                serde_json::from_value(status).unwrap_or_else(|error| panic!("{error}"));
            let controllable = !nothing_to_control(Some(&status));
            assert!(controllable, "{holding:?}");
            for hold in [None, Some(Hold::Nothing), Some(Hold::Outputs)] {
                assert_eq!(
                    rule_of(Some(&notebook), hold, controllable, words),
                    rule_of(Some(&notebook), hold, true, words),
                    "{holding:?} {hold:?}"
                );
            }
            assert_eq!(
                rule_of(Some(&notebook), None, controllable, words).says,
                "Übernahme ab 105 °C nach 10 s, zurück unter 95 °C"
            );
        }
        assert_eq!(
            rule_of(Some(&notebook), None, !nothing_to_control(None), words),
            rule_of(Some(&notebook), None, true, words)
        );
        // Where there is no source, the warning and nothing else.
        assert_eq!(
            rule_of(None, None, false, words),
            rule_of(None, None, true, words)
        );
    }

    /// "says the same of a rule without a source, however a rule would
    /// hold": the warning whatever is handed in beside it; and the three
    /// states of a rule with a source are three entries.
    #[test]
    fn says_the_same_of_a_rule_without_a_source_however_a_rule_would_hold() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let bare = rule_of(None, None, true, words);
        assert_eq!(rule_of(None, Some(Hold::Outputs), true, words), bare);
        assert_eq!(rule_of(None, Some(Hold::Nothing), true, words), bare);
        let rule = a_rule(json!({}));
        assert_ne!(
            rule_of(Some(&rule), Some(Hold::Outputs), true, words),
            rule_of(Some(&rule), Some(Hold::Nothing), true, words)
        );
        assert_ne!(
            rule_of(Some(&rule), Some(Hold::Nothing), true, words),
            rule_of(Some(&rule), None, true, words)
        );
    }

    /// "leaves out what the processor did not state": a disabled PL1
    /// alone, and a power information with nothing this page says.
    #[test]
    fn leaves_out_what_the_processor_did_not_state() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let rows = power_facts_of(
            Some(&a_processor(
                0,
                json!({
                    "power_limits": {
                        "pl1": { "watts": 77, "window_s": 1, "enabled": false, "clamped": false },
                        "locked": false,
                    },
                    "power_info": { "minimum_watts": 10 },
                }),
            )),
            words,
        );
        assert_eq!(
            rows.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(),
            [words.power_limit_pl1()]
        );
        assert_eq!(rows[0].value, words.power_limit(77.0, 1.0, false));
        assert_eq!(rows[0].why, Some(words.power_limits_why(false)));
    }

    /// "explains the clock as the one a core runs at while it works": the
    /// group's sheet and the field's, on either vendor (decided on
    /// 2026-10-22).
    #[test]
    fn explains_the_clock_as_the_one_a_core_runs_at_while_it_works() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        for cpu in [a_processor(4, json!({ "powers": [] })), ryzen()] {
            let drawn = Given::new(Some(60.0), &[]).drawn(&cpu, words);
            assert_eq!(
                group(&drawn, "clock").why.as_deref(),
                Some(words.cpu_clock_why()),
                "{}",
                cpu.vendor
            );
            assert_eq!(
                drawn
                    .keys
                    .iter()
                    .find(|key| key.key == "clock")
                    .and_then(|key| key.why.as_deref()),
                Some(words.cpu_clock_mean_why()),
                "{}",
                cpu.vendor
            );
        }
    }

    /// "keeps the temperature's place where a processor would report both":
    /// an Intel with each core's temperature and its power keeps the
    /// temperature first.
    #[test]
    fn keeps_the_temperature_s_place_where_a_processor_would_report_both() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let both = a_processor(
            4,
            json!({ "powers": (0..4).map(|at| format!("cpu/0/power/core/{at}")).collect::<Vec<_>>() }),
        );
        assert_eq!(temperature_tone_of(&both), Ink::Series(1));
        let keys: Vec<&str> = Given::new(Some(60.0), &[])
            .drawn(&both, words)
            .groups
            .iter()
            .map(|group| group.key)
            .collect();
        assert_eq!(keys, ["temperature", "clock", "load", "voltage"]);
    }

    /// The NPU's load: "carries its hour, drawn from nought to a hundred,
    /// and its mean".
    #[test]
    fn the_npu_carries_its_hour_drawn_from_nought_to_a_hundred_and_its_mean() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let cpu = a_processor(
            4,
            json!({ "npu": "cpu/0/load/npu", "power": "cpu/0/power/package" }),
        );
        let npu = Given::new(Some(60.0), &[("cpu/0/load/npu", 34.0)])
            .hour("cpu/0/load/npu", &[Some(30.0), Some(34.0), Some(38.0)])
            .drawn(&cpu, words)
            .npu
            .unwrap_or_else(|| panic!("an NPU"));
        assert_ne!(npu.hour.runs.len(), 0);
        assert_eq!(
            npu.facts
                .iter()
                .map(|fact| fact.value.clone())
                .collect::<Vec<_>>(),
            [format!("{} %", words.reading(Some(34.0), "load"))]
        );
        // From nought to a hundred: 38 per cent stands far under the top.
        let top = npu
            .hour
            .runs
            .iter()
            .flat_map(|run| run.line.iter().map(|(_, y)| *y))
            .fold(f64::INFINITY, f64::min);
        assert!(top > 15.0, "{top}");
    }

    /// The NPU's load: "says a stale reading as its last value, as the
    /// other single sensors do".
    #[test]
    fn the_npu_says_a_stale_reading_as_its_last_value() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let cpu = a_processor(4, json!({ "npu": "cpu/0/load/npu" }));
        let quality = ValueQuality {
            index: 0,
            state: hwcockpit_ipc::ValueState::Stale,
            last: Some(31.5),
            since: None,
        };
        let now = |_: &str| None;
        let name_of = |id: &str| id.to_owned();
        let samples_of = |_: &str| Readings::given(&[], &[]);
        let quality_of = |id: &str| (id == "cpu/0/load/npu").then(|| quality.clone());
        let drawn = drawn_of(
            &cpu,
            &Reads {
                value: Some(60.0),
                watts: None,
                now: &now,
                name_of: &name_of,
                samples_of: &samples_of,
                quality_of: &quality_of,
            },
            words,
        );
        assert_eq!(drawn.npu.and_then(|npu| npu.quality), Some(quality));
    }

    /// The card worked out from the record's hour read in place says to the
    /// last figure what it says worked out from a copy of the hour, as the page
    /// took one for every sensor.
    #[test]
    fn the_card_read_from_the_record_in_place_says_what_its_copy_says() {
        use crate::charts::history::Record;
        let speech = speech();
        let words: &dyn Words = &*speech;
        let cpu = a_processor(
            4,
            json!({
                "power": "cpu/0/power/package",
                "npu": "cpu/0/load/npu",
                "powers": (0..4).map(|at| format!("cpu/0/power/core/{at}")).collect::<Vec<_>>(),
            }),
        );
        let mut ids: Vec<String> = vec![cpu.sensor.clone()];
        for list in [
            &cpu.cores,
            &cpu.clocks,
            &cpu.loads,
            &cpu.voltages,
            &cpu.powers,
        ] {
            ids.extend(list.iter().cloned());
        }
        ids.extend(cpu.power.iter().chain(&cpu.npu).cloned());
        let layout: hwcockpit_ipc::Layout = serde_json::from_value(json!({
            "layout": 1,
            "sensors": ids.iter().map(|id| json!({ "id": id, "kind": "temperature", "name": id })).collect::<Vec<_>>(),
            "controls": [],
        }))
        .unwrap_or_else(|error| panic!("a layout: {error}"));
        let mut record = Record::default();
        record.enumerated(&layout);
        for second in 0..40_u32 {
            let s: Vec<Option<f64>> = (0..ids.len())
                .map(|at| {
                    let at = u32::try_from(at).unwrap_or_default();
                    ((second + at) % 7 != 0)
                        .then(|| 30.0 + f64::from(second) * 0.37 + f64::from(at) * 1.1)
                })
                .collect();
            let frame: hwcockpit_ipc::Frame = serde_json::from_value(json!({
                "seq": 1,
                "t": 1_700_000_000_000_u64 + u64::from(second) * 1000,
                "layout": 1,
                "s": s,
                "c": [],
            }))
            .unwrap_or_else(|error| panic!("a frame: {error}"));
            record.record(&frame);
        }
        let columns: BTreeMap<String, Column> = ids
            .iter()
            .map(|id| {
                let samples = record.plot(&[id]);
                let values = samples.lines.into_iter().next().unwrap_or_default();
                (id.clone(), (samples.t, values))
            })
            .collect();
        let now = |id: &str| (id != "cpu/0/clock/core/1").then_some(41.5);
        let name_of = |id: &str| id.to_owned();
        let quality_of = |_: &str| None;
        let in_place = |id: &str| record.readings(id);
        let copied = |id: &str| {
            columns.get(id).map_or_else(
                || Readings::given(&[], &[]),
                |(moments, values)| Readings::given(moments, values),
            )
        };
        let read = drawn_of(
            &cpu,
            &Reads {
                value: Some(55.0),
                watts: Some(65.0),
                now: &now,
                name_of: &name_of,
                samples_of: &in_place,
                quality_of: &quality_of,
            },
            words,
        );
        let copy = drawn_of(
            &cpu,
            &Reads {
                value: Some(55.0),
                watts: Some(65.0),
                now: &now,
                name_of: &name_of,
                samples_of: &copied,
                quality_of: &quality_of,
            },
            words,
        );
        assert_eq!(format!("{read:?}"), format!("{copy:?}"));
        // The hour was there to be read: every field says its three facts.
        assert!(
            read.keys.iter().all(|key| !key.facts.is_empty()),
            "{read:?}"
        );
        assert!(read.groups.iter().all(|group| group.range.is_some()));
    }

    #[test]
    fn the_power_plan_s_switches_are_moments_named_by_the_mode() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let power: PowerPlanInfo = serde_json::from_value(json!({
            "plan": "Ausbalanciert",
            "mode": "balanced",
            "changes": [
                { "at": 1000, "plan": "Ausbalanciert", "mode": "best_performance" },
                { "at": 2000, "plan": "Höchstleistung" },
            ],
        }))
        .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(
            power_moments_of(Some(&power), words),
            [
                Moment {
                    at: 1000,
                    label: words.power_mode("best_performance").to_owned()
                },
                Moment {
                    at: 2000,
                    label: "Höchstleistung".to_owned()
                },
            ]
        );
        assert_eq!(
            power_now_of(Some(&power), words),
            Some(words.power_plan_said(Some("Ausbalanciert"), Some("balanced")))
        );
        assert_eq!(power_moments_of(None, words), Vec::new());
        assert_eq!(power_now_of(None, words), None);
    }
}

#[cfg(test)]
mod standing {
    //! "a machine with nothing to control", which tests
    //! `nothing_to_control` - kept here, beside the processor page's rule
    //! that asks it.

    use serde_json::json;

    use super::*;

    /// A status as `a_status` writes it, regulating unless `holding` says
    /// why not.
    fn status(holding: Option<&str>) -> SystemStatus {
        let mut status = json!({
            "regulating": true, "emergency": false, "emergency_state": "armed",
            "uptime_s": 60, "cycles": 60,
        });
        if let Some(holding) = holding {
            status["regulating"] = json!(false);
            status["holding"] = json!(holding);
        }
        serde_json::from_value(status).expect("a status")
    }

    /// "is what the status bar's "nur Messwerte" says for its two reasons".
    #[test]
    fn is_what_the_status_bar_s_nur_messwerte_says_for_its_two_reasons() {
        for holding in ["no_control", "no_writable_control"] {
            assert!(
                nothing_to_control(Some(&status(Some(holding)))),
                "{holding}"
            );
        }
    }

    /// "is not a machine that regulates, waits, or has handed its outputs
    /// over".
    #[test]
    fn is_not_a_machine_that_regulates_waits_or_has_handed_its_outputs_over() {
        assert!(!nothing_to_control(Some(&status(None))));
        for holding in [
            "nothing_assigned",
            "released",
            "emergency_unarmed",
            "unguarded",
            "data_directory_unsafe",
            "starting",
        ] {
            assert!(
                !nothing_to_control(Some(&status(Some(holding)))),
                "{holding}"
            );
        }
    }

    /// "is not said before the service has said anything".
    #[test]
    fn is_not_said_before_the_service_has_said_anything() {
        assert!(!nothing_to_control(None));
    }
}
