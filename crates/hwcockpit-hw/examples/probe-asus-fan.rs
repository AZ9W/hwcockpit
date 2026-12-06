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

//! Asks an ASUS notebook's firmware for its fans' status through the ATK
//! device's status query, once a second, and prints every raw answer, what
//! it decodes to and how long the call took - the probe ADR-0185 asks for
//! before anything ships.
//!
//! ```text
//! cargo build --release -p hwcockpit-hw --example probe-asus-fan --locked
//! target\release\examples\probe-asus-fan.exe [--seconds 180] [--unlisted]
//! ```
//!
//! Needs an elevated prompt: WMI gives the class's instances to an elevated
//! process only. Needs no PawnIO.
//!
//! # What it does to the machine
//!
//! Reads the firmware's SMBIOS table for the board's maker and product and
//! the firmware's version, and looks the model up in the table of models
//! whose firmware tables were read (`acpi::asus::MODELS`; the notebook
//! `S5606MA` alone). On another maker's machine it stops there. On an ASUS
//! model not in the table it stops there as well, unless `--unlisted` is
//! given: on such a firmware nobody has read what the status query does.
//!
//! Then connects to `ROOT\WMI`, describes the class `AsusAtkWmi_WMNB` and
//! lists its instances' names, and calls the status query `DSTS` - the one
//! method this crate can call (`acpi::asus`) - for the fixed device IDs the
//! service would ask (`acpi::asus::asked`), once a second each, for
//! `--seconds` seconds: on a listed model its row's, on the notebook
//! `0x00110013` (the CPU fan), `0x00110014` (the second fan) and
//! `0x00110019` (the fan mode); with `--unlisted` the closed set of three
//! fans, `0x00110013`, `0x00110014` and `0x00110031` (the middle fan). On
//! the notebook's firmware `S5606MA.318` each of its row's branches reads
//! bytes the EC keeps in a memory window and returns them; the firmware
//! stores the ID asked into its field `MBDC`, as for every caller. Nothing
//! is set: no other method of the class is called, and the fans run as the
//! firmware drives them.
//!
//! A call that has not answered within two seconds is left to finish; no
//! second is sent behind it. After three failed calls in a row the probe
//! stops asking.
//!
//! # Load
//!
//! The probe puts no load on the machine. For readings under load, run a
//! load beside it from a second prompt - `probe-load` of this crate with
//! `--no-telemetry`, for one, whose second phase keeps every core busy -
//! and note when it ran.
//!
//! # What it prints
//!
//! Its plan; the maker, product and firmware version and whether the model
//! is listed; the instance; then one line a second, with each ID's raw
//! answer, its decoding and the call's duration; and a summary per ID: the
//! calls, the failures, the durations, the lowest and highest speed, whether
//! bit 19 was ever set, whether the second fan ever turned, the mode words
//! seen. It ends with "nothing was set".
//!
//! # Where it is read
//!
//! In `hwcockpit_hw::probe::notebook_fans`, the section the detailed hardware
//! report runs as well (`hwcockpitd --diagnose --measure`, ADR-0187): this
//! file parses its arguments and drives it, so that the probe and the
//! report cannot drift apart.

use std::process::ExitCode;

use hwcockpit_hw::probe::notebook_fans::NotebookFans;
use hwcockpit_hw::probe::{self, Section};

/// How long a run takes by default: a few minutes.
const DEFAULT_SECONDS: u64 = 180;

/// The longest run.
const MOST_SECONDS: u64 = 3600;

fn main() -> ExitCode {
    let Some((seconds, unlisted)) = arguments() else {
        eprintln!(
            "usage: probe-asus-fan [--seconds N] [--unlisted]   (N from 1 to {MOST_SECONDS})"
        );
        return ExitCode::FAILURE;
    };

    println!("probe-asus-fan");
    println!("No load is put on: run one beside this probe (for example probe-load");
    println!("--no-telemetry) for readings under load.");
    let mut section = NotebookFans::open(Some(seconds), unlisted);
    probe::drive(
        &mut section,
        seconds,
        Some(|second| format!("{second:>5} s")),
        &mut |text| print!("{text}"),
    );
    if section.failed() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// `--seconds N` and `--unlisted`; `None` on anything else.
fn arguments() -> Option<(u64, bool)> {
    let mut seconds = DEFAULT_SECONDS;
    let mut unlisted = false;
    let mut given = std::env::args().skip(1);
    while let Some(argument) = given.next() {
        match argument.as_str() {
            "--seconds" => {
                seconds = given.next()?.parse().ok()?;
                if !(1..=MOST_SECONDS).contains(&seconds) {
                    return None;
                }
            }
            "--unlisted" => unlisted = true,
            _ => return None,
        }
    }
    Some((seconds, unlisted))
}
