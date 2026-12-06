// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The memory controller's registers through `IntelMCHBAR` (ADR-0187), raw and -
//! where a public Intel document describes a register - decoded: the section
//! of `examples/probe-mchbar.rs`.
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
//! function, and the calls are a closed set of two reads
//! (`memory::mchbar`). It moves no fan and sets nothing.
//!
//! The ranges are memory-mapped registers. Whether reading one of them has
//! an effect of its own is said by no document at hand - for a reserved
//! word on Ivy Bridge, and for a word between two named registers on Meteor
//! Lake, whose tables were not at hand (`memory::mchbar`, its module
//! comment). That is the risk of running it, and why the detailed report
//! runs this section only with its tick, `--registers`.
//!
//! # What it says
//!
//! The module's digest, the processor's brand string and CPUID family and
//! model; the module's window - base, size, the document - and each range
//! as rows of four words; each tick the rows that changed since the reading
//! before, the changed words marked with `*`; at the end the registers the
//! document names, the first and the last reading and their difference per
//! second, decoded from the last reading where the document describes the
//! fields; and the speed the firmware names for the memory modules, to set
//! beside a clock. It ends with "nothing was written".

use std::fmt::Write;
use std::path::PathBuf;
use std::time::Instant;

use super::Section;
use crate::cpu::Processor;
use crate::memory::mchbar::{self, Generation, Kind, Mchbar};
use crate::modules::MODULE_RELEASE;
use crate::pawnio::Library;

/// Words to a printed row.
const ROW: u32 = 4;

/// Every word of every range, with its offset; `None` where the read
/// failed.
type Words = Vec<(u32, Option<u32>)>;

/// The memory controller's section.
pub struct Controller {
    file: Option<PathBuf>,
    opened: Option<(Mchbar, Generation)>,
    first: Option<(Instant, Words)>,
    last: Option<(Instant, Words)>,
    readings: u32,
    failed: bool,
}

impl std::fmt::Debug for Controller {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Controller")
            .field(
                "generation",
                &self.opened.as_ref().map(|(_, generation)| *generation),
            )
            .field("readings", &self.readings)
            .finish_non_exhaustive()
    }
}

impl Controller {
    /// The section, loading the embedded module - or `file`, where one is
    /// given, held to the embedded module's size and digest.
    pub fn open(file: Option<PathBuf>) -> Self {
        Self {
            file,
            opened: None,
            first: None,
            last: None,
            readings: 0,
            failed: false,
        }
    }
}

impl Section for Controller {
    fn head(&mut self, out: &mut dyn Write) {
        say!(
            out,
            "module:         {} of PawnIO.Modules {MODULE_RELEASE}, SHA-256 {} ({} bytes), embedded",
            mchbar::MODULE.name,
            mchbar::MODULE.expected_sha256(),
            mchbar::MODULE.embedded().len()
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
        let generation = Generation::of(&processor);
        match generation {
            Some(generation) => say!(
                out,
                "generation:     {generation:?}, {}",
                generation.document()
            ),
            None => say!(
                out,
                "generation:     no document at hand for this processor - only the base is read"
            ),
        }
        if let Some(path) = &self.file {
            say!(out, "file:           {}", path.display());
        }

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
        let mchbar = match Mchbar::open(library, generation, self.file.as_deref()) {
            Ok(mchbar) => mchbar,
            Err(error) => {
                say!(out, "the module was not loaded: {error}");
                say!(out, "nothing was written");
                self.failed = true;
                return;
            }
        };
        say!(out, "loaded:         {:?}", mchbar.module_source());
        match mchbar.address() {
            Ok(base) => say!(out, "MCHBAR base:    {base:#x}"),
            Err(error) => say!(out, "MCHBAR base:    not given: {error}"),
        }
        let Some(generation) = generation else {
            say!(out, "nothing was written");
            return;
        };
        say!(
            out,
            "window:         {:#x} bytes, as the module maps it for this generation",
            generation.window()
        );

        let first = read_all(&mchbar, generation);
        say!(out);
        say!(out, "first reading");
        for range in generation.ranges() {
            say!(out);
            say!(
                out,
                "  {:#06x}..{:#06x}  {}",
                range.start,
                range.end,
                range.what
            );
            say_rows(out, &first, range.start, range.end, None);
        }
        let now = Instant::now();
        self.first = Some((now, first.clone()));
        self.last = Some((now, first));
        self.readings = 1;
        self.opened = Some((mchbar, generation));
    }

    fn tick(&mut self, out: &mut dyn Write, _second: u64) {
        let (Some((mchbar, generation)), Some((before_at, before))) = (&self.opened, &self.last)
        else {
            return;
        };
        let now = read_all(mchbar, *generation);
        let at = Instant::now();
        let seconds = at.saturating_duration_since(*before_at).as_secs_f64();
        self.readings = self.readings.saturating_add(1);
        if self.readings == 2 {
            say!(
                out,
                "second reading, {seconds:.3} s later: the rows that changed, the words marked *"
            );
        } else {
            say!(
                out,
                "reading {}, {seconds:.3} s after the one before: the rows that changed, the words marked *",
                self.readings
            );
        }
        let mut changed = 0usize;
        for range in generation.ranges() {
            changed =
                changed.saturating_add(say_rows(out, &now, range.start, range.end, Some(before)));
        }
        if changed == 0 {
            say!(out, "  none");
        }
        self.last = Some((at, now));
    }

    fn tail(&mut self, out: &mut dyn Write) {
        let Some((_, generation)) = &self.opened else {
            return;
        };
        if let (Some((first_at, first)), Some((last_at, last))) = (&self.first, &self.last) {
            let seconds = last_at.saturating_duration_since(*first_at).as_secs_f64();
            say_decoded(out, *generation, first, last, seconds);
        }
        say_firmware(out);
        say!(out);
        say!(out, "nothing was written");
    }

    fn ticks(&self) -> bool {
        self.opened.is_some()
    }

    fn failed(&self) -> bool {
        self.failed
    }
}

/// The registers the document names, with the first and the last reading
/// and the difference of the two as a count per second - a register that
/// counts shows itself by it -, decoded where the document describes its
/// fields.
fn say_decoded(
    out: &mut dyn Write,
    generation: Generation,
    first: &[(u32, Option<u32>)],
    last: &[(u32, Option<u32>)],
    seconds: f64,
) {
    say!(out);
    say!(out, "registers, from {}", generation.document());
    say!(
        out,
        "  offset  name                         section     first      last       per second"
    );
    for register in generation.registers() {
        let before = word(first, register.offset);
        let now = word(last, register.offset);
        let shown = |value: Option<u32>| {
            value.map_or_else(|| "not read".to_owned(), |value| format!("{value:#010x}"))
        };
        let rate = match (before, now) {
            (Some(before), Some(now)) if seconds > 0.0 => {
                format!("{:.0}", f64::from(now.wrapping_sub(before)) / seconds)
            }
            _ => "-".to_owned(),
        };
        let meaning = match (register.kind, now) {
            (Kind::Fields(decode), Some(value)) => decode(value),
            (Kind::Fields(_), None) => "not read".to_owned(),
            (Kind::Named, _) => "not decoded: its fields were not at hand".to_owned(),
        };
        say!(
            out,
            "  {:#07x} {:<28} {:<11} {} {} {rate:>10}  {meaning}",
            register.offset,
            register.name,
            register.section,
            shown(before),
            shown(now)
        );
    }
    say!(out, "  every other word: not decoded");
}

/// Every word of every range, with its offset; `None` where the read
/// failed.
fn read_all(mchbar: &Mchbar, generation: Generation) -> Words {
    let mut words = Vec::new();
    for range in generation.ranges() {
        for offset in (range.start..range.end).step_by(4) {
            words.push((offset, mchbar.read(offset).ok()));
        }
    }
    words
}

/// The word read at `offset`.
fn word(words: &[(u32, Option<u32>)], offset: u32) -> Option<u32> {
    words
        .iter()
        .find(|(at, _)| *at == offset)
        .and_then(|(_, value)| *value)
}

/// Says `start..end` as rows of [`ROW`] words; against `before`, only the
/// rows that differ, the words that changed marked. Returns the rows said.
fn say_rows(
    out: &mut dyn Write,
    words: &[(u32, Option<u32>)],
    start: u32,
    end: u32,
    before: Option<&[(u32, Option<u32>)]>,
) -> usize {
    let mut said = 0usize;
    let mut row = start;
    while row < end {
        let mut line = format!("  {row:#06x}:");
        let mut differs = false;
        for offset in (row..row.saturating_add(ROW * 4).min(end)).step_by(4) {
            let now = word(words, offset);
            let changed = before.is_some_and(|before| word(before, offset) != now);
            differs |= changed;
            match now {
                Some(value) => {
                    let _ = write!(line, " {value:08x}");
                }
                None => line.push_str(" ????????"),
            }
            line.push(if changed { '*' } else { ' ' });
        }
        if before.is_none() || differs {
            say!(out, "{line}");
            said = said.saturating_add(1);
        }
        row = row.saturating_add(ROW * 4);
    }
    said
}

/// The speed the firmware names for each fitted memory module, to set
/// beside a decoded clock.
fn say_firmware(out: &mut dyn Write) {
    say!(out);
    match crate::memory::firmware::read() {
        Ok(modules) => {
            for module in modules
                .iter()
                .filter(|module| module.bytes.is_some_and(|bytes| bytes > 0))
            {
                say!(
                    out,
                    "firmware: module {:<16} {:?}, configured {:?} MT/s, rated {:?} MT/s",
                    module.place.as_deref().unwrap_or("?"),
                    module.kind,
                    module.configured,
                    module.speed
                );
            }
        }
        Err(error) => say!(
            out,
            "firmware: the memory devices could not be read: {error}"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows of four, an unread word as question marks; against a reading
    /// before, only the row that changed, its changed word marked.
    #[test]
    fn rows_are_said_whole_and_then_by_what_changed() {
        let first: Words = (0..8u32).map(|index| (index * 4, Some(index))).collect();
        let mut text = String::new();
        assert_eq!(say_rows(&mut text, &first, 0, 32, None), 2);
        assert_eq!(
            text,
            "  0x0000: 00000000  00000001  00000002  00000003 \n  0x0010: 00000004  00000005  00000006  00000007 \n"
        );
        let mut second = first.clone();
        second[5].1 = Some(0xFF);
        second[6].1 = None;
        let mut text = String::new();
        assert_eq!(say_rows(&mut text, &second, 0, 32, Some(&first)), 1);
        assert_eq!(text, "  0x0010: 00000004  000000ff* ????????* 00000007 \n");
    }
}
