// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#![expect(
    clippy::print_stdout,
    reason = "a command line tool whose whole job is printing what it saw"
)]

//! Reads the telemetry of an Intel Core Ultra processor's out-of-band
//! management services module through the PawnIO module `IntelOOBMSM`:
//! the device's configuration space and extended capabilities, the
//! telemetry's discovery table as the service walks it, and BAR0 raw, twice
//! a second apart, so that a later analysis can find the regions and see what
//! moves.
//!
//! ```text
//! cargo run -p hwcockpit-hw --example probe-oobmsm
//! ```
//!
//! Needs an elevated prompt and PawnIO, and a processor the module loads on -
//! of the machines at hand only the notebook's Core Ultra 7 155H (Meteor
//! Lake). The module is the one the service embeds since ADR-0184
//! (`modules::INTEL_OOBMSM`, release 0.2.11, its digest checked before the
//! driver sees it), or a replacement beside the program as for every
//! embedded module (`Module::resolve`).
//!
//! # What it does to the machine
//!
//! Loads the module under `Global\Access_PCI`. The module's `main` reads
//! 00:0A.0's vendor, command register and BAR0 from configuration space and
//! maps 64 KiB of BAR0 for reading; it writes nothing (`IntelOOBMSM.p`,
//! lines 112-156 and 219-237, release 0.2.11). Then asks the module for the
//! device's identity, reads 00:0A.0's configuration space - each word under
//! `Global\Access_PCI` -, the discovery table, and every word of the mapped
//! BAR0, twice. The module has no write function, and the calls are a
//! closed set of its three reads (`cpu::telemetry`). It moves no fan and
//! sets nothing.
//!
//! BAR0 is memory-mapped. Intel's PMT specification calls the aggregators
//! read-only spaces (document 710389, section 7.1); whether reading the
//! watcher's or the crash log's words has an effect of its own is said by no
//! document at hand. The service reads neither; this probe reads what the
//! module maps, whole.
//!
//! # What it prints
//!
//! Its name, the module's digest, the processor's brand string and CPUID
//! family and model; the device's identity; configuration space as rows of
//! four words, runs of equal rows folded; the extended capabilities, their
//! headers decoded as the PCI Express Base Specification has them, their
//! further words raw, by the names the register document of Meteor Lake
//! gives them (`cpu::telemetry::NAMED`); the discovery table, each entry
//! with its GUID, offset and whether the service reads it; BAR0 as rows,
//! folded likewise; a second later the rows of BAR0 that changed, the
//! changed words marked with `*`. It ends with "nothing was written".
//!
//! # Where it is read
//!
//! In `hwcockpit_hw::probe::telemetry`, the section the detailed hardware
//! report runs as well (`hwcockpitd --diagnose --measure`, ADR-0187): this
//! file parses its arguments and drives it, so that the probe and the
//! report cannot drift apart.

use std::process::ExitCode;

use hwcockpit_hw::probe::telemetry::{Depth, Telemetry};
use hwcockpit_hw::probe::{self, Section};

fn main() -> ExitCode {
    println!("probe-oobmsm");
    // BAR0 twice, a second apart: the head's reading and one tick.
    let mut section = Telemetry::open(Depth::Whole);
    probe::drive(&mut section, 1, None, &mut |text| print!("{text}"));
    if section.failed() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
