// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command line tool whose whole job is printing what it reads"
)]

//! Reads the mainboard chip once a second, the way the service does, and says
//! whether it went on answering.
//!
//! ```text
//! cargo run -p hwcockpit-hw --example watch-board -- [seconds]
//! ```
//!
//! Needs an elevated prompt and PawnIO, like the service.
//!
//! # What it does to the machine
//!
//! Reads. It detects the chips and then calls `LpcIo::read_sensors` - the
//! path the control loop reads with - once a second. No fan register, no
//! control mode and no chip configuration is written, so no fan changes its
//! speed and there is nothing to put back.
//!
//! # What it is for
//!
//! The chip's configuration mode is entered and the ports are set
//! up once per slot, not before every read (`arm_ports` in
//! `motherboard/superio.rs`, which names the module, LibreHardwareMonitor and
//! kernel passages this rests on). That holds only if what the module sets up
//! survives from one call to the next. If it did not, the first cycle would
//! read and the later ones would not - so the summary at the end compares
//! every input with how it answered in the first cycle.
//!
//! Beside each fan speed it names the output the chip pairs with that input,
//! `1100 (out 1)`, where the chip has an output of that number - the
//! candidate the service offers for the output, until an identification
//! confirms what really turns (`paired_output` in `probe/board.rs`).
//!
//! # Where it is read
//!
//! In `hwcockpit_hw::probe::board`, the section the detailed hardware
//! report runs as well (`hwcockpitd --diagnose --measure`, ADR-0187): this
//! file parses its arguments and drives it, so that the probe and the
//! report cannot drift apart.

use std::process::ExitCode;

use hwcockpit_hw::probe::{self, Section, board::Board};

/// How long it watches without an argument.
const DEFAULT_SECONDS: u64 = 60;

fn main() -> ExitCode {
    let seconds = match std::env::args().nth(1) {
        None => DEFAULT_SECONDS,
        Some(text) => match text.parse::<u64>() {
            Ok(seconds) if seconds >= 2 => seconds,
            _ => {
                eprintln!("usage: watch-board [seconds, at least 2]");
                return ExitCode::FAILURE;
            }
        },
    };
    let mut section = Board::open(Some(seconds));
    probe::drive(
        &mut section,
        seconds,
        Some(|cycle| format!("{cycle:3}  ")),
        &mut |text| print!("{text}"),
    );
    if section.failed() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
