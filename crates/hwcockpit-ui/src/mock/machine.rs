// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The machine the made-up service pretends to be: a desktop around a
//! Nuvoton NCT6779D, a quad-core Intel of that socket, a graphics card put in
//! later, sixteen gigabytes, an NVMe drive and a hard disk, the board's wired
//! network and its wireless one.
//!
//! The machine without a switch: the scenario `normal`, the card alone, the
//! interface not associated, the board's chip as its table names it, the
//! hard disk on the SATA port, no USB device, no battery. Identifiers,
//! names, kinds, order and the numbers of every reading are held to what is
//! written down (`parity.rs`).
//!
//! Of the switches that change the processor: `--mock-cpu=amd` gives it a
//! Ryzen 3 3300X instead (`amd_probes`, `amd_processor`), `--mock-cpu=i9` a
//! Core i9-12900K (`i9_processor`); `--mock-telemetry=mtl` the notebook's
//! Core Ultra with its telemetry, and the made-up Ryzen its SMU table.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use serde_json::{Value, json};

use super::address::{
    Address, BoardWord, CpuWord, DriverWord, GraphicsWord, OutputsWord, Scenario, ServiceWord,
    SourceWord, WifiWord,
};

use super::inventory::{WIRELESS_IN, WIRELESS_OUT};
use super::signals::{
    clamp, cpu_heat, cpu_load, disk_activity, float, gpu_heat, gpu_load, jitter, network_in,
    network_out, quantise, round, wave, wireless_in, wireless_out, wireless_signal,
};

/// Where the board chip's identifiers begin.
pub(crate) const LPC: &str = "lpc/nct6779d";

/// The processor's temperature, which the emergency rule watches.
pub(crate) const PACKAGE: &str = "cpu/0/temp/package";

/// The same on the made-up AMD processor (`--mock-cpu=amd`): Tctl, as the
/// service reports an AMD processor's temperature.
pub(crate) const TCTL: &str = "cpu/0/temp/tctl";

/// The sensor the processor's temperature is reported as, and the rule
/// watches.
pub(crate) fn cpu_sensor(cpu: CpuWord) -> &'static str {
    if cpu == CpuWord::Amd { TCTL } else { PACKAGE }
}

/// The board's air temperature, which the case curves follow (`SYSTIN`).
pub(crate) const SYSTIN: &str = "lpc/nct6779d/temp/1";

/// The card's temperature.
pub(crate) const GPU_CORE: &str = "gpu/nvidia/0/temp/core";

/// The speed of the card's fan.
use super::graphics::GPU_FAN;

/// Where the card's identifiers begin.
const CARD: &str = "gpu/nvidia/0";

/// How many cores the processor has: the quad-core Intel and the Ryzen.
const CORES: usize = 4;

/// How many cores the Core i9 of `--mock-cpu=i9` has, its performance cores
/// first.
const I9_CORES: usize = 16;

/// How many of them are performance cores (`I9_PERFORMANCE_CORES`).
const I9_PERFORMANCE_CORES: usize = 8;

/// How many cores an Intel has, as `--mock-cpu=` chose it.
fn intel_cores(cpu: CpuWord) -> usize {
    if cpu == CpuWord::I9 { I9_CORES } else { CORES }
}

/// The board's outputs: the chip has five.
pub(crate) const OUTPUTS: usize = 5;

/// A gibibyte and a mebibyte.
const GIB: f64 = 1_073_741_824.0;
const MIB: f64 = 1_048_576.0;

/// What the memory adds up to.
pub(crate) const MEMORY_TOTAL: f64 = 17_116_532_736.0;

/// What Windows has promised at most.
const COMMIT_TOTAL: f64 = 19.8 * GIB;

/// The identifier of one board output.
pub(crate) fn output_id(index: usize) -> String {
    format!("{LPC}/control/{index}")
}

/// The tachometer the chip pairs with one board output (`tachometer_id`).
pub(crate) fn tachometer_id(index: usize) -> String {
    format!("{LPC}/fan/{index}")
}

/// What hangs on one board output, as far as its speed goes (`Fan`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Fan {
    /// Speed at full duty.
    pub(crate) rpm_max: f64,
    /// Speed at the lowest duty it still turns at.
    pub(crate) rpm_min: f64,
    /// Below this duty it stands still.
    pub(crate) stop: f64,
    /// The duty it needs to start again from a standstill.
    pub(crate) start: f64,
}

/// The fans, by output: the processor's, two in the case, the pump of a
/// closed loop and one the board keeps for itself.
pub(crate) const FANS: [Fan; OUTPUTS] = [
    Fan {
        rpm_max: 1750.0,
        rpm_min: 480.0,
        stop: 20.0,
        start: 30.0,
    },
    Fan {
        rpm_max: 1350.0,
        rpm_min: 420.0,
        stop: 18.0,
        start: 28.0,
    },
    Fan {
        rpm_max: 1200.0,
        rpm_min: 380.0,
        stop: 22.0,
        start: 31.0,
    },
    Fan {
        rpm_max: 2750.0,
        rpm_min: 900.0,
        stop: 0.0,
        start: 0.0,
    },
    Fan {
        rpm_max: 1100.0,
        rpm_min: 350.0,
        stop: 20.0,
        start: 30.0,
    },
];

/// The speed a fan settles at for a duty, with a tachometer's wobble.
pub(crate) fn rpm_for(fan: Fan, duty: f64, t: f64, salt: f64) -> f64 {
    if duty < fan.stop || duty <= 0.0 {
        return 0.0;
    }
    let span = 100.0 - fan.stop;
    // `span || 100`: a span of nought counts as a hundred.
    let span = if span == 0.0 { 100.0 } else { span };
    let rpm = fan.rpm_min + ((fan.rpm_max - fan.rpm_min) * (duty - fan.stop)) / span;
    round(rpm * (1.0 + 0.006 * jitter(t, salt)))
}

/// The duty for a speed, for a curve written in revolutions.
pub(crate) fn duty_for_rpm(fan: Fan, rpm: f64) -> f64 {
    if rpm <= 0.0 {
        return 0.0;
    }
    let span = 100.0 - fan.stop;
    clamp(
        fan.stop + ((rpm - fan.rpm_min) * span) / (fan.rpm_max - fan.rpm_min),
        fan.stop,
        100.0,
    )
}

/// What the board's own regulation drives an output it was left with.
pub(crate) fn board_duty(t: f64) -> f64 {
    clamp(30.0 + (cputin(t) - 30.0) * 1.4, 30.0, 80.0)
}

/// The processor's package temperature. `hot` is when the made-up service
/// started where the emergency rule holds (`--mock-scenario=emergency` and
/// `throttling`): a cooler that has given up, whose last two and a half
/// minutes climb past the throttle point to a degree above where the rule
/// takes hold by itself, and stay there. As hot in both: what differs between
/// the two is what the rule has to move, not the processor.
fn package_temp(t: f64, hot: Option<f64>) -> f64 {
    let normal = 32.0 + 46.0 * cpu_heat(t) + 0.6 * jitter(t, 6.0);
    let Some(started) = hot else {
        return round(normal);
    };
    let climb = clamp((t - (started - 150.0)) / 90.0, 0.0, 1.0);
    round(normal + (106.0 - normal) * climb + 0.8 * jitter(t, 7.0))
}

/// The temperature under the socket.
fn cputin(t: f64) -> f64 {
    31.0 + 20.0 * cpu_heat(t) + 0.4 * jitter(t, 8.0)
}

/// The air in the case.
fn systin(t: f64) -> f64 {
    28.5 + 1.2 * wave(t, 3600.0, 0.0)
        + 3.5 * gpu_heat(t)
        + 1.5 * cpu_heat(t)
        + 0.25 * jitter(t, 9.0)
}

/// How long before the mock began SYSTIN last read anything in `limited`, in
/// seconds: long enough that "Stand" names a moment visibly in the past.
const SYSTIN_STALE_FOR: f64 = 95.0;

/// A reading that is stale rather than missing: its identifier, its last
/// value and the second it was last valid (ADR-0117).
pub(crate) type Stale = (&'static str, f64, i64);

/// The readings that are stale rather than missing (`stale_of`): under
/// `limited` only, SYSTIN, which has stopped answering. The service keeps its
/// last value and says since when (`ipc.md`, section 5), and the curve on it
/// is in its error behaviour, which is the `blind` the case fan shows. Every
/// other reading this machine leaves empty is missing
/// (`Simulation::qualities_at`).
pub(crate) fn stale_of(scenario: Scenario, started: f64) -> Vec<Stale> {
    if scenario != Scenario::Limited {
        return Vec::new();
    }
    let since = started - SYSTIN_STALE_FOR;
    #[expect(clippy::cast_possible_truncation, reason = "whole seconds since 1970")]
    let second = since as i64;
    vec![(SYSTIN, quantise(systin(since), 0.5), second)]
}

/// How busy one core is, 0 to 1.
fn core_load(t: f64, core: usize) -> f64 {
    let at = float(core);
    clamp(
        cpu_load(t) * (1.0 + 0.3 * wave(t, 37.0 + at * 7.0, at)) + 0.04 * jitter(t, 20.0 + at),
        0.0,
        1.0,
    )
}

/// One core's clock while awake.
fn core_clock(t: f64, core: usize) -> f64 {
    quantise(
        1600.0 + 2300.0 * 1.0_f64.min(core_load(t, core) * 2.4),
        100.0,
    )
}

/// One core's clock on the Core i9 of `--mock-cpu=i9` (`i9_core_clock`): a
/// performance core between eight hundred and fifty-one hundred, an efficient
/// one up to thirty-nine.
fn i9_core_clock(t: f64, core: usize) -> f64 {
    let top = if core < I9_PERFORMANCE_CORES {
        5100.0
    } else {
        3900.0
    };
    quantise(
        800.0 + (top - 800.0) * 1.0_f64.min(core_load(t, core) * 2.4),
        100.0,
    )
}

/// What the memory holds in use.
fn memory_used(t: f64) -> f64 {
    6.1 * GIB
        + 3.4 * GIB * gpu_heat(t)
        + 0.9 * GIB * cpu_heat(t)
        + 0.25 * GIB * wave(t, 900.0, 0.0)
        + 20e6 * jitter(t, 30.0)
}

/// The standby list: it fills from the start of the hour on record and gives
/// way to what is used.
fn memory_standby(t: f64, started: f64) -> f64 {
    let filled = 1.0 - (-(0.0_f64.max(t - (started - 3600.0))) / 1800.0).exp();
    let kept = 3.0 * GIB + 2.6 * GIB * filled - 0.6 * (memory_used(t) - 6.1 * GIB)
        + 0.15 * GIB * wave(t, 1300.0, 0.7);
    (0.2 * GIB).max(kept.min(MEMORY_TOTAL - memory_used(t) - 0.5 * GIB))
}

/// Whole hours of seconds (`hourly` in `probes`).
pub(crate) fn hourly(seconds: f64) -> f64 {
    (seconds / 3600.0).floor() * 3600.0
}

/// What one sensor reads at a moment, given the duty of each board output.
pub(crate) type Reading = Box<dyn Fn(f64, &dyn Fn(usize) -> f64) -> Option<f64> + Send + Sync>;

/// A sensor of the layout, with how it is read.
pub(crate) struct Probe {
    /// Its identifier.
    pub(crate) id: String,
    /// What it measures.
    pub(crate) kind: &'static str,
    /// What the layout says of it: identifier, kind, name and wiring.
    pub(crate) info: Value,
    /// How it is read.
    pub(crate) read: Reading,
}

impl std::fmt::Debug for Probe {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Probe")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// A probe of a reading that does not depend on the outputs (`probe`).
pub(crate) fn probe(
    id: &str,
    kind: &'static str,
    name: &str,
    read: impl Fn(f64) -> Option<f64> + Send + Sync + 'static,
) -> Probe {
    Probe {
        id: id.to_owned(),
        kind,
        info: json!({ "id": id, "kind": kind, "name": name }),
        read: Box::new(move |t, _| read(t)),
    }
}

/// A probe that always reads.
fn reads(
    id: &str,
    kind: &'static str,
    name: &str,
    read: impl Fn(f64) -> f64 + Send + Sync + 'static,
) -> Probe {
    probe(id, kind, name, move |t| Some(read(t)))
}

/// The NCT6779D's voltage inputs by index, as the chip names them.
const VOLTAGE_PINS: [&str; 16] = [
    "CPUVC", "VIN1", "AVSB", "3VCC", "VIN0", "VIN8", "VIN4", "3VSB", "VBAT", "VTT", "VIN5", "VIN6",
    "VIN2", "VIN3", "VIN7", "VIN9",
];

/// What the board table's row names of the chip's voltages (`CHIP_RAILS`).
fn chip_rail(index: usize) -> Option<&'static str> {
    match index {
        0 => Some("Vcore"),
        2 => Some("AVCC"),
        3 => Some("+3.3V"),
        7 => Some("+3V Standby"),
        8 => Some("CMOS Battery"),
        9 => Some("CPU Termination"),
        _ => None,
    }
}

/// What `--mock-board=table` adds: two rails on numbered inputs through a
/// divider of the board's, as a board the table has a row for puts them
/// there. Made up, and no row of the table copied: enough to show a divided
/// reading and its note.
fn table_rail(index: usize) -> Option<&'static str> {
    match index {
        1 => Some("+5V"),
        4 => Some("+12V"),
        _ => None,
    }
}

/// The fans `--mock-board=table` names, by the header's index, as such a row
/// names them; the other headers, and every one on the plain board, keep the
/// chip's "Fan n" with no `wiring`.
fn table_fan(index: usize) -> Option<&'static str> {
    match index {
        0 => Some("CPU Fan"),
        1 => Some("Chassis Fan #1"),
        _ => None,
    }
}

/// A probe of one of the board's voltage inputs, named and wired as the
/// board's table says: under `--mock-board=table` the two rails of
/// [`table_rail`] divided, otherwise the chip's row.
fn voltage(
    index: usize,
    wiring: BoardWord,
    read: impl Fn(f64) -> f64 + Send + Sync + 'static,
) -> Probe {
    let pin = VOLTAGE_PINS.get(index).copied().unwrap_or("VIN");
    let id = format!("{LPC}/volt/{index}");
    let divided = if wiring == BoardWord::Table {
        table_rail(index)
    } else {
        None
    };
    let (name, unconnected) = divided
        .or_else(|| chip_rail(index))
        .map_or((pin, true), |named| (named, false));
    Probe {
        info: json!({
            "id": id,
            "kind": "voltage",
            "name": name,
            "wiring": { "pin": pin, "unconnected": unconnected, "divided": divided.is_some() },
        }),
        id,
        kind: "voltage",
        read: Box::new(move |t, _| Some(read(t))),
    }
}

/// The card's engines as the graphics kernel lists them (`CARD_ENGINES`):
/// slug, name, and what each reads.
const CARD_ENGINES: [(&str, &str); 6] = [
    ("3d", "3D"),
    ("overlay", "Overlay"),
    ("video-decode", "Video Decode"),
    ("security", "Security"),
    ("copy", "Copy"),
    ("copy-2", "Copy 2"),
];

/// What one of the card's engines reads: the 3D engine and the copy engine in
/// the card's bursts, the rest nought.
fn card_engine(t: f64, engine: usize) -> f64 {
    match engine {
        0 => quantise(
            clamp(100.0 * gpu_load(t) + 0.4 * jitter(t, 63.0), 0.0, 100.0),
            0.1,
        ),
        4 => quantise(
            clamp(4.0 * gpu_load(t) + 0.1 * jitter(t, 64.0), 0.0, 100.0),
            0.1,
        ),
        _ => 0.0,
    }
}

/// The identifiers of the two modules whose temperature is read.
const MODULE_SENSORS: [&str; 2] = ["memory/dimm-0/temp/module", "memory/dimm-2/temp/module"];

/// Every sensor of the hardware, in the order the service enumerates them:
/// the board, the processor, the graphics in it where
/// `--mock-graphics=integrated` switches them on (`graphics.rs`), the card,
/// the memory, the drives, the network. `started` is when the made-up service
/// began, in seconds: the counters that only grow, grow from there.
pub(crate) fn probes(started: f64, address: Address) -> Vec<Probe> {
    let hot = address.scenario.rule_holds().then_some(started);
    let mut all = board(address, started);
    all.extend(processor_probes(hot, address.cpu));
    all.extend(super::graphics::integrated_probes(address.graphics));
    all.extend(card(
        address.graphics,
        address.scenario.card_rule_holds().then_some(started),
    ));
    all.extend(memory(started, address.service));
    all.extend(storage(started, address.drive, address.scenario));
    all.extend(network(started, address.wifi));
    // The USB devices `--mock-usb=` names (ADR-0182), after the network.
    all.extend(super::usb::probes(address.usb));
    // The processor's telemetry where `--mock-telemetry=` asks for it
    // (ADR-0184), and the Core Ultra's NPU after it (ADR-0215), as the
    // service offers it last of the processor's.
    all.extend(super::telemetry::probes(
        address.telemetry,
        address.cpu,
        address.graphics,
    ));
    all.extend(super::telemetry::npu_probes(address.telemetry, address.cpu));
    // The battery's (ADR-0186), last, as the service opens its source last.
    all.extend(super::inventory::battery_probes(address.battery, started));
    // The rule's source reads nothing for a minute round the start under
    // `--mock-scenario=source-lost` (ADR-0223; `lost.rs`).
    if address.scenario == Scenario::SourceLost {
        let source = cpu_sensor(address.cpu);
        for probe in all.iter_mut().filter(|probe| probe.id == source) {
            let read = std::mem::replace(&mut probe.read, Box::new(|_, _| None));
            probe.read = Box::new(move |t, duty| {
                if super::lost::lost_at(started, t) {
                    None
                } else {
                    read(t, duty)
                }
            });
        }
    }
    all
}

/// The board output whose header has no fan on it under
/// `--mock-board=implausible`: the fifth, which the made-up configuration
/// leaves to the board, so its board drives it while its tachometer reads
/// nothing.
const NO_FAN_OUTPUT: usize = 4;

/// The board's input under `--mock-board=implausible` that reads 127 °C, as an
/// input of the test machine's chip with nothing on it does
/// (`NO_THERMISTOR`): outside what a curve's temperature can read, so the
/// service does not believe it (ADR-0206). The case curve of "Leise" follows
/// it then.
pub(crate) const NO_THERMISTOR: &str = "lpc/nct6779d/temp/7";

/// What `--mock-board=implausible` adds to the board (`implausible_probes`):
/// the test machine's inputs with nothing on them, as its hour of 2026-10-17
/// had them - three high inputs and a low one moving against the board's
/// warmth, a header with no fan whose output stands at 100 %, and five
/// voltage inputs the board's table has unconnected.
fn implausible_probes() -> Vec<Probe> {
    let mut probes = vec![
        reads(NO_THERMISTOR, "temperature", "SMBUSMASTER 0", |_| 127.0),
        reads(&format!("{LPC}/temp/4"), "temperature", "AUXTIN1", |t| {
            round(114.0 - 8.0 * cpu_heat(t) + 0.4 * jitter(t, 70.0))
        }),
        reads(&format!("{LPC}/temp/5"), "temperature", "AUXTIN2", |t| {
            round(111.0 - 9.0 * cpu_heat(t) + 0.4 * jitter(t, 71.0))
        }),
        reads(&format!("{LPC}/temp/6"), "temperature", "AUXTIN3", |t| {
            round(34.0 - 32.0 * cpu_heat(t) + 1.5 * jitter(t, 72.0)).max(1.0)
        }),
        reads(&format!("{LPC}/fan/5"), "speed", "Fan 6", |_| 0.0),
        reads(&format!("{LPC}/pwm/5"), "load", "Fan 6 output", |_| 100.0),
    ];
    for (at, index) in [10_usize, 11, 12, 13, 14].into_iter().enumerate() {
        let salt = 73.0 + float(at);
        probes.push(voltage(index, BoardWord::Implausible, move |t| {
            quantise(0.13 + 0.02 * cpu_heat(t) + 0.004 * jitter(t, salt), 0.008)
        }));
    }
    probes
}

/// The board's sensors (`board` in `probes`), wired as `--mock-board=` says;
/// under `--mock-source=still` SYSTIN has stood at one value since fourteen
/// minutes before the mock began, `started` seconds, whatever the load did.
/// In `limited` SYSTIN stopped answering 95 s before the mock began
/// ([`stale_of`]): until then it read as ever, so the hour the service kept
/// holds its readings up to that moment - what the sensors page's lowest and
/// highest of the hour are taken from (ADR-0194).
fn board(address: Address, started: f64) -> Vec<Probe> {
    let wiring = address.board;
    let still = address.source == SourceWord::Still;
    let stale = address.scenario == Scenario::Limited;
    #[expect(clippy::cast_precision_loss, reason = "fourteen minutes in seconds")]
    let since = started - super::still::STILL_FOR_S as f64;
    let table = wiring == BoardWord::Table;
    let mut board = vec![
        probe(SYSTIN, "temperature", "SYSTIN", move |t| {
            if stale && t > started - SYSTIN_STALE_FOR {
                None
            } else if still && t > since {
                Some(super::still::STILL_AT)
            } else {
                Some(quantise(systin(t), 0.5))
            }
        }),
        reads(&format!("{LPC}/temp/2"), "temperature", "CPUTIN", |t| {
            quantise(cputin(t), 0.5)
        }),
        reads(&format!("{LPC}/temp/3"), "temperature", "AUXTIN0", |t| {
            quantise(
                36.0 + 3.0 * cpu_heat(t) + 1.5 * gpu_heat(t) + 0.3 * jitter(t, 10.0),
                0.5,
            )
        }),
        voltage(0, wiring, |t| {
            quantise(0.96 + 0.26 * cpu_load(t) + 0.004 * jitter(t, 11.0), 0.008)
        }),
        // Under `--mock-board=table` the board's +5 V through its divider, 20 k
        // over 4.7 k: the pin's steps of 8 mV come out at some 42 mV.
        voltage(1, wiring, move |t| {
            if table {
                quantise(5.04 + 0.02 * jitter(t, 12.0), 0.042)
            } else {
                quantise(1.016 + 0.004 * jitter(t, 12.0), 0.008)
            }
        }),
        voltage(2, wiring, |t| {
            quantise(3.344 + 0.008 * jitter(t, 13.0), 0.016)
        }),
        voltage(3, wiring, |t| {
            quantise(3.36 + 0.008 * jitter(t, 14.0), 0.016)
        }),
        // And its +12 V, 68 k over 6.8 k: steps of 88 mV.
        voltage(4, wiring, move |t| {
            if table {
                quantise(12.1 + 0.04 * jitter(t, 15.0), 0.088)
            } else {
                quantise(1.68 + 0.004 * jitter(t, 15.0), 0.008)
            }
        }),
    ];
    for (output, fan) in FANS.iter().copied().enumerate() {
        let id = tachometer_id(output);
        let salt = 40.0 + float(output);
        // Under `--mock-board=implausible` the fifth header has no fan on it.
        let unwired = wiring == BoardWord::Implausible && output == NO_FAN_OUTPUT;
        // Under `--mock-board=table` the first two headers carry the table's
        // names, with the chip's beside them.
        let pin = format!("Fan {}", output + 1);
        let named = if table { table_fan(output) } else { None };
        board.push(Probe {
            info: match named {
                None => json!({ "id": id, "kind": "speed", "name": pin }),
                Some(named) => json!({
                    "id": id,
                    "kind": "speed",
                    "name": named,
                    "wiring": { "pin": pin, "unconnected": false, "divided": false },
                }),
            },
            id,
            kind: "speed",
            read: Box::new(move |t, duty| {
                Some(if unwired {
                    0.0
                } else {
                    rpm_for(fan, duty(output), t, salt)
                })
            }),
        });
    }
    for output in 0..OUTPUTS {
        let id = format!("{LPC}/pwm/{output}");
        board.push(Probe {
            info: json!({
                "id": id,
                "kind": "load",
                "name": format!("Fan {} output", output + 1),
            }),
            id,
            kind: "load",
            read: Box::new(move |_, duty| Some(quantise(duty(output), 0.4))),
        });
    }
    if wiring == BoardWord::Implausible {
        board.extend(implausible_probes());
    }
    board
}

/// The processor's sensors (`processor` in `probes`): the made-up AMD's
/// under `--mock-cpu=amd`, otherwise the Intel's - the quad-core, or the Core
/// i9 of `--mock-cpu=i9` with its sixteen cores, its clocks and its power.
fn processor_probes(hot: Option<f64>, cpu: CpuWord) -> Vec<Probe> {
    // How much cooler than the package each core reads.
    const BELOW: [f64; 4] = [0.0, 3.0, 1.0, 4.0];
    if cpu == CpuWord::Amd {
        return amd_probes(hot);
    }
    let i9 = cpu == CpuWord::I9;
    let cores = intel_cores(cpu);
    let clock_of: fn(f64, usize) -> f64 = if i9 { i9_core_clock } else { core_clock };
    // The package's power at idle and what full load adds: the Core i9
    // draws up to its PL2 (`i9_processor`), the quad-core its TDP.
    let (idle_watts, load_watts) = if i9 { (12.0, 229.0) } else { (7.0, 68.0) };
    let mut processor = vec![
        reads(PACKAGE, "temperature", "CPU Package", move |t| {
            package_temp(t, hot)
        }),
        reads(
            "cpu/0/power/package",
            "power",
            "CPU Package Power",
            move |t| {
                quantise(
                    idle_watts + load_watts * cpu_load(t).powf(1.15) + 0.4 * jitter(t, 16.0),
                    0.1,
                )
            },
        ),
        reads(
            "cpu/0/limited/package",
            "load",
            "CPU Package Power Limited",
            |t| quantise(0.0_f64.max(cpu_load(t) - 0.85) * 400.0, 0.1),
        ),
    ];
    for core in 0..cores {
        let below = BELOW[core % 4];
        let salt = 50.0 + float(core);
        processor.push(reads(
            &format!("cpu/0/temp/core-{core}"),
            "temperature",
            &format!("CPU Core #{}", core + 1),
            move |t| round(package_temp(t, hot) - below + jitter(t, salt)),
        ));
    }
    for core in 0..cores {
        processor.push(reads(
            &format!("cpu/0/volt/core-{core}"),
            "voltage",
            &format!("CPU Core #{}", core + 1),
            move |t| {
                if i9 {
                    quantise(
                        0.72 + ((i9_core_clock(t, core) - 800.0) / 4300.0) * 0.58,
                        0.001,
                    )
                } else {
                    quantise(
                        0.92 + ((core_clock(t, core) - 1600.0) / 2300.0) * 0.3,
                        0.001,
                    )
                }
            },
        ));
    }
    for core in 0..cores {
        processor.push(reads(
            &format!("cpu/0/clock/core-{core}"),
            "clock",
            &format!("CPU Core #{}", core + 1),
            move |t| clock_of(t, core),
        ));
    }
    for core in 0..cores {
        processor.push(reads(
            &format!("cpu/0/load/core-{core}"),
            "load",
            &format!("CPU Core #{}", core + 1),
            move |t| quantise(core_load(t, core) * 100.0, 0.1),
        ));
    }
    processor
}

/// The made-up AMD processor's one chiplet.
const AMD_CCD: &str = "cpu/0/temp/ccd-0";

/// The made-up AMD processor's regulator, core and SoC (`AMD_SVI2_CORE`,
/// `AMD_SVI2_SOC`, ADR-0183).
const AMD_SVI2_CORE: &str = "cpu/0/volt/svi2-core";
const AMD_SVI2_SOC: &str = "cpu/0/volt/svi2-soc";

/// The made-up AMD processor's readings, in the order the service enumerates
/// an AMD processor's (`enumerate` in `crates/hwcockpitd/src/cpu.rs`): Tctl,
/// the package's power, the one chiplet, then per core the voltage it asks
/// for - named "VID", because it is a request (ADR-0183) -, its clock and its
/// power, the regulator's core and SoC voltage, and the loads. Tctl runs as
/// the package does, the requested voltage climbs with the core's clock in
/// the regulator's steps of 6.25 mV, and a core's power with its load.
fn amd_probes(hot: Option<f64>) -> Vec<Probe> {
    let mut processor = vec![
        reads(TCTL, "temperature", "CPU (Tctl)", move |t| {
            package_temp(t, hot)
        }),
        reads("cpu/0/power/package", "power", "CPU Package Power", |t| {
            quantise(
                11.0 + 62.0 * cpu_load(t).powf(1.15) + 0.4 * jitter(t, 16.0),
                0.1,
            )
        }),
        reads(AMD_CCD, "temperature", "CCD 1", move |t| {
            quantise(package_temp(t, hot) - 3.0 + 0.5 * jitter(t, 61.0), 0.125)
        }),
    ];
    for core in 0..CORES {
        processor.push(reads(
            &format!("cpu/0/volt/core-{core}"),
            "voltage",
            &format!("CPU Core #{} VID", core + 1),
            move |t| {
                quantise(
                    0.95 + ((core_clock(t, core) - 1600.0) / 2300.0) * 0.45,
                    0.006_25,
                )
            },
        ));
    }
    for core in 0..CORES {
        processor.push(reads(
            &format!("cpu/0/clock/core-{core}"),
            "clock",
            &format!("CPU Core #{}", core + 1),
            move |t| core_clock(t, core),
        ));
    }
    for core in 0..CORES {
        let salt = 70.0 + float(core);
        processor.push(reads(
            &format!("cpu/0/power/core-{core}"),
            "power",
            &format!("CPU Core #{}", core + 1),
            move |t| {
                quantise(
                    0.3 + 12.0 * core_load(t, core).powf(1.3) + 0.08 * jitter(t, salt),
                    0.01,
                )
            },
        ));
    }
    processor.push(reads(AMD_SVI2_CORE, "voltage", "CPU Core (SVI2)", |t| {
        quantise(
            0.96 + 0.34 * cpu_load(t) + 0.004 * jitter(t, 80.0),
            0.006_25,
        )
    }));
    processor.push(reads(AMD_SVI2_SOC, "voltage", "CPU SoC (SVI2)", |t| {
        quantise(1.0 + 0.003 * jitter(t, 81.0), 0.006_25)
    }));
    for core in 0..CORES {
        processor.push(reads(
            &format!("cpu/0/load/core-{core}"),
            "load",
            &format!("CPU Core #{}", core + 1),
            move |t| quantise(core_load(t, core) * 100.0, 0.1),
        ));
    }
    processor
}

/// The card's core temperature. `hot` is when the made-up service started
/// where the card's own emergency rule holds (`--mock-scenario=card-emergency`,
/// ADR-0253): a card whose cooler has given up, whose last two and a half
/// minutes climb past its rule's entry - 85 °C on the card that states no
/// limit, 83 on the GTX 1650 - to 89 °C, and stay there.
fn card_temp(t: f64, hot: Option<f64>) -> f64 {
    let normal = 33.0 + 37.0 * gpu_heat(t) + 0.5 * jitter(t, 17.0);
    let Some(started) = hot else {
        return round(normal);
    };
    let climb = clamp((t - (started - 150.0)) / 90.0, 0.0, 1.0);
    round(normal + (89.0 - normal) * climb + 0.4 * jitter(t, 23.0))
}

/// The card's sensors (`graphics` in `probes`): the GTX 1660 SUPER with its
/// fan, the passive card without one and the GTX 1650 with its own, as
/// `units` says (`graphics.rs`); its core hot from `hot` on (`card_temp`).
fn card(units: GraphicsWord, hot: Option<f64>) -> Vec<Probe> {
    let fan = reads(GPU_FAN, "speed", "GPU Fan", |t| {
        // The card's own zero-fan mode: still below fifty degrees.
        let celsius = 33.0 + 37.0 * gpu_heat(t);
        if celsius < 50.0 {
            0.0
        } else {
            round(1050.0 + (celsius - 50.0) * 42.0 + 8.0 * jitter(t, 18.0))
        }
    });
    let mut card = vec![reads(GPU_CORE, "temperature", "GPU Core", move |t| {
        card_temp(t, hot)
    })];
    card.extend(super::graphics::fan(units, fan));
    card.extend([reads(
        &format!("{CARD}/load/total"),
        "load",
        "GPU Load",
        |t| {
            (0..CARD_ENGINES.len())
                .map(|engine| card_engine(t, engine))
                .fold(f64::NEG_INFINITY, f64::max)
        },
    )]);
    for (engine, (slug, name)) in CARD_ENGINES.iter().enumerate() {
        card.push(reads(
            &format!("{CARD}/load/{slug}"),
            "load",
            &format!("GPU {name}"),
            move |t| card_engine(t, engine),
        ));
    }
    card.extend([
        reads(
            &format!("{CARD}/data/shared-used"),
            "data",
            "GPU Shared Memory Used",
            |t| round((52.0 + 40.0 * gpu_load(t) + 3.0 * wave(t, 600.0, 0.0)) * MIB),
        ),
        reads(
            &format!("{CARD}/data/shared-total"),
            "data",
            "GPU Shared Memory Total",
            |_| MEMORY_TOTAL / 2.0,
        ),
        reads(
            &format!("{CARD}/data/dedicated-used"),
            "data",
            "GPU Dedicated Memory Used",
            |t| round(0.62 * GIB + 3.1 * GIB * gpu_load(t) + 0.04 * GIB * wave(t, 800.0, 0.0)),
        ),
        reads(
            &format!("{CARD}/data/dedicated-total"),
            "data",
            "GPU Dedicated Memory Total",
            move |_| super::graphics::card_memory(units),
        ),
        reads(&format!("{CARD}/clock/core"), "clock", "GPU Core", |t| {
            quantise(300.0 + 1530.0 * 1.0_f64.min(gpu_load(t) * 3.0), 7.5)
        }),
        reads(
            &format!("{CARD}/clock/memory"),
            "clock",
            "GPU Memory Clock",
            |t| if gpu_load(t) > 0.08 { 7001.0 } else { 405.0 },
        ),
        reads(&format!("{CARD}/volt/core"), "voltage", "GPU Core", |t| {
            quantise(0.65 + 0.4 * 1.0_f64.min(gpu_load(t) * 3.0), 0.006_25)
        }),
        reads(
            &format!("{CARD}/temp/hotspot"),
            "temperature",
            "GPU Hot Spot",
            |t| round(41.0 + 46.0 * gpu_heat(t) + 0.5 * jitter(t, 19.0)),
        ),
    ]);
    card
}

/// The memory's sensors (`memory` in `probes`): the seventh the standby list
/// since ADR-0158, and the modules' temperatures over the SMBus since
/// 2026-10-20. A service from before both (`--mock-service=older`) names the
/// system cache in the standby list's place, a figure the window does not
/// read, and reads no module.
fn memory(started: f64, service: ServiceWord) -> Vec<Probe> {
    let older = service == ServiceWord::Older;
    let mut memory = vec![
        reads("memory/0/data/used", "data", "Memory Used", |t| {
            round(memory_used(t))
        }),
        reads("memory/0/data/total", "data", "Memory Total", |_| {
            MEMORY_TOTAL
        }),
        reads("memory/0/load/used", "load", "Memory Load", |t| {
            quantise((memory_used(t) / MEMORY_TOTAL) * 100.0, 0.1)
        }),
        reads("memory/0/data/commit-used", "data", "Commit Used", |t| {
            round(memory_used(t) + 2.6 * GIB)
        }),
        reads("memory/0/data/commit-total", "data", "Commit Total", |_| {
            round(COMMIT_TOTAL)
        }),
        reads("memory/0/load/commit", "load", "Commit Load", |t| {
            quantise(((memory_used(t) + 2.6 * GIB) / COMMIT_TOTAL) * 100.0, 0.1)
        }),
        if older {
            reads("memory/0/data/cache", "data", "System Cache", |t| {
                round(4.2 * GIB + 0.35 * GIB * wave(t, 2000.0, 0.0))
            })
        } else {
            reads(
                "memory/0/data/standby",
                "data",
                "Memory Standby",
                move |t| round(memory_standby(t, started)),
            )
        },
    ];
    if older {
        return memory;
    }
    memory.extend([
        reads(MODULE_SENSORS[0], "temperature", "DIMM #0", |t| {
            quantise(36.0 + 6.0 * cpu_heat(t) + 0.4 * wave(t, 900.0, 0.0), 0.0625)
        }),
        reads(MODULE_SENSORS[1], "temperature", "DIMM #2", |t| {
            quantise(
                38.5 + 6.0 * cpu_heat(t) + 0.4 * wave(t, 1100.0, 0.0),
                0.0625,
            )
        }),
    ]);
    memory
}

/// The drives' sensors (`storage` and `sata_probes` in `probes`): the NVMe
/// drive, and the SATA port's drive as `--mock-drive=` has it - silent in
/// `limited` -, and under `stick` the USB stick's (`stick_probes`).
fn storage(started: f64, drive: super::address::DriveWord, scenario: Scenario) -> Vec<Probe> {
    // NVMe counts data in units of a thousand sectors.
    const UNIT: f64 = 512_000.0;
    let mut storage = vec![
        reads(
            "storage/0/temp/composite",
            "temperature",
            "Drive 0 Temperature",
            |t| round(36.0 + 9.0 * disk_activity(t) + 3.0 * cpu_heat(t) + 0.4 * jitter(t, 19.0)),
        ),
        reads("storage/0/load/life", "load", "Drive 0 Life Left", |_| 97.0),
        reads("storage/0/load/spare", "load", "Drive 0 Spare Left", |_| {
            100.0
        }),
        reads(
            "storage/0/data/written",
            "data",
            "Drive 0 Data Written",
            move |t| quantise(28.4e12 + 1.6e6 * (t - started), UNIT),
        ),
        reads(
            "storage/0/data/read",
            "data",
            "Drive 0 Data Read",
            move |t| quantise(41.9e12 + 2.9e6 * (t - started), UNIT),
        ),
        reads(
            "storage/0/duration/power-on",
            "duration",
            "Drive 0 Power On Time",
            move |t| hourly(9_412.0 * 3600.0 + (t - started)),
        ),
        reads(
            "storage/0/count/power-cycles",
            "count",
            "Drive 0 Power Cycles",
            |_| 1_906.0,
        ),
        reads("storage/0/count/errors", "count", "Drive 0 Errors", |_| 0.0),
        reads("storage/0/load/activity", "load", "Drive 0 Activity", |t| {
            round(1000.0 * disk_activity(t)) / 10.0
        }),
        reads(
            "storage/0/throughput/read",
            "throughput",
            "Drive 0 Read Rate",
            |t| round(140_000.0 + 210e6 * disk_activity(t).powi(2)),
        ),
        reads(
            "storage/0/throughput/write",
            "throughput",
            "Drive 0 Write Rate",
            |t| round(30_000.0 + 85e6 * disk_activity(t).powf(3.0) + 20_000.0 * jitter(t, 23.0)),
        ),
    ];
    // The SATA port's drive: the hard disk, or what `--mock-drive=` puts
    // there (`drive.rs`).
    storage.extend(super::drive::sata_probes(
        started,
        drive,
        scenario == Scenario::Limited,
    ));
    // The USB stick in the card reader's place under `stick`.
    storage.extend(super::drive::stick_probes(drive));
    storage
}

/// One of the wireless interface's sensors: its identifier, kind and name,
/// and how it reads at a second, the second the machine started beside it.
type Wireless = (
    &'static str,
    &'static str,
    &'static str,
    fn(f64, f64) -> f64,
);

/// The network's sensors (`network` in `probes`): the wired link, and the
/// wireless one associated with nothing, which reads nothing (ADR-0026) -
/// or, associated (`--mock-wifi=`), a trickle against the link speeds
/// `interfaces` names and a signal round -55 dBm. The signal is the seventh
/// sensor of a wireless interface whether or not it is associated, as the
/// service lists it (ADR-0157).
fn network(started: f64, wifi: WifiWord) -> Vec<Probe> {
    // A gigabit link, each way.
    const LINK: f64 = 1e9;
    let mut network = vec![
        reads(
            "network/0/throughput/in",
            "throughput",
            "Ethernet Throughput In",
            network_in,
        ),
        reads(
            "network/0/throughput/out",
            "throughput",
            "Ethernet Throughput Out",
            network_out,
        ),
        reads("network/0/data/in", "data", "Ethernet Data In", move |t| {
            round(3.81e9 + 410_000.0 * (t - started))
        }),
        reads(
            "network/0/data/out",
            "data",
            "Ethernet Data Out",
            move |t| round(0.62e9 + 38_000.0 * (t - started)),
        ),
        reads("network/0/load/in", "load", "Ethernet Load In", |t| {
            quantise(((network_in(t) * 8.0) / LINK) * 100.0, 0.01)
        }),
        reads("network/0/load/out", "load", "Ethernet Load Out", |t| {
            quantise(((network_out(t) * 8.0) / LINK) * 100.0, 0.01)
        }),
    ];
    let on = wifi.associated();
    let air = move |read: fn(f64, f64) -> f64| move |t: f64| on.then(|| read(t, started));
    let wireless: [Wireless; 7] = [
        (
            "network/1/throughput/in",
            "throughput",
            "WLAN Throughput In",
            |t, _| wireless_in(t),
        ),
        (
            "network/1/throughput/out",
            "throughput",
            "WLAN Throughput Out",
            |t, _| wireless_out(t),
        ),
        ("network/1/data/in", "data", "WLAN Data In", |t, started| {
            round(0.21e9 + 3_300.0 * (t - started))
        }),
        (
            "network/1/data/out",
            "data",
            "WLAN Data Out",
            |t, started| round(0.04e9 + 1_300.0 * (t - started)),
        ),
        ("network/1/load/in", "load", "WLAN Load In", |t, _| {
            quantise(((wireless_in(t) * 8.0) / WIRELESS_IN) * 100.0, 0.01)
        }),
        ("network/1/load/out", "load", "WLAN Load Out", |t, _| {
            quantise(((wireless_out(t) * 8.0) / WIRELESS_OUT) * 100.0, 0.01)
        }),
        ("network/1/signal", "signal", "WLAN Signal", |t, _| {
            wireless_signal(t)
        }),
    ];
    for (id, kind, name, read) in wireless {
        network.push(probe(id, kind, name, air(read)));
    }
    network
}

/// The outputs, in the order the service enumerates them (`controls`): the
/// board's five, written on a proven chip, and the card's cooler, shown and
/// never written (ADR-0041).
pub(crate) fn controls(
    outputs: OutputsWord,
    usb: super::address::UsbWord,
    units: GraphicsWord,
) -> Vec<Value> {
    let mut listed = all_controls(units);
    // The USB cooler's outputs come last, after the card's, as the service
    // adds them after the graphics.
    listed.extend(super::usb::controls(usb));
    // `--mock-outputs=`: none at all, or none of them writable.
    match outputs {
        OutputsWord::All => listed,
        OutputsWord::None => Vec::new(),
        OutputsWord::ReadOnly => listed
            .into_iter()
            .map(|mut control| {
                control["writable"] = json!(false);
                if let Some(control) = control.as_object_mut() {
                    control.remove("writing");
                }
                control
            })
            .collect(),
    }
}

/// Every output of the made-up machine, the card's cooler as `units` has
/// it (`graphics.rs`).
fn all_controls(units: GraphicsWord) -> Vec<Value> {
    let mut controls: Vec<Value> = (0..OUTPUTS)
        .map(|output| {
            json!({
                "id": output_id(output),
                "name": format!("Fan {} output", output + 1),
                "min_duty": 0,
                "supports_zero": true,
                "stopping_needs_release": false,
                "writable": true,
                "trust": "read-verified",
                "tachometer": tachometer_id(output),
            })
        })
        .collect();
    controls.push(super::graphics::cooler(units));
    controls
}

/// The limit the made-up processor reports, `TjMax`.
pub(super) const LIMIT: i64 = 110;

/// How far under it its firmware has it throttle (`TCC_OFFSET`).
const TCC_OFFSET: i64 = 18;

/// The processor as `system.info` describes it (`processor`), with its
/// firmware's offset `offset` kelvin - there from the start, or nought until
/// it arrives (`--mock-offset=late`, `offset.rs`).
pub(crate) fn processor(offset: i64) -> Value {
    let ids = |kind: &str| -> Vec<String> {
        (0..CORES)
            .map(|core| format!("cpu/0/{kind}/core-{core}"))
            .collect()
    };
    json!({
        "vendor": "intel",
        "brand": "Intel(R) Core(TM) i7-3770K CPU @ 3.50GHz",
        "family": 6,
        "model": 58,
        "sensor": PACKAGE,
        "reading": "package",
        "tj_max_celsius": LIMIT,
        "tcc_offset_kelvin": offset,
        "throttle_celsius": LIMIT - offset,
        "module": { "name": "IntelMSR", "release": "PawnIO.Modules 0.2.3" },
        "power": "cpu/0/power/package",
        "cores": ids("temp"),
        "chiplets": [],
        "voltages": ids("volt"),
        "clocks": ids("clock"),
        "loads": ids("load"),
        "core_classes": vec![0; CORES],
        "power_limits": {
            "pl1": { "watts": 77, "window_s": 28, "enabled": true, "clamped": false },
            "pl2": { "watts": 96.25, "window_s": 0.002_441_406_25, "enabled": true, "clamped": false },
            "locked": false,
        },
        "power_info": { "design_watts": 77 },
        "turbo_mhz": [3900, 3900, 3800, 3700],
        "limited_package": "cpu/0/limited/package",
        "powers": [],
        "voltages_requested": false,
        // What such a part says of itself (ADR-0285): four cores of two
        // threads in an LGA1155 socket.
        "particulars": {
            "stepping": 9,
            "threads": 2 * CORES,
            "socket": "LGA1155",
            "caches": [
                cache(1, "data", 32 << 10, 8, CORES),
                cache(1, "instruction", 32 << 10, 8, CORES),
                cache(2, "unified", 256 << 10, 8, CORES),
                cache(3, "unified", 8 << 20, 16, 1),
            ],
            "instruction_sets": [
                "mmx", "sse", "sse2", "sse3", "ssse3", "sse4_1", "sse4_2", "x86_64", "aes", "avx",
            ],
        },
    })
}

/// One entry of a made-up processor's caches, as `system.info` says it.
fn cache(level: u8, kind: &str, bytes: u32, ways: u8, count: usize) -> Value {
    json!({ "level": level, "kind": kind, "bytes": bytes, "ways": ways, "count": count })
}

/// The Core i9 of `--mock-cpu=i9` as `system.info` describes it: the
/// quad-core's description with sixteen cores, the eight performance cores
/// ranked above the eight efficient ones as Windows ranks them
/// (`core_classes`), and the power limits and turbo steps such a part states.
/// The limit, the offset and the module stay the made-up machine's.
fn i9_processor(offset: i64) -> Value {
    let ids = |kind: &str| -> Vec<String> {
        (0..I9_CORES)
            .map(|core| format!("cpu/0/{kind}/core-{core}"))
            .collect()
    };
    let mut described = processor(offset);
    described["brand"] = json!("12th Gen Intel(R) Core(TM) i9-12900K");
    described["model"] = json!(151);
    described["cores"] = json!(ids("temp"));
    described["voltages"] = json!(ids("volt"));
    described["clocks"] = json!(ids("clock"));
    described["loads"] = json!(ids("load"));
    described["core_classes"] = json!(
        (0..I9_CORES)
            .map(|core| u8::from(core < I9_PERFORMANCE_CORES))
            .collect::<Vec<_>>()
    );
    described["power_limits"] = json!({
        "pl1": { "watts": 125, "window_s": 56, "enabled": true, "clamped": false },
        "pl2": { "watts": 241, "window_s": 0.002_441_406_25, "enabled": true, "clamped": false },
        "locked": false,
    });
    described["power_info"] = json!({ "design_watts": 125 });
    described["turbo_mhz"] = json!([5100, 5100, 4900, 4900, 4900, 4900, 4900, 4900]);
    // Its particulars (ADR-0285): the performance cores of two threads and
    // the efficient ones of one, each kind with caches of its own size.
    described["particulars"] = json!({
        "stepping": 2,
        "threads": 2 * I9_PERFORMANCE_CORES + (I9_CORES - I9_PERFORMANCE_CORES),
        "socket": "LGA1700",
        "caches": [
            cache(1, "data", 32 << 10, 8, I9_CORES - I9_PERFORMANCE_CORES),
            cache(1, "data", 48 << 10, 12, I9_PERFORMANCE_CORES),
            cache(1, "instruction", 32 << 10, 8, I9_PERFORMANCE_CORES),
            cache(1, "instruction", 64 << 10, 8, I9_CORES - I9_PERFORMANCE_CORES),
            cache(2, "unified", 1280 << 10, 10, I9_PERFORMANCE_CORES),
            cache(2, "unified", 2 << 20, 16, 2),
            cache(3, "unified", 30 << 20, 12, 1),
        ],
        "instruction_sets": [
            "mmx", "sse", "sse2", "sse3", "ssse3", "sse4_1", "sse4_2", "x86_64", "aes",
            "avx", "avx2", "fma3", "sha",
        ],
    });
    described
}

/// The made-up AMD processor as `system.info` describes it (`describe` in
/// `crates/hwcockpitd/src/cpu.rs`): Tctl through `AMDFamily17`, its chiplet,
/// no temperature per core, the voltages described as requests, a power per
/// core and the regulator's two voltages; neither a throttling point nor
/// power limits, which no register reports on AMD. Its SMU table as its
/// switch stands (`smu.rs`).
fn amd_processor(smu_on: bool) -> Value {
    let ids = |kind: &str| -> Vec<String> {
        (0..CORES)
            .map(|core| format!("cpu/0/{kind}/core-{core}"))
            .collect()
    };
    let mut described = json!({
        "vendor": "amd",
        "brand": "AMD Ryzen 3 3300X 4-Core Processor",
        "family": 0x17,
        "model": 0x71,
        "sensor": TCTL,
        "reading": "tctl",
        "module": { "name": "AMDFamily17", "release": "PawnIO.Modules 0.2.11" },
        "power": "cpu/0/power/package",
        "cores": [],
        "chiplets": [AMD_CCD],
        "voltages": ids("volt"),
        "clocks": ids("clock"),
        "loads": ids("load"),
        "core_classes": vec![0; CORES],
        "powers": ids("power"),
        "voltages_requested": true,
        "regulator_core": AMD_SVI2_CORE,
        "regulator_soc": AMD_SVI2_SOC,
        // Its particulars (ADR-0285): four cores of two threads in an AM4
        // socket, one third-level cache over all of them.
        "particulars": {
            "stepping": 0,
            "threads": 2 * CORES,
            "socket": "AM4",
            "caches": [
                cache(1, "data", 32 << 10, 8, CORES),
                cache(1, "instruction", 32 << 10, 8, CORES),
                cache(2, "unified", 512 << 10, 8, CORES),
                cache(3, "unified", 16 << 20, 16, 1),
            ],
            "instruction_sets": [
                "mmx", "sse", "sse2", "sse3", "ssse3", "sse4_1", "sse4_2", "sse4a", "x86_64",
                "aes", "avx", "avx2", "fma3", "sha",
            ],
        },
    });
    if let Some(smu) = super::smu::info(CpuWord::Amd, smu_on) {
        described["smu"] = smu;
    }
    described
}

/// The processor `--mock-cpu=` and `--mock-telemetry=` give the made-up
/// machine, as `system.info` describes it: the made-up AMD with its SMU table
/// as `smu_on` says, the Core i9, or the Intel - with its telemetry where it
/// is read -, the Intels with their firmware's offset `offset` kelvin.
pub(crate) fn processor_of(address: Address, offset: i64, smu_on: bool) -> Value {
    match address.cpu {
        CpuWord::Amd => amd_processor(smu_on),
        CpuWord::I9 => i9_processor(offset),
        CpuWord::Intel => {
            super::telemetry::with_telemetry(processor(offset), address.telemetry, address.graphics)
        }
    }
}

/// The emergency rule as `system.info` describes it, with nothing set in the
/// configuration: what it does by itself where the processor throttles at 92
/// °C - five kelvin under the limit, `near_limit` - and the bounds its
/// thresholds may be set within (`BOUNDS`). Where the offset has not arrived
/// yet the processor throttles at TjMax, and the rule enters there
/// (`throttle`). It watches `sensor`: the package, or Tctl on the made-up
/// AMD.
pub(crate) fn rule(sensor: &str, offset: i64) -> Value {
    let throttle = LIMIT - offset;
    let near = LIMIT - 5;
    let enter = near.max(throttle);
    let basis = if near > throttle {
        "near_limit"
    } else {
        "throttle"
    };
    json!({
        "sources": [sensor],
        "enter_celsius": enter,
        "exit_celsius": enter - 10,
        "hold_s": 10,
        "basis": basis,
        "by_itself": {
            "enter_celsius": enter,
            "exit_celsius": enter - 10,
            "hold_s": 10,
            "basis": basis,
        },
        "bounds": {
            "enter_min_celsius": 60,
            "enter_max_celsius": LIMIT,
            "exit_below_min_kelvin": 5,
            "exit_below_max_kelvin": 30,
            "hold_max_s": 60,
        },
    })
}

/// The card as `system.info` describes it.
fn card_info() -> Value {
    json!({
        "vendor": "nvidia",
        "name": "NVIDIA GeForce GTX 1660 SUPER",
        "integrated": false,
        "pci": "10DE:21C4",
        "prefix": CARD,
        "sensors": {
            "total": format!("{CARD}/load/total"),
            "engines": CARD_ENGINES
                .iter()
                .map(|(slug, _)| format!("{CARD}/load/{slug}"))
                .collect::<Vec<_>>(),
            "shared_used": format!("{CARD}/data/shared-used"),
            "shared_total": format!("{CARD}/data/shared-total"),
            "dedicated_used": format!("{CARD}/data/dedicated-used"),
            "dedicated_total": format!("{CARD}/data/dedicated-total"),
            "clock": format!("{CARD}/clock/core"),
            "temperature": GPU_CORE,
            "voltage": format!("{CARD}/volt/core"),
            "fan_speed": GPU_FAN,
        },
        "library": "nvapi64.dll",
    })
}

/// The board's maker, as its SMBIOS table names it (`MAKER`).
const MAKER: &str = "ASUSTeK COMPUTER INC.";

/// The kernel driver's version the made-up service uses and asks for at
/// least.
pub(crate) const DRIVER_MINIMUM: &str = "2.2.0.0";

/// The package installed under `--mock-driver=outdated`: one release behind.
pub(crate) const DRIVER_OLDER: &str = "2.1.0.0";

/// The package installed under `--mock-driver=certificate-new`: a release
/// after the one the made-up service knows, signed with a renewed
/// certificate - made up: no such package is known.
pub(crate) const DRIVER_RENEWED: &str = "2.3.0.0";

/// The service's sentence for a machine with no PawnIO installed
/// (`Library::load` in `crates/hwcockpit-hw/src/pawnio.rs`), as
/// `--mock-driver=missing` says it.
pub(crate) const DRIVER_MISSING_PROBLEM: &str = "PawnIO is unavailable: PawnIO is not installed";

/// The service's sentence for a library refused for its signature
/// (`HwError::LibraryUntrusted` in `crates/hwcockpit-hw/src/lib.rs`,
/// ADR-0234), as `--mock-driver=untrusted` says it.
pub(crate) const DRIVER_UNTRUSTED_PROBLEM: &str = "PawnIOLib at C:\\Program Files\\PawnIO\\PawnIOLib.dll was refused: it carries no Authenticode signature";

/// The service's sentence for a library signed by PawnIO's publisher with a
/// certificate it does not know yet - another issuer and another key, made
/// up (`Untrusted::NotPinned` in
/// `crates/hwcockpit-hw/src/pawnio/signature.rs`, ADR-0269), as
/// `--mock-driver=certificate-new` says it.
pub(crate) const DRIVER_CERTIFICATE_NEW_PROBLEM: &str = "PawnIOLib at C:\\Program Files\\PawnIO\\PawnIOLib.dll was refused: it is not PawnIO's library as pinned - issuer \"CN=Example Code Signing CA 2027, O=Example, C=AT\", not \"CN=GLOBALTRUST 2015 CODESIGNING 1, OU=GLOBALTRUST Certification Service, O=e-commerce monitoring GmbH, L=Wien, S=Wien, C=AT\"; key \"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad\", not \"01dee2f4a93452b0791c05b86a6ce43fa398bf7c52c16a76c0f35e8367911770\"";

/// The service's sentence for a library older than it loads
/// (`Mismatch::Version` in `crates/hwcockpit-hw/src/pawnio/signature.rs`,
/// ADR-0269), as `--mock-driver=library-outdated` says it.
pub(crate) const DRIVER_LIBRARY_OUTDATED_PROBLEM: &str = "PawnIOLib at C:\\Program Files\\PawnIO\\PawnIOLib.dll was refused: it is not PawnIO's library as pinned - version 2.1.0.0, older than 2.2.0.0";

/// The package a library of a newer interface came with, as
/// `--mock-driver=too-new` has it - made up: no such package is known.
pub(crate) const DRIVER_NEWER: &str = "3.0.0.0";

/// The service's sentence for a library refused for a newer interface
/// (`HwError::InterfaceUnsupported` in `crates/hwcockpit-hw/src/lib.rs`), as
/// `--mock-driver=too-new` says it.
pub(crate) const DRIVER_TOO_NEW_PROBLEM: &str =
    "PawnIOLib speaks interface 3.0.0, and this build speaks interface 2.x only";

/// Why the made-up file could not be read under `--mock-config=sealed`, as
/// the service says it without the path.
pub(crate) const SEALED_WHY: &str =
    "the file cannot be used: expected `,` or `}` at line 14 column 3";

/// What the service says of its driver in `system.info` (`facts_about` in
/// `crates/hwcockpitd/src/startup.rs`).
fn driver_info(driver: DriverWord) -> Value {
    match driver {
        DriverWord::Ok => json!({
            "usable": true,
            "version": "2.0.1",
            "installed": DRIVER_MINIMUM,
            "minimum": DRIVER_MINIMUM,
        }),
        DriverWord::Missing => json!({
            "usable": false,
            "problem": DRIVER_MISSING_PROBLEM,
            "minimum": DRIVER_MINIMUM,
        }),
        DriverWord::Outdated => json!({
            "usable": false,
            "version": "2.0.1",
            "installed": DRIVER_OLDER,
            "minimum": DRIVER_MINIMUM,
        }),
        DriverWord::Untrusted => json!({
            "usable": false,
            "problem": DRIVER_UNTRUSTED_PROBLEM,
            "installed": DRIVER_MINIMUM,
            "minimum": DRIVER_MINIMUM,
        }),
        // A newer package, signed with the renewed certificate (ADR-0269).
        DriverWord::CertificateNew => json!({
            "usable": false,
            "problem": DRIVER_CERTIFICATE_NEW_PROBLEM,
            "installed": DRIVER_RENEWED,
            "minimum": DRIVER_MINIMUM,
        }),
        DriverWord::LibraryOutdated => json!({
            "usable": false,
            "problem": DRIVER_LIBRARY_OUTDATED_PROBLEM,
            "installed": DRIVER_MINIMUM,
            "minimum": DRIVER_MINIMUM,
        }),
        DriverWord::TooNew => json!({
            "usable": false,
            "problem": DRIVER_TOO_NEW_PROBLEM,
            "installed": DRIVER_NEWER,
            "minimum": DRIVER_MINIMUM,
        }),
    }
}

/// The warning the service lists for its driver, first among its warnings:
/// none for one it uses.
fn driver_warning(driver: DriverWord) -> Option<&'static str> {
    match driver {
        DriverWord::Ok => None,
        DriverWord::Missing => Some("driver_unavailable"),
        DriverWord::Outdated => Some("driver_outdated"),
        DriverWord::Untrusted => Some("driver_untrusted"),
        DriverWord::CertificateNew => Some("driver_certificate_new"),
        DriverWord::LibraryOutdated => Some("driver_library_outdated"),
        DriverWord::TooNew => Some("driver_too_new"),
    }
}

/// The made-up AMD's modules, as the Ryzen machine's firmware lists them:
/// four sockets, two sticks of DDR4-3200 that add up to the made-up 16 GiB,
/// two empty. The firmware writes "Unknown" for the sticks' maker; the
/// service names the maker by the part number's prefix and says so
/// (`maker_from_part`).
fn amd_memory_modules() -> Value {
    let stick = |bank: &str| {
        json!({
            "place": "DIMM 1", "bank": bank, "bytes": 8_u64 << 30, "form": "dimm",
            "kind": "DDR4", "speed": 3200, "configured": 3200, "maker": "Corsair",
            "maker_from_part": true, "part": "CMK16GX4M2B3200C16",
        })
    };
    json!([
        { "place": "DIMM 0", "bank": "P0 CHANNEL A", "bytes": 0 },
        stick("P0 CHANNEL A"),
        { "place": "DIMM 0", "bank": "P0 CHANNEL B", "bytes": 0 },
        stick("P0 CHANNEL B"),
    ])
}

/// What `system.info` says, asked at `now_ms`: the Windows it runs on was
/// started three days and four hours before that. The processor's firmware
/// has its offset `offset` kelvin (`offset.rs`), and the made-up AMD's SMU
/// table is switched as `smu_on` says (`smu.rs`).
pub(crate) fn system_info(now_ms: u64, address: Address, offset: i64, smu_on: bool) -> Value {
    let mut info = plain_info(now_ms);
    // The processor `--mock-cpu=` and `--mock-telemetry=` name, and the rule
    // on its temperature - Tctl on the made-up AMD.
    info["processor"] = processor_of(address, offset, smu_on);
    info["emergency"] = rule(cpu_sensor(address.cpu), offset);
    // On the made-up AMD the Ryzen machine's two Corsair sticks of DDR4.
    // The units `--mock-graphics=` names, the graphics in the processor
    // before the card (`graphics.rs`).
    info["graphics"] = super::graphics::graphics_info(address.graphics, card_info());
    if address.cpu == CpuWord::Amd {
        info["memory_modules"] = amd_memory_modules();
    }
    // The kernel driver as `--mock-driver=` has it, its warning first among
    // the warnings as the service lists it (ADR-0013).
    if address.driver != DriverWord::Ok {
        info["driver"] = driver_info(address.driver);
    }
    let mut warnings: Vec<&str> = driver_warning(address.driver).into_iter().collect();
    // A data directory that is not the service's own: this run reads only
    // (ADR-0221; `Facts::unsecured` in `crates/hwcockpitd/src/ipc.rs`).
    if address.scenario == Scenario::Unsecured {
        warnings.push("data_directory_unsafe");
    }
    // Without a source for the emergency rule the service says so and
    // describes no rule (`unarmed`).
    if address.scenario == Scenario::Unarmed {
        warnings.push("emergency_unarmed");
        if let Some(info) = info.as_object_mut() {
            info.remove("emergency");
        }
    }
    if !warnings.is_empty() {
        info["warnings"] = json!(warnings);
    }
    // A machine whose outputs may not be written has chips that write
    // nothing.
    if address.outputs != OutputsWord::All
        && let Some(chips) = info["chips"].as_array_mut()
    {
        for chip in chips {
            chip["writable"] = json!(false);
            if chip
                .get("writing")
                .is_some_and(|writing| !writing.is_null())
            {
                chip["writing"] = json!("never");
            }
            if let Some(chip) = chip.as_object_mut() {
                chip.remove("consent");
            }
        }
    }
    if address.service == ServiceWord::Older {
        described_by_an_older_service(&mut info, cpu_sensor(address.cpu), offset);
    }
    info
}

/// The build an older service says it is: another commit, of a day two weeks
/// before the window's - and of the command line under `--mock-cli=older`.
pub(crate) const OLDER_BUILD: (&str, &str) = ("3a1c9e2", "2026-09-26");

/// `system.info` as a service older than the window says it
/// (`--mock-service=older`): from before 2026-10-15 it names no memory
/// devices, from before 2026-10-17 no board, from before 2026-10-20 none of
/// the modules' temperatures and no embedded controller, from before
/// 2026-10-21 no notebook's fans, from before 2026-10-25 no Windows and no
/// power plan; and it describes the emergency rule it had before ADR-0142 -
/// in at the throttling point, out ten kelvin below, nothing beside it and no
/// bounds. The batteries, the USB devices and what declares its trust, which
/// `service.rs` adds, it leaves out as well (`MadeUp::info`).
fn described_by_an_older_service(info: &mut Value, sensor: &str, offset: i64) {
    let throttle = LIMIT - offset;
    if let Some(info) = info.as_object_mut() {
        for key in [
            "memory_modules",
            "module_temperatures",
            "board",
            "windows",
            "embedded_controller",
            "notebook_fans",
            "power_plan",
        ] {
            info.remove(key);
        }
        // Nor what writing to its chips rests on (ADR-0173), nor whether
        // somebody agreed to a takeover (`chips` in `system_info`).
        if let Some(Value::Array(chips)) = info.get_mut("chips") {
            for chip in chips.iter_mut().filter_map(Value::as_object_mut) {
                chip.remove("writing");
                chip.remove("consent");
            }
        }
        if info.contains_key("emergency") {
            info.insert(
                "emergency".to_owned(),
                json!({
                    "sources": [sensor],
                    "enter_celsius": throttle,
                    "exit_celsius": throttle - 10,
                    "hold_s": 10,
                    "basis": "throttle",
                }),
            );
        }
        info.insert(
            "build".to_owned(),
            json!({ "commit": OLDER_BUILD.0, "committed": OLDER_BUILD.1 }),
        );
    }
}

/// `system.info` of the scenario `normal`.
fn plain_info(now_ms: u64) -> Value {
    // Three days and four hours, in seconds.
    const UP_FOR: u64 = 3 * 86_400 + 4 * 3600;
    let booted = (now_ms / 1000).saturating_sub(UP_FOR);
    let slot = |place: &str, bank: &str, filled: bool| -> Value {
        if filled {
            json!({
                "place": place, "bank": bank, "bytes": 8_u64 << 30, "form": "dimm",
                "kind": "DDR3", "speed": 1600, "configured": 1600, "maker": "Kingston",
                "part": "KHX1600C10D3/8G",
            })
        } else {
            json!({ "place": place, "bank": bank, "bytes": 0, "form": "dimm" })
        }
    };
    json!({
        "service": "0.1.0",
        "protocol": 1,
        "driver": {
            "usable": true,
            "version": "2.0.1",
            "installed": DRIVER_MINIMUM,
            "minimum": DRIVER_MINIMUM,
        },
        "chips": [{
            "model": "NCT6779D",
            "prefix": LPC,
            "writable": true,
            "trust": "read-verified",
            "writing": "proven",
        }],
        "warnings": [],
        "logging": { "directory": r"C:\ProgramData\HardwareCockpit\logs", "overridden": false },
        "processor": processor(TCC_OFFSET),
        "emergency": rule(PACKAGE, TCC_OFFSET),
        "graphics": [card_info()],
        "memory_modules": [
            slot("DIMM_A1", "BANK0", true),
            slot("DIMM_A2", "BANK1", false),
            slot("DIMM_B1", "BANK2", true),
            slot("DIMM_B2", "BANK3", false),
        ],
        "module_temperatures": {
            "controller": "i801",
            "modules": [
                { "slot": 0, "device": "jc42", "sensor": MODULE_SENSORS[0] },
                { "slot": 2, "device": "jc42", "sensor": MODULE_SENSORS[1] },
                { "slot": 3, "reason": "registers_hidden" },
            ],
        },
        "board": { "maker": MAKER, "product": "P8Z77-I DELUXE" },
        "windows": {
            "name": "Windows 11 Pro",
            "display_version": "24H2",
            "version": "10.0.26100",
            "build": 26100,
            "revision": 6899,
            "firmware": "uefi",
            "secure_boot": true,
            "memory_integrity": true,
            "driver_blocklist": true,
            "booted": booted,
        },
        "embedded_controller": { "listed": false, "state": "unlisted" },
        "notebook_fans": {
            "maker": MAKER,
            "model": "P8Z77-I DELUXE",
            "listed": false,
            "state": "no_interface",
            "reason": "no_class",
        },
        // The build the made-up service says it is.
        "build": { "commit": "abc1234", "committed": "2026-10-11" },
        // Balanced, unchanged over the hour.
        "power_plan": {
            "plan": "Ausbalanciert",
            "plan_id": "381B4222-F694-41F0-9685-FF5BB260DF2E",
            "mode": "balanced",
            "changes": [],
        },
    })
}

#[cfg(test)]
mod tests {
    //! Which processor the made-up machine has. The made-up AMD described as
    //! the service describes one, every sensor it names in the layout in the
    //! service's order, its voltages named as requests, the configuration and
    //! the rule following Tctl; the Core i9 with its sixteen cores. And what
    //! the processor and the layout say with the telemetry.

    use hwcockpit_config::Config;

    use super::super::address::{BatteryWord, TelemetryWord};
    use super::super::telemetry::NPU;
    use super::*;
    use crate::mock::config::{initial_config, with_cpu};
    use crate::mock::simulation::Simulation;
    use crate::words::Speech;

    /// A moment to read the machine at: a whole second, as frames are
    /// stamped.
    const NOW: i64 = 1_790_000_000;

    /// The same in milliseconds, for `system.info`.
    const NOW_MS: u64 = 1_790_000_000_000;

    fn address(cpu: CpuWord) -> Address {
        Address {
            cpu,
            ..Address::default()
        }
    }

    /// `system.info`'s processor on the machine `cpu` names.
    fn described(cpu: CpuWord) -> Value {
        system_info(NOW_MS, address(cpu), TCC_OFFSET, false)["processor"].clone()
    }

    /// The machine `cpu` names, as the simulation runs it.
    fn simulation(cpu: CpuWord) -> Simulation {
        let mut stored = initial_config(&*Speech::default());
        with_cpu(&mut stored, cpu);
        let config: Config = serde_json::from_value(stored).expect("the configuration");
        Simulation::new(super::super::signals::moment(NOW), config, address(cpu))
    }

    /// The identifiers of the hardware's sensors under `address`.
    fn probe_ids(address: Address) -> Vec<String> {
        probes(super::super::signals::moment(NOW), address)
            .into_iter()
            .map(|probe| probe.id)
            .collect()
    }

    fn strings(value: &Value) -> Vec<String> {
        value
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn text(value: &Value) -> String {
        value.as_str().unwrap_or_default().to_owned()
    }

    #[test]
    fn the_made_up_amd_is_described_as_the_service_describes_one() {
        let processor = described(CpuWord::Amd);
        assert_eq!(processor["vendor"], "amd");
        assert_eq!(processor["family"], 0x17);
        assert_eq!(processor["model"], 0x71);
        assert_eq!(processor["sensor"], TCTL);
        assert_eq!(processor["reading"], "tctl");
        assert_eq!(processor["module"]["name"], "AMDFamily17");
        assert_eq!(processor["cores"], json!([]));
        assert_eq!(processor["chiplets"], json!(["cpu/0/temp/ccd-0"]));
        assert!(processor.get("throttle_celsius").is_none());
        assert!(processor.get("power_limits").is_none());
        // Its voltages named as requests, its cores' power and the regulator.
        assert_eq!(processor["voltages_requested"], true);
        assert_eq!(strings(&processor["voltages"]).len(), 4);
        assert_eq!(strings(&processor["clocks"]).len(), 4);
        assert_eq!(
            strings(&processor["powers"]),
            (0..4)
                .map(|core| format!("cpu/0/power/core-{core}"))
                .collect::<Vec<_>>()
        );
        assert_eq!(processor["regulator_core"], "cpu/0/volt/svi2-core");
        assert_eq!(processor["regulator_soc"], "cpu/0/volt/svi2-soc");
        let read: hwcockpit_ipc::ProcessorInfo =
            serde_json::from_value(processor).expect("the protocol's type");
        assert!(read.voltages_requested);
    }

    #[test]
    fn every_sensor_the_amd_names_is_in_the_layout_in_the_service_s_order() {
        let processor = described(CpuWord::Amd);
        let simulation = simulation(CpuWord::Amd);
        let ids = simulation.all_ids();
        let mut named = vec![text(&processor["sensor"]), text(&processor["power"])];
        named.extend(strings(&processor["chiplets"]));
        named.extend(strings(&processor["voltages"]));
        named.extend(strings(&processor["clocks"]));
        named.extend(strings(&processor["powers"]));
        named.push(text(&processor["regulator_core"]));
        named.push(text(&processor["regulator_soc"]));
        named.extend(strings(&processor["loads"]));
        for id in &named {
            assert_eq!(ids.iter().filter(|had| *had == id).count(), 1, "{id}");
        }
        // The order `enumerate` in `crates/hwcockpitd/src/cpu.rs` keeps.
        let processor_ids: Vec<String> = ids
            .iter()
            .filter(|id| id.starts_with("cpu/0/"))
            .cloned()
            .collect();
        assert_eq!(processor_ids, named);
        assert!(!ids.iter().any(|id| id == PACKAGE));
        assert!(!ids.iter().any(|id| id.starts_with("cpu/0/temp/core-")));
        let layout = simulation.layout(1);
        let vid = layout["sensors"]
            .as_array()
            .and_then(|sensors| {
                sensors
                    .iter()
                    .find(|sensor| sensor["id"] == "cpu/0/volt/core-0")
            })
            .map(|sensor| sensor["name"].clone());
        assert_eq!(vid, Some(json!("CPU Core #1 VID")));
    }

    #[test]
    fn the_made_up_amd_reads_plausible_values() {
        let simulation = simulation(CpuWord::Amd);
        let ids = simulation.all_ids();
        let (s, _) = simulation.readings_at(NOW + 30);
        let value = |id: &str| {
            ids.iter()
                .position(|had| had == id)
                .and_then(|at| s[at])
                .unwrap_or(f64::NAN)
        };
        let vid = value("cpu/0/volt/core-0");
        assert!(vid > 0.9 && vid < 1.5, "{vid}");
        assert!(value("cpu/0/power/core-0") > 0.0);
        assert!((value("cpu/0/volt/svi2-soc") - 1.0).abs() < 0.05);
    }

    #[test]
    fn the_rule_follows_tctl_on_the_made_up_amd() {
        let info = system_info(NOW_MS, address(CpuWord::Amd), TCC_OFFSET, false);
        assert_eq!(info["emergency"]["sources"], json!([TCTL]));
        assert_eq!(cpu_sensor(CpuWord::Amd), TCTL);
        assert_eq!(cpu_sensor(CpuWord::Intel), PACKAGE);
        assert_eq!(cpu_sensor(CpuWord::I9), PACKAGE);
        // Its memory is the Ryzen machine's, the maker from the part number.
        let read: hwcockpit_ipc::SystemInfo =
            serde_json::from_value(info).expect("the protocol's type");
        let sticks: Vec<_> = read
            .memory_modules
            .iter()
            .filter(|module| module.bytes.unwrap_or(0) > 0)
            .collect();
        assert_eq!(sticks.len(), 2);
        assert!(sticks.iter().all(|stick| stick.maker_from_part));
    }

    #[test]
    fn the_intel_is_described_as_before() {
        let processor = described(CpuWord::Intel);
        assert_eq!(processor["vendor"], "intel");
        assert_eq!(processor["sensor"], PACKAGE);
        assert_eq!(processor["powers"], json!([]));
        assert_eq!(processor["voltages_requested"], false);
        assert!(processor.get("regulator_core").is_none());
        assert!(processor.get("smu").is_none());
        assert_eq!(processor, super::processor(TCC_OFFSET));
    }

    #[test]
    fn the_made_up_core_i9_has_sixteen_cores_the_performance_cores_first() {
        let processor = described(CpuWord::I9);
        assert_eq!(processor["vendor"], "intel");
        assert!(text(&processor["brand"]).contains("i9-12900K"));
        assert_eq!(processor["sensor"], PACKAGE);
        assert_eq!(strings(&processor["cores"]).len(), 16);
        assert_eq!(strings(&processor["clocks"]).len(), 16);
        let mut classes = vec![1; 8];
        classes.extend([0; 8]);
        assert_eq!(processor["core_classes"], json!(classes));
        assert!(processor.get("telemetry").is_none());

        let ids = simulation(CpuWord::I9).all_ids();
        let mut named = vec![text(&processor["sensor"])];
        for field in ["cores", "voltages", "clocks", "loads"] {
            named.extend(strings(&processor[field]));
        }
        for id in &named {
            assert_eq!(ids.iter().filter(|had| *had == id).count(), 1, "{id}");
        }
    }

    #[test]
    fn a_performance_core_clocks_higher_than_an_efficient_one() {
        let simulation = simulation(CpuWord::I9);
        let ids = simulation.all_ids();
        let at = |id: &str| ids.iter().position(|had| had == id).expect("listed");
        let (performance, efficient) = (at("cpu/0/clock/core-0"), at("cpu/0/clock/core-15"));
        let (mut top_performance, mut top_efficient) = (0.0_f64, 0.0_f64);
        for second in (0..600).step_by(5) {
            let (s, _) = simulation.readings_at(NOW + second);
            top_performance = top_performance.max(s[performance].unwrap_or(0.0));
            top_efficient = top_efficient.max(s[efficient].unwrap_or(0.0));
        }
        assert!(top_performance > top_efficient);
        assert!(top_efficient <= 3900.0);
        let mut stored = initial_config(&*Speech::default());
        with_cpu(&mut stored, CpuWord::I9);
        assert_eq!(stored, initial_config(&*Speech::default()));
    }

    /// The Core Ultra in `system.info`, its sensors in the layout after the
    /// hardware's and before the battery's, the NPU after the telemetry's;
    /// nothing of it on the made-up AMD.
    #[test]
    fn the_telemetry_makes_the_intel_the_core_ultra() {
        let mtl = Address {
            telemetry: TelemetryWord::Mtl,
            battery: BatteryWord::Notebook,
            ..Address::default()
        };
        let info = system_info(NOW_MS, mtl, TCC_OFFSET, false);
        let processor = &info["processor"];
        assert_eq!(processor["brand"], "Intel(R) Core(TM) Ultra 7 155H");
        assert_eq!(processor["model"], 0xaa);
        assert_eq!(processor["telemetry"]["state"], "reading");
        assert_eq!(processor["npu"], NPU);
        assert!(described(CpuWord::Intel).get("telemetry").is_none());
        assert!(described(CpuWord::Intel).get("npu").is_none());
        let amd = Address {
            cpu: CpuWord::Amd,
            ..mtl
        };
        let on_amd = system_info(NOW_MS, amd, TCC_OFFSET, false);
        assert!(on_amd["processor"].get("telemetry").is_none());

        let ids = probe_ids(mtl);
        let at = |id: &str| ids.iter().position(|had| had == id);
        assert!(at("cpu/0/temp/pch") > at("network/1/signal"));
        assert!(at(NPU) > at("cpu/0/power/vr-ia"));
        assert!(at(NPU) < ids.iter().position(|id| id.starts_with("battery/")));
        let plain = probe_ids(Address::default());
        assert!(!plain.iter().any(|id| id == "cpu/0/temp/pch" || id == NPU));
        assert!(!probe_ids(amd).iter().any(|id| id == "cpu/0/temp/pch"));
    }

    /// The board's sensors under `board`, by what follows the chip's
    /// prefix.
    fn one(board: BoardWord, suffix: &str) -> Option<Probe> {
        let id = format!("{LPC}/{suffix}");
        probes(
            super::super::signals::moment(NOW),
            Address {
                board,
                ..Address::default()
            },
        )
        .into_iter()
        .find(|probe| probe.id == id)
    }

    #[test]
    fn brings_rails_through_a_divider_and_named_fans_under_the_table_s_board() {
        let twelve = one(BoardWord::Table, "volt/4").expect("+12V");
        let five = one(BoardWord::Table, "volt/1").expect("+5V");
        assert_eq!(twelve.info["name"], "+12V");
        assert_eq!(
            twelve.info["wiring"],
            json!({ "pin": "VIN0", "unconnected": false, "divided": true })
        );
        assert_eq!(five.info["name"], "+5V");
        assert_eq!(
            five.info["wiring"],
            json!({ "pin": "VIN1", "unconnected": false, "divided": true })
        );
        let at = |probe: &Probe, t: f64| (probe.read)(t, &|_| 50.0).unwrap_or(f64::NAN);
        #[expect(clippy::cast_precision_loss, reason = "seconds since 1970")]
        let started = NOW as f64;
        for step in 0..47 {
            let t = started + 13.0 * f64::from(step);
            assert!((at(&twelve, t) - 12.0).abs() < 0.5, "{}", at(&twelve, t));
            assert!((at(&five, t) - 5.0).abs() < 0.25, "{}", at(&five, t));
        }
        // The chip's fixed inputs as on the plain board.
        assert_eq!(
            one(BoardWord::Table, "volt/0").map(|probe| probe.info["name"].clone()),
            Some(json!("Vcore"))
        );
        let fan = one(BoardWord::Table, "fan/0").expect("the first header");
        assert_eq!(fan.info["name"], "CPU Fan");
        assert_eq!(
            fan.info["wiring"],
            json!({ "pin": "Fan 1", "unconnected": false, "divided": false })
        );
        let second = one(BoardWord::Table, "fan/1").expect("the second header");
        assert_eq!(second.info["name"], "Chassis Fan #1");
        assert_eq!(second.info["wiring"]["pin"], "Fan 2");
        let third = one(BoardWord::Table, "fan/2").expect("the third header");
        assert_eq!(third.info["name"], "Fan 3");
        assert!(third.info.get("wiring").is_none());
        // And the plain board as it was: the chip's row, no divider.
        let plain = one(BoardWord::Plain, "volt/1").expect("VIN1");
        assert_eq!(plain.info["name"], "VIN1");
        assert_eq!(plain.info["wiring"]["unconnected"], true);
        assert_eq!(plain.info["wiring"]["divided"], false);
        assert_eq!(
            one(BoardWord::Plain, "fan/0").map(|probe| probe.info["name"].clone()),
            Some(json!("Fan 1"))
        );
    }

    /// What a header's fan reads at the start while its board drives it at
    /// a duty the board would give it, 60 %.
    fn driven_fan(board: BoardWord, output: usize) -> Option<f64> {
        let fan = tachometer_id(output);
        let suffix = fan.strip_prefix(&format!("{LPC}/")).expect("the chip's");
        #[expect(clippy::cast_precision_loss, reason = "seconds since 1970")]
        let started = NOW as f64;
        one(board, suffix).and_then(|probe| (probe.read)(started, &|_| 60.0))
    }

    /// "reads nothing at the fifth output's fan while its board drives it"
    /// (`--mock-board=implausible`, ADR-0163): its fan turns on the plain
    /// board, and stands under the switch.
    #[test]
    fn the_fifth_output_s_fan_reads_nothing_on_the_implausible_board() {
        assert!(driven_fan(BoardWord::Plain, NO_FAN_OUTPUT).is_some_and(|rpm| rpm > 0.0));
        assert_eq!(driven_fan(BoardWord::Implausible, NO_FAN_OUTPUT), Some(0.0));
    }

    /// "leaves the other outputs' fans as they are".
    #[test]
    fn the_other_outputs_fans_turn_on_the_implausible_board() {
        for output in 0..NO_FAN_OUTPUT {
            assert!(
                driven_fan(BoardWord::Implausible, output).is_some_and(|rpm| rpm > 0.0),
                "{output}"
            );
        }
    }
}
