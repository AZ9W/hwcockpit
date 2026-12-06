// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#![expect(
    clippy::print_stdout,
    reason = "a command line tool whose whole job is printing what it saw"
)]
//! What Windows says about each drive for ADR-0166: whether it spins, and
//! whether a hard disk is running - the two questions asked before a drive's
//! health is read, on a handle opened for queries alone.
//!
//! Reads only, and asks no drive anything itself.
//!
//! ```text
//! cargo run -p hwcockpit-hw --example probe-drives
//! ```
//!
//! Run as an administrator to see the drives as the service sees them; the
//! two questions are answered without rights as well.

use hwcockpit_hw::storage;

fn main() {
    let drives = storage::list();
    if drives.is_empty() {
        println!("no drives");
        return;
    }
    for drive in &drives {
        println!(
            "PhysicalDrive{}  {:<40}  bus {:?}  spins {}  hard disk {}  awake {:?}",
            drive.number,
            drive.model,
            drive.bus,
            drive
                .spins
                .map_or_else(|| "unknown".to_owned(), |spins| spins.to_string()),
            drive.hard_disk(),
            storage::awake(drive),
        );
    }
}
