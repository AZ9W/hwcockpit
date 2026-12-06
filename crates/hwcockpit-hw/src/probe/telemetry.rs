// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The telemetry of an Intel Core Ultra processor's out-of-band management
//! services module through the PawnIO module `IntelOOBMSM` (ADR-0184): the
//! section of `examples/probe-oobmsm.rs`.
//!
//! # What it does to the machine
//!
//! Loads the module under `Global\Access_PCI`. The module's `main` reads
//! 00:0A.0's vendor, command register and BAR0 from configuration space and
//! maps 64 KiB of BAR0 for reading; it writes nothing (`IntelOOBMSM.p`,
//! lines 112-156 and 219-237, release 0.2.11). Then asks the module for the
//! device's identity, reads 00:0A.0's extended capabilities - each word
//! under `Global\Access_PCI` - and the discovery table. The module has no
//! write function, and the calls are a closed set of its three reads
//! (`cpu::telemetry`). It moves no fan and sets nothing.
//!
//! # Two depths
//!
//! - **[`Depth::Whole`]**, the probe's: configuration space whole, and every
//!   word of the mapped BAR0, first whole, then each tick the rows that
//!   changed. BAR0 is memory-mapped: Intel's PMT specification calls the
//!   aggregators read-only spaces (document 710389, section 7.1); whether
//!   reading the watcher's or the crash log's words has an effect of its
//!   own is said by no document at hand. The service reads neither.
//! - **[`Depth::Samples`]**, the detailed report's: no raw configuration
//!   space and no BAR0 dump - a region may carry what identifies the part
//!   (ADR-0184, "The notebook's run"), and a report is sent - but each tick
//!   the samples the service reads, through its own sampler
//!   (`telemetry::Sampler`), each with its raw value beside its reading,
//!   and the heartbeat's count.

use std::fmt::Write;
use std::time::Instant;

use super::Section;
use crate::cpu::Processor;
use crate::cpu::telemetry::discovery::Found;
use crate::cpu::telemetry::table::Sample;
use crate::cpu::telemetry::{
    self, Capability, DESIGNATED_VENDOR_SPECIFIC, Device, LAST_CONFIG_OFFSET, Sampler,
    VENDOR_SPECIFIC, VendorHeader,
};
use crate::pawnio::Library;
use crate::rapl::{Domain, EnergyCounter};

/// Words to a printed row.
const ROW: usize = 4;

/// How much the section reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    /// Configuration space and BAR0 whole, raw: the probe's.
    Whole,
    /// The samples the service reads, raw and as readings: the report's.
    Samples,
}

/// The telemetry's section.
pub struct Telemetry {
    depth: Depth,
    device: Option<Device>,
    /// The last reading of BAR0, with when it was made ([`Depth::Whole`]).
    bar: Option<(Instant, Vec<Option<u32>>)>,
    /// One sampler per pair of regions read ([`Depth::Samples`]).
    samplers: Vec<Sampler>,
    failed: bool,
}

impl std::fmt::Debug for Telemetry {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Telemetry")
            .field("depth", &self.depth)
            .field("device", &self.device)
            .field("samplers", &self.samplers.len())
            .finish_non_exhaustive()
    }
}

impl Telemetry {
    /// The section, reading to `depth`.
    pub fn open(depth: Depth) -> Self {
        Self {
            depth,
            device: None,
            bar: None,
            samplers: Vec::new(),
            failed: false,
        }
    }
}

impl Section for Telemetry {
    fn head(&mut self, out: &mut dyn Write) {
        say!(
            out,
            "module:         {} of PawnIO.Modules {}, SHA-256 {} ({} bytes), embedded",
            telemetry::MODULE.name,
            crate::modules::MODULE_RELEASE,
            telemetry::MODULE.expected_sha256(),
            telemetry::MODULE.embedded().len()
        );
        let processor = Processor::this_one();
        say!(out, "brand string:   {:?}", processor.brand);
        say!(
            out,
            "identification: {:?}, family {:#x}, model {:#x}",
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
        let device = match telemetry::open(library) {
            Ok(device) => device,
            Err(error) => {
                say!(out, "the module was not loaded: {error}");
                say!(out, "nothing was written");
                self.failed = true;
                return;
            }
        };
        say!(out, "loaded:         {:?}", device.module_source());
        let identity = device.identity();
        say!(
            out,
            "device:         {:04x}:{:04x} at {:02x}:{:02x}.{:x}",
            identity.vendor,
            identity.device,
            identity.place.0,
            identity.place.1,
            identity.place.2
        );
        say!(
            out,
            "BAR0:           {:#x}, {:#x} bytes mapped",
            identity.bar,
            identity.mapped
        );

        if self.depth == Depth::Whole {
            let config: Vec<Option<u32>> = (0..=LAST_CONFIG_OFFSET)
                .step_by(4)
                .map(|offset| device.config(offset).ok())
                .collect();
            say!(out);
            say!(out, "configuration space of 00:0a.0");
            say_rows(out, &config, None);
        }

        say!(out);
        say_capabilities(out, &device);
        say!(out);
        let found = say_discovery(out, &device);

        match self.depth {
            Depth::Whole => {
                let first = read_bar(&device);
                say!(out);
                say!(out, "BAR0, first reading");
                say_rows(out, &first, None);
                self.bar = Some((Instant::now(), first));
            }
            Depth::Samples => {
                let package_unit = EnergyCounter::open(library, &processor, Domain::Package)
                    .ok()
                    .flatten()
                    .map(|counter| counter.joules_per_count());
                self.samplers = samplers(out, &device, found, package_unit);
            }
        }
        self.device = Some(device);
    }

    fn tick(&mut self, out: &mut dyn Write, _second: u64) {
        let Some(device) = &self.device else {
            return;
        };
        match self.depth {
            Depth::Whole => {
                let Some((before_at, before)) = &self.bar else {
                    return;
                };
                let now = read_bar(device);
                let at = Instant::now();
                let seconds = at.saturating_duration_since(*before_at).as_secs_f64();
                say!(
                    out,
                    "BAR0, reading {seconds:.3} s after the one before: the rows that changed, the words marked *"
                );
                if say_rows(out, &now, Some(before)) == 0 {
                    say!(out, "  none");
                }
                self.bar = Some((at, now));
            }
            Depth::Samples => {
                for sampler in &mut self.samplers {
                    let pair = sampler.found();
                    let crystal = pair
                        .family
                        .fixed
                        .samples
                        .first()
                        .and_then(|sample| raw(device, pair.fixed, *sample));
                    let readings = sampler.read(device, Instant::now());
                    let mut line = format!(
                        "{} XTAL {}",
                        pair.family.slug,
                        crystal.map_or_else(|| "-".to_owned(), |raw| raw.to_string())
                    );
                    for sample in pair.family.normal.samples {
                        let value = readings
                            .iter()
                            .find(|(quantity, _)| *quantity == sample.quantity)
                            .and_then(|(_, value)| *value);
                        let _ = write!(
                            line,
                            " | {} {} -> {}",
                            sample.quantity.slug(),
                            raw(device, pair.normal, *sample)
                                .map_or_else(|| "-".to_owned(), |raw| format!("{raw:#x}")),
                            value.map_or_else(|| "-".to_owned(), |value| format!("{value:.3}"))
                        );
                    }
                    say!(out, "{line}");
                }
            }
        }
    }

    fn tail(&mut self, out: &mut dyn Write) {
        if self.device.is_some() {
            say!(out);
            say!(out, "nothing was written");
        }
    }

    fn ticks(&self) -> bool {
        self.device.is_some() && (self.bar.is_some() || !self.samplers.is_empty())
    }

    fn failed(&self) -> bool {
        self.failed
    }
}

/// A sampler of every sample of each pair read, as the service's own
/// sampler reads them; the package's energy in the MSR's unit
/// `package_unit` (ADR-0184).
fn samplers(
    out: &mut dyn Write,
    device: &Device,
    found: Vec<Found>,
    package_unit: Option<f64>,
) -> Vec<Sampler> {
    say!(out);
    if found.is_empty() {
        say!(out, "no pair of regions the table describes is read");
    }
    found
        .into_iter()
        .map(|pair| {
            let wanted: Vec<_> = pair
                .family
                .normal
                .samples
                .iter()
                .map(|sample| sample.quantity)
                .collect();
            let mut sampler = Sampler::new(pair, &wanted, package_unit);
            // The first pass sets where the counters and the heartbeat
            // start: it gives no reading.
            let _ = sampler.read(device, Instant::now());
            say!(
                out,
                "each tick, {}: the heartbeat's count, then each sample as raw -> reading",
                pair.family.slug
            );
            sampler
        })
        .collect()
}

/// A sample's bits out of its 64-bit container in the region at `region`:
/// high, low, high again, and the low word once more where the high one
/// moved in between, as the sampler reads a counter.
fn raw(device: &Device, region: u32, sample: Sample) -> Option<u64> {
    let at = region.checked_add(u32::from(sample.offset))?;
    let high_at = at.checked_add(4)?;
    let high = device.bar(high_at).ok()?;
    let mut low = device.bar(at).ok()?;
    let again = device.bar(high_at).ok()?;
    if again != high {
        low = device.bar(at).ok()?;
    }
    Some(sample.bits(u64::from(low) | (u64::from(again) << 32)))
}

/// Every word of the mapped BAR0.
fn read_bar(device: &Device) -> Vec<Option<u32>> {
    let words = usize::try_from(device.identity().mapped / 4).unwrap_or(0);
    (0..words)
        .map(|index| {
            u32::try_from(index)
                .ok()
                .and_then(|index| device.bar(index.saturating_mul(4)).ok())
        })
        .collect()
}

/// The extended capabilities, each header decoded and its further words
/// raw, as far as its length reaches.
fn say_capabilities(out: &mut dyn Write, device: &Device) {
    say!(
        out,
        "extended capabilities (PCI Express Base Specification)"
    );
    let chain = match telemetry::capabilities(|offset| device.config(offset)) {
        Ok(chain) => chain,
        Err(error) => {
            say!(out, "  not read: {error}");
            return;
        }
    };
    if chain.is_empty() {
        say!(out, "  none");
    }
    for capability in chain {
        say_capability(out, device, capability);
    }
}

fn say_capability(out: &mut dyn Write, device: &Device, capability: Capability) {
    say!(
        out,
        "  {:#05x}: {} ID {:#06x} {}, version {}, next {:#05x}",
        capability.at,
        telemetry::named(capability.at).unwrap_or(""),
        capability.id,
        capability.name().unwrap_or("(not decoded)"),
        capability.version,
        capability.next
    );
    if capability.id != VENDOR_SPECIFIC && capability.id != DESIGNATED_VENDOR_SPECIFIC {
        return;
    }
    let Ok(word) = device.config(capability.at.saturating_add(4)) else {
        say!(out, "         vendor-specific header not read");
        return;
    };
    let header = VendorHeader::decode(word);
    if capability.id == VENDOR_SPECIFIC {
        say!(
            out,
            "         VSEC ID {:#06x}, revision {}, length {:#x} bytes",
            header.id,
            header.revision,
            header.length
        );
    } else {
        let second = device.config(capability.at.saturating_add(8)).map_or_else(
            |_| "not read".to_owned(),
            |word| format!("{:#06x}", word & 0xFFFF),
        );
        say!(
            out,
            "         DVSEC vendor {:#06x}, revision {}, length {:#x} bytes, DVSEC ID {second}",
            header.id,
            header.revision,
            header.length
        );
    }
    let headers: u16 = if capability.id == VENDOR_SPECIFIC {
        8
    } else {
        12
    };
    let mut offset = capability.at.saturating_add(headers);
    let end = capability
        .at
        .saturating_add(header.length)
        .min(LAST_CONFIG_OFFSET.saturating_add(4));
    while offset < end {
        match device.config(offset) {
            Ok(word) => say!(
                out,
                "         {offset:#05x}: {word:08x}  {} (not decoded)",
                telemetry::named(offset).unwrap_or("")
            ),
            Err(error) => say!(out, "         {offset:#05x}: not read: {error}"),
        }
        offset = offset.saturating_add(4);
    }
}

/// The telemetry's discovery table, walked as the service walks it
/// (`cpu::telemetry::discovery`): each entry's GUID, where its region lies,
/// and whether the service reads it, or why not. Gives the pairs read.
fn say_discovery(out: &mut dyn Write, device: &Device) -> Vec<Found> {
    say!(
        out,
        "telemetry discovery (Intel PMT specification, document 710389)"
    );
    let found = match device.discover() {
        Ok(found) => found,
        Err(error) => {
            say!(out, "  not read: {error}");
            return Vec::new();
        }
    };
    if let Some(dvsec) = found.dvsec {
        say!(
            out,
            "  DVSEC at {:#05x}: {} entries of {} DWORDs at BAR{} {:#06x}",
            dvsec.at,
            dvsec.entries,
            dvsec.entry_dwords,
            dvsec.bar,
            dvsec.offset
        );
    }
    if let Some(problem) = found.problem {
        say!(out, "  not walked: {problem}");
    }
    for region in &found.regions {
        let entry = region.entry;
        let verdict = match region.not_read {
            None => "read".to_owned(),
            Some(why) => format!("not read: {}", why.code()),
        };
        say!(
            out,
            "  GUID {:#010x} at BAR{} {:#07x}, access type {}, type {}, records {} - {} ({})",
            entry.guid,
            entry.bar,
            entry.offset,
            entry.access,
            entry.kind,
            entry.records,
            region
                .layout
                .map_or("not in the table", |layout| layout.file),
            verdict
        );
    }
    found.found()
}

/// Says `words` as rows of [`ROW`], each row's first offset before it;
/// alone, runs of rows equal to the one before folded into one line `*`;
/// against `before`, only the rows that differ, the changed words marked.
/// Returns the rows said.
fn say_rows(out: &mut dyn Write, words: &[Option<u32>], before: Option<&[Option<u32>]>) -> usize {
    let mut said = 0usize;
    let mut folded = false;
    let mut previous: Option<&[Option<u32>]> = None;
    for (index, row) in words.chunks(ROW).enumerate() {
        let start = index.saturating_mul(ROW);
        let mut line = format!("  {:#06x}:", start.saturating_mul(4));
        let mut differs = false;
        for (column, now) in row.iter().enumerate() {
            let earlier = before.and_then(|before| before.get(start.saturating_add(column)));
            let changed = earlier.is_some_and(|earlier| earlier != now);
            differs |= changed;
            match now {
                Some(value) => {
                    let _ = write!(line, " {value:08x}");
                }
                None => line.push_str(" ????????"),
            }
            line.push(if changed { '*' } else { ' ' });
        }
        if before.is_some() {
            if differs {
                say!(out, "{line}");
                said = said.saturating_add(1);
            }
            continue;
        }
        if previous == Some(row) {
            if !folded {
                say!(out, "  *");
                folded = true;
            }
        } else {
            say!(out, "{line}");
            said = said.saturating_add(1);
            folded = false;
        }
        previous = Some(row);
    }
    if folded {
        say!(out, "  {:#06x}: end", words.len().saturating_mul(4));
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Equal rows fold into one `*`, and the end is said after them.
    #[test]
    fn equal_rows_fold() {
        let words = vec![Some(0u32); 12];
        let mut text = String::new();
        assert_eq!(say_rows(&mut text, &words, None), 1);
        assert_eq!(
            text,
            "  0x0000: 00000000  00000000  00000000  00000000 \n  *\n  0x0030: end\n"
        );
    }
}
