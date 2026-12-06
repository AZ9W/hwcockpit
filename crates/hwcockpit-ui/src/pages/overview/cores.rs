// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The cores and the chiplets as the processor's card draws them: the core
//! band's lanes, the rule it is read against, its ends, and the warmest
//! reading with the spread under it - [`CORE_FLOOR`], [`extremes`],
//! [`core_ceiling_of`], [`core_throttle_of`], [`core_scale_of`],
//! [`cores_of`] and [`chiplets_of`], and [`temperature_end_of`] of the
//! processor.

use hwcockpit_ipc::ProcessorInfo;

use crate::pages::overview::figures::Lookup;

/// The foot of the core band, in degrees (`CORE_FLOOR`). The band's ceiling
/// is the limit the processor reports (`core_ceiling_of`, ADR-0150).
pub(crate) const CORE_FLOOR: f64 = 40.0;

/// The share of the band a bar is drawn at at the very least, in per cent
/// (`CORE_MIN_SHARE`): a core below the floor would otherwise leave its lane
/// empty, which means a core that said nothing.
const CORE_MIN_SHARE: f64 = 4.0;

/// The steps the band is ruled in, and which of them carry a number
/// (`CORE_STEP`, `CORE_SAID_STEP`).
const CORE_STEP: f64 = 10.0;
const CORE_SAID_STEP: f64 = 20.0;

/// How far from the ceiling - and from the throttling point's line - a
/// twenty may stand and still carry its number, as a share of the band
/// (`CORE_MARK_CLEAR`).
const CORE_MARK_CLEAR: f64 = 0.2;

/// The warmest of a set of readings, and how far the coldest is below it;
/// no spread for a single reading (`extremes`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Extremes {
    pub(crate) peak: Option<f64>,
    pub(crate) spread: Option<f64>,
}

/// `extremes`.
pub(crate) fn extremes(measured: &[f64]) -> Extremes {
    let peak = measured.iter().copied().reduce(f64::max);
    let low = measured.iter().copied().reduce(f64::min);
    Extremes {
        peak,
        spread: match (peak, low) {
            (Some(peak), Some(low)) if measured.len() > 1 => Some(peak - low),
            _ => None,
        },
    }
}

/// Where a processor's temperatures end, shared with the processor's
/// page.
pub(crate) use crate::processor::temperature_end_of;

/// The ceiling of the core band (ADR-0150): never worked
/// out from the readings, never a round fallback.
pub(crate) fn core_ceiling_of(processor: Option<&ProcessorInfo>) -> Option<f64> {
    temperature_end_of(processor).ceiling
}

/// The throttling point where it stands inside the band as a mark:
/// nothing where it is the ceiling or lies at or under
/// the floor.
pub(crate) fn core_throttle_of(processor: Option<&ProcessorInfo>) -> Option<f64> {
    temperature_end_of(processor)
        .throttle
        .filter(|throttle| *throttle > CORE_FLOOR)
}

/// One line of the rule the band is read against (`CoreMark`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CoreMark {
    /// The reading it stands for, in degrees.
    pub(crate) value: f64,
    /// How far up the band, in per cent of its height.
    pub(crate) share: f64,
    /// The ceiling, the top edge in its own colour.
    pub(crate) limit: bool,
    /// Whether it carries its number.
    pub(crate) said: bool,
    /// The throttling point as a mark inside the band.
    pub(crate) throttle: bool,
}

/// The rule: every whole ten inside the band, the throttling point where it
/// is a mark inside it, and the ceiling last.
pub(crate) fn core_scale_of(ceiling: Option<f64>, throttle: Option<f64>) -> Vec<CoreMark> {
    let Some(ceiling) = ceiling else {
        return Vec::new();
    };
    let span = (ceiling - CORE_FLOOR).max(1.0);
    let mut marks = Vec::new();
    // The first whole ten above the floor: the floor itself carries no line.
    let mut value = (CORE_FLOOR / CORE_STEP).floor() * CORE_STEP + CORE_STEP;
    while value < ceiling {
        let close = throttle.is_some_and(|throttle| (value - throttle).abs() < CORE_STEP / 2.0);
        if !close {
            marks.push(CoreMark {
                value,
                share: (value - CORE_FLOOR) / span * 100.0,
                limit: false,
                said: value % CORE_SAID_STEP == 0.0
                    && (ceiling - value) / span >= CORE_MARK_CLEAR
                    && throttle
                        .is_none_or(|throttle| (throttle - value).abs() / span >= CORE_MARK_CLEAR),
                throttle: false,
            });
        }
        value += CORE_STEP;
    }
    if let Some(throttle) =
        throttle.filter(|throttle| *throttle > CORE_FLOOR && *throttle < ceiling)
    {
        // After the tens, so it is drawn over one it stands close to.
        marks.push(CoreMark {
            value: throttle,
            share: (throttle - CORE_FLOOR) / span * 100.0,
            limit: false,
            said: true,
            throttle: true,
        });
    }
    // The ceiling last, drawn over the ten below it.
    marks.push(CoreMark {
        value: ceiling,
        share: 100.0,
        limit: true,
        said: true,
        throttle: false,
    });
    marks
}

/// How a lane's bar is coloured (`Lane.tone`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    /// At or past the throttling point.
    Hot,
    /// The warmest of them.
    Top,
}

/// One lane of the core band (`Lane`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Lane {
    /// The sensor.
    pub(crate) id: String,
    /// What the layout calls the core, for the lane's tip.
    pub(crate) name: String,
    /// Which core it is, counted from one in the processor's order.
    pub(crate) number: usize,
    /// What it reads.
    pub(crate) value: Option<f64>,
    /// Where in the band the reading stands, in per cent; nothing without a
    /// ceiling or a reading.
    pub(crate) height: Option<f64>,
    pub(crate) tone: Option<Tone>,
}

/// The cores as the band draws them (`Cores`).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Cores {
    pub(crate) peak: Option<f64>,
    pub(crate) spread: Option<f64>,
    pub(crate) lanes: Vec<Lane>,
}

/// One lane per core in the processor's own order, with the warmest and
/// the spread. A core is marked out from the throttling point,
/// not from the end of the band (ADR-0150).
pub(crate) fn cores_of(
    processor: Option<&ProcessorInfo>,
    look: &Lookup<'_>,
    ceiling: Option<f64>,
) -> Cores {
    let ids: &[String] = processor.map_or(&[], |processor| &processor.cores);
    let span = ceiling.map(|ceiling| (ceiling - CORE_FLOOR).max(1.0));
    let read: Vec<(&String, Option<f64>)> = ids.iter().map(|id| (id, look.now(Some(id)))).collect();
    let measured: Vec<f64> = read.iter().filter_map(|(_, value)| *value).collect();
    let reckoned = extremes(&measured);
    let acts = processor
        .and_then(|processor| processor.throttle_celsius)
        .map(f64::from)
        .or(ceiling);
    Cores {
        peak: reckoned.peak,
        spread: reckoned.spread,
        lanes: read
            .into_iter()
            .enumerate()
            .map(|(index, (id, value))| Lane {
                id: id.clone(),
                name: look.named(id),
                number: index + 1,
                value,
                height: match (value, span) {
                    (Some(value), Some(span)) => {
                        Some(((value - CORE_FLOOR) / span * 100.0).clamp(CORE_MIN_SHARE, 100.0))
                    }
                    _ => None,
                },
                tone: value.and_then(|value| {
                    if acts.is_some_and(|acts| value >= acts) {
                        Some(Tone::Hot)
                    } else if Some(value) == reckoned.peak {
                        Some(Tone::Top)
                    } else {
                        None
                    }
                }),
            })
            .collect(),
    }
}

/// The chiplets, where the processor reports those instead of cores
/// (ADR-0045): how many, the warmest and the spread. None where cores
/// arrived.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Chiplets {
    pub(crate) count: usize,
    pub(crate) peak: Option<f64>,
    pub(crate) spread: Option<f64>,
}

/// The chiplets of the processor, as [`Chiplets`] says them.
pub(crate) fn chiplets_of(processor: Option<&ProcessorInfo>, look: &Lookup<'_>) -> Chiplets {
    let ids: &[String] = match processor {
        Some(processor) if processor.cores.is_empty() => &processor.chiplets,
        _ => &[],
    };
    let measured: Vec<f64> = ids.iter().filter_map(|id| look.now(Some(id))).collect();
    let reckoned = extremes(&measured);
    Chiplets {
        count: ids.len(),
        peak: reckoned.peak,
        spread: reckoned.spread,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    //! The cores, their band and its rule.

    use super::*;
    use crate::model::Model;

    /// A processor with so many cores, its throttling point
    /// at 90 unless `parts` says otherwise.
    pub(crate) fn a_processor(cores: usize, parts: serde_json::Value) -> ProcessorInfo {
        let mut processor = serde_json::json!({
            "vendor": "intel",
            "brand": "Core",
            "family": 6,
            "model": 1,
            "sensor": "cpu/0/temp/package",
            "reading": "package",
            "throttle_celsius": 90,
            "module": { "name": "IntelMSR", "release": "PawnIO.Modules 0.2.3" },
            "cores": (0..cores).map(|at| format!("cpu/0/temp/core/{at}")).collect::<Vec<_>>(),
            "chiplets": [],
            "voltages": [],
            "clocks": [],
            "loads": [],
            "core_classes": [],
        });
        if let (Some(into), serde_json::Value::Object(from)) = (processor.as_object_mut(), parts) {
            into.extend(from);
        }
        serde_json::from_value(processor).expect("a processor")
    }

    /// A model whose layout holds these temperatures and whose frame reads
    /// them (`machine`).
    pub(crate) fn machine(readings: &[(&str, Option<f64>)], kind: &str) -> Model {
        Model {
            sensors: serde_json::from_value(serde_json::Value::Array(
                readings
                    .iter()
                    .map(|(id, _)| serde_json::json!({ "id": id, "name": id, "kind": kind, "unit": "" }))
                    .collect(),
            ))
            .expect("sensors"),
            now: readings.iter().map(|(_, value)| *value).collect(),
            ..Model::default()
        }
    }

    fn lanes_of(values: &[Option<f64>], parts: serde_json::Value) -> Vec<Lane> {
        let processor = a_processor(values.len(), parts);
        let readings: Vec<(&str, Option<f64>)> = processor
            .cores
            .iter()
            .zip(values)
            .map(|(id, value)| (id.as_str(), *value))
            .collect();
        let model = machine(&readings, "temperature");
        cores_of(
            Some(&processor),
            &Lookup::of(&model),
            core_ceiling_of(Some(&processor)),
        )
        .lanes
    }

    fn close(value: Option<f64>, to: f64) -> bool {
        value.is_some_and(|value| (value - to).abs() < 1e-5)
    }

    #[test]
    fn the_peak_and_the_spread_of_what_the_cores_read() {
        assert_eq!(extremes(&[]), Extremes::default());
        assert_eq!(
            extremes(&[62.0]),
            Extremes {
                peak: Some(62.0),
                spread: None
            }
        );
        assert_eq!(
            extremes(&[62.0, 48.0, 71.0]),
            Extremes {
                peak: Some(71.0),
                spread: Some(23.0)
            }
        );
    }

    #[test]
    fn how_far_up_its_lane_a_core_stands() {
        let lanes = lanes_of(
            &[Some(CORE_FLOOR), Some(65.0), Some(90.0)],
            serde_json::json!({}),
        );
        assert!(close(lanes[0].height, 4.0));
        assert!(close(lanes[1].height, 50.0));
        assert!(close(lanes[2].height, 100.0));
        let idle = &lanes_of(&[Some(30.0)], serde_json::json!({}))[0];
        assert_eq!((idle.height, idle.value), (Some(4.0), Some(30.0)));
        let missing = &lanes_of(&[None], serde_json::json!({}))[0];
        assert_eq!(
            (missing.value, missing.height, missing.tone),
            (None, None, None)
        );
        let unscaled = &lanes_of(
            &[Some(65.0)],
            serde_json::json!({ "throttle_celsius": null }),
        )[0];
        assert_eq!((unscaled.value, unscaled.height), (Some(65.0), None));
        let over = &lanes_of(&[Some(95.0)], serde_json::json!({}))[0];
        assert_eq!(over.height, Some(100.0));
    }

    #[test]
    fn which_core_is_marked_and_why() {
        let tones = |values: &[f64], parts| {
            lanes_of(
                &values.iter().map(|value| Some(*value)).collect::<Vec<_>>(),
                parts,
            )
            .into_iter()
            .map(|lane| lane.tone)
            .collect::<Vec<_>>()
        };
        let none = serde_json::json!({});
        assert_eq!(
            tones(&[55.0, 71.0, 48.0], none.clone()),
            [None, Some(Tone::Top), None]
        );
        assert_eq!(
            tones(&[71.0, 71.0, 48.0], none.clone()),
            [Some(Tone::Top), Some(Tone::Top), None]
        );
        assert_eq!(tones(&[90.0, 55.0], none), [Some(Tone::Hot), None]);
        assert_eq!(
            tones(
                &[95.0, 55.0],
                serde_json::json!({ "throttle_celsius": null })
            ),
            [Some(Tone::Top), None]
        );
    }

    #[test]
    fn the_lines_across_the_core_band() {
        assert_eq!(core_scale_of(None, None), []);
        let marks = core_scale_of(Some(90.0), None);
        assert_eq!(
            marks.iter().map(|mark| mark.value).collect::<Vec<_>>(),
            [50.0, 60.0, 70.0, 80.0, 90.0]
        );
        let last = marks.last().expect("the ceiling");
        assert!(last.limit && (last.share - 100.0).abs() < f64::EPSILON);
        assert_eq!(marks.iter().filter(|mark| mark.limit).count(), 1);
        assert!((marks[0].share - 20.0).abs() < 1e-5);
        assert_eq!(
            marks
                .iter()
                .filter(|mark| mark.said)
                .map(|mark| mark.value)
                .collect::<Vec<_>>(),
            [60.0, 80.0, 90.0]
        );
        let eighty = core_scale_of(Some(84.0), None)
            .into_iter()
            .find(|mark| (mark.value - 80.0).abs() < f64::EPSILON)
            .expect("eighty");
        assert!(!eighty.said);
    }

    #[test]
    fn the_band_of_a_processor_that_reports_its_limit() {
        let notebook = serde_json::json!({ "throttle_celsius": 92, "tj_max_celsius": 110 });
        let processor = a_processor(4, notebook.clone());
        assert_eq!(core_ceiling_of(Some(&processor)), Some(110.0));
        assert_eq!(
            core_ceiling_of(Some(&processor)),
            temperature_end_of(Some(&processor)).ceiling
        );
        assert_eq!(core_throttle_of(Some(&processor)), Some(92.0));
        let flat = a_processor(
            4,
            serde_json::json!({ "throttle_celsius": 100, "tj_max_celsius": 100 }),
        );
        assert_eq!(core_ceiling_of(Some(&flat)), Some(100.0));
        assert_eq!(core_throttle_of(Some(&flat)), None);
        let plain = a_processor(4, serde_json::json!({}));
        assert_eq!(core_ceiling_of(Some(&plain)), Some(90.0));
        assert_eq!(core_throttle_of(Some(&plain)), None);
        let cold = a_processor(
            4,
            serde_json::json!({ "throttle_celsius": 40, "tj_max_celsius": 110 }),
        );
        assert_eq!(core_throttle_of(Some(&cold)), None);

        let degrees = |values: &[f64], parts: serde_json::Value| {
            lanes_of(
                &values.iter().map(|value| Some(*value)).collect::<Vec<_>>(),
                parts,
            )
        };
        let lanes = degrees(&[75.0, 91.0, 92.0, 96.0], notebook.clone());
        assert!(close(lanes[0].height, 50.0));
        assert!(close(lanes[3].height, 80.0));
        assert_eq!(
            lanes.iter().map(|lane| lane.tone).collect::<Vec<_>>(),
            [None, None, Some(Tone::Hot), Some(Tone::Hot)]
        );
        assert_eq!(
            degrees(&[75.0, 91.0], notebook)
                .iter()
                .map(|lane| lane.tone)
                .collect::<Vec<_>>(),
            [None, Some(Tone::Top)]
        );
        assert_eq!(
            degrees(
                &[39.0, 30.0],
                serde_json::json!({ "throttle_celsius": 38, "tj_max_celsius": 110 })
            )
            .iter()
            .map(|lane| lane.tone)
            .collect::<Vec<_>>(),
            [Some(Tone::Hot), None]
        );

        let marks = core_scale_of(Some(110.0), Some(92.0));
        assert_eq!(
            marks.iter().map(|mark| mark.value).collect::<Vec<_>>(),
            [50.0, 60.0, 70.0, 80.0, 100.0, 92.0, 110.0]
        );
        let mark = marks.iter().find(|mark| mark.throttle).expect("the mark");
        assert_eq!(
            *mark,
            CoreMark {
                value: 92.0,
                share: (92.0 - CORE_FLOOR) / (110.0 - CORE_FLOOR) * 100.0,
                limit: false,
                said: true,
                throttle: true,
            }
        );
        assert_eq!(marks.iter().filter(|mark| mark.throttle).count(), 1);
        let said = |throttle: f64| {
            core_scale_of(Some(110.0), Some(throttle))
                .into_iter()
                .filter(|mark| mark.said)
                .map(|mark| mark.value)
                .collect::<Vec<_>>()
        };
        assert_eq!(said(92.0), [60.0, 92.0, 110.0]);
        assert_eq!(said(96.0), [60.0, 80.0, 96.0, 110.0]);
        assert_eq!(
            core_scale_of(Some(110.0), Some(95.0))
                .iter()
                .map(|mark| mark.value)
                .collect::<Vec<_>>(),
            [50.0, 60.0, 70.0, 80.0, 90.0, 100.0, 95.0, 110.0]
        );
        assert_eq!(
            core_scale_of(Some(110.0), None)
                .iter()
                .filter(|mark| mark.throttle)
                .count(),
            0
        );
    }

    #[test]
    fn the_chiplets_are_read_only_where_no_core_arrived() {
        let amd = a_processor(
            0,
            serde_json::json!({ "chiplets": ["cpu/0/temp/ccd-0", "cpu/0/temp/ccd-1"] }),
        );
        let model = machine(
            &[
                ("cpu/0/temp/ccd-0", Some(61.0)),
                ("cpu/0/temp/ccd-1", Some(55.5)),
            ],
            "temperature",
        );
        let chiplets = chiplets_of(Some(&amd), &Lookup::of(&model));
        assert_eq!(
            chiplets,
            Chiplets {
                count: 2,
                peak: Some(61.0),
                spread: Some(5.5)
            }
        );
        let intel = a_processor(2, serde_json::json!({ "chiplets": ["cpu/0/temp/ccd-0"] }));
        assert_eq!(chiplets_of(Some(&intel), &Lookup::of(&model)).count, 0);
    }
}
