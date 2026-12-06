// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The processor's energy counters over time: the section of
//! `examples/probe-rapl.rs`.
//!
//! # What it does to the machine
//!
//! Reads model specific registers through PawnIO's MSR module, as the
//! service does: the energy unit and each domain's status counter. It writes
//! nothing and moves no fan.
//!
//! # What it says
//!
//! The service offers the cores', the memory's and the platform's power
//! beside the package's only where the counter answers and has counted
//! (`rapl::EnergyCounter::open`), and an absent sensor does not say which of
//! the three reasons it had: no register for the domain on this processor,
//! a register that cannot be read, or one that reads nought. This goes
//! through the same `open` for every domain and names the reason, then
//! reads each counter that opened each tick, in watts since the tick before.

use std::fmt::Write;

use super::Section;
use crate::cpu::Processor;
use crate::pawnio::Library;
use crate::rapl::{Domain, EnergyCounter};

/// The domains, by the names the probe prints.
const DOMAINS: [(Domain, &str); 5] = [
    (Domain::Package, "package"),
    (Domain::Cores, "cores"),
    (Domain::Graphics, "graphics"),
    (Domain::Memory, "memory"),
    (Domain::Platform, "platform"),
];

/// The energy counters' section.
pub struct Energy {
    seconds: Option<u64>,
    counters: Vec<(&'static str, EnergyCounter)>,
    failed: bool,
}

impl std::fmt::Debug for Energy {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.counters.iter().map(|(name, _)| *name).collect();
        formatter
            .debug_struct("Energy")
            .field("counters", &names)
            .finish_non_exhaustive()
    }
}

impl Energy {
    /// The section, for `seconds` seconds where the caller knows them.
    pub fn open(seconds: Option<u64>) -> Self {
        Self {
            seconds,
            counters: Vec::new(),
            failed: false,
        }
    }
}

impl Section for Energy {
    fn head(&mut self, out: &mut dyn Write) {
        let processor = Processor::this_one();
        say!(
            out,
            "processor: {} ({:?}, family {:#x}, model {:#x})",
            processor.brand.trim(),
            processor.vendor,
            processor.family,
            processor.model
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

        for (domain, name) in DOMAINS {
            match EnergyCounter::open(library, &processor, domain) {
                Ok(Some(counter)) => {
                    say!(
                        out,
                        "{name:<9} opened: the register answers and has counted"
                    );
                    self.counters.push((name, counter));
                }
                Ok(None) => say!(
                    out,
                    "{name:<9} not offered: no register for it on this processor, \
                     a unit that reads as nothing, or a counter that reads nought"
                ),
                Err(error) => say!(
                    out,
                    "{name:<9} not offered: the register cannot be read - {error}"
                ),
            }
        }
        if self.counters.is_empty() {
            say!(out, "no counter opened; nothing to read");
            return;
        }

        // The first reading of each sets where the counting starts.
        for (_, counter) in &mut self.counters {
            let _ = counter.read();
        }
        say!(out);
        say!(
            out,
            "watts, once a second{}:",
            self.seconds
                .map_or_else(String::new, |seconds| format!(" for {seconds} s"))
        );
        let header: Vec<String> = self
            .counters
            .iter()
            .map(|(name, _)| format!("{name:>9}"))
            .collect();
        say!(out, "{}", header.join(" "));
    }

    fn tick(&mut self, out: &mut dyn Write, _second: u64) {
        let row: Vec<String> = self
            .counters
            .iter_mut()
            .map(|(_, counter)| match counter.read() {
                Some(watts) => format!("{watts:>9.2}"),
                None => format!("{:>9}", "-"),
            })
            .collect();
        say!(out, "{}", row.join(" "));
    }

    fn tail(&mut self, _out: &mut dyn Write) {}

    fn ticks(&self) -> bool {
        !self.counters.is_empty()
    }

    fn failed(&self) -> bool {
        self.failed
    }
}
