// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor, commit dc51e75bd97b15ce17ded0885e67bad47be0765b
//          LibreHardwareMonitorLib/Hardware/Cpu/IntelCpu.cs
//            - GetTjMaxFromMsr(), lines 544-556: TjMax from IA32_TEMPERATURE_TARGET,
//              called once, from the constructor (lines 39-259)
//            - Update(), lines 617-632: the package temperature, valid bit and
//              digital readout of IA32_PACKAGE_THERM_STATUS
//            - Update(), lines 585-607, 637-685 and 732-745: one sweep over
//              the cores for each quantity, which `per_core_sweep` makes one
//              visit to each core (ADR-0140)
//            - lines 28 and 799-804: the energy status registers, the
//              package's, the cores' (PP0), the graphics' (PP1), the
//              memory's (DRAM) and the platform's
//            - lines 482-488: the energy unit from MSR_RAPL_POWER_UNIT
//          LibreHardwareMonitorLib/Hardware/Gpu/IntelIntegratedGpu.cs
//            - lines 82-92 and 153-162: the graphics counter
//          LibreHardwareMonitorLib/PawnIo/IntelMsr.cs, lines 10-25: how the
//            module is called
//
//          The power limits, the power information, the time limited by
//          power and the turbo ratios are not in LibreHardwareMonitor; their
//          fields are Intel's (Software Developer's Manual, Vol. 3B and
//          Vol. 4, as cited at each).
//
//! Intel's processors (ADR-0179): the package's temperature and the
//! throttling point, the cores, and the energy registers `rapl.rs` reads.
//!
//! The processor reports how far it is below `TjMax`, not a temperature.
//! `TjMax` is bits 23:16 of `IA32_TEMPERATURE_TARGET` (`0x1A2`); the distance
//! is bits 22:16 of `IA32_PACKAGE_THERM_STATUS` (`0x1B1`), valid only while
//! bit 31 is set. So the reading can never exceed `TjMax`. Where the
//! processor starts to throttle is `TjMax` less the TCC offset, which counts
//! only where `MSR_PLATFORM_INFO` (`0xCE`) says it is programmable (bit 30),
//! and is then bits 29:24 of `0x1A2`.
//!
//! Both package registers describe the whole package, so on the single
//! socket machines this targets they may be read from any processor - no
//! thread affinity is set.
//!
//! # The cores' two clocks
//!
//! Each core's visit makes its clock while awake, `APERF` against `MPERF`,
//! and its effective clock, `APERF` over the wall time, sleep included
//! (`clocks` in `cpu.rs`). The window shows the clock while awake; the
//! effective clock is measured, for the probe and the diagnostic report,
//! and not offered as a sensor. From 2026-10-21 the window showed the
//! effective clock; on 2026-10-22 it was decided to go back, since on the
//! notebook's Core Ultra 7 155H it read 1 to 270 MHz at idle (measured on
//! 2026-10-22).
//!
//! # Where this parts company with LibreHardwareMonitor
//!
//! - **The TCC offset is read.** LibreHardwareMonitor ignores it; with one set,
//!   a processor throttles below `TjMax`, and the emergency rule is meant to
//!   step in exactly there (ADR-0020).
//! - **A `TjMax` of zero means no answer.** LibreHardwareMonitor would
//!   compute temperatures from it.
//! - **Intel is recognised by what CPUID says it has** - family 6 or later
//!   with package thermal management (`CPUID.06H:EAX` bit 6) - rather than by a
//!   model table. The registers are architectural; a table would leave out
//!   the next generation, as LibreHardwareMonitor's leaves out family 18.
//! - **The package's power limits, its power information and the turbo
//!   ratios are read** ([`ProcessorVendor::power_facts`]), and the time a
//!   power limit held a domain back (`rapl::LimitedTime`). LibreHardwareMonitor
//!   reads none of these registers. All of them are read; `0x610` is on the
//!   module's write list as well and is never written (`calls.rs`).
//! - **A core's voltage is bits 47:32 of `IA32_PERF_STATUS` alone**
//!   ([`volts`]). Where they read nought, LibreHardwareMonitor takes bits 15:0
//!   in their place (`IntelCpu.cs`, lines 737-739) - the field whose bits 15:8
//!   it reads as the core's ratio (line 673), not a voltage. Here a nought
//!   is no voltage.

use super::{
    CoreKinds, CoreReading, CoreVoltage, Counted, Limit, Loaded, ModuleRegisters, Opening,
    PackageStatus, PowerFacts, Processor, ProcessorVendor, Reading, Registers, RegulatorWords,
    ThrottleNow, Vendor, Vendored, clocks, cores,
};
use crate::HwError;
use crate::modules::{self, Module};
use crate::pawnio::Library;
use crate::rapl::{self, CounterRegisters, Domain};

/// The PawnIO module Intel's processors are read through.
pub(crate) const MODULE: &Module = &modules::INTEL_MSR;

/// `IA32_TEMPERATURE_TARGET`: `TjMax` and the TCC offset.
pub(super) const IA32_TEMPERATURE_TARGET: u32 = 0x1A2;

/// `IA32_PACKAGE_THERM_STATUS`: the package's distance to `TjMax`.
pub(super) const IA32_PACKAGE_THERM_STATUS: u32 = 0x1B1;

/// `IA32_THERM_STATUS`: the distance of **the core the read runs on**.
///
/// Which is why reading it needs somewhere to stand ([`cores`]). LHM 0.9.6
/// reads the same register the same way, `Hardware/Cpu/IntelCpu.cs:588`,
/// pinned through `PawnIo/IntelMsr.cs`.
pub(super) const IA32_THERM_STATUS: u32 = 0x19C;

/// `MSR_PLATFORM_INFO`: whether the TCC offset is programmable (bit 30), and
/// the ratio the processor runs at without turbo (bits 15:8).
pub(super) const MSR_PLATFORM_INFO: u32 = 0xCE;

/// `IA32_PERF_STATUS`: the voltage the cores are at, in bits 47:32.
///
/// Allowed by the module HardwareCockpit ships (`IntelMSR.p`, `is_allowed_msr_read`, and
/// the constant at line 23 of release 0.2.11).
pub(super) const IA32_PERF_STATUS: u32 = 0x198;

/// `IA32_MPERF`: counts at the processor's nominal rate while it is awake.
pub(super) const IA32_MPERF: u32 = 0xE7;

/// `IA32_APERF`: counts at the rate the core actually ran.
///
/// The pair is the only honest way to a clock: a core's frequency is not a
/// register one can read, it is how far the second counter got against the
/// first over a stretch of time. One reading gives nothing.
pub(super) const IA32_APERF: u32 = 0xE8;

/// `MSR_RAPL_POWER_UNIT`.
pub(crate) const MSR_RAPL_POWER_UNIT: u32 = 0x606;
/// `MSR_PKG_ENERGY_STATUS`.
pub(crate) const MSR_PKG_ENERGY_STATUS: u32 = 0x611;
/// `MSR_PP1_ENERGY_STATUS`: the graphics.
pub(crate) const MSR_PP1_ENERGY_STATUS: u32 = 0x641;
/// `MSR_PP0_ENERGY_STATUS`: the cores.
pub(crate) const MSR_PP0_ENERGY_STATUS: u32 = 0x639;
/// `MSR_DRAM_ENERGY_STATUS`: the memory.
pub(crate) const MSR_DRAM_ENERGY_STATUS: u32 = 0x619;
/// `MSR_PLATFORM_ENERGY_STATUS`: the platform - on the processors that count
/// it, the whole machine as the processor sees it.
pub(crate) const MSR_PLATFORM_ENERGY_STATUS: u32 = 0x64D;

/// `MSR_PKG_POWER_LIMIT`: the package's two power limits, PL1 and PL2, with
/// their windows, and the lock (`rapl::package_limits`). On the module's
/// write list as well (`IntelMSR.p`, line 91); read, never written.
pub(crate) const MSR_PKG_POWER_LIMIT: u32 = 0x610;
/// `MSR_PKG_PERF_STATUS`: how long a power limit held the package back.
pub(crate) const MSR_PKG_PERF_STATUS: u32 = 0x613;
/// `MSR_PKG_POWER_INFO`: the TDP, the range the first limit may be set in,
/// and its longest window (`rapl::package_info`).
pub(crate) const MSR_PKG_POWER_INFO: u32 = 0x614;
/// `MSR_DRAM_PERF_STATUS`: how long a power limit held the memory back.
pub(crate) const MSR_DRAM_PERF_STATUS: u32 = 0x61B;
/// `MSR_PP0_PERF_STATUS`: how long a power limit held the cores back.
pub(crate) const MSR_PP0_PERF_STATUS: u32 = 0x63B;
/// `MSR_TURBO_RATIO_LIMIT`: the highest ratio the cores may run at, one
/// byte per step (Intel SDM, Vol. 4, "Model-Specific Registers", the
/// tables of the processors from Nehalem on: bits 7:0 the most with one
/// core active, bits 15:8 with two, and so on).
pub(super) const MSR_TURBO_RATIO_LIMIT: u32 = 0x1AD;

/// Every model specific register this file and `rapl.rs` read through
/// `IntelMSR`, and no other: `Loaded::read_msr` refuses the rest. The tests
/// of `calls.rs` hold it to the module's read list (`IntelMSR.p`, lines
/// 70-87) and away from its mailboxes, `0x150`, `0x607` and `0x608`.
pub(super) const READS: &[u32] = &[
    IA32_TEMPERATURE_TARGET,
    IA32_PACKAGE_THERM_STATUS,
    IA32_THERM_STATUS,
    MSR_PLATFORM_INFO,
    IA32_PERF_STATUS,
    IA32_MPERF,
    IA32_APERF,
    MSR_RAPL_POWER_UNIT,
    MSR_PKG_ENERGY_STATUS,
    MSR_PP1_ENERGY_STATUS,
    MSR_PP0_ENERGY_STATUS,
    MSR_DRAM_ENERGY_STATUS,
    MSR_PLATFORM_ENERGY_STATUS,
    MSR_PKG_POWER_LIMIT,
    MSR_PKG_PERF_STATUS,
    MSR_PKG_POWER_INFO,
    MSR_DRAM_PERF_STATUS,
    MSR_PP0_PERF_STATUS,
    MSR_TURBO_RATIO_LIMIT,
];

/// What one ratio step is worth on Intel, in megahertz.
const BUS_MHZ: f32 = 100.0;

/// The divisor of the voltage field: 2^13 steps to the volt.
const VOLT_STEPS: f32 = 8192.0;

/// How [`CpuReadings`](super::CpuReadings) recognises and opens an Intel
/// processor.
pub(super) const OPENING: Opening = Opening {
    supports: supported,
    load,
    // Nothing is held while an Intel processor opens: its registers are
    // model specific, not behind a bus another process shares.
    hold: || Ok(None),
    open,
};

/// Whether this build reads an Intel processor's temperature.
pub(super) fn supported(processor: &Processor) -> bool {
    processor.vendor == Vendor::Intel && processor.family >= 6 && processor.package_thermal
}

/// Loads `IntelMSR`, and gives its registers and where its blob came from.
///
/// Shared within the crate: the energy counters (`rapl.rs`), the power of
/// the processor's graphics among them (`gpu::intel`, ADR-0024), are
/// registers of the same module.
pub(crate) fn load(library: &'static Library) -> Result<ModuleRegisters, HwError> {
    let loaded = Loaded::load(library, MODULE, READS)?;
    let source = loaded.module_source.clone();
    Ok((Box::new(IntelMsr(loaded)), source))
}

/// Opens an Intel processor: `TjMax` and the offset, read once (ADR-0020).
///
/// `Ok(None)` for a `TjMax` of nought, which is no answer.
fn open(_processor: &Processor, registers: &dyn Registers) -> Result<Option<Vendored>, HwError> {
    let target = registers.read_msr(IA32_TEMPERATURE_TARGET)?;
    let Some(tj_max) = tj_max(target) else {
        return Ok(None);
    };
    let platform = registers.read_msr(MSR_PLATFORM_INFO)?;
    let throttle = tj_max - f32::from(tcc_offset(target, platform));
    Ok(Some(Box::new(Intel {
        tj_max,
        throttle,
        last_counters: Vec::new(),
    })))
}

/// The register the energy unit is in and the one `domain` is counted in,
/// for `rapl.rs`: every domain on every Intel processor from family 6, one
/// unit register for all - whether or not it reports a package temperature.
pub(crate) fn energy_registers(processor: &Processor, domain: Domain) -> Option<CounterRegisters> {
    if processor.vendor != Vendor::Intel || processor.family < 6 {
        return None;
    }
    Some(CounterRegisters {
        unit: MSR_RAPL_POWER_UNIT,
        status: match domain {
            Domain::Package => MSR_PKG_ENERGY_STATUS,
            Domain::Graphics => MSR_PP1_ENERGY_STATUS,
            Domain::Cores => MSR_PP0_ENERGY_STATUS,
            Domain::Memory => MSR_DRAM_ENERGY_STATUS,
            Domain::Platform => MSR_PLATFORM_ENERGY_STATUS,
        },
    })
}

/// The register the unit is in and the one the time a power limit held
/// `domain` back is counted in, for `rapl.rs`: the package, the cores and
/// the memory (Intel SDM, Vol. 3B, "Package RAPL Domain", "PP0/PP1 RAPL
/// Domains", "DRAM RAPL Domain"); the graphics and the platform have no
/// such register. Not on the Silvermont and Airmont models, whose units this
/// build does not decode beyond the energy's.
pub(crate) fn limited_registers(processor: &Processor, domain: Domain) -> Option<CounterRegisters> {
    if processor.vendor != Vendor::Intel || processor.family < 6 || rapl::atom_counting(processor) {
        return None;
    }
    let status = match domain {
        Domain::Package => MSR_PKG_PERF_STATUS,
        Domain::Cores => MSR_PP0_PERF_STATUS,
        Domain::Memory => MSR_DRAM_PERF_STATUS,
        Domain::Graphics | Domain::Platform => return None,
    };
    Some(CounterRegisters {
        unit: MSR_RAPL_POWER_UNIT,
        status,
    })
}

/// The turbo ratio limits in megahertz, one per byte of
/// `MSR_TURBO_RATIO_LIMIT` from the lowest, up to the first byte that
/// reads nought.
///
/// What a byte stands for is the processor's: on the processors before the
/// hybrid ones, the first is the ratio with one core active, the second
/// with two, and so on; on others the bytes are groups whose sizes are in
/// `0x1AE`, a register the module does not let HardwareCockpit read. So the steps
/// are reported as steps, with no count of cores beside them.
pub(super) fn turbo_mhz(word: u64) -> Vec<f32> {
    word.to_le_bytes()
        .into_iter()
        .take_while(|ratio| *ratio != 0)
        .map(|ratio| f32::from(ratio) * BUS_MHZ)
        .collect()
}

/// An Intel processor, opened: what its registers said of `TjMax` and the
/// throttling point, and what each core's clock counters stood at.
#[derive(Debug, Clone, PartialEq)]
struct Intel {
    tj_max: f32,
    throttle: f32,
    /// What MPERF and APERF stood at the last time each core was asked,
    /// and when.
    ///
    /// A clock is a difference, so the first reading of a core produces no
    /// clock at all - it produces the pair the second one is measured
    /// against. Same order as `cores::all()`.
    last_counters: Vec<Option<Counted>>,
}

impl Intel {
    /// The ratio the processor runs at without turbo, from `MSR_PLATFORM_INFO`.
    ///
    /// The clock of a core is this ratio times the bus, times how far its
    /// APERF got against its MPERF. Without the ratio there is no clock, so
    /// a processor that will not give it gets none.
    fn base_ratio(registers: &dyn Registers) -> Option<u8> {
        let info = registers.read_msr(MSR_PLATFORM_INFO).ok()?;
        let ratio = u8::try_from((info >> 8) & 0xFF).ok()?;
        (ratio > 0).then_some(ratio)
    }
}

impl ProcessorVendor for Intel {
    fn module(&self) -> &'static str {
        MODULE.name
    }

    fn reading(&self) -> Reading {
        Reading::Package
    }

    fn read(&self, registers: &dyn Registers) -> Result<Option<f32>, HwError> {
        let status = registers.read_msr(IA32_PACKAGE_THERM_STATUS)?;
        Ok(therm_celsius(status, self.tj_max))
    }

    fn package_status(&self, registers: &dyn Registers) -> Result<Option<PackageStatus>, HwError> {
        let word = registers.read_msr(IA32_PACKAGE_THERM_STATUS)?;
        Ok(Some(PackageStatus {
            celsius: therm_celsius(word, self.tj_max),
            word,
        }))
    }

    fn limit(&self) -> Limit {
        Limit::Throttle(self.throttle)
    }

    fn tj_max(&self) -> Option<f32> {
        Some(self.tj_max)
    }

    fn tcc_offset(&self) -> Option<f32> {
        Some(self.tj_max - self.throttle)
    }

    fn throttle_now(&self, registers: &dyn Registers) -> Result<Option<ThrottleNow>, HwError> {
        let target = registers.read_msr(IA32_TEMPERATURE_TARGET)?;
        let platform_info = registers.read_msr(MSR_PLATFORM_INFO)?;
        Ok(Some(ThrottleNow {
            target,
            platform_info,
            tj_max: tj_max(target),
            tcc_offset: tcc_offset(target, platform_info),
        }))
    }

    fn follow_point(&mut self, new_tj_max: f32, new_throttle: f32) -> bool {
        if new_tj_max <= 0.0
            || (self.tj_max.to_bits() == new_tj_max.to_bits()
                && self.throttle.to_bits() == new_throttle.to_bits())
        {
            return false;
        }
        self.tj_max = new_tj_max;
        self.throttle = new_throttle;
        true
    }

    /// The power limit, the power information and the turbo ratios, each
    /// read by itself: a register the processor does not have faults, comes
    /// back as an error, and costs its own value alone. The two power
    /// registers are read in the unit register's units, and not at all on
    /// the Silvermont and Airmont models.
    fn power_facts(&self, registers: &dyn Registers, processor: &Processor) -> PowerFacts {
        let units = (!rapl::atom_counting(processor))
            .then(|| registers.read_msr(MSR_RAPL_POWER_UNIT).ok())
            .flatten();
        let decoded = |register: u32| {
            let units = units?;
            registers.read_msr(register).ok().map(|word| (word, units))
        };
        PowerFacts {
            limits: decoded(MSR_PKG_POWER_LIMIT)
                .map(|(word, units)| rapl::package_limits(word, units)),
            info: decoded(MSR_PKG_POWER_INFO).map(|(word, units)| rapl::package_info(word, units)),
            turbo_mhz: registers
                .read_msr(MSR_TURBO_RATIO_LIMIT)
                .map(turbo_mhz)
                .unwrap_or_default(),
        }
    }

    fn per_core(&self, registers: &dyn Registers) -> Vec<Option<f32>> {
        cores::all()
            .into_iter()
            .map(|core| {
                cores::on(core, || registers.read_msr(IA32_THERM_STATUS))
                    .ok()
                    .and_then(|status| therm_celsius(status, self.tj_max))
            })
            .collect()
    }

    fn per_core_voltage(&self, registers: &dyn Registers) -> Vec<Option<f32>> {
        cores::all()
            .into_iter()
            .map(|core| {
                cores::on(core, || registers.read_msr(IA32_PERF_STATUS))
                    .ok()
                    .and_then(volts)
            })
            .collect()
    }

    fn clocks_are_read(&self, registers: &dyn Registers) -> bool {
        Self::base_ratio(registers).is_some()
    }

    /// One visit to each core, four reads in it (ADR-0140): see
    /// [`CpuReadings::per_core_sweep`](super::CpuReadings::per_core_sweep).
    fn per_core_sweep(&mut self, registers: &dyn Registers) -> Vec<CoreReading> {
        let tj_max = self.tj_max;
        // Package wide, so asked once and from wherever the thread is.
        let nominal = Self::base_ratio(registers).map(|ratio| f32::from(ratio) * BUS_MHZ);

        let all = cores::all();
        if self.last_counters.len() != all.len() {
            self.last_counters = vec![None; all.len()];
        }

        all.into_iter()
            .enumerate()
            .map(|(at, core)| {
                let Ok(visit) = cores::on(core, || {
                    let therm = registers.read_msr(IA32_THERM_STATUS).ok();
                    let perf = registers.read_msr(IA32_PERF_STATUS).ok();
                    // The pair last and together, as close as two calls
                    // allow: both are counted by this core, and the clock is
                    // how far one got against the other.
                    let counters = nominal.and_then(|_| {
                        let mperf = registers.read_msr(IA32_MPERF).ok()?;
                        let aperf = registers.read_msr(IA32_APERF).ok()?;
                        Some(((mperf, aperf), std::time::Instant::now()))
                    });
                    Ok((therm, perf, counters))
                }) else {
                    return CoreReading::default();
                };
                let (therm, perf, taken) = visit;

                let kept = self.last_counters.get(at).copied().flatten();
                if let (Some(pair), Some(slot)) = (taken, self.last_counters.get_mut(at)) {
                    *slot = Some(pair);
                }
                // The effective clock beside it, for the probe and the
                // report: APERF over the wall time, sleep included. The
                // window shows the clock while awake (decided on
                // 2026-10-22).
                let (mhz, effective_mhz) = match (nominal, kept, taken) {
                    (Some(nominal), Some(before), Some(now)) => clocks(nominal, before, now),
                    _ => (None, None),
                };

                CoreReading {
                    celsius: therm.and_then(|status| therm_celsius(status, tj_max)),
                    volts: perf.and_then(volts),
                    mhz,
                    watts: None,
                    effective_mhz,
                }
            })
            .collect()
    }

    /// A temperature and the voltage the core is at; no power per core.
    fn core_kinds(&self) -> CoreKinds {
        CoreKinds {
            temperature: true,
            voltage: Some(CoreVoltage::Reported),
            power: false,
        }
    }

    /// No register of `IntelMSR` carries the regulator's telemetry.
    fn regulator(&self, _registers: &dyn Registers) -> Option<RegulatorWords> {
        None
    }

    /// Intel reports per core and has no chiplets.
    fn ccd_indices(&self) -> &[u8] {
        &[]
    }

    fn per_ccd(&self, _registers: &dyn Registers) -> Vec<Option<f32>> {
        Vec::new()
    }
}

/// The `IntelMSR` module, loaded into its own executor.
struct IntelMsr(Loaded);

impl Registers for IntelMsr {
    fn read_msr(&self, index: u32) -> Result<u64, HwError> {
        self.0.read_msr(index)
    }

    fn read_smn(&self, address: u32) -> Result<u32, HwError> {
        Err(HwError::Unsupported(format!(
            "SMN 0x{address:08X}: not an AMD processor"
        )))
    }
}

/// `TjMax` from `IA32_TEMPERATURE_TARGET`, bits 23:16; `None` for zero,
/// which is no answer.
pub(super) fn tj_max(target: u64) -> Option<f32> {
    let celsius = (target >> 16) & 0xFF;
    (celsius != 0).then(|| f32::from(u8::try_from(celsius).unwrap_or(u8::MAX)))
}

/// The voltage in an `IA32_PERF_STATUS` word: bits 47:32, in 8192ths.
///
/// `None` for nought, which is what a processor with nothing to say answers
/// - and nought volts is not a voltage a running core is at.
pub(super) fn volts(status: u64) -> Option<f32> {
    let steps = u16::try_from((status >> 32) & 0xFFFF).ok()?;
    let volts = f32::from(steps) / VOLT_STEPS;
    (volts > 0.0).then_some(volts)
}

/// The TCC offset: bits 29:24 of `IA32_TEMPERATURE_TARGET`, and only where
/// `MSR_PLATFORM_INFO` bit 30 says it is programmable. Zero otherwise.
///
/// Six bits. A seventh would only matter for an offset above 63 degrees.
pub(super) fn tcc_offset(target: u64, platform_info: u64) -> u8 {
    if platform_info & (1 << 30) == 0 {
        return 0;
    }
    u8::try_from((target >> 24) & 0x3F).unwrap_or(0)
}

/// A temperature from `IA32_PACKAGE_THERM_STATUS` or `IA32_THERM_STATUS`:
/// `TjMax` less the distance in bits 22:16, and `None` unless bit 31 says it
/// is valid.
///
/// One function because the two registers carry the same bits - the package
/// one answers for the whole package, the other for the core the read ran
/// on. That is the only difference between them.
///
/// Seven bits, as LibreHardwareMonitor and the manual read them. An eighth
/// would matter only for a distance above 127 degrees - below minus
/// seventeen on a processor with a `TjMax` of 110.
pub(super) fn therm_celsius(status: u64, tj_max: f32) -> Option<f32> {
    if status & (1 << 31) == 0 {
        return None;
    }
    let distance = u8::try_from((status >> 16) & 0x7F).unwrap_or(0);
    Some(tj_max - f32::from(distance))
}
