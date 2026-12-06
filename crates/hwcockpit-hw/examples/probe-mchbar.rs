// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#![expect(
    clippy::print_stdout,
    reason = "a command line tool whose whole job is printing what it saw"
)]

//! Reads the memory controller's registers through the PawnIO module
//! `IntelMCHBAR`, twice a second apart, and prints them raw and - where a
//! public Intel document describes a register - decoded.
//!
//! ```text
//! cargo run -p hwcockpit-hw --example probe-mchbar -- [path to IntelMCHBAR.bin]
//! ```
//!
//! Needs an elevated prompt and PawnIO. The module is embedded since
//! ADR-0187 (`modules::INTEL_MCHBAR`, release 0.2.11, its digest checked
//! before the driver sees it), or a replacement beside the program as for
//! every embedded module (`Module::resolve`). A file given on the command
//! line is loaded in its place only where its size and SHA-256 are the
//! embedded module's; any other is refused before the driver sees it. Not
//! used by the running service: the detailed hardware report reads it with
//! its tick `--registers`.
//!
//! # What it does to the machine
//!
//! Loads the module under `Global\Access_PCI`. The module's `main` reads
//! three words of 00:00.0's configuration space - its vendor and MCHBAR's
//! base register at 48h and 4Ch - and maps the window for reading; it
//! writes nothing (`IntelMCHBAR.p`, lines 178-215 and 273-292, release
//! 0.2.11). Then asks the module for the window's base and reads four bytes
//! at a time from the ranges the generation's document gives - on the test
//! machine (Ivy Bridge) and the notebook (Meteor Lake), nowhere else: on any
//! other processor nothing past the base is read. The module has no write
//! function, and the probe's calls are a closed set of two reads
//! (`memory::mchbar`). It moves no fan and sets nothing.
//!
//! The ranges are memory-mapped registers. Whether reading one of them has
//! an effect of its own is said by no document at hand - for a reserved
//! word on Ivy Bridge, and for a word between two named registers on Meteor
//! Lake, whose tables were not at hand (`memory::mchbar`, its module
//! comment). That is the risk of running it.
//!
//! # What it prints
//!
//! Its name, the module's digest, the processor's brand string and CPUID
//! family and model; the module's window - base, size, the document - and
//! each range as rows of four words; a second later, the rows that changed,
//! the changed words marked with `*`; the registers the document names,
//! both readings and their difference per second, decoded from the second
//! reading where the document describes the fields; and the speed the
//! firmware names for the memory modules, to set beside a clock. It ends
//! with "nothing was written".
//!
//! # Where it is read
//!
//! In `hwcockpit_hw::probe::controller`, the section the detailed hardware
//! report runs as well (`hwcockpitd --diagnose --measure`, ADR-0187): this
//! file parses its arguments and drives it, so that the probe and the
//! report cannot drift apart.

use std::path::PathBuf;
use std::process::ExitCode;

use hwcockpit_hw::probe::{self, Section, controller::Controller};

fn main() -> ExitCode {
    println!("probe-mchbar");
    let file = std::env::args_os().nth(1).map(PathBuf::from);
    // Twice, a second apart: the head's reading and one tick.
    let mut section = Controller::open(file);
    probe::drive(&mut section, 1, None, &mut |text| print!("{text}"));
    if section.failed() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
