// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command line tool whose whole job is printing what it saw"
)]

//! Asks an NVIDIA card everything NVAPI and the kernel's graphics statistics
//! may say about it beyond its temperature, and prints the answers - or the
//! status each question was refused with (2026-10-17: "measure first").
//!
//! ```text
//! cargo run -p hwcockpit-hw --example probe-nvapi -- [file]
//! ```
//!
//! HardwareCockpit reads an NVIDIA card's temperature and coolers (ADR-0041). The
//! template reads more through the same interface - clocks, utilisation,
//! memory, power, the core's voltage, a hot spot (`NvidiaGpu.cs`) - and the
//! kernel counts every adapter's engines and memory, whatever its vendor
//! (`hwcockpit_hw::gpu::d3dkmt`). Which of it the test machine's GeForce GT
//! 1030 answers is what this finds out, before an ADR decides what the
//! graphics page shows of such a card. With a file name it writes what it
//! prints there as well. Since 2026-10-21 it asks the newer coolers'
//! interface too - `ClientFanCoolersGetStatus` and
//! `ClientFanCoolersGetControl`, the speed, level and mode per cooler - and
//! prints each answer raw, or the status it was refused with.
//!
//! # What it does to the machine
//!
//! Nothing but asking: NVAPI's reading calls, each twice a second apart, and
//! two samples of the kernel's statistics a second apart. No setting
//! function is reached (`nvapi.rs` has two, for `nvapi-cooler-test`; this
//! calls neither), no driver of HardwareCockpit's own, no elevation needed, nothing
//! written but the file.

use std::fmt::Write as _;
use std::time::Duration;

use hwcockpit_hw::gpu::{d3dkmt, nvapi};

/// NVIDIA's PCI vendor.
const NVIDIA: u16 = 0x10DE;

#[cfg(windows)]
fn main() {
    let report = probe();
    print!("{report}");
    if let Some(path) = std::env::args().nth(1)
        && let Err(error) = std::fs::write(&path, &report)
    {
        eprintln!("could not write {path}: {error}");
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Windows only.");
}

fn probe() -> String {
    let mut out = String::new();
    let _ = writeln!(out, "probe-nvapi {}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(out);
    nvapi_part(&mut out);
    let _ = writeln!(out);
    kernel_part(&mut out);
    out
}

fn nvapi_part(out: &mut String) {
    let _ = writeln!(out, "== NVAPI");
    let nvidia = match nvapi::Nvidia::open() {
        Ok(Some(nvidia)) => nvidia,
        Ok(None) => {
            let _ = writeln!(out, "no nvapi64.dll - no NVIDIA driver on this machine");
            return;
        }
        Err(error) => {
            let _ = writeln!(out, "{error}");
            return;
        }
    };
    let _ = writeln!(out, "interface: {}", nvidia.interface());
    for (index, name) in nvidia.names().into_iter().enumerate() {
        let _ = writeln!(out);
        let _ = writeln!(out, "-- card {index}: {name}");
        match nvidia.thermals(index) {
            Ok(found) => {
                for thermal in found {
                    let _ = writeln!(
                        out,
                        "thermal settings: target {} controller {} {} degC ({}..{})",
                        thermal.target,
                        thermal.controller,
                        thermal.celsius,
                        thermal.lowest,
                        thermal.highest
                    );
                }
            }
            Err(error) => {
                let _ = writeln!(out, "thermal settings: {error}");
            }
        }
        match nvidia.tachometer(index) {
            Ok(Some(rpm)) => {
                let _ = writeln!(out, "tachometer: {rpm} rpm");
            }
            Ok(None) => {
                let _ = writeln!(out, "tachometer: none");
            }
            Err(error) => {
                let _ = writeln!(out, "tachometer: {error}");
            }
        }
        // The newer coolers' interface, read only: what a card answers that
        // refuses the cooler settings and has no tachometer (2026-10-21).
        for line in nvapi::say_fan_coolers(&nvidia.fan_coolers(index))
            .into_iter()
            .chain(nvapi::say_fan_controls(&nvidia.fan_controls(index)))
        {
            let _ = writeln!(out, "{line}");
        }
        for pass in 1..=2 {
            if pass == 2 {
                std::thread::sleep(Duration::from_secs(1));
            }
            let _ = writeln!(out, "pass {pass}:");
            match nvidia.readings(index) {
                Ok(readings) => say(out, &readings),
                Err(error) => {
                    let _ = writeln!(out, "  {error}");
                }
            }
        }
    }
}

fn say(out: &mut String, readings: &nvapi::Readings) {
    match &readings.clocks {
        Ok((version, domains)) => {
            let listed: Vec<String> = domains
                .iter()
                .map(|(id, khz)| format!("{}={khz} kHz", clock_name(*id)))
                .collect();
            let _ = writeln!(out, "  clocks (version {version}): {}", listed.join(", "));
        }
        Err(sentence) => {
            let _ = writeln!(out, "  clocks: {sentence}");
        }
    }
    match &readings.pstates {
        Ok(found) => {
            let listed: Vec<String> = found
                .iter()
                .map(|(domain, percent)| format!("{}={percent} %", utilisation_name(*domain)))
                .collect();
            let _ = writeln!(out, "  pstates: {}", listed.join(", "));
        }
        Err(sentence) => {
            let _ = writeln!(out, "  pstates: {sentence}");
        }
    }
    match &readings.usages {
        Ok(found) => {
            let listed: Vec<String> = found
                .iter()
                .map(|(domain, percent)| format!("{}={percent} %", utilisation_name(*domain)))
                .collect();
            let _ = writeln!(out, "  usages: {}", listed.join(", "));
        }
        Err(sentence) => {
            let _ = writeln!(out, "  usages: {sentence}");
        }
    }
    match &readings.memory {
        Ok(memory) => {
            let _ = writeln!(
                out,
                "  memory: dedicated {} available {} free now {} system {} shared {} (bytes)",
                memory.dedicated,
                memory.available_dedicated,
                memory.current_available_dedicated,
                memory.system,
                memory.shared_system
            );
        }
        Err(sentence) => {
            let _ = writeln!(out, "  memory: {sentence}");
        }
    }
    match &readings.power {
        Ok(domains) => {
            let listed: Vec<String> = domains
                .iter()
                .map(|(domain, usage)| format!("domain {domain}={usage}/1000 %"))
                .collect();
            let _ = writeln!(out, "  power topology: [{}]", listed.join(", "));
        }
        Err(sentence) => {
            let _ = writeln!(out, "  power topology: {sentence}");
        }
    }
    match &readings.core_microvolts {
        Ok(microvolts) => {
            let _ = writeln!(out, "  core voltage: {microvolts} uV");
        }
        Err(sentence) => {
            let _ = writeln!(out, "  core voltage: {sentence}");
        }
    }
    match &readings.thermal_sensors {
        Ok((mask, temperatures)) => {
            let listed: Vec<String> = temperatures
                .iter()
                .enumerate()
                .filter(|(_, raw)| **raw != 0)
                .map(|(index, raw)| {
                    format!("[{index}]={raw} ({:.2} degC)", f64::from(*raw) / 256.0)
                })
                .collect();
            let _ = writeln!(
                out,
                "  thermal sensors: mask 0x{mask:08X}, non-zero: {}",
                if listed.is_empty() {
                    "none".to_owned()
                } else {
                    listed.join(", ")
                }
            );
        }
        Err(sentence) => {
            let _ = writeln!(out, "  thermal sensors: {sentence}");
        }
    }
}

/// `NvGpuPublicClockId` in the template.
fn clock_name(id: usize) -> String {
    match id {
        0 => "graphics".to_owned(),
        4 => "memory".to_owned(),
        7 => "processor".to_owned(),
        8 => "video".to_owned(),
        other => format!("clock {other}"),
    }
}

/// `NvUtilizationDomain` in the template.
fn utilisation_name(domain: usize) -> String {
    match domain {
        0 => "core".to_owned(),
        1 => "frame buffer".to_owned(),
        2 => "video engine".to_owned(),
        3 => "bus".to_owned(),
        other => format!("domain {other}"),
    }
}

fn kernel_part(out: &mut String) {
    let _ = writeln!(out, "== kernel statistics (D3DKMT)");
    let interfaces = match d3dkmt::adapters() {
        Ok(found) => found,
        Err(error) => {
            let _ = writeln!(out, "{error}");
            return;
        }
    };
    let mut any = false;
    for interface in interfaces {
        let description = match d3dkmt::describe(&interface) {
            Ok(Some(description)) => description,
            Ok(None) => continue,
            Err(error) => {
                let _ = writeln!(out, "an adapter could not be described: {error}");
                continue;
            }
        };
        if description.vendor_id != Some(NVIDIA) {
            continue;
        }
        any = true;
        let _ = writeln!(out);
        // Vendor and device only: the rest of the instance path is the
        // machine's, and not wanted in a file that leaves it.
        let _ = writeln!(
            out,
            "-- adapter VEN_{:04X} DEV_{:04X}, integrated {}, dedicated {}",
            NVIDIA,
            description.device_id.unwrap_or(0),
            description.integrated,
            description.dedicated
        );
        for (index, engine) in description.engines.iter().enumerate() {
            let _ = writeln!(
                out,
                "engine [{index}] node {}: {:?}",
                engine.node, engine.kind
            );
        }
        let before = d3dkmt::statistics(&interface);
        std::thread::sleep(Duration::from_secs(1));
        let after = d3dkmt::statistics(&interface);
        match (before, after) {
            (Ok(before), Ok(after)) => {
                let _ = writeln!(
                    out,
                    "memory: dedicated used {} shared used {} shared limit {} (bytes)",
                    after.dedicated_used, after.shared_used, after.shared_limit
                );
                for index in 0..after.running.len() {
                    let load = d3dkmt::load(&before, &after, index)
                        .map_or_else(|| "-".to_owned(), |percent| format!("{percent:.1} %"));
                    let _ = writeln!(out, "engine [{index}] load over one second: {load}");
                }
            }
            (Err(error), _) | (_, Err(error)) => {
                let _ = writeln!(out, "statistics: {error}");
            }
        }
    }
    if !any {
        let _ = writeln!(out, "no NVIDIA adapter among the kernel's adapters");
    }
}
