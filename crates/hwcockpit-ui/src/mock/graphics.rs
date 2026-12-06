// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which graphics units the made-up machine has, and how its card reports
//! its cooler: `--mock-graphics=integrated|passive|gtx1650`, with the parts
//! of the machine each word changes - `integrated_probes` and `integrated`,
//! the card's fan and cooler under `passive` and `gtx`, and `gtx_level_at`
//! and `gtx_speed_at`.
//!
//! - `integrated`: the processor's own graphics as well, listed before the
//!   card, as the service lists them (`system_info` in
//!   `crates/hwcockpitd/src/startup.rs`): `#/hardware/gpu/0` is the graphics
//!   in the processor and `#/hardware/gpu/1` the card. Eight engines, the
//!   memory Windows leaves it, its own, its power and its clock; no
//!   temperature and no voltage, which the library does not report for it.
//! - `passive`: the card alone, its cooler reported as the test machine's
//!   passively cooled GeForce GT 1030 reports its own - a range of 30 to
//!   100 % and no speed sensor, so the card has no `fan/0`, its description
//!   no `fan_speed` and its cooler no `tachometer`.
//! - `gtx1650`: the card alone, as the Ryzen machine's GeForce GTX 1650 answers
//!   (ADR-0188): one cooler on the newer interface with a lower limit of 41 %,
//!   measured by its own fan round 1990 rpm at the card's own 43 % and declared
//!   "from tables", offered `writable: false` with `writing: "unproven"` until
//!   a proof has passed on the card's model; and where its driver throttles, 83
//!   °C, and the highest temperature before damage, 92 °C (ADR-0215). A proof
//!   run drives the cooler away from where the card holds it (`away_from` in
//!   `bench.rs`), and once it passed the cooler is writable and unmarked
//!   (`Simulation::prove_card`).
//!
//! The scenario `normal` is the card alone and is not touched: what these
//! functions return for `card` is what `machine.rs` returned before them.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use serde_json::{Value, json};

use super::address::GraphicsWord;
use super::machine::{MEMORY_TOTAL, Probe, probe};
use super::signals::{burst, clamp, gpu_heat, jitter, quantise, round, wave};

/// Where the identifiers of the graphics in the processor begin (`IGPU`).
pub(crate) const IGPU: &str = "gpu/intel/0";

/// Where the card's identifiers begin.
const CARD: &str = "gpu/nvidia/0";

/// The card's cooler (`GPU_COOLER`).
const GPU_COOLER: &str = "gpu/nvidia/0/cooler/0";

/// The speed of the card's fan, where the card measures one (`GPU_FAN`).
pub(crate) const GPU_FAN: &str = "gpu/nvidia/0/fan/0";

/// The GTX 1650's lower limit, the status's current minimum (`GTX_LOWEST`;
/// `docs/03-hardware/register-dumps/nvapi-coolers-gtx1650-2026-10-21.txt`).
const GTX_LOWEST: f64 = 41.0;

const GIB: f64 = 1_073_741_824.0;
const MIB: f64 = 1_048_576.0;

/// Whether the card has a fan the service measures: every card but the
/// passive one.
pub(crate) fn measured(units: GraphicsWord) -> bool {
    units != GraphicsWord::Passive
}

/// Where the GTX 1650 holds its cooler by itself: 43 % at idle, and more
/// once the core passes 55 °C.
pub(crate) fn gtx_level_at(t: f64) -> f64 {
    let celsius = 33.0 + 37.0 * gpu_heat(t);
    round(100.0_f64.min(43.0_f64.max(43.0 + (celsius - 55.0) * 1.6)))
}

/// What the GTX 1650's fan turns at, at the card's own level where nothing
/// drives it, never below the lower limit.
pub(crate) fn gtx_speed_at(t: f64, duty: Option<f64>, salt: f64) -> f64 {
    let level = GTX_LOWEST.max(duty.unwrap_or_else(|| gtx_level_at(t)));
    round(46.3 * level + 6.0 * jitter(t, salt))
}

/// The engines of the graphics in the processor, in the order the driver
/// counts its nodes: the end of the identifier and the name (`ENGINES`).
const ENGINES: [(&str, &str); 8] = [
    ("3d", "3D"),
    ("node-1", "Engine 1"),
    ("video-decode", "Video Decode"),
    ("video-decode-2", "Video Decode 2"),
    ("node-4", "Engine 4"),
    ("video-processing", "Video Processing"),
    ("copy", "Copy"),
    ("video-encode", "Video Encode"),
];

/// Whether a video is playing, 0 to 1: for 18 min 20 s in every
/// fifty-five minutes (`playing`).
fn playing(t: f64) -> f64 {
    burst(wave(t, 3300.0, 2.2), 0.5)
}

/// What one engine reads before it is written to a tenth (`ENGINES`'
/// `read`).
fn engine_read(t: f64, at: usize) -> f64 {
    match at {
        0 => clamp(
            2.6 + 1.6 * wave(t, 97.0, 0.0)
                + 0.9 * wave(t, 31.0, 1.0)
                + 34.0 * burst(wave(t, 1500.0, 0.4), 0.7)
                + 0.5 * jitter(t, 60.0),
            0.2,
            100.0,
        ),
        2 => {
            if playing(t) == 0.0 {
                0.0
            } else {
                9.0 + 5.0 * playing(t) + 1.2 * jitter(t, 61.0)
            }
        }
        5 => {
            if playing(t) == 0.0 {
                0.0
            } else {
                3.5 + 2.0 * playing(t) + 0.6 * jitter(t, 62.0)
            }
        }
        6 if wave(t, 1900.0, 1.0) > 0.985 => 1.4 + 0.5 * jitter(t, 63.0),
        _ => 0.0,
    }
}

/// What one engine reads, as the frames carry it: to a tenth of a per cent
/// (`engine_load`).
fn engine_load(t: f64, at: usize) -> f64 {
    quantise(engine_read(t, at), 0.1)
}

/// The unit's total: the highest load of any engine.
fn integrated_load(t: f64) -> f64 {
    (0..ENGINES.len())
        .map(|at| engine_load(t, at))
        .fold(f64::NEG_INFINITY, f64::max)
}

/// What the graphics in the processor draw, in watts: nought for nearly the
/// whole hour, four tenths for a minute or two now and then
/// (`integrated_power`).
fn integrated_power(t: f64) -> f64 {
    quantise(0.4 * burst(wave(t, 1500.0, 0.4), 0.97), 0.01)
}

/// The sensors of the graphics in the processor, in the service's order
/// (`integrated_probes`); none but under `integrated`.
pub(crate) fn integrated_probes(units: GraphicsWord) -> Vec<Probe> {
    if units != GraphicsWord::Integrated {
        return Vec::new();
    }
    let mut all = vec![probe(
        &format!("{IGPU}/load/total"),
        "load",
        "GPU Load",
        |t| Some(integrated_load(t)),
    )];
    for (at, (slug, name)) in ENGINES.iter().enumerate() {
        all.push(probe(
            &format!("{IGPU}/load/{slug}"),
            "load",
            &format!("GPU {name}"),
            move |t| Some(engine_load(t, at)),
        ));
    }
    all.extend([
        probe(
            &format!("{IGPU}/data/shared-used"),
            "data",
            "GPU Shared Memory Used",
            |t| {
                Some(round(
                    0.42 * GIB
                        + 0.011 * GIB * engine_load(t, 0)
                        + 0.24 * GIB * playing(t)
                        + 0.03 * GIB * wave(t, 700.0, 0.0),
                ))
            },
        ),
        // Half of what the machine has, which is what Windows offers such a
        // unit.
        probe(
            &format!("{IGPU}/data/shared-total"),
            "data",
            "GPU Shared Memory Total",
            |_| Some(MEMORY_TOTAL / 2.0),
        ),
        probe(
            &format!("{IGPU}/data/dedicated-used"),
            "data",
            "GPU Dedicated Memory Used",
            |t| {
                Some(round(
                    (96.0 + 22.0 * playing(t) + 3.0 * wave(t, 900.0, 0.0)) * MIB,
                ))
            },
        ),
        probe(&format!("{IGPU}/power/gt"), "power", "GPU Power", |t| {
            Some(integrated_power(t))
        }),
        probe(&format!("{IGPU}/clock/core"), "clock", "GPU Core", |t| {
            Some(quantise(
                350.0 + 800.0 * 1.0_f64.min(integrated_load(t) / 30.0),
                50.0,
            ))
        }),
    ]);
    all
}

/// The graphics in the processor as `system.info` describes it
/// (`integrated`).
fn integrated_info() -> Value {
    json!({
        "vendor": "intel",
        "name": "Intel(R) HD Graphics 4000",
        "integrated": true,
        "pci": "8086:0162",
        "prefix": IGPU,
        "sensors": {
            "total": format!("{IGPU}/load/total"),
            "engines": ENGINES
                .iter()
                .map(|(slug, _)| format!("{IGPU}/load/{slug}"))
                .collect::<Vec<_>>(),
            "shared_used": format!("{IGPU}/data/shared-used"),
            "shared_total": format!("{IGPU}/data/shared-total"),
            "dedicated_used": format!("{IGPU}/data/dedicated-used"),
            "power": format!("{IGPU}/power/gt"),
            "clock": format!("{IGPU}/clock/core"),
        },
        "power_module": { "name": "IntelMSR", "release": "PawnIO.Modules 0.2.3" },
        "library": "ControlLib.dll",
    })
}

/// What the units say of themselves in `system.info`, in the service's
/// order, the card's description `card` changed as the word says: the GTX
/// 1650's name, identifier and throttling point, or no `fan_speed` on the
/// passive card.
pub(crate) fn graphics_info(units: GraphicsWord, mut card: Value) -> Value {
    match units {
        GraphicsWord::Card | GraphicsWord::Integrated => {}
        GraphicsWord::Passive => {
            if let Some(sensors) = card["sensors"].as_object_mut() {
                sensors.remove("fan_speed");
            }
        }
        GraphicsWord::Gtx1650 => {
            card["name"] = json!("NVIDIA GeForce GTX 1650");
            card["pci"] = json!("10DE:1F82");
            // As Windows' graphics kernel answered on the Ryzen machine
            // (ADR-0215;
            // `docs/03-hardware/register-dumps/perfdata-gtx1650-2026-10-28.txt`).
            card["throttle_celsius"] = json!(83);
            card["highest_celsius"] = json!(92);
        }
    }
    if units == GraphicsWord::Integrated {
        json!([integrated_info(), card])
    } else {
        json!([card])
    }
}

/// What declares its trust of the card: the GTX 1650's fan, read through
/// the newer coolers' interface (`trust` in `crates/hwcockpitd/src/nvidia.rs`).
pub(crate) fn sources(units: GraphicsWord) -> Vec<Value> {
    if units == GraphicsWord::Gtx1650 {
        vec![json!({ "prefix": format!("{CARD}/fan/"), "trust": "from-tables" })]
    } else {
        Vec::new()
    }
}

/// The card's fan, as the word has it: none on the passive card, the GTX
/// 1650's at its own level, else `plain`.
pub(crate) fn fan(units: GraphicsWord, plain: Probe) -> Option<Probe> {
    match units {
        GraphicsWord::Passive => None,
        GraphicsWord::Gtx1650 => Some(probe(GPU_FAN, "speed", "GPU Fan", |t| {
            Some(gtx_speed_at(t, None, 18.0))
        })),
        GraphicsWord::Card | GraphicsWord::Integrated => Some(plain),
    }
}

/// How much memory the card has: four gibibytes on the GTX 1650, six else.
pub(crate) fn card_memory(units: GraphicsWord) -> f64 {
    if units == GraphicsWord::Gtx1650 {
        4.0 * GIB
    } else {
        6.0 * GIB
    }
}

/// The card's cooler as the word has it: the GTX 1650's on the newer
/// interface, marked and not writable until its proof; else shown and never
/// written, without a tachometer on the passive card.
pub(crate) fn cooler(units: GraphicsWord) -> Value {
    if units == GraphicsWord::Gtx1650 {
        return json!({
            "id": GPU_COOLER,
            "name": "GPU Fan 1",
            "min_duty": GTX_LOWEST,
            "supports_zero": false,
            "stopping_needs_release": true,
            "writable": false,
            "tachometer": GPU_FAN,
            "writing": "unproven",
        });
    }
    let mut cooler = json!({
        "id": GPU_COOLER,
        "name": "GPU Fan 1",
        "min_duty": 30,
        "supports_zero": false,
        "stopping_needs_release": true,
        // ADR-0041 puts the read path first: shown, never written.
        "writable": false,
        "tachometer": GPU_FAN,
    });
    if !measured(units)
        && let Some(cooler) = cooler.as_object_mut()
    {
        cooler.remove("tachometer");
    }
    cooler
}

#[cfg(test)]
mod tests {
    //! What the made-up machine says of its units and reads of them over an
    //! hour, and the GTX 1650's cooler on the made-up service's workbench.
    //! And the hours of the graphics in the processor.

    use hwcockpit_ipc::RpcError;

    use super::*;
    use crate::mock::address::Address;
    use crate::mock::config::initial_config;
    use crate::mock::service::MadeUp;
    use crate::mock::signals::moment;
    use crate::mock::simulation::Simulation;
    use crate::words::Speech;

    #[test]
    fn the_integrated_unit_reads_its_engines_memory_power_and_clock() {
        let probes = integrated_probes(GraphicsWord::Integrated);
        assert_eq!(probes.len(), 1 + ENGINES.len() + 5);
        assert_eq!(probes[0].id, "gpu/intel/0/load/total");
        assert_eq!(integrated_probes(GraphicsWord::Card).len(), 0);
        // The total is the highest engine, at every moment.
        for t in [1_790_000_000.0, 1_790_000_600.0, 1_790_001_234.0] {
            let total = (probes[0].read)(t, &|_| 0.0);
            let highest = probes[1..=ENGINES.len()]
                .iter()
                .filter_map(|probe| (probe.read)(t, &|_| 0.0))
                .fold(f64::NEG_INFINITY, f64::max);
            assert_eq!(total, Some(highest));
        }
        let info = graphics_info(GraphicsWord::Integrated, json!({ "name": "card" }));
        assert_eq!(info[0]["prefix"], IGPU);
        assert_eq!(info[1]["name"], "card");
    }

    #[test]
    fn the_gtx_1650_turns_round_1990_rpm_at_its_own_43_per_cent() {
        assert!(gtx_level_at(1_790_000_000.0) >= 43.0);
        let speed = gtx_speed_at(0.0, Some(43.0), 18.0);
        assert!((1984.0..=1997.0).contains(&speed), "{speed}");
        // Never below its lower limit.
        assert_eq!(
            gtx_speed_at(0.0, Some(10.0), 18.0),
            gtx_speed_at(0.0, Some(41.0), 18.0)
        );
        let marked = cooler(GraphicsWord::Gtx1650);
        assert_eq!(marked["writing"], "unproven");
        assert_eq!(marked["writable"], false);
        let card = graphics_info(GraphicsWord::Gtx1650, json!({ "sensors": {} }));
        assert_eq!(card[0]["throttle_celsius"], 83);
        assert_eq!(card[0]["highest_celsius"], 92);
        assert_eq!(sources(GraphicsWord::Gtx1650).len(), 1);
    }

    #[test]
    fn the_passive_card_has_no_speed_sensor_anywhere() {
        let bare = cooler(GraphicsWord::Passive);
        assert!(bare.get("tachometer").is_none());
        let card = graphics_info(
            GraphicsWord::Passive,
            json!({ "sensors": { "fan_speed": GPU_FAN } }),
        );
        assert!(card[0]["sensors"].get("fan_speed").is_none());
        assert!(
            fan(
                GraphicsWord::Passive,
                probe(GPU_FAN, "speed", "x", |_| None)
            )
            .is_none()
        );
        // The card alone keeps what it had.
        assert_eq!(cooler(GraphicsWord::Card)["tachometer"], GPU_FAN);
        assert_eq!(sources(GraphicsWord::Card).len(), 0);
    }

    // The machine with its units, as `Simulation` lists and reads them.

    /// A moment to read the machine at: a whole second, as frames are
    /// stamped (`NOW`).
    const NOW: i64 = 1_790_000_000;

    fn machine(graphics: GraphicsWord) -> Simulation {
        Simulation::new(
            moment(NOW),
            serde_json::from_value(initial_config(&*Speech::default()))
                .expect("the made-up configuration"),
            Address {
                graphics,
                ..Address::default()
            },
        )
    }

    /// What a machine's layout lists of its sensors or its outputs, by
    /// identifier.
    fn listed(simulation: &Simulation, what: &str) -> Vec<String> {
        simulation.layout(1)[what]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|each| each["id"].as_str().map(str::to_owned))
            .collect()
    }

    /// One series of an hour, its values as numbers.
    fn values_of(hour: &Value, id: &str) -> Vec<f64> {
        hour["series"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|series| series["id"] == id)
            .and_then(|series| series["values"].as_array())
            .into_iter()
            .flatten()
            .map(|value| value.as_f64().unwrap_or(f64::NAN))
            .collect()
    }

    /// The hour up to and including `until` of the sensors named.
    fn hour_of(simulation: &Simulation, until: i64, ids: &[String]) -> Value {
        simulation.history_between(until - 3599, until, ids)
    }

    #[test]
    fn the_integrated_unit_has_every_sensor_its_description_names_in_the_layout_each_once() {
        let ids = listed(&machine(GraphicsWord::Integrated), "sensors");
        let info = graphics_info(GraphicsWord::Integrated, json!({}));
        let mut named: Vec<String> = info[0]["sensors"]
            .as_object()
            .into_iter()
            .flat_map(|sensors| sensors.values())
            .flat_map(|named| match named {
                Value::Array(many) => many.clone(),
                one => vec![one.clone()],
            })
            .filter_map(|id| id.as_str().map(str::to_owned))
            .collect();
        assert!(named.len() > 10, "{named:?}");
        for id in &named {
            assert_eq!(ids.iter().filter(|had| *had == id).count(), 1, "{id}");
        }
        // And nothing under its prefix that the description does not name:
        // the page would list it among the unit's other sensors.
        let mut under: Vec<String> = ids
            .into_iter()
            .filter(|id| id.starts_with(&format!("{IGPU}/")))
            .collect();
        under.sort();
        named.sort();
        assert_eq!(under, named);
    }

    #[test]
    fn the_integrated_unit_leaves_the_outputs_as_they_were() {
        assert_eq!(
            listed(&machine(GraphicsWord::Integrated), "controls"),
            listed(&machine(GraphicsWord::Card), "controls")
        );
    }

    #[test]
    fn the_engines_work_worked_for_a_while_or_rested_all_hour() {
        let simulation = machine(GraphicsWord::Integrated);
        let engines: Vec<String> = ENGINES
            .iter()
            .map(|(slug, _)| format!("{IGPU}/load/{slug}"))
            .collect();
        let hour = hour_of(&simulation, NOW, &engines);
        assert_eq!(hour["series"].as_array().map(Vec::len), Some(8));
        assert_eq!(hour["t"].as_array().map(Vec::len), Some(3600));
        // Four did nothing at all - exactly nought at every second, which is
        // what the page folds into one line.
        let rested: Vec<&str> = ENGINES
            .iter()
            .zip(&engines)
            .filter(|(_, id)| values_of(&hour, id).iter().all(|value| *value == 0.0))
            .map(|((slug, _), _)| *slug)
            .collect();
        assert_eq!(
            rested,
            ["node-1", "video-decode-2", "node-4", "video-encode"]
        );
        // The first always does a little.
        let of = |slug: &str| values_of(&hour, &format!("{IGPU}/load/{slug}"));
        assert!(of("3d").iter().copied().fold(f64::INFINITY, f64::min) > 0.0);
        // A video plays for a stretch of the hour and not for the rest of it.
        for slug in ["video-decode", "video-processing", "copy"] {
            let values = of(slug);
            let most = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            assert!(most > 1.0, "{slug}: {most}");
            assert!(
                values.iter().filter(|value| **value == 0.0).count() > 600,
                "{slug}"
            );
        }
    }

    #[test]
    fn the_integrated_unit_draws_nought_watts_nearly_all_hour_and_four_tenths_at_most() {
        // Asked of four hours and not of one: whichever hour the window
        // opens on has to be such an hour.
        let simulation = machine(GraphicsWord::Integrated);
        let power = vec![format!("{IGPU}/power/gt")];
        for from in [NOW, NOW + 700, NOW + 1900, NOW + 40_000] {
            let values = values_of(&hour_of(&simulation, from, &power), &power[0]);
            assert_eq!(values.len(), 3600);
            let least = values.iter().copied().fold(f64::INFINITY, f64::min);
            let most = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            assert_eq!((least, most), (0.0, 0.4), "{from}");
            // Nine tenths of the hour at exactly nought.
            assert!(
                values.iter().filter(|value| **value == 0.0).count() > 3240,
                "{from}"
            );
        }
    }

    #[test]
    fn the_passive_card_keeps_its_cooler_without_a_tachometer_once_the_chip_is_proven() {
        let mut simulation = machine(GraphicsWord::Passive);
        simulation.prove();
        let layout = simulation.layout(1);
        let cooler = layout["controls"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|control| control["id"] == GPU_COOLER)
            .expect("the card's cooler");
        assert!(cooler.get("tachometer").is_none(), "{cooler}");
    }

    // The GTX 1650's cooler on the workbench (ADR-0188).

    /// The start of the made-up service, in milliseconds.
    const AT: u64 = 1_790_000_000_000;

    fn gtx(proof: crate::mock::address::ProofWord) -> MadeUp {
        MadeUp::keeping(
            AT,
            &*Speech::default(),
            Address {
                graphics: GraphicsWord::Gtx1650,
                proof,
                ..Address::default()
            },
        )
        .expect("the made-up service")
    }

    /// Why the made-up service refuses a calibration and an identification
    /// of the cooler.
    fn refused_on(made: &mut MadeUp, now: u64) -> [Option<Value>; 2] {
        let reason = |refused: Result<Value, RpcError>| {
            refused
                .err()
                .and_then(|refused| refused.data)
                .and_then(|data| data.get("reason").cloned())
        };
        [
            reason(made.calibrate(GPU_COOLER, Some(GPU_FAN), now)),
            reason(made.identify(GPU_COOLER, now)),
        ]
    }

    /// Runs the made-up proof of the cooler to its end, as the clock moves
    /// on in steps of 50 ms; what it answered at the start.
    fn proved(made: &mut MadeUp) -> Value {
        let started = made.prove(GPU_COOLER, None, AT, true).expect("begun");
        for ms in (0..=20_000).step_by(50) {
            made.advance(AT + ms);
        }
        started
    }

    /// The card's cooler as the layout lists it.
    fn cooler_of(made: &MadeUp) -> Value {
        made.layout()["controls"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|control| control["id"] == GPU_COOLER)
            .cloned()
            .expect("the card's cooler")
    }

    #[test]
    fn the_cooler_is_refused_a_calibration_and_an_identification_before_its_proof_and_after() {
        let card = Some(json!("card"));
        let mut made = gtx(crate::mock::address::ProofWord::Passes);
        assert_eq!(refused_on(&mut made, AT), [card.clone(), card.clone()]);
        proved(&mut made);
        assert_eq!(cooler_of(&made)["writable"], true);
        assert_eq!(refused_on(&mut made, AT + 20_000), [card.clone(), card]);
    }

    #[test]
    fn the_proof_drives_the_cooler_to_80_per_cent_and_makes_it_writable_without_the_mark() {
        let mut made = gtx(crate::mock::address::ProofWord::Passes);
        let started = proved(&mut made);
        assert_eq!(started["duty"], 80);
        assert_eq!(started["tachometer"], GPU_FAN);
        let said = made.progress_since(0);
        let (_, end) = said.last().expect("its end");
        assert_eq!(end["state"], "done");
        let rpm = |key: &str| end[key].as_f64().unwrap_or(f64::NAN);
        assert!(rpm("driven_rpm") > rpm("before_rpm") + 150.0, "{end}");
        assert!(
            end["record"]
                .as_str()
                .is_some_and(|record| record.contains("# Device:   NVIDIA GeForce GTX 1650")),
            "{end}"
        );
        assert!(
            end["record_file"]
                .as_str()
                .is_some_and(|file| file.starts_with("proof-gpu-nvidia-0-")),
            "{end}"
        );
        // While it was driven the frame said the proof's duty for the
        // cooler.
        assert!(
            said.iter()
                .any(|(_, word)| word["part"] == "driven" && word["duty"] == 80)
        );
        let proven = cooler_of(&made);
        assert_eq!(proven["writable"], true);
        assert!(proven.get("writing").is_none(), "{proven}");
    }

    #[test]
    fn the_proof_under_fails_ends_with_did_not_move_and_the_cooler_stays_as_it_was() {
        let mut made = gtx(crate::mock::address::ProofWord::Fails);
        proved(&mut made);
        let (_, end) = made.progress_since(0).last().expect("its end");
        assert_eq!(end["problem"], "did_not_move");
        assert_eq!(made.relisted(), 0);
        assert_eq!(cooler_of(&made)["writing"], "unproven");
    }

    // The hours the tests open on: what the graphics in the processor
    // read in the hour up to an instant.

    /// The instants: the hour every picture is taken at, and the one whose
    /// shared memory peaks under a gibibyte.
    const QUIET_HOUR: &str = "2026-10-12T07:06:00Z";
    const MEBIBYTE_HOUR: &str = "2026-10-12T19:10:00Z";

    /// How far either side of an instant a margin is followed, in minutes
    /// (`REACH`), and what a test needs after its instant at the least
    /// (`LEAST_AFTER`).
    const REACH: i64 = 60;
    const LEAST_AFTER: i64 = 5;

    /// A second of the epoch, for an instant written in UTC.
    fn second_of(instant: &str) -> i64 {
        i64::try_from(crate::mock::instant_ms(instant).expect("an instant") / 1000)
            .expect("a second")
    }

    /// One reading of the graphics in the processor at a second, read as
    /// the simulation reads it (`reading`).
    fn reading(id: &str) -> impl Fn(i64) -> f64 + use<> {
        let probe = integrated_probes(GraphicsWord::Integrated)
            .into_iter()
            .find(|probe| probe.id == id)
            .unwrap_or_else(|| panic!("the machine has no sensor {id}"));
        move |second| (probe.read)(moment(second), &|_| 0.0).unwrap_or(f64::NAN)
    }

    /// The seconds of the hour up to and including `until`.
    fn hour_up_to(until: i64) -> std::ops::RangeInclusive<i64> {
        until - 3599..=until
    }

    /// For how many minutes of the hour up to `until` the unit's total is
    /// over six per cent.
    fn busy_minutes(load: &impl Fn(i64) -> f64, until: i64) -> f64 {
        #[expect(clippy::cast_precision_loss, reason = "a count of seconds in an hour")]
        let busy = hour_up_to(until)
            .filter(|second| load(*second) > 6.0)
            .count() as f64;
        busy / 60.0
    }

    /// How far over the lower edge of its strip the hour of the unit's load
    /// rests on the overview, in the strip's own 28: the median height of
    /// its line, worked out with the function, the box and the scale the
    /// overview draws it with (`rests_over`, `hours::hour_of`).
    fn rests_over(load: &impl Fn(i64) -> f64, until: i64) -> f64 {
        use crate::charts::history::min_span;
        use crate::charts::spark::{Hour, sparkline};
        use crate::pages::overview::hours::{SPARK, hour_scale_of};

        #[expect(clippy::cast_precision_loss, reason = "seconds since 1970")]
        let moments: Vec<f64> = hour_up_to(until).map(|second| second as f64).collect();
        let values: Vec<Option<f64>> = hour_up_to(until).map(|second| Some(load(second))).collect();
        let runs = sparkline(
            Hour {
                moments: &moments,
                values: &values,
                span: None,
                before: None,
            },
            min_span("load"),
            SPARK,
            hour_scale_of("load", None),
        );
        let mut heights: Vec<f64> = runs
            .iter()
            .flat_map(|run| run.line.iter().map(|(_, y)| *y))
            .collect();
        heights.sort_by(f64::total_cmp);
        SPARK.height - heights.get(heights.len() / 2).copied().unwrap_or(f64::NAN)
    }

    /// The highest the unit's shared memory reads in the hour up to `until`,
    /// in MiB, and when, as a time of day in UTC.
    fn memory_peak(memory: &impl Fn(i64) -> f64, until: i64) -> (f64, String) {
        let mut most = f64::NEG_INFINITY;
        let mut at = until;
        for second in hour_up_to(until) {
            let value = memory(second);
            if value > most {
                most = value;
                at = second;
            }
        }
        let of_day = at.rem_euclid(86_400);
        (
            most / MIB,
            format!(
                "{:02}:{:02}:{:02}",
                of_day / 3600,
                of_day / 60 % 60,
                of_day % 60
            ),
        )
    }

    /// For how many whole minutes before and after an instant the hour up
    /// to it is still one a property holds of, up to `REACH` either way
    /// (`margins`).
    fn margins(instant: &str, holds: impl Fn(i64) -> bool) -> (i64, i64) {
        let until = second_of(instant) - 1;
        let run = |step: i64| {
            let mut minutes = 0;
            while minutes < REACH && holds(until + step * (minutes + 1) * 60) {
                minutes += 1;
            }
            minutes
        };
        (run(-1), run(1))
    }

    #[test]
    fn the_unit_is_busy_for_24_4_to_35_6_minutes_of_an_hour_by_the_time_of_day() {
        // Minute by minute over the day of the hours: 41 to 59 per cent of
        // an hour.
        let load = reading(&format!("{IGPU}/load/total"));
        let day = second_of("2026-10-12T00:00:00Z");
        let busy: Vec<u32> = (0..3600 + 86_400)
            .map(|at| u32::from(load(day - 3600 + at) > 6.0))
            .collect();
        let mut in_hour: u32 = busy[..3600].iter().sum();
        let mut least = f64::INFINITY;
        let mut most: f64 = 0.0;
        for end in 3600..busy.len() {
            if (end - 3600) % 60 == 0 {
                least = least.min(f64::from(in_hour) / 60.0);
                most = most.max(f64::from(in_hour) / 60.0);
            }
            in_hour = in_hour + busy[end] - busy[end - 3600];
        }
        assert!((least - 24.37).abs() < 0.005, "{least}");
        assert!((most - 35.6).abs() < 0.005, "{most}");
        assert!(((least / 60.0 * 100.0).round() - 41.0).abs() < f64::EPSILON);
        assert!(((most / 60.0 * 100.0).round() - 59.0).abs() < f64::EPSILON);
        // And `QUIET_HOUR` is, to the tenth of a minute, as quiet as any.
        assert!(busy_minutes(&load, second_of(QUIET_HOUR) - 1) - least < 0.05);
    }

    #[test]
    fn the_quiet_hour_rests_a_pixel_over_its_strip_from_9_minutes_before_to_an_hour_after() {
        let load = reading(&format!("{IGPU}/load/total"));
        let rests = rests_over(&load, second_of(QUIET_HOUR) - 1);
        assert!((rests - 1.0).abs() < 0.05, "{rests}");
        let within = margins(QUIET_HOUR, |hour| rests_over(&load, hour) <= 2.0);
        assert!(within.1 >= LEAST_AFTER);
        assert_eq!(within, (9, REACH), "minutes either side within 2 px");
        // And as near the edge as it was measured, 0.9 to 1.1 px, for ten
        // minutes after and seven before, the record's slabs being 30 s
        // wide.
        let as_measured = margins(QUIET_HOUR, |hour| {
            let rests = rests_over(&load, hour);
            rests > 0.85 && rests < 1.15
        });
        assert_eq!(as_measured, (7, 10), "minutes either side 0.9 to 1.1 px");
    }

    #[test]
    fn the_quiet_hour_s_shared_memory_peaks_over_a_gibibyte() {
        let memory = reading(&format!("{IGPU}/data/shared-used"));
        let (mib, at) = memory_peak(&memory, second_of(QUIET_HOUR) - 1);
        assert!(mib >= 1024.0);
        assert!((mib.round() - 1087.0).abs() < f64::EPSILON, "{mib}");
        assert_eq!(at, "06:49:53");
        assert_eq!(
            margins(QUIET_HOUR, |hour| memory_peak(&memory, hour).0 >= 1024.0),
            (18, REACH)
        );
    }

    #[test]
    fn the_mebibyte_hour_peaks_under_a_gibibyte_and_over_what_carries_its_axis_past_a_thousand() {
        let memory = reading(&format!("{IGPU}/data/shared-used"));
        let until = second_of(MEBIBYTE_HOUR) - 1;
        let (mib, at) = memory_peak(&memory, until);
        assert!(mib < 1024.0);
        assert!(mib * 1.06 > 1000.0);
        assert!((mib.round() - 952.0).abs() < f64::EPSILON, "{mib}");
        // The axis ends at 1009: "0 | 500 | 1.000".
        assert!(((mib * 1.06).round() - 1009.0).abs() < f64::EPSILON);
        assert_eq!(at, "18:31:34");
    }

    #[test]
    fn the_mebibyte_hour_stays_such_an_hour_from_28_minutes_before_to_21_after() {
        let memory = reading(&format!("{IGPU}/data/shared-used"));
        let as_chosen = |mib: f64| mib < 1024.0 && mib * 1.06 > 1000.0;
        let within = margins(MEBIBYTE_HOUR, |hour| {
            as_chosen(memory_peak(&memory, hour).0)
        });
        assert!(within.1 >= LEAST_AFTER);
        assert_eq!(within, (28, 21));
        // What ends it either way: before, the last of a higher stretch
        // still in the hour; after, a lower peak once this one has left it.
        let until = second_of(MEBIBYTE_HOUR) - 1;
        let peak = |until: i64| memory_peak(&memory, until).0.round();
        assert!((peak(until - 29 * 60) - 1082.0).abs() < f64::EPSILON);
        assert!((peak(until + 22 * 60) - 894.0).abs() < f64::EPSILON);
    }
}
