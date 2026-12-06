// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#![expect(
    clippy::print_stdout,
    reason = "a command line tool whose whole job is printing a table"
)]

//! Prints the mainboard chips' table of the compatibility list (ADR-0290).
//!
//! ```text
//! cargo run -p hwcockpit-hw --example compatibility-table
//! ```
//!
//! The table is made from the levels of the register families
//! (`hwcockpit_hw::motherboard::superio::LEVELS`);
//! `scripts/generate-compatibility.ps1` writes it into
//! `docs/user-guide/compatibility.md`. Touches no hardware and needs no
//! elevation.

fn main() {
    print!(
        "{}",
        hwcockpit_hw::motherboard::superio::compatibility_table()
    );
}
