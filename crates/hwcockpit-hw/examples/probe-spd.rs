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

//! Says what the SMBus of this machine holds of the memory modules'
//! temperatures (ADR-0180), and every call it made to find out.
//!
//! ```text
//! cargo run -p hwcockpit-hw --example probe-spd -- [seconds]
//! ```
//!
//! Needs an elevated prompt and PawnIO.
//!
//! # What it does to the machine
//!
//! The same as the service's scan (`memory::spd`): it reads the firmware's
//! SMBIOS table, and only where that names DDR3, DDR4 or DDR5 does it load
//! the controller's PawnIO module (`SmbusI801` on Intel, `SmbusPIIX4` on
//! AMD), take the shared SMBus lock, ask the controller whether the firmware
//! set the SPD write disable (Intel) or which port it has selected (AMD,
//! asked with -1, never moved), and read the identity registers of what
//! answers at 50h-57h and 18h-1Fh. Then it reads each temperature it found
//! once a second. Reads only: there is no write on the bus in
//! `memory::spd` to make, and it moves no fan.
//!
//! # Why this exists
//!
//! No machine at hand has shown a module temperature (ADR-0180).
//! On the test machine this proves the controller, the lock and the scan,
//! and whether its DDR3 sticks carry a sensor. Its output is a register dump
//! of sorts: look it through for anything identifying before it is
//! committed.
//!
//! # Where it is read
//!
//! In `hwcockpit_hw::probe::modules`, the section the detailed hardware
//! report runs as well (`hwcockpitd --diagnose --measure`, ADR-0187): this
//! file parses its arguments and drives it, so that the probe and the
//! report cannot drift apart.

use std::process::ExitCode;

use hwcockpit_hw::probe::{self, Section, modules::Modules};

/// How long it reads without an argument.
const DEFAULT_SECONDS: u64 = 5;

fn main() -> ExitCode {
    let seconds = std::env::args()
        .nth(1)
        .map_or(Ok(DEFAULT_SECONDS), |text| text.parse::<u64>());
    let Ok(seconds) = seconds else {
        eprintln!("usage: probe-spd [seconds]");
        return ExitCode::FAILURE;
    };
    let mut section = Modules::open();
    probe::drive(&mut section, seconds, None, &mut |text| print!("{text}"));
    if section.failed() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
