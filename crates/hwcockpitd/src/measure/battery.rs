// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The batteries over time (ADR-0186, ADR-0187): their level, rate and
//! voltage each tick, through Windows' battery class on a handle that can
//! only read, with the closed set of queries in `hwcockpit_hw::battery::Query`.
//!
//! Never the serial number, the unique ID or the manufacture date: they are
//! not among the queries (`hwcockpit_hw::battery::Level`), so nothing here
//! can ask them.

use std::fmt::Write as _;

use hwcockpit_hw::battery::{Battery, Found, Link, SystemPower};
use hwcockpit_hw::probe::Section;

/// Finds the batteries: Windows' battery class, or made-up ones in a test.
type Finder<L> = Box<dyn FnOnce() -> Result<Vec<Found<L>>, String>>;

/// The batteries' section.
pub(crate) struct Batteries<L> {
    finder: Option<Finder<L>>,
    power: fn() -> Option<SystemPower>,
    found: Vec<(u32, Battery<L>)>,
}

impl<L> std::fmt::Debug for Batteries<L> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Batteries")
            .field("found", &self.found.len())
            .finish_non_exhaustive()
    }
}

impl Batteries<hwcockpit_hw::battery::Device> {
    /// The section, over Windows' battery class.
    pub(crate) fn open() -> Self {
        Self::with(
            Box::new(|| hwcockpit_hw::battery::find().map_err(|error| error.to_string())),
            hwcockpit_hw::battery::system_power,
        )
    }
}

impl<L: Link> Batteries<L> {
    /// The section over what `finder` finds, with `power` for the whole
    /// machine's state.
    pub(crate) fn with(finder: Finder<L>, power: fn() -> Option<SystemPower>) -> Self {
        Self {
            finder: Some(finder),
            power,
            found: Vec::new(),
        }
    }
}

impl<L: Link> Section for Batteries<L> {
    fn head(&mut self, out: &mut dyn std::fmt::Write) {
        let Some(finder) = self.finder.take() else {
            return;
        };
        let found = match finder() {
            Ok(found) => found,
            Err(problem) => {
                let _ = writeln!(out, "The battery interfaces cannot be listed: {problem}");
                return;
            }
        };
        if found.is_empty() {
            let _ = writeln!(out, "No battery interface - no battery.");
        }
        for one in found {
            let index = one.index;
            match one.battery {
                Ok(battery) => {
                    let described = battery.described();
                    let kind = if described.counts() {
                        "a system battery"
                    } else if described.short_term() {
                        "short-term (a UPS)"
                    } else {
                        "not a system battery"
                    };
                    let unit = if described.relative() {
                        "relative"
                    } else {
                        "mWh"
                    };
                    let _ = writeln!(
                        out,
                        " [{index}] {kind}, units {unit}, design {}, full {}",
                        described.information.designed_capacity,
                        described.information.full_charged_capacity
                    );
                    self.found.push((index, battery));
                }
                Err(problem) => {
                    let _ = writeln!(out, " [{index}] not read: {problem}");
                }
            }
        }
        let _ = writeln!(
            out,
            "Never asked: the serial number, the unique ID, the manufacture date (ADR-0186)."
        );
        if !self.found.is_empty() {
            let _ = writeln!(
                out,
                "Each tick: the mains, then per battery its level, energy left, rate, voltage and time left."
            );
        }
    }

    fn tick(&mut self, out: &mut dyn std::fmt::Write, _second: u64) {
        let mut line = match (self.power)() {
            Some(power) => format!("ac {} percent {}", power.ac_line, power.percent),
            None => "ac -".to_owned(),
        };
        for (index, battery) in &mut self.found {
            match battery.read() {
                Ok(pass) => {
                    let reading = pass.status.reading(battery.described());
                    let _ = write!(
                        line,
                        " | [{index}] level {} left {} rate {} voltage {} time {}",
                        shown(reading.level, "%", 1),
                        shown(reading.remaining_wh, "Wh", 3),
                        shown(reading.rate_w, "W", 3),
                        shown(reading.voltage_v, "V", 3),
                        shown(reading.remaining_s, "s", 0)
                    );
                }
                Err(problem) => {
                    let _ = write!(line, " | [{index}] not read: {problem}");
                }
            }
        }
        let _ = writeln!(out, "{line}");
    }

    fn tail(&mut self, _out: &mut dyn std::fmt::Write) {}

    fn ticks(&self) -> bool {
        !self.found.is_empty()
    }
}

/// A reading with its unit, or a dash.
fn shown(value: Option<f64>, unit: &str, places: usize) -> String {
    value.map_or_else(
        || "-".to_owned(),
        |value| format!("{value:.places$} {unit}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No battery: one line, and nothing to tick.
    #[test]
    fn a_desktop_without_a_battery_says_so_once() {
        let mut section: Batteries<Box<dyn Link>> =
            Batteries::with(Box::new(|| Ok(Vec::new())), || None);
        let mut text = String::new();
        section.head(&mut text);
        assert!(text.starts_with("No battery interface - no battery.\n"));
        assert!(!section.ticks());
    }

    #[test]
    fn a_reading_has_its_unit_or_a_dash() {
        assert_eq!(shown(Some(12.346), "W", 2), "12.35 W");
        assert_eq!(shown(None, "W", 2), "-");
    }
}
