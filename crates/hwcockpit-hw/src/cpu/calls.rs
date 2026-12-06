// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
//
// Source:  LibreHardwareMonitor, commit dc51e75bd97b15ce17ded0885e67bad47be0765b
//          LibreHardwareMonitorLib/PawnIo/IntelMsr.cs, lines 10-25: how a
//            model specific register is read through either module
//
//! The only calls HardwareCockpit makes into the processors' modules, by
//! construction.
//!
//! Both modules can do more than read. `IntelMSR` writes the package power
//! limit, the current limit, the voltage regulator's and the overclocking
//! mailboxes and the prefetcher control through `ioctl_write_msr`
//! (`is_allowed_msr_write`, `IntelMSR.p`, lines 89-98 and 127-134, release
//! 0.2.11); `AMDFamily17` writes the P-state definitions - frequency and
//! voltage -, the performance counters, CPPC and the cache and prefetcher
//! configuration through its own `ioctl_write_msr` (`AMDFamily17.p`, lines
//! 131-144 and 174-183). That is overclocking and undervolting, out of
//! scope (`docs/00-project/scope.md`).
//!
//! What HardwareCockpit calls is settled here and nowhere else:
//!
//! - **The executor is private to this file.** A vendor's file holds a
//!   [`Loaded`] and can only ask it for [`Loaded::read_msr`] and
//!   [`Loaded::read_smn`]; there is no way from there to a function name.
//! - **Every call is a [`Call`]**, a closed enumeration of the two reads, and
//!   [`Call::arguments`] is the only place a module function is named.
//! - **Every model specific register is checked against the vendor's own
//!   list of reads** before the module is asked (`READS` in `intel.rs` and
//!   `amd.rs`): a register missing from it is refused here, whatever the
//!   module would allow. The tests below hold each list to the module's read
//!   list and away from its mailboxes.
//!
//! The third processor module, `RyzenSMU`, is not loaded here: its four
//! calls are a closed set of their own in `smu.rs` (ADR-0183).

use crate::HwError;
use crate::modules::{Module, ModuleSource};
use crate::pawnio::{Executor, Library};

/// One call into a processor's module - and the only ones there are.
///
/// Neither module's write, `ioctl_write_msr`, is among them; nor is anything
/// of `RyzenSMU`, which is called through its own closed set in `smu.rs`
/// and no executor here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Call {
    /// `ioctl_read_msr`: one model specific register, read on the core the
    /// thread runs on (`IntelMSR.p`, lines 100-119; `AMDFamily17.p`, lines
    /// 146-165).
    ReadMsr(u32),
    /// `ioctl_read_smn` of `AMDFamily17`: one word of the system management
    /// network, through the root complex's index and data pair
    /// (`AMDFamily17.p`, lines 185-208). Selecting the index is part of the
    /// read (ADR-0087).
    ReadSmn(u32),
}

impl Call {
    /// The module function's name and its one argument.
    pub(super) fn arguments(self) -> (&'static str, u64) {
        match self {
            Self::ReadMsr(index) => ("ioctl_read_msr", u64::from(index)),
            Self::ReadSmn(address) => ("ioctl_read_smn", u64::from(address)),
        }
    }
}

/// A register the vendor's list does not name is refused before the module
/// is asked.
fn on_the_list(reads: &[u32], index: u32) -> Result<(), HwError> {
    if reads.contains(&index) {
        Ok(())
    } else {
        Err(HwError::Access(format!(
            "MSR 0x{index:X}: not a register HardwareCockpit reads"
        )))
    }
}

/// One of the processor's PawnIO modules, loaded into its own executor.
///
/// Both vendors' modules are loaded alike and read a model specific
/// register alike; what each adds - the system management network on AMD,
/// under the bus lock - is in its own file.
pub(super) struct Loaded {
    executor: Executor<'static>,
    /// The model specific registers this vendor's file reads, and no other.
    reads: &'static [u32],
    /// Where the module's blob came from.
    pub(super) module_source: ModuleSource,
}

impl Loaded {
    /// Opens an executor and loads `module` into it, to read `reads` and
    /// nothing else.
    pub(super) fn load(
        library: &'static Library,
        module: &Module,
        reads: &'static [u32],
    ) -> Result<Self, HwError> {
        let mut executor = library.open_executor()?;
        let (blob, module_source) = module.resolve()?;
        executor.load_module(&blob)?;
        Ok(Self {
            executor,
            reads,
            module_source,
        })
    }

    /// Makes one call; `None` where the module returned nothing.
    fn call(&self, call: Call) -> Result<Option<u64>, HwError> {
        let (function, argument) = call.arguments();
        let mut out = [0u64; 1];
        let written = self.executor.execute(function, &[argument], &mut out)?;
        Ok((written >= 1).then_some(out[0]))
    }

    /// Reads a model specific register through `ioctl_read_msr` - one on
    /// the vendor's list, or none.
    pub(super) fn read_msr(&self, index: u32) -> Result<u64, HwError> {
        on_the_list(self.reads, index)?;
        self.call(Call::ReadMsr(index))?
            .ok_or_else(|| HwError::Access(format!("MSR 0x{index:X}: no value returned")))
    }

    /// Reads a word of the system management network through
    /// `ioctl_read_smn`; `None` where the module returned nothing.
    pub(super) fn read_smn(&self, address: u32) -> Result<Option<u64>, HwError> {
        self.call(Call::ReadSmn(address))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::{amd, intel};
    use crate::modules;

    /// `IntelMSR`'s read list, as release 0.2.11 has it
    /// (`is_allowed_msr_read`, `IntelMSR.p`, lines 70-87, the constants at
    /// lines 22-68).
    const INTEL_MSR_READABLE: &[u32] = &[
        0x1B1, 0x198, 0x1A2, 0x19C, 0xE7, 0xE8, 0x601, 0x610, 0x611, 0x613, 0x614, 0x618, 0x619,
        0x61B, 0x61C, 0x620, 0x621, 0x638, 0x639, 0x63A, 0x63B, 0x640, 0x641, 0x642, 0x64D, 0x606,
        0xCE, 0x2A, 0x1AD, 0x150, 0x607, 0x608, 0x1A4,
    ];

    /// `IntelMSR`'s write list (`is_allowed_msr_write`, `IntelMSR.p`, lines
    /// 89-98): the current limit, the package power limit, the overclocking
    /// mailbox, the voltage regulator's mailbox and the prefetcher control.
    const INTEL_MSR_WRITABLE: &[u32] = &[0x601, 0x610, 0x150, 0x607, 0x608, 0x1A4];

    /// The mailboxes among them. Reading one is no plain question: a mailbox
    /// answers what was written to it before, so it is of no use without a
    /// write - and not read either.
    const INTEL_MAILBOXES: &[u32] = &[0x150, 0x607, 0x608];

    /// `AMDFamily17`'s read list without the machine check banks
    /// (`is_allowed_msr_read`, `AMDFamily17.p`, lines 88-129, the constants
    /// at lines 22-83).
    const AMD_FAMILY_17_READABLE: &[u32] = &[
        0x8B,
        0x179,
        0x17A,
        0x17B,
        0xC000_00E7,
        0xC000_00E8,
        0xC001_0000,
        0xC001_0004,
        0xC001_0015,
        0xC001_0061,
        0xC001_0063,
        0xC001_0064,
        0xC001_0065,
        0xC001_0066,
        0xC001_0067,
        0xC001_0068,
        0xC001_0069,
        0xC001_006A,
        0xC001_006B,
        0xC001_0071,
        0xC001_0292,
        0xC001_0293,
        0xC001_0296,
        0xC001_0299,
        0xC001_029A,
        0xC001_029B,
        0xC001_02B0,
        0xC001_02B1,
        0xC001_02B2,
        0xC001_02B3,
        0xC001_02B4,
        0xC001_1020,
        0xC001_1021,
        0xC001_1022,
        0xC001_102B,
    ];

    /// `AMDFamily17`'s write list (`is_allowed_msr_write`, `AMDFamily17.p`,
    /// lines 131-144): the performance counter, the hardware configuration,
    /// the eight P-state definitions, power management, C-states, CPPC and
    /// the cache and prefetcher configuration.
    const AMD_FAMILY_17_WRITABLE: &[u32] = &[
        0xC001_0000,
        0xC001_0004,
        0xC001_0015,
        0xC001_0064,
        0xC001_0065,
        0xC001_0066,
        0xC001_0067,
        0xC001_0068,
        0xC001_0069,
        0xC001_006A,
        0xC001_006B,
        0xC001_0292,
        0xC001_0296,
        0xC001_02B1,
        0xC001_02B3,
        0xC001_02B4,
        0xC001_1020,
        0xC001_1021,
        0xC001_1022,
        0xC001_102B,
    ];

    /// The functions of the three processor modules that change something
    /// or send the SMU a command: both modules' MSR write (`IntelMSR.p`,
    /// line 127; `AMDFamily17.p`, line 174), and `RyzenSMU`'s free SMU
    /// command, its register write and the two calls that send SMU commands
    /// to move the power table (`RyzenSMU.p`, lines 649-683, 801-862). The
    /// last two are made, behind their switch, through `smu.rs` alone
    /// (ADR-0183); none of them through a [`Call`] here.
    const WRITES: &[&str] = &[
        "ioctl_write_msr",
        "ioctl_send_smu_command",
        "ioctl_write_smu_register",
        "ioctl_resolve_pm_table",
        "ioctl_update_pm_table",
    ];

    /// Every call there is, by name and argument - exhaustive by the match:
    /// a third call would not compile here without a line, and no line here
    /// names a write.
    #[test]
    fn no_call_into_a_processor_module_is_a_write() {
        for call in [Call::ReadMsr(0x1A2), Call::ReadSmn(0x0005_9800)] {
            let (name, argument) = call.arguments();
            match call {
                Call::ReadMsr(index) => {
                    assert_eq!(name, "ioctl_read_msr");
                    assert_eq!(argument, u64::from(index));
                }
                Call::ReadSmn(address) => {
                    assert_eq!(name, "ioctl_read_smn");
                    assert_eq!(argument, u64::from(address));
                }
            }
            assert!(!WRITES.contains(&name), "{name}");
        }
    }

    /// Every register Intel's file reads is on the module's read list, and
    /// none is a mailbox. The power limit is on the write list as well; it
    /// is read, through the read.
    #[test]
    fn every_register_intel_reads_is_a_read_the_module_allows() {
        for index in intel::READS {
            assert!(INTEL_MSR_READABLE.contains(index), "0x{index:X}");
            assert!(!INTEL_MAILBOXES.contains(index), "0x{index:X}");
        }
        let written: Vec<u32> = intel::READS
            .iter()
            .copied()
            .filter(|index| INTEL_MSR_WRITABLE.contains(index))
            .collect();
        assert_eq!(written, [0x610], "only the power limit, and only read");
    }

    /// Every register AMD's file reads is on the module's read list, and
    /// only P-state 0 is on its write list as well: it is read, through the
    /// read, for the nominal clock (ADR-0183), as Intel's power limit is.
    #[test]
    fn every_register_amd_reads_is_a_read_the_module_allows() {
        for index in amd::READS {
            assert!(AMD_FAMILY_17_READABLE.contains(index), "0x{index:X}");
        }
        let written: Vec<u32> = amd::READS
            .iter()
            .copied()
            .filter(|index| AMD_FAMILY_17_WRITABLE.contains(index))
            .collect();
        assert_eq!(written, [0xC001_0064], "only P-state 0, and only read");
        // The registers of ADR-0183, each on the list: the cores' energy,
        // the P-state status, the two read-only counters and P-state 0.
        for index in [
            0xC001_029A,
            0xC001_0293,
            0xC000_00E7,
            0xC000_00E8,
            0xC001_0064,
        ] {
            assert!(amd::READS.contains(&index), "0x{index:X}");
        }
    }

    /// A register missing from the list is refused before any module is
    /// asked; one on it passes.
    #[test]
    fn a_register_off_the_list_is_refused_here() {
        assert!(on_the_list(intel::READS, 0x1A2).is_ok());
        for index in INTEL_MSR_WRITABLE.iter().filter(|index| **index != 0x610) {
            assert!(on_the_list(intel::READS, *index).is_err(), "0x{index:X}");
        }
        for index in AMD_FAMILY_17_WRITABLE
            .iter()
            .filter(|index| **index != 0xC001_0064)
        {
            assert!(on_the_list(amd::READS, *index).is_err(), "0x{index:X}");
        }
        assert!(on_the_list(amd::READS, 0xC001_0065).is_err(), "P-state 1");
        assert!(on_the_list(amd::READS, 0xC001_029B).is_ok());
        assert!(on_the_list(amd::READS, 0xC001_0064).is_ok(), "P-state 0");
    }

    /// `RyzenSMU` is embedded since ADR-0183, and its free functions stay out
    /// of reach: the module is in the list and its blob in the folder, the
    /// folder has no blob the list does not name, it is not the module of
    /// either vendor's file - no [`Call`] here goes to it - and `smu.rs`, the
    /// one file that loads it, can build four calls and no other (its tests pin
    /// the names, and that the free command, the register write and the version
    /// call appear nowhere in the code).
    #[test]
    fn ryzen_smu_is_embedded_and_its_free_functions_are_unreachable() {
        assert_eq!(
            modules::EMBEDDED
                .iter()
                .filter(|module| module.name == "RyzenSMU")
                .count(),
            1
        );
        assert_ne!(intel::MODULE.name, "RyzenSMU");
        assert_ne!(amd::MODULE.name, "RyzenSMU");
        assert_eq!(crate::cpu::smu::MODULE.name, "RyzenSMU");
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("modules");
        let blobs: Vec<String> = std::fs::read_dir(&folder)
            .expect("the modules folder")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| {
                std::path::Path::new(name)
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("bin"))
            })
            .collect();
        assert_ne!(blobs, [] as [String; 0]);
        for blob in &blobs {
            assert!(
                modules::EMBEDDED
                    .iter()
                    .any(|module| format!("{}.bin", module.name) == *blob),
                "{blob} is in the folder and not in the list"
            );
        }
        assert!(
            blobs
                .iter()
                .any(|blob| blob.eq_ignore_ascii_case("RyzenSMU.bin"))
        );
    }
}
