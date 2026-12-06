// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The functions of this crate say how they fail. Off for the
// workspace, where most fallible functions are the service's own plumbing;
// on here, where every way the service has to the hardware starts.
#![warn(clippy::missing_errors_doc)]
// No index or slice that can panic in the service path (AGENTS.md, rule 5):
// `get`, iterators and checked splits instead.
// Tests may index; `clippy.toml` allows it there.
#![warn(clippy::indexing_slicing)]
//! Hardware access of HardwareCockpit.
//!
//! **Not an interface for others** (ADR-0204). What HardwareCockpit offers programs
//! of anybody else's is the pipe protocol (`hwcockpit-ipc`); nothing outside
//! the service is meant to reach the hardware, and this crate changes with
//! it.
//!
//! Responsible for PawnIO, Super I/O, embedded controllers, CPU, GPU, storage
//! and memory. Together with `hwcockpit-platform` this is the only place where
//! `unsafe` is allowed; every block carries a `SAFETY` comment
//! (AGENTS.md, rule 3).
//!
//! The crate does **not** know the engine: it stays a hardware library that can
//! be used on its own, and the translation into the backend trait lives in the
//! service (ADR-0001, `docs/02-architecture/components.md`).
//!
//! # Status
//!
//! The binding to PawnIOLib ([`pawnio`]), the embedded Super I/O module
//! ([`modules`]), chip detection ([`motherboard::superio`]), reading the
//! hardware monitor registers ([`motherboard::hwm`]) and turning them into
//! sensor values exist. So does the write path of a fan output
//! ([`motherboard::takeover`]): never without a saved original state and
//! `restore()` (AGENTS.md, rule 1), and only for a chip the gate admits
//! ([`motherboard::superio::may_write`]).

use std::path::PathBuf;

// Device classes, one module per kind of hardware.
pub mod acpi;
pub mod battery;
pub mod controller;
pub mod cpu;
pub mod gpu;
pub mod memory;
pub mod motherboard;
pub mod network;
pub mod storage;

// Ways in, shared by the classes above.
pub mod fingerprint;
pub mod hid;
pub mod modules;
pub mod pawnio;
#[cfg(windows)]
mod pnp;
pub mod rapl;

// The probes as sections of the detailed hardware report (ADR-0187).
pub mod probe;

// What they all report.
pub mod sensors;

/// Error while accessing hardware.
///
/// A state a caller may want to act on has a variant of its own:
/// refused, busy, not permitted, not there, not offered,
/// implausible. They were all [`HwError::Access`] with a sentence until then,
/// and told apart only by reading it. `Access` is what is left: a read or a
/// write that failed on the way.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum HwError {
    /// The kernel driver is not installed or cannot be reached.
    ///
    /// Not a reason to give up: vendor APIs and Windows sensors keep working,
    /// only the mainboard sensors are missing (F-046).
    #[error("PawnIO is unavailable: {0}")]
    DriverUnavailable(String),
    /// PawnIO is installed but the library is missing at the expected path.
    #[error("PawnIOLib was not found at {0}")]
    LibraryNotFound(PathBuf),
    /// The library is there and was not loaded: its Authenticode signature
    /// does not hold, or names another publisher than PawnIO's (ADR-0234),
    /// or its signer's issuer or key, or its file version, is not what is
    /// pinned (ADR-0266) - the reason names each that differs.
    ///
    /// The same state as no driver for everything above (F-046), told apart
    /// so that the window can say why.
    #[error("PawnIOLib at {} was refused: {reason}", path.display())]
    LibraryUntrusted {
        /// The file that was refused.
        path: PathBuf,
        /// Why.
        reason: pawnio::Untrusted,
    },
    /// The library is there and was not used: it speaks an interface of
    /// another major than this build ([`pawnio::INTERFACE_MAJOR`]; decided
    /// on 2026-11-14).
    ///
    /// The same state as no driver for everything above (F-046), told apart
    /// so that the window can say why - a newer major as `driver_too_new`.
    #[error(
        "PawnIOLib speaks interface {version}, and this build speaks interface {}.x only",
        pawnio::INTERFACE_MAJOR
    )]
    InterfaceUnsupported {
        /// What the library reported.
        version: pawnio::Version,
    },
    /// The library does not export a symbol this crate needs.
    ///
    /// Points at a version mismatch rather than a broken installation.
    #[error("PawnIOLib does not export `{0}`")]
    SymbolMissing(&'static str),
    /// A vendor interface answered a call with a status of its own - an
    /// NVAPI `NvStatus`, for one. Kept as a number, so that a caller can tell
    /// one refusal from another without reading the words (a driver reset's
    /// invalid handle, for the writer of a graphics card's coolers).
    #[error("{what} refused (status {status})")]
    Refused {
        /// What was asked, in a few words.
        what: &'static str,
        /// The status the interface answered.
        status: i32,
    },
    /// A call into PawnIOLib failed.
    #[error("{call} failed: {message} (0x{code:08X})")]
    Hresult {
        /// Name of the call, so logs point at the right place.
        call: &'static str,
        /// Raw HRESULT.
        code: i32,
        /// Message Windows associates with the code.
        message: String,
    },
    /// A module blob does not match its expected digest.
    ///
    /// The blob is never loaded in that case (AGENTS.md, rule 4).
    #[error("module blob does not match its digest: expected {expected}, got {actual}")]
    BlobMismatch {
        /// Digest HardwareCockpit shipped the blob with.
        expected: String,
        /// Digest the blob actually has.
        actual: String,
    },
    /// The detected chip is not known.
    ///
    /// Unknown chips are only ever read (AGENTS.md, rule 2).
    #[error("unknown chip: {0}")]
    UnknownChip(String),
    /// Accessing a register failed.
    #[error("register access failed: {0}")]
    Access(String),
    /// The driver or the hardware refused what was asked - an MSR or an SMN
    /// address the module will not read, a call that answered with a
    /// refusal.
    #[error("{0}")]
    Denied(String),
    /// A driver or a device is in use, by another call or another program,
    /// and did not become free in time. Not the bus lock, which is
    /// [`HwError::BusBusy`].
    #[error("{0}")]
    Busy(String),
    /// HardwareCockpit's own gate says no: a chip not released for writing
    /// (ADR-0014), a link that writes nothing.
    #[error("{0}")]
    NotPermitted(String),
    /// Not offered here: on this platform, by this chip's map, by this
    /// version of a vendor library.
    #[error("{0}")]
    Unsupported(String),
    /// What was asked for is not there: a card, a cooler, a slot, a device
    /// that was unplugged.
    #[error("{0}")]
    NotFound(String),
    /// The hardware answered something that cannot be: a value out of
    /// range, an address that moved, fewer cells than asked for.
    #[error("{0}")]
    Implausible(String),
    /// Another program held the shared bus lock for as long as this waited.
    ///
    /// Its own variant rather than an `Access` with a sentence in it, because
    /// it is a different state: nothing is wrong with the chip or the driver,
    /// somebody else is using the bus - and any program may hold that lock,
    /// for as long as it likes (ADR-0083). The bus is never used
    /// without it.
    #[error("{mutex} is held by another program - waited {waited_ms} ms")]
    BusBusy {
        /// Which lock.
        mutex: &'static str,
        /// How long this waited for it, in all.
        waited_ms: u128,
    },
    /// The shared lock object exists and will not let this program near it
    /// (ADR-0101).
    ///
    /// Apart from [`HwError::BusBusy`], because it is a different state and
    /// wants a different sentence. Busy means somebody is using the bus and
    /// will be done shortly; this means somebody created the lock itself with
    /// a security descriptor that shuts this program out, and waiting will not
    /// change it.
    ///
    /// Measured on 2026-10-06, and the reason ADR-0101 exists: the two were
    /// one `Access` with the same wording, so a window could say only that
    /// something went wrong with the bus - which was true of neither.
    #[error("{mutex} was created by another program and refuses this one access")]
    BusRefused {
        /// Which lock.
        mutex: &'static str,
    },
    /// Taking a fan output over or giving it back failed.
    #[error(transparent)]
    Takeover(#[from] motherboard::takeover::TakeoverError),
}

/// A detected monitoring chip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChipInfo {
    /// Human readable designation, e.g. `Nuvoton NCT6798D`.
    pub model: String,
    /// Raw identifier, `(id << 8) | revision`.
    ///
    /// Kept so an unknown chip can be reported precisely in a bug report.
    ///
    /// **Not what a register layout is chosen by** - that is
    /// [`ChipInfo::layout_id`]. A table entry may cover a range of revisions
    /// through its mask, and then the two differ.
    pub id: u16,
    /// Identifier of the table entry this chip was recognised as.
    ///
    /// The raw id with the bits its entry does not care about resolved away:
    /// an NCT6779D answering `0xC562` is recognised by the entry `0xC560`
    /// (mask `0xFFF0`), and `0xC560` is what says which register layout to
    /// use. For a chip whose entry matches exactly - and for one that matched
    /// nothing - this is the same as [`ChipInfo::id`], which is why passing
    /// the raw id worked until a masked entry was read for the first time.
    pub layout_id: u16,
    /// Which of the two chip slots answered: 0 for port `0x2E`, 1 for `0x4E`.
    ///
    /// Needed to address the same chip again later, and worth reporting: a
    /// chip on the second slot is unusual enough to be a useful detail.
    pub slot: u8,
    /// Base address of the hardware monitor block on the LPC bus.
    ///
    /// `None` when the chip is present but its hardware monitor block cannot
    /// be used - disabled by the firmware, for instance, which is common on
    /// notebooks where the embedded controller drives the fans.
    pub base_address: Option<u16>,
    /// How this chip's hardware monitor registers are addressed.
    ///
    /// Decided by the probe that found the chip, not guessed from the id
    /// afterwards: the same value can be a valid id in more than one
    /// family, and only the probe knows which entry sequence actually
    /// worked.
    ///
    /// `None` for a chip HardwareCockpit recognises but cannot read yet. Naming the
    /// chip is still worth more than reporting an unattributable number.
    pub access: Option<motherboard::hwm::AccessScheme>,
    /// How far this chip has been verified (ADR-0014).
    ///
    /// Decides what may be done with it, and is worth showing: a chip that has
    /// only been ported from the tables is named but unconfirmed.
    pub verification: motherboard::superio::Verification,
    /// What writing to this chip rests on (ADR-0173): never, the family's
    /// published map while it is unproven, or a proof on a machine.
    pub writing: motherboard::superio::Writing,
    /// Whether HardwareCockpit may write to this chip.
    ///
    /// Follows from [`ChipInfo::verification`]; false until a family's
    /// restoration has been proven on hardware.
    pub writable: bool,
    /// Why the hardware monitor block is unusable, when it is.
    ///
    /// Reported instead of swallowed: a chip found but not readable is a
    /// different situation from no chip at all, and the difference matters for
    /// bug reports.
    pub problem: Option<String>,
}

/// Result of hardware detection.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Detected {
    /// Super I/O chips that were recognised.
    pub chips: Vec<ChipInfo>,
    /// Raw values read from a slot that answered but matched no known family.
    ///
    /// Not chips: most likely a chip that never entered configuration mode,
    /// because its entry sequence is not implemented - SMSC is still missing.
    /// Kept because it is exactly what a bug report needs.
    pub unrecognised: Vec<u16>,
    /// Configuration space of every slot that answered without being attributed.
    ///
    /// Exists so an unknown chip can be identified without visiting the machine
    /// again: if it entered configuration mode and only its id is new to
    /// HardwareCockpit, these bytes say what it is.
    pub config_dumps: Vec<ConfigDump>,
}

/// The configuration registers of one slot, as one probe saw them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigDump {
    /// Which of the two chip slots this is, 0 for port `0x2E`, 1 for `0x4E`.
    pub slot: u8,
    /// Which entry sequence was used before reading.
    ///
    /// Decisive for interpreting the bytes: the same chip answers differently
    /// depending on whether the sequence it expects was the one performed.
    pub probe: &'static str,
    /// What the id registers returned for this probe.
    pub response: u16,
    /// Registers `0x00` to `0xFF`.
    pub bytes: Vec<u8>,
}

/// State of the driver, as far as it can be determined without touching it.
///
/// Reading this needs no administrator rights, so the service can report early
/// and precisely why mainboard sensors are missing (F-046).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverStatus {
    /// Directory PawnIO was installed into, if it is installed at all.
    pub install_location: Option<PathBuf>,
    /// Version string recorded by the installer.
    pub installed_version: Option<String>,
    /// Version the library itself reports, formatted as `major.minor.patch`.
    ///
    /// `None` when the library could not be loaded.
    pub library_version: Option<String>,
    /// Why the library could not be loaded, if that is the case.
    pub problem: Option<String>,
    /// Which kind of refusal it was, where it was not loaded because its
    /// signature does not hold, or its signer or version is not what is
    /// pinned ([`HwError::LibraryUntrusted`], ADR-0234, ADR-0266): told by
    /// what helps ([`pawnio::Untrusted::refusal`], ADR-0269). `None` where it
    /// was not refused so; [`DriverStatus::problem`] names each part that
    /// did not match.
    pub refusal: Option<pawnio::Refusal>,
    /// Whether it was loaded with a signature of PawnIO's publisher whose
    /// revocation Windows could not check - no cached revocation data, and
    /// the service goes to no network (ADR-0238). Loaded and usable; told
    /// apart so that the log can name the question left open.
    pub revocation_unchecked: bool,
    /// Whether it was not used because it speaks a newer interface than this
    /// build ([`HwError::InterfaceUnsupported`] with a major above
    /// [`pawnio::INTERFACE_MAJOR`]): what helps is a newer HardwareCockpit,
    /// not another driver. [`DriverStatus::problem`] names the version.
    pub too_new: bool,
}

/// The oldest PawnIO package HardwareCockpit uses (ADR-0013, decided on
/// 2026-10-18): the one its installer carries
/// (`crates/hwcockpit-ui/vendor/pawnio.txt`, which a test holds to it).
///
/// The installer puts that one in place wherever an older one stands, so an
/// older one is met only where somebody installed it afterwards. Which
/// modules an older package runs has not been measured, so it is not used
/// at all rather than used in part. The template reads the same registry
/// value and offers an update below 2.0.0.0
/// (`LibreHardwareMonitor.Windows.Forms/UI/MainForm.cs`, lines 170-172,
/// `PawnIo.Version`).
pub const MINIMUM_PAWNIO: &str = "2.2.0.0";

impl DriverStatus {
    /// Whether the driver can be used at all: the library answers with an
    /// interface this build speaks - of major [`pawnio::INTERFACE_MAJOR`]
    /// -, and the package is not known to be older than
    /// [`MINIMUM_PAWNIO`].
    ///
    /// A library of another interface is not loaded in the first place
    /// ([`pawnio::Library::load`]), so its version is never here; the major
    /// is looked at again all the same, so that no status made otherwise
    /// passes one.
    pub fn is_usable(&self) -> bool {
        self.library_version.as_deref().is_some_and(speaks) && !self.outdated()
    }

    /// Whether the installed package is older than [`MINIMUM_PAWNIO`].
    ///
    /// `false` where the installer recorded no version, or one that is not
    /// four numbers apart: what is not known to be too old is used, as it
    /// was before there was a minimum.
    pub fn outdated(&self) -> bool {
        self.installed_version
            .as_deref()
            .and_then(|found| older_than(found, MINIMUM_PAWNIO))
            .unwrap_or(false)
    }
}

/// Whether a library version, `major.minor.patch` as [`pawnio::Version`]
/// writes it, is of the interface this build speaks.
fn speaks(version: &str) -> bool {
    version
        .split('.')
        .next()
        .and_then(|major| major.trim().parse::<u16>().ok())
        == Some(pawnio::INTERFACE_MAJOR)
}

/// Whether `error` refused a library for speaking a newer interface than
/// this build - `driver_too_new`, where an older one would be no
/// driver this build knows how to call either, said as unavailable.
fn newer_interface(error: &HwError) -> bool {
    matches!(
        error,
        HwError::InterfaceUnsupported { version } if version.major > pawnio::INTERFACE_MAJOR
    )
}

/// Which kind of refusal `error` is, where it refused a library for its
/// signature, its signer or its version (ADR-0269): the one place
/// [`DriverStatus::refusal`] is read from.
fn refusal_of(error: &HwError) -> Option<pawnio::Refusal> {
    match error {
        HwError::LibraryUntrusted { reason, .. } => Some(reason.refusal()),
        _ => None,
    }
}

/// Whether one dotted version is older than another, number by number - a
/// missing number counts as nought. `None` where either is not numbers and
/// dots.
fn older_than(found: &str, minimum: &str) -> Option<bool> {
    fn numbers(version: &str) -> Option<Vec<u32>> {
        version
            .trim()
            .split('.')
            .map(|part| part.parse::<u32>().ok())
            .collect()
    }
    let mut found = numbers(found)?;
    let mut minimum = numbers(minimum)?;
    let length = found.len().max(minimum.len());
    found.resize(length, 0);
    minimum.resize(length, 0);
    Some(found < minimum)
}

/// Determines the state of the PawnIO installation.
///
/// Asks the library for its version - the one copy of it the process keeps
/// ([`pawnio::Library::shared`]; a load that fails is tried again at the next
/// call, so a driver installed meanwhile is found) - but opens no executor and
/// talks to no hardware. Safe to call at every start, including without
/// elevation. Each of these three loaded a copy of its own until 2026-10-25.
pub fn driver_status() -> DriverStatus {
    let install_location = pawnio::install_location();
    let installed_version = pawnio::installed_version();

    let (library_version, problem, refusal, revocation_unchecked, too_new) =
        match pawnio::Library::shared() {
            Ok(library) => {
                let unchecked = library.trust() == pawnio::Trust::RevocationUnchecked;
                match library.version() {
                    Ok(version) => (Some(version.to_string()), None, None, unchecked, false),
                    Err(error) => (None, Some(error.to_string()), None, unchecked, false),
                }
            }
            Err(error) => (
                None,
                Some(error.to_string()),
                refusal_of(&error),
                false,
                newer_interface(&error),
            ),
        };

    DriverStatus {
        install_location,
        installed_version,
        library_version,
        problem,
        refusal,
        revocation_unchecked,
        too_new,
    }
}

/// Detects the Super I/O chips of this machine.
///
/// Through the process's PawnIOLib, opens an executor, loads the `LpcIO`
/// module and reads the chip identifiers. **Requires administrator rights** and puts the chip into
/// configuration mode briefly, which is a write to the index port - see
/// [`motherboard::superio`] for exactly which writes happen. No sensor or fan register is
/// touched.
///
/// Callers treat an error as "no mainboard sensors", not as a reason to stop
/// (F-046).
///
/// # Errors
///
/// What [`pawnio::Library::shared`] and [`motherboard::superio::LpcIo::open`]
/// report when the driver or its module cannot be reached, and what
/// [`motherboard::superio::LpcIo::detect`] gives up with.
pub fn detect() -> Result<Detected, HwError> {
    let library = pawnio::Library::shared()?;
    let lpc = motherboard::superio::LpcIo::open(library)?;
    lpc.detect()
}

/// Everything one diagnostic run can learn about the mainboard chips.
#[derive(Debug, Clone, Default)]
pub struct Survey {
    /// What detection found.
    pub detected: Detected,
    /// One register dump per chip whose hardware monitor block was readable.
    pub dumps: Vec<motherboard::hwm::RegisterDump>,
    /// Why a dump could not be taken, per chip that was skipped.
    ///
    /// A failed dump is not a failed run: the detection result is still worth
    /// having, and the reason belongs in the report rather than in a log line
    /// nobody kept.
    pub dump_problems: Vec<String>,
}

/// Detects the chips and reads the register block of each one found.
///
/// One session for both steps, so the chip is addressed through the same
/// module state that detection set up. **Requires administrator rights.**
/// Reads only: see [`motherboard::hwm`] for which writes an indexed read implies and why
/// none of them change what the chip does.
///
/// # Errors
///
/// As [`detect`]. A chip whose register block cannot be read is no error; the
/// reason is kept in [`Survey::dump_problems`].
pub fn survey() -> Result<Survey, HwError> {
    let library = pawnio::Library::shared()?;
    let lpc = motherboard::superio::LpcIo::open(library)?;
    let detected = lpc.detect()?;

    let mut dumps = Vec::new();
    let mut dump_problems = Vec::new();
    for chip in &detected.chips {
        match lpc.dump_hardware_monitor(chip) {
            Ok(dump) => dumps.push(dump),
            Err(error) => dump_problems.push(format!("{}: {error}", chip.model)),
        }
    }

    Ok(Survey {
        detected,
        dumps,
        dump_problems,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A state with a variant of its own is not an [`HwError::Access`]
    /// with a sentence again. Read from the source of this crate and the
    /// service's, by the words each such state is said in.
    #[test]
    fn a_state_with_a_variant_is_not_said_as_an_access() {
        const SAID: [(&str, &str); 10] = [
            ("denied", "Denied"),
            ("refused", "Denied"),
            ("busy", "Busy"),
            ("may be holding", "Busy"),
            ("not verified for writing", "NotPermitted"),
            ("only on Windows", "Unsupported"),
            ("does not offer", "Unsupported"),
            ("does not export", "Unsupported"),
            ("out of range", "Implausible"),
            ("not attached", "NotFound"),
        ];
        fn sources(folder: &std::path::Path, found: &mut Vec<(String, String)>) {
            for entry in std::fs::read_dir(folder)
                .expect("a source folder")
                .flatten()
            {
                let path = entry.path();
                if path.is_dir() {
                    sources(&path, found);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    let text = std::fs::read_to_string(&path).expect("a source file");
                    found.push((path.display().to_string(), text));
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        sources(&root.join("src"), &mut files);
        sources(&root.join("../hwcockpitd/src"), &mut files);

        for (path, text) in &files {
            for chunk in text.split("HwError::Access(").skip(1) {
                // The construction, up to the end of its statement - and no
                // further than a few lines, for an arm that ends in a comma.
                let statement = chunk.split(';').next().unwrap_or_default();
                let said: String = statement.chars().take(240).collect();
                for (words, variant) in SAID {
                    assert!(
                        !said.contains(words),
                        "{path}: an Access that says \"{words}\" is a {variant}: {said}"
                    );
                }
            }
        }
    }

    #[test]
    fn driver_status_never_panics_and_stays_consistent() {
        let status = driver_status();
        // Either the library answers and there is no problem, or the other way
        // round - never both and never neither.
        assert_eq!(
            status.library_version.is_some(),
            status.problem.is_none(),
            "inconsistent status: {status:?}"
        );
        if status.is_usable() {
            assert!(status.install_location.is_some());
        }
    }

    #[test]
    fn a_version_is_older_number_by_number() {
        assert_eq!(older_than("2.1.0.0", "2.2.0.0"), Some(true));
        assert_eq!(older_than("2.2.0.0", "2.2.0.0"), Some(false));
        assert_eq!(older_than("2.10.0.0", "2.2.0.0"), Some(false));
        assert_eq!(older_than("2.2", "2.2.0.0"), Some(false));
        assert_eq!(older_than("1.9.9.9", "2.2.0.0"), Some(true));
        assert_eq!(older_than("2.2.0-beta", "2.2.0.0"), None);
    }

    fn installed(version: Option<&str>) -> DriverStatus {
        DriverStatus {
            install_location: Some(PathBuf::from(r"C:\Program Files\PawnIO")),
            installed_version: version.map(str::to_owned),
            library_version: Some("2.0.0".to_owned()),
            problem: None,
            refusal: None,
            revocation_unchecked: false,
            too_new: false,
        }
    }

    /// ADR-0013: an older package is not used, an unknown one is.
    #[test]
    fn an_older_package_is_not_used() {
        assert!(installed(Some("2.1.0.0")).outdated());
        assert!(!installed(Some("2.1.0.0")).is_usable());
        assert!(installed(Some(MINIMUM_PAWNIO)).is_usable());
        assert!(installed(Some("2.3.0.0")).is_usable());
        assert!(
            installed(None).is_usable(),
            "no version recorded is not too old"
        );
    }

    /// What decides is the interface the library speaks, not the
    /// package - 2.x is used, whatever its minor; 3.0.0 is not, nor 1.x.
    #[test]
    fn only_a_library_of_interface_2_is_used() {
        let speaking = |version: &str| DriverStatus {
            library_version: Some(version.to_owned()),
            ..installed(Some(MINIMUM_PAWNIO))
        };
        assert!(speaking("2.0.0").is_usable(), "what PawnIO 2.2.0 reports");
        assert!(speaking("2.3.0").is_usable());
        assert!(!speaking("3.0.0").is_usable());
        assert!(!speaking("1.9.0").is_usable());
    }

    /// A library refused for a newer interface is too new; one
    /// refused for an older one, or for anything else, is not.
    #[test]
    fn a_library_of_a_newer_interface_is_too_new() {
        let refused = |major, minor| HwError::InterfaceUnsupported {
            version: pawnio::Version {
                major,
                minor,
                patch: 0,
            },
        };
        assert!(newer_interface(&refused(3, 0)));
        assert!(!newer_interface(&refused(1, 9)));
        assert!(!newer_interface(&HwError::DriverUnavailable(
            "PawnIO is not installed".to_owned()
        )));
        assert!(
            refused(3, 0).to_string().contains("interface 3.0.0"),
            "the problem names the version: {}",
            refused(3, 0)
        );
    }

    /// ADR-0269: a library refused for its signature, its signer or its
    /// version carries the kind of refusal its reason is; every other
    /// error none, a newer interface included.
    #[test]
    fn a_refused_library_carries_the_kind_of_its_refusal() {
        let refused = |reason| HwError::LibraryUntrusted {
            path: PathBuf::from(r"C:\Program Files\PawnIO\PawnIOLib.dll"),
            reason,
        };
        let version = pawnio::Mismatch::Version {
            found: Some(pawnio::FileVersion([2, 1, 0, 0])),
            lowest: pawnio::FileVersion([2, 2, 0, 0]),
        };
        let key = pawnio::Mismatch::Key {
            found: "0".repeat(64),
            expected: "1".repeat(64),
        };
        assert_eq!(
            refusal_of(&refused(pawnio::Untrusted::Unsigned)),
            Some(pawnio::Refusal::Replaced)
        );
        assert_eq!(
            refusal_of(&refused(pawnio::Untrusted::NotPinned(vec![
                key,
                version.clone()
            ]))),
            Some(pawnio::Refusal::CertificateNew)
        );
        assert_eq!(
            refusal_of(&refused(pawnio::Untrusted::NotPinned(vec![version]))),
            Some(pawnio::Refusal::LibraryOutdated)
        );
        assert_eq!(
            refusal_of(&HwError::DriverUnavailable(
                "PawnIO is not installed".to_owned()
            )),
            None
        );
        assert_eq!(
            refusal_of(&HwError::InterfaceUnsupported {
                version: pawnio::Version {
                    major: 3,
                    minor: 0,
                    patch: 0,
                },
            }),
            None
        );
    }

    /// The installer never carries a package the service would refuse.
    #[test]
    fn the_package_the_installer_carries_is_new_enough() {
        let vendor = include_str!("../../hwcockpit-ui/vendor/pawnio.txt");
        let carried = vendor
            .lines()
            .find_map(|line| line.strip_prefix("version="))
            .expect("pawnio.txt names its version");
        assert_eq!(
            older_than(carried, MINIMUM_PAWNIO),
            Some(false),
            "{carried}"
        );
    }
}
