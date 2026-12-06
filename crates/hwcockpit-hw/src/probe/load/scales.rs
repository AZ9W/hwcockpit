// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Every counter whose scale ADR-0184 left unproven, read side by side
//! under known load, so that one run says which scale fits: the comparison
//! of `examples/probe-load.rs`.
//!
//! # What is read, once a second
//!
//! - **The telemetry** (ADR-0184) through the service's own hardware API -
//!   `cpu::telemetry::open`, the discovery, the table's samples, a 64-bit
//!   counter read high, low, high as the sampler reads it: the package's
//!   energy, the VCCIA and VCCGT regulators' energy, the memory's read and
//!   write bandwidth, the I/O's read and write bandwidth, raw, and the fixed
//!   region's crystal count as the heartbeat.
//! - **The energy counters** through `rapl::EnergyCounter`, as the service
//!   reads them: the package (`0x611`), the cores PP0 (`0x639`), the
//!   graphics PP1 (`0x641`), the DRAM (`0x619`) and the platform (`0x64D`),
//!   where each answers.
//! - **MCHBAR**, on Meteor Lake, through `memory::mchbar`:
//!   `PWM_RDCAS_COUNT` (D858h), `PWM_WRCAS_COUNT` (D8A0h),
//!   `PWM_TOTAL_REQCOUNT` (D840h) and `PACKAGE_ENERGY_STATUS` (593Ch), every
//!   quarter of a second so that a 32-bit word cannot run over unseen
//!   between two readings; `PACKAGE_POWER_SKU_UNIT` (5938h) once.
//!
//! # What it does to the machine
//!
//! Loads three PawnIO modules and reads: `IntelOOBMSM` (three reads, no
//! write, `cpu::telemetry`), `IntelMSR` through the energy counters (reads of
//! the listed registers alone, `cpu::calls`), and `IntelMCHBAR` (two reads,
//! no write, `memory::mchbar`). Nothing is written to hardware.
//!
//! # What it says
//!
//! A line a second in each phase, the telemetry's memory bandwidth at the
//! bytes a count the table gives it; a table per phase - the load's own
//! bytes a second, each bandwidth counter in counts a second and at each of
//! its candidate scales (the telemetry's at 16, 32 and 64 bytes a count,
//! MCHBAR's at 32 and 64) with its ratio to the load's own figure, the
//! package's power from the MSR, the telemetry and MCHBAR, the IA regulator
//! beside PP0 and the GT regulator beside PP1, each regulator at 1/16384 J
//! and at 10 nJ a count; then "what the run says": which scale fits, from
//! the numbers.

use std::fmt::Write;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::{Load, Moved};
use crate::cpu::Processor;
use crate::cpu::telemetry::discovery::Found;
use crate::cpu::telemetry::table::{Quantity, Sample};
use crate::cpu::telemetry::{self, Device};
use crate::memory::mchbar::{Generation, Mchbar};
use crate::pawnio::Library;
use crate::rapl::{Domain, EnergyCounter};

/// Before a phase is measured, its load runs this long.
pub const SETTLE: Duration = Duration::from_secs(1);

/// How often MCHBAR's 32-bit words are read, to widen them.
const TICK: Duration = Duration::from_millis(250);

/// The load's own traffic below which no ratio is judged: a gigabyte a
/// second.
const LEAST_TRAFFIC: f64 = 1.0e9;

/// A bandwidth counter fits where its rise above idle is this many times the
/// load's own traffic: a little above one for prefetching and other
/// programs, a scale off by two falls outside.
const FIT_BANDWIDTH: (f64, f64) = (0.85, 1.20);

/// The package's power fits within five per cent of the MSR's.
const FIT_PACKAGE: (f64, f64) = (0.95, 1.05);

/// A regulator fits its RAPL domain within a factor of 1.5 either way: they
/// do not meter the same rail, but a wrong unit is off by thousands.
const FIT_REGULATOR: (f64, f64) = (0.67, 1.5);

/// The bytes a count the telemetry's memory bandwidth is set beside: what
/// the table counts on Meteor Lake (16, decided on 2026-10-20), Intel's 32,
/// and twice that.
const TELEMETRY_SCALES: [f64; 3] = [16.0, 32.0, 64.0];

/// The bytes a count MCHBAR's counters are set beside.
const MCHBAR_SCALES: [f64; 2] = [32.0, 64.0];

/// The regulators' two candidate units: what the decided table counts
/// (ADR-0184) and Meteor Lake's datatype.
const REGULATOR_UNITS: [(f64, &str); 2] = [(1.0 / 16384.0, "1/16384 J"), (10.0e-9, "10 nJ")];

/// The telemetry's counters read, with the sample's name in Intel's
/// description.
const TELEMETRY: [(Quantity, &str); 7] = [
    (Quantity::PackageEnergy, "PACKAGE_ENERGY"),
    (Quantity::IaEnergy, "VCCIA_ENERGY"),
    (Quantity::GtEnergy, "VCCGT_ENERGY"),
    (Quantity::MemoryRead, "TOTAL_READ_BANDWIDTH"),
    (Quantity::MemoryWrite, "TOTAL_WRITE_BANDWIDTH"),
    (Quantity::IoRead, "IO_TOTAL_READ_BANDWIDTH"),
    (Quantity::IoWrite, "IO_TOTAL_WRITE_BANDWIDTH"),
];
const T_PACKAGE: usize = 0;
const T_IA: usize = 1;
const T_GT: usize = 2;
const T_MEMORY_READ: usize = 3;
const T_MEMORY_WRITE: usize = 4;
const T_IO_READ: usize = 5;
const T_IO_WRITE: usize = 6;

/// MCHBAR's words read, by the names the register document's contents give
/// them (`memory::mchbar`).
const MCHBAR: [(u32, &str); 4] = [
    (0xD858, "PWM_RDCAS_COUNT"),
    (0xD8A0, "PWM_WRCAS_COUNT"),
    (0xD840, "PWM_TOTAL_REQCOUNT"),
    (0x593C, "PACKAGE_ENERGY_STATUS"),
];
const M_READ_CAS: usize = 0;
const M_WRITE_CAS: usize = 1;
const M_REQUESTS: usize = 2;
const M_PACKAGE: usize = 3;

/// `PACKAGE_POWER_SKU_UNIT`, read once and shown beside the MSR's unit.
const MCHBAR_POWER_UNIT: u32 = 0x5938;

/// The energy counters read, as `rapl::Domain` names them.
const DOMAINS: [(Domain, &str); 5] = [
    (Domain::Package, "package, MSR 0x611"),
    (Domain::Cores, "cores PP0, MSR 0x639"),
    (Domain::Graphics, "graphics PP1, MSR 0x641"),
    (Domain::Memory, "DRAM, MSR 0x619"),
    (Domain::Platform, "platform, MSR 0x64D"),
];
/// A RAPL domain's name by its index (`R_*`); empty past the end, which no
/// index of this file reaches.
fn domain_name(index: usize) -> &'static str {
    DOMAINS.get(index).map_or("", |&(_, name)| name)
}

const R_PACKAGE: usize = 0;
const R_CORES: usize = 1;
const R_GRAPHICS: usize = 2;
const R_DRAM: usize = 3;
const R_PLATFORM: usize = 4;

/// The telemetry's counters, read as the service reads them.
struct Telemetry {
    device: Device,
    found: Found,
    samples: [Option<Sample>; 7],
    crystal: Option<Sample>,
}

impl Telemetry {
    fn open(library: &'static Library) -> Result<Self, String> {
        let device = telemetry::open(library).map_err(|error| error.to_string())?;
        let discovery = device.discover().map_err(|error| error.to_string())?;
        let found = discovery.found().into_iter().next().ok_or_else(|| {
            format!(
                "the discovery found no pair of regions the table describes{}",
                discovery
                    .problem
                    .map(|problem| format!(" ({problem})"))
                    .unwrap_or_default()
            )
        })?;
        let samples = TELEMETRY.map(|(quantity, _)| {
            found
                .family
                .normal
                .samples
                .iter()
                .find(|sample| sample.quantity == quantity)
                .copied()
        });
        let crystal = found.family.fixed.samples.first().copied();
        Ok(Self {
            device,
            found,
            samples,
            crystal,
        })
    }

    /// The crystal count and every counter.
    fn read(&self) -> (Option<u64>, [Option<u64>; 7]) {
        let crystal = self
            .crystal
            .and_then(|sample| self.counter(self.found.fixed, sample));
        let values = self
            .samples
            .map(|sample| sample.and_then(|sample| self.counter(self.found.normal, sample)));
        (crystal, values)
    }

    /// A 64-bit counter as two words: high, low, high again - and the low
    /// word once more where the high one moved in between (as
    /// `telemetry::sampler` reads it).
    fn counter(&self, region: u32, sample: Sample) -> Option<u64> {
        let at = region.checked_add(u32::from(sample.offset))?;
        let high_at = at.checked_add(4)?;
        let high = self.device.bar(high_at).ok()?;
        let mut low = self.device.bar(at).ok()?;
        let again = self.device.bar(high_at).ok()?;
        if again != high {
            low = self.device.bar(at).ok()?;
        }
        Some(sample.bits(u64::from(low) | (u64::from(again) << 32)))
    }
}

/// A 32-bit counter widened by reading it often: each step modulo 2³²
/// added to a total.
#[derive(Debug, Clone, Copy, Default)]
struct Widened {
    last: Option<u32>,
    total: Option<u64>,
}

impl Widened {
    fn take(&mut self, word: Option<u32>) {
        let Some(word) = word else {
            return;
        };
        let step = self
            .last
            .map_or(0, |last| u64::from(word.wrapping_sub(last)));
        self.total = Some(self.total.unwrap_or(0).wrapping_add(step));
        self.last = Some(word);
    }
}

/// MCHBAR's counters.
struct Controller {
    mchbar: Mchbar,
    words: [Widened; 4],
}

impl Controller {
    fn tick(&mut self) {
        for (widened, (offset, _)) in self.words.iter_mut().zip(MCHBAR) {
            widened.take(self.mchbar.read(offset).ok());
        }
    }
}

/// Every source of counters that opened.
pub struct Scales {
    telemetry: Option<Telemetry>,
    controller: Option<Controller>,
    rapl: [Option<EnergyCounter>; 5],
    /// Joules a count of the package's MSR, the unit of the telemetry's and
    /// MCHBAR's package energy.
    package_unit: Option<f64>,
}

impl std::fmt::Debug for Scales {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Scales")
            .field("telemetry", &self.telemetry.is_some())
            .field("controller", &self.controller.is_some())
            .field("package_unit", &self.package_unit)
            .finish_non_exhaustive()
    }
}

impl Scales {
    /// Opens each source, saying what opened and why not: the telemetry
    /// where `telemetry` asks for it, MCHBAR from the embedded module or
    /// `mchbar`'s file. `None` where the telemetry was asked for and is not
    /// there.
    pub fn open(
        out: &mut dyn Write,
        library: &'static Library,
        processor: &Processor,
        telemetry: bool,
        mchbar: Option<&Path>,
    ) -> Option<Self> {
        let telemetry = if telemetry {
            match Telemetry::open(library) {
                Ok(telemetry) => {
                    say_telemetry(out, &telemetry);
                    Some(telemetry)
                }
                Err(problem) => {
                    say!(out, "the processor's telemetry was not found: {problem}");
                    say!(
                        out,
                        "this probe settles the telemetry's scales and does not run without it; \
                         --no-telemetry compares the MSRs and MCHBAR alone"
                    );
                    return None;
                }
            }
        } else {
            say!(out, "telemetry:      not read (--no-telemetry)");
            None
        };
        let rapl =
            DOMAINS.map(
                |(domain, label)| match EnergyCounter::open(library, processor, domain) {
                    Ok(Some(counter)) => {
                        say!(
                            out,
                            "energy counter: {label}: {} J a count",
                            counter.joules_per_count()
                        );
                        Some(counter)
                    }
                    Ok(None) => {
                        say!(out, "energy counter: {label}: none on this processor");
                        None
                    }
                    Err(error) => {
                        say!(out, "energy counter: {label}: not read: {error}");
                        None
                    }
                },
            );
        let package_unit = rapl[R_PACKAGE]
            .as_ref()
            .map(EnergyCounter::joules_per_count);
        let controller = open_controller(out, library, processor, mchbar);
        let mut sources = Self {
            telemetry,
            controller,
            rapl,
            package_unit,
        };
        if let Some(controller) = &mut sources.controller {
            controller.tick();
        }
        Some(sources)
    }

    /// Every counter at one moment, with what the load moved until then.
    fn snapshot(&mut self, moved: &Moved) -> Snapshot {
        if let Some(controller) = &mut self.controller {
            controller.tick();
        }
        let (crystal, telemetry) = self
            .telemetry
            .as_ref()
            .map_or((None, [None; 7]), Telemetry::read);
        Snapshot {
            at: Instant::now(),
            read: moved.read.load(Ordering::Relaxed),
            written: moved.written.load(Ordering::Relaxed),
            crystal,
            telemetry,
            controller: self.controller.as_ref().map_or([None; 4], |controller| {
                controller.words.map(|word| word.total)
            }),
        }
    }

    /// The bytes a count the table gives the memory's bandwidth, read and
    /// write alike: what the service reckons with.
    fn table_bytes(&self) -> Option<f64> {
        self.telemetry.as_ref()?.samples[T_MEMORY_READ]?
            .datatype
            .per_count()
    }

    /// Each energy counter's watts since its last reading.
    fn watts(&mut self) -> [Option<f64>; 5] {
        self.rapl
            .each_mut()
            .map(|counter| counter.as_mut().and_then(EnergyCounter::read))
    }

    /// Waits until `deadline`, reading MCHBAR's words every quarter of a
    /// second.
    pub fn wait_until(&mut self, deadline: Instant) {
        loop {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            std::thread::sleep(deadline.saturating_duration_since(now).min(TICK));
            if let Some(controller) = &mut self.controller {
                controller.tick();
            }
        }
    }

    /// Settles, then reads every counter once a second for `seconds`,
    /// saying a line each time; the phase's rates are from its first
    /// reading to its last.
    pub fn measure(
        &mut self,
        out: &mut dyn Write,
        load: Load,
        moved: &Moved,
        seconds: u64,
    ) -> Phase {
        self.wait_until(Instant::now() + SETTLE);
        let first = self.snapshot(moved);
        // Where each energy counter starts.
        let _ = self.watts();
        let mut previous = first;
        let mut energy = [0.0f64; 5];
        let mut timed = [0.0f64; 5];
        let mut standing = 0u64;
        let table_bytes = self.table_bytes();
        say_pass_heading(out, table_bytes);
        for pass in 1..=seconds {
            self.wait_until(first.at + Duration::from_secs(pass));
            let now = self.snapshot(moved);
            let watts = self.watts();
            let rates = Rates::between(&previous, &now, watts);
            for (watts, (energy, timed)) in watts.iter().zip(energy.iter_mut().zip(&mut timed)) {
                if let Some(watts) = watts {
                    *energy += watts * rates.seconds;
                    *timed += rates.seconds;
                }
            }
            if self.telemetry.is_some() && rates.crystal.is_none_or(|rate| rate <= 0.0) {
                standing = standing.saturating_add(1);
            }
            say_pass(out, pass, &rates, self.package_unit, table_bytes);
            previous = now;
        }
        let mut rapl = [None; 5];
        for (average, (joules, seconds)) in rapl.iter_mut().zip(energy.iter().zip(timed)) {
            *average = (seconds > 0.0).then(|| joules / seconds);
        }
        Phase {
            load,
            rates: Rates::between(&first, &previous, rapl),
            standing,
        }
    }

    /// A phase's table.
    pub fn say_phase(&self, out: &mut dyn Write, phase: &Phase) {
        let unit = self.package_unit;
        let rates = &phase.rates;
        say!(out);
        say!(
            out,
            "  {} - over {:.2} s{}",
            phase.load.name(),
            rates.seconds,
            if phase.standing > 0 {
                format!(
                    ", the telemetry's heartbeat stood in {} passes",
                    phase.standing
                )
            } else {
                String::new()
            }
        );
        say_bandwidth(out, rates);
        say_power(out, rates, unit);
        if let Some(crystal) = rates.crystal {
            say!(
                out,
                "    telemetry heartbeat (XTAL): {:.3} MHz",
                crystal / 1.0e6
            );
        }
    }

    /// "What the run says": each candidate scale judged from the numbers.
    pub fn say_verdict(&self, out: &mut dyn Write, phases: &[Phase]) {
        say!(out);
        say!(out, "what the run says");
        say!(
            out,
            "  each load phase's counter has the mean of the two idle phases taken off before"
        );
        say!(
            out,
            "  it is set beside the probe's own traffic; other processes add to every counter,"
        );
        say!(
            out,
            "  so the probe's figure is a lower bound of what the memory saw"
        );
        let mut short = Short::default();
        say_reads(out, phases, self.table_bytes(), &mut short);
        say_writes(out, phases, &mut short);
        say_package(out, phases, self.package_unit, &mut short);
        say_regulators(out, phases, &mut short);
        if let Some(crystal) = idle_mean(phases, |rates| rates.crystal) {
            say!(out);
            say!(
                out,
                "  telemetry heartbeat: {:.3} MHz at idle (Meteor Lake's transform divides by 38.4 MHz)",
                crystal / 1.0e6
            );
        }
        say!(out);
        say!(out, "in short");
        let list = |items: &[String]| {
            if items.is_empty() {
                "none".to_owned()
            } else {
                items.join("; ")
            }
        };
        say!(out, "  fits:                {}", list(&short.fits));
        say!(out, "  fits at no scale:    {}", list(&short.nowhere));
        say!(out, "  not judged:          {}", list(&short.unjudged));
    }
}

fn say_telemetry(out: &mut dyn Write, telemetry: &Telemetry) {
    let identity = telemetry.device.identity();
    say!(
        out,
        "telemetry:      {:04x}:{:04x}, {} - normal region {:#x} at BAR0 {:#x}, fixed {:#x} at {:#x}",
        identity.vendor,
        identity.device,
        telemetry.found.family.slug,
        telemetry.found.family.normal.guid,
        telemetry.found.normal,
        telemetry.found.family.fixed.guid,
        telemetry.found.fixed
    );
    for ((_, name), sample) in TELEMETRY.iter().zip(telemetry.samples) {
        match sample {
            Some(sample) => say!(
                out,
                "                {name}: container at {:#x}, {:?}",
                sample.offset,
                sample.datatype
            ),
            None => say!(
                out,
                "                {name}: not in this region's description"
            ),
        }
    }
}

/// MCHBAR on Meteor Lake.
fn open_controller(
    out: &mut dyn Write,
    library: &'static Library,
    processor: &Processor,
    file: Option<&Path>,
) -> Option<Controller> {
    let generation = Generation::of(processor);
    if generation != Some(Generation::MeteorLake) {
        say!(
            out,
            "MCHBAR:         not read - the counters' offsets are Meteor Lake's"
        );
        return None;
    }
    let mchbar = match Mchbar::open(library, generation, file) {
        Ok(mchbar) => mchbar,
        Err(error) => {
            say!(out, "MCHBAR:         not read - {error}");
            return None;
        }
    };
    say!(out, "MCHBAR:         {:?}", mchbar.module_source());
    match mchbar.read(MCHBAR_POWER_UNIT) {
        Ok(word) => say!(
            out,
            "                PACKAGE_POWER_SKU_UNIT {word:#010x}: bits 12:8 = {}, 1/2^n J if laid out as MSR_RAPL_POWER_UNIT",
            (word >> 8) & 0x1F
        ),
        Err(error) => say!(
            out,
            "                PACKAGE_POWER_SKU_UNIT not read: {error}"
        ),
    }
    Some(Controller {
        mchbar,
        words: [Widened::default(); 4],
    })
}

/// Every counter at one moment.
#[derive(Debug, Clone, Copy)]
struct Snapshot {
    at: Instant,
    read: u64,
    written: u64,
    crystal: Option<u64>,
    telemetry: [Option<u64>; 7],
    controller: [Option<u64>; 4],
}

/// Rates between two snapshots: bytes a second for the load, counts a
/// second for every counter, watts for the energy counters.
#[derive(Debug, Clone, Copy)]
struct Rates {
    seconds: f64,
    read: f64,
    written: f64,
    crystal: Option<f64>,
    /// `None` too where the heartbeat stood.
    telemetry: [Option<f64>; 7],
    controller: [Option<f64>; 4],
    rapl: [Option<f64>; 5],
}

impl Rates {
    /// A telemetry rate by its index (`T_*`); `None` past the end, which no
    /// index of this file reaches.
    fn telemetry_at(&self, index: usize) -> Option<f64> {
        self.telemetry.get(index).copied().flatten()
    }

    /// A RAPL domain's watts by its index (`R_*`), as [`Self::telemetry_at`].
    fn rapl_at(&self, index: usize) -> Option<f64> {
        self.rapl.get(index).copied().flatten()
    }

    fn between(from: &Snapshot, to: &Snapshot, rapl: [Option<f64>; 5]) -> Self {
        let seconds = to.at.saturating_duration_since(from.at).as_secs_f64();
        let per = |before: Option<u64>, now: Option<u64>| -> Option<f64> {
            let steps = now?.checked_sub(before?)?;
            (seconds > 0.0).then(|| float(steps) / seconds)
        };
        let crystal = per(from.crystal, to.crystal);
        let moving = crystal.is_some_and(|rate| rate > 0.0);
        let mut telemetry = [None; 7];
        if moving {
            for (rate, (before, now)) in telemetry
                .iter_mut()
                .zip(from.telemetry.iter().zip(to.telemetry))
            {
                *rate = per(*before, now);
            }
        }
        let mut controller = [None; 4];
        for (rate, (before, now)) in controller
            .iter_mut()
            .zip(from.controller.iter().zip(to.controller))
        {
            *rate = per(*before, now);
        }
        Self {
            seconds,
            read: per(Some(from.read), Some(to.read)).unwrap_or(0.0),
            written: per(Some(from.written), Some(to.written)).unwrap_or(0.0),
            crystal,
            telemetry,
            controller,
            rapl,
        }
    }

    /// The package's power from the telemetry, in the MSR's unit.
    fn telemetry_package(&self, unit: Option<f64>) -> Option<f64> {
        Some(self.telemetry[T_PACKAGE]? * unit?)
    }

    /// The package's power from MCHBAR, in the MSR's unit.
    fn controller_package(&self, unit: Option<f64>) -> Option<f64> {
        Some(self.controller[M_PACKAGE]? * unit?)
    }
}

/// A counter's counts a second, out of a phase's rates.
type Counts = fn(&Rates) -> Option<f64>;

/// A bandwidth counter: its name, its counts, the bytes a count it is set
/// beside.
type Bandwidth = (&'static str, Counts, &'static [f64]);

/// A power out of a phase's rates, given the MSR's unit.
type Watts = fn(&Rates, Option<f64>) -> Option<f64>;

/// One phase, measured.
#[derive(Debug)]
pub struct Phase {
    load: Load,
    rates: Rates,
    /// Passes in which the telemetry's heartbeat stood.
    standing: u64,
}

/// The heading of the lines a second; `table_bytes` is the bytes a count the
/// table gives the telemetry's memory bandwidth.
fn say_pass_heading(out: &mut dyn Write, table_bytes: Option<f64>) {
    say!(out, "  each second: the probe's own GB/s read and written;");
    match table_bytes {
        Some(bytes) => say!(
            out,
            "  the telemetry's memory read and write in GB/s at the table's {bytes} B a count;"
        ),
        None => say!(
            out,
            "  the telemetry's memory read and write in GB/s (not read);"
        ),
    }
    say!(
        out,
        "  MCHBAR's read and write CAS counts in millions a second;"
    );
    say!(
        out,
        "  the package's watts from the MSR, the telemetry and MCHBAR;"
    );
    say!(
        out,
        "  PP0 beside VCCIA and PP1 beside VCCGT in watts, the regulators at 1/16384 J"
    );
    say!(
        out,
        "  {:>4}  {:>15}  {:>15}  {:>17}  {:>20}  {:>13}  {:>13}",
        "",
        "probe r w",
        "telemetry r w",
        "CAS r w",
        "package MSR tel MCH",
        "PP0 VCCIA",
        "PP1 VCCGT"
    );
}

fn say_pass(
    out: &mut dyn Write,
    pass: u64,
    rates: &Rates,
    unit: Option<f64>,
    table_bytes: Option<f64>,
) {
    let gigabytes = |value: Option<f64>| shown(value.map(|value| value / 1.0e9), 2, 7);
    let millions = |value: Option<f64>| shown(value.map(|value| value / 1.0e6), 1, 8);
    let watts = |value: Option<f64>| shown(value, 2, 6);
    let regulator = |index: usize| {
        rates
            .telemetry_at(index)
            .map(|counts| counts * REGULATOR_UNITS[0].0)
    };
    let as_the_table = |index: usize| Some(rates.telemetry_at(index)? * table_bytes?);
    say!(
        out,
        "  {pass:>2} s  {} {}  {} {}  {} {}  {} {} {}  {} {}  {} {}",
        gigabytes(Some(rates.read)),
        gigabytes(Some(rates.written)),
        gigabytes(as_the_table(T_MEMORY_READ)),
        gigabytes(as_the_table(T_MEMORY_WRITE)),
        millions(rates.controller[M_READ_CAS]),
        millions(rates.controller[M_WRITE_CAS]),
        watts(rates.rapl[R_PACKAGE]),
        watts(rates.telemetry_package(unit)),
        watts(rates.controller_package(unit)),
        watts(rates.rapl[R_CORES]),
        watts(regulator(T_IA)),
        watts(rates.rapl[R_GRAPHICS]),
        watts(regulator(T_GT)),
    );
}

fn say_bandwidth(out: &mut dyn Write, rates: &Rates) {
    say!(
        out,
        "    {:<40} {:>12} {:>13} {:>11} {:>11}",
        "bandwidth",
        "counts/s",
        "GB/s",
        "x probe r",
        "x probe w"
    );
    let mut row = |label: &str, counts: Option<f64>, bytes: Option<f64>| {
        let against = |own: f64| {
            let ratio = bytes
                .filter(|_| own >= LEAST_TRAFFIC)
                .map(|bytes| bytes / own);
            shown(ratio, 3, 11)
        };
        say!(
            out,
            "    {label:<40} {} {} {} {}",
            shown(counts.map(|counts| counts / 1.0e6), 2, 10) + " M",
            shown(bytes.map(|bytes| bytes / 1.0e9), 3, 13),
            against(rates.read),
            against(rates.written)
        );
    };
    row("the probe's own reads", None, Some(rates.read));
    row("the probe's own writes", None, Some(rates.written));
    let counters: [(&str, Option<f64>, &[f64]); 5] = [
        (
            "telemetry TOTAL_READ_BANDWIDTH",
            rates.telemetry[T_MEMORY_READ],
            &TELEMETRY_SCALES,
        ),
        (
            "telemetry TOTAL_WRITE_BANDWIDTH",
            rates.telemetry[T_MEMORY_WRITE],
            &TELEMETRY_SCALES,
        ),
        (
            "MCHBAR PWM_RDCAS_COUNT",
            rates.controller[M_READ_CAS],
            &MCHBAR_SCALES,
        ),
        (
            "MCHBAR PWM_WRCAS_COUNT",
            rates.controller[M_WRITE_CAS],
            &MCHBAR_SCALES,
        ),
        (
            "MCHBAR PWM_TOTAL_REQCOUNT",
            rates.controller[M_REQUESTS],
            &MCHBAR_SCALES,
        ),
    ];
    for (name, counts, scales) in counters {
        for &scale in scales {
            row(
                &format!("{name} @ {scale} B"),
                counts,
                counts.map(|counts| counts * scale),
            );
        }
    }
    row(
        "telemetry IO_TOTAL_READ_BANDWIDTH @ 1 B",
        rates.telemetry[T_IO_READ],
        rates.telemetry[T_IO_READ],
    );
    row(
        "telemetry IO_TOTAL_WRITE_BANDWIDTH @ 1 B",
        rates.telemetry[T_IO_WRITE],
        rates.telemetry[T_IO_WRITE],
    );
}

fn say_power(out: &mut dyn Write, rates: &Rates, unit: Option<f64>) {
    say!(out, "    {:<40} {:>9} {:>9}", "power", "W", "ratio");
    let mut row = |label: &str, watts: Option<f64>, against: Option<(f64, &str)>| {
        let ratio = against
            .zip(watts)
            .filter(|((base, _), _)| *base > 0.0)
            .map(|((base, name), watts)| format!("{:>9.3} x {name}", watts / base))
            .unwrap_or_default();
        say!(out, "    {label:<40} {} {ratio}", shown(watts, 3, 9));
    };
    let base = |index: usize, name: &'static str| rates.rapl_at(index).map(|watts| (watts, name));
    let package = base(R_PACKAGE, "the MSR's package");
    row(DOMAINS[R_PACKAGE].1, rates.rapl[R_PACKAGE], None);
    row(
        "package, telemetry (MSR unit)",
        rates.telemetry_package(unit),
        package,
    );
    row(
        "package, MCHBAR 593Ch (MSR unit)",
        rates.controller_package(unit),
        package,
    );
    for (domain, index, name) in [(R_CORES, T_IA, "VCCIA"), (R_GRAPHICS, T_GT, "VCCGT")] {
        row(domain_name(domain), rates.rapl_at(domain), None);
        for (joules, unit_name) in REGULATOR_UNITS {
            row(
                &format!("{name} regulator @ {unit_name}"),
                rates.telemetry_at(index).map(|counts| counts * joules),
                base(domain, if domain == R_CORES { "PP0" } else { "PP1" }),
            );
        }
    }
    row(DOMAINS[R_DRAM].1, rates.rapl[R_DRAM], None);
    row(DOMAINS[R_PLATFORM].1, rates.rapl[R_PLATFORM], None);
}

/// What the verdict found, for the summary at its end.
#[derive(Debug, Default)]
struct Short {
    /// Each counter at the scale that fits.
    fits: Vec<String>,
    /// Each counter read that fits at none of its scales.
    nowhere: Vec<String>,
    /// Each counter that could not be judged, and why.
    unjudged: Vec<String>,
}

/// The phase of `load`.
fn phase(phases: &[Phase], load: Load) -> Option<&Phase> {
    phases.iter().find(|phase| phase.load == load)
}

/// The mean of `value` over the idle phases that have it.
fn idle_mean(phases: &[Phase], value: impl Fn(&Rates) -> Option<f64>) -> Option<f64> {
    let values: Vec<f64> = phases
        .iter()
        .filter(|phase| phase.load == Load::Idle)
        .filter_map(|phase| value(&phase.rates))
        .collect();
    (!values.is_empty()).then(|| values.iter().sum::<f64>() / length(values.len()))
}

/// How much `value` rose in `load`'s phase over the idle phases.
fn rise(phases: &[Phase], load: Load, value: impl Fn(&Rates) -> Option<f64>) -> Option<f64> {
    let loaded = value(&phase(phases, load)?.rates)?;
    Some(loaded - idle_mean(phases, value)?)
}

/// One bandwidth counter in `load`'s phase at each of its scales, its rise
/// above idle against `own`, the load's bytes a second.
fn judge_bandwidth(
    out: &mut dyn Write,
    phases: &[Phase],
    (load, own): (Load, f64),
    (name, counts, scales): Bandwidth,
    against: &str,
    short: &mut Short,
) {
    let mut fitted = false;
    let mut read = false;
    for &scale in scales {
        let ratio = rise(phases, load, counts).map(|rise| rise * scale / own);
        read |= ratio.is_some();
        if ratio.is_some_and(|ratio| within(ratio, FIT_BANDWIDTH)) {
            fitted = true;
            short.fits.push(format!("{name} at {scale} B a count"));
        }
        say!(
            out,
            "    {:<40} {}",
            format!("{name} @ {scale} B:"),
            verdict(ratio, FIT_BANDWIDTH, against)
        );
    }
    if !read {
        short.unjudged.push(format!("{name} (not read)"));
    } else if !fitted {
        short.nowhere.push(name.to_owned());
    }
}

/// The memory's reads; `table_bytes` is the bytes a count the table gives
/// the telemetry's.
fn say_reads(out: &mut dyn Write, phases: &[Phase], table_bytes: Option<f64>, short: &mut Short) {
    say!(out);
    let Some(read) = phase(phases, Load::Read) else {
        return;
    };
    let own = read.rates.read;
    say!(
        out,
        "  memory read, in the read phase - the probe read {:.3} GB/s:",
        own / 1.0e9
    );
    let counters: [Bandwidth; 3] = [
        (
            "telemetry TOTAL_READ_BANDWIDTH",
            |rates| rates.telemetry[T_MEMORY_READ],
            &TELEMETRY_SCALES,
        ),
        (
            "MCHBAR PWM_RDCAS_COUNT",
            |rates| rates.controller[M_READ_CAS],
            &MCHBAR_SCALES,
        ),
        (
            "MCHBAR PWM_TOTAL_REQCOUNT",
            |rates| rates.controller[M_REQUESTS],
            &MCHBAR_SCALES,
        ),
    ];
    if own < LEAST_TRAFFIC {
        say!(out, "    the probe moved too little to judge a scale");
        for (name, _, _) in counters {
            short
                .unjudged
                .push(format!("{name} (the probe read too little)"));
        }
        return;
    }
    for counter in counters {
        judge_bandwidth(
            out,
            phases,
            (Load::Read, own),
            counter,
            "the probe's reads",
            short,
        );
    }
    say!(
        out,
        "    (MCHBAR's counters are read at the offsets the register document's contents"
    );
    say!(
        out,
        "    name; whether they count both memory controllers or one is not said there)"
    );
    if let Some((copy, bytes)) = phase(phases, Load::Copy)
        .filter(|copy| copy.rates.read >= LEAST_TRAFFIC)
        .zip(table_bytes)
    {
        let ratio = rise(phases, Load::Copy, |rates| rates.telemetry[T_MEMORY_READ])
            .map(|rise| rise * bytes / copy.rates.read);
        say!(
            out,
            "    in the copy phase, TOTAL_READ_BANDWIDTH at the table's {bytes} B is {} x the probe's reads:",
            shown(ratio, 3, 0)
        );
        say!(
            out,
            "    near 1, the copy's stores did not read their lines first; near 2, each"
        );
        say!(out, "    written line was read before it was written");
    }
}

fn say_writes(out: &mut dyn Write, phases: &[Phase], short: &mut Short) {
    say!(out);
    let Some(copy) = phase(phases, Load::Copy) else {
        return;
    };
    let own = copy.rates.written;
    say!(
        out,
        "  memory write, in the copy phase - the probe wrote {:.3} GB/s:",
        own / 1.0e9
    );
    let counters: [Bandwidth; 2] = [
        (
            "telemetry TOTAL_WRITE_BANDWIDTH",
            |rates| rates.telemetry[T_MEMORY_WRITE],
            &TELEMETRY_SCALES,
        ),
        (
            "MCHBAR PWM_WRCAS_COUNT",
            |rates| rates.controller[M_WRITE_CAS],
            &MCHBAR_SCALES,
        ),
    ];
    if own < LEAST_TRAFFIC {
        say!(out, "    the probe moved too little to judge a scale");
        for (name, _, _) in counters {
            short
                .unjudged
                .push(format!("{name} (the probe wrote too little)"));
        }
        return;
    }
    for counter in counters {
        judge_bandwidth(
            out,
            phases,
            (Load::Copy, own),
            counter,
            "the probe's writes",
            short,
        );
    }
}

fn say_package(out: &mut dyn Write, phases: &[Phase], unit: Option<f64>, short: &mut Short) {
    say!(out);
    say!(
        out,
        "  the package's power against the MSR's, phase by phase:"
    );
    let sources: [(&str, Watts); 2] = [
        (
            "telemetry PACKAGE_ENERGY (MSR unit)",
            Rates::telemetry_package,
        ),
        (
            "MCHBAR PACKAGE_ENERGY_STATUS (MSR unit)",
            Rates::controller_package,
        ),
    ];
    for (name, watts) in sources {
        let ratios: Vec<Option<f64>> = phases
            .iter()
            .map(|phase| {
                let msr = phase.rates.rapl[R_PACKAGE].filter(|msr| *msr > 0.0)?;
                Some(watts(&phase.rates, unit)? / msr)
            })
            .collect();
        let shown_ratios: Vec<String> = ratios.iter().map(|ratio| shown(*ratio, 3, 0)).collect();
        let judged: Vec<f64> = ratios.iter().flatten().copied().collect();
        let window = format!("{} to {}", FIT_PACKAGE.0, FIT_PACKAGE.1);
        let said = if judged.is_empty() {
            short.unjudged.push(format!("{name} (not read)"));
            "not read".to_owned()
        } else if judged.len() == ratios.len()
            && judged.iter().all(|ratio| within(*ratio, FIT_PACKAGE))
        {
            short.fits.push(name.to_owned());
            format!("fits in every phase ({window})")
        } else {
            short.nowhere.push(name.to_owned());
            format!("does not fit in every phase ({window})")
        };
        say!(out, "    {name:<40} {} x - {said}", shown_ratios.join(", "));
    }
}

fn say_regulators(out: &mut dyn Write, phases: &[Phase], short: &mut Short) {
    for (name, index, domain, base, load) in [
        ("VCCIA", T_IA, R_CORES, "PP0", Load::Cores),
        ("VCCGT", T_GT, R_GRAPHICS, "PP1", Load::Idle),
    ] {
        say!(out);
        if load == Load::Cores {
            say!(
                out,
                "  the IA regulator against the cores' PP0, in the cores phase:"
            );
        } else {
            say!(
                out,
                "  the GT regulator against the graphics' PP1, at idle - the probe puts no"
            );
            say!(out, "  load on the graphics, so this judges small figures:");
        }
        let at = |rates: &Rates, joules: f64| -> Option<(f64, f64)> {
            Some((rates.telemetry_at(index)? * joules, rates.rapl_at(domain)?))
        };
        let mut fitted = false;
        let mut read = false;
        for (joules, unit_name) in REGULATOR_UNITS {
            let level = if load == Load::Idle {
                idle_mean(phases, |rates| {
                    at(rates, joules)
                        .filter(|(_, msr)| *msr > 0.0)
                        .map(|(vr, msr)| vr / msr)
                })
            } else {
                phase(phases, load)
                    .and_then(|phase| at(&phase.rates, joules))
                    .filter(|(_, msr)| *msr > 0.0)
                    .map(|(vr, msr)| vr / msr)
            };
            read |= level.is_some();
            if level.is_some_and(|level| within(level, FIT_REGULATOR)) {
                fitted = true;
                short.fits.push(format!("{name} at {unit_name} a count"));
            }
            say!(
                out,
                "    {:<40} {}",
                format!("{name} @ {unit_name}:"),
                verdict(level, FIT_REGULATOR, base)
            );
            if load == Load::Cores {
                let vr = rise(phases, load, |rates| at(rates, joules).map(|(vr, _)| vr));
                let msr = rise(phases, load, |rates| rates.rapl_at(domain));
                let ratio = vr
                    .zip(msr.filter(|msr| *msr > 0.0))
                    .map(|(vr, msr)| vr / msr);
                say!(
                    out,
                    "    {:<40} {}",
                    format!("  its rise above idle @ {unit_name}:"),
                    verdict(ratio, FIT_REGULATOR, &format!("{base}'s rise"))
                );
            }
        }
        if !read {
            short
                .unjudged
                .push(format!("{name} (it or {base} not read)"));
        } else if !fitted {
            short.nowhere.push(name.to_owned());
        }
    }
}

/// A ratio judged against a window, with its distance from one.
fn verdict(ratio: Option<f64>, window: (f64, f64), against: &str) -> String {
    let Some(ratio) = ratio else {
        return "not read".to_owned();
    };
    let off = (ratio - 1.0) * 100.0;
    let fits = if within(ratio, window) {
        "fits"
    } else {
        "does not fit"
    };
    format!(
        "{ratio:.3} x {against} ({off:+.1} %) - {fits} ({} to {})",
        window.0, window.1
    )
}

fn within(ratio: f64, (low, high): (f64, f64)) -> bool {
    (low..=high).contains(&ratio)
}

/// A value right-aligned in `width` with `decimals`, or a dash.
fn shown(value: Option<f64>, decimals: usize, width: usize) -> String {
    match value {
        Some(value) if value.is_finite() => format!("{value:>width$.decimals$}"),
        _ => format!("{:>width$}", "-"),
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a run's counts, far inside what an f64 holds closely"
)]
fn float(value: u64) -> f64 {
    value as f64
}

fn length(count: usize) -> f64 {
    f64::from(u32::try_from(count).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A counter widened across its run-over adds the step modulo 2³².
    #[test]
    fn a_word_that_runs_over_is_widened() {
        let mut widened = Widened::default();
        widened.take(Some(u32::MAX - 1));
        widened.take(Some(3));
        assert_eq!(widened.total, Some(5));
        widened.take(None);
        assert_eq!(widened.total, Some(5));
    }

    #[test]
    fn a_ratio_is_judged_against_its_window() {
        assert_eq!(
            verdict(Some(1.0), FIT_PACKAGE, "the MSR's"),
            "1.000 x the MSR's (+0.0 %) - fits (0.95 to 1.05)"
        );
        assert_eq!(verdict(None, FIT_PACKAGE, "x"), "not read");
        assert_eq!(shown(None, 2, 5), "    -");
    }
}
