// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#![expect(
    clippy::print_stdout,
    reason = "a command line tool whose whole job is printing what it saw"
)]

//! Reads the power table of an AMD processor's system management unit once
//! (ADR-0183), and says what was in it.
//!
//! ```text
//! cargo run -p hwcockpit-hw --example probe-smu
//! ```
//!
//! Needs an elevated prompt and PawnIO, and an AMD processor whose code name
//! one of the four known table layouts is for. For the Ryzen machine, to be
//! run there with approval; the record goes into a register dump and
//! `docs/03-hardware/cpu.md`.
//!
//! # What it does to the machine
//!
//! Through `hwcockpit_hw::cpu::smu` alone, the only way into the module
//! `RyzenSMU` HardwareCockpit has, under `Global\Access_PCI` for each call: asks the
//! module its code name (no SMU command), resolves the table once (the SMU's
//! "table version" and "table address" commands), asks the SMU to copy it
//! ("copy the table to memory") and reads it from memory. A copy or a read
//! that fails is tried again a second later, five times at most, and every
//! failure is printed with the call that failed: on the Ryzen machine on
//! 2026-10-21 the first run failed once without saying which call it was,
//! and the template tries each reading twice (`RyzenSMU.cs`, `GetPmTable`).
//! Nothing else is sent; the module's free command and register write
//! cannot be called from here or anywhere else. It moves no fan and sets
//! nothing. A table of a version whose size is not known is not copied or
//! read.
//!
//! # What it prints
//!
//! The code name CPUID gives and the module's, the version and the address
//! the SMU named, and for a version of known size the raw words two either
//! side of each word the template reads - index, byte offset, bits and the
//! float -, the decoded values where the layout is known, and the speed the
//! firmware names for the memory modules beside the table's memory clock,
//! with the check the service makes of it.
//!
//! # Where it is read
//!
//! In `hwcockpit_hw::probe::smu`, the section the detailed hardware
//! report runs as well (`hwcockpitd --diagnose --measure`, ADR-0187): this
//! file parses its arguments and drives it, so that the probe and the
//! report cannot drift apart.

use std::process::ExitCode;

use hwcockpit_hw::probe::{self, Section, smu::Smu};

fn main() -> ExitCode {
    // Once: the head copies and reads the table, and no tick follows.
    let mut section = Smu::open();
    probe::drive(&mut section, 0, None, &mut |text| print!("{text}"));
    if section.failed() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
