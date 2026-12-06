// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
//
// Source:  LibreHardwareMonitor, commit dc51e75bd97b15ce17ded0885e67bad47be0765b
//          LibreHardwareMonitorLib/Hardware/Cpu/Amd17Cpu.cs
//            - lines 186-190 and 273-277, constants 816-820: Tctl from SMN
//              0x00059800 and the 49 degree range offset
//            - constants 825-828: the energy unit register and the package
//              counter on Zen
//          LibreHardwareMonitorLib/PawnIo/AmdFamily17.cs, lines 7-11: how the
//            module is called
//          LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>)
//          LibreHardwareMonitorLib/Hardware/Cpu/Amd17Cpu.cs
//            - lines 669-720: the cores, one visit each, bound to the core
//              (`amd/visit.rs`)
//            - lines 433-449: P-state 0 for the nominal clock
//            - lines 562-619: the two counters read with the time, for the
//              effective clock (`amd/visit.rs`)
//            - lines 182-236 and 370-396: the regulator's voltages
//              (`amd/svi2.rs`)
//            - constants lines 823-830: the registers read per core
//
//! AMD's processors (ADR-0179): Tctl, the chiplets, the cores, the
//! regulator's voltages, and the energy registers `rapl.rs` reads.
//!
//! Families 17h to 1Ah report Tctl at SMN address `0x00059800`: bits 31:21 in
//! eighths of a degree, 49 degrees too high where bit 19 is set or bits 17:16
//! are both set. Tctl is what the processor's own limit and its fan control
//! refer to, so it is reported as it is - no Tdie offset is taken off. No
//! register reports that limit on Zen: it is a firmware setting. AMD states it
//! per part, and where `limits` names the part, that figure - in Tctl - is the
//! limit (ADR-0172); elsewhere the service decides what to assume (ADR-0020).
//!
//! Beside it, one temperature per chiplet where the model has them - Tdie,
//! and so not the same reference as the package's Tctl. They are in `ccd`
//! (ADR-0045, ADR-0046).
//!
//! The cores are read one by one, on every Zen (ADR-0183): each visited
//! once a sweep, standing on it as Intel's are, for the voltage it asks for,
//! the clock it ran at while awake and the power it drew (`amd/visit.rs`) -
//! and its effective clock, sleep included, measured for the probe and the
//! report and not offered as a sensor. The window shows the clock while
//! awake: from 2026-10-21 it showed the effective clock, and on 2026-10-22
//! it was decided to go back. No temperature per core: no
//! register `AMDFamily17` allows reports one.
//!
//! Beside them, for the package, the core and SoC voltage the board's
//! regulator reports, on the families and models the template names
//! (`amd/svi2.rs`).
//!
//! Every register here is a read the module allows, and none is written:
//! P-state 0 is on the module's write list as well, and is read through
//! `ioctl_read_msr` alone, which is all HardwareCockpit can call (`calls.rs`).

#[cfg(windows)]
mod ccd;
mod limits;
pub(super) mod svi2;
mod visit;

use super::{
    CoreKinds, CoreReading, CoreVoltage, Limit, Loaded, ModuleRegisters, Opening, PackageStatus,
    PowerFacts, Processor, ProcessorVendor, Reading, Registers, RegulatorWords, ThrottleNow,
    Vendor, Vendored, cores,
};
use crate::HwError;
use crate::modules::{self, Module};
use crate::motherboard::bus_lock::{BusLock, DEFAULT_TIMEOUT};
use crate::pawnio::Library;
use crate::rapl::{self, CounterRegisters, Domain};

/// The PawnIO module AMD's processors are read through.
pub(crate) const MODULE: &Module = &modules::AMD_FAMILY_17;

/// SMN address of Tctl on families 17h to 1Ah.
pub(super) const ZEN_REPORTED_TEMP_CTRL: u32 = 0x0005_9800;

/// What a PCI read returns when nothing answered.
pub(super) const PCI_ERROR_RESPONSE: u32 = 0xFFFF_FFFF;

/// `MSR_AMD_RAPL_POWER_UNIT`.
pub(crate) const MSR_AMD_RAPL_POWER_UNIT: u32 = 0xC001_0299;
/// `MSR_AMD_PKG_ENERGY_STATUS`.
pub(crate) const MSR_AMD_PKG_ENERGY_STATUS: u32 = 0xC001_029B;

/// The core's energy counter, `MSR_CORE_ENERGY_STAT`: read on the core it
/// counts, in the unit of [`MSR_AMD_RAPL_POWER_UNIT`].
pub(super) const MSR_CORE_ENERGY_STAT: u32 = 0xC001_029A;

/// The hardware P-state status, `MSR_HARDWARE_PSTATE_STATUS`: the frequency
/// ID, divisor and voltage ID the core runs at now - read on the core.
pub(super) const MSR_HARDWARE_PSTATE_STATUS: u32 = 0xC001_0293;

/// P-state 0's definition, `MSR_PSTATE_0`: its frequency is the nominal
/// clock the first of the two counters below counts at. On the module's
/// write list as well (`AMDFamily17.p`, line 134); read, never written.
pub(super) const MSR_PSTATE_0: u32 = 0xC001_0064;

/// `MPERF`'s read-only copy: counts at P0's frequency while the core is
/// awake ("P0 state counter", `Amd17Cpu.cs`, line 569).
pub(super) const MSR_MPERF_RO: u32 = 0xC000_00E7;

/// `APERF`'s read-only copy: counts at the frequency the core actually ran
/// ("C0 state counter", line 572).
pub(super) const MSR_APERF_RO: u32 = 0xC000_00E8;

/// Every model specific register this file reads, and no other: the energy
/// unit and the package's counter, and per core its energy counter, its
/// P-state status and the two read-only counters, with P-state 0 for the
/// nominal clock. `Loaded::read_msr` refuses the rest, and the tests of
/// `calls.rs` hold the list to the module's reads and away from its writes
/// but for P-state 0, which is read through the read (`AMDFamily17.p`,
/// lines 88-144).
pub(super) const READS: &[u32] = &[
    MSR_AMD_RAPL_POWER_UNIT,
    MSR_AMD_PKG_ENERGY_STATUS,
    MSR_CORE_ENERGY_STAT,
    MSR_HARDWARE_PSTATE_STATUS,
    MSR_PSTATE_0,
    MSR_MPERF_RO,
    MSR_APERF_RO,
];

/// How [`CpuReadings`](super::CpuReadings) recognises and opens an AMD
/// processor.
pub(super) const OPENING: Opening = Opening {
    supports: supported,
    load,
    hold,
    open,
};

/// Whether this build reads an AMD processor's temperature: the families
/// the module loads on (`AMDFamily17.p`, line 224).
pub(super) fn supported(processor: &Processor) -> bool {
    processor.vendor == Vendor::Amd && (0x17..=0x1A).contains(&processor.family)
}

/// Loads `AMDFamily17`, and gives its registers and where its blob came
/// from.
///
/// Shared within the crate: the energy the package counts is in a register
/// of the same module (`rapl.rs`).
pub(crate) fn load(library: &'static Library) -> Result<ModuleRegisters, HwError> {
    let loaded = Loaded::load(library, MODULE, READS)?;
    let source = loaded.module_source.clone();
    Ok((Box::new(AmdSmn(loaded)), source))
}

/// The bus lock, taken patiently, for the first reads.
///
/// An AMD processor's temperature is read through PCI configuration space,
/// under a lock any process may hold. The first reads happen once, when the
/// processor is opened: losing them to a process mid-update would leave the
/// emergency rule without a source for the whole run, and the chiplets counted
/// as absent (ADR-0020, ADR-0046). So the lock is taken patiently and held
/// across them. A named mutex is taken again at once by the thread that holds
/// it, so `read_smn` still takes it for every read, as it must - and gets it.
fn hold() -> Result<Option<BusLock>, HwError> {
    Ok(Some(BusLock::acquire_pci_patiently()?))
}

/// Opens an AMD processor: settles which chiplets answer.
///
/// Never `Ok(None)` by itself - whether Tctl says anything is the first
/// reading's to say.
#[expect(
    clippy::unnecessary_wraps,
    reason = "the signature every vendor's `open` has; Intel's can fail"
)]
fn open(processor: &Processor, registers: &dyn Registers) -> Result<Option<Vendored>, HwError> {
    let layout = ccd::layout(processor.family, processor.model);
    let ccds = layout.map_or_else(Vec::new, |layout| answering_ccds(registers, layout));
    Ok(Some(Box::new(Amd {
        layout,
        ccds,
        stated: limits::stated_limit(&processor.brand),
        family: processor.family,
        planes: svi2::planes(processor.family, processor.model),
        kept: Vec::new(),
    })))
}

/// The register the energy unit is in and the one `domain` is counted in,
/// for `rapl.rs`: the package alone, on the families the module loads on.
pub(crate) fn energy_registers(processor: &Processor, domain: Domain) -> Option<CounterRegisters> {
    (domain == Domain::Package && supported(processor)).then_some(CounterRegisters {
        unit: MSR_AMD_RAPL_POWER_UNIT,
        status: MSR_AMD_PKG_ENERGY_STATUS,
    })
}

/// Which chiplets answer, asked once when the processor is opened.
///
/// The table's limit is a limit and never a count (ADR-0046): a model
/// that can have eight may have two. Asking costs one read per possible
/// chiplet, once, and the alternative is to report chiplets a machine
/// does not have - which is how the sixth fan channel of an NCT6779D
/// came to look like a fan standing still.
///
/// A read that failed is not a chiplet. Neither is one that answered all
/// ones, nor one whose word says it is not valid; `ccd::celsius` knows
/// the difference between the three.
fn answering_ccds(registers: &dyn Registers, layout: ccd::Layout) -> Vec<u8> {
    (0..layout.limit)
        .filter(|index| chiplet(registers, layout, *index).is_some())
        .collect()
}

/// One chiplet, read now.
fn chiplet(registers: &dyn Registers, layout: ccd::Layout, index: u8) -> Option<f32> {
    registers
        .read_smn(ccd::address(layout, index))
        .ok()
        .and_then(ccd::celsius)
}

/// An AMD processor, opened: its chiplets' layout where the table names
/// the model, the chiplets that answered then, and the limit AMD states for
/// the part.
#[derive(Debug, Clone, PartialEq)]
struct Amd {
    layout: Option<ccd::Layout>,
    /// The chiplets that answered when this was opened, in index order.
    ///
    /// Settled once and asked for rather than assumed (ADR-0046): the table
    /// gives an upper bound, the machine gives the number. Empty on any
    /// model the table does not name.
    ccds: Vec<u8>,
    /// The limit AMD states for this part, in Tctl (`limits`, ADR-0172):
    /// `None` for a part the table does not name.
    stated: Option<f32>,
    /// The family, which says how a P-state word names its frequency.
    family: u32,
    /// Where the regulator's words are, on a model the template names
    /// (`svi2`); `None` elsewhere.
    planes: Option<svi2::Planes>,
    /// What each core's counters stood at the last time it was visited, in
    /// the order of `cores::all()`.
    kept: Vec<visit::Kept>,
}

impl Amd {
    /// P-state 0's clock in megahertz, which the first counter counts at:
    /// package wide, so asked once a sweep and from wherever the thread is.
    fn nominal(&self, registers: &dyn Registers) -> Option<f32> {
        let word = registers.read_msr(MSR_PSTATE_0).ok()?;
        visit::operating_mhz(word, self.family)
    }
}

impl ProcessorVendor for Amd {
    fn module(&self) -> &'static str {
        MODULE.name
    }

    fn reading(&self) -> Reading {
        Reading::Tctl
    }

    fn read(&self, registers: &dyn Registers) -> Result<Option<f32>, HwError> {
        let raw = registers.read_smn(ZEN_REPORTED_TEMP_CTRL)?;
        Ok(tctl_celsius(raw))
    }

    /// Tctl has no status word beside it.
    fn package_status(&self, _registers: &dyn Registers) -> Result<Option<PackageStatus>, HwError> {
        Ok(None)
    }

    /// No register reports the limit on Zen (ADR-0020): AMD's figure for the
    /// part where `limits` has one (ADR-0172), and otherwise none.
    fn limit(&self) -> Limit {
        self.stated.map_or(Limit::Unreported, Limit::Stated)
    }

    fn tj_max(&self) -> Option<f32> {
        None
    }

    fn tcc_offset(&self) -> Option<f32> {
        None
    }

    fn throttle_now(&self, _registers: &dyn Registers) -> Result<Option<ThrottleNow>, HwError> {
        Ok(None)
    }

    /// Nothing to follow: AMD reports neither `TjMax` nor a throttling point.
    fn follow_point(&mut self, _tj_max: f32, _throttle: f32) -> bool {
        false
    }

    /// No temperature per core: no register the module allows reports one.
    fn per_core(&self, _registers: &dyn Registers) -> Vec<Option<f32>> {
        Vec::new()
    }

    /// The voltage each core asks for, read standing on it.
    fn per_core_voltage(&self, registers: &dyn Registers) -> Vec<Option<f32>> {
        cores::all()
            .into_iter()
            .map(|core| {
                cores::on(core, || registers.read_msr(MSR_HARDWARE_PSTATE_STATUS))
                    .ok()
                    .and_then(visit::requested_volts)
            })
            .collect()
    }

    /// Where P-state 0 names a frequency, the counters have one to be
    /// measured against.
    fn clocks_are_read(&self, registers: &dyn Registers) -> bool {
        self.nominal(registers).is_some()
    }

    /// One visit to each core, four or five reads in it (ADR-0140,
    /// ADR-0183): the energy counter, the P-state status and the two
    /// counters, each by itself; see `visit.rs` for what is made of them.
    fn per_core_sweep(&mut self, registers: &dyn Registers) -> Vec<CoreReading> {
        // Package wide, so asked once and from wherever the thread is.
        let nominal = self.nominal(registers);
        let unit = registers
            .read_msr(MSR_AMD_RAPL_POWER_UNIT)
            .ok()
            .map(rapl::joules_per_count)
            .filter(|unit| *unit > 0.0 && unit.is_finite());

        let all = cores::all();
        if self.kept.len() != all.len() {
            self.kept = vec![visit::Kept::default(); all.len()];
        }

        all.into_iter()
            .enumerate()
            .map(|(at, core)| {
                let taken = cores::on(core, || {
                    let energy = unit.and_then(|_| {
                        let raw = registers.read_msr(MSR_CORE_ENERGY_STAT).ok()?;
                        Some((low_32(raw), std::time::Instant::now()))
                    });
                    let status = registers.read_msr(MSR_HARDWARE_PSTATE_STATUS).ok();
                    // The pair last and together, as close as two calls
                    // allow: both are counted by this core, and the clock is
                    // how far one got against the other.
                    let counters = nominal.and_then(|_| {
                        let mperf = registers.read_msr(MSR_MPERF_RO).ok()?;
                        let aperf = registers.read_msr(MSR_APERF_RO).ok()?;
                        Some(((mperf, aperf), std::time::Instant::now()))
                    });
                    Ok(visit::Visit {
                        status,
                        energy,
                        counters,
                    })
                })
                // A core the thread could not be bound to answered nothing.
                .unwrap_or_default();
                let Some(slot) = self.kept.get_mut(at) else {
                    return CoreReading::default();
                };
                let (made, kept) = visit::make(*slot, taken, nominal, unit);
                *slot = kept;
                CoreReading {
                    celsius: None,
                    volts: made.requested_volts,
                    mhz: made.mhz,
                    watts: made.watts,
                    effective_mhz: made.effective_mhz,
                }
            })
            .collect()
    }

    /// The voltage each core asks for and its power; no temperature.
    fn core_kinds(&self) -> CoreKinds {
        CoreKinds {
            temperature: false,
            voltage: Some(CoreVoltage::Requested),
            power: true,
        }
    }

    /// The regulator's words, on a model the template names.
    fn regulator(&self, registers: &dyn Registers) -> Option<RegulatorWords> {
        self.planes.map(|planes| svi2::read(registers, planes))
    }

    /// None of them: `AMDFamily17` allows no power limit or turbo register
    /// (`AMDFamily17.p`, lines 88-129).
    fn power_facts(&self, _registers: &dyn Registers, _processor: &Processor) -> PowerFacts {
        PowerFacts::default()
    }

    fn ccd_indices(&self) -> &[u8] {
        &self.ccds
    }

    fn per_ccd(&self, registers: &dyn Registers) -> Vec<Option<f32>> {
        let Some(layout) = self.layout else {
            return Vec::new();
        };
        self.ccds
            .iter()
            .map(|index| chiplet(registers, layout, *index))
            .collect()
    }
}

/// The `AMDFamily17` module, loaded into its own executor.
struct AmdSmn(Loaded);

impl Registers for AmdSmn {
    /// Reads a register the module lists (`AMDFamily17.p`, lines 88-150,
    /// release 0.2.11) - the energy counters among them.
    fn read_msr(&self, index: u32) -> Result<u64, HwError> {
        self.0.read_msr(index)
    }

    #[expect(
        clippy::map_err_ignore,
        reason = "the word is masked to 32 bits just before, so the conversion cannot fail, and its error would say nothing"
    )]
    fn read_smn(&self, address: u32) -> Result<u32, HwError> {
        // The index register is shared with every other process on the machine;
        // without the lock, somebody else's index could land between this
        // module's and the read (`bus_lock.rs`).
        let _lock = BusLock::acquire_pci(DEFAULT_TIMEOUT)?;
        let Some(word) = self.0.read_smn(address)? else {
            return Err(HwError::Access(format!(
                "SMN 0x{address:08X}: no value returned"
            )));
        };
        u32::try_from(word & 0xFFFF_FFFF)
            .map_err(|_| HwError::Implausible(format!("SMN 0x{address:08X}: value out of range")))
    }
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

/// Tctl from the SMN word at `0x00059800`: bits 31:21 in eighths of a degree,
/// less 49 where bit 19 is set or bits 17:16 are both set. `None` for the
/// all-ones answer of a PCI read that nothing answered.
pub(super) fn tctl_celsius(raw: u32) -> Option<f32> {
    if raw == PCI_ERROR_RESPONSE {
        return None;
    }
    let eighths = u16::try_from(raw >> 21).unwrap_or(0);
    let mut celsius = f32::from(eighths) * 0.125;
    if raw & (1 << 19) != 0 || raw & 0x3_0000 == 0x3_0000 {
        celsius -= 49.0;
    }
    Some(celsius)
}
