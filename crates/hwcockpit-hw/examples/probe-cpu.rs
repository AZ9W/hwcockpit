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

//! Says what HardwareCockpit reads of this machine's processor.
//!
//! ```text
//! cargo run -p hwcockpit-hw --example probe-cpu -- [seconds]
//! ```
//!
//! Needs an elevated prompt and PawnIO.
//!
//! # What it does to the machine
//!
//! Opens the processor as the service does (`CpuReadings::open`) and reads:
//! model specific registers on Intel, the system management network on AMD.
//! It writes nothing and moves no fan. On Intel it also reads the power
//! limits, the power information and the turbo ratios
//! (`CpuReadings::power_facts`) and opens the counters of the time a power
//! limit held the package, the cores and the memory back
//! (`rapl::LimitedTime`) - each read only; a register the processor does not
//! have is said as such. On AMD it sweeps the cores as the service does
//! (`CpuReadings::per_core_sweep`: P-state 0 and the energy unit once, then
//! per core its energy counter, its P-state status and the two read-only
//! counters) and reads the regulator's core and SoC voltage
//! (`CpuReadings::regulator`, three words of the management network) on the
//! models whose words are known (ADR-0183).
//!
//! # Why this exists
//!
//! For a machine on which the service is not installed: what the processor
//! is called, which reading the emergency rule would watch, the limit it
//! would enter at and where that comes from (ADR-0142, ADR-0172), the
//! chiplets or the cores, and those readings once a second; on Intel what
//! the processor states of its power, and how much of each second a power
//! limit held it back; on AMD each core's clock, the voltage it asks for and
//! its power, and the regulator's voltages.
//!
//! # Where it is read
//!
//! In `hwcockpit_hw::probe::processor`, the section the detailed hardware
//! report runs as well (`hwcockpitd --diagnose --measure`, ADR-0187): this
//! file parses its arguments and drives it, so that the probe and the
//! report cannot drift apart.

use std::process::ExitCode;

use hwcockpit_hw::probe::{self, Section, processor::Cpu};

/// How long it reads without an argument.
const DEFAULT_SECONDS: u64 = 10;

fn main() -> ExitCode {
    let seconds = match std::env::args().nth(1) {
        None => DEFAULT_SECONDS,
        Some(text) => match text.parse::<u64>() {
            Ok(seconds) if seconds >= 1 => seconds,
            _ => {
                eprintln!("usage: probe-cpu [seconds, at least 1]");
                return ExitCode::FAILURE;
            }
        },
    };
    let mut section = Cpu::open(Some(seconds));
    probe::drive(&mut section, seconds, None, &mut |text| print!("{text}"));
    if section.failed() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
