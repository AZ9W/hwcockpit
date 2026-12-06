// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `IntelMCHBAR`: the memory controller's register window (ADR-0187).
//!
//! Embedded since ADR-0187 (`modules::INTEL_MCHBAR`, its digest checked as
//! every module's). Read by the detailed hardware report with its tick
//! `--registers` (`hwcockpit_hw::probe::controller`) and by the probes in
//! `examples/`; never by the running service, which a test in `hwcockpitd`
//! holds (`only_the_detailed_run_names_the_memory_controller`).
//!
//! - **The calls are a private, closed set of its reads**: `Call`, and its
//!   `function` the only place a module function is named. The executor is
//!   private to this file.
//! - **Loading** reads PCI configuration space, so it is done under
//!   `Global\Access_PCI`, as the processor's other readings take it
//!   (`motherboard::bus_lock`). A read of the mapped window is a memory
//!   access and takes no lock; the module names none.
//!
//! # The module (`IntelMCHBAR.p`, release 0.2.11)
//!
//! - **Loads** on an x64 Intel processor whose family and model it names,
//!   Sandy Bridge (06_2Ah) to Nova Lake (lines 83-176 and 273-292), where
//!   00:00.0 is Intel's (lines 180-184), MCHBAR's enable bit is set in its
//!   register at 48h (lines 189-193) and the base it gives is not nought
//!   (lines 194-201). Its `main` reads those three configuration words and
//!   maps 32 KiB from that base, 64 KiB from Ice Lake-X and 128 KiB from
//!   Tiger Lake on (lines 203-212). It writes nothing.
//! - **Three ioctls, all reads:** `ioctl_read_dword` (lines 224-237) and
//!   `ioctl_read_qword` (lines 246-259), any aligned offset inside the
//!   mapped window, and `ioctl_get_mchbar_addr` (lines 268-271), the base.
//!   There is no write.
//!
//! The module lets any offset of the window be read. What is in a window of
//! memory-mapped registers is not settled by the module, and a register
//! that changes when it is read is not ruled out by anything at hand. So
//! this file reads only ranges a public Intel document gives for the
//! processor's generation ([`Generation::ranges`]); on any other processor
//! it reads nothing but the base.
//!
//! - **Ivy Bridge:** the address maps of the datasheet's memory controller
//!   and power control unit, the gaps they mark reserved included.
//! - **Meteor Lake:** the register document's tables were not at hand, only
//!   its contents - each register's name and offset - and one register's
//!   page. A range runs from the first register a part of the contents names
//!   to the end of its last, the offsets between them included, which the
//!   contents neither name nor mark reserved.
//!
//! Decoded is only what the document describes field by field
//! ([`Generation::registers`], [`Kind::Fields`]), with the section it is
//! in; a register whose name and offset alone were at hand is printed by
//! its name and not decoded ([`Kind::Named`]).

use std::path::Path;
use std::time::Duration;

use crate::HwError;
use crate::cpu::{Processor, Vendor};
use crate::modules::{self, Module, ModuleSource};
use crate::motherboard::bus_lock::BusLock;
use crate::pawnio::{Executor, Library, digest_of, verify_blob};

/// The module this file loads.
pub const MODULE: &Module = &modules::INTEL_MCHBAR;

/// How long the loading waits for `Global\Access_PCI`: for a run started
/// by hand, as `cpu::smu::PROBE_PATIENCE`.
pub const PATIENCE: Duration = Duration::from_secs(5);

/// The blob to load and where it came from: the file at `file`, held to the
/// embedded module's size and digest, or the embedded module as every module
/// is resolved (a replacement beside the program, else the embedded copy,
/// `Module::resolve`). Nothing that fails here reaches the driver.
fn blob(file: Option<&Path>) -> Result<(Vec<u8>, ModuleSource), HwError> {
    let Some(path) = file else {
        return MODULE.resolve();
    };
    let blob = std::fs::read(path)
        .map_err(|e| HwError::Access(format!("{} is not readable: {e}", path.display())))?;
    if blob.len() != MODULE.embedded().len() {
        return Err(HwError::Implausible(format!(
            "{} has {} bytes, release {} has {}",
            MODULE.name,
            blob.len(),
            modules::MODULE_RELEASE,
            MODULE.embedded().len()
        )));
    }
    verify_blob(&blob, MODULE.expected_sha256())?;
    let sha256 = digest_of(&blob);
    Ok((
        blob,
        ModuleSource::File {
            path: path.to_path_buf(),
            sha256,
        },
    ))
}

/// The module loaded into an executor of its own.
struct Loaded {
    executor: Executor<'static>,
    source: ModuleSource,
}

impl std::fmt::Debug for Loaded {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Loaded")
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

impl Loaded {
    /// Opens an executor and loads the module under `Global\Access_PCI` -
    /// the module's `main` reads configuration space.
    fn load(library: &'static Library, file: Option<&Path>) -> Result<Self, HwError> {
        let (blob, source) = blob(file)?;
        let mut executor = library.open_executor()?;
        let held = BusLock::acquire_pci(PATIENCE)?;
        let loaded = executor.load_module(&blob);
        drop(held);
        loaded?;
        Ok(Self { executor, source })
    }

    /// Calls `function` with `input` and wants `cells` cells back.
    ///
    /// Private to this file: it passes the function of one of its own
    /// `Call`s, and nothing else can.
    fn execute(
        &self,
        function: &'static str,
        input: &[u64],
        cells: usize,
    ) -> Result<Vec<u64>, HwError> {
        let mut out = vec![0u64; cells];
        let written = self.executor.execute(function, input, &mut out)?;
        if written < cells {
            return Err(HwError::Implausible(format!(
                "{function} gave {written} of {cells} cells"
            )));
        }
        Ok(out)
    }
}

/// A generation this file has a document for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Generation {
    /// Family 6, model 3Ah: the test machine's i7-3770K.
    IvyBridge,
    /// Family 6, model AAh: the notebook's Core Ultra 7 155H.
    MeteorLake,
}

impl Generation {
    /// The generation of `processor`, where this file has its document.
    pub fn of(processor: &Processor) -> Option<Self> {
        if processor.vendor != Vendor::Intel || processor.family != 6 {
            return None;
        }
        match processor.model {
            0x3A => Some(Self::IvyBridge),
            0xAA => Some(Self::MeteorLake),
            _ => None,
        }
    }

    /// The bytes the module maps for it (`IntelMCHBAR.p`, lines 203-208):
    /// 32 KiB before Ice Lake-X, 128 KiB from Tiger Lake on.
    pub fn window(self) -> u32 {
        match self {
            Self::IvyBridge => 0x8000,
            Self::MeteorLake => 0x2_0000,
        }
    }

    /// The document its ranges and registers are taken from.
    pub fn document(self) -> &'static str {
        match self {
            Self::IvyBridge => {
                "Intel, Desktop 3rd Generation Intel Core Processor Family Datasheet, \
                 Volume 2 of 2, document 326765-005 (November 2013)"
            }
            Self::MeteorLake => {
                "Intel, Intel Core Ultra Processors for H-series and U-series \
                 Platforms CFG and MEM Registers, ID 795258, version 002 (2024-07-29)"
            }
        }
    }

    /// The ranges read, each a table of the document.
    pub fn ranges(self) -> &'static [Range] {
        match self {
            Self::IvyBridge => IVY_BRIDGE_RANGES,
            Self::MeteorLake => METEOR_LAKE_RANGES,
        }
    }

    /// The registers decoded.
    pub fn registers(self) -> &'static [Register] {
        match self {
            Self::IvyBridge => IVY_BRIDGE_REGISTERS,
            Self::MeteorLake => METEOR_LAKE_REGISTERS,
        }
    }
}

/// A range of the window, start included, end not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    /// First offset.
    pub start: u32,
    /// First offset past it.
    pub end: u32,
    /// What the document calls it, and where.
    pub what: &'static str,
}

/// A register the document describes, and how it reads.
#[derive(Debug, Clone, Copy)]
pub struct Register {
    /// Its offset in the window.
    pub offset: u32,
    /// Its name in the document.
    pub name: &'static str,
    /// The section of the document that describes it.
    pub section: &'static str,
    /// How a reading of it is decoded.
    pub kind: Kind,
}

/// How a register reads.
#[derive(Debug, Clone, Copy)]
pub enum Kind {
    /// Fields the document describes, decoded from one reading.
    Fields(fn(u32) -> String),
    /// Named at this offset by the document's contents; its fields were
    /// not at hand, so it is not decoded.
    Named,
}

/// The ranges of Ivy Bridge: the address maps of the datasheet's tables
/// (document 326765-005).
const IVY_BRIDGE_RANGES: &[Range] = &[
    Range {
        start: 0x4000,
        end: 0x4390,
        what: "memory controller, channel 0 (table 2-16, section 2.13)",
    },
    Range {
        start: 0x4400,
        end: 0x4790,
        what: "memory controller, channel 1 (table 2-17, section 2.14)",
    },
    Range {
        start: 0x5000,
        end: 0x50FC,
        what: "memory controller, common (table 2-19, section 2.16)",
    },
    Range {
        start: 0x5880,
        end: 0x5D18,
        what: "power control unit (table 2-22, section 2.19)",
    },
];

/// The registers of Ivy Bridge the datasheet describes (document
/// 326765-005, sections as named).
const IVY_BRIDGE_REGISTERS: &[Register] = &[
    Register {
        offset: 0x4000,
        name: "TC_DBP_C0",
        section: "2.13.1",
        kind: Kind::Fields(ivy_bridge::bin_timings),
    },
    Register {
        offset: 0x4400,
        name: "TC_DBP_C1",
        section: "2.14.1",
        kind: Kind::Fields(ivy_bridge::bin_timings),
    },
    Register {
        offset: 0x5000,
        name: "MAD_CHNL",
        section: "2.16.1",
        kind: Kind::Fields(ivy_bridge::channels),
    },
    Register {
        offset: 0x5004,
        name: "MAD_DIMM_ch0",
        section: "2.16.2",
        kind: Kind::Fields(ivy_bridge::dimms),
    },
    Register {
        offset: 0x5008,
        name: "MAD_DIMM_ch1",
        section: "2.16.3",
        kind: Kind::Fields(ivy_bridge::dimms),
    },
    Register {
        offset: 0x58A0,
        name: "MEM_TRML_STATUS_REPORT",
        section: "2.19.3",
        kind: Kind::Fields(ivy_bridge::thermal_status),
    },
    Register {
        offset: 0x58A4,
        name: "MEM_TRML_TEMPERATURE_REPORT",
        section: "2.19.4",
        kind: Kind::Fields(ivy_bridge::temperatures),
    },
    Register {
        offset: 0x5948,
        name: "GT_PERF_STATUS",
        section: "2.19.6",
        kind: Kind::Fields(ivy_bridge::graphics_ratio),
    },
    Register {
        offset: 0x5998,
        name: "RP_STATE_CAP",
        section: "2.19.8",
        kind: Kind::Fields(ivy_bridge::graphics_capability),
    },
];

/// The ranges of Meteor Lake: from the first register each part of the
/// document's contents names to the end of its last (ID 795258, version
/// 002, "D0:F0 Host Bridge and DRAM Controller", the MCHBAR parts).
const METEOR_LAKE_RANGES: &[Range] = &[
    Range {
        start: 0x5824,
        end: 0x5F64,
        what: "power management, parts 1 and 2 (BIOS_POST_CODE to BCLK_FREQ)",
    },
    Range {
        start: 0x9618,
        end: 0x962C,
        what: "power management, part 3 (QCLK to NCLK)",
    },
    Range {
        start: 0xD800,
        end: 0xDA14,
        what: "memory controller, part 2 (MAD_INTER_CHANNEL to OS_TELEMETRY_CONTROL)",
    },
    Range {
        start: 0xE000,
        end: 0xE13C,
        what: "memory controller, part 3 (TC_PRE to TC_ACT)",
    },
    Range {
        start: 0xE40C,
        end: 0xE500,
        what: "memory controller, part 4 (TC_REFm to ECC_Inject_count)",
    },
    Range {
        start: 0x1_3D04,
        end: 0x1_3D48,
        what: "memory controller, part 1 (MEMSS_PMA_CR_MEM_CONFIG to MEMSS_PMA_CR_COUNTDOWN_TIMER)",
    },
];

/// A register of Meteor Lake the contents name, not decoded.
const fn named(offset: u32, name: &'static str, section: &'static str) -> Register {
    Register {
        offset,
        name,
        section,
        kind: Kind::Named,
    }
}

/// The registers of Meteor Lake printed by name (ID 795258, version 002):
/// one decoded, the page of `MEMSS_PMA_CR_BIOS_DATA` being the one at hand;
/// the others named by the contents, at the offsets they give, for a later
/// reading of their pages.
const METEOR_LAKE_REGISTERS: &[Register] = &[
    named(0x5918, "SA_PERF_STATUS", "PM part 2"),
    named(0x5938, "PACKAGE_POWER_SKU_UNIT", "PM part 1"),
    named(0x593C, "PACKAGE_ENERGY_STATUS", "PM part 1"),
    named(0x5948, "GT_PERF_STATUS", "PM part 2"),
    named(0x597C, "PP0_TEMPERATURE", "PM part 1"),
    named(0x5998, "RP_STATE_CAP", "PM part 2"),
    named(0x599C, "TEMPERATURE_TARGET", "PM part 2"),
    named(0x5F60, "BCLK_FREQ", "PM part 1"),
    named(0x9618, "QCLK", "PM part 3"),
    named(0xD800, "MAD_INTER_CHANNEL", "MC part 2"),
    named(0xD804, "MAD_INTRA_CH0", "MC part 2"),
    named(0xD808, "MAD_INTRA_CH1", "MC part 2"),
    named(0xD80C, "MAD_DIMM_CH0", "MC part 2"),
    named(0xD810, "MAD_DIMM_CH1", "MC part 2"),
    named(0xD840, "PWM_TOTAL_REQCOUNT", "MC part 2"),
    named(0xD858, "PWM_RDCAS_COUNT", "MC part 2"),
    named(0xD8A0, "PWM_WRCAS_COUNT", "MC part 2"),
    named(0xE424, "RANK_TEMPERATURE", "MC part 4"),
    named(0x1_3D04, "MEMSS_PMA_CR_MEM_CONFIG", "MC part 1"),
    Register {
        offset: 0x1_3D10,
        name: "MEMSS_PMA_CR_BIOS_DATA",
        section: "MC part 1",
        kind: Kind::Fields(meteor_lake::bios_data),
    },
];

/// Bits `high` to `low` of `value`, both included.
fn bits(value: u32, high: u32, low: u32) -> u32 {
    let width = high.saturating_sub(low).saturating_add(1);
    let mask = if width >= 32 {
        u32::MAX
    } else {
        (1u32 << width).wrapping_sub(1)
    };
    value.checked_shr(low).unwrap_or(0) & mask
}

/// Ivy Bridge's fields, as document 326765-005 gives them.
mod ivy_bridge {
    use super::bits;

    /// TC_DBP_Cx (sections 2.13.1, 2.14.1): tRCD 3:0, tRP 7:4, tCL 11:8,
    /// tWCL 15:12 and tRAS 23:16, each in DCLK cycles.
    pub(super) fn bin_timings(value: u32) -> String {
        format!(
            "tCL {} tRCD {} tRP {} tRAS {} tWCL {} (DCLK cycles)",
            bits(value, 11, 8),
            bits(value, 3, 0),
            bits(value, 7, 4),
            bits(value, 23, 16),
            bits(value, 15, 12)
        )
    }

    /// MAD_CHNL (section 2.16.1): the largest channel in 1:0, the middle in
    /// 3:2, the smallest in 5:4.
    pub(super) fn channels(value: u32) -> String {
        format!(
            "largest channel {}, middle {}, smallest {}",
            bits(value, 1, 0),
            bits(value, 3, 2),
            bits(value, 5, 4)
        )
    }

    /// MAD_DIMM_chx (sections 2.16.2, 2.16.3): DIMM A's size in 7:0 and
    /// DIMM B's in 15:8, in 256 MB; DIMM A select 16; ranks 17 (A) and 18
    /// (B), widths 19 (A) and 20 (B); rank interleave 21, enhanced
    /// interleave 22, ECC 25:24.
    pub(super) fn dimms(value: u32) -> String {
        let ranks = |bit: u32| {
            if bits(value, bit, bit) == 1 {
                "dual"
            } else {
                "single"
            }
        };
        let width = |bit: u32| {
            if bits(value, bit, bit) == 1 {
                "x16"
            } else {
                "x8"
            }
        };
        format!(
            "DIMM A {} MB {} rank {}, DIMM B {} MB {} rank {}, DIMM A is DIMM {}, \
             rank interleave {}, enhanced interleave {}, ECC {:02b}",
            bits(value, 7, 0).saturating_mul(256),
            ranks(17),
            width(19),
            bits(value, 15, 8).saturating_mul(256),
            ranks(18),
            width(20),
            bits(value, 16, 16),
            bits(value, 21, 21),
            bits(value, 22, 22),
            bits(value, 25, 24)
        )
    }

    /// MEM_TRML_STATUS_REPORT (section 2.19.3): two bits per rank, channel
    /// 0 in 7:0 and channel 1 in 15:8, 00 cold, 01 warm, 11 hot; double
    /// self refresh in 24.
    pub(super) fn thermal_status(value: u32) -> String {
        let rank = |at: u32| match bits(value, at.saturating_add(1), at) {
            0 => "cold",
            1 => "warm",
            3 => "hot",
            _ => "10b",
        };
        format!(
            "channel 0 ranks {} {} {} {}, channel 1 ranks {} {} {} {}, double self refresh {}",
            rank(0),
            rank(2),
            rank(4),
            rank(6),
            rank(8),
            rank(10),
            rank(12),
            rank(14),
            bits(value, 24, 24)
        )
    }

    /// MEM_TRML_TEMPERATURE_REPORT (section 2.19.4): each channel's highest
    /// temperature, in degrees Celsius, channel 0 in 7:0 and channel 1 in
    /// 15:8.
    pub(super) fn temperatures(value: u32) -> String {
        format!(
            "channel 0 at most {} °C, channel 1 at most {} °C",
            bits(value, 7, 0),
            bits(value, 15, 8)
        )
    }

    /// GT_PERF_STATUS (section 2.19.6): the graphics' current RP-state ratio
    /// in 15:8. The section gives no unit for it.
    pub(super) fn graphics_ratio(value: u32) -> String {
        format!(
            "graphics RP-state ratio {} (the section names no unit)",
            bits(value, 15, 8)
        )
    }

    /// RP_STATE_CAP (section 2.19.8): RP0 in 7:0, RP1 in 15:8, RPn in
    /// 23:16, each in 50 MHz. Read in 100 MHz as first written, the test
    /// machine's i7-3770K said RP0 2300 and RP1 1300 MHz; in 50 MHz its 23
    /// and 13 are 1150 and 650 MHz, the maximum and base frequency Intel
    /// states for that part's graphics
    /// (`docs/03-hardware/register-dumps/mchbar-i7-3770k-2026-10-20.txt`).
    pub(super) fn graphics_capability(value: u32) -> String {
        format!(
            "graphics RP0 {} MHz, RP1 {} MHz, RPn {} MHz",
            bits(value, 7, 0).saturating_mul(50),
            bits(value, 15, 8).saturating_mul(50),
            bits(value, 23, 16).saturating_mul(50)
        )
    }
}

/// Meteor Lake's fields, as ID 795258, version 002 gives them.
mod meteor_lake {
    use super::bits;

    /// MEMSS_PMA_CR_BIOS_DATA ("MemSS PMA BIOS data register", offset
    /// 13D10h, in the memory controller's part 1): the QCLK ratio locked by
    /// the memory subsystem in 7:0, "with reference of 33.33 MHz", and the
    /// gear that goes with it in 8, 0 for gear 2 and 1 for gear 4.
    pub(super) fn bios_data(value: u32) -> String {
        let ratio = bits(value, 7, 0);
        format!(
            "QCLK ratio {ratio}, {:.0} MHz at 33.33 MHz each, gear {}",
            f64::from(ratio) * 100.0 / 3.0,
            if bits(value, 8, 8) == 1 { 4 } else { 2 }
        )
    }
}

/// One call into `IntelMCHBAR` - and the only ones there are.
///
/// The module has three functions and all three are reads; of them the two
/// the probe needs. A quad word read is not needed: every register decoded
/// here is 32 bits wide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    /// `ioctl_read_dword`: four bytes at an aligned offset of the window
    /// (`IntelMCHBAR.p`, lines 224-237).
    ReadDword(u32),
    /// `ioctl_get_mchbar_addr`: the base the module mapped (lines 268-271).
    Address,
}

impl Call {
    /// The module function's name: the only place one is named.
    fn function(self) -> &'static str {
        match self {
            Self::ReadDword(_) => "ioctl_read_dword",
            Self::Address => "ioctl_get_mchbar_addr",
        }
    }

    /// Its input cells.
    fn input(self) -> Vec<u64> {
        match self {
            Self::ReadDword(offset) => vec![u64::from(offset)],
            Self::Address => Vec::new(),
        }
    }
}

/// Whether `offset` may be read on `generation`: aligned, and inside one of
/// its document's ranges. On a processor without a document nothing may.
///
/// # Errors
///
/// [`HwError::Access`] without a generation, for an offset not aligned to four
/// bytes, or for one outside the generation's ranges.
pub fn allowed(generation: Option<Generation>, offset: u32) -> Result<(), HwError> {
    let Some(generation) = generation else {
        return Err(HwError::Access(format!(
            "MCHBAR {offset:#06x}: no document at hand for this processor, nothing is read"
        )));
    };
    if !offset.is_multiple_of(4) {
        return Err(HwError::Access(format!(
            "MCHBAR {offset:#06x}: not aligned to four bytes"
        )));
    }
    if generation
        .ranges()
        .iter()
        .any(|range| (range.start..range.end).contains(&offset))
    {
        Ok(())
    } else {
        Err(HwError::Access(format!(
            "MCHBAR {offset:#06x}: outside the ranges of the document"
        )))
    }
}

/// `IntelMCHBAR`, loaded.
#[derive(Debug)]
pub struct Mchbar {
    loaded: Loaded,
    generation: Option<Generation>,
}

impl Mchbar {
    /// Loads the module - the embedded one, or the file at `file` where one
    /// is given and has the embedded one's size and digest - and keeps
    /// `generation` for every read: `None` reads nothing but the base.
    ///
    /// # Errors
    ///
    /// For a `file`: [`HwError::Access`] when it cannot be read,
    /// [`HwError::Implausible`] when its size is not the embedded module's,
    /// [`HwError::BlobMismatch`] when its digest is not. Then
    /// [`HwError::BusBusy`], [`HwError::BusRefused`] or [`HwError::Access`]
    /// without `Global\Access_PCI`, and [`HwError::Hresult`] when the driver
    /// will not open an executor or load the module.
    pub fn open(
        library: &'static Library,
        generation: Option<Generation>,
        file: Option<&Path>,
    ) -> Result<Self, HwError> {
        Ok(Self {
            loaded: Loaded::load(library, file)?,
            generation,
        })
    }

    /// Where the blob came from, with the digest of the bytes loaded.
    pub fn module_source(&self) -> &ModuleSource {
        &self.loaded.source
    }

    /// The physical base of the window, as the module mapped it.
    ///
    /// # Errors
    ///
    /// [`HwError::Hresult`] when the call into the module fails,
    /// [`HwError::Implausible`] when it gave no cell back.
    pub fn address(&self) -> Result<u64, HwError> {
        self.call(Call::Address)
    }

    /// Four bytes at `offset`, where [`allowed`] lets it be read.
    ///
    /// # Errors
    ///
    /// What [`allowed`] refuses, before the module is asked; then as
    /// [`Self::address`].
    pub fn read(&self, offset: u32) -> Result<u32, HwError> {
        allowed(self.generation, offset)?;
        let cell = self.call(Call::ReadDword(offset))?;
        Ok(u32::try_from(cell & 0xFFFF_FFFF).unwrap_or(u32::MAX))
    }

    fn call(&self, call: Call) -> Result<u64, HwError> {
        let cells = self.loaded.execute(call.function(), &call.input(), 1)?;
        cells
            .first()
            .copied()
            .ok_or_else(|| HwError::Access(format!("{} gave nothing", call.function())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every function of `IntelMCHBAR` of release 0.2.11, and whether it
    /// writes (`IntelMCHBAR.p`, lines 224, 246 and 268): none does.
    const MODULE_FUNCTIONS: [(&str, bool); 3] = [
        ("ioctl_read_dword", false),
        ("ioctl_read_qword", false),
        ("ioctl_get_mchbar_addr", false),
    ];

    /// Embedded once since ADR-0187, its blob in the folder the embedded ones
    /// come from (`cpu/calls.rs` holds that folder to the list).
    #[test]
    fn the_module_is_embedded_once() {
        assert_eq!(
            modules::EMBEDDED
                .iter()
                .filter(|module| module.name == "IntelMCHBAR")
                .count(),
            1
        );
        let blob = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("modules")
            .join("IntelMCHBAR.bin");
        assert!(blob.is_file(), "{}", blob.display());
    }

    /// A file given in place of the embedded module is held to its size and
    /// digest before the driver sees it: another file's bytes are refused,
    /// the release's own pass. Without a file the embedded one is taken.
    #[test]
    fn a_file_is_held_to_the_embedded_module() {
        let folder = std::env::temp_dir().join(format!("hwcockpit-mchbar-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let other = folder.join("other.bin");
        std::fs::write(&other, b"not the module").expect("written");
        assert!(blob(Some(&other)).is_err());
        let mut altered = MODULE.embedded().to_vec();
        if let Some(byte) = altered.last_mut() {
            *byte ^= 0xFF;
        }
        let same_size = folder.join("altered.bin");
        std::fs::write(&same_size, &altered).expect("written");
        assert!(matches!(
            blob(Some(&same_size)),
            Err(HwError::BlobMismatch { .. })
        ));
        let release = folder.join("IntelMCHBAR.bin");
        std::fs::write(&release, MODULE.embedded()).expect("written");
        let (bytes, source) = blob(Some(&release)).expect("the release's bytes pass");
        assert_eq!(bytes.len(), 13_332);
        assert!(matches!(source, ModuleSource::File { .. }));
        let (_, source) = blob(None).expect("the embedded module");
        assert_eq!(source, ModuleSource::Embedded);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Every call there is, by name and input - exhaustive by the match: a
    /// third would not compile here without a line - and each a function of
    /// the module that does not write.
    #[test]
    fn every_call_is_a_read_of_the_module() {
        for call in [Call::ReadDword(0x5004), Call::Address] {
            match call {
                Call::ReadDword(offset) => {
                    assert_eq!(call.function(), "ioctl_read_dword");
                    assert_eq!(call.input(), [u64::from(offset)]);
                }
                Call::Address => {
                    assert_eq!(call.function(), "ioctl_get_mchbar_addr");
                    assert_eq!(call.input(), [] as [u64; 0]);
                }
            }
            let known = MODULE_FUNCTIONS
                .iter()
                .find(|(name, _)| *name == call.function());
            assert_eq!(known.map(|(_, writes)| *writes), Some(false), "{call:?}");
        }
        assert!(MODULE_FUNCTIONS.iter().all(|(_, writes)| !writes));
    }

    /// Each generation's ranges are inside the module's window, aligned,
    /// in order and apart; each decoded register is inside one of them.
    #[test]
    fn the_ranges_fit_the_window_and_hold_the_registers() {
        for generation in [Generation::IvyBridge, Generation::MeteorLake] {
            let ranges = generation.ranges();
            for range in ranges {
                assert!(range.start < range.end, "{range:?}");
                assert!(range.end <= generation.window(), "{range:?}");
                assert_eq!(range.start % 4, 0, "{range:?}");
                assert_eq!(range.end % 4, 0, "{range:?}");
            }
            for pair in ranges.windows(2) {
                assert!(pair[0].end <= pair[1].start, "{pair:?}");
            }
            for register in generation.registers() {
                assert!(
                    allowed(Some(generation), register.offset).is_ok(),
                    "{generation:?} {}",
                    register.name
                );
            }
        }
    }

    /// Outside the ranges, unaligned, or on a processor without a document:
    /// refused before the module is asked.
    #[test]
    fn what_the_document_does_not_list_is_not_read() {
        let ivy = Some(Generation::IvyBridge);
        assert!(allowed(ivy, 0x5004).is_ok());
        assert!(allowed(ivy, 0x5006).is_err());
        assert!(allowed(ivy, 0x0000).is_err());
        assert!(allowed(ivy, 0x4390).is_err());
        assert!(allowed(ivy, 0x7FFC).is_err());
        assert!(allowed(ivy, 0x8000).is_err());
        assert!(allowed(None, 0x5004).is_err());
    }

    /// The generations are the two machines' and no other.
    #[test]
    fn a_generation_is_the_test_machine_s_or_the_notebook_s() {
        let processor = |vendor, family, model| Processor {
            vendor,
            family,
            model,
            package_thermal: true,
            brand: String::new(),
        };
        assert_eq!(
            Generation::of(&processor(Vendor::Intel, 6, 0x3A)),
            Some(Generation::IvyBridge)
        );
        assert_eq!(
            Generation::of(&processor(Vendor::Intel, 6, 0xAA)),
            Some(Generation::MeteorLake)
        );
        assert_eq!(Generation::of(&processor(Vendor::Intel, 6, 0x3C)), None);
        assert_eq!(Generation::of(&processor(Vendor::Amd, 6, 0x3A)), None);
        assert_eq!(Generation::of(&processor(Vendor::Intel, 0x18, 0x3A)), None);
    }

    #[test]
    fn bits_are_cut_as_written() {
        assert_eq!(bits(0xABCD_1234, 3, 0), 0x4);
        assert_eq!(bits(0xABCD_1234, 15, 8), 0x12);
        assert_eq!(bits(0xABCD_1234, 31, 0), 0xABCD_1234);
        assert_eq!(bits(0xABCD_1234, 31, 31), 1);
    }

    /// The reset values the datasheet gives decode to its own words:
    /// TC_DBP 00146666h is tRAS 20 and 6 for the other four (section
    /// 2.13.1).
    #[test]
    fn ivy_bridge_decodes_its_reset_values() {
        assert_eq!(
            ivy_bridge::bin_timings(0x0014_6666),
            "tCL 6 tRCD 6 tRP 6 tRAS 20 tWCL 6 (DCLK cycles)"
        );
        assert_eq!(
            ivy_bridge::channels(0x0000_0024),
            "largest channel 0, middle 1, smallest 2"
        );
        assert_eq!(
            ivy_bridge::temperatures(0x0000_2F2D),
            "channel 0 at most 45 °C, channel 1 at most 47 °C"
        );
        assert_eq!(
            ivy_bridge::graphics_capability(0x0007_0D17),
            "graphics RP0 1150 MHz, RP1 650 MHz, RPn 350 MHz"
        );
        assert!(ivy_bridge::dimms(0x0060_0010).starts_with("DIMM A 4096 MB single rank x8"));
    }

    /// The QCLK ratio counts 33.33 MHz; bit 8 is the gear.
    #[test]
    fn meteor_lake_decodes_the_qclk_ratio() {
        assert_eq!(
            meteor_lake::bios_data(0x0000_0030),
            "QCLK ratio 48, 1600 MHz at 33.33 MHz each, gear 2"
        );
        assert_eq!(
            meteor_lake::bios_data(0x0000_0118),
            "QCLK ratio 24, 800 MHz at 33.33 MHz each, gear 4"
        );
    }
}
