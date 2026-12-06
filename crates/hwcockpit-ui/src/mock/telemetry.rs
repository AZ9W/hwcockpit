// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The processor's telemetry on the made-up machine (`--mock-telemetry=`,
//! ADR-0184), as `--mock-telemetry=mtl`.
//!
//! The made-up Intel becomes the notebook's Core Ultra 7 155H (family 6,
//! model AAh, Meteor Lake), and `system.info` says `processor.telemetry` as
//! the service says it there: the device `8086:7D0D`, four regions of which
//! the two Punit regions are read, `meteor_lake`, measured. Its sixteen
//! sensors stand where the service puts them - under `cpu/0` the six
//! temperatures, the package's power by the telemetry and the cores'
//! regulator's; under `memory/0` the DRAM's temperature and the four
//! throughputs, marked "from tables"; the graphics die's minimum, maximum
//! and regulator power -, and after them the NPU's load, `cpu/0/load/npu`
//! (ADR-0215). Only with the Intel: not with `--mock-cpu=amd`, which has
//! no such telemetry, and not with the Core i9 (`reads`).
//!
//! **Where the graphics die's three stand**: under the processor beside the
//! card, `cpu/0/temp/graphics-min` and the others; and under the graphics in
//! the processor, `gpu/intel/0/temp/die-min` and the others, with
//! `--mock-graphics=integrated` (`graphics.rs`).

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use serde_json::{Value, json};

use super::address::{CpuWord, GraphicsWord, TelemetryWord};
use super::machine::Probe;
use super::signals::{cpu_heat, cpu_load, gpu_heat, gpu_load, jitter, quantise, round, wave};

/// Whether the made-up machine reads the telemetry (`reads`).
pub(crate) fn reads(telemetry: TelemetryWord, cpu: CpuWord) -> bool {
    telemetry == TelemetryWord::Mtl && cpu == CpuWord::Intel
}

/// The die's three identifiers - minimum, maximum and the regulator's power -
/// by where they go: under the graphics in the processor where
/// `--mock-graphics=integrated` gives the machine one, else under the
/// processor beside the card.
fn die(units: GraphicsWord) -> [&'static str; 3] {
    if units == GraphicsWord::Integrated {
        [
            "gpu/intel/0/temp/die-min",
            "gpu/intel/0/temp/die-max",
            "gpu/intel/0/power/vr-gt",
        ]
    } else {
        [
            "cpu/0/temp/graphics-min",
            "cpu/0/temp/graphics-max",
            "cpu/0/power/vr-gt",
        ]
    }
}

/// The NPU's load, as the service names it in `processor.npu` (`NPU`,
/// ADR-0215).
pub(crate) const NPU: &str = "cpu/0/load/npu";

/// A part around the cores: so far under the package, following it, a wave
/// of its own (`part`).
fn part(t: f64, under: f64, salt: f64) -> f64 {
    round(
        58.0 - under
            + 22.0 * cpu_heat(t)
            + 0.6 * wave(t, 300.0 + salt, 0.0)
            + 0.4 * jitter(t, salt),
    )
}

/// One of the telemetry's sensors, with the trust the throughputs declare
/// where `unproven`.
fn sensor(
    id: &str,
    kind: &'static str,
    name: &str,
    unproven: bool,
    read: impl Fn(f64) -> f64 + Send + Sync + 'static,
) -> Probe {
    let info = if unproven {
        json!({ "id": id, "kind": kind, "name": name, "trust": "from-tables" })
    } else {
        json!({ "id": id, "kind": kind, "name": name })
    };
    Probe {
        id: id.to_owned(),
        kind,
        info,
        read: Box::new(move |t, _| Some(read(t))),
    }
}

/// The sixteen sensors, in the order and under the names the service offers
/// them (`placed` in `crates/hwcockpitd/src/telemetry.rs`);
/// none where the machine does not read the telemetry.
#[expect(
    clippy::too_many_lines,
    reason = "the sixteen sensors in the service's order, one call each"
)]
pub(crate) fn probes(telemetry: TelemetryWord, cpu: CpuWord, units: GraphicsWord) -> Vec<Probe> {
    if !reads(telemetry, cpu) {
        return Vec::new();
    }
    let [die_min, die_max, die_power] = die(units);
    vec![
        sensor("cpu/0/temp/pch", "temperature", "PCH", false, |t| {
            part(t, 1.0, 201.0)
        }),
        sensor(
            "cpu/0/temp/system-agent",
            "temperature",
            "System Agent",
            false,
            |t| part(t, -2.0, 202.0),
        ),
        sensor("cpu/0/temp/ipu", "temperature", "IPU", false, |t| {
            part(t, 0.0, 203.0)
        }),
        sensor(
            "cpu/0/temp/display",
            "temperature",
            "Display Engine",
            false,
            |t| part(t, 0.0, 204.0),
        ),
        sensor("cpu/0/temp/vpu", "temperature", "VPU", false, |t| {
            part(t, 0.0, 205.0)
        }),
        sensor(
            "cpu/0/temp/media",
            "temperature",
            "Media Engine",
            false,
            |t| part(t, 0.0, 206.0),
        ),
        sensor(
            "cpu/0/power/package-telemetry",
            "power",
            "CPU Package Power (Telemetry)",
            false,
            |t| {
                quantise(
                    6.0 + 50.0 * cpu_load(t).powf(1.15) + 0.4 * jitter(t, 207.0),
                    0.01,
                )
            },
        ),
        sensor(
            "cpu/0/power/vr-ia",
            "power",
            "CPU IA Regulator Power",
            false,
            |t| {
                quantise(
                    2.0 + 38.0 * cpu_load(t).powf(1.2) + 0.3 * jitter(t, 208.0),
                    0.01,
                )
            },
        ),
        sensor("memory/0/temp/dram", "temperature", "DRAM", false, |t| {
            part(t, -3.0, 209.0)
        }),
        sensor(
            "memory/0/throughput/io-read",
            "throughput",
            "I/O Read",
            true,
            |t| round(40e6 + 120e6 * cpu_load(t) + 4e6 * jitter(t, 210.0)),
        ),
        sensor(
            "memory/0/throughput/io-write",
            "throughput",
            "I/O Write",
            true,
            |t| round(15e6 + 50e6 * cpu_load(t) + 2e6 * jitter(t, 211.0)),
        ),
        sensor(
            "memory/0/throughput/write",
            "throughput",
            "Memory Write",
            true,
            |t| round(0.4e9 + 1.6e9 * cpu_load(t) + 0.05e9 * jitter(t, 212.0)),
        ),
        sensor(
            "memory/0/throughput/read",
            "throughput",
            "Memory Read",
            true,
            |t| round(2e9 + 14e9 * cpu_load(t) + 0.3e9 * jitter(t, 213.0)),
        ),
        sensor(die_min, "temperature", "GPU Die Min", false, |t| {
            round(50.0 + 14.0 * gpu_heat(t) + 0.4 * jitter(t, 214.0))
        }),
        sensor(die_max, "temperature", "GPU Die Max", false, |t| {
            round(53.0 + 18.0 * gpu_heat(t) + 0.4 * jitter(t, 215.0))
        }),
        sensor(die_power, "power", "GPU GT Regulator Power", false, |t| {
            quantise(
                0.05 + 9.0 * gpu_load(t).powf(1.3) + 0.05 * jitter(t, 216.0),
                0.01,
            )
        }),
    ]
}

/// The NPU's load, where the made-up processor is the Core Ultra
/// (`npu_probes`): one sensor, wandering round 35 % with the camera's effects
/// running all hour, a slow wave and a quicker one. None where the machine
/// does not read the telemetry.
pub(crate) fn npu_probes(telemetry: TelemetryWord, cpu: CpuWord) -> Vec<Probe> {
    if !reads(telemetry, cpu) {
        return Vec::new();
    }
    vec![sensor(NPU, "load", "NPU", false, |t| {
        quantise(
            35.0 + 3.0 * wave(t, 240.0, 0.0) + 1.2 * wave(t, 47.0, 2.0) + 0.5 * jitter(t, 217.0),
            0.1,
        )
    })]
}

/// What `system.info` says in `processor.telemetry`: nothing without the
/// telemetry; with it, the notebook's discovery and the sixteen sensors.
pub(crate) fn info(telemetry: TelemetryWord, cpu: CpuWord, units: GraphicsWord) -> Option<Value> {
    if !reads(telemetry, cpu) {
        return None;
    }
    let [die_min, die_max, die_power] = die(units);
    Some(json!({
        "state": "reading",
        "device": "8086:7D0D",
        "family": "meteor_lake",
        "measured": true,
        "regions": [
            { "guid": 0x1306_70b2_u32, "offset": 0x62e8, "known": true, "read": true },
            {
                "guid": 0x1a06_7002_u32, "offset": 0x1_60c8, "known": false, "read": false,
                "reason": "unknown_guid",
            },
            { "guid": 0x1306_71b2_u32, "offset": 0x6000, "known": true, "read": true },
            {
                "guid": 0x1a06_7102_u32, "offset": 0x1_6000, "known": false, "read": false,
                "reason": "unknown_guid",
            },
        ],
        "sensors": {
            "pch": "cpu/0/temp/pch",
            "system_agent": "cpu/0/temp/system-agent",
            "ipu": "cpu/0/temp/ipu",
            "display": "cpu/0/temp/display",
            "vpu": "cpu/0/temp/vpu",
            "media": "cpu/0/temp/media",
            "dram": "memory/0/temp/dram",
            "graphics_min": die_min,
            "graphics_max": die_max,
            "package_power": "cpu/0/power/package-telemetry",
            "ia_power": "cpu/0/power/vr-ia",
            "gt_power": die_power,
            "memory_read": "memory/0/throughput/read",
            "memory_write": "memory/0/throughput/write",
            "io_read": "memory/0/throughput/io-read",
            "io_write": "memory/0/throughput/io-write",
        },
    }))
}

/// The processor with its telemetry where it is read (`with_telemetry`): then
/// the notebook's Core Ultra 7 155H (`TELEMETRY_PROCESSOR`), with
/// `processor.telemetry` and its NPU's load in `processor.npu` (ADR-0215).
/// Unchanged otherwise.
pub(crate) fn with_telemetry(
    mut described: Value,
    telemetry: TelemetryWord,
    units: GraphicsWord,
) -> Value {
    let Some(said) = info(telemetry, CpuWord::Intel, units) else {
        return described;
    };
    described["brand"] = json!("Intel(R) Core(TM) Ultra 7 155H");
    described["family"] = json!(6);
    described["model"] = json!(0xaa);
    described["telemetry"] = said;
    described["npu"] = json!(NPU);
    described
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_die_stands_under_the_graphics_in_the_processor_where_there_is_one() {
        let read = probes(TelemetryWord::Mtl, CpuWord::Intel, GraphicsWord::Integrated);
        let listed = ids(&read);
        assert_eq!(listed.len(), 16);
        for id in [
            "gpu/intel/0/temp/die-min",
            "gpu/intel/0/temp/die-max",
            "gpu/intel/0/power/vr-gt",
        ] {
            assert!(listed.contains(&id), "{id}");
        }
        assert!(!listed.contains(&"cpu/0/temp/graphics-max"));
        let said = info(TelemetryWord::Mtl, CpuWord::Intel, GraphicsWord::Integrated)
            .unwrap_or_else(|| panic!("said"));
        assert_eq!(said["sensors"]["graphics_min"], "gpu/intel/0/temp/die-min");
        assert_eq!(said["sensors"]["gt_power"], "gpu/intel/0/power/vr-gt");
    }

    fn ids(probes: &[Probe]) -> Vec<&str> {
        probes.iter().map(|probe| probe.id.as_str()).collect()
    }

    #[test]
    fn the_sensors_are_the_service_s_sixteen_the_die_under_the_processor() {
        let read = probes(TelemetryWord::Mtl, CpuWord::Intel, GraphicsWord::Card);
        let listed = ids(&read);
        assert_eq!(listed.len(), 16);
        assert!(listed.contains(&"cpu/0/temp/graphics-max"));
        assert!(listed.contains(&"memory/0/temp/dram"));
        assert!(!listed.contains(&"gpu/intel/0/temp/die-max"));
        assert!(probes(TelemetryWord::None, CpuWord::Intel, GraphicsWord::Card).is_empty());
        assert!(probes(TelemetryWord::Mtl, CpuWord::Amd, GraphicsWord::Card).is_empty());
        assert!(probes(TelemetryWord::Mtl, CpuWord::I9, GraphicsWord::Card).is_empty());
    }

    #[test]
    fn every_throughput_is_marked_from_tables_and_no_temperature_or_power() {
        for probe in probes(TelemetryWord::Mtl, CpuWord::Intel, GraphicsWord::Card) {
            let unproven = probe.kind == "throughput";
            assert_eq!(
                probe.info.get("trust").and_then(Value::as_str),
                unproven.then_some("from-tables"),
                "{}",
                probe.id
            );
        }
    }

    #[test]
    fn they_read_within_the_bounds_the_service_holds_a_temperature_to() {
        let duty = |_: usize| 0.0;
        for probe in probes(TelemetryWord::Mtl, CpuWord::Intel, GraphicsWord::Card) {
            for t in [0.0, 60.0, 600.0, 3600.0] {
                let value = (probe.read)(t, &duty).expect("a reading");
                assert!(value.is_finite(), "{}", probe.id);
                if probe.kind == "temperature" {
                    assert!(
                        (1.0..=125.0).contains(&value),
                        "{} at {t}: {value}",
                        probe.id
                    );
                }
            }
        }
    }

    #[test]
    fn system_info_says_the_notebook_s_discovery() {
        let said = info(TelemetryWord::Mtl, CpuWord::Intel, GraphicsWord::Card).expect("said");
        assert_eq!(said["state"], "reading");
        assert_eq!(said["family"], "meteor_lake");
        let regions = said["regions"].as_array().expect("regions");
        assert_eq!(
            regions
                .iter()
                .filter(|region| region["read"] == true)
                .count(),
            2
        );
        assert_eq!(said["sensors"]["graphics_min"], "cpu/0/temp/graphics-min");
        assert_eq!(
            info(TelemetryWord::Mtl, CpuWord::Amd, GraphicsWord::Card),
            None
        );
        assert_eq!(
            info(TelemetryWord::None, CpuWord::Intel, GraphicsWord::Card),
            None
        );
        let read: hwcockpit_ipc::ProcessorTelemetry =
            serde_json::from_value(said).expect("the protocol's type");
        assert_eq!(read.regions[0].guid, 0x1306_70b2);
    }

    #[test]
    fn the_npu_is_one_load_named_npu_wandering_between_30_and_40() {
        let read = npu_probes(TelemetryWord::Mtl, CpuWord::Intel);
        assert_eq!(read.len(), 1);
        assert_eq!(
            read[0].info,
            json!({ "id": NPU, "kind": "load", "name": "NPU" })
        );
        let duty = |_: usize| 0.0;
        for t in (0..3600).step_by(7) {
            let value = (read[0].read)(f64::from(t), &duty).expect("a reading");
            assert!((30.0..=40.0).contains(&value), "at {t} s: {value}");
        }
        assert!(npu_probes(TelemetryWord::None, CpuWord::Intel).is_empty());
        assert!(npu_probes(TelemetryWord::Mtl, CpuWord::Amd).is_empty());
    }

    /// The telemetry's cases on the made-up Meteor Lake: its telemetry and
    /// its sensors as the layout lists them, the die under `units`' place for
    /// it.
    mod rows {
        use hwcockpit_ipc::{ProcessorTelemetry, SensorInfo};

        use super::*;
        use crate::telemetry::{telemetry_regions_of, telemetry_rows_of};
        use crate::words::Speech;
        use crate::words::locale::Locale;

        fn speech() -> Speech {
            Speech::new(Locale::restore(Some("de"), None, "de-DE"))
        }

        fn meteor_lake(units: GraphicsWord) -> ProcessorTelemetry {
            let said = info(TelemetryWord::Mtl, CpuWord::Intel, units)
                .unwrap_or_else(|| panic!("the made-up Meteor Lake reads its telemetry"));
            serde_json::from_value(said).unwrap_or_else(|error| panic!("{error}"))
        }

        fn layout_of(units: GraphicsWord) -> Vec<SensorInfo> {
            probes(TelemetryWord::Mtl, CpuWord::Intel, units)
                .into_iter()
                .map(|probe| {
                    serde_json::from_value(probe.info).unwrap_or_else(|error| panic!("{error}"))
                })
                .collect()
        }

        #[test]
        fn gives_the_processor_s_page_the_parts_its_powers_and_the_die_without_a_graphics_unit() {
            let speech = speech();
            let rows = telemetry_rows_of(
                Some(&meteor_lake(GraphicsWord::Card)),
                "cpu/0",
                &layout_of(GraphicsWord::Card),
                &*speech,
            );
            assert_eq!(
                rows.iter().map(|row| row.field).collect::<Vec<_>>(),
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
                    "gt_power",
                ]
            );
            for row in &rows {
                assert_eq!(row.name, speech.telemetry_label(row.field));
            }
            let kind = |field: &str| {
                rows.iter()
                    .find(|row| row.field == field)
                    .map(|row| row.kind.as_str())
            };
            assert_eq!(kind("pch"), Some("temperature"));
            assert_eq!(kind("ia_power"), Some("power"));
            // Nothing here is unproven on Meteor Lake: its temperatures were
            // laid over a reading, its powers set beside the processor's own
            // counters.
            assert!(rows.iter().all(|row| !row.unproven));
        }

        #[test]
        fn leaves_the_die_to_the_graphics_unit_the_service_puts_it_under() {
            let speech = speech();
            let telemetry = meteor_lake(GraphicsWord::Integrated);
            let layout = layout_of(GraphicsWord::Integrated);
            let fields = |prefix: &str, layout: &[SensorInfo]| -> Vec<(&str, bool)> {
                telemetry_rows_of(Some(&telemetry), prefix, layout, &*speech)
                    .into_iter()
                    .map(|row| (row.field, row.unproven))
                    .collect()
            };
            let cpu = fields("cpu/0", &layout);
            assert!(
                cpu.iter()
                    .all(|(field, _)| *field != "graphics_min" && *field != "gt_power")
            );
            assert_eq!(
                fields("gpu/intel/0", &layout),
                [
                    ("graphics_min", false),
                    ("graphics_max", false),
                    ("gt_power", false),
                ]
            );
            // Another unit, a card on the bus, has none of them.
            assert_eq!(fields("gpu/nvidia/0", &[]), []);
            // With the slash: a prefix that is only the start of a segment
            // collects nothing.
            assert_eq!(fields("gpu/intel/0/temp/die", &[]), []);
        }

        #[test]
        fn has_nothing_unless_the_service_reads_the_telemetry() {
            let speech = speech();
            let layout = layout_of(GraphicsWord::Card);
            assert_eq!(telemetry_rows_of(None, "cpu/0", &layout, &*speech), []);
            for state in ["unknown", "not_walked", "failed"] {
                let telemetry = ProcessorTelemetry {
                    state: state.to_owned(),
                    ..meteor_lake(GraphicsWord::Card)
                };
                assert_eq!(
                    telemetry_rows_of(Some(&telemetry), "cpu/0", &layout, &*speech),
                    [],
                    "{state}"
                );
                assert_eq!(
                    telemetry_regions_of(Some(&telemetry), &*speech),
                    [],
                    "{state}"
                );
            }
        }
    }
}
