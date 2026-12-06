// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The probes as sections of a run over time (ADR-0187).
//!
//! Each file here is one section of the detailed hardware report
//! (`hwcockpitd --diagnose --measure`) and the whole logic of one probe in
//! `examples/`: the example opens its section and drives it with [`drive`],
//! the report's run gives every section a thread of its own and asks it
//! once a second. One code path for both, so that a probe and the report
//! cannot drift apart.
//!
//! | Section | Probe |
//! |---|---|
//! | [`processor`] | `probe-cpu` |
//! | [`energy`] | `probe-rapl` |
//! | [`board`] | `watch-board` |
//! | [`modules`] | `probe-spd` |
//! | [`smu`] | `probe-smu` |
//! | [`controller`] | `probe-mchbar` |
//! | [`telemetry`] | `probe-oobmsm` |
//! | [`notebook_fans`] | `probe-asus-fan` |
//! | [`smbios`] | `capture-smbios` |
//! | [`load`] | `probe-load`: the load generator, and its comparison of scales |
//!
//! # The shape
//!
//! - **`open(..)`** takes the section's arguments and touches nothing.
//! - **[`Section::head`]** opens what the section reads and says what it
//!   found - the part of a probe before its loop.
//! - **[`Section::tick`]** reads once, about once a second - one pass of the
//!   loop. A section with nothing to read over time says so through
//!   [`Section::ticks`] and is not asked.
//! - **[`Section::tail`]** says what the run came to - the summary after the
//!   loop.
//!
//! Everything is text written into a [`std::fmt::Write`]; nothing here
//! prints. A section that fails says so in its text: none of them stops
//! another.
//!
//! # What no section does
//!
//! Write a fan output, touch a write path, calibrate or prove anything. Every
//! read goes through the same closed call sets the service reads with
//! (`cpu::calls`, `cpu::smu`, `cpu::telemetry`, `memory::spd`,
//! `memory::mchbar`, `acpi::asus`); nothing here names a module function.

use std::fmt::Write;
use std::time::{Duration, Instant};

/// One line into a section's text; the result is not looked at - a
/// `String` takes every line.
macro_rules! say {
    ($out:expr) => {{
        let _ = writeln!($out);
    }};
    ($out:expr, $($argument:tt)*) => {{
        let _ = writeln!($out, $($argument)*);
    }};
}

pub mod board;
pub mod controller;
pub mod energy;
pub mod load;
pub mod modules;
pub mod notebook_fans;
pub mod processor;
pub mod smbios;
pub mod smu;
pub mod telemetry;

/// One section of a run over time.
pub trait Section {
    /// Opens what the section reads and says what it found.
    fn head(&mut self, out: &mut dyn Write);

    /// One reading, `second` seconds after the run's start.
    fn tick(&mut self, out: &mut dyn Write, second: u64);

    /// What the run came to, after the last tick.
    fn tail(&mut self, out: &mut dyn Write);

    /// Whether a tick has anything to read: `false` where the head found
    /// nothing, or the section reads once only.
    fn ticks(&self) -> bool {
        true
    }

    /// Whether the section ended in a way its probe ended with a failure:
    /// the example's exit code. The report says it in the text alone.
    fn failed(&self) -> bool {
        false
    }
}

/// Drives `section` for a probe: the head, then a tick a second for
/// `seconds` seconds - the first a second after the head - while it has
/// something to read, then the tail. Each part's text goes to `emit` as
/// soon as it is written; `stamp`, where given, goes in front of each tick's
/// first line.
pub fn drive(
    section: &mut dyn Section,
    seconds: u64,
    stamp: Option<fn(u64) -> String>,
    emit: &mut dyn FnMut(&str),
) {
    paced(section, seconds, stamp, emit, Duration::from_secs(1));
}

/// [`drive`], a tick every `pace`.
fn paced(
    section: &mut dyn Section,
    seconds: u64,
    stamp: Option<fn(u64) -> String>,
    emit: &mut dyn FnMut(&str),
    pace: Duration,
) {
    let mut text = String::new();
    section.head(&mut text);
    emit(&text);
    let start = Instant::now();
    for second in 1..=seconds {
        if !section.ticks() {
            break;
        }
        let due = start + pace.saturating_mul(u32::try_from(second).unwrap_or(u32::MAX));
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        text.clear();
        if let Some(stamp) = stamp {
            text.push_str(&stamp(second));
        }
        section.tick(&mut text, second);
        emit(&text);
    }
    text.clear();
    section.tail(&mut text);
    emit(&text);
}

/// Readings in one line, a dash where there is none.
pub(crate) fn list(values: &[Option<f32>]) -> String {
    let parts: Vec<String> = values
        .iter()
        .map(|value| value.map_or_else(|| "-".to_owned(), |value| format!("{value:.1}")))
        .collect();
    format!("[{}]", parts.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A section that counts what it was asked, and stops ticking after two.
    #[derive(Debug, Default)]
    struct Counting {
        ticks: Vec<u64>,
        tails: u32,
    }

    impl Section for Counting {
        fn head(&mut self, out: &mut dyn Write) {
            say!(out, "head");
        }
        fn tick(&mut self, out: &mut dyn Write, second: u64) {
            self.ticks.push(second);
            say!(out, "tick {second}");
        }
        fn tail(&mut self, out: &mut dyn Write) {
            self.tails += 1;
            say!(out, "tail");
        }
        fn ticks(&self) -> bool {
            self.ticks.len() < 2
        }
    }

    /// The head first, the ticks numbered from one with their stamp, until
    /// the section has nothing more to read, then the tail - once.
    #[test]
    fn a_probe_is_driven_head_ticks_tail() {
        let mut section = Counting::default();
        let mut said = String::new();
        paced(
            &mut section,
            5,
            Some(|second| format!("{second}: ")),
            &mut |text| said.push_str(text),
            Duration::from_millis(1),
        );
        assert_eq!(section.ticks, [1, 2]);
        assert_eq!(section.tails, 1);
        assert_eq!(said, "head\n1: tick 1\n2: tick 2\ntail\n");
    }

    #[test]
    fn a_list_has_a_dash_where_there_is_no_reading() {
        assert_eq!(list(&[Some(1.26), None, Some(40.0)]), "[1.3 - 40.0]");
    }
}
