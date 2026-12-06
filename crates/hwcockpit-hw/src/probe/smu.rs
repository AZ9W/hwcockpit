// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The power table of an AMD processor's system management unit
//! (ADR-0183): the section of `examples/probe-smu.rs`.
//!
//! # What it does to the machine
//!
//! Through `crate::cpu::smu` alone, the only way into the module `RyzenSMU`
//! HardwareCockpit has, under `Global\Access_PCI` for each call: asks the module
//! its code name (no SMU command), resolves the table once (the SMU's
//! "table version" and "table address" commands), asks the SMU to copy it
//! ("copy the table to memory") and reads it from memory. A copy or a read
//! that fails in the head is tried again a second later, five times at
//! most, and every failure is said with the call that failed: on the Ryzen
//! machine on 2026-10-21 the first run failed once without saying which
//! call it was, and the template tries each reading twice (`RyzenSMU.cs`,
//! `GetPmTable`). Each tick copies and reads once more. Nothing else is
//! sent; the module's free command and register write cannot be called from
//! here or anywhere else. It moves no fan and sets nothing. A table of a
//! version whose size is not known is not copied or read.
//!
//! These are commands to the processor's firmware: in the detailed report
//! the section runs only with its tick, `--firmware`.
//!
//! # What it says
//!
//! The code name CPUID gives and the module's, the version and the address
//! the SMU named, and for a version of known size the raw words two either
//! side of each word the template reads - index, byte offset, bits and the
//! float -, the decoded values where the layout is known, and the speed the
//! firmware names for the memory modules beside the table's memory clock,
//! with the check the service makes of it. Then each tick's values in one
//! line, or the failure with its call.

use std::fmt::Write;
use std::time::Duration;

use super::Section;
use crate::cpu::Processor;
use crate::cpu::smu::{self, CodeName, LAYOUTS, Layout, Quantity, Table};
use crate::pawnio::Library;

/// How many words either side of a word the template reads are said.
const AROUND: usize = 2;

/// How often the head tries a copy and read before it gives up.
const TRIES: u32 = 5;

/// How long the head waits between two tries.
const PAUSE: Duration = Duration::from_secs(1);

/// The SMU's section.
#[derive(Default)]
pub struct Smu {
    table: Option<(CodeName, Table)>,
    /// Ticks read, and failed.
    read: u32,
    refused: u32,
    failed: bool,
}

impl std::fmt::Debug for Smu {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Smu")
            .field("opened", &self.table.is_some())
            .field("read", &self.read)
            .field("refused", &self.refused)
            .finish_non_exhaustive()
    }
}

impl Smu {
    /// The section.
    pub fn open() -> Self {
        Self::default()
    }
}

impl Section for Smu {
    fn head(&mut self, out: &mut dyn Write) {
        let processor = Processor::this_one();
        say!(out, "brand string:   {:?}", processor.brand);
        say!(
            out,
            "identification: {:?}, family {:#x}, model {:#x}, package type {}",
            processor.vendor,
            processor.family,
            processor.model,
            smu::package_type()
        );
        let Some(code_name) = CodeName::of(&processor) else {
            say!(
                out,
                "no table layout is known for this processor - the SMU is not asked"
            );
            return;
        };
        say!(
            out,
            "code name:      {} (the module's number {})",
            code_name.slug(),
            code_name.number()
        );

        let library = match Library::shared() {
            Ok(library) => library,
            Err(error) => {
                say!(
                    out,
                    "PawnIO could not be loaded: {error} - is this prompt elevated?"
                );
                self.failed = true;
                return;
            }
        };
        let mut table = match smu::open(library, code_name, smu::PROBE_PATIENCE) {
            Ok(table) => table,
            Err(error) => {
                say!(out, "the table could not be opened: {error}");
                self.failed = true;
                return;
            }
        };
        say!(out, "module:         {:?}", table.module_source());
        say!(out, "table version:  {:#010x}", table.version());
        say!(out, "table address:  {:#x}", table.address());
        let Some(bytes) = code_name.table_bytes(table.version()) else {
            say!(
                out,
                "table size:     not known for this version - nothing is copied or read"
            );
            return;
        };
        say!(
            out,
            "table size:     {bytes:#x} bytes, as the template knows it"
        );
        let layout = table.layout();
        if let Some(layout) = layout {
            say!(
                out,
                "layout:         known ({} quantities)",
                layout.words.len()
            );
        } else {
            say!(
                out,
                "layout:         not known - the service would read nothing of it"
            );
        }

        self.failed |= !first_reading(out, code_name, &mut table, layout);
        self.table = Some((code_name, table));
    }

    fn tick(&mut self, out: &mut dyn Write, _second: u64) {
        let Some((_, table)) = self.table.as_mut() else {
            return;
        };
        match table.cells(smu::PROBE_PATIENCE) {
            Ok(cells) => {
                self.read = self.read.saturating_add(1);
                let line = match table.layout() {
                    Some(layout) => values(layout, &cells),
                    None => format!(
                        "words 0-7 {}",
                        (0..8)
                            .filter_map(|index| smu::word(&cells, index))
                            .map(|value| format!("{:#010x}", value.to_bits()))
                            .collect::<Vec<_>>()
                            .join(" ")
                    ),
                };
                say!(out, "{line}");
            }
            Err(error) => {
                self.refused = self.refused.saturating_add(1);
                say!(out, "failed: {error}");
            }
        }
    }

    fn tail(&mut self, out: &mut dyn Write) {
        if self.table.is_some() && self.read.saturating_add(self.refused) > 0 {
            say!(
                out,
                "ticks: {} read, {} failed; nothing was set",
                self.read,
                self.refused
            );
        }
    }

    fn ticks(&self) -> bool {
        self.table.is_some()
    }

    fn failed(&self) -> bool {
        self.failed
    }
}

/// The head's copy and read, tried up to [`TRIES`] times a second apart:
/// the raw words around each word a layout of `code_name` reads, the
/// decoded values and the memory clock's check. `false` where every try
/// failed.
fn first_reading(
    out: &mut dyn Write,
    code_name: CodeName,
    table: &mut Table,
    layout: Option<&Layout>,
) -> bool {
    let mut tries = 0;
    let cells = loop {
        tries += 1;
        match table.cells(smu::PROBE_PATIENCE) {
            Ok(cells) => break Some(cells),
            Err(error) => {
                say!(out, "try {tries}:          {error}");
                if tries == TRIES {
                    say!(out, "the table could not be read in {TRIES} tries");
                    break None;
                }
                std::thread::sleep(PAUSE);
            }
        }
    };
    if let Some(cells) = cells {
        say!(out, "read at try:    {tries}");
        say!(out, "cells read:     {}", cells.len());
        say_words(out, code_name, &cells);

        if let Some(layout) = layout {
            let values = smu::decode(layout, &cells);
            say!(out);
            for (quantity, value) in &values {
                match value {
                    Some(value) => say!(out, "{:<14}  {value}", quantity.name()),
                    None => say!(out, "{:<14}  none (nought)", quantity.name()),
                }
            }
            let memory_clock = values
                .iter()
                .find(|(quantity, _)| *quantity == Quantity::MemoryClock)
                .and_then(|(_, value)| *value);
            say_check(out, memory_clock);
        }
        true
    } else {
        false
    }
}

/// A tick's values in one line, each after its quantity's name.
fn values(layout: &Layout, cells: &[u64]) -> String {
    smu::decode(layout, cells)
        .iter()
        .map(|(quantity, value)| {
            format!(
                "{} {}",
                quantity.slug(),
                value.map_or_else(|| "-".to_owned(), |value| format!("{value:.3}"))
            )
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

/// The words around each word the template reads, for every layout of this
/// code name: on an unknown version they show where the same quantities
/// would be if the layout had stayed.
fn say_words(out: &mut dyn Write, code_name: CodeName, cells: &[u64]) {
    let mut indices: Vec<(usize, String)> = Vec::new();
    for known in LAYOUTS
        .iter()
        .filter(|known| known.code_names.contains(&code_name))
    {
        for (quantity, index) in known.words {
            indices.push((
                *index,
                format!("{} in {:#010x}", quantity.slug(), known.version),
            ));
        }
    }
    indices.sort_by_key(|(index, _)| *index);
    say!(out);
    say!(out, "  index  offset  bits        float          word of");
    let mut said = std::collections::BTreeSet::new();
    for (index, label) in &indices {
        for at in index.saturating_sub(AROUND)..=index.saturating_add(AROUND) {
            if !said.insert(at) {
                continue;
            }
            let Some(value) = smu::word(cells, at) else {
                continue;
            };
            let mark = if at == *index { label.as_str() } else { "" };
            say!(
                out,
                "  {at:5}  {:#06x}  {:#010x}  {value:<13}  {mark}",
                at.saturating_mul(4),
                value.to_bits()
            );
        }
    }
}

/// The speed the firmware names for the memory modules beside the table's
/// memory clock, and the check the service makes before it offers anything
/// (ADR-0183, ADR-0154).
fn say_check(out: &mut dyn Write, memory_clock: Option<f32>) {
    say!(out);
    let modules = match crate::memory::firmware::read() {
        Ok(modules) => modules,
        Err(error) => {
            say!(
                out,
                "the firmware's memory devices could not be read: {error}"
            );
            return;
        }
    };
    let fitted: Vec<_> = modules
        .iter()
        .filter(|module| module.bytes.is_some_and(|bytes| bytes > 0))
        .collect();
    for module in &fitted {
        say!(
            out,
            "module {:<16} {:?}, configured {:?} MT/s, rated {:?} MT/s",
            module.place.as_deref().unwrap_or("?"),
            module.kind,
            module.configured,
            module.speed
        );
    }
    let mut speeds: Vec<u32> = fitted
        .iter()
        .filter_map(|module| module.configured)
        .collect();
    speeds.sort_unstable();
    speeds.dedup();
    if let [one] = speeds.as_slice() {
        say!(
            out,
            "memory clock:   {memory_clock:?} MHz in the table, {} MHz expected - {}",
            smu::expected_memory_clock(*one),
            if smu::memory_clock_matches(memory_clock, *one) {
                "the check passes"
            } else {
                "the check fails: the service would offer nothing"
            }
        );
    } else {
        say!(
            out,
            "memory clock:   {memory_clock:?} MHz in the table; the firmware names {speeds:?} - no single speed, the service would offer nothing"
        );
    }
}
