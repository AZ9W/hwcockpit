// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the processor's telemetry reads (ADR-0184).
//!
//! An Intel Core Ultra's out-of-band telemetry gives readings nothing else
//! does - the parts around the cores, the memory's temperature and
//! throughput, the graphics die. The service names each quantity's sensor
//! in `processor.telemetry`, under the device it belongs to; a page takes
//! the rows under its own prefix - the processor's page `cpu/0` - so the
//! same quantity never stands on two pages. Only while the service reads
//! the telemetry; otherwise there is nothing of it.

use hwcockpit_ipc::{ProcessorTelemetry, SensorInfo, TelemetrySensors};

use crate::words::Words;
use crate::words::locale::Places;

/// The sixteen quantities, in the protocol's order (`TELEMETRY_FIELDS`).
pub(crate) const TELEMETRY_FIELDS: [&str; 16] = [
    "pch",
    "system_agent",
    "ipu",
    "display",
    "vpu",
    "media",
    "dram",
    "graphics_min",
    "graphics_max",
    "package_power",
    "ia_power",
    "gt_power",
    "memory_read",
    "memory_write",
    "io_read",
    "io_write",
];

/// The sensor the service names for a quantity.
fn sensor_of<'a>(sensors: &'a TelemetrySensors, field: &str) -> Option<&'a str> {
    let id = match field {
        "pch" => &sensors.pch,
        "system_agent" => &sensors.system_agent,
        "ipu" => &sensors.ipu,
        "display" => &sensors.display,
        "vpu" => &sensors.vpu,
        "media" => &sensors.media,
        "dram" => &sensors.dram,
        "graphics_min" => &sensors.graphics_min,
        "graphics_max" => &sensors.graphics_max,
        "package_power" => &sensors.package_power,
        "ia_power" => &sensors.ia_power,
        "gt_power" => &sensors.gt_power,
        "memory_read" => &sensors.memory_read,
        "memory_write" => &sensors.memory_write,
        "io_read" => &sensors.io_read,
        "io_write" => &sensors.io_write,
        _ => return None,
    };
    id.as_deref()
}

/// One quantity under a page's prefix (`TelemetryRow`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TelemetryRow {
    pub(crate) field: &'static str,
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) kind: String,
    /// Whether it rests on Intel's description alone (`from-tables`).
    pub(crate) unproven: bool,
}

/// A sensor's kind read off its identifier, for one the layout lacks
/// (`kind_of`).
fn kind_of(id: &str) -> &'static str {
    if id.contains("/temp/") {
        "temperature"
    } else if id.contains("/power/") {
        "power"
    } else if id.contains("/throughput/") {
        "throughput"
    } else {
        ""
    }
}

/// The quantities the service names a sensor for under `prefix`, in the
/// protocol's order; none unless it reads the telemetry.
pub(crate) fn telemetry_rows_of(
    telemetry: Option<&ProcessorTelemetry>,
    prefix: &str,
    sensors: &[SensorInfo],
    words: &dyn Words,
) -> Vec<TelemetryRow> {
    let Some(telemetry) = telemetry.filter(|telemetry| telemetry.state == "reading") else {
        return Vec::new();
    };
    let start = format!("{prefix}/");
    TELEMETRY_FIELDS
        .iter()
        .filter_map(|field| {
            let id = sensor_of(&telemetry.sensors, field)?;
            if !id.starts_with(&start) {
                return None;
            }
            let sensor = sensors.iter().find(|each| each.id == id);
            Some(TelemetryRow {
                field,
                id: id.to_owned(),
                name: words.telemetry_label(field).to_owned(),
                kind: sensor.map_or_else(|| kind_of(id).to_owned(), |sensor| sensor.kind.clone()),
                unproven: sensor
                    .is_some_and(|sensor| sensor.trust.as_deref() == Some("from-tables")),
            })
        })
        .collect()
}

/// A reading of the telemetry in words: a temperature to the tenth, the
/// rest with their units, a dash where there is none.
pub(crate) fn telemetry_figure(value: Option<f64>, kind: &str, words: &dyn Words) -> String {
    let Some(value) = value else {
        return words.reading(None, kind);
    };
    if kind == "temperature" {
        return words.locale().temperature(
            value,
            Places {
                places: 1,
                fixed: true,
            },
        );
    }
    format!(
        "{} {}",
        words.reading(Some(value), kind),
        words.unit(kind, Some(value))
    )
    .trim()
    .to_owned()
}

/// One region of the telemetry: its GUID and what became of it
/// (`TelemetryRegionRow`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TelemetryRegionRow {
    pub(crate) key: usize,
    pub(crate) guid: String,
    pub(crate) verdict: String,
}

/// Every region the service found, while it reads the telemetry
/// (`telemetry_regions_of`).
pub(crate) fn telemetry_regions_of(
    telemetry: Option<&ProcessorTelemetry>,
    words: &dyn Words,
) -> Vec<TelemetryRegionRow> {
    let Some(telemetry) = telemetry.filter(|telemetry| telemetry.state == "reading") else {
        return Vec::new();
    };
    telemetry
        .regions
        .iter()
        .enumerate()
        .map(|(key, region)| TelemetryRegionRow {
            key,
            guid: words.telemetry_guid(region.guid),
            verdict: words.telemetry_region(region.reason.as_deref()),
        })
        .collect()
}

/// A row with this frame's reading in words (`TelemetryShown`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TelemetryShown {
    pub(crate) row: TelemetryRow,
    pub(crate) value: String,
}

/// The rows under `prefix` with what they read now.
pub(crate) fn telemetry_shown_of(
    telemetry: Option<&ProcessorTelemetry>,
    prefix: &str,
    sensors: &[SensorInfo],
    now: &dyn Fn(&str) -> Option<f64>,
    words: &dyn Words,
) -> Vec<TelemetryShown> {
    telemetry_rows_of(telemetry, prefix, sensors, words)
        .into_iter()
        .map(|row| TelemetryShown {
            value: telemetry_figure(now(&row.id), &row.kind, words),
            row,
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    //! with the made-up Meteor Lake written out.

    use serde_json::json;

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// The made-up Meteor Lake's telemetry, the die under the processor.
    pub(crate) fn meteor_lake() -> ProcessorTelemetry {
        serde_json::from_value(json!({
            "state": "reading",
            "device": "8086:7D0D",
            "family": "meteor_lake",
            "measured": true,
            "regions": [
                { "guid": 0x1306_70b2_u32, "offset": 0x62e8, "known": true, "read": true },
                { "guid": 0x1a06_7002_u32, "offset": 0x160c8, "known": false, "read": false, "reason": "unknown_guid" },
                { "guid": 0x1306_71b2_u32, "offset": 0x6000, "known": true, "read": true },
                { "guid": 0x1a06_7102_u32, "offset": 0x16000, "known": false, "read": false, "reason": "unknown_guid" },
            ],
            "sensors": {
                "pch": "cpu/0/temp/pch",
                "system_agent": "cpu/0/temp/system-agent",
                "ipu": "cpu/0/temp/ipu",
                "display": "cpu/0/temp/display",
                "vpu": "cpu/0/temp/vpu",
                "media": "cpu/0/temp/media",
                "dram": "memory/0/temp/dram",
                "graphics_min": "cpu/0/temp/graphics-min",
                "graphics_max": "cpu/0/temp/graphics-max",
                "package_power": "cpu/0/power/package-telemetry",
                "ia_power": "cpu/0/power/vr-ia",
                "gt_power": "cpu/0/power/vr-gt",
                "memory_read": "memory/0/throughput/read",
                "memory_write": "memory/0/throughput/write",
                "io_read": "memory/0/throughput/io-read",
                "io_write": "memory/0/throughput/io-write",
            },
        }))
        .unwrap_or_else(|error| panic!("the made-up telemetry: {error}"))
    }

    /// Its sensors as the layout lists them, the throughputs from tables.
    pub(crate) fn layout() -> Vec<SensorInfo> {
        let sensors = meteor_lake().sensors;
        TELEMETRY_FIELDS
            .iter()
            .filter_map(|field| sensor_of(&sensors, field))
            .map(|id| {
                let mut info = json!({ "id": id, "kind": kind_of(id), "name": id });
                if id.contains("/throughput/") {
                    info["trust"] = json!("from-tables");
                }
                serde_json::from_value(info).unwrap_or_else(|error| panic!("{error}"))
            })
            .collect()
    }

    #[test]
    fn the_rows_are_the_quantities_under_the_page_s_prefix_in_the_protocol_s_order() {
        let speech = speech();
        let telemetry = meteor_lake();
        let layout = layout();
        let fields = |prefix: &str| -> Vec<&str> {
            telemetry_rows_of(Some(&telemetry), prefix, &layout, &*speech)
                .iter()
                .map(|row| row.field)
                .collect()
        };
        assert_eq!(
            fields("cpu/0"),
            [
                "pch",
                "system_agent",
                "ipu",
                "display",
                "vpu",
                "media",
                "graphics_min",
                "graphics_max",
                "package_power",
                "ia_power",
                "gt_power"
            ]
        );
        let memory = telemetry_rows_of(Some(&telemetry), "memory/0", &layout, &*speech);
        assert_eq!(
            memory.iter().map(|row| row.field).collect::<Vec<_>>(),
            ["dram", "memory_read", "memory_write", "io_read", "io_write"]
        );
        assert_eq!(
            memory.iter().map(|row| row.unproven).collect::<Vec<_>>(),
            [false, true, true, true, true]
        );
        // Nothing unless the service reads it.
        let mut off = meteor_lake();
        off.state = "unknown".to_owned();
        assert_eq!(
            telemetry_rows_of(Some(&off), "cpu/0", &layout, &*speech),
            Vec::new()
        );
        assert_eq!(
            telemetry_rows_of(None, "cpu/0", &layout, &*speech),
            Vec::new()
        );
        // A quantity named nowhere is dropped; a sensor the layout lacks has
        // its kind read off its identifier, and nothing marks it.
        let mut fewer = meteor_lake();
        fewer.sensors.pch = None;
        let rows = telemetry_rows_of(Some(&fewer), "cpu/0", &[], &*speech);
        assert!(rows.iter().all(|row| row.field != "pch"));
        assert_eq!(
            rows.iter()
                .find(|row| row.field == "ipu")
                .map(|row| row.kind.as_str()),
            Some("temperature")
        );
        assert_eq!(
            rows.iter()
                .find(|row| row.field == "ia_power")
                .map(|row| row.kind.as_str()),
            Some("power")
        );
        assert!(rows.iter().all(|row| !row.unproven));
    }

    #[test]
    fn each_kind_is_written_in_its_unit_and_a_dash_where_there_is_none() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        assert_eq!(
            telemetry_figure(Some(61.25), "temperature", words),
            "61,3 °C"
        );
        assert_eq!(telemetry_figure(Some(16.84), "power", words), "16,8 W");
        assert_eq!(
            telemetry_figure(Some(6.5 * 1024.0_f64.powi(3)), "throughput", words),
            "6,5 GiB/s"
        );
        assert_eq!(
            telemetry_figure(Some(77.2 * 1024.0_f64.powi(2)), "throughput", words),
            "77,2 MiB/s"
        );
        for kind in ["temperature", "power", "throughput"] {
            assert_eq!(
                telemetry_figure(None, kind, words),
                words.reading(None, kind)
            );
        }
        let telemetry = meteor_lake();
        let shown = telemetry_shown_of(
            Some(&telemetry),
            "cpu/0",
            &layout(),
            &|id| (id == "cpu/0/temp/pch").then_some(48.0),
            words,
        );
        assert_eq!(shown[0].value, "48,0 °C");
        assert_eq!(shown[1].value, words.reading(None, "temperature"));
    }

    #[test]
    fn every_region_is_named_by_its_guid_and_what_became_of_it() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let telemetry = meteor_lake();
        let regions = telemetry_regions_of(Some(&telemetry), words);
        let expected: Vec<TelemetryRegionRow> = [
            (0x1306_70b2, None),
            (0x1a06_7002, Some("unknown_guid")),
            (0x1306_71b2, None),
            (0x1a06_7102, Some("unknown_guid")),
        ]
        .into_iter()
        .enumerate()
        .map(|(key, (guid, reason))| TelemetryRegionRow {
            key,
            guid: words.telemetry_guid(guid),
            verdict: words.telemetry_region(reason),
        })
        .collect();
        assert_eq!(regions, expected);
    }
}
