// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The processor over time: the section of `examples/probe-cpu.rs`.
//!
//! # What it does to the machine
//!
//! Opens the processor as the service does (`CpuReadings::open`) and reads:
//! model specific registers on Intel, the system management network on AMD.
//! It writes nothing and moves no fan. On Intel it also reads the power
//! limits, the power information and the turbo ratios
//! (`CpuReadings::power_facts`) and opens the counters of the time a power
//! limit held the package, the cores and the memory back
//! (`rapl::LimitedTime`) - each read only; a register the processor does not
//! have is said as such. On both vendors it sweeps the cores as the service
//! does (`CpuReadings::per_core_sweep`: on Intel per core its thermal
//! status, its performance status and the two counters; on AMD P-state 0
//! and the energy unit once, then per core its energy counter, its P-state
//! status and the two read-only counters), and on AMD it reads the
//! regulator's core and SoC voltage (`CpuReadings::regulator`, three words
//! of the management network) on the models whose words are known
//! (ADR-0183).
//!
//! # What it says
//!
//! What the processor is called, which reading the emergency rule would
//! watch, the limit it would enter at and where that comes from (ADR-0142,
//! ADR-0172), the chiplets or the cores, and those readings each tick; on
//! Intel what the processor states of its power, and how much of each
//! second a power limit held it back. Under each tick's readings, on both
//! vendors, each core's clock while awake and its effective clock, sleep
//! included - measured, never a sensor -, side by side;
//! on AMD after them the voltage each core asks for and its power, and the
//! regulator's voltages.

use std::fmt::Write;

use super::{Section, list};
use crate::cpu::{CoreReading, CoreVoltage, CpuReadings, Limit, Processor, Vendor};
use crate::pawnio::Library;
use crate::rapl::{Domain, LimitedTime, PowerLimit};

/// The processor's section.
pub struct Cpu {
    seconds: Option<u64>,
    processor: Processor,
    readings: Option<CpuReadings>,
    limited: Vec<(&'static str, LimitedTime)>,
    failed: bool,
}

impl std::fmt::Debug for Cpu {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Cpu")
            .field("processor", &self.processor)
            .field("opened", &self.readings.is_some())
            .finish_non_exhaustive()
    }
}

impl Cpu {
    /// The section, for `seconds` seconds where the caller knows them - the
    /// head names them.
    pub fn open(seconds: Option<u64>) -> Self {
        Self {
            seconds,
            processor: Processor::this_one(),
            readings: None,
            limited: Vec::new(),
            failed: false,
        }
    }
}

impl Section for Cpu {
    fn head(&mut self, out: &mut dyn Write) {
        let processor = &self.processor;
        say!(out, "brand string:   {:?}", processor.brand);
        say!(
            out,
            "identification: {:?}, family {:#x}, model {:#x}, package thermal {}",
            processor.vendor,
            processor.family,
            processor.model,
            processor.package_thermal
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
        let mut cpu = match CpuReadings::open(library) {
            Ok(Some(cpu)) => cpu,
            Ok(None) => {
                say!(
                    out,
                    "not read: HardwareCockpit does not read this processor"
                );
                return;
            }
            Err(error) => {
                say!(out, "not read: {error}");
                return;
            }
        };

        let reading = cpu.reading();
        say!(out, "module:         {}", cpu.module());
        say!(
            out,
            "reading:        {} ({})",
            reading.name(),
            reading.slug()
        );
        match cpu.limit() {
            Limit::Throttle(celsius) => {
                say!(
                    out,
                    "limit:          {celsius:.1} °C, reported (throttling point)"
                );
            }
            Limit::Stated(celsius) => {
                say!(
                    out,
                    "limit:          {celsius:.1} °C, stated by the maker for this part"
                );
            }
            Limit::Unreported => {
                say!(out, "limit:          none reported or stated for this part");
            }
        }
        if let Some(tj_max) = cpu.tj_max() {
            say!(out, "TjMax:          {tj_max:.1} °C");
        }
        if let Some(offset) = cpu.tcc_offset() {
            say!(out, "TCC offset:     {offset:.1} K");
        }
        say!(out, "chiplets:       {:?}", cpu.ccd_indices());
        say!(out, "core classes:   {:?}", cpu.per_core_class());
        say!(out, "clocks read:    {}", cpu.clocks_are_read());
        say_kinds(out, &cpu);

        self.limited = power(out, &cpu, library);

        say!(out);
        say!(
            out,
            "once a second{} - reading, chiplets, cores, load, limited % ({}):",
            self.seconds
                .map_or_else(String::new, |seconds| format!(" for {seconds} s")),
            self.limited
                .iter()
                .map(|(name, _)| *name)
                .collect::<Vec<_>>()
                .join(" ")
        );
        // The first sweep sets the counters the clocks and powers are
        // measured against: it gives neither. On both vendors, since each
        // tick prints the cores' two clocks.
        let _ = cpu.per_core_sweep();
        self.readings = Some(cpu);
    }

    fn tick(&mut self, out: &mut dyn Write, _second: u64) {
        let Some(cpu) = self.readings.as_mut() else {
            return;
        };
        let now = match cpu.read() {
            Ok(Some(celsius)) => format!("{celsius:.1}"),
            Ok(None) => "-".to_owned(),
            Err(error) => format!("error: {error}"),
        };
        let chiplets = cpu.per_ccd();
        let cores = cpu.per_core();
        let load = cpu.per_core_load();
        let shares: Vec<Option<f32>> = self
            .limited
            .iter_mut()
            .map(|(_, counter)| counter.read().map(narrow))
            .collect();
        say!(
            out,
            "{now} | ccd {} | cores {} | load {} | limited {}",
            list(&chiplets),
            list(&cores),
            list(&load),
            list(&shares)
        );
        let sweep = cpu.per_core_sweep();
        if self.processor.vendor == Vendor::Amd {
            amd_line(out, cpu, &sweep);
        } else {
            say!(out, "    {}", clock_columns(&sweep));
        }
    }

    fn tail(&mut self, _out: &mut dyn Write) {}

    fn ticks(&self) -> bool {
        self.readings.is_some()
    }

    fn failed(&self) -> bool {
        self.failed
    }
}

/// What the processor's sweep gives per core.
fn say_kinds(out: &mut dyn Write, cpu: &CpuReadings) {
    let kinds = cpu.core_kinds();
    say!(
        out,
        "per core:       temperature {}, voltage {}, power {}",
        kinds.temperature,
        match kinds.voltage {
            Some(CoreVoltage::Reported) => "reported",
            Some(CoreVoltage::Requested) => "requested (VID)",
            None => "none",
        },
        kinds.power
    );
}

/// The cores' two clocks of one sweep, in MHz, as the line under the
/// readings starts on both vendors: each core's clock while awake, then its
/// effective clock - the stretch since the tick before, sleep included;
/// measured here and in the report, never a sensor. Both, so that a
/// measurement can lay them side by side.
fn clock_columns(sweep: &[CoreReading]) -> String {
    let mhz: Vec<Option<f32>> = sweep.iter().map(|core| core.mhz).collect();
    let effective: Vec<Option<f32>> = sweep.iter().map(|core| core.effective_mhz).collect();
    format!(
        "clock MHz {} | effective MHz {}",
        list(&mhz),
        list(&effective)
    )
}

/// One sweep of an AMD processor's cores and the regulator's voltages, on
/// the line under the readings: the two clocks ([`clock_columns`]), the
/// voltage each core asks for and its power, then the regulator's core and
/// SoC voltage.
fn amd_line(out: &mut dyn Write, cpu: &CpuReadings, sweep: &[CoreReading]) {
    let watts: Vec<Option<f32>> = sweep.iter().map(|core| core.watts).collect();
    let volts: Vec<String> = sweep
        .iter()
        .map(|core| {
            core.volts
                .map_or_else(|| "-".to_owned(), |v| format!("{v:.3}"))
        })
        .collect();
    let regulator = cpu.regulator();
    let plane = |volts: Option<f32>| volts.map_or_else(|| "-".to_owned(), |v| format!("{v:.3} V"));
    say!(
        out,
        "    {} | VID V [{}] | power W {} | SVI2 core {} soc {}",
        clock_columns(sweep),
        volts.join(" "),
        list(&watts),
        plane(regulator.core_volts),
        plane(regulator.soc_volts)
    );
}

/// Says what the processor states of its power, and opens the counters of
/// the time a power limit held each domain back - those that answer.
fn power(
    out: &mut dyn Write,
    cpu: &CpuReadings,
    library: &'static Library,
) -> Vec<(&'static str, LimitedTime)> {
    let facts = cpu.power_facts();
    match facts.limits {
        Some(limits) => {
            say!(out, "PL1:            {}", limit(limits.first));
            say!(out, "PL2:            {}", limit(limits.second));
            say!(out, "limits locked:  {}", limits.locked);
        }
        None => say!(out, "power limits:   not read (no register, or no units)"),
    }
    match facts.info {
        Some(info) => say!(
            out,
            "power info:     TDP {}, minimum {}, maximum {}, longest window {}",
            figure(info.design_watts, "W"),
            figure(info.minimum_watts, "W"),
            figure(info.maximum_watts, "W"),
            figure(info.maximum_window_s, "s")
        ),
        None => say!(out, "power info:     not read (no register, or no units)"),
    }
    say!(out, "turbo (MHz):    {:?}", facts.turbo_mhz);

    let mut limited: Vec<(&'static str, LimitedTime)> = Vec::new();
    for (domain, name) in [
        (Domain::Package, "package"),
        (Domain::Cores, "cores"),
        (Domain::Memory, "memory"),
    ] {
        match LimitedTime::open(library, cpu.processor(), domain) {
            Ok(Some(counter)) => {
                say!(out, "limited {name:<8}opened: the register answers");
                limited.push((name, counter));
            }
            Ok(None) => {
                say!(
                    out,
                    "limited {name:<8}not offered: no such register on this processor"
                );
            }
            Err(error) => say!(out, "limited {name:<8}not offered: {error}"),
        }
    }
    limited
}

/// A power limit in one line.
fn limit(limit: Option<PowerLimit>) -> String {
    limit.map_or_else(
        || "none".to_owned(),
        |limit| {
            format!(
                "{:.3} W over {:.6} s, enabled {}, clamped {}",
                limit.watts, limit.window_s, limit.enabled, limit.clamped
            )
        },
    )
}

/// A figure with its unit, or a dash.
fn figure(value: Option<f64>, unit: &str) -> String {
    value.map_or_else(|| "-".to_owned(), |value| format!("{value:.6} {unit}"))
}

/// A share for the line of readings.
fn narrow(value: f64) -> f32 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a share in percent, far inside an f32"
    )]
    let narrowed = value as f32;
    narrowed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_and_a_figure_read_as_the_probe_printed_them() {
        assert_eq!(limit(None), "none");
        assert_eq!(figure(None, "W"), "-");
        assert_eq!(figure(Some(65.0), "W"), "65.000000 W");
    }

    /// The line under each tick's readings starts with both clocks, the one
    /// while awake and the effective one, on Intel as on AMD - the whole of
    /// Intel's line; a core without either says a dash in its place.
    #[test]
    fn the_cores_line_has_both_clocks_on_intel_as_on_amd() {
        let sweep = [
            CoreReading {
                celsius: Some(48.0),
                volts: Some(0.9),
                mhz: Some(3_591.2),
                effective_mhz: Some(41.6),
                ..CoreReading::default()
            },
            CoreReading {
                mhz: Some(4_800.0),
                effective_mhz: Some(4_793.7),
                ..CoreReading::default()
            },
            CoreReading::default(),
        ];
        assert_eq!(
            clock_columns(&sweep),
            "clock MHz [3591.2 4800.0 -] | effective MHz [41.6 4793.7 -]"
        );
    }
}
