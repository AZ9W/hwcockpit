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

//! Writes the firmware's SMBIOS table - the board and the memory - to a file
//! that can stand in `docs/03-hardware/register-dumps/` as a fixture (ADR-0154,
//! ADR-0159).
//!
//! ```text
//! cargo run -p hwcockpit-hw --example capture-smbios -- [file]
//! ```
//!
//! # What it keeps, and what it leaves out
//!
//! The Baseboard (type 2), the Physical Memory Array (type 16), every Memory
//! Device (type 17) and an end-of-table structure (type 127), in the format
//! of the notebook's capture
//! (`docs/03-hardware/register-dumps/smbios-memory-asus-vivobook-s16-s5606ma-2026-10-15.txt`):
//! comment lines, then hex bytes sixteen to a line from the 8-byte header
//! on, the header's length fitted to what is kept. Everything else in the
//! table - the system's serial number and UUID among it - is left out. The
//! board's serial number and asset tag (type 2, offsets 07h and 08h) and
//! each module's (type 17, offsets 18h and 19h) are replaced by "00000000"
//! and "AssetTag", as `README.md` in that directory asks.
//!
//! The offsets are the SMBIOS specification's (DMTF DSP0134), and the
//! template reads the same: `SMBios.cs`, the Baseboard's and the Memory
//! Device's constructors.
//!
//! # What it does to the machine
//!
//! Nothing but asking Windows for the table (`GetSystemFirmwareTable`): no
//! driver, no elevation, nothing written but the file.
//!
//! # Where it is read
//!
//! In `hwcockpit_hw::probe::smbios`, the section the detailed hardware
//! report runs as well (`hwcockpitd --diagnose --measure`, ADR-0187): this
//! file parses its arguments and drives it, so that the probe and the
//! report cannot drift apart.

#[cfg(windows)]
fn main() {
    let (text, board) = match hwcockpit_hw::probe::smbios::read() {
        Ok(read) => read,
        Err(problem) => {
            eprintln!("Die SMBIOS-Tabelle ließ sich nicht lesen: {problem}");
            std::process::exit(1);
        }
    };
    let file = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "smbios-capture.txt".to_owned());
    match std::fs::write(&file, &text) {
        Ok(()) => println!(
            "Geschrieben: {file} ({} Zeilen). Board: {board}",
            text.lines().count()
        ),
        Err(problem) => {
            eprintln!("{file} ließ sich nicht schreiben: {problem}");
            std::process::exit(1);
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Windows only.");
}
