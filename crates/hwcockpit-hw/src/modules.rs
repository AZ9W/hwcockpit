// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pawn modules that HardwareCockpit hands to the driver.
//!
//! A module is a small program compiled for the Pawn virtual machine inside
//! the PawnIO driver. It performs the actual privileged access - port I/O, MSR,
//! PCI - and exposes named functions that HardwareCockpit calls through
//! `Executor::execute`. The knowledge of
//! *which* register means what stays on HardwareCockpit's side; the module only
//! provides the means to reach it.
//!
//! # Origin and licence
//!
//! The blobs come from the official PawnIO.Modules releases and are embedded
//! unmodified. They are licensed under LGPL-2.1-or-later (see
//! `modules/LICENSE-LGPL-2.1.txt` and `THIRD-PARTY-NOTICES`). Three things
//! follow from that licence and are implemented here:
//!
//! 1. The blob is shipped unmodified and its origin is documented.
//! 2. The source goes where the blobs go (ADR-0291): the archive of the
//!    release's source lies beside them, [`MODULE_SOURCE_ARCHIVE`], and the
//!    setup package and the diagnostic bundle carry it; `THIRD-PARTY-NOTICES`
//!    names it, the release and the repository it came from.
//! 3. **Users can replace a module without rebuilding HardwareCockpit**, see
//!    [`ModuleSource`]. That is what LGPL-2.1 asks for when a library is
//!    combined with other software.
//!
//! This does not extend to the signed driver itself: that one is only ever
//! passed on as the complete, unmodified installer (ADR-0013).

use std::path::{Path, PathBuf};

use crate::HwError;
use crate::pawnio::verify_blob;

/// Release of PawnIO.Modules the embedded blobs were taken from.
pub const MODULE_RELEASE: &str = "0.2.11";

/// The source of that release, as it lies in `modules/` beside the blobs and
/// as the setup package and the diagnostic bundle pass it on (ADR-0291): the
/// archive of the release's tag, whole and unchanged - every module's source,
/// the files they include, the workflow that builds them and the compiler.
/// A newer release of the modules brings its archive with it; the tests hold
/// the name to [`MODULE_RELEASE`] and the file to [`MODULE_SOURCE_SHA256`].
pub const MODULE_SOURCE_ARCHIVE: &str = "PawnIO.Modules-0.2.11-source.zip";

/// Expected SHA-256 of [`MODULE_SOURCE_ARCHIVE`], lower case hex, taken when
/// the archive was fetched from the tag on 2026-11-29.
pub const MODULE_SOURCE_SHA256: &str =
    "69fa0b311452cd68e64e622c8b7bf70977bbb3976e5efd0fc6859eb5b0f36d42";

/// Super I/O access: the module behind mainboard fans and temperatures.
///
/// Further modules follow as the hardware matrix grows - `Nvidia` for
/// graphics cards, for instance.
pub const LPC_IO: Module = Module {
    name: "LpcIO",
    blob: include_bytes!("../modules/LpcIO.bin"),
    sha256: "b3896a1cab0d808fca31fe2ebcae045d59dac690da87b17c858bb8da357eb45e",
};

/// Model specific registers of Intel processors: their temperatures
/// (ADR-0020).
///
/// Reads only what its allowlist names (`IntelMSR.p`, lines 70-87, release
/// 0.2.11) - the thermal status and target registers among them - and loads
/// on Intel processors only.
pub const INTEL_MSR: Module = Module {
    name: "IntelMSR",
    blob: include_bytes!("../modules/IntelMSR.bin"),
    sha256: "d6ed85d65ab17a22f813ef98207d6d537155ee2ded5976a21cb48413c9b92e5f",
};

/// The system management network of AMD Zen processors, families 17h to
/// 1Ah: where their temperature is (ADR-0020).
///
/// Reads through the index and data pair of the root complex
/// (`AMDFamily17.p`, lines 185-208, release 0.2.11) and loads on those
/// families only.
pub const AMD_FAMILY_17: Module = Module {
    name: "AMDFamily17",
    blob: include_bytes!("../modules/AMDFamily17.bin"),
    sha256: "dae74615761b78bdf064dfb3e136252ddcc6fc727d88f14738d0e5800d427a91",
};

/// Intel's SMBus controller, the i801 class: the bus the memory modules'
/// thermal sensors and SPD devices sit on (ADR-0180).
///
/// Loads where an Intel SMBus function (class 0C05h) answers at 00:1F.4,
/// 00:1F.3, 00:1F.1 or 80:1F.4 with its host enabled and a memory BAR set
/// (`SmbusI801.p`, lines 133-146 and 153-223, release 0.2.11). Reports the
/// firmware's SPD write disable, bit 4 of the host configuration
/// (`ioctl_write_protection`, lines 773-784), and waits up to 80 ms for the
/// firmware's in-use semaphore before every transfer (`i801_inuse`, lines
/// 596-622). Its transfer, `ioctl_smbus_xfer` (lines 786-1011), takes any
/// 7-bit address, either direction and every SMBus protocol: which
/// transactions go on the bus is decided by HardwareCockpit alone
/// (`memory::spd`, where no write can be built).
pub const SMBUS_I801: Module = Module {
    name: "SmbusI801",
    blob: include_bytes!("../modules/SmbusI801.bin"),
    sha256: "a0f7d066e7efda28c0e754c1f52dbd8dc280d388ba8575b514a80cb67490530c",
};

/// AMD's SMBus controller, the FCH 790Bh of the Zen generations (ADR-0180).
///
/// Loads where that device answers at 00:14.0 with revision 51h or later and
/// its host enabled at the default base 0B00h (`SmbusPIIX4.p`, lines
/// 110-190, release 0.2.11). The controller serves several ports, switched by
/// a chipset register; `ioctl_piix4_port_sel` with -1 says which one is
/// selected without moving it (lines 439-471 and 522-544), and that is the
/// only way HardwareCockpit calls it. Its transfer, `ioctl_smbus_xfer` (lines
/// 623-761), takes any 7-bit address, either direction and every protocol,
/// as the Intel module's does.
pub const SMBUS_PIIX4: Module = Module {
    name: "SmbusPIIX4",
    blob: include_bytes!("../modules/SmbusPIIX4.bin"),
    sha256: "91f9b4b1c39e3d399ce48477a89d8f6bd3e58a2241064a4daec3a1513dff56e5",
};

/// The ACPI embedded controller's two ports, `0x62` (data) and `0x66`
/// (command and status): the board's EC on the ASUS boards of ADR-0181.
///
/// Allows those two ports and no other (`is_port_allowed`, `LpcACPIEC.p`,
/// lines 22-24, release 0.2.11) and offers a byte read and a byte write on
/// them, `ioctl_pio_read` and `ioctl_pio_write` (lines 34-61); both ask the
/// caller to hold `\BaseNamedObjects\Access_EC` first. What goes through the
/// ports - the read command, an address, the bank register - is decided by
/// HardwareCockpit alone (`motherboard::asus_ec`, where nothing but the read
/// command and the bank register can be sent). Loaded only on a listed board
/// with the reading switched on.
pub const LPC_ACPI_EC: Module = Module {
    name: "LpcACPIEC",
    blob: include_bytes!("../modules/LpcACPIEC.bin"),
    sha256: "c38fd116e7aff4d1fdb0a494e296be0a6708e5a22fc72f14587442fb7f8f7906",
};

/// The system management unit of AMD's Zen processors: its power table
/// (ADR-0183).
///
/// Loads on AMD families 15h, 17h, 19h and 1Ah whose code name it knows,
/// with AMD's root complex at 00:00.0, and writes nothing while loading
/// (`main`, `RyzenSMU.p`, lines 864-914, release 0.2.11). Beside the four
/// functions HardwareCockpit calls - the code name, the table's resolve, its update
/// and its read (lines 649-757) - it has two free ones: any command id to the
/// SMU's mailbox with any six arguments (`ioctl_send_smu_command`, lines
/// 847-862) and a write of any value to a mailbox or telemetry register
/// (`ioctl_write_smu_register`, lines 826-837). Those reach overclocking and
/// undervolting, out of scope; HardwareCockpit cannot call them, by construction
/// (`cpu::smu`, whose `Call` has the four alone). Loaded only on a Zen whose
/// table layout the template knows, with the reading switched on
/// (`general.smu_table`).
pub const RYZEN_SMU: Module = Module {
    name: "RyzenSMU",
    blob: include_bytes!("../modules/RyzenSMU.bin"),
    sha256: "301d9ca397108e09f31bfbd5ac4c9bb4f352a5de68532c32db3ba7ddcde93450",
};

/// The out-of-band telemetry of Intel's Core Ultra processors (ADR-0184).
///
/// Loads on an x64 Intel processor of the ten family and model pairs it
/// names, Meteor Lake to Nova Lake, where 00:0A.0 is Intel's, decodes memory
/// and has a BAR0; maps 64 KiB of BAR0 for reading and writes nothing
/// (`main` and `oobmsm_init`, `IntelOOBMSM.p`, lines 65-156 and 219-237,
/// release 0.2.11). Its three functions all read: a configuration word, a
/// word of the mapped BAR0 and the device's identity (lines 165-216).
/// HardwareCockpit calls them through `cpu::telemetry`, whose `Call` has those three
/// alone.
pub const INTEL_OOBMSM: Module = Module {
    name: "IntelOOBMSM",
    blob: include_bytes!("../modules/IntelOOBMSM.bin"),
    sha256: "9ddf08249d4fb5bf5091cb2e2a8e4a369f49915d0279d1e33d2461ccf9222c09",
};

/// The memory controller's register window of Intel's processors, MCHBAR
/// (ADR-0187).
///
/// Loads on an x64 Intel processor of the family and model pairs it names,
/// Sandy Bridge to Nova Lake, where 00:00.0 is Intel's and MCHBAR is enabled
/// with a base that is not nought; its `main` reads those configuration
/// words, maps the window for reading and writes nothing (`IntelMCHBAR.p`,
/// lines 83-215 and 273-292, release 0.2.11). Its three functions all read:
/// a double word, a quad word and the window's base (lines 224-271).
/// HardwareCockpit calls two of them through `memory::mchbar`, whose `Call` has
/// those two alone, and only inside the ranges a public Intel document gives
/// for the processor's generation. Loaded only by the detailed hardware
/// report with its tick "--registers", and by the probes - never by the
/// running service.
pub const INTEL_MCHBAR: Module = Module {
    name: "IntelMCHBAR",
    blob: include_bytes!("../modules/IntelMCHBAR.bin"),
    sha256: "3f82b832d99b4aac37d2a20fdb7c9baa2a3bc0488612c9019c9484eb0e8a6eae",
};

/// Every module this build embeds - and so every module HardwareCockpit can hand
/// to the driver. `cpu/calls.rs` holds that the folder the blobs come from
/// has no other, and `cpu/smu.rs` that `RyzenSMU`'s free functions cannot be
/// called.
pub const EMBEDDED: [&Module; 9] = [
    &LPC_IO,
    &INTEL_MSR,
    &AMD_FAMILY_17,
    &SMBUS_I801,
    &SMBUS_PIIX4,
    &LPC_ACPI_EC,
    &RYZEN_SMU,
    &INTEL_OOBMSM,
    &INTEL_MCHBAR,
];

/// An embedded module together with the digest it must have.
#[derive(Debug, Clone, Copy)]
pub struct Module {
    /// Name as used in the release, without extension.
    pub name: &'static str,
    /// The embedded blob.
    blob: &'static [u8],
    /// Expected SHA-256 of the blob, lower case hex.
    sha256: &'static str,
}

/// Where a module blob came from.
///
/// Reported so that a replaced module is visible in the log and in the
/// diagnostics bundle - running something other than the shipped blob must
/// never be silent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModuleSource {
    /// The blob embedded in HardwareCockpit's binary, digest verified against its pinned
    /// value.
    Embedded,
    /// A file the administrator placed next to the program.
    File {
        /// Where it was read from.
        path: PathBuf,
        /// SHA-256 of the bytes that were loaded, lower case hex.
        ///
        /// There is nothing to compare it against - a replacement has no pinned
        /// value, that is the point of it - so the digest is not a check but a
        /// statement: these are the bytes that went into the kernel. It belongs
        /// in the log and in the diagnostic report, because "running something
        /// other than the shipped blob must never be silent" is what this
        /// module says of itself, and a path alone does not say which bytes
        /// were at it.
        sha256: String,
    },
}

impl Module {
    /// Returns the verified blob and where it came from.
    ///
    /// Looks for `<program directory>/modules/<name>.bin` first - another
    /// signed build of a module put in its place (ADR-0064) -, and takes it
    /// without a digest: the driver's check of the module's signature is
    /// then all that holds. Under `%ProgramFiles%` only
    /// administrators can put one there; beside a program run from a folder
    /// its user may change - a development build, the diagnostic package -
    /// that user can. If no such file exists, the embedded blob is used and
    /// checked against its pinned digest (AGENTS.md, rule 4).
    ///
    /// # Errors
    ///
    /// [`HwError::Access`] when a replacement file is there and cannot be
    /// read, and [`HwError::BlobMismatch`] when the embedded blob does not
    /// match its pinned digest.
    pub fn resolve(&self) -> Result<(Vec<u8>, ModuleSource), HwError> {
        if let Some(path) = self.override_path()
            && path.is_file()
        {
            let blob = std::fs::read(&path)
                .map_err(|e| HwError::Access(format!("{} is not readable: {e}", path.display())))?;
            let sha256 = crate::pawnio::digest_of(&blob);
            return Ok((blob, ModuleSource::File { path, sha256 }));
        }
        verify_blob(self.blob, self.sha256)?;
        Ok((self.blob.to_vec(), ModuleSource::Embedded))
    }

    /// Path a replacement module would have to be placed at.
    pub fn override_path(&self) -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let directory: &Path = exe.parent()?;
        Some(directory.join("modules").join(format!("{}.bin", self.name)))
    }

    /// The embedded blob without resolving a replacement.
    pub fn embedded(&self) -> &'static [u8] {
        self.blob
    }

    /// Expected digest of the embedded blob.
    pub fn expected_sha256(&self) -> &'static str {
        self.sha256
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is reported about a module says which bytes, not just which file.
    ///
    /// Half of that is carried by the type and needs no test:
    /// [`ModuleSource::File`] has no constructor without a digest, so a path
    /// cannot be reported on its own any more. What is worth a test is that
    /// the digest reported is the one `verify_blob` would compare against -
    /// otherwise a replacement and the blob it replaced could be described in
    /// two different alphabets and nobody would notice.
    #[test]
    fn the_reported_digest_is_the_one_that_is_checked() {
        for module in EMBEDDED {
            assert_eq!(
                crate::pawnio::digest_of(module.embedded()),
                module.expected_sha256(),
                "{}",
                module.name
            );
        }
    }

    #[test]
    fn embedded_module_matches_its_pinned_digest() {
        // Guards against a blob being swapped without updating the digest -
        // the blob is executed inside the kernel, so this must never slip.
        verify_blob(LPC_IO.embedded(), LPC_IO.expected_sha256())
            .expect("embedded LpcIO blob must match its pinned digest");
    }

    /// The processor modules as well: each is executed in the kernel, and
    /// each is pinned to the digest of the 0.2.11 release.
    #[test]
    fn the_processor_modules_match_their_pinned_digests() {
        for (module, size) in [(INTEL_MSR, 5_324), (AMD_FAMILY_17, 10_652)] {
            verify_blob(module.embedded(), module.expected_sha256())
                .unwrap_or_else(|error| panic!("{}: {error}", module.name));
            assert_eq!(module.embedded().len(), size, "{}", module.name);
        }
    }

    /// The SMBus modules (ADR-0180): executed in the kernel like the others,
    /// and pinned to the digests and sizes of the 0.2.11 release asset.
    #[test]
    fn the_smbus_modules_match_their_pinned_digests() {
        for (module, size) in [(SMBUS_I801, 55_540), (SMBUS_PIIX4, 42_404)] {
            verify_blob(module.embedded(), module.expected_sha256())
                .unwrap_or_else(|error| panic!("{}: {error}", module.name));
            assert_eq!(module.embedded().len(), size, "{}", module.name);
        }
    }

    /// The embedded controller's module (ADR-0181): pinned to the digest and
    /// size of the 0.2.11 release asset the ADR names.
    #[test]
    fn the_embedded_controller_module_matches_its_pinned_digest() {
        verify_blob(LPC_ACPI_EC.embedded(), LPC_ACPI_EC.expected_sha256())
            .expect("embedded LpcACPIEC blob must match its pinned digest");
        assert_eq!(LPC_ACPI_EC.embedded().len(), 2_612);
        assert_eq!(LPC_ACPI_EC.name, "LpcACPIEC");
    }

    /// The system management unit's module (ADR-0183): pinned to the digest
    /// and size of the 0.2.11 release asset the ADR names.
    #[test]
    fn the_smu_module_matches_its_pinned_digest() {
        verify_blob(RYZEN_SMU.embedded(), RYZEN_SMU.expected_sha256())
            .expect("embedded RyzenSMU blob must match its pinned digest");
        assert_eq!(RYZEN_SMU.embedded().len(), 50_764);
        assert_eq!(RYZEN_SMU.name, "RyzenSMU");
    }

    /// The telemetry's module (ADR-0184): pinned to the digest and size of
    /// the 0.2.11 release asset the ADR names.
    #[test]
    fn the_telemetry_module_matches_its_pinned_digest() {
        verify_blob(INTEL_OOBMSM.embedded(), INTEL_OOBMSM.expected_sha256())
            .expect("embedded IntelOOBMSM blob must match its pinned digest");
        assert_eq!(INTEL_OOBMSM.embedded().len(), 12_828);
        assert_eq!(INTEL_OOBMSM.name, "IntelOOBMSM");
    }

    /// The memory controller's module (ADR-0187): pinned to the digest and size
    /// of the 0.2.11 release asset, the pin the probe held a file to before it
    /// was embedded.
    #[test]
    fn the_memory_controller_module_matches_its_pinned_digest() {
        verify_blob(INTEL_MCHBAR.embedded(), INTEL_MCHBAR.expected_sha256())
            .expect("embedded IntelMCHBAR blob must match its pinned digest");
        assert_eq!(INTEL_MCHBAR.embedded().len(), 13_332);
        assert_eq!(INTEL_MCHBAR.name, "IntelMCHBAR");
    }

    /// Whether `needle` occurs in `haystack`.
    fn holds(haystack: &[u8], needle: &str) -> bool {
        haystack
            .windows(needle.len())
            .any(|window| window == needle.as_bytes())
    }

    /// ADR-0291: the source beside the modules is the source of their
    /// release, and the bytes that were fetched.
    ///
    /// The name is built from [`MODULE_RELEASE`], so a newer release of the
    /// modules fails here until its archive lies beside them; the folder
    /// holds no second archive, which the setup package and the diagnostic
    /// bundle would otherwise carry along; the digest is the pinned one; and
    /// the archive names the release's folder and the source of every
    /// embedded module - a ZIP archive keeps its entries' names unpacked.
    #[test]
    fn the_source_archive_is_the_modules_release_and_matches_its_digest() {
        assert_eq!(
            MODULE_SOURCE_ARCHIVE,
            format!("PawnIO.Modules-{MODULE_RELEASE}-source.zip")
        );
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("modules");
        let archives: Vec<String> = std::fs::read_dir(&folder)
            .expect("the modules folder")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| {
                Path::new(name)
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
            })
            .collect();
        assert_eq!(archives, [MODULE_SOURCE_ARCHIVE]);

        let archive = std::fs::read(folder.join(MODULE_SOURCE_ARCHIVE)).expect("the archive");
        assert_eq!(crate::pawnio::digest_of(&archive), MODULE_SOURCE_SHA256);
        let root = format!("PawnIO.Modules-{MODULE_RELEASE}/");
        assert!(holds(&archive, &root), "{root} is not in the archive");
        for module in EMBEDDED {
            let source = format!("{root}{}.p", module.name);
            assert!(holds(&archive, &source), "{source} is not in the archive");
        }
    }

    /// ADR-0291: `THIRD-PARTY-NOTICES` names the archive as it lies beside the
    /// program, with its digest, and still says where it came from.
    #[test]
    fn the_notices_name_the_source_archive_and_its_digest() {
        let notices = include_str!("../../../THIRD-PARTY-NOTICES");
        for named in [
            MODULE_SOURCE_ARCHIVE,
            MODULE_SOURCE_SHA256,
            "https://github.com/namazso/PawnIO.Modules",
        ] {
            assert!(notices.contains(named), "{named} missing");
        }
    }

    #[test]
    fn embedded_module_looks_like_a_pawn_blob() {
        let blob = LPC_IO.embedded();
        assert_eq!(
            blob.len(),
            18_076,
            "unexpected size for LpcIO {MODULE_RELEASE}"
        );
        assert_ne!(blob, [] as [u8; 0]);
    }

    #[test]
    fn resolve_uses_the_embedded_blob_when_no_replacement_exists() {
        // The test binary has no `modules` directory next to it, so this
        // exercises the embedded path.
        let (blob, source) = LPC_IO.resolve().unwrap();
        assert_eq!(source, ModuleSource::Embedded);
        assert_eq!(blob.len(), LPC_IO.embedded().len());
    }

    #[test]
    fn override_path_sits_next_to_the_program() {
        let path = LPC_IO.override_path().expect("current_exe must be known");
        assert!(path.ends_with("modules/LpcIO.bin") || path.ends_with(r"modules\LpcIO.bin"));
    }
}
