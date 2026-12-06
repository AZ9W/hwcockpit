// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor, commit dc51e75bd97b15ce17ded0885e67bad47be0765b
//          LibreHardwareMonitorLib/Hardware/Cpu/IntelCpu.cs
//            - lines 491-512: a domain is offered where its register reads
//            - lines 137-156: the Silvermont and Airmont models
//            - lines 482-488: the energy unit from MSR_RAPL_POWER_UNIT
//            - lines 700-712: power as the counted energy over the time
//              between two readings, never over less than 10 ms
//          LibreHardwareMonitorLib/Hardware/Cpu/Amd17Cpu.cs
//            - lines 165-178: the energy unit (bits 12:8 of MSR_PWR_UNIT)
//              and the package counter read on Zen
//          LibreHardwareMonitorLib/Hardware/Gpu/IntelIntegratedGpu.cs
//            - lines 82-92 and 153-162: the graphics counter
//
//! The energy counters of the processor (RAPL), as power.
//!
//! The processor counts the energy of its package and - on Intel - of its
//! graphics in model specific registers. A power is the difference of two
//! readings over the time between them; one reading alone is none. The
//! counters are 32 bits wide and run over within minutes, so the difference
//! is taken modulo 2³².
//!
//! The unit is in bits 12:8 of the unit register: 1/2ⁿ joule per count, or
//! 2ⁿ microjoule on the Silvermont and Airmont models, which count the other
//! way round.
//!
//! Read through the PawnIO module the processor's temperature already loads
//! (ADR-0020): `IntelMSR` or `AMDFamily17`, both of which list these
//! registers. PawnIO reads a register inside an exception handler, so a
//! processor that does not have one answers with an error rather than a
//! fault - and then there is simply no power.
//!
//! Which registers count which domain is each vendor's to say, in its own
//! file beside its temperature (`cpu/intel.rs`, `cpu/amd.rs`, ADR-0179);
//! what is made of them is the same for both, and is here.
//!
//! # The limits and the time spent at them (Intel)
//!
//! The unit register says more than the energy's unit: bits 3:0 are the
//! power unit, 1/2ⁿ watt, and bits 19:16 the time unit, 1/2ⁿ second. In
//! them the processor states the limits it holds its package to
//! (`MSR_PKG_POWER_LIMIT`, `0x610`), what it is designed for
//! (`MSR_PKG_POWER_INFO`, `0x614`), and how long a power limit has held
//! the package, the cores or the memory back (`MSR_PKG_PERF_STATUS`,
//! `0x613`; `MSR_PP0_PERF_STATUS`, `0x63B`; `MSR_DRAM_PERF_STATUS`,
//! `0x61B`). LibreHardwareMonitor reads none of them; the fields are Intel's,
//! Software Developer's Manual, Vol. 3B, chapter "Power and Thermal
//! Management", section "Platform Specific Power Management Support":
//! "RAPL Interfaces" for the unit register, "Package RAPL Domain" for the
//! other three, "PP0/PP1 RAPL Domains" and "DRAM RAPL Domain" for the
//! counters of the cores and the memory. All are read, none written: the
//! power limit is on the module's write list too, and HardwareCockpit's calls
//! cannot reach it (`cpu/calls.rs`).
//!
//! On the Silvermont and Airmont models, whose power and energy are counted
//! the other way round, none of this is decoded: their time unit has not
//! been checked against anything.

use std::time::Instant;

use crate::HwError;
use crate::cpu::{Processor, Registers, Vendor, amd, intel};
use crate::modules::ModuleSource;
use crate::pawnio::Library;

/// Shorter than this between two readings, and no power is worked out: the
/// counter moves in steps, and a sliver of time would make a step a spike.
pub(crate) const SHORTEST_SPAN_S: f64 = 0.01;

/// Longer than this between two readings, and no power is worked out
/// either: three of the longest cycle the configuration allows (10 s,
/// `general.cycle_ms`). A longer stretch is a gap - the machine asleep, the
/// sampling held up -, and across one the counter may have been reset; on
/// the Ryzen machine on 2026-10-21 a gap of about a minute gave a core
/// 980.7 W (`docs/03-hardware/cpu.md`, section "Package power").
pub(crate) const LONGEST_SPAN_S: f64 = 30.0;

/// Which energy is counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Domain {
    /// The whole processor package.
    Package,
    /// Its graphics (Intel only).
    Graphics,
    /// Its cores (Intel only).
    Cores,
    /// The memory attached to it (Intel only).
    Memory,
    /// The platform (Intel only).
    Platform,
}

/// One energy counter, read as watts.
pub struct EnergyCounter {
    registers: Box<dyn Registers>,
    status: u32,
    /// Joules per count.
    unit: f64,
    last: Option<(u32, Instant)>,
    module: &'static str,
    module_source: ModuleSource,
}

impl std::fmt::Debug for EnergyCounter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EnergyCounter")
            .field("status", &format_args!("0x{:X}", self.status))
            .field("unit", &self.unit)
            .field("module", &self.module)
            .finish_non_exhaustive()
    }
}

impl EnergyCounter {
    /// Opens the counter of `domain` on this processor.
    ///
    /// `Ok(None)` where there is none: another vendor, the graphics of an
    /// AMD processor, a family the module does not load on, or a unit that
    /// reads as nothing. An error where the module cannot be loaded or the
    /// register cannot be read - on a processor without it, for instance.
    ///
    /// # Errors
    ///
    /// [`HwError::Hresult`] when no executor can be opened or the vendor's
    /// module will not load, or a call into it fails; what
    /// [`Module::resolve`](crate::modules::Module::resolve) reports when the
    /// blob cannot be had; and what [`Registers::read_msr`] gives up with for
    /// the unit or the counter's register.
    pub fn open(
        library: &'static Library,
        processor: &Processor,
        domain: Domain,
    ) -> Result<Option<Self>, HwError> {
        let Some(at) = counted_at(processor, domain) else {
            return Ok(None);
        };
        let (registers, module_source) = match at.vendor {
            Vendor::Intel => intel::load(library)?,
            Vendor::Amd => amd::load(library)?,
            Vendor::Other => return Ok(None),
        };
        Self::with(
            registers,
            at.unit,
            at.status,
            processor,
            (at.module, module_source),
        )
    }

    /// The same, through the given registers - the real ones, or in tests a
    /// set of values.
    fn with(
        registers: Box<dyn Registers>,
        unit_register: u32,
        status: u32,
        processor: &Processor,
        (module, module_source): (&'static str, ModuleSource),
    ) -> Result<Option<Self>, HwError> {
        let unit = energy_unit(registers.read_msr(unit_register)?, processor);
        if unit <= 0.0 || !unit.is_finite() {
            return Ok(None);
        }
        let mut counter = Self {
            registers,
            status,
            unit,
            last: None,
            module,
            module_source,
        };
        // Once, to know the register answers - and to set where the counting
        // starts. A counter that reads nought has never counted since the
        // machine started: a domain the processor lists and does not meter
        // would otherwise be offered as a power of nought watts for ever.
        let raw = low_32(counter.registers.read_msr(status)?);
        if raw == 0 {
            return Ok(None);
        }
        counter.last = Some((raw, Instant::now()));
        Ok(Some(counter))
    }

    /// Watts since the last reading; `None` for the first one, for one
    /// sooner than 10 ms after it, and where the register cannot be read.
    pub fn read(&mut self) -> Option<f64> {
        let counted = low_32(self.registers.read_msr(self.status).ok()?);
        let now = Instant::now();
        let Some((before, then)) = self.last else {
            self.last = Some((counted, now));
            return None;
        };
        let seconds = now.duration_since(then).as_secs_f64();
        if seconds < SHORTEST_SPAN_S {
            return None;
        }
        self.last = Some((counted, now));
        watts(before, counted, self.unit, seconds)
    }

    /// The PawnIO module the counter is read through.
    #[must_use]
    pub fn module(&self) -> &'static str {
        self.module
    }

    /// Where that module's blob came from.
    #[must_use]
    pub fn module_source(&self) -> &ModuleSource {
        &self.module_source
    }

    /// Joules a count, as the unit register gave it when the counter was
    /// opened: what the telemetry's package energy is counted in as well
    /// (ADR-0184).
    #[must_use]
    pub fn joules_per_count(&self) -> f64 {
        self.unit
    }
}

/// The two registers a domain's counter is read from - its energy, or the
/// time a power limit held it back - as a vendor's file names them
/// (`cpu/intel.rs`, `cpu/amd.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CounterRegisters {
    /// The register the unit is in.
    pub(crate) unit: u32,
    /// The register the counter is in.
    pub(crate) status: u32,
}

/// The time a power limit held one domain back, read as a share of the
/// time between two readings (Intel).
///
/// The register counts, in the time unit of `MSR_RAPL_POWER_UNIT`, how long
/// the domain ran below what was asked of it because a power limit said so;
/// 32 bits, so the difference is taken modulo 2³² as the energy's is. A
/// share and not the count: the count started at some reset nobody knows
/// and runs over within weeks, and the question is "how much of the last
/// seconds", the way a power is the energy of the last seconds.
///
/// Unlike an energy counter, one that reads nought is offered: nought is
/// the count of a domain no limit has held back since the machine started,
/// which is the usual case on a desktop.
pub struct LimitedTime {
    registers: Box<dyn Registers>,
    status: u32,
    /// Seconds per count.
    unit: f64,
    last: Option<(u32, Instant)>,
    module: &'static str,
    module_source: ModuleSource,
}

impl std::fmt::Debug for LimitedTime {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LimitedTime")
            .field("status", &format_args!("0x{:X}", self.status))
            .field("unit", &self.unit)
            .field("module", &self.module)
            .finish_non_exhaustive()
    }
}

impl LimitedTime {
    /// Opens the counter of `domain` on this processor.
    ///
    /// `Ok(None)` where there is none: another vendor than Intel, the
    /// graphics or the platform, which have no such counter, and the
    /// Silvermont and Airmont models. An error where the module cannot be
    /// loaded or a register cannot be read - on a processor without it, for
    /// instance, whose read faults and comes back as an error.
    ///
    /// # Errors
    ///
    /// As [`EnergyCounter::open`], with Intel's module.
    pub fn open(
        library: &'static Library,
        processor: &Processor,
        domain: Domain,
    ) -> Result<Option<Self>, HwError> {
        let Some(at) = limited_at(processor, domain) else {
            return Ok(None);
        };
        let (registers, module_source) = intel::load(library)?;
        Self::with(registers, at.unit, at.status, (at.module, module_source)).map(Some)
    }

    /// The same, through the given registers.
    fn with(
        registers: Box<dyn Registers>,
        unit_register: u32,
        status: u32,
        (module, module_source): (&'static str, ModuleSource),
    ) -> Result<Self, HwError> {
        let unit = time_unit(registers.read_msr(unit_register)?);
        // Once, to know the register answers, and to set where the counting
        // starts.
        let raw = low_32(registers.read_msr(status)?);
        Ok(Self {
            registers,
            status,
            unit,
            last: Some((raw, Instant::now())),
            module,
            module_source,
        })
    }

    /// The share of the time since the last reading the domain was held
    /// back, in percent; `None` for one sooner than 10 ms after it, and
    /// where the register cannot be read.
    pub fn read(&mut self) -> Option<f64> {
        let counted = low_32(self.registers.read_msr(self.status).ok()?);
        let now = Instant::now();
        let Some((before, then)) = self.last else {
            self.last = Some((counted, now));
            return None;
        };
        let seconds = now.duration_since(then).as_secs_f64();
        if seconds < SHORTEST_SPAN_S {
            return None;
        }
        self.last = Some((counted, now));
        Some(share(before, counted, self.unit, seconds))
    }

    /// The PawnIO module the counter is read through.
    #[must_use]
    pub fn module(&self) -> &'static str {
        self.module
    }

    /// Where that module's blob came from.
    #[must_use]
    pub fn module_source(&self) -> &ModuleSource {
        &self.module_source
    }
}

/// Where the time a power limit held `domain` back is counted; `None` where
/// nothing counts it (`intel::limited_registers`).
fn limited_at(processor: &Processor, domain: Domain) -> Option<CountedAt> {
    let registers = intel::limited_registers(processor, domain)?;
    Some(CountedAt {
        vendor: Vendor::Intel,
        module: intel::MODULE.name,
        unit: registers.unit,
        status: registers.status,
    })
}

/// The share of `seconds` that `before` to `after` counts, in percent.
///
/// No more than all of it and no less than none: the counter and the clock
/// are read a moment apart, and a count a step ahead of the clock would
/// otherwise read as a little over the whole.
fn share(before: u32, after: u32, unit: f64, seconds: f64) -> f64 {
    (f64::from(after.wrapping_sub(before)) * unit / seconds * 100.0).clamp(0.0, 100.0)
}

/// Watts per count of a power field: 1/2ⁿ with n from bits 3:0 of the unit
/// register.
pub(crate) fn power_unit(units: u64) -> f64 {
    let n = (units & 0xF) as i32;
    1.0 / 2f64.powi(n)
}

/// Seconds per count of a time field: 1/2ⁿ with n from bits 19:16 of the
/// unit register.
pub(crate) fn time_unit(units: u64) -> f64 {
    let n = ((units >> 16) & 0xF) as i32;
    1.0 / 2f64.powi(n)
}

/// One of the package's two power limits, as `MSR_PKG_POWER_LIMIT` holds it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PowerLimit {
    /// The limit, in watts.
    pub watts: f64,
    /// The time window the package's power is averaged over against it, in
    /// seconds.
    pub window_s: f64,
    /// Whether the limit is enabled.
    pub enabled: bool,
    /// Whether the processor may go below the performance the operating
    /// system asked for to hold it ("clamping").
    pub clamped: bool,
}

/// `MSR_PKG_POWER_LIMIT` (`0x610`), decoded: the first limit (PL1), the
/// second (PL2), and whether the register is locked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PackageLimits {
    /// PL1, bits 14:0, enabled by bit 15, clamped by bit 16, its window in
    /// bits 23:17. `None` where the field reads nought.
    pub first: Option<PowerLimit>,
    /// PL2, bits 46:32, enabled by bit 47, clamped by bit 48, its window in
    /// bits 55:49. `None` where the field reads nought.
    pub second: Option<PowerLimit>,
    /// Bit 63: nothing can change the register until the next reset.
    pub locked: bool,
}

/// `MSR_PKG_POWER_INFO` (`0x614`), decoded; each field `None` where it
/// reads nought, which is a field the processor does not fill.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PackageInfo {
    /// The thermal specification power - the TDP -, bits 14:0, in watts.
    pub design_watts: Option<f64>,
    /// The least the first limit may be set to, bits 30:16, in watts.
    pub minimum_watts: Option<f64>,
    /// The most it may be set to, bits 46:32, in watts.
    pub maximum_watts: Option<f64>,
    /// The longest window it allows, bits 53:48, in seconds, encoded as the
    /// limits' windows are: 2^Y · (1 + Z/4) time units, Y the low five bits,
    /// Z the sixth. Read as a plain count of time units it came to 17.6 ms on
    /// the notebook's Core Ultra 7 155H, whose own first limit runs over
    /// 56 s; encoded so, the same field says 256 s (`docs/03-hardware/cpu.md`,
    /// section "Power limits, design power and turbo steps").
    pub maximum_window_s: Option<f64>,
}

/// The limit whose fields start at `shift`: 0 for the first, 32 for the
/// second. `None` for a limit of nought watts.
fn limit_at(word: u64, shift: u32, units: u64) -> Option<PowerLimit> {
    let field = word >> shift;
    let counts = field & 0x7FFF;
    if counts == 0 {
        return None;
    }
    Some(PowerLimit {
        watts: f64::from(u16::try_from(counts).unwrap_or(0)) * power_unit(units),
        window_s: window(field >> 17, units),
        enabled: field & (1 << 15) != 0,
        clamped: field & (1 << 16) != 0,
    })
}

/// A time window of the power limit register: 2^Y · (1 + Z/4) time units,
/// Y the low five bits of the seven, Z the two above them.
fn window(field: u64, units: u64) -> f64 {
    let y = (field & 0x1F) as i32;
    let z = f64::from(u8::try_from((field >> 5) & 0x3).unwrap_or(0));
    2f64.powi(y) * (1.0 + z / 4.0) * time_unit(units)
}

/// `MSR_PKG_POWER_LIMIT` in the units of `units` (`MSR_RAPL_POWER_UNIT`).
pub(crate) fn package_limits(word: u64, units: u64) -> PackageLimits {
    PackageLimits {
        first: limit_at(word, 0, units),
        second: limit_at(word, 32, units),
        locked: word & (1 << 63) != 0,
    }
}

/// `MSR_PKG_POWER_INFO` in the units of `units`.
pub(crate) fn package_info(word: u64, units: u64) -> PackageInfo {
    let watts = |shift: u32| {
        let counts = (word >> shift) & 0x7FFF;
        (counts != 0).then(|| f64::from(u16::try_from(counts).unwrap_or(0)) * power_unit(units))
    };
    let window = (word >> 48) & 0x3F;
    PackageInfo {
        design_watts: watts(0),
        minimum_watts: watts(16),
        maximum_watts: watts(32),
        maximum_window_s: (window != 0).then(|| self::window(window, units)),
    }
}

/// Where a domain's energy is counted on one processor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CountedAt {
    /// Whose module reads it: `IntelMSR` for Intel, `AMDFamily17` for AMD.
    vendor: Vendor,
    /// That module's name.
    module: &'static str,
    /// The register the energy unit is in.
    unit: u32,
    /// The register the energy is counted in.
    status: u32,
}

/// Which module and which two registers count `domain` on `processor`;
/// `None` where nothing does - another vendor, an Intel processor before
/// family 6, an AMD family the module does not load on, and every domain of
/// AMD but the package.
///
/// Split from [`EnergyCounter::open`], which loads the module, so that the
/// choice can be tested without one.
fn counted_at(processor: &Processor, domain: Domain) -> Option<CountedAt> {
    let (module, registers) = match processor.vendor {
        Vendor::Intel => (intel::MODULE, intel::energy_registers(processor, domain)?),
        Vendor::Amd => (amd::MODULE, amd::energy_registers(processor, domain)?),
        Vendor::Other => return None,
    };
    Some(CountedAt {
        vendor: processor.vendor,
        module: module.name,
        unit: registers.unit,
        status: registers.status,
    })
}

/// The counter: the low 32 bits of the register, and nothing above them.
fn low_32(raw: u64) -> u32 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the counter is the low 32 bits of the register by definition"
    )]
    let counted = raw as u32;
    counted
}

/// Joules per count, from the unit register.
fn energy_unit(power_unit: u64, processor: &Processor) -> f64 {
    if atom_counting(processor) {
        // Five bits, masked before the cast.
        let n = ((power_unit >> 8) & 0x1F) as i32;
        1.0e-6 * 2f64.powi(n)
    } else {
        joules_per_count(power_unit)
    }
}

/// Joules per count as every processor but the Silvermont and Airmont
/// models counts them: 1/2ⁿ, n in bits 12:8 of the unit register. Shared
/// with the cores' energy counters on AMD (`cpu/amd/visit.rs`).
pub(crate) fn joules_per_count(power_unit: u64) -> f64 {
    // Five bits, masked before the cast.
    let n = ((power_unit >> 8) & 0x1F) as i32;
    1.0 / 2f64.powi(n)
}

/// Silvermont (`0x37`, `0x4A`, `0x4D`, `0x5A`, `0x5D`) and Airmont (`0x4C`),
/// family 6.
pub(crate) fn atom_counting(processor: &Processor) -> bool {
    processor.vendor == Vendor::Intel
        && processor.family == 6
        && matches!(processor.model, 0x37 | 0x4A | 0x4D | 0x5A | 0x5D | 0x4C)
}

/// Watts from two counter values `seconds` apart, the counter having run
/// over at most once between them.
///
/// `None` across a gap longer than [`LONGEST_SPAN_S`], and where the count
/// is more than half the counter's range: no processor draws that within
/// the longest span - half the range is some 33 kJ at the coarsest unit -,
/// so such a count is a counter that went back, reset rather than run
/// over.
pub(crate) fn watts(before: u32, after: u32, unit: f64, seconds: f64) -> Option<f64> {
    let counted = after.wrapping_sub(before);
    if seconds > LONGEST_SPAN_S || counted > u32::MAX / 2 {
        return None;
    }
    Some(f64::from(counted) * unit / seconds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::amd::{
        MSR_AMD_PKG_ENERGY_STATUS as AMD_PACKAGE, MSR_AMD_RAPL_POWER_UNIT as AMD_UNIT,
    };
    use crate::cpu::intel::{
        MSR_DRAM_ENERGY_STATUS as INTEL_MEMORY, MSR_PKG_ENERGY_STATUS as INTEL_PACKAGE,
        MSR_PLATFORM_ENERGY_STATUS as INTEL_PLATFORM, MSR_PP0_ENERGY_STATUS as INTEL_CORES,
        MSR_PP1_ENERGY_STATUS as INTEL_GRAPHICS, MSR_RAPL_POWER_UNIT as INTEL_UNIT,
    };
    use std::sync::{Arc, Mutex};

    fn processor(vendor: Vendor, family: u32, model: u32) -> Processor {
        Processor {
            vendor,
            family,
            model,
            package_thermal: true,
            brand: String::new(),
        }
    }

    /// 0x0A0E03 is what a Core processor typically reports: n = 14, so a
    /// sixteen thousandth of a joule per count; Silvermont the other way.
    #[test]
    fn the_energy_unit_is_read_as_the_processor_counts() {
        assert_eq!(
            energy_unit(0x000A_0E03, &processor(Vendor::Intel, 6, 0xAA)),
            1.0 / 16384.0
        );
        assert_eq!(
            energy_unit(0x0000_0503, &processor(Vendor::Intel, 6, 0x37)),
            32.0e-6
        );
        // Zen: the same bits, the same way round - 15.3 microjoule at n = 16.
        assert_eq!(
            energy_unit(0x000A_1003, &processor(Vendor::Amd, 0x19, 0x21)),
            1.0 / 65536.0
        );
    }

    /// A second of 0.5 watts at 1/16384 joule a count is 8192 counts - also
    /// when the counter ran over on the way.
    #[test]
    fn power_is_energy_over_time_across_a_run_over() {
        let unit = 1.0 / 16384.0;
        assert_eq!(watts(1000, 1000 + 8192, unit, 1.0), Some(0.5));
        assert_eq!(watts(u32::MAX - 4095, 4096, unit, 1.0), Some(0.5));
    }

    /// A counter that went back - reset across a gap - and a gap itself give
    /// no power: the Ryzen machine's 980.7 W of 2026-10-21 was a count of
    /// nearly the whole range over about a minute.
    #[test]
    fn a_counter_that_went_back_or_a_gap_gives_no_power() {
        let unit = 1.0 / 65536.0;
        assert_eq!(watts(5_000_000, 4_000_000, unit, 1.0), None);
        assert_eq!(watts(1000, 1000 + 8192, unit, LONGEST_SPAN_S + 1.0), None);
        assert!(watts(1000, 1000 + 8192, unit, LONGEST_SPAN_S).is_some());
    }

    /// Registers that answer from a table, the counter moving on command.
    struct Table(Arc<Mutex<u64>>);

    impl Registers for Table {
        fn read_msr(&self, index: u32) -> Result<u64, HwError> {
            match index {
                INTEL_UNIT => Ok(0x000A_0E03),
                INTEL_PACKAGE => Ok(*self.0.lock().expect("lock")),
                other => Err(HwError::Access(format!("MSR 0x{other:X}"))),
            }
        }

        fn read_smn(&self, address: u32) -> Result<u32, HwError> {
            Err(HwError::Access(format!("SMN 0x{address:X}")))
        }
    }

    /// Only the low 32 bits count, the first reading after opening has a
    /// power, and one too soon after the last has none.
    #[test]
    fn a_counter_reads_watts_from_the_second_reading_on() {
        let value = Arc::new(Mutex::new(0xFFFF_0000_0000_1000));
        let mut counter = EnergyCounter::with(
            Box::new(Table(Arc::clone(&value))),
            INTEL_UNIT,
            INTEL_PACKAGE,
            &processor(Vendor::Intel, 6, 0xAA),
            ("IntelMSR", ModuleSource::Embedded),
        )
        .expect("opens")
        .expect("a counter");

        // Too soon: no power, and the start stays where it was.
        *value.lock().expect("lock") = 0xFFFF_0000_0000_2000;
        assert_eq!(counter.read(), None);

        std::thread::sleep(std::time::Duration::from_millis(20));
        let watts = counter.read().expect("a power");
        assert!(watts > 0.0 && watts.is_finite(), "{watts}");
    }

    /// A domain the processor lists and has never counted in - its register
    /// reads nought - is no counter, not a power of nought watts.
    #[test]
    fn a_counter_that_never_counted_is_none() {
        let value = Arc::new(Mutex::new(0xFFFF_0000_0000_0000));
        let none = EnergyCounter::with(
            Box::new(Table(Arc::clone(&value))),
            INTEL_UNIT,
            INTEL_PACKAGE,
            &processor(Vendor::Intel, 6, 0x3A),
            ("IntelMSR", ModuleSource::Embedded),
        )
        .expect("the register answers");
        assert!(none.is_none(), "the low 32 bits are nought");

        // And a register that does not answer at all is an error, as before.
        let refused = EnergyCounter::with(
            Box::new(Table(value)),
            INTEL_UNIT,
            INTEL_MEMORY,
            &processor(Vendor::Intel, 6, 0x3A),
            ("IntelMSR", ModuleSource::Embedded),
        );
        assert!(refused.is_err());
    }

    /// Only Intel's Silvermont and Airmont count in microjoules.
    #[test]
    fn only_those_atoms_count_the_other_way_round() {
        assert!(atom_counting(&processor(Vendor::Intel, 6, 0x4C)));
        assert!(!atom_counting(&processor(Vendor::Intel, 6, 0xAA)));
        assert!(!atom_counting(&processor(Vendor::Amd, 6, 0x37)));
    }

    /// What each vendor and domain is counted in, pinned before the cut of
    /// ADR-0179: Intel from family 6 every domain through `IntelMSR`, its
    /// own status register each and one unit register for all; AMD 17h to
    /// 1Ah the package alone, through `AMDFamily17`; nobody else anything.
    #[test]
    fn each_vendor_and_domain_is_counted_in_its_own_register() {
        let intel = |status: u32| {
            Some(CountedAt {
                vendor: Vendor::Intel,
                module: "IntelMSR",
                unit: 0x606,
                status,
            })
        };
        let amd = Some(CountedAt {
            vendor: Vendor::Amd,
            module: "AMDFamily17",
            unit: 0xC001_0299,
            status: 0xC001_029B,
        });
        let meteor_lake = processor(Vendor::Intel, 6, 0xAA);
        for (domain, expected) in [
            (Domain::Package, intel(0x611)),
            (Domain::Graphics, intel(0x641)),
            (Domain::Cores, intel(0x639)),
            (Domain::Memory, intel(0x619)),
            (Domain::Platform, intel(0x64D)),
        ] {
            assert_eq!(counted_at(&meteor_lake, domain), expected, "{domain:?}");
        }
        // Not asked whether it has package thermal management.
        let mut without_the_flag = processor(Vendor::Intel, 0x13, 0x01);
        without_the_flag.package_thermal = false;
        assert_eq!(counted_at(&without_the_flag, Domain::Package), intel(0x611));
        assert_eq!(
            counted_at(&processor(Vendor::Intel, 5, 0x2), Domain::Package),
            None
        );

        for family in 0x17..=0x1A {
            let zen = processor(Vendor::Amd, family, 0x01);
            assert_eq!(counted_at(&zen, Domain::Package), amd, "{family:#x}");
            for domain in [
                Domain::Graphics,
                Domain::Cores,
                Domain::Memory,
                Domain::Platform,
            ] {
                assert_eq!(counted_at(&zen, domain), None, "{family:#x} {domain:?}");
            }
        }
        for family in [0x15, 0x16, 0x1B] {
            assert_eq!(
                counted_at(&processor(Vendor::Amd, family, 0x01), Domain::Package),
                None,
                "{family:#x}"
            );
        }
        assert_eq!(
            counted_at(&processor(Vendor::Other, 6, 0xAA), Domain::Package),
            None
        );
    }

    /// The unit is bits 12:8 and nothing beside them; microjoules on all
    /// six Silvermont and Airmont models of Intel family 6 and nowhere else.
    #[test]
    fn the_energy_unit_is_five_bits_counted_by_vendor_and_model() {
        let core = processor(Vendor::Intel, 6, 0xAA);
        assert_eq!(energy_unit(0, &core), 1.0);
        assert_eq!(energy_unit(0x1F00, &core), 1.0 / 2f64.powi(31));
        assert_eq!(
            energy_unit(0xFFFF_E0FF, &core),
            1.0,
            "every bit but 12:8 set"
        );

        for model in [0x37, 0x4A, 0x4D, 0x5A, 0x5D, 0x4C] {
            let atom = processor(Vendor::Intel, 6, model);
            assert_eq!(energy_unit(0x0500, &atom), 32.0e-6, "{model:#x}");
            assert_eq!(energy_unit(0, &atom), 1.0e-6, "{model:#x}");
        }
        assert_eq!(
            energy_unit(0x0500, &processor(Vendor::Intel, 0x13, 0x37)),
            1.0 / 32.0,
            "the model number in another family"
        );
        for family in 0x17..=0x1A {
            assert_eq!(
                energy_unit(0x0500, &processor(Vendor::Amd, family, 0x37)),
                1.0 / 32.0,
                "{family:#x}"
            );
        }
    }

    /// Model specific registers from a table that may change, which write
    /// down what was asked.
    #[derive(Clone)]
    struct Words {
        msr: Arc<Mutex<std::collections::HashMap<u32, u64>>>,
        asked: Arc<Mutex<Vec<u32>>>,
    }

    impl Words {
        fn new(msr: &[(u32, u64)]) -> Self {
            Self {
                msr: Arc::new(Mutex::new(msr.iter().copied().collect())),
                asked: Arc::new(Mutex::new(Vec::new())),
            }
        }
    }

    impl Registers for Words {
        fn read_msr(&self, index: u32) -> Result<u64, HwError> {
            self.asked.lock().expect("the list").push(index);
            self.msr
                .lock()
                .expect("the table")
                .get(&index)
                .copied()
                .ok_or_else(|| HwError::Access(format!("MSR 0x{index:X}")))
        }

        fn read_smn(&self, address: u32) -> Result<u32, HwError> {
            Err(HwError::Access(format!("SMN 0x{address:X} asked")))
        }
    }

    /// Opens what `counted_at` names, through `words`, as `open` would.
    fn opened(
        words: &Words,
        processor: &Processor,
        domain: Domain,
    ) -> Result<Option<EnergyCounter>, HwError> {
        let at = counted_at(processor, domain).expect("counted");
        EnergyCounter::with(
            Box::new(words.clone()),
            at.unit,
            at.status,
            processor,
            (at.module, ModuleSource::Embedded),
        )
    }

    /// AMD's package counter: the unit register, then the counter, both
    /// model specific registers; the unit at n = 16; the same zero rule as
    /// Intel's, on the low 32 bits.
    #[test]
    fn an_amd_package_counter_opens_from_its_two_registers() {
        let zen = processor(Vendor::Amd, 0x19, 0x61);
        let words = Words::new(&[
            (AMD_UNIT, 0x000A_1003),
            (AMD_PACKAGE, 0xFFFF_FFFF_0000_0001),
        ]);
        let counter = opened(&words, &zen, Domain::Package)
            .expect("readable")
            .expect("a counter");
        assert_eq!(counter.unit, 1.0 / 65536.0);
        assert_eq!(counter.status, AMD_PACKAGE);
        assert_eq!(counter.module(), "AMDFamily17");
        assert_eq!(counter.last.map(|(raw, _)| raw), Some(1), "the low 32 bits");
        assert_eq!(
            *words.asked.lock().expect("the list"),
            [AMD_UNIT, AMD_PACKAGE]
        );

        let never = Words::new(&[
            (AMD_UNIT, 0x000A_1003),
            (AMD_PACKAGE, 0xFFFF_FFFF_0000_0000),
        ]);
        assert!(
            opened(&never, &zen, Domain::Package)
                .expect("readable")
                .is_none(),
            "nought in the low 32 bits has never counted"
        );

        let no_unit = Words::new(&[(AMD_PACKAGE, 1)]);
        assert!(opened(&no_unit, &zen, Domain::Package).is_err());
        let no_counter = Words::new(&[(AMD_UNIT, 0x000A_1003)]);
        assert!(opened(&no_counter, &zen, Domain::Package).is_err());
    }

    /// Intel's domains each open from the one unit register and their own
    /// counter, and each by the zero rule.
    #[test]
    fn each_intel_domain_opens_from_the_unit_and_its_own_counter() {
        let core = processor(Vendor::Intel, 6, 0xAA);
        for (domain, status) in [
            (Domain::Package, INTEL_PACKAGE),
            (Domain::Graphics, INTEL_GRAPHICS),
            (Domain::Cores, INTEL_CORES),
            (Domain::Memory, INTEL_MEMORY),
            (Domain::Platform, INTEL_PLATFORM),
        ] {
            let words = Words::new(&[(INTEL_UNIT, 0x000A_0E03), (status, 0x1234)]);
            let counter = opened(&words, &core, domain)
                .expect("readable")
                .expect("a counter");
            assert_eq!(counter.unit, 1.0 / 16384.0, "{domain:?}");
            assert_eq!(counter.status, status, "{domain:?}");
            assert_eq!(counter.module(), "IntelMSR");
            assert_eq!(
                *words.asked.lock().expect("the list"),
                [INTEL_UNIT, status],
                "{domain:?}"
            );

            let never = Words::new(&[(INTEL_UNIT, 0x000A_0E03), (status, 0)]);
            assert!(
                opened(&never, &core, domain).expect("readable").is_none(),
                "{domain:?}"
            );
        }

        // Silvermont, through the same registers, in microjoules.
        let atom = processor(Vendor::Intel, 6, 0x37);
        let words = Words::new(&[(INTEL_UNIT, 0x0000_0503), (INTEL_PACKAGE, 1)]);
        let counter = opened(&words, &atom, Domain::Package)
            .expect("readable")
            .expect("a counter");
        assert_eq!(counter.unit, 32.0e-6);
    }

    /// The unit register's other two fields: 1/2ⁿ W from bits 3:0, 1/2ⁿ s
    /// from bits 19:16 - 0x0A0E03 is an eighth of a watt and a 1024th of a
    /// second - and nothing beside them.
    #[test]
    fn the_power_and_time_units_are_their_own_four_bits() {
        assert_eq!(power_unit(0x000A_0E03), 1.0 / 8.0);
        assert_eq!(time_unit(0x000A_0E03), 1.0 / 1024.0);
        assert_eq!(power_unit(0xFFFF_FFF0), 1.0, "every bit but 3:0 set");
        assert_eq!(time_unit(0xFFF0_FFFF), 1.0, "every bit but 19:16 set");
        assert_eq!(power_unit(0xF), 1.0 / 32768.0);
        assert_eq!(time_unit(0xF_0000), 1.0 / 32768.0);
    }

    /// PL1 28 W over 28 s, enabled and clamped; PL2 64 W over 2.44 ms,
    /// enabled and clamped; locked. The window is 2^Y · (1 + Z/4) time
    /// units: Y = 14 and Z = 3 is 16384 · 1.75 / 1024 = 28 s.
    #[test]
    fn the_power_limit_register_is_two_limits_and_a_lock() {
        let limits = package_limits(0x8043_8200_00DD_80E0, 0x000A_0E03);
        assert_eq!(
            limits.first,
            Some(PowerLimit {
                watts: 28.0,
                window_s: 28.0,
                enabled: true,
                clamped: true,
            })
        );
        assert_eq!(
            limits.second,
            Some(PowerLimit {
                watts: 64.0,
                window_s: 2.5 / 1024.0,
                enabled: true,
                clamped: true,
            })
        );
        assert!(limits.locked);

        // The same limits, neither enabled nor clamped nor locked: the
        // three bits are read where they are and nowhere else.
        let bare = package_limits(0x0042_0200_00DC_00E0, 0x000A_0E03);
        let first = bare.first.expect("PL1");
        assert_eq!((first.watts, first.window_s), (28.0, 28.0));
        assert!(!first.enabled && !first.clamped);
        let second = bare.second.expect("PL2");
        assert_eq!(second.watts, 64.0);
        assert!(!second.enabled && !second.clamped);
        assert!(!bare.locked);

        // A field of nought watts is no limit.
        let none = package_limits(0x8000_0000_0000_0000, 0x000A_0E03);
        assert_eq!((none.first, none.second, none.locked), (None, None, true));
    }

    /// The power information: the TDP, the least and the most the first
    /// limit may be set to, the longest window - each field by itself, and
    /// nought where the processor fills none.
    #[test]
    fn the_power_information_is_four_fields_each_by_itself() {
        let full = package_info(0x0010_0200_0050_00E0, 0x000A_0E03);
        assert_eq!(full.design_watts, Some(28.0));
        assert_eq!(full.minimum_watts, Some(10.0));
        assert_eq!(full.maximum_watts, Some(64.0));
        assert_eq!(full.maximum_window_s, Some(64.0));

        // The notebook's Core Ultra 7 155H: 18 in the field, which is
        // 2^18 time units of 1/1024 s - not 18 of them, a window shorter than
        // the one its first limit runs over.
        let measured = package_info(0x0012_0000_0000_00E0, 0x000A_0E03);
        assert_eq!(measured.maximum_window_s, Some(256.0));

        // 77 W and nothing else, as a desktop processor may say.
        let only = package_info(0x268, 0x000A_0E03);
        assert_eq!(only.design_watts, Some(77.0));
        assert_eq!(
            (
                only.minimum_watts,
                only.maximum_watts,
                only.maximum_window_s
            ),
            (None, None, None)
        );
    }

    /// A second limited throughout is all of it; half the counts of the
    /// time unit's second are half; a run over on the way counts as the
    /// counts it ran; more than all is all.
    #[test]
    fn a_limited_time_is_a_share_of_the_time_between() {
        let unit = 1.0 / 1024.0;
        assert_eq!(share(0, 1024, unit, 1.0), 100.0);
        assert_eq!(share(100, 612, unit, 1.0), 50.0);
        assert_eq!(share(u32::MAX - 255, 256, unit, 1.0), 50.0);
        assert_eq!(share(0, 2048, unit, 1.0), 100.0, "never more than all");
        assert_eq!(share(7, 7, unit, 1.0), 0.0);
    }

    /// Intel's package, cores and memory each in their own register, under
    /// the one unit register; the graphics and the platform have none,
    /// AMD none at all, and the Silvermont and Airmont models are not read.
    #[test]
    fn each_limited_time_is_counted_in_its_own_register() {
        let meteor_lake = processor(Vendor::Intel, 6, 0xAA);
        let intel = |status: u32| {
            Some(CountedAt {
                vendor: Vendor::Intel,
                module: "IntelMSR",
                unit: 0x606,
                status,
            })
        };
        for (domain, expected) in [
            (Domain::Package, intel(0x613)),
            (Domain::Cores, intel(0x63B)),
            (Domain::Memory, intel(0x61B)),
            (Domain::Graphics, None),
            (Domain::Platform, None),
        ] {
            assert_eq!(limited_at(&meteor_lake, domain), expected, "{domain:?}");
        }
        for family in 0x17..=0x1A {
            assert_eq!(
                limited_at(&processor(Vendor::Amd, family, 0x21), Domain::Package),
                None
            );
        }
        assert_eq!(
            limited_at(&processor(Vendor::Intel, 6, 0x37), Domain::Package),
            None,
            "Silvermont"
        );
        assert_eq!(
            limited_at(&processor(Vendor::Intel, 5, 0x2), Domain::Package),
            None
        );
    }

    /// A limited time opens from the unit and its counter, nought included;
    /// a counter that faults is an error, and so is the unit's; a counter
    /// that stops answering later reads nothing and keeps its start.
    #[test]
    fn a_limited_time_opens_where_its_register_answers_nought_included() {
        let never = Words::new(&[(INTEL_UNIT, 0x000A_0E03), (0x63B, 0)]);
        let opened = LimitedTime::with(
            Box::new(never.clone()),
            INTEL_UNIT,
            0x63B,
            ("IntelMSR", ModuleSource::Embedded),
        )
        .expect("the register answers");
        assert_eq!(opened.unit, 1.0 / 1024.0);
        assert_eq!(opened.last.map(|(raw, _)| raw), Some(0));
        assert_eq!(*never.asked.lock().expect("the list"), [INTEL_UNIT, 0x63B]);

        // The Ivy Bridge case for the memory: the register faults.
        let faults = Words::new(&[(INTEL_UNIT, 0x000A_0E03)]);
        assert!(
            LimitedTime::with(
                Box::new(faults),
                INTEL_UNIT,
                0x61B,
                ("IntelMSR", ModuleSource::Embedded)
            )
            .is_err()
        );
        let no_unit = Words::new(&[(0x613, 5)]);
        assert!(
            LimitedTime::with(
                Box::new(no_unit),
                INTEL_UNIT,
                0x613,
                ("IntelMSR", ModuleSource::Embedded)
            )
            .is_err()
        );

        let words = Words::new(&[(INTEL_UNIT, 0x000A_0E03), (0x613, 0xFFFF_0000_0000_0400)]);
        let mut counter = LimitedTime::with(
            Box::new(words.clone()),
            INTEL_UNIT,
            0x613,
            ("IntelMSR", ModuleSource::Embedded),
        )
        .expect("opens");
        assert_eq!(
            counter.last.map(|(raw, _)| raw),
            Some(0x400),
            "the low 32 bits"
        );
        assert_eq!(counter.read(), None, "too soon");
        std::thread::sleep(std::time::Duration::from_millis(20));
        let percent = counter.read().expect("a share");
        assert_eq!(percent, 0.0, "nothing counted, nothing limited");
        words.msr.lock().expect("the table").remove(&0x613);
        assert_eq!(counter.read(), None);
        assert_eq!(counter.module(), "IntelMSR");
    }

    /// A counter whose register stops answering reads no power, and keeps
    /// the reading it had to measure against.
    #[test]
    fn a_counter_that_stops_answering_reads_nothing() {
        let core = processor(Vendor::Intel, 6, 0xAA);
        let words = Words::new(&[(INTEL_UNIT, 0x000A_0E03), (INTEL_PACKAGE, 0x1000)]);
        let mut counter = opened(&words, &core, Domain::Package)
            .expect("readable")
            .expect("a counter");
        words.msr.lock().expect("the table").remove(&INTEL_PACKAGE);
        assert_eq!(counter.read(), None);
        assert_eq!(counter.last.map(|(raw, _)| raw), Some(0x1000));
    }
}
