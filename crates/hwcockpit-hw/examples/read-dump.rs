// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command line tool whose whole job is printing a report"
)]

//! Turns a saved register dump into readings.
//!
//! For reports that come back from a machine nobody here can reach:
//!
//! ```text
//! cargo run -p hwcockpit-hw --example read-dump -- <report.txt>
//! ```
//!
//! Touches no hardware and needs no elevation - it reads a text file.

use std::process::ExitCode;

use hwcockpit_hw::motherboard::hwm::{AccessScheme, DumpRow, RegisterDump};
use hwcockpit_hw::motherboard::nct;
use hwcockpit_hw::motherboard::superio;
use hwcockpit_hw::sensors::Origin;

fn main() -> ExitCode {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: read-dump <report.txt>");
        return ExitCode::FAILURE;
    };

    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("cannot read {path}: {error}");
            return ExitCode::FAILURE;
        }
    };

    let Some(id) = chip_id(&text) else {
        eprintln!("no chip id in {path} - is this a register dump?");
        return ExitCode::FAILURE;
    };

    if !nct::has_map(superio::winbond_layout_id(id)) {
        eprintln!("chip 0x{id:04X} has no sensor layout implemented yet");
        return ExitCode::FAILURE;
    }

    let dump = RegisterDump {
        chip: format!("chip 0x{id:04X}"),
        id,
        // A dump HardwareCockpit wrote names the chip's own answer, and for
        // an entry with a mask that is not the entry. A NCT6779D answers
        // 0xC562 where its entry is 0xC560, so taking the number of such a
        // dump as both would refuse a dump this crate can read.
        layout_id: superio::winbond_layout_id(id),
        revision: u8::try_from(id & 0xFF).unwrap_or(0),
        base_address: 0,
        scheme: AccessScheme::Banked,
        rows: rows_of(&text),
        note: None,
    };

    let sensors = nct::read(id, &dump);

    println!("Voltages (at the chip pin, before any mainboard divider)");
    for voltage in &sensors.voltages {
        println!("  {:2}  {:6.3} V", voltage.index, voltage.volts);
    }

    println!();
    println!("Temperatures");
    for temperature in &sensors.temperatures {
        let value = temperature
            .celsius
            .map_or_else(|| "     -".to_owned(), |celsius| format!("{celsius:6.1}"));
        let origin = match temperature.origin {
            Origin::Input => "labelled by the chip".to_owned(),
            Origin::FanChannel { follows, .. } => {
                format!("follows {}", follows.unwrap_or("an unnamed source"))
            }
        };
        println!(
            "  {:2}  {:22} {} C   {origin}",
            temperature.index, temperature.name, value
        );
    }

    println!();
    println!("Fans");
    for fan in &sensors.fans {
        let value = fan
            .rpm
            .map_or_else(|| "      -".to_owned(), |rpm| format!("{rpm:5} rpm"));
        println!("  {:2}  {value}", fan.index);
    }

    println!();
    println!("Fan outputs");
    for control in &sensors.controls {
        let duty = control
            .duty_percent
            .map_or_else(|| "    -".to_owned(), |percent| format!("{percent:5.1}"));
        let signal = if control.dc_output { "DC" } else { "PWM" };
        println!(
            "  {:2}  {duty} %   {signal:3}   {}",
            control.index,
            control.mode.name()
        );
    }

    ExitCode::SUCCESS
}

/// Finds the chip id on the dump's `Chip Id:` line.
fn chip_id(text: &str) -> Option<u16> {
    text.lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("Chip Id:")?
                .trim()
                .strip_prefix("0x")
                .map(str::to_owned)
        })
        .and_then(|value| u16::from_str_radix(value.trim(), 16).ok())
}

/// Reads the dump's hex table, row by row.
fn rows_of(text: &str) -> Vec<DumpRow> {
    text.lines()
        .filter_map(|line| {
            let line = line.strip_prefix(' ')?;
            let (address, rest) = line.split_once("  ")?;
            let values: Vec<u8> = rest
                .split_whitespace()
                .filter_map(|byte| u8::from_str_radix(byte, 16).ok())
                .collect();
            if values.len() != 16 || address.len() != 4 {
                return None;
            }
            let mut bytes = [0u8; 16];
            bytes.copy_from_slice(&values);
            Some(DumpRow {
                address: u16::from_str_radix(address, 16).ok()?,
                bytes,
                valid: [true; 16],
            })
        })
        .collect()
}
