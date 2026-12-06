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

//! Says which of the processor's energy counters answer, and what they count.
//!
//! ```text
//! cargo run -p hwcockpit-hw --example probe-rapl -- [seconds]
//! ```
//!
//! Needs an elevated prompt and PawnIO.
//!
//! # What it does to the machine
//!
//! Reads model specific registers through PawnIO's MSR module, as the
//! service does: the energy unit and each domain's status counter. It writes
//! nothing and moves no fan.
//!
//! # Why this exists
//!
//! The service offers the cores', the memory's and the platform's power
//! beside the package's only where the counter answers and has counted
//! (`rapl::EnergyCounter::open`), and an absent sensor does not say which of
//! the three reasons it had: no register for the domain on this processor,
//! a register that cannot be read, or one that reads nought. This goes
//! through the same `open` for every domain and names the reason, then
//! reads each counter that opened once a second.
//!
//! # Where it is read
//!
//! In `hwcockpit_hw::probe::energy`, the section the detailed hardware
//! report runs as well (`hwcockpitd --diagnose --measure`, ADR-0187): this
//! file parses its arguments and drives it, so that the probe and the
//! report cannot drift apart.

use std::process::ExitCode;

use hwcockpit_hw::probe::{self, Section, energy::Energy};

/// How long it reads without an argument.
const DEFAULT_SECONDS: u64 = 10;

fn main() -> ExitCode {
    let seconds = match std::env::args().nth(1) {
        None => DEFAULT_SECONDS,
        Some(text) => match text.parse::<u64>() {
            Ok(seconds) if seconds >= 2 => seconds,
            _ => {
                eprintln!("usage: probe-rapl [seconds, at least 2]");
                return ExitCode::FAILURE;
            }
        },
    };
    let mut section = Energy::open(Some(seconds));
    probe::drive(&mut section, seconds, None, &mut |text| print!("{text}"));
    if section.failed() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
