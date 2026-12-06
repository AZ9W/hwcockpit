// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
//
// Source:  LibreHardwareMonitor, commit dc51e75bd97b15ce17ded0885e67bad47be0765b
//          LibreHardwareMonitorLib/PawnIo/IntelMsr.cs, lines 10-25: how a
//            model specific register is read through either module
//          LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>)
//          LibreHardwareMonitorLib/Hardware/Cpu/Amd17Cpu.cs, lines 577-619:
//            the effective clock, the second counter over the wall time
//            (`effective_mhz`)
//
//! Processor temperatures, for the emergency rule (ADR-0020).
//!
//! One reading per processor, the one its thermal limit refers to: the
//! package temperature on Intel, Tctl on AMD. Nothing is written - both
//! PawnIO modules are used for reading only, and by construction: the calls
//! HardwareCockpit can make into them are the two reads of `calls.rs`, each model
//! specific register checked against the vendor's own list first.
//!
//! # One file per vendor (ADR-0179)
//!
//! What a vendor reads, and how, is in its own file behind
//! `ProcessorVendor`: `intel.rs` (the package, `TjMax` and the offset, the
//! cores' sweep, the energy registers) and `amd.rs` (Tctl, the chiplets in
//! `amd/ccd.rs`, the cores' sweep in `amd/visit.rs`, the regulator's
//! voltages in `amd/svi2.rs`, the energy registers). Which file serves a processor is
//! settled by `VENDORS`, before a register is asked.
//!
//! Apart from both, `smu.rs`: the power table of AMD's system management
//! unit, through the module `RyzenSMU` and four calls alone, read only while
//! its switch is on (ADR-0183). It is a source of readings beside
//! the processor's, never the emergency rule's.
//!
//! And `telemetry.rs`: the out-of-band telemetry of Intel's Core Ultra
//! processors, through the module `IntelOOBMSM` and its three reads alone
//! (ADR-0184) - temperatures of the parts around the cores, the regulators'
//! energy and the memory's bandwidth, keyed on the GUID each region reports.
//! A source of readings beside the processor's, never the emergency rule's.
//!
//! What both use stays here: CPUID ([`Processor`]), the register access
//! ([`Registers`]) and the loading of a module into its executor (`calls`), the
//! topology of the cores (`cores`) and their load (`load`), which is the
//! operating system's and the same for every vendor.
//!
//! # Where this parts company with LibreHardwareMonitor
//!
//! **One reading for the rule.** The emergency rule takes the one reading
//! its limit refers to - the package's on Intel, Tctl on AMD. The values
//! per core (`cores`, `load`) and the chiplets' temperatures (`ccd`) are
//! read beside it, for the window, and never feed the rule. What each
//! vendor's file does differently is said at its head.
//!
//! # Two clocks per core
//!
//! A sweep makes two clocks of each core's two counters, on both vendors
//! (`clocks`): the clock while the core was awake, and the effective clock,
//! how far APERF got over the wall time, sleep included, as the template's
//! effective clock is. **The window shows the clock while awake; the
//! effective clock is measured, not offered.** From 2026-10-21 the window
//! showed the effective one; on 2026-10-22 it was decided to go back to the
//! clock while awake, on both vendors alike: at idle the effective clock
//! read 1 to 270 MHz on the notebook's Intel (measured on 2026-10-22) and
//! 4 to 105 MHz on the Ryzen machine (measured on 2026-10-21), which
//! confuses in the window, and under load the two lie within 0.3 % of each
//! other. Both stay in [`CoreReading`], printed side by side by the probe
//! and the diagnostic report.

pub(crate) mod amd;
mod calls;
mod cores;
pub(crate) mod intel;
mod load;
pub mod particulars;
pub mod smu;
pub mod telemetry;

use std::time::{Duration, Instant};

use crate::HwError;
use crate::modules::ModuleSource;
use crate::motherboard::bus_lock::BusLock;
use crate::pawnio::Library;
use crate::rapl;
use calls::Loaded;

/// Who made the processor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vendor {
    /// `GenuineIntel`.
    Intel,
    /// `AuthenticAMD`.
    Amd,
    /// Anyone else - read nothing from it.
    Other,
}

/// The processor this program runs on, as CPUID describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Processor {
    /// Who made it.
    pub vendor: Vendor,
    /// Family, the extended family added where the base family says so.
    pub family: u32,
    /// Model, the extended model included where the family says so.
    pub model: u32,
    /// Whether it reports a package temperature (`CPUID.06H:EAX` bit 6).
    pub package_thermal: bool,
    /// Its name, for the log and the diagnostics.
    pub brand: String,
}

impl Processor {
    /// Describes the processor this program runs on.
    #[must_use]
    pub fn this_one() -> Self {
        let leaf = |number: u32| -> [u32; 4] {
            let result = cpuid(number);
            [result.0, result.1, result.2, result.3]
        };
        let highest = leaf(0)[0];
        let extended = leaf(0x8000_0000)[0];
        let brand = if extended >= 0x8000_0004 {
            [leaf(0x8000_0002), leaf(0x8000_0003), leaf(0x8000_0004)]
        } else {
            [[0; 4]; 3]
        };
        Self::from_leaves(leaf(0), leaf(1), (highest >= 6).then(|| leaf(6)), brand)
    }

    /// Describes a processor from the CPUID leaves it returned: 0 and 1, 6 if
    /// it has one, and the three brand leaves.
    #[must_use]
    pub fn from_leaves(
        zero: [u32; 4],
        one: [u32; 4],
        six: Option<[u32; 4]>,
        brand: [[u32; 4]; 3],
    ) -> Self {
        // The vendor string is spelt across EBX, EDX and ECX, in that order.
        let mut name = Vec::with_capacity(12);
        for register in [zero[1], zero[3], zero[2]] {
            name.extend_from_slice(&register.to_le_bytes());
        }
        let vendor = match name.as_slice() {
            b"GenuineIntel" => Vendor::Intel,
            b"AuthenticAMD" => Vendor::Amd,
            _ => Vendor::Other,
        };

        let signature = one[0];
        let base_family = (signature >> 8) & 0xF;
        let base_model = (signature >> 4) & 0xF;
        let family = if base_family == 0xF {
            base_family + ((signature >> 20) & 0xFF)
        } else {
            base_family
        };
        let model = if base_family == 0x6 || base_family == 0xF {
            (((signature >> 16) & 0xF) << 4) | base_model
        } else {
            base_model
        };

        let mut text = Vec::with_capacity(48);
        for registers in brand {
            for register in registers {
                text.extend_from_slice(&register.to_le_bytes());
            }
        }
        let brand = String::from_utf8_lossy(&text)
            .trim_matches(char::from(0))
            .trim()
            .to_owned();

        Self {
            vendor,
            family,
            model,
            package_thermal: six.is_some_and(|six| six[0] & (1 << 6) != 0),
            brand,
        }
    }
}

/// Runs CPUID for one leaf, sub-leaf 0.
#[cfg(target_arch = "x86_64")]
fn cpuid(leaf: u32) -> (u32, u32, u32, u32) {
    let result = std::arch::x86_64::__cpuid_count(leaf, 0);
    (result.eax, result.ebx, result.ecx, result.edx)
}

/// No CPUID outside x86-64 (ADR-0002): nothing is recognised.
#[cfg(not(target_arch = "x86_64"))]
fn cpuid(_leaf: u32) -> (u32, u32, u32, u32) {
    (0, 0, 0, 0)
}

/// Access to the registers the temperature is in.
///
/// Behind a trait so the decoding can be tested against register values
/// rather than a processor.
pub trait Registers: Send {
    /// Reads a model specific register of the processor the call runs on.
    ///
    /// # Errors
    ///
    /// Where the register cannot be read. Through the vendor's module:
    /// [`HwError::Access`] for a register its list does not name or one the
    /// module returned nothing for, [`HwError::Hresult`] when the call into
    /// the module fails.
    fn read_msr(&self, index: u32) -> Result<u64, HwError>;
    /// Reads a 32 bit word from the system management network.
    ///
    /// # Errors
    ///
    /// Where the word cannot be read. Through Intel's module always
    /// [`HwError::Unsupported`]; through AMD's, [`HwError::BusBusy`],
    /// [`HwError::BusRefused`] or [`HwError::Access`] when the PCI bus lock is
    /// not had, [`HwError::Hresult`] when the call into the module fails, and
    /// [`HwError::Access`] when it returned nothing.
    fn read_smn(&self, address: u32) -> Result<u32, HwError>;
}

/// Where a processor's temperature stops being its own business.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Limit {
    /// Where it starts to throttle, in degrees Celsius: `TjMax` less the TCC
    /// offset. Intel reports it.
    Throttle(f32),
    /// Reported by no register, but stated by the maker for this part, in
    /// degrees Celsius of the reading itself: AMD's "Max. Operating
    /// Temperature (Tjmax)" in Tctl, the part's Tctl offset added where it
    /// has one (`amd/limits.rs`, ADR-0172).
    Stated(f32),
    /// Not reported by any register, and not stated for this part. AMD Zen
    /// outside the table of `amd/limits.rs`.
    Unreported,
}

/// Which reading this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// Intel's package temperature.
    Package,
    /// AMD's Tctl.
    Tctl,
}

impl Reading {
    /// The last part of the sensor's identifier.
    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::Package => "package",
            Self::Tctl => "tctl",
        }
    }

    /// Its name on screen.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Package => "CPU Package",
            Self::Tctl => "CPU (Tctl)",
        }
    }
}

/// What the processor says of its power and of the ceiling of its clock
/// ([`CpuReadings::power_facts`]): facts, not readings - each asked once,
/// and each absent where its register is not there to ask.
///
/// Intel only; empty on AMD, whose module carries none of these registers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PowerFacts {
    /// The package's power limits, `MSR_PKG_POWER_LIMIT` (`0x610`).
    pub limits: Option<rapl::PackageLimits>,
    /// What the package is designed for, `MSR_PKG_POWER_INFO` (`0x614`).
    pub info: Option<rapl::PackageInfo>,
    /// The turbo ratio limits in megahertz, `MSR_TURBO_RATIO_LIMIT`
    /// (`0x1AD`): the highest first, then the steps after it, up to the
    /// first byte of nought (`intel::turbo_mhz`). Empty where the register
    /// is not there.
    pub turbo_mhz: Vec<f32>,
}

/// What one core said in one visit ([`CpuReadings::per_core_sweep`]).
///
/// Each field by itself: a core may give a temperature and no voltage, and
/// gives no clock the first time it is asked. Which fields a processor
/// fills at all is [`CoreKinds`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CoreReading {
    /// Its temperature, in degrees Celsius.
    pub celsius: Option<f32>,
    /// Its voltage, in volts: the one it is at on Intel, the one it asks
    /// for on AMD ([`CoreVoltage`]).
    pub volts: Option<f32>,
    /// The clock it ran at since the sweep before, in megahertz, while it
    /// was awake: both counters stand still while it sleeps. The clock the
    /// window shows: the service's clock sensor of each core carries it
    /// (from 2026-10-21 it carried [`effective_mhz`](Self::effective_mhz);
    /// back to this one on 2026-10-22, when it was decided).
    pub mhz: Option<f32>,
    /// The power it drew since the sweep before, in watts (AMD, the core's
    /// energy counter).
    pub watts: Option<f32>,
    /// Its effective clock since the sweep before, in megahertz: the clock
    /// averaged over the whole stretch, sleep included - how far APERF got
    /// over the wall time between the two visits, where [`mhz`](Self::mhz)
    /// is the clock while the core was awake. **Measured, not offered:** for
    /// the probe and the diagnostic report, beside `mhz`; the service offers
    /// no sensor for it. Shown in the window from 2026-10-21, and taken out
    /// again on 2026-10-22, when it was decided that the window shows the
    /// clock while awake.
    pub effective_mhz: Option<f32>,
}

/// Which quantities a processor's sweep gives per core
/// ([`CpuReadings::core_kinds`]): settled by the vendor, not by what one
/// sweep happened to answer. The clock is [`CpuReadings::clocks_are_read`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CoreKinds {
    /// A temperature per core (Intel).
    pub temperature: bool,
    /// A voltage per core, and what kind of voltage it is.
    pub voltage: Option<CoreVoltage>,
    /// A power per core (AMD).
    pub power: bool,
}

/// What a core's voltage is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoreVoltage {
    /// The voltage the processor reports the core at (Intel,
    /// `IA32_PERF_STATUS`).
    Reported,
    /// The voltage the core asks the regulator for (AMD, the P-state
    /// status): a request, not a measurement (ADR-0183).
    Requested,
}

/// The core and SoC voltage the board's regulator reports to the processor
/// ([`CpuReadings::regulator`]; AMD's SVI2 telemetry, `amd/svi2.rs`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Regulator {
    /// The core plane's voltage, in volts; `None` where it does not report.
    pub core_volts: Option<f32>,
    /// The SoC plane's voltage, in volts; `None` where it does not report.
    pub soc_volts: Option<f32>,
}

/// The regulator's three words as one reading gave them, beside the two
/// voltages made of them ([`CpuReadings::regulator_words`]): what the
/// diagnostic report shows, so that a voltage can be held against the word
/// it came from (ADR-0160).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RegulatorWords {
    /// The word that says which planes report, at its address on the
    /// management network; `None` where it could not be read.
    pub telemetry: (u32, Option<u32>),
    /// The core plane's word, at its address; `None` where not read.
    pub core: (u32, Option<u32>),
    /// The SoC plane's word, at its address; `None` where not read.
    pub soc: (u32, Option<u32>),
    /// The two voltages made of them, as [`CpuReadings::regulator`] gives
    /// them.
    pub decoded: Regulator,
}

/// What the two registers the throttling point is reckoned from said in one
/// reading of both ([`CpuReadings::throttle_now`]).
///
/// The words as they were read beside what is made of them, because what is
/// in question is the registers: an offset that reads nought may be a field
/// that holds nought or a platform that says the field does not count.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThrottleNow {
    /// `IA32_TEMPERATURE_TARGET`, as read.
    pub target: u64,
    /// `MSR_PLATFORM_INFO`, as read.
    pub platform_info: u64,
    /// `TjMax`, in degrees Celsius; `None` where the register says nought.
    pub tj_max: Option<f32>,
    /// The TCC offset, in kelvin. Nought where it is not programmable.
    pub tcc_offset: u8,
}

impl ThrottleNow {
    /// Where the processor starts to throttle by these two words: `TjMax`
    /// less the offset. `None` without a `TjMax`.
    #[must_use]
    pub fn throttle(&self) -> Option<f32> {
        self.tj_max
            .map(|tj_max| tj_max - f32::from(self.tcc_offset))
    }
}

/// The package's thermal status as one reading of its register
/// ([`CpuReadings::package_status`]).
///
/// The temperature made of the word, and the word beside it: its low bits
/// say what the processor is doing about that temperature, and they are
/// what a measurement of the throttling point is after.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PackageStatus {
    /// The package's temperature, in degrees Celsius; `None` while the
    /// register says the reading is not valid.
    pub celsius: Option<f32>,
    /// `IA32_PACKAGE_THERM_STATUS`, as read.
    pub word: u64,
}

impl PackageStatus {
    /// Whether the processor says it is holding itself back for heat right
    /// now: bit 0.
    #[must_use]
    pub fn throttling(&self) -> bool {
        self.word & 1 != 0
    }

    /// Whether the processor says a power limit is holding it back right
    /// now: bit 10.
    #[must_use]
    pub fn power_limited(&self) -> bool {
        self.word & (1 << 10) != 0
    }

    /// Bit 5, the package's critical temperature status. A bit that stays set
    /// until software clears it, so it says "since somebody last cleared
    /// it" and not "now".
    #[must_use]
    pub fn critical_logged(&self) -> bool {
        self.word & (1 << 5) != 0
    }
}

/// One vendor's way of reading an opened processor (ADR-0179).
///
/// Every method is required, none has a default: a third vendor, or an
/// older family of one of the two, says for each what it does - nothing
/// is inherited by omission. [`CpuReadings`] holds one, and the registers
/// it is read through, and asks it; the public methods there say what each
/// answer means.
///
/// Opening is not here: what is asked before there is one to ask is in
/// [`Opening`].
trait ProcessorVendor: Send + std::fmt::Debug {
    /// The PawnIO module the processor is read through.
    fn module(&self) -> &'static str;
    /// Which reading the rule is given.
    fn reading(&self) -> Reading;
    /// That reading now; `None` where the processor says it is not valid.
    fn read(&self, registers: &dyn Registers) -> Result<Option<f32>, HwError>;
    /// The reading with the status word it was made of, where it has one.
    fn package_status(&self, registers: &dyn Registers) -> Result<Option<PackageStatus>, HwError>;
    /// Where the processor's protection starts, as opened or last followed.
    fn limit(&self) -> Limit;
    /// `TjMax`, where the processor reports one.
    fn tj_max(&self) -> Option<f32>;
    /// The TCC offset, where the processor reports `TjMax`.
    fn tcc_offset(&self) -> Option<f32>;
    /// The registers behind the throttling point, read again.
    fn throttle_now(&self, registers: &dyn Registers) -> Result<Option<ThrottleNow>, HwError>;
    /// Takes another `TjMax` and throttling point; whether anything changed.
    fn follow_point(&mut self, tj_max: f32, throttle: f32) -> bool;
    /// Each core's temperature, one sweep.
    fn per_core(&self, registers: &dyn Registers) -> Vec<Option<f32>>;
    /// Each core's voltage, one sweep.
    fn per_core_voltage(&self, registers: &dyn Registers) -> Vec<Option<f32>>;
    /// Whether the processor gives what a clock is reckoned from.
    fn clocks_are_read(&self, registers: &dyn Registers) -> bool;
    /// Each core's temperature, voltage and clock, one visit to each.
    fn per_core_sweep(&mut self, registers: &dyn Registers) -> Vec<CoreReading>;
    /// Which quantities the sweep gives per core.
    fn core_kinds(&self) -> CoreKinds;
    /// The regulator's words and the core and SoC voltage made of them now,
    /// where the processor passes them on; `None` where it does not.
    fn regulator(&self, registers: &dyn Registers) -> Option<RegulatorWords>;
    /// The chiplets that answered when the processor was opened.
    fn ccd_indices(&self) -> &[u8];
    /// What the processor says of its power limits, its design power and
    /// its turbo ratios, each register by itself.
    fn power_facts(&self, registers: &dyn Registers, processor: &Processor) -> PowerFacts;
    /// Those chiplets' temperatures now.
    fn per_ccd(&self, registers: &dyn Registers) -> Vec<Option<f32>>;
}

/// A vendor's module, loaded: its registers, and where its blob came from.
pub(crate) type ModuleRegisters = (Box<dyn Registers>, ModuleSource);

/// A vendor's reading of one opened processor.
type Vendored = Box<dyn ProcessorVendor>;

/// What is asked of a vendor before one of its processors is open.
///
/// One per vendor's file, listed in [`VENDORS`]: whether a processor is
/// one of its own, which module reads it, what is held while the first
/// reads happen, and the opening itself.
struct Opening {
    /// Whether this build reads `processor` through this vendor's file.
    supports: fn(&Processor) -> bool,
    /// Loads the vendor's module: its registers and where its blob came from.
    load: fn(&'static Library) -> Result<ModuleRegisters, HwError>,
    /// What is held across the opening of the real processor.
    hold: fn() -> Result<Option<BusLock>, HwError>,
    /// Opens the processor through `registers`; `Ok(None)` where they say
    /// nothing to rely on.
    open: fn(&Processor, &dyn Registers) -> Result<Option<Vendored>, HwError>,
}

/// The vendors this build reads, asked in this order. A processor no entry
/// supports is not read at all.
const VENDORS: [&Opening; 2] = [&intel::OPENING, &amd::OPENING];

/// The entry that reads `processor`, if any.
fn opening(processor: &Processor) -> Option<&'static Opening> {
    VENDORS
        .into_iter()
        .find(|opening| (opening.supports)(processor))
}

/// What the processor of this machine reports about itself.
///
/// It was called `CpuTemperature` while a temperature was all it carried.
/// It now carries a voltage and a clock as well, and a name that says
/// "temperature" over a struct holding three different quantities is how
/// this project spent a day finding the same class of bug five times.
pub struct CpuReadings {
    registers: Box<dyn Registers>,
    vendor: Box<dyn ProcessorVendor>,
    processor: Processor,
    module_source: Option<ModuleSource>,
    /// What each logical processor's tick counts stood at last time.
    ///
    /// Beside the clock counters and for the same reason: a load is a
    /// difference, so the first reading produces the pair the second one is
    /// measured against (ADR-0049).
    loads: load::CoreLoad,
}

impl std::fmt::Debug for CpuReadings {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CpuReadings")
            .field("vendor", &self.vendor)
            .field("processor", &self.processor)
            .finish_non_exhaustive()
    }
}

impl CpuReadings {
    /// Opens the temperature of this machine's processor.
    ///
    /// `Ok(None)` for a processor this build cannot read: another vendor, a
    /// family neither module serves, one without a package temperature, or one
    /// whose first reading says nothing. That is not a failure of the machine -
    /// but without it the emergency rule has no source (ADR-0020), which the
    /// service has to say.
    ///
    /// # Errors
    ///
    /// Where the vendor's module cannot be loaded - [`HwError::Hresult`] from
    /// the driver, [`HwError::BlobMismatch`] for a blob that is not the one
    /// shipped, [`HwError::Access`] for a blob file that cannot be read -,
    /// where AMD's PCI bus lock is not had ([`HwError::BusBusy`],
    /// [`HwError::BusRefused`], [`HwError::Access`]), or where one of the
    /// first reads fails, as in [`Self::with`].
    pub fn open(library: &'static Library) -> Result<Option<Self>, HwError> {
        let processor = Processor::this_one();
        let Some(opening) = opening(&processor) else {
            return Ok(None);
        };
        let (registers, source) = (opening.load)(library)?;
        // Held until the first reads are done (AMD's bus lock, `amd.rs`).
        let _held = (opening.hold)()?;
        let mut opened = Self::with(processor, registers)?;
        if let Some(opened) = &mut opened {
            opened.module_source = Some(source);
        }
        Ok(opened)
    }

    /// Opens the temperature of the described processor through the given
    /// registers - the real ones, or in tests a set of values.
    ///
    /// # Errors
    ///
    /// Where one of the first reads fails - on Intel `TjMax`, the TCC offset
    /// or the package temperature; on AMD the temperature - with what
    /// [`Registers::read_msr`] or [`Registers::read_smn`] reports.
    pub fn with(
        processor: Processor,
        registers: Box<dyn Registers>,
    ) -> Result<Option<Self>, HwError> {
        let Some(opening) = opening(&processor) else {
            return Ok(None);
        };
        let Some(vendor) = (opening.open)(&processor, registers.as_ref())? else {
            return Ok(None);
        };
        let opened = Self {
            registers,
            vendor,
            processor,
            module_source: None,
            loads: load::CoreLoad::default(),
        };
        // A first reading that says nothing is no source to rely on.
        Ok(opened.read()?.map(|_| opened))
    }

    /// The temperature now, in degrees Celsius.
    ///
    /// `None` while the processor says the value is not valid: that is not a
    /// cool processor, and must not be taken for one.
    ///
    /// # Errors
    ///
    /// Where the temperature's register cannot be read, with what
    /// [`Registers::read_msr`] or [`Registers::read_smn`] reports.
    pub fn read(&self) -> Result<Option<f32>, HwError> {
        self.vendor.read(self.registers.as_ref())
    }

    /// The package's temperature with the word it was made of - one reading
    /// of the one register [`Self::read`] reads, and nothing more.
    ///
    /// `Ok(None)` on AMD, whose temperature has no such word beside it.
    ///
    /// LibreHardwareMonitor takes the valid bit and the readout from this
    /// register and nothing else (`IntelCpu.cs`, lines 620-623). Three of its
    /// low bits say more; see [`PackageStatus`]. The temperature is `TjMax`
    /// less the readout, the TCC offset not taken off, so a reading above the
    /// throttling point is no mistake of this arithmetic.
    ///
    /// # Errors
    ///
    /// Where the package's thermal status register cannot be read, with what
    /// [`Registers::read_msr`] reports.
    pub fn package_status(&self) -> Result<Option<PackageStatus>, HwError> {
        self.vendor.package_status(self.registers.as_ref())
    }

    /// The indices of the chiplets that answered, for their identifiers.
    ///
    /// Which answer is asked once, when this is opened (ADR-0046). The index
    /// and not the position: where chiplet 0 is absent and 1 answers, the
    /// one that answers is still chiplet 1. An identifier that counted
    /// answers instead would move the moment a chiplet fell silent.
    #[must_use]
    pub fn ccd_indices(&self) -> &[u8] {
        self.vendor.ccd_indices()
    }

    /// The temperature of each chiplet that answered, in the same order as
    /// [`Self::ccd_indices`].
    ///
    /// Empty on Intel, which reports per core instead, and on a model the
    /// table does not name. An entry is `None` where a chiplet that answered
    /// at the start says nothing now - which is not a cool chiplet.
    ///
    /// These are Tdie and the package reading is Tctl (ADR-0046). The two
    /// are not the same reference, and nothing here mixes them.
    #[must_use]
    pub fn per_ccd(&self) -> Vec<Option<f32>> {
        self.vendor.per_ccd(self.registers.as_ref())
    }

    /// The voltage of each core, in volts, in the order Windows lists them.
    ///
    /// **Read standing on the core**, like the temperature and the counters
    /// beside it. This was one unpinned read returning one value, on the
    /// stated grounds that `IA32_PERF_STATUS` is readable from any core and
    /// that the cores share a rail. Both halves of that are wrong on a hybrid
    /// processor, and a Core Ultra 7 155H is one: the readings recorded on it
    /// give fourteen different voltages, core by core - an E-core at 0.795 V
    /// beside a P-core at 0.690 V - while their one package-wide value reads
    /// nought. Nought is exactly what the unpinned read returned, so the
    /// sensor was never offered and the page showed no voltage at all.
    ///
    /// LibreHardwareMonitor pins for the same reason (`IntelCpu.cs:735`,
    /// `ReadMsr(IA32_PERF_STATUS, out eax, out edx, Affinity)`).
    ///
    /// On AMD it is the voltage each core asks for - bits 21:14 of its
    /// P-state status, read standing on it as well -, a request and not a
    /// measurement ([`CoreVoltage::Requested`], ADR-0183).
    ///
    /// Empty where the topology could not be read. `None` for a core that
    /// answered nothing and for one whose field is nought - on this processor
    /// the last two cores - by count its two low-power efficient cores
    /// (ADR-0049) - give a temperature and a clock in the same visit but
    /// never a voltage (`docs/03-hardware/register-dumps/detailed-core-ultra-7-155h-2026-10-21.txt`,
    /// `Core #15` and `Core #16`), and a nought there is the absence of a
    /// reading rather than a core at nought volts. Which of the two it is
    /// there - the field at nought or the read refused - is not recorded.
    /// The service offers no voltage sensor for such cores at the end of the
    /// list (`voltage_cores` in `hwcockpitd`).
    ///
    /// A sweep of its own, like [`per_core`](Self::per_core) and for the same
    /// use.
    #[must_use]
    pub fn per_core_voltage(&self) -> Vec<Option<f32>> {
        self.vendor.per_core_voltage(self.registers.as_ref())
    }

    /// Whether this processor gives what a clock is reckoned from.
    ///
    /// Asked when the sensors are settled: the first sweep reports no clock
    /// on any processor, because a clock is a difference, so the sweep itself
    /// cannot say whether there will ever be one.
    #[must_use]
    pub fn clocks_are_read(&self) -> bool {
        self.vendor.clocks_are_read(self.registers.as_ref())
    }

    /// How busy each core has been, in percent, in the order Windows lists
    /// them (ADR-0049).
    ///
    /// Needs no driver and no rights: this is the operating system's own
    /// bookkeeping, not a register. Empty where the call said nothing and
    /// where the topology could not be read; `None` for a core on the first
    /// call, because a load is a difference like a clock is.
    ///
    /// Per core, with the threads of a core summed before the division: the
    /// temperature and the clock are per core, and three lists of different
    /// lengths are three lists nobody can lay beside one another.
    pub fn per_core_load(&mut self) -> Vec<Option<f32>> {
        self.loads.read(&cores::all())
    }

    /// The temperature, the voltage and the clock of each core, in the order
    /// Windows lists them - **with one visit to each core** (ADR-0140).
    ///
    /// Every register here answers for the core the read runs on, so reading
    /// one means binding the thread to that core first (`cores::on`). This
    /// used to be three sweeps, one per quantity, as LibreHardwareMonitor
    /// makes them (`IntelCpu.cs`, `Update()`: lines 585-607 for the
    /// temperature, 637-685 for the clock, 732-745 for the voltage, each
    /// read bound through `PawnIo/IntelMsr.cs`). On a machine whose
    /// processors are all busy, a thread that asks for one particular
    /// processor waits its turn there, and three sweeps over sixteen cores
    /// were 48 such waits. The service's log has one pass taking up to
    /// thirteen seconds under load; that these waits are where they went is
    /// inferred and not measured (ADR-0140). A read on the target processor
    /// that does not move whoever asked is open to code inside the kernel,
    /// not to a program. What is open is to ask everything while standing there
    /// once: four reads in one visit, a third of the bindings.
    ///
    /// The four are read independently. A core that refuses one register
    /// still reports the others; only a core the thread could not be bound
    /// to reports nothing at all.
    ///
    /// On AMD (ADR-0183) a visit reads other registers - the core's energy
    /// counter, its P-state status and AMD's two read-only counters - and
    /// gives no temperature, the voltage the core asks for, the clock and
    /// the power; see `amd/visit.rs`. Which of the four a processor gives is
    /// [`core_kinds`](Self::core_kinds).
    ///
    /// Empty where the topology could not be read. In an entry:
    ///
    /// - `celsius` is `None` where the core says its value is not valid. A
    ///   core that answers nothing is not a cool core.
    /// - `volts` is `None` for a field of nought - see
    ///   [`per_core_voltage`](Self::per_core_voltage).
    /// - `mhz` is `None` on the first sweep and for a core that did not
    ///   answer: **a clock is a difference**, and one reading of a counter is
    ///   not one. It is `base_ratio * 100 MHz * (dAPERF / dMPERF)` - the
    ///   ratio the processor says it runs at without turbo, times how far the
    ///   core's own counter got against the one that ticks at that nominal
    ///   rate. There is no register holding a frequency; this is the
    ///   measurement, not a substitute for one. Counters that went
    ///   backwards (a core that slept, a machine that resumed) produce no
    ///   clock rather than a wrapped one, and the next sweep has a fresh pair to
    ///   measure against. `None` throughout where the processor does not
    ///   give its ratio ([`clocks_are_read`](Self::clocks_are_read)).
    /// - `effective_mhz` is `None` on the first sweep, for a core that did
    ///   not answer and where a counter went backwards, as `mhz` is; also
    ///   for a stretch shorter than 10 ms or longer than 30 s
    ///   (`rapl::SHORTEST_SPAN_S`, `rapl::LONGEST_SPAN_S`) and above four
    ///   times the nominal clock. It is APERF's difference over the wall
    ///   time between the two visits, and so lower than `mhz` by the share
    ///   of the stretch the core slept. Not offered as a sensor: the
    ///   service's clock sensors carry `mhz` (decided on 2026-10-22; from
    ///   2026-10-21 they carried this one).
    pub fn per_core_sweep(&mut self) -> Vec<CoreReading> {
        self.vendor.per_core_sweep(self.registers.as_ref())
    }

    /// Which quantities [`per_core_sweep`](Self::per_core_sweep) gives per
    /// core on this processor - settled by its vendor, so that a sensor is
    /// offered for a quantity the first sweep had nothing of yet.
    #[must_use]
    pub fn core_kinds(&self) -> CoreKinds {
        self.vendor.core_kinds()
    }

    /// The core and SoC voltage the board's regulator reports to the
    /// processor, read now (ADR-0183).
    ///
    /// AMD only, and only on the families and models whose words the
    /// template names (`amd/svi2.rs`): three words of the management
    /// network, each under the bus lock. Both `None` on Intel and on every
    /// other model, and either where its plane says it does not report.
    #[must_use]
    pub fn regulator(&self) -> Regulator {
        self.regulator_words()
            .map(|words| words.decoded)
            .unwrap_or_default()
    }

    /// The same reading with the three words it was made of and where each
    /// lies (ADR-0160): the same three reads, not one more. `None` where
    /// the processor's words are not known - on Intel and on every AMD
    /// model `amd/svi2.rs` does not name.
    #[must_use]
    pub fn regulator_words(&self) -> Option<RegulatorWords> {
        self.vendor.regulator(self.registers.as_ref())
    }

    /// How the operating system ranks each core, in the same order as
    /// [`per_core`](Self::per_core) (ADR-0050).
    ///
    /// 0 is the least capable class, higher is more capable. A **number**, not
    /// a name: it is relative and open ended, so it says that one core is
    /// ranked above another and nothing about which microarchitecture either
    /// belongs to. What the ranks are called is a decision about words and
    /// belongs to the interface (ADR-0044).
    ///
    /// The same field the Windows scheduler goes by, out of the record this
    /// module already walks - no CPUID, no driver, no right. All zero where
    /// the cores are alike, and empty where the topology could not be read.
    #[must_use]
    pub fn per_core_class(&self) -> Vec<u8> {
        cores::all()
            .into_iter()
            .map(|core| core.efficiency_class)
            .collect()
    }

    /// The temperature of each core, in the order Windows lists them.
    ///
    /// Empty on AMD and on a machine whose topology could not be read: this
    /// is breadth for the monitor (F-050), never the source the emergency
    /// rule needs. That one is the package, and it stays the package - a
    /// rule that followed the hottest core would fire on a number the
    /// throttle point does not refer to (ADR-0020).
    ///
    /// An entry is `None` where that core said its value is not valid. A
    /// core that answers nothing is not a cool core.
    ///
    /// A sweep of its own, for a report of one moment. What reads every
    /// second goes through [`per_core_sweep`](Self::per_core_sweep), which
    /// visits a core once for everything (ADR-0140).
    #[must_use]
    pub fn per_core(&self) -> Vec<Option<f32>> {
        self.vendor.per_core(self.registers.as_ref())
    }

    /// Where the processor's own protection starts, if it says.
    #[must_use]
    pub fn limit(&self) -> Limit {
        self.vendor.limit()
    }

    /// `TjMax`, where the processor reports one.
    #[must_use]
    pub fn tj_max(&self) -> Option<f32> {
        self.vendor.tj_max()
    }

    /// The TCC offset, where the processor reports `TjMax`: how far below it
    /// throttling begins. Zero where the offset is not programmable.
    #[must_use]
    pub fn tcc_offset(&self) -> Option<f32> {
        self.vendor.tcc_offset()
    }

    /// What the processor says of its power limits, the power it is
    /// designed for and its turbo ratios ([`PowerFacts`]) - read now, each
    /// register by itself: one the processor does not have costs that value
    /// alone.
    ///
    /// Read, never written: the power limit register is on the module's
    /// write list too, and the calls HardwareCockpit can make do not include the
    /// write (`cpu/calls.rs`).
    #[must_use]
    pub fn power_facts(&self) -> PowerFacts {
        self.vendor
            .power_facts(self.registers.as_ref(), &self.processor)
    }

    /// What the two registers behind the throttling point say **now** - read
    /// again, where [`Self::limit`], [`Self::tj_max`] and
    /// [`Self::tcc_offset`] are what they said when this was opened.
    ///
    /// `Ok(None)` on AMD, which has neither register. Nothing this keeps is
    /// changed by asking: every temperature goes on being reckoned from the
    /// `TjMax` of the opening. Whether that is right is what this is here to
    /// find out - one machine's firmware gave no offset nineteen seconds
    /// after it came up and one of 18 K seven hours later, in the same run
    /// (seen on 2026-10-13).
    ///
    /// LibreHardwareMonitor reads the register once, in its constructor
    /// (`IntelCpu.cs`, `GetTjMaxFromMsr`, lines 544-556); this reads it
    /// again whenever it is asked.
    ///
    /// Both registers describe the package, so no core is stood on.
    ///
    /// # Errors
    ///
    /// Where either register cannot be read, with what [`Registers::read_msr`]
    /// reports.
    pub fn throttle_now(&self) -> Result<Option<ThrottleNow>, HwError> {
        self.vendor.throttle_now(self.registers.as_ref())
    }

    /// Takes `TjMax` and the throttling point the registers say now, where
    /// they are another than the ones this was opened with (ADR-0151).
    ///
    /// From the next reading on every temperature is reckoned against the
    /// new `TjMax` and [`Self::limit`] says the new throttling point. Read
    /// where they are read: [`Self::throttle_now`] says what to take.
    /// Nothing on AMD, which reports neither; and nothing for a `TjMax` of
    /// nought, which is no answer. Returns whether anything changed.
    pub fn follow(&mut self, now: &ThrottleNow) -> bool {
        match (now.tj_max, now.throttle()) {
            (Some(tj_max), Some(throttle)) => self.follow_point(tj_max, throttle),
            _ => false,
        }
    }

    /// The same as [`Self::follow`] with the two numbers alone, for a second
    /// handle onto the same processor that is told what the first one read.
    pub fn follow_point(&mut self, new_tj_max: f32, new_throttle: f32) -> bool {
        self.vendor.follow_point(new_tj_max, new_throttle)
    }

    /// The PawnIO module this temperature is read through.
    #[must_use]
    pub fn module(&self) -> &'static str {
        self.vendor.module()
    }

    /// Which reading this is.
    #[must_use]
    pub fn reading(&self) -> Reading {
        self.vendor.reading()
    }

    /// The processor it belongs to.
    #[must_use]
    pub fn processor(&self) -> &Processor {
        &self.processor
    }

    /// Where the module blob came from; `None` when no module was loaded.
    #[must_use]
    pub fn module_source(&self) -> Option<&ModuleSource> {
        self.module_source.as_ref()
    }
}

/// A core's clock from the two counters, in megahertz - on both vendors.
///
/// `worked` is how far APERF got and `elapsed` how far MPERF got, both over
/// the same stretch of the same core. MPERF counts at the nominal rate - on
/// Intel the ratio without turbo, on AMD P0 -, so their ratio is what the
/// core ran at against what it nominally runs at.
///
/// Worked out in whole per mille rather than in floating point: the counters
/// run into the billions, and a float wide enough for the division is not
/// wide enough to hold them exactly.
///
/// `None` outside an eighth of nominal to four times it. Beyond that the
/// pair is not a measurement of this stretch - a core came back from sleep,
/// or the counters were reset in the meantime - and a number from it would be
/// a clock no silicon ran at.
fn clock_mhz(nominal: f32, elapsed: u64, worked: u64) -> Option<f32> {
    if elapsed == 0 {
        return None;
    }
    let share = u16::try_from(u128::from(worked) * 1000 / u128::from(elapsed)).ok()?;
    (125..=4000)
        .contains(&share)
        .then(|| nominal * f32::from(share) / 1000.0)
}

/// A core's two counters as one visit read them - MPERF and APERF, on AMD
/// their read-only copies - and when.
pub(in crate::cpu) type Counted = ((u64, u64), Instant);

/// What two readings of a core's counters make, in megahertz: the clock
/// while it was awake ([`clock_mhz`]) and its effective clock
/// ([`effective_mhz`]). Neither where a counter went backwards - a core that
/// slept, a machine that resumed: neither difference is then one of this
/// stretch.
pub(in crate::cpu) fn clocks(
    nominal: f32,
    before: Counted,
    now: Counted,
) -> (Option<f32>, Option<f32>) {
    let ((nominal_before, ran_before), then) = before;
    let ((nominal_now, ran_now), at) = now;
    let (Some(elapsed), Some(worked)) = (
        nominal_now.checked_sub(nominal_before),
        ran_now.checked_sub(ran_before),
    ) else {
        return (None, None);
    };
    (
        clock_mhz(nominal, elapsed, worked),
        effective_mhz(nominal, worked, at.saturating_duration_since(then)),
    )
}

/// A core's effective clock, in megahertz: how far APERF got over the wall
/// time of the stretch, sleep included (`Amd17Cpu.cs`, lines 577-619). APERF
/// stands still while the core sleeps, so this is the clock averaged over
/// the whole stretch, where [`clock_mhz`] is the clock while it was awake.
///
/// `None` for a stretch shorter than [`rapl::SHORTEST_SPAN_S`] or longer
/// than [`rapl::LONGEST_SPAN_S`], as a power is, and above four times
/// `nominal`, the bound [`clock_mhz`] holds the clock to: a count that
/// large over that stretch is a counter reset in the meantime, not a clock.
/// The template bounds the count to 20 000 million instead.
fn effective_mhz(nominal: f32, worked: u64, span: Duration) -> Option<f32> {
    let seconds = span.as_secs_f64();
    if !(rapl::SHORTEST_SPAN_S..=rapl::LONGEST_SPAN_S).contains(&seconds) {
        return None;
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "a count over at most 30 s, far inside the 53 bits an f64 holds exactly"
    )]
    let counted = worked as f64;
    let mhz = counted / seconds / 1e6;
    if !mhz.is_finite() || mhz > f64::from(nominal) * 4.0 {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "at most four times a nominal clock in megahertz, far inside an f32"
    )]
    let narrowed = mhz as f32;
    Some(narrowed)
}

#[cfg(test)]
mod tests {
    use super::amd::*;
    use super::intel::*;
    use super::*;
    use std::collections::HashMap;

    /// Register values instead of a processor.
    struct Fixture {
        msr: HashMap<u32, u64>,
        smn: HashMap<u32, u32>,
    }

    impl Registers for Fixture {
        fn read_msr(&self, index: u32) -> Result<u64, HwError> {
            self.msr
                .get(&index)
                .copied()
                .ok_or_else(|| HwError::Denied(format!("MSR 0x{index:X} denied")))
        }

        fn read_smn(&self, address: u32) -> Result<u32, HwError> {
            self.smn
                .get(&address)
                .copied()
                .ok_or_else(|| HwError::Denied(format!("SMN 0x{address:X} denied")))
        }
    }

    fn registers(msr: &[(u32, u64)], smn: &[(u32, u32)]) -> Box<dyn Registers> {
        Box::new(Fixture {
            msr: msr.iter().copied().collect(),
            smn: smn.iter().copied().collect(),
        })
    }

    /// The four bytes of a vendor string as CPUID spreads them.
    fn vendor_leaf(name: &[u8; 12]) -> [u32; 4] {
        let word =
            |at: usize| u32::from_le_bytes([name[at], name[at + 1], name[at + 2], name[at + 3]]);
        [0x20, word(0), word(8), word(4)]
    }

    /// This machine: a Core Ultra 7 155H, Meteor Lake, family 6 model 0xAA.
    fn meteor_lake() -> Processor {
        Processor::from_leaves(
            vendor_leaf(b"GenuineIntel"),
            [0x000A_06A4, 0, 0, 0],
            Some([1 << 6, 0, 0, 0]),
            [[0; 4]; 3],
        )
    }

    /// A Ryzen 9 7950X: family 19h, model 61h.
    fn raphael() -> Processor {
        Processor::from_leaves(
            vendor_leaf(b"AuthenticAMD"),
            [0x00A6_0F12, 0, 0, 0],
            None,
            [[0; 4]; 3],
        )
    }

    /// A clock is a difference, and the numbers it is made of are large.
    ///
    /// MPERF counts at the nominal rate, APERF at the rate the core ran, so
    /// equal differences mean the core ran at nominal. The counters reach
    /// into the billions within a second, which is why the share is worked
    /// out in whole per mille: an `f32` cannot hold three thousand million
    /// exactly, and a clock computed from two rounded counters is a clock
    /// nobody ran at.
    #[test]
    fn a_clock_is_the_ratio_of_two_counters() {
        let nominal = 3_000.0;
        assert_eq!(clock_mhz(nominal, 1_000_000, 1_000_000), Some(3_000.0));
        assert_eq!(clock_mhz(nominal, 1_000_000, 500_000), Some(1_500.0));
        assert_eq!(clock_mhz(nominal, 1_000_000, 1_400_000), Some(4_200.0));

        // A second of a 3 GHz core, counted exactly.
        assert_eq!(
            clock_mhz(nominal, 3_000_000_000, 3_000_000_000),
            Some(3_000.0),
            "numbers past what an f32 holds exactly"
        );
    }

    /// Nothing measured, nothing said.
    ///
    /// The first call for a core has no earlier pair to measure against, a
    /// core that slept comes back with counters that went nowhere or
    /// backwards, and a resume can reset them entirely. None of those is a
    /// clock, and none of them is nought megahertz either.
    #[test]
    fn counters_that_say_nothing_produce_no_clock() {
        assert_eq!(clock_mhz(3_000.0, 0, 0), None, "no stretch to measure");
        assert_eq!(clock_mhz(3_000.0, 1_000_000, 1_000), None, "a core asleep");
        assert_eq!(
            clock_mhz(3_000.0, 1_000, 1_000_000),
            None,
            "counters reset in the meantime"
        );
    }

    /// The voltage sits in bits 47:32 and is counted in 8192ths.
    #[test]
    fn a_voltage_is_read_out_of_the_high_half() {
        // 1.0 V is 8192 steps, placed at bit 32.
        assert_eq!(volts(8_192u64 << 32), Some(1.0));
        // A plausible idle voltage, and the low half must not reach it.
        let word = (9_011u64 << 32) | 0xFFFF_FFFF;
        let read = volts(word).expect("a voltage");
        assert!((read - 1.1).abs() < 0.001, "{read}");
    }

    /// A processor with nothing to say answers nought, and nought volts is
    /// not a voltage a running core is at.
    #[test]
    fn nought_volts_is_no_reading() {
        assert_eq!(volts(0), None);
        assert_eq!(volts(0xFFFF_FFFF), None, "only the low half answered");
    }

    #[test]
    fn cpuid_leaves_become_vendor_family_and_model() {
        let intel = meteor_lake();
        assert_eq!(intel.vendor, Vendor::Intel);
        assert_eq!((intel.family, intel.model), (6, 0xAA));
        assert!(intel.package_thermal);

        let amd = raphael();
        assert_eq!(amd.vendor, Vendor::Amd);
        assert_eq!((amd.family, amd.model), (0x19, 0x61));
    }

    #[test]
    fn the_brand_string_is_read_from_its_three_leaves() {
        let text = b"Intel(R) Core(TM) Ultra 7 155H\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";
        let mut leaves = [[0u32; 4]; 3];
        for (index, chunk) in text.chunks(4).enumerate() {
            leaves[index / 4][index % 4] =
                u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }
        let processor = Processor::from_leaves(
            vendor_leaf(b"GenuineIntel"),
            [0x000A_06A4, 0, 0, 0],
            None,
            leaves,
        );
        assert_eq!(processor.brand, "Intel(R) Core(TM) Ultra 7 155H");
    }

    /// `TjMax` 110, as recorded on a Core Ultra 7 155H;
    /// zero is no answer.
    #[test]
    fn tj_max_is_bits_23_to_16() {
        assert_eq!(tj_max(110 << 16), Some(110.0));
        assert_eq!(tj_max(0x0A64_0000 | (0x55 << 8)), Some(100.0));
        assert_eq!(tj_max(0), None);
    }

    /// The offset only counts where the platform says it is programmable.
    #[test]
    fn the_tcc_offset_needs_platform_info_bit_30() {
        let target = (10 << 24) | (110 << 16);
        assert_eq!(tcc_offset(target, 0), 0);
        assert_eq!(tcc_offset(target, 1 << 30), 10);
        // Bits above 29 are not part of it; bit 31 is the lock.
        assert_eq!(tcc_offset(target | (1 << 31) | (1 << 30), 1 << 30), 10);
    }

    #[test]
    fn the_package_reads_tj_max_less_the_distance_and_only_when_valid() {
        let valid = 1u64 << 31;
        assert_eq!(therm_celsius(valid | (38 << 16), 110.0), Some(72.0));
        assert_eq!(therm_celsius(valid, 110.0), Some(110.0));
        assert_eq!(therm_celsius(38 << 16, 110.0), None, "bit 31 clear");
        // Bit 23 is not part of the distance here.
        assert_eq!(
            therm_celsius(valid | (1 << 23) | (18 << 16), 110.0),
            Some(92.0)
        );
    }

    #[test]
    fn tctl_is_eighths_of_a_degree_with_the_range_offset() {
        // 72 degrees: 576 eighths.
        assert_eq!(tctl_celsius(576 << 21), Some(72.0));
        // The same count with the range bit set is 49 lower.
        assert_eq!(tctl_celsius((576 << 21) | (1 << 19)), Some(23.0));
        assert_eq!(tctl_celsius((576 << 21) | 0x3_0000), Some(23.0));
        // One of the two select bits alone is not the range.
        assert_eq!(tctl_celsius((576 << 21) | 0x1_0000), Some(72.0));
        assert_eq!(tctl_celsius(PCI_ERROR_RESPONSE), None);
    }

    /// This machine as it should come up: package 72 degrees, throttling at
    /// 110 - no programmable offset.
    #[test]
    fn an_intel_processor_opens_with_its_throttle_point() {
        let opened = CpuReadings::with(
            meteor_lake(),
            registers(
                &[
                    (IA32_TEMPERATURE_TARGET, 110 << 16),
                    (MSR_PLATFORM_INFO, 0),
                    (IA32_PACKAGE_THERM_STATUS, (1 << 31) | (38 << 16)),
                ],
                &[],
            ),
        )
        .expect("readable")
        .expect("supported");

        assert_eq!(opened.reading(), Reading::Package);
        assert_eq!(opened.limit(), Limit::Throttle(110.0));
        assert_eq!(opened.tj_max(), Some(110.0));
        assert_eq!(opened.read().expect("readable"), Some(72.0));
    }

    /// With a programmable offset of 10, the processor throttles at 100 -
    /// which is where the emergency rule has to be.
    #[test]
    fn a_tcc_offset_lowers_the_throttle_point() {
        let opened = CpuReadings::with(
            meteor_lake(),
            registers(
                &[
                    (IA32_TEMPERATURE_TARGET, (10 << 24) | (110 << 16)),
                    (MSR_PLATFORM_INFO, 1 << 30),
                    (IA32_PACKAGE_THERM_STATUS, (1 << 31) | (38 << 16)),
                ],
                &[],
            ),
        )
        .expect("readable")
        .expect("supported");
        assert_eq!(opened.limit(), Limit::Throttle(100.0));
        assert_eq!(opened.tcc_offset(), Some(10.0));
        assert_eq!(opened.module(), "IntelMSR");
    }

    /// The word beside the temperature: one read of the package's register,
    /// the same temperature [`CpuReadings::read`] makes of it, and the three
    /// bits [`PackageStatus`] reads.
    #[test]
    fn the_packages_status_is_the_temperature_and_its_word() {
        let asked = |word: u64| {
            CpuReadings::with(
                meteor_lake(),
                registers(
                    &[
                        (IA32_TEMPERATURE_TARGET, (18 << 24) | (110 << 16)),
                        (MSR_PLATFORM_INFO, 1 << 30),
                        (IA32_PACKAGE_THERM_STATUS, word),
                    ],
                    &[],
                ),
            )
            .expect("readable")
            .expect("supported")
            .package_status()
            .expect("readable")
            .expect("Intel")
        };
        let valid = 1u64 << 31;

        // 94 degrees: sixteen under TjMax, two above where it throttles.
        let quiet = asked(valid | (16 << 16));
        assert_eq!(quiet.celsius, Some(94.0));
        assert!(!quiet.throttling() && !quiet.power_limited() && !quiet.critical_logged());

        let held = asked(valid | (16 << 16) | 1);
        assert_eq!(held.celsius, Some(94.0), "the low bits are not the readout");
        assert!(held.throttling());
        assert!(!held.power_limited());

        let limited = asked(valid | (40 << 16) | (1 << 10) | (1 << 5));
        assert!(limited.power_limited() && limited.critical_logged());
        assert!(!limited.throttling());
        assert_eq!(limited.word, valid | (40 << 16) | (1 << 10) | (1 << 5));
    }

    /// Registers a test may change after the processor was opened.
    struct Moving(std::sync::Arc<std::sync::Mutex<HashMap<u32, u64>>>);

    impl Registers for Moving {
        fn read_msr(&self, index: u32) -> Result<u64, HwError> {
            self.0
                .lock()
                .expect("the registers")
                .get(&index)
                .copied()
                .ok_or_else(|| HwError::Denied(format!("MSR 0x{index:X} denied")))
        }

        fn read_smn(&self, address: u32) -> Result<u32, HwError> {
            Err(HwError::Denied(format!("SMN 0x{address:X} denied")))
        }
    }

    /// What one machine did on 2026-10-13: no offset when the service
    /// opened the processor, 18 K later in the same run. Asked again, the
    /// registers say what they say now - and what was opened stays what it
    /// was, which is the gap the asking is there to measure.
    #[test]
    fn the_throttling_point_asked_again_is_the_registers_of_now() {
        let words = std::sync::Arc::new(std::sync::Mutex::new(HashMap::from([
            (IA32_TEMPERATURE_TARGET, 110u64 << 16),
            (MSR_PLATFORM_INFO, 1u64 << 30),
            (IA32_PACKAGE_THERM_STATUS, (1u64 << 31) | (38 << 16)),
        ])));
        let opened = CpuReadings::with(
            meteor_lake(),
            Box::new(Moving(std::sync::Arc::clone(&words))),
        )
        .expect("readable")
        .expect("supported");

        let first = opened.throttle_now().expect("readable").expect("Intel");
        assert_eq!(first.tcc_offset, 0);
        assert_eq!(first.throttle(), Some(110.0));

        let later = (18u64 << 24) | (110 << 16);
        words
            .lock()
            .expect("the registers")
            .insert(IA32_TEMPERATURE_TARGET, later);

        let second = opened.throttle_now().expect("readable").expect("Intel");
        assert_eq!(second.target, later);
        assert_eq!(second.platform_info, 1 << 30);
        assert_eq!(second.tj_max, Some(110.0));
        assert_eq!(second.tcc_offset, 18);
        assert_eq!(second.throttle(), Some(92.0));
        assert_eq!(opened.limit(), Limit::Throttle(110.0), "as it was opened");
        assert_eq!(opened.read().expect("readable"), Some(72.0));
    }

    /// ADR-0151: what the registers say a minute later is taken - the
    /// throttling point the processor reports and the `TjMax` every
    /// temperature is reckoned against - and a reading with nothing new in
    /// it changes nothing.
    #[test]
    fn a_processor_follows_what_its_registers_say_now() {
        let words = std::sync::Arc::new(std::sync::Mutex::new(HashMap::from([
            (IA32_TEMPERATURE_TARGET, 110u64 << 16),
            (MSR_PLATFORM_INFO, 1u64 << 30),
            (IA32_PACKAGE_THERM_STATUS, (1u64 << 31) | (38 << 16)),
        ])));
        let mut opened = CpuReadings::with(
            meteor_lake(),
            Box::new(Moving(std::sync::Arc::clone(&words))),
        )
        .expect("readable")
        .expect("supported");
        let same = opened.throttle_now().expect("readable").expect("Intel");
        assert!(!opened.follow(&same), "nothing new");

        words
            .lock()
            .expect("the registers")
            .insert(IA32_TEMPERATURE_TARGET, (18u64 << 24) | (110 << 16));
        let later = opened.throttle_now().expect("readable").expect("Intel");
        assert!(opened.follow(&later));
        assert_eq!(opened.limit(), Limit::Throttle(92.0));
        assert_eq!(opened.tcc_offset(), Some(18.0));
        assert_eq!(
            opened.read().expect("readable"),
            Some(72.0),
            "TjMax as it was"
        );

        // A TjMax that moves moves every temperature with it.
        words
            .lock()
            .expect("the registers")
            .insert(IA32_TEMPERATURE_TARGET, (18u64 << 24) | (100 << 16));
        let lower = opened.throttle_now().expect("readable").expect("Intel");
        assert!(opened.follow(&lower));
        assert_eq!(opened.tj_max(), Some(100.0));
        assert_eq!(opened.read().expect("readable"), Some(62.0));

        // No TjMax is no answer, and is not taken.
        let silent = ThrottleNow {
            target: 0,
            platform_info: 1 << 30,
            tj_max: None,
            tcc_offset: 0,
        };
        assert!(!opened.follow(&silent));
        assert_eq!(opened.tj_max(), Some(100.0));
    }

    /// The offset is nought where the platform says it does not count, and
    /// the words say which nought it is.
    #[test]
    fn an_offset_the_platform_does_not_count_reads_nought_beside_its_words() {
        let opened = CpuReadings::with(
            meteor_lake(),
            registers(
                &[
                    (IA32_TEMPERATURE_TARGET, (18 << 24) | (110 << 16)),
                    (MSR_PLATFORM_INFO, 0),
                    (IA32_PACKAGE_THERM_STATUS, (1 << 31) | (38 << 16)),
                ],
                &[],
            ),
        )
        .expect("readable")
        .expect("supported");

        let now = opened.throttle_now().expect("readable").expect("Intel");
        assert_eq!(now.tcc_offset, 0);
        assert_eq!(now.target >> 24 & 0x3F, 18, "the field itself is there");
        assert_eq!(now.platform_info, 0);
    }

    /// No `TjMax`, no valid first reading, no package thermal management:
    /// no source, and not an error.
    #[test]
    fn an_intel_processor_without_an_answer_is_not_a_source() {
        let no_tj_max = registers(
            &[
                (IA32_TEMPERATURE_TARGET, 0),
                (MSR_PLATFORM_INFO, 0),
                (IA32_PACKAGE_THERM_STATUS, (1 << 31) | (38 << 16)),
            ],
            &[],
        );
        assert!(
            CpuReadings::with(meteor_lake(), no_tj_max)
                .expect("readable")
                .is_none()
        );

        let invalid = registers(
            &[
                (IA32_TEMPERATURE_TARGET, 110 << 16),
                (MSR_PLATFORM_INFO, 0),
                (IA32_PACKAGE_THERM_STATUS, 38 << 16),
            ],
            &[],
        );
        assert!(
            CpuReadings::with(meteor_lake(), invalid)
                .expect("readable")
                .is_none()
        );

        let mut old = meteor_lake();
        old.package_thermal = false;
        assert!(
            CpuReadings::with(old, registers(&[], &[]))
                .expect("nothing read")
                .is_none()
        );
    }

    /// A register the module refuses is an error, not a silent zero.
    #[test]
    fn a_refused_register_is_an_error() {
        assert!(CpuReadings::with(meteor_lake(), registers(&[], &[])).is_err());
    }

    #[test]
    fn an_amd_processor_opens_with_no_reported_limit() {
        let opened = CpuReadings::with(
            raphael(),
            registers(&[], &[(ZEN_REPORTED_TEMP_CTRL, 576 << 21)]),
        )
        .expect("readable")
        .expect("supported");

        assert_eq!(opened.reading(), Reading::Tctl);
        assert_eq!(opened.limit(), Limit::Unreported);
        assert_eq!(opened.tj_max(), None);
        assert_eq!(opened.throttle_now().expect("nothing is read"), None);
        assert_eq!(opened.package_status().expect("nothing is read"), None);
        assert_eq!(opened.read().expect("readable"), Some(72.0));
    }

    /// Families outside 17h to 1Ah, and other vendors, are not read at all.
    #[test]
    fn other_processors_are_not_read() {
        let mut bulldozer = raphael();
        bulldozer.family = 0x15;
        assert!(
            CpuReadings::with(bulldozer, registers(&[], &[]))
                .expect("nothing read")
                .is_none()
        );

        let mut other = raphael();
        other.vendor = Vendor::Other;
        assert!(
            CpuReadings::with(other, registers(&[], &[]))
                .expect("nothing read")
                .is_none()
        );
    }

    #[test]
    fn readings_are_named_for_what_they_are() {
        assert_eq!(Reading::Package.slug(), "package");
        assert_eq!(Reading::Tctl.slug(), "tctl");
        assert_eq!(Reading::Package.name(), "CPU Package");
    }

    /// Registers that write down in which order they were asked.
    ///
    /// The two counters move on with every read, so that a second sweep has
    /// a stretch to measure: APERF by half as much again as MPERF, which is a
    /// core running at one and a half times its nominal rate.
    struct Told {
        fixed: HashMap<u32, u64>,
        asked: std::sync::Arc<std::sync::Mutex<Vec<u32>>>,
        reads: std::sync::atomic::AtomicU64,
    }

    impl Registers for Told {
        fn read_msr(&self, index: u32) -> Result<u64, HwError> {
            self.asked.lock().expect("the list").push(index);
            let read = self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            match index {
                IA32_MPERF => Ok(read * 1_000_000),
                IA32_APERF => Ok(read * 1_500_000),
                _ => self
                    .fixed
                    .get(&index)
                    .copied()
                    .ok_or_else(|| HwError::Denied(format!("MSR 0x{index:X} denied"))),
            }
        }

        fn read_smn(&self, address: u32) -> Result<u32, HwError> {
            Err(HwError::Denied(format!("SMN 0x{address:X} denied")))
        }
    }

    /// A Meteor Lake that answers `fixed`, and the list of what it was asked.
    fn told(fixed: &[(u32, u64)]) -> (CpuReadings, std::sync::Arc<std::sync::Mutex<Vec<u32>>>) {
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let opened = CpuReadings::with(
            meteor_lake(),
            Box::new(Told {
                fixed: fixed.iter().copied().collect(),
                asked: std::sync::Arc::clone(&asked),
                reads: std::sync::atomic::AtomicU64::new(1),
            }),
        )
        .expect("readable")
        .expect("supported");
        asked.lock().expect("the list").clear();
        (opened, asked)
    }

    /// What every sweep below is read from: `TjMax` 110, a ratio of 30, a
    /// core 40 under its limit and at one volt.
    fn a_core() -> Vec<(u32, u64)> {
        vec![
            (IA32_TEMPERATURE_TARGET, 110 << 16),
            (MSR_PLATFORM_INFO, 30 << 8),
            (IA32_PACKAGE_THERM_STATUS, (1 << 31) | (38 << 16)),
            (IA32_THERM_STATUS, (1 << 31) | (40 << 16)),
            (IA32_PERF_STATUS, 8_192u64 << 32),
        ]
    }

    /// ADR-0140: everything a core is asked, it is asked in one visit.
    ///
    /// The order of the reads is what shows it. Three sweeps would ask every
    /// core for its temperature before any is asked for its voltage; one
    /// visit asks a core for all four before the next core is asked
    /// anything. The cores are this machine's, and the thread really is
    /// bound to each - what answers is the fixture.
    #[test]
    fn a_core_is_asked_everything_in_one_visit() {
        let (mut opened, asked) = told(&a_core());
        let cores = cores::all().len();
        assert!(cores > 0, "the machine that runs this has cores");

        let first = opened.per_core_sweep();

        let mut expected = vec![MSR_PLATFORM_INFO];
        for _ in 0..cores {
            expected.extend([IA32_THERM_STATUS, IA32_PERF_STATUS, IA32_MPERF, IA32_APERF]);
        }
        assert_eq!(*asked.lock().expect("the list"), expected);
        assert_eq!(first.len(), cores);
        for core in &first {
            assert_eq!(core.celsius, Some(70.0));
            assert_eq!(core.volts, Some(1.0));
            assert_eq!(
                core.mhz, None,
                "a clock is a difference, and this is one reading"
            );
        }

        let second = opened.per_core_sweep();
        for core in &second {
            assert_eq!(
                core.mhz,
                Some(4_500.0),
                "one and a half times a nominal 3000 MHz"
            );
        }
    }

    /// A register a core refuses costs that reading and no other.
    #[test]
    fn a_core_that_refuses_one_register_still_gives_the_others() {
        let without_voltage: Vec<(u32, u64)> = a_core()
            .into_iter()
            .filter(|(index, _)| *index != IA32_PERF_STATUS)
            .collect();
        let (mut opened, _) = told(&without_voltage);

        let _ = opened.per_core_sweep();
        let sweep = opened.per_core_sweep();

        assert_ne!(sweep, [] as [CoreReading; 0]);
        for core in &sweep {
            assert_eq!(core.celsius, Some(70.0));
            assert_eq!(core.volts, None);
            assert_eq!(core.mhz, Some(4_500.0));
        }
    }

    /// The effective clock comes out of the same visit, from APERF and the
    /// time it was read: nothing on the first sweep, something on the
    /// second, and no register asked for it beyond the four.
    #[test]
    fn an_intel_core_gives_its_effective_clock_from_the_same_visit() {
        let (mut opened, asked) = told(&a_core());
        let first = opened.per_core_sweep();
        assert!(first.iter().all(|core| core.effective_mhz.is_none()));

        // Long enough that the fixture's counters, which move with every
        // read and not with time, stay under four times nominal.
        std::thread::sleep(Duration::from_millis(100));
        let second = opened.per_core_sweep();
        assert_ne!(second, [] as [CoreReading; 0]);
        for core in &second {
            assert!(core.effective_mhz.is_some_and(|mhz| mhz > 0.0), "{core:?}");
        }
        let asked = asked.lock().expect("the list");
        assert!(asked.iter().all(|index| {
            [
                MSR_PLATFORM_INFO,
                IA32_THERM_STATUS,
                IA32_PERF_STATUS,
                IA32_MPERF,
                IA32_APERF,
            ]
            .contains(index)
        }));
    }

    /// Without the ratio there is no clock, and the counters are not asked.
    #[test]
    fn a_processor_without_its_ratio_is_not_asked_for_its_counters() {
        let without_ratio: Vec<(u32, u64)> = a_core()
            .into_iter()
            .map(|(index, value)| {
                if index == MSR_PLATFORM_INFO {
                    (index, 0)
                } else {
                    (index, value)
                }
            })
            .collect();
        let (mut opened, asked) = told(&without_ratio);

        assert!(!opened.clocks_are_read());
        let _ = opened.per_core_sweep();
        let sweep = opened.per_core_sweep();

        let asked = asked.lock().expect("the list");
        assert!(!asked.contains(&IA32_MPERF) && !asked.contains(&IA32_APERF));
        assert!(sweep.iter().all(|core| core.mhz.is_none()));
        assert!(sweep.iter().all(|core| core.celsius == Some(70.0)));
    }

    /// And with it there is one.
    #[test]
    fn a_processor_with_its_ratio_has_clocks() {
        let (opened, _) = told(&a_core());
        assert!(opened.clocks_are_read());
    }

    /// An AMD processor whose counters move with every read, the energy
    /// counter by a joule a read, and the list of what it was asked.
    struct Zen {
        fixed: HashMap<u32, u64>,
        smn: HashMap<u32, u32>,
        asked: std::sync::Arc<std::sync::Mutex<Vec<u32>>>,
        reads: std::sync::atomic::AtomicU64,
    }

    impl Registers for Zen {
        fn read_msr(&self, index: u32) -> Result<u64, HwError> {
            self.asked.lock().expect("the list").push(index);
            let read = self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            match index {
                MSR_MPERF_RO => Ok(read * 1_000_000),
                MSR_APERF_RO => Ok(read * 1_500_000),
                // A joule a read, in the unit below of 1/65536 J.
                MSR_CORE_ENERGY_STAT => Ok(read * 65_536),
                _ => self
                    .fixed
                    .get(&index)
                    .copied()
                    .ok_or_else(|| HwError::Denied(format!("MSR 0x{index:X} denied"))),
            }
        }

        fn read_smn(&self, address: u32) -> Result<u32, HwError> {
            self.smn
                .get(&address)
                .copied()
                .ok_or_else(|| HwError::Denied(format!("SMN 0x{address:X} denied")))
        }
    }

    /// A Ryzen 5 3600: family 17h, model 71h - Matisse.
    fn matisse() -> Processor {
        Processor {
            vendor: Vendor::Amd,
            family: 0x17,
            model: 0x71,
            package_thermal: false,
            brand: "AMD Ryzen 5 3600 6-Core Processor".to_owned(),
        }
    }

    /// A P-state word: FID, divisor and VID where families 17h and 19h keep
    /// them.
    fn pstate(fid: u64, divisor: u64, vid: u64) -> u64 {
        fid | (divisor << 8) | (vid << 14)
    }

    /// `processor` at 72 degrees Tctl, P0 at 3600 MHz, its cores asking for
    /// 1.1 V, an energy unit of 1/65536 J, and `smn` beside Tctl.
    fn zen(
        processor: Processor,
        fixed: &[(u32, u64)],
        smn: &[(u32, u32)],
    ) -> (CpuReadings, std::sync::Arc<std::sync::Mutex<Vec<u32>>>) {
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut table: HashMap<u32, u64> = [
            (MSR_PSTATE_0, pstate(0x90, 8, 0x30)),
            (MSR_HARDWARE_PSTATE_STATUS, pstate(0x90, 8, 0x48)),
            (MSR_AMD_RAPL_POWER_UNIT, 0x000A_1003),
        ]
        .into_iter()
        .collect();
        table.extend(fixed.iter().copied());
        let mut words: HashMap<u32, u32> =
            [(ZEN_REPORTED_TEMP_CTRL, 576 << 21)].into_iter().collect();
        words.extend(smn.iter().copied());
        let opened = CpuReadings::with(
            processor,
            Box::new(Zen {
                fixed: table,
                smn: words,
                asked: std::sync::Arc::clone(&asked),
                reads: std::sync::atomic::AtomicU64::new(1),
            }),
        )
        .expect("readable")
        .expect("supported");
        asked.lock().expect("the list").clear();
        (opened, asked)
    }

    /// ADR-0183: an AMD core is asked everything in one visit - its energy,
    /// its P-state status and the two counters -, after P-state 0 and the
    /// energy unit once for the sweep; and it gives the voltage it asks for
    /// at once, the clock and the power from the second sweep on, and no
    /// temperature. The cores are this machine's, and the thread really is
    /// bound to each - what answers is the fixture.
    #[test]
    #[expect(
        unused_qualifications,
        reason = "`READS` alone is ambiguous between the glob imports of `amd` and `intel`; the lint does not see it"
    )]
    fn an_amd_core_is_asked_everything_in_one_visit() {
        let (mut opened, asked) = zen(raphael(), &[], &[]);
        let cores = cores::all().len();
        assert!(cores > 0, "the machine that runs this has cores");
        assert!(opened.clocks_are_read(), "P0 names 3600 MHz");
        assert_eq!(
            opened.core_kinds(),
            CoreKinds {
                temperature: false,
                voltage: Some(CoreVoltage::Requested),
                power: true,
            }
        );
        asked.lock().expect("the list").clear();

        let first = opened.per_core_sweep();
        let mut expected = vec![MSR_PSTATE_0, MSR_AMD_RAPL_POWER_UNIT];
        for _ in 0..cores {
            expected.extend([
                MSR_CORE_ENERGY_STAT,
                MSR_HARDWARE_PSTATE_STATUS,
                MSR_MPERF_RO,
                MSR_APERF_RO,
            ]);
        }
        assert_eq!(*asked.lock().expect("the list"), expected);
        assert_eq!(first.len(), cores);
        for core in &first {
            assert_eq!(core.celsius, None, "no temperature per core on AMD");
            assert!(core.volts.is_some_and(|volts| (volts - 1.1).abs() < 1e-5));
            assert_eq!((core.mhz, core.watts), (None, None), "differences");
        }

        // Longer than the shortest stretch a power is made over, and long
        // enough that the fixture's counters, which move with every read and
        // not with time, stay under four times P0 on a machine of many cores.
        std::thread::sleep(Duration::from_millis(100));
        let second = opened.per_core_sweep();
        for core in &second {
            assert_eq!(core.mhz, Some(5_400.0), "one and a half times P0's 3600");
            assert!(core.watts.is_some_and(|watts| watts > 0.0), "{core:?}");
            assert!(core.effective_mhz.is_some_and(|mhz| mhz > 0.0), "{core:?}");
        }
        assert!(
            asked
                .lock()
                .expect("the list")
                .iter()
                .all(|index| amd::READS.contains(index)),
            "nothing off AMD's list"
        );
    }

    /// Without P-state 0 there is no nominal clock, so no clock and the
    /// counters are not asked; the voltage and the power stay.
    #[test]
    fn an_amd_processor_without_p0_has_no_clocks() {
        let (mut opened, asked) = zen(raphael(), &[(MSR_PSTATE_0, 0)], &[]);
        assert!(!opened.clocks_are_read());
        let _ = opened.per_core_sweep();
        std::thread::sleep(Duration::from_millis(20));
        let sweep = opened.per_core_sweep();
        let asked = asked.lock().expect("the list");
        assert!(!asked.contains(&MSR_MPERF_RO) && !asked.contains(&MSR_APERF_RO));
        assert!(sweep.iter().all(|core| core.mhz.is_none()));
        assert!(sweep.iter().all(|core| core.watts.is_some()));
        assert!(sweep.iter().all(|core| core.volts.is_some()));
    }

    /// A core whose P-state status names no voltage - steps at 1.55 V or
    /// past it, as a core that is off - has none, and without the energy
    /// unit no core has a power; the rest stays.
    #[test]
    fn an_amd_core_without_a_voltage_or_a_counter_keeps_the_rest() {
        let (mut opened, _) = zen(
            raphael(),
            &[(MSR_HARDWARE_PSTATE_STATUS, pstate(0x90, 8, 0xF8))],
            &[],
        );
        let _ = opened.per_core_sweep();
        let sweep = opened.per_core_sweep();
        assert!(sweep.iter().all(|core| core.volts.is_none()));
        assert!(sweep.iter().all(|core| core.mhz == Some(5_400.0)));

        let (mut opened, asked) = zen(raphael(), &[], &[]);
        opened.registers = Box::new(Zen {
            fixed: [
                (MSR_PSTATE_0, pstate(0x90, 8, 0x30)),
                (MSR_HARDWARE_PSTATE_STATUS, pstate(0x90, 8, 0x48)),
            ]
            .into_iter()
            .collect(),
            smn: HashMap::new(),
            asked,
            reads: std::sync::atomic::AtomicU64::new(1),
        });
        // No energy unit: the counter is not asked, and there is no power.
        let _ = opened.per_core_sweep();
        std::thread::sleep(Duration::from_millis(20));
        let sweep = opened.per_core_sweep();
        assert!(sweep.iter().all(|core| core.watts.is_none()));
        assert!(sweep.iter().all(|core| core.mhz == Some(5_400.0)));
        assert!(sweep.iter().all(|core| core.volts.is_some()));
    }

    /// The regulator's voltages on the Ryzen machine's processor: the core
    /// plane at `0x5A010`, the SoC's at `0x5A00C`; none on Raphael, whose
    /// words the template does not read, and nothing asked there.
    #[test]
    fn the_regulator_is_read_on_a_model_the_template_names() {
        let (opened, _) = zen(
            matisse(),
            &[],
            &[
                (svi2::TELEMETRY, 0),
                (0x0005_A010, 0x48 << 16),
                (0x0005_A00C, 0x70 << 16),
            ],
        );
        let regulator = opened.regulator();
        assert!(
            regulator
                .core_volts
                .is_some_and(|volts| (volts - 1.1).abs() < 1e-5),
            "{regulator:?}"
        );
        assert!(
            regulator
                .soc_volts
                .is_some_and(|volts| (volts - 0.85).abs() < 1e-5),
            "{regulator:?}"
        );
        // The same reading with its words, for the diagnostic report.
        let words = opened.regulator_words().expect("Matisse's words are known");
        assert_eq!(words.telemetry, (svi2::TELEMETRY, Some(0)));
        assert_eq!(words.core, (0x0005_A010, Some(0x48 << 16)));
        assert_eq!(words.soc, (0x0005_A00C, Some(0x70 << 16)));
        assert_eq!(words.decoded, opened.regulator());

        let (elsewhere, _) = zen(
            raphael(),
            &[],
            &[(svi2::TELEMETRY, 0), (0x0005_A010, 0x48 << 16)],
        );
        assert_eq!(elsewhere.regulator(), Regulator::default());
        assert_eq!(elsewhere.regulator_words(), None);
    }

    /// What each vendor reads today, pinned before the cut of ADR-0179.
    ///
    /// Every value here comes from a register table, so the cut into one
    /// file per vendor has to reproduce it to the bit: which processors
    /// open, which registers are asked and in which order, and what is made
    /// of what they answer.
    mod by_vendor {
        use super::*;
        use std::sync::{Arc, Mutex};

        /// One register read, as [`Logged`] writes it down.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum Read {
            Msr(u32),
            Smn(u32),
        }

        /// Register values a test may change after opening, which write down
        /// every read in the order it happened.
        #[derive(Clone)]
        struct Logged {
            msr: Arc<Mutex<HashMap<u32, u64>>>,
            smn: Arc<Mutex<HashMap<u32, u32>>>,
            asked: Arc<Mutex<Vec<Read>>>,
        }

        impl Logged {
            fn new(msr: &[(u32, u64)], smn: &[(u32, u32)]) -> Self {
                Self {
                    msr: Arc::new(Mutex::new(msr.iter().copied().collect())),
                    smn: Arc::new(Mutex::new(smn.iter().copied().collect())),
                    asked: Arc::new(Mutex::new(Vec::new())),
                }
            }

            fn open(&self, processor: Processor) -> Result<Option<CpuReadings>, HwError> {
                CpuReadings::with(processor, Box::new(self.clone()))
            }

            fn set_msr(&self, index: u32, value: u64) {
                self.msr.lock().expect("the table").insert(index, value);
            }

            fn refuse_msr(&self, index: u32) {
                self.msr.lock().expect("the table").remove(&index);
            }

            fn set_smn(&self, address: u32, value: u32) {
                self.smn.lock().expect("the table").insert(address, value);
            }

            fn refuse_smn(&self, address: u32) {
                self.smn.lock().expect("the table").remove(&address);
            }

            /// What was asked since the last call, and the list emptied.
            fn taken(&self) -> Vec<Read> {
                std::mem::take(&mut *self.asked.lock().expect("the list"))
            }
        }

        impl Registers for Logged {
            fn read_msr(&self, index: u32) -> Result<u64, HwError> {
                self.asked.lock().expect("the list").push(Read::Msr(index));
                self.msr
                    .lock()
                    .expect("the table")
                    .get(&index)
                    .copied()
                    .ok_or_else(|| HwError::Denied(format!("MSR 0x{index:X} denied")))
            }

            fn read_smn(&self, address: u32) -> Result<u32, HwError> {
                self.asked
                    .lock()
                    .expect("the list")
                    .push(Read::Smn(address));
                self.smn
                    .lock()
                    .expect("the table")
                    .get(&address)
                    .copied()
                    .ok_or_else(|| HwError::Denied(format!("SMN 0x{address:X} denied")))
            }
        }

        fn intel(family: u32, model: u32, package_thermal: bool) -> Processor {
            Processor {
                vendor: Vendor::Intel,
                family,
                model,
                package_thermal,
                brand: String::new(),
            }
        }

        fn amd(family: u32, model: u32) -> Processor {
            Processor {
                vendor: Vendor::Amd,
                family,
                model,
                package_thermal: false,
                brand: String::new(),
            }
        }

        /// An Intel processor at 72 degrees, `TjMax` 110, no offset counted,
        /// a ratio of 30, its cores at 70 degrees and one volt.
        fn intel_table() -> Vec<(u32, u64)> {
            vec![
                (IA32_TEMPERATURE_TARGET, 110 << 16),
                (MSR_PLATFORM_INFO, 30 << 8),
                (IA32_PACKAGE_THERM_STATUS, (1 << 31) | (38 << 16)),
                (IA32_THERM_STATUS, (1 << 31) | (40 << 16)),
                (IA32_PERF_STATUS, 8_192u64 << 32),
                (IA32_MPERF, 1_000_000),
                (IA32_APERF, 1_000_000),
            ]
        }

        /// Tctl at 72 degrees.
        const TCTL_72: u32 = 576 << 21;

        /// A chiplet's word: valid, and `celsius` above its floor of -49.
        fn chiplet_word(celsius: u32) -> u32 {
            (1 << 11) | ((celsius + 49) * 8)
        }

        /// Which processors are read: Intel from family 6 with package
        /// thermal management, AMD families 17h to 1Ah whatever CPUID leaf 6
        /// says, nobody else - and a refused one is refused before a single
        /// register is asked.
        #[test]
        fn which_processors_open_is_settled_by_vendor_family_and_flag() {
            let mut amd_with_the_flag = amd(0x19, 0x61);
            amd_with_the_flag.package_thermal = true;
            let mut other = intel(6, 0xAA, true);
            other.vendor = Vendor::Other;
            let cases = [
                (intel(6, 0xAA, true), true, "Intel family 6"),
                (intel(0xF, 0x6, true), true, "Intel family 15"),
                (intel(0x13, 0x01, true), true, "a later Intel family"),
                (
                    intel(6, 0xAA, false),
                    false,
                    "no package thermal management",
                ),
                (intel(5, 0x2, true), false, "Intel before family 6"),
                (amd(0x15, 0x60), false, "AMD 15h"),
                (amd(0x16, 0x30), false, "AMD 16h"),
                (amd(0x17, 0x71), true, "AMD 17h"),
                (amd(0x18, 0x01), true, "AMD 18h"),
                (amd(0x19, 0x61), true, "AMD 19h"),
                (amd_with_the_flag, true, "AMD 19h with leaf 6 bit 6"),
                (amd(0x1A, 0x44), true, "AMD 1Ah"),
                (amd(0x1B, 0x00), false, "AMD 1Bh"),
                (other, false, "another vendor"),
            ];
            for (processor, opens, what) in cases {
                let registers = Logged::new(&intel_table(), &[(ZEN_REPORTED_TEMP_CTRL, TCTL_72)]);
                let opened = registers.open(processor).expect("readable");
                assert_eq!(opened.is_some(), opens, "{what}");
                if !opens {
                    assert!(registers.taken().is_empty(), "{what}: refused unread");
                }
            }
        }

        /// CPUID's family and model as the matrix above reads them: the
        /// extended family added for base family 15, the extended model for
        /// families 6 and 15.
        #[test]
        fn cpuid_gives_the_families_each_vendor_is_opened_by() {
            let amd_leaves = |signature: u32| {
                Processor::from_leaves(
                    vendor_leaf(b"AuthenticAMD"),
                    [signature, 0, 0, 0],
                    None,
                    [[0; 4]; 3],
                )
            };
            let zen2 = amd_leaves(0x0087_0F10);
            assert_eq!((zen2.family, zen2.model), (0x17, 0x71));
            let zen5 = amd_leaves(0x00B4_0F40);
            assert_eq!((zen5.family, zen5.model), (0x1A, 0x44));
            assert!(!zen5.package_thermal, "no leaf 6 given");

            let without_leaf_six = Processor::from_leaves(
                vendor_leaf(b"GenuineIntel"),
                [0x000A_06A4, 0, 0, 0],
                None,
                [[0; 4]; 3],
            );
            assert!(!without_leaf_six.package_thermal);
            assert!(
                Logged::new(&intel_table(), &[])
                    .open(without_leaf_six)
                    .expect("nothing read")
                    .is_none()
            );
        }

        /// Opening Intel asks three registers, in this order, and nothing of
        /// the management network.
        #[test]
        fn opening_intel_asks_target_platform_and_package_in_that_order() {
            let registers = Logged::new(&intel_table(), &[(ZEN_REPORTED_TEMP_CTRL, TCTL_72)]);
            registers
                .open(intel(6, 0xAA, true))
                .expect("readable")
                .expect("supported");
            assert_eq!(
                registers.taken(),
                [
                    Read::Msr(IA32_TEMPERATURE_TARGET),
                    Read::Msr(MSR_PLATFORM_INFO),
                    Read::Msr(IA32_PACKAGE_THERM_STATUS),
                ]
            );
        }

        /// Opening AMD asks every chiplet its layout allows, in index order,
        /// then Tctl - and no model specific register at all. A model the
        /// table does not name is asked for Tctl alone.
        #[test]
        fn opening_amd_asks_its_chiplets_then_tctl_and_no_msr() {
            for (processor, first, count, what) in [
                (amd(0x19, 0x61), 0x0005_9B08, 8, "Zen 4 desktop"),
                (amd(0x17, 0x01), 0x0005_9954, 4, "Zen"),
                (amd(0x1A, 0x02), 0x0005_99F0, 16, "Zen 5, sixteen"),
                (amd(0x19, 0x30), 0, 0, "outside the table"),
            ] {
                let registers = Logged::new(&intel_table(), &[(ZEN_REPORTED_TEMP_CTRL, TCTL_72)]);
                let opened = registers
                    .open(processor)
                    .expect("readable")
                    .expect("supported");
                let expected: Vec<Read> = (0..count)
                    .map(|index| Read::Smn(first + 4 * index))
                    .chain([Read::Smn(ZEN_REPORTED_TEMP_CTRL)])
                    .collect();
                assert_eq!(registers.taken(), expected, "{what}");
                assert!(opened.ccd_indices().is_empty(), "{what}: none answered");
            }
        }

        /// A register refused while opening is an error at every step;
        /// a first reading that says nothing is no source.
        #[test]
        fn what_the_opening_makes_of_a_refusal_and_of_silence() {
            for refused in [MSR_PLATFORM_INFO, IA32_PACKAGE_THERM_STATUS] {
                let registers = Logged::new(&intel_table(), &[]);
                registers.refuse_msr(refused);
                assert!(
                    registers.open(intel(6, 0xAA, true)).is_err(),
                    "MSR 0x{refused:X} refused"
                );
            }

            let refused = Logged::new(&[], &[]);
            assert!(refused.open(amd(0x19, 0x61)).is_err(), "Tctl refused");

            let nobody = Logged::new(&[], &[(ZEN_REPORTED_TEMP_CTRL, PCI_ERROR_RESPONSE)]);
            assert!(
                nobody.open(amd(0x19, 0x61)).expect("read").is_none(),
                "all ones is nobody answering"
            );

            // Nought is a reading on AMD - there is no valid bit to say
            // otherwise - and the processor opens on it.
            let nought = Logged::new(&[], &[(ZEN_REPORTED_TEMP_CTRL, 0)]);
            let opened = nought
                .open(amd(0x19, 0x61))
                .expect("read")
                .expect("supported");
            assert_eq!(opened.read().expect("readable"), Some(0.0));
        }

        /// Each vendor's module, reading and name; a processor opened through
        /// given registers has no module source.
        #[test]
        fn each_vendor_names_its_module_and_its_reading() {
            let intel_opened = Logged::new(&intel_table(), &[])
                .open(intel(6, 0xAA, true))
                .expect("readable")
                .expect("supported");
            assert_eq!(intel_opened.module(), "IntelMSR");
            assert_eq!(intel_opened.reading(), Reading::Package);
            assert_eq!(intel_opened.reading().slug(), "package");
            assert_eq!(intel_opened.reading().name(), "CPU Package");
            assert!(intel_opened.module_source().is_none());
            assert_eq!(intel_opened.processor(), &intel(6, 0xAA, true));

            let amd_opened = Logged::new(&[], &[(ZEN_REPORTED_TEMP_CTRL, TCTL_72)])
                .open(amd(0x19, 0x61))
                .expect("readable")
                .expect("supported");
            assert_eq!(amd_opened.module(), "AMDFamily17");
            assert_eq!(amd_opened.reading(), Reading::Tctl);
            assert_eq!(amd_opened.reading().slug(), "tctl");
            assert_eq!(amd_opened.reading().name(), "CPU (Tctl)");
            assert!(amd_opened.module_source().is_none());
            assert_eq!(amd_opened.processor(), &amd(0x19, 0x61));
        }

        /// Intel's limit, `TjMax` and offset from the two words, and the
        /// package reckoned against `TjMax` alone - the offset not taken
        /// off.
        #[test]
        fn intel_reads_its_limit_tj_max_and_offset_from_two_words() {
            // (target, platform info, TjMax, offset, throttling point)
            let cases: [(u64, u64, f32, f32, f32); 6] = [
                (110 << 16, 0, 110.0, 0.0, 110.0),
                ((18 << 24) | (110 << 16), 0, 110.0, 0.0, 110.0),
                ((18 << 24) | (110 << 16), 1 << 30, 110.0, 18.0, 92.0),
                ((0x3F << 24) | (100 << 16), 1 << 30, 100.0, 63.0, 37.0),
                // Bits 31:30 of the target are not the offset.
                (
                    (0xFF << 24) | (100 << 16) | 0xFFFF,
                    (1 << 30) | (30 << 8),
                    100.0,
                    63.0,
                    37.0,
                ),
                (0xFF << 16, 0, 255.0, 0.0, 255.0),
            ];
            for (target, platform, tj_max, offset, throttle) in cases {
                let registers = Logged::new(&intel_table(), &[]);
                registers.set_msr(IA32_TEMPERATURE_TARGET, target);
                registers.set_msr(MSR_PLATFORM_INFO, platform);
                registers.set_msr(IA32_PACKAGE_THERM_STATUS, (1 << 31) | (10 << 16));
                let opened = registers
                    .open(intel(6, 0xAA, true))
                    .expect("readable")
                    .expect("supported");
                let what = format!("target 0x{target:X}, platform 0x{platform:X}");
                assert_eq!(opened.tj_max(), Some(tj_max), "{what}");
                assert_eq!(opened.tcc_offset(), Some(offset), "{what}");
                assert_eq!(opened.limit(), Limit::Throttle(throttle), "{what}");
                assert_eq!(
                    opened.read().expect("readable"),
                    Some(tj_max - 10.0),
                    "{what}"
                );
                let now = opened.throttle_now().expect("readable").expect("Intel");
                assert_eq!(
                    (now.target, now.platform_info, now.tj_max, now.throttle()),
                    (target, platform, Some(tj_max), Some(throttle)),
                    "{what}"
                );
            }
        }

        /// AMD reports no limit, no `TjMax`, no offset and no status word,
        /// asks no model specific register for any of them, and follows
        /// nothing it is told.
        #[test]
        fn amd_reports_no_limit_and_follows_nothing() {
            let registers = Logged::new(&intel_table(), &[(ZEN_REPORTED_TEMP_CTRL, TCTL_72)]);
            let mut opened = registers
                .open(amd(0x19, 0x61))
                .expect("readable")
                .expect("supported");
            let _ = registers.taken();

            assert_eq!(opened.limit(), Limit::Unreported);
            assert_eq!(opened.tj_max(), None);
            assert_eq!(opened.tcc_offset(), None);
            assert_eq!(opened.throttle_now().expect("nothing read"), None);
            assert_eq!(opened.package_status().expect("nothing read"), None);
            assert!(!opened.follow_point(100.0, 90.0));
            assert!(!opened.follow(&ThrottleNow {
                target: (10 << 24) | (100 << 16),
                platform_info: 1 << 30,
                tj_max: Some(100.0),
                tcc_offset: 10,
            }));
            assert_eq!(opened.limit(), Limit::Unreported);
            assert_eq!(opened.tj_max(), None);
            assert!(registers.taken().is_empty(), "none of it is a read");
        }

        /// A part AMD states a limit for opens with that limit, in Tctl -
        /// the offset added where the part has one -, still with no `TjMax`
        /// and without a register asked for it (ADR-0172). A part the table
        /// does not name reports none, as before.
        #[test]
        fn amd_states_the_limit_of_a_part_it_names() {
            for (brand, limit) in [
                ("AMD Ryzen 7 7800X3D 8-Core Processor", Limit::Stated(89.0)),
                (
                    "AMD Ryzen 7 2700X Eight-Core Processor",
                    Limit::Stated(95.0),
                ),
                ("AMD Ryzen 7 7800X 8-Core Processor", Limit::Unreported),
            ] {
                let registers = Logged::new(&intel_table(), &[(ZEN_REPORTED_TEMP_CTRL, TCTL_72)]);
                let mut processor = amd(0x19, 0x61);
                processor.brand = brand.to_owned();
                let opened = registers
                    .open(processor)
                    .expect("readable")
                    .expect("supported");
                let _ = registers.taken();

                assert_eq!(opened.limit(), limit, "{brand}");
                assert_eq!(opened.tj_max(), None, "{brand}");
                assert!(registers.taken().is_empty(), "{brand}: not a read");
            }
        }

        /// A throttling point followed on Intel: nought or less is no
        /// `TjMax` and not taken; anything else moves the limit, the offset
        /// and every temperature with it.
        #[test]
        fn intel_follows_a_point_and_refuses_a_tj_max_of_nought() {
            let registers = Logged::new(&intel_table(), &[]);
            let mut opened = registers
                .open(intel(6, 0xAA, true))
                .expect("readable")
                .expect("supported");

            assert!(!opened.follow_point(0.0, 0.0));
            assert!(!opened.follow_point(-1.0, -11.0));
            assert!(!opened.follow_point(110.0, 110.0), "the same point");
            assert_eq!(opened.limit(), Limit::Throttle(110.0));

            assert!(opened.follow_point(105.0, 95.0));
            assert_eq!(opened.tj_max(), Some(105.0));
            assert_eq!(opened.tcc_offset(), Some(10.0));
            assert_eq!(opened.limit(), Limit::Throttle(95.0));
            assert_eq!(opened.read().expect("readable"), Some(67.0));
            assert_eq!(
                opened.per_core(),
                vec![Some(65.0); cores::all().len()],
                "the cores are reckoned against it as well"
            );
        }

        /// The package after opening: one register a reading, on each
        /// vendor; a word that says not valid is no temperature, a refusal is
        /// an error.
        #[test]
        fn intel_reads_its_package_from_one_register_each_time() {
            let registers = Logged::new(&intel_table(), &[]);
            let opened = registers
                .open(intel(6, 0xAA, true))
                .expect("readable")
                .expect("supported");
            let _ = registers.taken();

            assert_eq!(opened.read().expect("readable"), Some(72.0));
            let status = opened.package_status().expect("readable").expect("Intel");
            assert_eq!(status.celsius, Some(72.0));
            assert_eq!(status.word, (1 << 31) | (38 << 16));
            assert_eq!(
                registers.taken(),
                [
                    Read::Msr(IA32_PACKAGE_THERM_STATUS),
                    Read::Msr(IA32_PACKAGE_THERM_STATUS)
                ]
            );

            // Bit 31 clear: the readout is there, the temperature is not.
            registers.set_msr(IA32_PACKAGE_THERM_STATUS, (38 << 16) | 1);
            assert_eq!(opened.read().expect("readable"), None);
            let blind = opened.package_status().expect("readable").expect("Intel");
            assert_eq!(blind.celsius, None);
            assert!(blind.throttling(), "the low bits still speak");

            registers.refuse_msr(IA32_PACKAGE_THERM_STATUS);
            assert!(opened.read().is_err());
            assert!(opened.package_status().is_err());
            registers.refuse_msr(IA32_TEMPERATURE_TARGET);
            assert!(opened.throttle_now().is_err());
        }

        /// Tctl after opening, word by word: eighths of a degree, 49 off
        /// for the range bits, all ones no answer, a refusal an error. One
        /// read of the management network each time.
        #[test]
        fn amd_reads_tctl_from_one_word_each_time() {
            let registers = Logged::new(&[], &[(ZEN_REPORTED_TEMP_CTRL, TCTL_72)]);
            let opened = registers
                .open(amd(0x19, 0x61))
                .expect("readable")
                .expect("supported");
            let _ = registers.taken();

            for (word, celsius) in [
                (TCTL_72, Some(72.0)),
                (577 << 21, Some(72.125)),
                // Every low bit but the range bits: none of them is the count.
                (
                    (577 << 21) | (0x1F_FFFF & !(1 << 19) & !0x3_0000),
                    Some(72.125),
                ),
                ((576 << 21) | (1 << 19), Some(23.0)),
                ((576 << 21) | 0x3_0000, Some(23.0)),
                ((576 << 21) | 0x2_0000, Some(72.0)),
                (0x7FF << 21, Some(255.875)),
                (PCI_ERROR_RESPONSE, None),
            ] {
                registers.set_smn(ZEN_REPORTED_TEMP_CTRL, word);
                assert_eq!(opened.read().expect("readable"), celsius, "0x{word:08X}");
            }
            assert_eq!(
                registers.taken(),
                vec![Read::Smn(ZEN_REPORTED_TEMP_CTRL); 8]
            );

            registers.refuse_smn(ZEN_REPORTED_TEMP_CTRL);
            assert!(opened.read().is_err());
        }

        /// Intel's cores, each quantity by itself: temperature from
        /// `IA32_THERM_STATUS` against `TjMax`, voltage from bits 47:32 of
        /// `IA32_PERF_STATUS` - one register a core for each.
        #[test]
        fn intel_reads_each_cores_temperature_and_voltage() {
            let cores = cores::all().len();
            let registers = Logged::new(&intel_table(), &[]);
            let opened = registers
                .open(intel(6, 0xAA, true))
                .expect("readable")
                .expect("supported");
            let _ = registers.taken();

            assert_eq!(opened.per_core(), vec![Some(70.0); cores]);
            assert_eq!(registers.taken(), vec![Read::Msr(IA32_THERM_STATUS); cores]);
            assert_eq!(opened.per_core_voltage(), vec![Some(1.0); cores]);
            assert_eq!(registers.taken(), vec![Read::Msr(IA32_PERF_STATUS); cores]);

            // 0.75 V, the low half not part of it.
            registers.set_msr(IA32_PERF_STATUS, (6_144u64 << 32) | 0xFFFF_FFFF);
            assert_eq!(opened.per_core_voltage(), vec![Some(0.75); cores]);
            registers.set_msr(IA32_PERF_STATUS, 0xFFFF_FFFF);
            assert_eq!(opened.per_core_voltage(), vec![None; cores], "nought volts");

            registers.set_msr(IA32_THERM_STATUS, 40 << 16);
            assert_eq!(opened.per_core(), vec![None; cores], "bit 31 clear");
            registers.refuse_msr(IA32_THERM_STATUS);
            assert_eq!(opened.per_core(), vec![None; cores], "refused");
        }

        /// Intel's sweep, clock by clock: the ratio of `MSR_PLATFORM_INFO`
        /// times 100 MHz times dAPERF over dMPERF, nothing on the first
        /// sweep, nothing from counters that went backwards or stood still or
        /// moved too far apart - and a fresh pair after each.
        #[test]
        fn intel_sweeps_its_cores_clocks_from_the_counters() {
            let cores = cores::all().len();
            let registers = Logged::new(&intel_table(), &[]);
            registers.set_msr(MSR_PLATFORM_INFO, 28 << 8);
            let mut opened = registers
                .open(intel(6, 0xAA, true))
                .expect("readable")
                .expect("supported");
            assert!(opened.clocks_are_read());

            let mut sweep = |mperf: u64, aperf: u64| {
                registers.set_msr(IA32_MPERF, mperf);
                registers.set_msr(IA32_APERF, aperf);
                let read = opened.per_core_sweep();
                assert_eq!(read.len(), cores);
                assert!(read.iter().all(|core| core.celsius == Some(70.0)));
                assert!(read.iter().all(|core| core.volts == Some(1.0)));
                read[0].mhz
            };
            assert_eq!(sweep(1_000_000, 2_000_000), None, "the first sweep");
            assert_eq!(sweep(3_000_000, 5_000_000), Some(4_200.0));
            assert_eq!(sweep(5_000_000, 7_000_000), Some(2_800.0));
            assert_eq!(sweep(4_000_000, 8_000_000), None, "MPERF went back");
            assert_eq!(sweep(6_000_000, 11_000_000), Some(4_200.0), "a fresh pair");
            assert_eq!(sweep(8_000_000, 20_000_000), None, "four and a half times");
            assert_eq!(sweep(8_000_000, 20_000_000), None, "MPERF stood still");
            assert_eq!(sweep(10_000_000, 20_100_000), None, "a twentieth");
            assert_eq!(sweep(12_000_000, 20_350_000), Some(350.0), "an eighth");
        }

        /// A core whose temperature says not valid still gives its voltage
        /// and its clock in the sweep.
        #[test]
        fn an_invalid_core_temperature_costs_that_reading_alone() {
            let registers = Logged::new(&intel_table(), &[]);
            registers.set_msr(IA32_THERM_STATUS, 40 << 16);
            let mut opened = registers
                .open(intel(6, 0xAA, true))
                .expect("readable")
                .expect("supported");
            let _ = opened.per_core_sweep();
            registers.set_msr(IA32_MPERF, 2_000_000);
            registers.set_msr(IA32_APERF, 2_000_000);
            let sweep = opened.per_core_sweep();
            assert_ne!(sweep, [] as [CoreReading; 0]);
            for core in sweep {
                // The effective clock hangs on the wall time between the
                // two sweeps, which this test does not hold.
                assert_eq!(
                    CoreReading {
                        effective_mhz: None,
                        ..core
                    },
                    CoreReading {
                        celsius: None,
                        volts: Some(1.0),
                        mhz: Some(3_000.0),
                        watts: None,
                        effective_mhz: None,
                    }
                );
            }
        }

        /// AMD reads its cores through its own registers alone (ADR-0183):
        /// whatever Intel's would answer, a sweep asks none of them, no
        /// temperature per core is made, and on a model whose regulator the
        /// template does not read the management network is asked nothing
        /// for it.
        #[test]
        fn amd_asks_its_cores_only_what_its_list_names() {
            let mut table = intel_table();
            table.push((MSR_PSTATE_0, 0x0890));
            table.push((MSR_HARDWARE_PSTATE_STATUS, 0x0012_0890));
            let registers = Logged::new(&table, &[(ZEN_REPORTED_TEMP_CTRL, TCTL_72)]);
            let mut opened = registers
                .open(amd(0x19, 0x61))
                .expect("readable")
                .expect("supported");
            let _ = registers.taken();

            let cores = cores::all().len();
            assert_eq!(opened.per_core_sweep().len(), cores);
            assert_eq!(opened.per_core_sweep().len(), cores);
            assert!(opened.per_core().is_empty(), "no temperature per core");
            assert_eq!(opened.per_core_voltage().len(), cores);
            assert!(opened.clocks_are_read());
            assert_eq!(opened.regulator(), Regulator::default());

            let taken = registers.taken();
            assert_ne!(taken, [] as [Read; 0]);
            for read in &taken {
                match read {
                    #[expect(
                        unused_qualifications,
                        reason = "`READS` alone is ambiguous between the glob imports of `amd` and `intel`; the lint does not see it"
                    )]
                    Read::Msr(index) => assert!(amd::READS.contains(index), "0x{index:X}"),
                    Read::Smn(address) => panic!("SMN 0x{address:X} asked for the cores"),
                }
            }
        }

        /// Intel has no chiplets, and asks the management network nothing
        /// for them, whatever it would answer.
        #[test]
        fn intel_has_no_chiplets() {
            let registers = Logged::new(&intel_table(), &[(0x0005_9B08, chiplet_word(45))]);
            let opened = registers
                .open(intel(6, 0xAA, true))
                .expect("readable")
                .expect("supported");
            assert_eq!(opened.ccd_indices(), [] as [u8; 0]);
            assert_eq!(opened.per_ccd(), [] as [Option<f32>; 0]);
            assert!(
                registers
                    .taken()
                    .iter()
                    .all(|read| matches!(read, Read::Msr(_)))
            );
        }

        /// AMD's chiplets: which answer is settled when the processor
        /// opens - a valid word, even the floor, answers; all ones, a word
        /// that says not valid, and a refusal do not - and from then on only
        /// those are asked, by their own index, a silent one reading `None`
        /// in its place.
        #[test]
        fn amd_settles_its_chiplets_once_and_reads_them_by_index() {
            // Zen 4 desktop: offset 0x308, up to eight.
            let at = |index: u32| 0x0005_9B08 + 4 * index;
            let registers = Logged::new(
                &[],
                &[
                    (ZEN_REPORTED_TEMP_CTRL, TCTL_72),
                    (at(0), chiplet_word(45)),
                    (at(1), PCI_ERROR_RESPONSE),
                    (at(2), chiplet_word(60)),
                    (at(3), chiplet_word(50) & !(1 << 11)),
                    // Valid, and nought eighths: the floor.
                    (at(5), 1 << 11),
                ],
            );
            let opened = registers
                .open(amd(0x19, 0x61))
                .expect("readable")
                .expect("supported");
            let _ = registers.taken();

            assert_eq!(opened.ccd_indices(), [0, 2, 5]);
            assert_eq!(opened.per_ccd(), [Some(45.0), Some(60.0), Some(-49.0)]);
            assert_eq!(
                registers.taken(),
                [Read::Smn(at(0)), Read::Smn(at(2)), Read::Smn(at(5))]
            );

            // One falls silent, another wakes: the list stays as it was.
            registers.set_smn(at(2), PCI_ERROR_RESPONSE);
            registers.set_smn(at(1), chiplet_word(40));
            registers.refuse_smn(at(5));
            assert_eq!(opened.ccd_indices(), [0, 2, 5]);
            assert_eq!(opened.per_ccd(), [Some(45.0), None, None]);
            // Tctl is not taken from a chiplet.
            assert_eq!(opened.read().expect("readable"), Some(72.0));
        }

        /// Ivy Bridge's 4-core turbo of 39, 39, 38 and 37, and the reserved
        /// bytes above them nought: four steps. A nought in the middle ends
        /// the steps there; a register of nought has none.
        #[test]
        fn the_turbo_ratios_are_bytes_up_to_the_first_nought() {
            assert_eq!(
                turbo_mhz(0x0000_0000_2526_2727),
                [3900.0, 3900.0, 3800.0, 3700.0]
            );
            assert_eq!(
                turbo_mhz(0x2D2D_2D2D_2D2D_3030),
                [
                    4800.0, 4800.0, 4500.0, 4500.0, 4500.0, 4500.0, 4500.0, 4500.0
                ]
            );
            assert_eq!(turbo_mhz(0x2500_2727), [3900.0, 3900.0]);
            assert_eq!(turbo_mhz(0), [] as [f32; 0]);
        }

        /// The units, PL1 28 W over 28 s and PL2 64 W locked, the TDP of
        /// 28 W, turbo 4.8 GHz: each read once, each by itself.
        fn powered() -> Vec<(u32, u64)> {
            let mut table = intel_table();
            table.extend([
                (MSR_RAPL_POWER_UNIT, 0x000A_0E03),
                (MSR_PKG_POWER_LIMIT, 0x8043_8200_00DD_80E0),
                (MSR_PKG_POWER_INFO, 0xE0),
                (MSR_TURBO_RATIO_LIMIT, 0x2D2D_3030),
            ]);
            table
        }

        /// The facts come from four registers, read in this order, and each
        /// is decoded in the units of the first.
        #[test]
        fn intel_reads_its_power_facts_from_four_registers() {
            let registers = Logged::new(&powered(), &[]);
            let opened = registers
                .open(intel(6, 0xAA, true))
                .expect("readable")
                .expect("supported");
            let _ = registers.taken();

            let facts = opened.power_facts();
            assert_eq!(
                registers.taken(),
                [
                    Read::Msr(MSR_RAPL_POWER_UNIT),
                    Read::Msr(MSR_PKG_POWER_LIMIT),
                    Read::Msr(MSR_PKG_POWER_INFO),
                    Read::Msr(MSR_TURBO_RATIO_LIMIT),
                ]
            );
            let limits = facts.limits.expect("the limits");
            let first = limits.first.expect("PL1");
            assert_eq!((first.watts, first.window_s), (28.0, 28.0));
            assert_eq!(limits.second.map(|second| second.watts), Some(64.0));
            assert!(limits.locked);
            assert_eq!(facts.info.and_then(|info| info.design_watts), Some(28.0));
            assert_eq!(facts.turbo_mhz, [4800.0, 4800.0, 4500.0, 4500.0]);
        }

        /// A register the processor does not have faults and comes back as
        /// an error: its value is absent, and the others are there. Without
        /// the unit register neither power register is decoded.
        #[test]
        fn a_missing_register_costs_its_own_fact_alone() {
            for (missing, limits, info, turbo) in [
                (MSR_PKG_POWER_LIMIT, false, true, true),
                (MSR_PKG_POWER_INFO, true, false, true),
                (MSR_TURBO_RATIO_LIMIT, true, true, false),
                (MSR_RAPL_POWER_UNIT, false, false, true),
            ] {
                let registers = Logged::new(&powered(), &[]);
                registers.refuse_msr(missing);
                let opened = registers
                    .open(intel(6, 0x3A, true))
                    .expect("readable")
                    .expect("supported");
                let facts = opened.power_facts();
                assert_eq!(facts.limits.is_some(), limits, "0x{missing:X}");
                assert_eq!(facts.info.is_some(), info, "0x{missing:X}");
                assert_eq!(!facts.turbo_mhz.is_empty(), turbo, "0x{missing:X}");
                // And the temperature is read as before.
                assert_eq!(opened.read().expect("readable"), Some(72.0));
            }
        }

        /// Silvermont's units are not decoded, so neither power register is
        /// asked; AMD asks none of the four.
        #[test]
        fn neither_silvermont_nor_amd_is_asked_for_power_limits() {
            let registers = Logged::new(&powered(), &[]);
            let silvermont = registers
                .open(intel(6, 0x37, true))
                .expect("readable")
                .expect("supported");
            let _ = registers.taken();
            let facts = silvermont.power_facts();
            assert_eq!(
                registers.taken(),
                [Read::Msr(MSR_TURBO_RATIO_LIMIT)],
                "the turbo ratios alone"
            );
            assert_eq!((facts.limits, facts.info), (None, None));

            let zen = Logged::new(&[], &[(ZEN_REPORTED_TEMP_CTRL, TCTL_72)]);
            let opened = zen
                .open(amd(0x19, 0x61))
                .expect("readable")
                .expect("supported");
            let _ = zen.taken();
            assert_eq!(opened.power_facts(), PowerFacts::default());
            assert_eq!(zen.taken(), [] as [Read; 0]);
        }

        /// Every register an Intel processor is asked for - opened, read,
        /// swept, asked again for its throttling point and its facts, and
        /// the registers its counters are in - is on `intel::READS`, the
        /// list the module is called with and nothing beyond (`calls.rs`).
        #[test]
        fn every_register_an_intel_processor_is_asked_is_on_its_list() {
            let registers = Logged::new(&powered(), &[]);
            let mut opened = registers
                .open(intel(6, 0xAA, true))
                .expect("readable")
                .expect("supported");
            let _ = opened.read();
            let _ = opened.package_status();
            let _ = opened.per_core_sweep();
            let _ = opened.per_core_sweep();
            let _ = opened.per_core();
            let _ = opened.per_core_voltage();
            let _ = opened.clocks_are_read();
            let _ = opened.throttle_now();
            let _ = opened.power_facts();
            let asked = registers.taken();
            assert_ne!(asked, [] as [Read; 0]);
            for read in asked {
                let Read::Msr(index) = read else {
                    panic!("an Intel processor is asked nothing but MSRs: {read:?}");
                };
                assert!(intel::READS.contains(&index), "0x{index:X}");
            }

            let processor = intel(6, 0xAA, true);
            for domain in [
                rapl::Domain::Package,
                rapl::Domain::Graphics,
                rapl::Domain::Cores,
                rapl::Domain::Memory,
                rapl::Domain::Platform,
            ] {
                for at in [
                    intel::energy_registers(&processor, domain),
                    limited_registers(&processor, domain),
                ]
                .into_iter()
                .flatten()
                {
                    assert!(intel::READS.contains(&at.unit), "{domain:?}");
                    assert!(intel::READS.contains(&at.status), "{domain:?}");
                }
            }
        }
    }
}
