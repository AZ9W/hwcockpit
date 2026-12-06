// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How long it takes to turn a mainboard chip's registers into readings
//! (NF-004).
//!
//! The arithmetic half of a read cycle, without the port accesses: a real
//! register block - the NCT6779D of the ASUS P8Z77-I DELUXE - decoded by the
//! same function the backend calls every cycle. What the overflow checks of
//! ADR-0088 cost on a read is what they cost here; the port accesses around
//! it take the same time either way.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use hwcockpit_hw::motherboard::hwm::{AccessScheme, DumpRow, RegisterDump};
use hwcockpit_hw::motherboard::{nct, superio};

/// The reference dump of the second validation machine.
const NCT6779D: &str = include_str!(
    "../../../docs/03-hardware/register-dumps/nct6779d-asus-p8z77-i-deluxe-2026-09-25.txt"
);

/// The chip id the dump names.
const ID: u16 = 0xC560;

/// Reads the hex table of the dump, as `examples/read-dump.rs` does.
fn rows_of(text: &str) -> Vec<DumpRow> {
    text.lines()
        .filter_map(|line| {
            let line = line.strip_prefix(' ')?;
            let (address, rest) = line.split_once("  ")?;
            let values: Vec<u8> = rest
                .split_whitespace()
                .filter_map(|byte| u8::from_str_radix(byte, 16).ok())
                .collect();
            let bytes: [u8; 16] = values.try_into().ok()?;
            if address.len() != 4 {
                return None;
            }
            Some(DumpRow {
                address: u16::from_str_radix(address, 16).ok()?,
                bytes,
                valid: [true; 16],
            })
        })
        .collect()
}

fn decoding(criterion: &mut Criterion) {
    let dump = RegisterDump {
        chip: "NCT6779D".to_owned(),
        id: ID,
        layout_id: superio::winbond_layout_id(ID),
        revision: u8::try_from(ID & 0xFF).unwrap_or(0),
        base_address: 0,
        scheme: AccessScheme::Banked,
        rows: rows_of(NCT6779D),
        note: None,
    };
    criterion.bench_function("decode an NCT6779D", |bench| {
        bench.iter(|| nct::read(black_box(ID), black_box(&dump)));
    });
}

criterion_group!(decode, decoding);
criterion_main!(decode);
