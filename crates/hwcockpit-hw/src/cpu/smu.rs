// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
//
// Source:  LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>)
//          LibreHardwareMonitorLib/Hardware/RyzenSMU.cs
//            - lines 19-145: the four table layouts and the word each value
//              is at; of them the six quantities ADR-0183 names are taken
//            - lines 154-173: the code name, then one resolve, at the start
//            - lines 230-266: the table copied, then read, and tried a second
//              time where its first word is nought
//            - lines 268-386: the table's size per code name and version
//            - lines 396-438: the code names' numbers
//          LibreHardwareMonitorLib/PawnIo/RyzenSmu.cs, lines 30-82: the four
//            module functions, the resolve, the copy and the read each under
//            Global\Access_PCI
//          LibreHardwareMonitorLib/Hardware/Cpu/Amd17Cpu.cs, lines 405-418: a
//            value read only where a layout is known, and shown only once it
//            is not nought
//
//! The power table of AMD's system management unit (ADR-0183).
//!
//! The SMU is a microcontroller in the processor running AMD's firmware; it
//! keeps a table of its own measurements and copies it into memory when it is
//! asked to. The PawnIO module `RyzenSMU` (release 0.2.11) asks it, through a
//! mailbox in the root complex's configuration space. This file is the only
//! place HardwareCockpit calls that module, and it is read only while the setting
//! `general.smu_table` is on - the service decides that, not this file.
//!
//! # Four calls and no other, by construction
//!
//! The module has eight functions. Two of them are free: one sends any
//! command id from 0 to `0xFF` with any six arguments to the SMU's mailbox
//! (`ioctl_send_smu_command`, `RyzenSMU.p`, lines 847-862), the other writes
//! any value to a mailbox register or to the regulator's telemetry ranges
//! (`ioctl_write_smu_register`, lines 614-639 and 826-837). The firmware that
//! keeps the power limits, the boost and the voltages takes its orders through
//! that mailbox: those two are a way to overclock and undervolt, out of scope
//! (`docs/00-project/scope.md`). So:
//!
//! - **Every call is a `Call`**, a private enumeration of four: the code
//!   name (`ioctl_get_code_name`, lines 754-757, which sends nothing), the
//!   resolve (`ioctl_resolve_pm_table`, lines 649-671: "table version", then
//!   "table address"), the update (`ioctl_update_pm_table`, lines 681-683:
//!   "copy the table to memory") and the read (`ioctl_read_pm_table`, lines
//!   692-745, which sends nothing and reads the page the SMU named).
//!   `Call::function` is the only place a function of the module is named.
//!   None of the four takes an argument; the command ids are the module's,
//!   chosen per code name (lines 436-588), and a caller picks none.
//! - **The executor is private to this file**, and outside the crate nobody
//!   can reach `Executor::execute` at all: what is not a `Call` cannot be
//!   sent.
//! - **`Global\Access_PCI` is held around each call** (`PCI_BUS_MUTEX`,
//!   ADR-0083, ADR-0101), as every function of the module that touches the
//!   mailbox asks (lines 648, 680) and as the template does. Without it
//!   nothing is called.
//!
//! The tests pin the four names, that the free functions and the version
//! call cannot be built, and every call an opening and a reading make,
//! against a recorded log with the lock's turns in it.
//!
//! # Reading as ADR-0183 has it
//!
//! The three commands the resolve and the update send ask the firmware for
//! data and change no setting; ADR-0183 takes them as reading under rule 2
//! (superseding ADR-0087 in that part). They are not harmless: the mailbox is
//! shared, and another program's command can run with HardwareCockpit's arguments
//! where that program does not take the lock - which is why the reading is
//! switched off until the machine's owner switches it on.
//!
//! # Which tables are trusted
//!
//! The table's layout - which word is what - is AMD's and undocumented; the
//! template knows four versions ([`LAYOUTS`]), each for the code names its
//! size table names. A processor whose code name the module and the template
//! share on one of them is offered the switch ([`CodeName::of`], from CPUID
//! alone, so that nothing is loaded while the switch is off). The version is
//! only known once the table is resolved: a version the template has no
//! layout for is read no further ([`Table::layout`] is `None`).
//!
//! Of each layout, the six quantities ADR-0183 names, where the layout has
//! them ([`Quantity`]): TDC, EDC, the fabric, uncore and memory clocks and the
//! SoC temperature. The other words the template reads on the APU and on Zen
//! 4 are not taken. A value of nought is no value, as in the template.
//!
//! The memory clock is the check that the layout is what the template thinks
//! ([`memory_clock_matches`]): half the speed the firmware names for the
//! modules (ADR-0154). The service holds the table to it before it offers
//! anything.

use std::time::Duration;

use super::{Processor, Vendor};
use crate::HwError;
use crate::modules::{self, Module, ModuleSource};
use crate::motherboard::bus_lock::BusLock;
use crate::pawnio::{Executor, Library};

/// The module the power table is read through.
pub const MODULE: &Module = &modules::RYZEN_SMU;

/// A code name the module knows and the template has a layout for.
///
/// The module's own list has forty (`RyzenSMU.p`, lines 22-66); these are
/// the seven whose table one of the template's four layouts describes
/// (`RyzenSMU.cs`, lines 268-386, against lines 19-145).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeName {
    /// Family 17h, model 18h, any package but 7: Ryzen 3000 APUs.
    Picasso,
    /// Family 17h, model 71h: Ryzen 3000 desktop parts (Zen 2).
    Matisse,
    /// Family 17h, model 11h: Ryzen 2000 APUs.
    RavenRidge,
    /// Family 17h, model 18h, package 7.
    RavenRidge2,
    /// Family 19h, models 20h and 21h: Ryzen 5000 desktop parts (Zen 3).
    Vermeer,
    /// Family 19h, model 61h, any package but 1: Ryzen 7000 desktop parts
    /// (Zen 4).
    Raphael,
    /// Family 1Ah, model 44h: Ryzen 9000 desktop parts (Zen 5).
    GraniteRidge,
}

impl CodeName {
    /// Every one, in the module's order.
    pub const ALL: [Self; 7] = [
        Self::Picasso,
        Self::Matisse,
        Self::RavenRidge,
        Self::RavenRidge2,
        Self::Vermeer,
        Self::Raphael,
        Self::GraniteRidge,
    ];

    /// The code name of a processor, from family, model and the package
    /// type of CPUID `8000_0001h`, as the module derives it
    /// (`get_code_name`, `RyzenSMU.p`, lines 93-180) - for the seven alone.
    #[must_use]
    pub fn from_signature(family: u32, model: u32, package_type: u32) -> Option<Self> {
        match (family, model) {
            // Lines 112-113.
            (0x17, 0x11) => Some(Self::RavenRidge),
            // Lines 114-115.
            (0x17, 0x18) if package_type == 7 => Some(Self::RavenRidge2),
            (0x17, 0x18) => Some(Self::Picasso),
            // Lines 126-127.
            (0x17, 0x71) => Some(Self::Matisse),
            // Lines 143-144.
            (0x19, 0x20 | 0x21) => Some(Self::Vermeer),
            // Lines 149-150: package 1 is Dragon Range, which no layout
            // describes.
            (0x19, 0x61) if package_type != 1 => Some(Self::Raphael),
            // Lines 168-169.
            (0x1A, 0x44) => Some(Self::GraniteRidge),
            _ => None,
        }
    }

    /// This machine's processor's code name, where it is one of the seven:
    /// an AMD processor of families 17h to 1Ah. Asks CPUID and nothing else.
    #[must_use]
    pub fn of(processor: &Processor) -> Option<Self> {
        if processor.vendor != Vendor::Amd || !(0x17..=0x1A).contains(&processor.family) {
            return None;
        }
        Self::from_signature(processor.family, processor.model, package_type())
    }

    /// The number the module gives it (`RyzenSMU.p`, lines 22-41; the same
    /// in `RyzenSMU.cs`, lines 396-417).
    #[must_use]
    pub fn number(self) -> u64 {
        match self {
            Self::Picasso => 2,
            Self::Matisse => 3,
            Self::RavenRidge => 6,
            Self::RavenRidge2 => 7,
            Self::Vermeer => 11,
            Self::Raphael => 16,
            Self::GraniteRidge => 17,
        }
    }

    /// A language-neutral slug, for the log and `system.info`.
    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::Picasso => "picasso",
            Self::Matisse => "matisse",
            Self::RavenRidge => "raven_ridge",
            Self::RavenRidge2 => "raven_ridge_2",
            Self::Vermeer => "vermeer",
            Self::Raphael => "raphael",
            Self::GraniteRidge => "granite_ridge",
        }
    }

    /// The table's size in bytes for `version`, as the template knows it
    /// (`SetupPmTableSize`, `RyzenSMU.cs`, lines 268-386); `None` for a
    /// version it does not know. Wider than [`LAYOUTS`]: the template knows
    /// the size of versions whose words it does not, and the probe reads
    /// those whole.
    #[must_use]
    pub fn table_bytes(self, version: u32) -> Option<u32> {
        match (self, version) {
            // Lines 272-291.
            (Self::Matisse, 0x0024_0902) => Some(0x514),
            (Self::Matisse, 0x0024_0903) => Some(0x518),
            (Self::Matisse, 0x0024_0802) => Some(0x7E0),
            (Self::Matisse, 0x0024_0803) => Some(0x7E4),
            // Lines 293-318.
            (Self::Vermeer, 0x002D_0903) => Some(0x594),
            (Self::Vermeer, 0x0038_0904) => Some(0x5A4),
            (Self::Vermeer, 0x0038_0905) => Some(0x5D0),
            (Self::Vermeer, 0x002D_0803) => Some(0x894),
            (Self::Vermeer, 0x0038_0804) => Some(0x8A4),
            (Self::Vermeer, 0x0038_0805) => Some(0x8F0),
            // Lines 358-363: one size whatever the version.
            (Self::Picasso | Self::RavenRidge | Self::RavenRidge2, _) => Some(0x608 + 0xA4),
            // Lines 365-381.
            (Self::Raphael | Self::GraniteRidge, 0x0054_0004) => Some(0x948),
            (Self::Raphael | Self::GraniteRidge, 0x0054_0104) => Some(0x950),
            _ => None,
        }
    }
}

/// The package type, bits 31:28 of `EBX` of CPUID `8000_0001h`, as the
/// module reads it (`RyzenSMU.p`, lines 876-879).
#[must_use]
pub fn package_type() -> u32 {
    let (_, ebx, _, _) = super::cpuid(0x8000_0001);
    (ebx >> 28) & 0xF
}

/// One of the quantities ADR-0183 takes from the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quantity {
    /// "TDC", in amperes. Whether it is the present current or the limit, the
    /// template does not say; it shows it as a current.
    Tdc,
    /// "EDC", in amperes, the same.
    Edc,
    /// The fabric clock, FCLK, in megahertz.
    FabricClock,
    /// The memory controller's clock, UCLK, in megahertz.
    UncoreClock,
    /// The memory clock, MCLK, in megahertz: half the modules' speed in MT/s.
    MemoryClock,
    /// The SoC's temperature, in degrees Celsius.
    SocTemperature,
}

/// What a quantity is measured in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// Amperes.
    Current,
    /// Megahertz.
    Clock,
    /// Degrees Celsius.
    Temperature,
}

impl Quantity {
    /// Every one, in the order the service offers them.
    pub const ALL: [Self; 6] = [
        Self::Tdc,
        Self::Edc,
        Self::FabricClock,
        Self::UncoreClock,
        Self::MemoryClock,
        Self::SocTemperature,
    ];

    /// The end of its identifier, after `cpu/0/`.
    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::Tdc => "current/tdc",
            Self::Edc => "current/edc",
            Self::FabricClock => "clock/fabric",
            Self::UncoreClock => "clock/uncore",
            Self::MemoryClock => "clock/memory",
            Self::SocTemperature => "temp/soc",
        }
    }

    /// Its name, as the template names it beside the processor's other
    /// sensors (`RyzenSMU.cs`, lines 55-60).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Tdc => "CPU TDC",
            Self::Edc => "CPU EDC",
            Self::FabricClock => "Fabric",
            Self::UncoreClock => "Uncore",
            Self::MemoryClock => "Memory",
            Self::SocTemperature => "SoC",
        }
    }

    /// What it is measured in.
    #[must_use]
    pub fn unit(self) -> Unit {
        match self {
            Self::Tdc | Self::Edc => Unit::Current,
            Self::FabricClock | Self::UncoreClock | Self::MemoryClock => Unit::Clock,
            Self::SocTemperature => Unit::Temperature,
        }
    }
}

/// A table version the template knows the words of.
#[derive(Debug, PartialEq, Eq)]
pub struct Layout {
    /// The version the SMU answers the resolve with.
    pub version: u32,
    /// The code names whose table it describes: those the template's size
    /// table names for this version.
    pub code_names: &'static [CodeName],
    /// The quantities ADR-0183 takes from it, each with its word index - a
    /// 32-bit float counted from the table's start.
    pub words: &'static [(Quantity, usize)],
}

/// The template's four layouts (`RyzenSMU.cs`, lines 19-145), the six
/// quantities of each where it has them.
pub const LAYOUTS: [Layout; 4] = [
    // Raven Ridge's APUs, lines 21-50: TDC (25), EDC (26), fabric (45),
    // uncore (46), memory (47). No SoC temperature in this layout.
    Layout {
        version: 0x001E_0004,
        code_names: &[
            CodeName::Picasso,
            CodeName::RavenRidge,
            CodeName::RavenRidge2,
        ],
        words: &[
            (Quantity::Tdc, 7),
            (Quantity::Edc, 11),
            (Quantity::FabricClock, 166),
            (Quantity::UncoreClock, 177),
            (Quantity::MemoryClock, 178),
        ],
    },
    // Zen 2, lines 51-69: TDC (55), EDC (56), fabric (57), uncore (58),
    // memory (59), SoC (60).
    Layout {
        version: 0x0024_0903,
        code_names: &[CodeName::Matisse],
        words: &[
            (Quantity::Tdc, 15),
            (Quantity::Edc, 21),
            (Quantity::FabricClock, 48),
            (Quantity::UncoreClock, 50),
            (Quantity::MemoryClock, 51),
            (Quantity::SocTemperature, 115),
        ],
    },
    // Zen 3, lines 70-101: TDC (74), fabric (78), uncore (79), memory (80),
    // SoC (81). The template keeps EDC out, as needing more work (75-77).
    Layout {
        version: 0x0038_0805,
        code_names: &[CodeName::Vermeer],
        words: &[
            (Quantity::Tdc, 3),
            (Quantity::FabricClock, 48),
            (Quantity::UncoreClock, 50),
            (Quantity::MemoryClock, 51),
            (Quantity::SocTemperature, 127),
        ],
    },
    // Zen 4, lines 102-144: TDC (113), EDC (114), fabric (117), uncore
    // (118), memory (119). No SoC temperature in this layout.
    Layout {
        version: 0x0054_0004,
        code_names: &[CodeName::Raphael, CodeName::GraniteRidge],
        words: &[
            (Quantity::Tdc, 48),
            (Quantity::Edc, 49),
            (Quantity::FabricClock, 70),
            (Quantity::UncoreClock, 74),
            (Quantity::MemoryClock, 78),
        ],
    },
];

/// The layout of `version` on a processor of `code_name`, where the template
/// knows one: the version is one of the four, and the template's size table
/// names it for this code name.
#[must_use]
pub fn layout(code_name: CodeName, version: u32) -> Option<&'static Layout> {
    LAYOUTS
        .iter()
        .find(|layout| layout.version == version && layout.code_names.contains(&code_name))
}

/// The 32-bit float at word `index` of a table read as 64-bit cells, the
/// first word in the low half of the first cell - the order the template
/// copies them in (`Buffer.BlockCopy`, `RyzenSMU.cs`, line 263).
#[must_use]
pub fn word(cells: &[u64], index: usize) -> Option<f32> {
    let cell = cells.get(index / 2)?;
    let bits = if index.is_multiple_of(2) {
        *cell
    } else {
        cell >> 32
    };
    u32::try_from(bits & 0xFFFF_FFFF).ok().map(f32::from_bits)
}

/// The quantities of `layout` decoded from a table: a value that is nought,
/// not finite or past the table's end is none, as the template shows a
/// value only once it is not nought (`Amd17Cpu.cs`, line 414).
#[must_use]
pub fn decode(layout: &Layout, cells: &[u64]) -> Vec<(Quantity, Option<f32>)> {
    layout
        .words
        .iter()
        .map(|(quantity, index)| {
            let value = word(cells, *index).filter(|value| value.is_finite() && *value != 0.0);
            (*quantity, value)
        })
        .collect()
}

/// How far the memory clock may be from half the speed the firmware names,
/// as a share: the firmware names whole MT/s, so DDR4-2666 is 1333 MHz
/// against 1333.33.
const MEMORY_CLOCK_TOLERANCE: f64 = 0.03;

/// Whether the table's memory clock, in megahertz, is half the speed the
/// firmware names for the modules, in MT/s (ADR-0154): the plausibility test
/// of ADR-0183 that the layout is what the template thinks. A clock that is
/// missing does not match.
#[must_use]
pub fn memory_clock_matches(found_mhz: Option<f32>, configured_mts: u32) -> bool {
    let Some(found) = found_mhz else {
        return false;
    };
    let expected = f64::from(configured_mts) / 2.0;
    expected > 0.0 && (f64::from(found) - expected).abs() <= expected * MEMORY_CLOCK_TOLERANCE
}

/// Half the speed the firmware names, in MT/s: the memory clock the table
/// should show, in megahertz.
#[must_use]
pub fn expected_memory_clock(configured_mts: u32) -> f32 {
    // A speed in MT/s fits a u16, which an f32 holds exactly.
    f32::from(u16::try_from(configured_mts).unwrap_or(u16::MAX)) / 2.0
}

// --- The calls --------------------------------------------------------------

/// One call into `RyzenSMU` - and the only ones there are (module head,
/// "Four calls and no other").
///
/// Not `ioctl_send_smu_command`, not `ioctl_write_smu_register`: those are
/// free, and nothing here can name them. Not `ioctl_get_smu_version` either,
/// a command of its own with nothing to show for it (the template defines it
/// and calls it nowhere), nor `ioctl_read_smu_register`, which nothing here
/// needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    /// `ioctl_get_code_name`: what the module made of CPUID when it loaded.
    /// Sends nothing to the SMU.
    CodeName,
    /// `ioctl_resolve_pm_table`: the SMU's "table version" and "table
    /// address" commands, with the module's ids for the code name. Out: the
    /// version and the address.
    Resolve,
    /// `ioctl_update_pm_table`: the SMU's "copy the table to memory".
    Update,
    /// `ioctl_read_pm_table`: so many 64-bit cells of the page the SMU
    /// named, read from memory. Sends nothing to the SMU.
    Read(usize),
}

impl Call {
    /// The module function's name. The only place one is named.
    fn function(self) -> &'static str {
        match self {
            Self::CodeName => "ioctl_get_code_name",
            Self::Resolve => "ioctl_resolve_pm_table",
            Self::Update => "ioctl_update_pm_table",
            Self::Read(_) => "ioctl_read_pm_table",
        }
    }

    /// How many cells it gives back: what the module's sized functions
    /// demand (`DEFINE_IOCTL_SIZED`, lines 649, 681 and 754), and for the
    /// read what was asked.
    fn cells(self) -> usize {
        match self {
            Self::CodeName => 1,
            Self::Resolve => 2,
            Self::Update => 0,
            Self::Read(cells) => cells,
        }
    }
}

/// The module, called through [`Call`] alone: the cells it gave back.
///
/// No call takes an argument: the input is always empty.
trait Calls: Send {
    fn call(&mut self, call: Call) -> Result<Vec<u64>, HwError>;
}

/// The lock every call is made under.
trait Lock: Send {
    /// Takes it, waiting at most `patience`; held until the result drops.
    fn take(&mut self, patience: Duration) -> Result<Held, HwError>;
}

/// A lock that is held, whatever kind.
type Held = Box<dyn std::any::Any>;

/// `Global\Access_PCI`, as the processor's other readings take it.
struct PciLock;

impl Lock for PciLock {
    fn take(&mut self, patience: Duration) -> Result<Held, HwError> {
        Ok(Box::new(BusLock::acquire_pci(patience)?))
    }
}

/// `RyzenSMU`, loaded into an executor of its own.
struct Loaded {
    executor: Executor<'static>,
}

impl Calls for Loaded {
    fn call(&mut self, call: Call) -> Result<Vec<u64>, HwError> {
        let mut out = vec![0u64; call.cells()];
        let written = self.executor.execute(call.function(), &[], &mut out)?;
        if written < out.len() {
            return Err(HwError::Implausible(format!(
                "{} gave {written} of {} cells",
                call.function(),
                out.len()
            )));
        }
        Ok(out)
    }
}

/// How long the template waits for the lock, each call (`RyzenSmu.cs`, lines
/// 12, 38, 54 and 69): for a probe run once by hand.
pub const PROBE_PATIENCE: Duration = Duration::from_secs(5);

/// How long a reading waits for the lock, each call: a reading of the table
/// may as well be missing as late.
pub const READING_PATIENCE: Duration = crate::motherboard::bus_lock::DEFAULT_TIMEOUT;

/// Why the table cannot be read.
#[derive(Debug, thiserror::Error)]
pub enum SmuError {
    /// The driver or the module could not be used.
    #[error("the SMU's module could not be loaded: {0}")]
    NoDriver(HwError),
    /// `Global\Access_PCI` was not given: nothing was called.
    #[error("the PCI lock was not given: {0}")]
    Lock(HwError),
    /// The module refused a call, or gave less than asked.
    #[error("the SMU's module failed at {call}: {error}")]
    Module {
        /// The module's function that failed, as `Call::function` names it.
        call: &'static str,
        /// What the module or the driver said.
        error: HwError,
    },
    /// The module's code name is not the one CPUID gave - the processor is
    /// not what this file took it for.
    #[error("the module says code name {said}, CPUID says {expected:?}")]
    CodeNameDiffers {
        /// What the module said.
        said: u64,
        /// The one expected.
        expected: CodeName,
    },
    /// The table's first word was nought: the copy did not arrive.
    #[error("the table's first word is nought")]
    Empty,
    /// A resolve gave another version than the opening did.
    #[error("the table's version moved from {before:#010x} to {after:#010x}")]
    VersionMoved {
        /// The version of the opening.
        before: u32,
        /// The one now.
        after: u32,
    },
    /// The table's size is not known for this version: nothing is read.
    #[error("the table's size is not known for version {0:#010x}")]
    NoSize(u32),
}

/// The SMU's table, opened: the code name confirmed, the table resolved
/// once.
pub struct Table {
    calls: Box<dyn Calls>,
    lock: Box<dyn Lock>,
    code_name: CodeName,
    version: u32,
    address: u64,
    module_source: ModuleSource,
}

impl std::fmt::Debug for Table {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Table")
            .field("code_name", &self.code_name)
            .field("version", &format_args!("{:#010x}", self.version))
            .finish_non_exhaustive()
    }
}

/// Loads `RyzenSMU`, asks its code name and resolves the table once, each
/// under `Global\Access_PCI` - the opening of the template (`RyzenSMU.cs`,
/// lines 158-162). `expected` is what CPUID gave ([`CodeName::of`]); a module
/// that says another is not asked anything more. Each call waits at most
/// `patience` for the lock.
///
/// # Errors
///
/// [`SmuError::NoDriver`] where the module does not load; otherwise as
/// [`Table::resolve`], and [`SmuError::CodeNameDiffers`].
pub fn open(
    library: &'static Library,
    expected: CodeName,
    patience: Duration,
) -> Result<Table, SmuError> {
    let mut executor = library.open_executor().map_err(SmuError::NoDriver)?;
    let (blob, module_source) = MODULE.resolve().map_err(SmuError::NoDriver)?;
    executor.load_module(&blob).map_err(SmuError::NoDriver)?;
    open_with(
        Box::new(Loaded { executor }),
        Box::new(PciLock),
        (expected, module_source),
        patience,
    )
}

/// The opening, past the loading: apart so a test can pin every call.
fn open_with(
    calls: Box<dyn Calls>,
    lock: Box<dyn Lock>,
    (expected, module_source): (CodeName, ModuleSource),
    patience: Duration,
) -> Result<Table, SmuError> {
    let mut table = Table {
        calls,
        lock,
        code_name: expected,
        version: 0,
        address: 0,
        module_source,
    };
    let said = table
        .call(Call::CodeName, patience)?
        .first()
        .copied()
        .unwrap_or(u64::MAX);
    if said != expected.number() {
        return Err(SmuError::CodeNameDiffers { said, expected });
    }
    let (version, address) = table.resolved(patience)?;
    table.version = version;
    table.address = address;
    Ok(table)
}

impl Table {
    /// Makes one call under the lock.
    fn call(&mut self, call: Call, patience: Duration) -> Result<Vec<u64>, SmuError> {
        let held = self.lock.take(patience).map_err(SmuError::Lock)?;
        let answer = self.calls.call(call).map_err(|error| SmuError::Module {
            call: call.function(),
            error,
        });
        drop(held);
        answer
    }

    /// The resolve: the version and the address, as the module gives them.
    fn resolved(&mut self, patience: Duration) -> Result<(u32, u64), SmuError> {
        let cells = self.call(Call::Resolve, patience)?;
        let (Some(version), Some(address)) = (cells.first(), cells.get(1)) else {
            return Err(SmuError::Module {
                call: Call::Resolve.function(),
                error: HwError::Access("the resolve gave nothing back".to_owned()),
            });
        };
        // The SMU's answer is one 32-bit register.
        let version = u32::try_from(version & 0xFFFF_FFFF).unwrap_or(0);
        Ok((version, *address))
    }

    /// The code name the module confirmed.
    #[must_use]
    pub fn code_name(&self) -> CodeName {
        self.code_name
    }

    /// The table's version, as the opening's resolve gave it.
    #[must_use]
    pub fn version(&self) -> u32 {
        self.version
    }

    /// The address the SMU named for the table, as the last resolve gave it.
    #[must_use]
    pub fn address(&self) -> u64 {
        self.address
    }

    /// The layout of this table, where the template knows one.
    #[must_use]
    pub fn layout(&self) -> Option<&'static Layout> {
        layout(self.code_name, self.version)
    }

    /// Where the module's blob came from.
    #[must_use]
    pub fn module_source(&self) -> &ModuleSource {
        &self.module_source
    }

    /// Resolves the table again - after a reading that failed, so that the
    /// next one is not read from an address taken on trust (ADR-0183). The
    /// version has to be the opening's.
    ///
    /// # Errors
    ///
    /// [`SmuError::Lock`] without the lock, [`SmuError::Module`] where the
    /// module refused, [`SmuError::VersionMoved`] for another version.
    pub fn resolve(&mut self, patience: Duration) -> Result<(), SmuError> {
        let (version, address) = self.resolved(patience)?;
        if version != self.version {
            return Err(SmuError::VersionMoved {
                before: self.version,
                after: version,
            });
        }
        self.address = address;
        Ok(())
    }

    /// Asks the SMU to copy the table, then reads it whole, each under the
    /// lock: the cells of the size the template knows for this version
    /// (`RyzenSMU.cs`, lines 257-266). Nothing is sent where the size is not
    /// known.
    ///
    /// # Errors
    ///
    /// [`SmuError::NoSize`] for a version of no known size; [`SmuError::Lock`]
    /// and [`SmuError::Module`] as above; [`SmuError::Empty`] where the first
    /// word is nought.
    pub fn cells(&mut self, patience: Duration) -> Result<Vec<u64>, SmuError> {
        let bytes = self
            .code_name
            .table_bytes(self.version)
            .ok_or(SmuError::NoSize(self.version))?;
        let count = usize::try_from(bytes.div_ceil(8)).unwrap_or(0);
        self.call(Call::Update, patience)?;
        let cells = self.call(Call::Read(count), patience)?;
        if word(&cells, 0).is_none_or(|first| first == 0.0) {
            return Err(SmuError::Empty);
        }
        Ok(cells)
    }

    /// One reading: the table copied, read and decoded on its layout.
    ///
    /// # Errors
    ///
    /// As [`Self::cells`]; a version without a layout is [`SmuError::NoSize`]
    /// and sends nothing - the service does not read one.
    pub fn read(&mut self, patience: Duration) -> Result<Vec<(Quantity, Option<f32>)>, SmuError> {
        let Some(layout) = self.layout() else {
            return Err(SmuError::NoSize(self.version));
        };
        let cells = self.cells(patience)?;
        Ok(decode(layout, &cells))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex, PoisonError};

    /// A shared log of what the made-up module and lock were asked.
    #[derive(Debug, Clone, Default)]
    struct Log(Arc<Mutex<Vec<String>>>);

    impl Log {
        fn lines(&self) -> Vec<String> {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }

        fn write(&self, line: String) {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(line);
        }
    }

    /// A module of made-up answers that writes down every call it is made,
    /// by its function's name - and has no way to be made any other.
    struct Made {
        code_name: u64,
        versions: Vec<u32>,
        tables: Vec<Vec<u64>>,
        log: Log,
    }

    impl Calls for Made {
        fn call(&mut self, call: Call) -> Result<Vec<u64>, HwError> {
            self.log.write(match call {
                Call::Read(cells) => format!("{} {cells}", call.function()),
                _ => call.function().to_owned(),
            });
            Ok(match call {
                Call::CodeName => vec![self.code_name],
                Call::Resolve => {
                    let version = if self.versions.len() > 1 {
                        self.versions.remove(0)
                    } else {
                        self.versions.first().copied().unwrap_or(0)
                    };
                    vec![u64::from(version), 0x0000_00DE_AD00_0000]
                }
                Call::Update => Vec::new(),
                Call::Read(count) => {
                    let table = if self.tables.len() > 1 {
                        self.tables.remove(0)
                    } else {
                        self.tables.first().cloned().unwrap_or_default()
                    };
                    (0..count)
                        .map(|index| table.get(index).copied().unwrap_or(0))
                        .collect()
                }
            })
        }
    }

    /// A lock that writes its turns into the log, or refuses.
    struct MadeLock {
        log: Log,
        refuse: bool,
    }

    /// A turn of [`MadeLock`], written when it ends.
    struct MadeHeld(Log);

    impl Drop for MadeHeld {
        fn drop(&mut self) {
            self.0.write("unlock".to_owned());
        }
    }

    impl Lock for MadeLock {
        fn take(&mut self, _patience: Duration) -> Result<Held, HwError> {
            if self.refuse {
                self.log.write("lock refused".to_owned());
                return Err(HwError::BusBusy {
                    mutex: "Global\\Access_PCI",
                    waited_ms: 200,
                });
            }
            self.log.write("lock".to_owned());
            Ok(Box::new(MadeHeld(self.log.clone())))
        }
    }

    /// A table of made-up cells with `values` at their words, the first word
    /// set to a marker that is not nought.
    fn cells_with(layout: &Layout, values: &[(Quantity, f32)]) -> Vec<u64> {
        let bytes = layout
            .code_names
            .first()
            .and_then(|code_name| code_name.table_bytes(layout.version))
            .expect("a size");
        let mut words = vec![0u32; usize::try_from(bytes / 4).expect("a size")];
        words[0] = 1.0f32.to_bits();
        for (quantity, value) in values {
            let (_, index) = layout
                .words
                .iter()
                .find(|(at, _)| at == quantity)
                .expect("in the layout");
            words[*index] = value.to_bits();
        }
        words
            .chunks(2)
            .map(|pair| {
                let low = u64::from(pair[0]);
                let high = u64::from(pair.get(1).copied().unwrap_or(0));
                low | (high << 32)
            })
            .collect()
    }

    fn zen_2() -> &'static Layout {
        layout(CodeName::Matisse, 0x0024_0903).expect("Zen 2's layout")
    }

    /// The table of a Ryzen 5 3600 as the template reads it: DDR4-3200, so a
    /// memory clock of 1600 MHz.
    fn matisse_cells() -> Vec<u64> {
        cells_with(
            zen_2(),
            &[
                (Quantity::Tdc, 21.5),
                (Quantity::Edc, 48.25),
                (Quantity::FabricClock, 1600.0),
                (Quantity::UncoreClock, 1600.0),
                (Quantity::MemoryClock, 1600.0),
                (Quantity::SocTemperature, 41.75),
            ],
        )
    }

    fn opened(
        code_name: u64,
        versions: Vec<u32>,
        tables: Vec<Vec<u64>>,
        refuse: bool,
    ) -> (Result<Table, SmuError>, Log) {
        let log = Log::default();
        let table = open_with(
            Box::new(Made {
                code_name,
                versions,
                tables,
                log: log.clone(),
            }),
            Box::new(MadeLock {
                log: log.clone(),
                refuse,
            }),
            (CodeName::Matisse, ModuleSource::Embedded),
            READING_PATIENCE,
        );
        (table, log)
    }

    /// Every call there is, by name and the cells it asks for - exhaustive
    /// by the match: a fifth call would not compile here without a line, and
    /// no line names a free function or the version call.
    #[test]
    fn the_module_is_called_with_four_functions_and_no_other() {
        const FREE: [&str; 4] = [
            "ioctl_send_smu_command",
            "ioctl_write_smu_register",
            "ioctl_get_smu_version",
            "ioctl_read_smu_register",
        ];
        for call in [Call::CodeName, Call::Resolve, Call::Update, Call::Read(163)] {
            let name = call.function();
            match call {
                Call::CodeName => {
                    assert_eq!(name, "ioctl_get_code_name");
                    assert_eq!(call.cells(), 1);
                }
                Call::Resolve => {
                    assert_eq!(name, "ioctl_resolve_pm_table");
                    assert_eq!(call.cells(), 2);
                }
                Call::Update => {
                    assert_eq!(name, "ioctl_update_pm_table");
                    assert_eq!(call.cells(), 0);
                }
                Call::Read(cells) => {
                    assert_eq!(name, "ioctl_read_pm_table");
                    assert_eq!(call.cells(), cells);
                }
            }
            assert!(!FREE.contains(&name), "{name}");
        }
    }

    /// The free functions, and the two calls nothing here needs, are named
    /// nowhere in the crate's code or its examples - only in documentation
    /// and tests: a function is called by its name, a string, and the
    /// string is not there to be passed.
    #[test]
    fn the_free_functions_are_named_nowhere_in_the_code() {
        fn sources(folder: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(folder).expect("a folder") {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    sources(&path, found);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    found.push(path);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        sources(&root.join("src"), &mut files);
        sources(&root.join("examples"), &mut files);
        assert!(files.len() > 20, "{files:?}");
        for file in files {
            let text = std::fs::read_to_string(&file)
                .expect("readable")
                .replace("\r\n", "\n");
            // The tests are at the end of a file, after this line.
            let code = text.split("#[cfg(test)]\nmod tests").next().unwrap_or("");
            for name in [
                "\"ioctl_send_smu_command\"",
                "\"ioctl_write_smu_register\"",
                "\"ioctl_get_smu_version\"",
                "\"ioctl_read_smu_register\"",
            ] {
                assert!(!code.contains(name), "{name} in {}", file.display());
            }
        }
    }

    /// An opening and two readings make these calls and no others, each
    /// under the lock: the code name and one resolve, then per reading the
    /// copy and the read of the table's 163 cells (0x518 bytes).
    #[test]
    fn an_opening_and_a_reading_make_these_calls_each_under_the_lock() {
        let (table, log) = opened(3, vec![0x0024_0903], vec![matisse_cells()], false);
        let mut table = table.expect("opened");
        assert_eq!(table.version(), 0x0024_0903);
        assert_eq!(table.address(), 0x0000_00DE_AD00_0000);
        assert_eq!(table.layout(), Some(zen_2()));
        table.read(READING_PATIENCE).expect("a reading");
        table.read(READING_PATIENCE).expect("a reading");
        assert_eq!(
            log.lines(),
            [
                "lock",
                "ioctl_get_code_name",
                "unlock",
                "lock",
                "ioctl_resolve_pm_table",
                "unlock",
                "lock",
                "ioctl_update_pm_table",
                "unlock",
                "lock",
                "ioctl_read_pm_table 163",
                "unlock",
                "lock",
                "ioctl_update_pm_table",
                "unlock",
                "lock",
                "ioctl_read_pm_table 163",
                "unlock",
            ]
        );
    }

    /// Without the lock, nothing is called.
    #[test]
    fn without_the_lock_nothing_is_called() {
        let (table, log) = opened(3, vec![0x0024_0903], vec![matisse_cells()], true);
        assert!(matches!(table, Err(SmuError::Lock(_))), "{table:?}");
        assert_eq!(log.lines(), ["lock refused"]);
    }

    /// A module that names another code name than CPUID gave is asked
    /// nothing more: no command is sent.
    #[test]
    fn another_code_name_ends_the_opening_before_a_command() {
        let (table, log) = opened(11, vec![0x0024_0903], vec![matisse_cells()], false);
        assert!(
            matches!(
                table,
                Err(SmuError::CodeNameDiffers {
                    said: 11,
                    expected: CodeName::Matisse
                })
            ),
            "{table:?}"
        );
        assert_eq!(log.lines(), ["lock", "ioctl_get_code_name", "unlock"]);
    }

    /// A version the template has no layout for is opened, and read no
    /// further: the reading sends nothing.
    #[test]
    fn a_version_without_a_layout_is_read_no_further() {
        let (table, log) = opened(3, vec![0x0024_0902], vec![matisse_cells()], false);
        let mut table = table.expect("opened");
        assert_eq!(table.layout(), None);
        assert!(matches!(
            table.read(READING_PATIENCE),
            Err(SmuError::NoSize(0x0024_0902))
        ));
        assert_eq!(log.lines().len(), 6, "the opening alone");
    }

    /// The template's six values of Zen 2 decoded at their words, each as it
    /// was put there.
    #[test]
    fn zen_2_is_decoded_at_the_template_s_words() {
        let (table, _) = opened(3, vec![0x0024_0903], vec![matisse_cells()], false);
        let values = table
            .expect("opened")
            .read(READING_PATIENCE)
            .expect("a reading");
        assert_eq!(
            values,
            [
                (Quantity::Tdc, Some(21.5)),
                (Quantity::Edc, Some(48.25)),
                (Quantity::FabricClock, Some(1600.0)),
                (Quantity::UncoreClock, Some(1600.0)),
                (Quantity::MemoryClock, Some(1600.0)),
                (Quantity::SocTemperature, Some(41.75)),
            ]
        );
        // Word 115 is the high half of cell 57, word 48 the low half of cell
        // 24.
        let cells = matisse_cells();
        assert_eq!(cells[57] >> 32, u64::from(41.75f32.to_bits()));
        assert_eq!(cells[24] & 0xFFFF_FFFF, u64::from(1600.0f32.to_bits()));
    }

    /// A first word of nought is a copy that did not arrive; a value of
    /// nought is no value.
    #[test]
    fn noughts_are_no_values() {
        let mut empty = matisse_cells();
        empty[0] &= 0xFFFF_FFFF_0000_0000;
        let mut no_soc = matisse_cells();
        no_soc[57] &= 0x0000_0000_FFFF_FFFF;
        let (table, _) = opened(3, vec![0x0024_0903], vec![empty, no_soc], false);
        let mut table = table.expect("opened");
        assert!(matches!(table.read(READING_PATIENCE), Err(SmuError::Empty)));
        let values = table.read(READING_PATIENCE).expect("a reading");
        assert_eq!(values[5], (Quantity::SocTemperature, None));
        assert_eq!(values[0], (Quantity::Tdc, Some(21.5)));
    }

    /// A resolve after a failed reading keeps the version of the opening; one
    /// that moved is said.
    #[test]
    fn a_resolve_again_holds_the_version() {
        let (table, _) = opened(
            3,
            vec![0x0024_0903, 0x0024_0903, 0x0024_0803],
            vec![matisse_cells()],
            false,
        );
        let mut table = table.expect("opened");
        table.resolve(READING_PATIENCE).expect("the same version");
        assert!(matches!(
            table.resolve(READING_PATIENCE),
            Err(SmuError::VersionMoved {
                before: 0x0024_0903,
                after: 0x0024_0803
            })
        ));
    }

    /// Each of the four layouts is the template's: its version, its code
    /// names, and the words of the quantities it has.
    #[test]
    fn the_four_layouts_are_the_template_s() {
        let versions: Vec<u32> = LAYOUTS.iter().map(|layout| layout.version).collect();
        assert_eq!(
            versions,
            [0x001E_0004, 0x0024_0903, 0x0038_0805, 0x0054_0004]
        );
        let of = |version: u32| -> Vec<(Quantity, usize)> {
            LAYOUTS
                .iter()
                .find(|layout| layout.version == version)
                .expect("a layout")
                .words
                .to_vec()
        };
        assert_eq!(
            of(0x001E_0004),
            [
                (Quantity::Tdc, 7),
                (Quantity::Edc, 11),
                (Quantity::FabricClock, 166),
                (Quantity::UncoreClock, 177),
                (Quantity::MemoryClock, 178)
            ]
        );
        assert_eq!(
            of(0x0038_0805),
            [
                (Quantity::Tdc, 3),
                (Quantity::FabricClock, 48),
                (Quantity::UncoreClock, 50),
                (Quantity::MemoryClock, 51),
                (Quantity::SocTemperature, 127)
            ]
        );
        assert_eq!(
            of(0x0054_0004),
            [
                (Quantity::Tdc, 48),
                (Quantity::Edc, 49),
                (Quantity::FabricClock, 70),
                (Quantity::UncoreClock, 74),
                (Quantity::MemoryClock, 78)
            ]
        );
        // Every word lies inside the table the template reads for it, and
        // every layout has a memory clock for the check.
        for layout in &LAYOUTS {
            for code_name in layout.code_names {
                let bytes = code_name.table_bytes(layout.version).expect("a size");
                for (_, index) in layout.words {
                    assert!(
                        *index * 4 + 4 <= usize::try_from(bytes).expect("a size"),
                        "{layout:?}"
                    );
                }
            }
            assert!(
                layout
                    .words
                    .iter()
                    .any(|(quantity, _)| *quantity == Quantity::MemoryClock)
            );
        }
        // A layout is the code name's as well as the version's.
        assert_eq!(layout(CodeName::Vermeer, 0x0024_0903), None);
        assert_eq!(layout(CodeName::Matisse, 0x0024_0902), None);
        assert!(layout(CodeName::GraniteRidge, 0x0054_0004).is_some());
        assert!(layout(CodeName::RavenRidge2, 0x001E_0004).is_some());
    }

    /// The code names from family, model and package, as the module makes
    /// them; Dragon Range, Castle Peak and the rest are none of the seven.
    #[test]
    fn the_code_name_is_the_module_s() {
        assert_eq!(
            CodeName::from_signature(0x17, 0x71, 2),
            Some(CodeName::Matisse)
        );
        assert_eq!(
            CodeName::from_signature(0x17, 0x18, 7),
            Some(CodeName::RavenRidge2)
        );
        assert_eq!(
            CodeName::from_signature(0x17, 0x18, 0),
            Some(CodeName::Picasso)
        );
        assert_eq!(
            CodeName::from_signature(0x19, 0x21, 0),
            Some(CodeName::Vermeer)
        );
        assert_eq!(
            CodeName::from_signature(0x19, 0x61, 0),
            Some(CodeName::Raphael)
        );
        assert_eq!(
            CodeName::from_signature(0x19, 0x61, 1),
            None,
            "Dragon Range"
        );
        assert_eq!(CodeName::from_signature(0x17, 0x31, 7), None, "Castle Peak");
        assert_eq!(CodeName::from_signature(0x19, 0x44, 0), None, "Rembrandt");
        let numbers: Vec<u64> = CodeName::ALL.iter().map(|name| name.number()).collect();
        assert_eq!(numbers, [2, 3, 6, 7, 11, 16, 17]);
        let intel = Processor {
            vendor: Vendor::Intel,
            family: 0x17,
            model: 0x71,
            package_thermal: true,
            brand: String::new(),
        };
        assert_eq!(CodeName::of(&intel), None);
    }

    /// The memory clock is half the speed the firmware names, within a few
    /// per cent; a missing clock or a missing speed matches nothing.
    #[test]
    fn the_memory_clock_is_held_to_the_firmware_s_speed() {
        assert!(memory_clock_matches(Some(1600.0), 3200));
        assert!(memory_clock_matches(Some(1333.33), 2666));
        assert!(memory_clock_matches(Some(1599.0), 3200));
        assert!(!memory_clock_matches(Some(1200.0), 3200), "DDR4-2400's");
        assert!(
            !memory_clock_matches(Some(3200.0), 3200),
            "the speed itself"
        );
        assert!(!memory_clock_matches(None, 3200));
        assert!(!memory_clock_matches(Some(1600.0), 0));
        assert!((expected_memory_clock(3200) - 1600.0).abs() < f32::EPSILON);
        assert!((expected_memory_clock(2666) - 1333.0).abs() < f32::EPSILON);
    }
}
