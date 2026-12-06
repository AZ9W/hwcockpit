// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The out-of-band telemetry of Intel's Core Ultra processors (ADR-0184):
//! Intel's Platform Monitoring Technology (PMT) behind the out-of-band
//! management services module at PCI 00:0A.0, read through the PawnIO
//! module `IntelOOBMSM`.
//!
//! # The module (`IntelOOBMSM.p`, release 0.2.11, read in full on 2026-10-20)
//!
//! - **Loads** on an x64 Intel processor whose family and model it names,
//!   Meteor Lake (06_AAh, 06_ACh) to Nova Lake (lines 65-106 and 219-237),
//!   where 00:0A.0 is Intel's (lines 114-121), decodes memory (its command
//!   register's bit 1, lines 126-131) and has a base address in BAR0 (lines
//!   134-147). Its `main` reads those configuration words and maps 64 KiB
//!   of BAR0 (lines 149-152). It writes nothing; on any other processor it
//!   refuses to load, and nothing is read.
//! - **Three ioctls, all reads:** `ioctl_pci_config_read_dword`, a word of
//!   00:0A.0's configuration space at an aligned offset up to FFCh (lines
//!   165-175); `ioctl_read_dword`, a word of the mapped BAR0 at an aligned
//!   offset inside it (lines 184-194); and `ioctl_identity`, the device's
//!   identifiers, its place and BAR0's base and mapped size (lines
//!   206-216). There is no write. Unloading unmaps the window (lines
//!   239-245).
//!
//! # Three calls and no other, by construction
//!
//! - **Every call is a `Call`**, a private enumeration of the module's
//!   three reads; `Call::function` is the only place a function of the
//!   module is named.
//! - **The executor is private to this file**, behind [`Device`]: what is
//!   not a `Call` cannot be sent. A configuration offset is refused unless
//!   aligned and at most FFCh, a BAR0 offset unless aligned and inside what
//!   the module mapped - before the module is asked.
//! - **`Global\Access_PCI` is held** around loading, the identity and the
//!   discovery, which read configuration space (ADR-0083, ADR-0101). A read
//!   of BAR0 in a pass is a memory access and takes no lock; the module
//!   names none.
//!
//! # What is read (ADR-0184)
//!
//! At the start: the identity, the extended capability chain from 100h, the
//! telemetry DVSEC and its discovery table ([`discovery`]). Then, each pass,
//! only the words that hold the table's samples ([`table`]) and the
//! heartbeat beside them ([`sampler`]). The watcher's and the crash log's
//! regions are never read. Aggregators are read-only spaces (Intel PMT
//! Technical Specification, document 710389, revision 3.4, section 7.1).
//!
//! The PCI Express Base Specification defines each extended capability's
//! header and the vendor-specific header after it ([`Capability`],
//! [`VendorHeader`]); the words after a DVSEC's headers are Intel's
//! ([`discovery`]).

pub mod discovery;
#[cfg(test)]
pub(crate) mod image;
pub mod sampler;
pub mod table;

use std::time::Duration;

use crate::HwError;
use crate::modules::{self, Module, ModuleSource};
use crate::motherboard::bus_lock::BusLock;
use crate::pawnio::{Executor, Library};

pub use discovery::Discovery;
pub use sampler::{Sampler, Words};

/// The module the telemetry is read through.
pub const MODULE: &Module = &modules::INTEL_OOBMSM;

/// The highest offset of configuration space the module reads (lines
/// 45-48 and 167).
pub const LAST_CONFIG_OFFSET: u16 = 0xFFC;

/// How long the start waits for `Global\Access_PCI`, each time.
pub const PATIENCE: Duration = Duration::from_secs(5);

/// What `ioctl_identity` reports (lines 196-216).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identity {
    /// The vendor's identifier, 8086h for Intel.
    pub vendor: u16,
    /// The device's identifier.
    pub device: u16,
    /// Bus, device and function the module reads, 00:0A.0.
    pub place: (u8, u8, u8),
    /// BAR0's physical base.
    pub bar: u64,
    /// The bytes of BAR0 the module mapped.
    pub mapped: u32,
}

impl Identity {
    /// From the module's four cells.
    fn from_cells(cells: &[u64]) -> Option<Self> {
        let [ids, place, bar, mapped] = cells else {
            return None;
        };
        let low = |value: u64, shift: u32, mask: u64| (value >> shift) & mask;
        Some(Self {
            vendor: u16::try_from(low(*ids, 0, 0xFFFF)).ok()?,
            device: u16::try_from(low(*ids, 16, 0xFFFF)).ok()?,
            place: (
                u8::try_from(low(*place, 16, 0xFF)).ok()?,
                u8::try_from(low(*place, 8, 0xFF)).ok()?,
                u8::try_from(low(*place, 0, 0xFF)).ok()?,
            ),
            bar: *bar,
            mapped: u32::try_from(*mapped).ok()?,
        })
    }
}

/// One call into `IntelOOBMSM` - and the only ones there are: the module's
/// three functions, all reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    /// `ioctl_pci_config_read_dword` (lines 165-175).
    ConfigDword(u16),
    /// `ioctl_read_dword` (lines 184-194).
    BarDword(u32),
    /// `ioctl_identity` (lines 206-216).
    Identity,
}

impl Call {
    /// The module function's name: the only place one is named.
    fn function(self) -> &'static str {
        match self {
            Self::ConfigDword(_) => "ioctl_pci_config_read_dword",
            Self::BarDword(_) => "ioctl_read_dword",
            Self::Identity => "ioctl_identity",
        }
    }

    /// Its input cells.
    fn input(self) -> Vec<u64> {
        match self {
            Self::ConfigDword(offset) => vec![u64::from(offset)],
            Self::BarDword(offset) => vec![u64::from(offset)],
            Self::Identity => Vec::new(),
        }
    }

    /// The cells it gives back.
    fn cells(self) -> usize {
        match self {
            Self::ConfigDword(_) | Self::BarDword(_) => 1,
            Self::Identity => 4,
        }
    }
}

/// The module, called through [`Call`] alone.
trait Calls: Send {
    fn call(&self, call: Call) -> Result<Vec<u64>, HwError>;
}

/// The lock configuration space is read under.
trait Lock: Send {
    /// Takes it, waiting at most `patience`; held until the result drops.
    fn take(&self, patience: Duration) -> Result<Held, HwError>;
}

/// A lock that is held, whatever kind.
type Held = Box<dyn std::any::Any>;

/// `Global\Access_PCI`.
struct PciLock;

impl Lock for PciLock {
    fn take(&self, patience: Duration) -> Result<Held, HwError> {
        Ok(Box::new(BusLock::acquire_pci(patience)?))
    }
}

/// `IntelOOBMSM`, loaded into an executor of its own.
struct Loaded {
    executor: Executor<'static>,
}

impl Calls for Loaded {
    fn call(&self, call: Call) -> Result<Vec<u64>, HwError> {
        let mut out = vec![0u64; call.cells()];
        let written = self
            .executor
            .execute(call.function(), &call.input(), &mut out)?;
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

/// Why the telemetry cannot be read.
#[derive(Debug, thiserror::Error)]
pub enum TelemetryError {
    /// The driver could not be used, or the module did not load - on every
    /// processor it does not name, and where 00:0A.0 is not decoding memory.
    #[error("the telemetry's module could not be loaded: {0}")]
    NotLoaded(HwError),
    /// `Global\Access_PCI` was not given.
    #[error("the PCI lock was not given: {0}")]
    Lock(HwError),
    /// The module refused a call, or gave less than asked.
    #[error("the telemetry's module failed: {0}")]
    Module(HwError),
}

/// `IntelOOBMSM`, loaded and identified.
pub struct Device {
    calls: Box<dyn Calls>,
    lock: Box<dyn Lock>,
    identity: Identity,
    module_source: ModuleSource,
}

impl std::fmt::Debug for Device {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Device")
            .field("identity", &self.identity)
            .finish_non_exhaustive()
    }
}

/// Loads `IntelOOBMSM` and asks its identity, under `Global\Access_PCI`.
///
/// # Errors
///
/// [`TelemetryError::NotLoaded`] where the module does not load - the usual
/// answer on every processor it does not name -, otherwise as the identity's
/// call.
pub fn open(library: &'static Library) -> Result<Device, TelemetryError> {
    let mut executor = library.open_executor().map_err(TelemetryError::NotLoaded)?;
    let (blob, module_source) = MODULE.resolve().map_err(TelemetryError::NotLoaded)?;
    let held = BusLock::acquire_pci(PATIENCE).map_err(TelemetryError::Lock)?;
    let loaded = executor.load_module(&blob);
    drop(held);
    loaded.map_err(TelemetryError::NotLoaded)?;
    Device::with(
        Box::new(Loaded { executor }),
        Box::new(PciLock),
        module_source,
    )
}

impl Device {
    /// Past the loading: asks the identity under the lock.
    fn with(
        calls: Box<dyn Calls>,
        lock: Box<dyn Lock>,
        module_source: ModuleSource,
    ) -> Result<Self, TelemetryError> {
        let held = lock.take(PATIENCE).map_err(TelemetryError::Lock)?;
        let answer = calls.call(Call::Identity);
        drop(held);
        let answer = answer.map_err(TelemetryError::Module)?;
        let identity = Identity::from_cells(&answer).ok_or_else(|| {
            TelemetryError::Module(HwError::Access(
                "ioctl_identity gave no identity".to_owned(),
            ))
        })?;
        Ok(Self {
            calls,
            lock,
            identity,
            module_source,
        })
    }

    /// Where the module's blob came from.
    #[must_use]
    pub fn module_source(&self) -> &ModuleSource {
        &self.module_source
    }

    /// What the module reported of the device.
    #[must_use]
    pub fn identity(&self) -> Identity {
        self.identity
    }

    /// A word of 00:0A.0's configuration space, under `Global\Access_PCI`.
    ///
    /// # Errors
    ///
    /// [`HwError::Implausible`] for an offset that is not an aligned word up
    /// to FFCh, or where the module gave fewer cells than asked for;
    /// [`HwError::BusBusy`], [`HwError::BusRefused`] or [`HwError::Access`]
    /// without the lock; [`HwError::Hresult`] where the call into the module
    /// fails; [`HwError::Access`] where it gave nothing.
    pub fn config(&self, offset: u16) -> Result<u32, HwError> {
        config_allowed(offset)?;
        let held = self.lock.take(PATIENCE)?;
        let word = self.answer(Call::ConfigDword(offset));
        drop(held);
        word
    }

    /// A word of BAR0, at an offset inside what the module mapped. No lock:
    /// a memory access.
    ///
    /// # Errors
    ///
    /// [`HwError::Implausible`] for an offset that is not an aligned word
    /// inside what the module mapped, or where the module gave fewer cells
    /// than asked for; [`HwError::Hresult`] where the call into the module
    /// fails; [`HwError::Access`] where it gave nothing.
    pub fn bar(&self, offset: u32) -> Result<u32, HwError> {
        bar_allowed(self.identity.mapped, offset)?;
        self.answer(Call::BarDword(offset))
    }

    /// The discovery (ADR-0184): the capability chain, the telemetry DVSEC,
    /// its table and every entry - all under one hold of
    /// `Global\Access_PCI`.
    ///
    /// # Errors
    ///
    /// [`TelemetryError::Lock`] without the lock; [`TelemetryError::Module`]
    /// where a read failed.
    pub fn discover(&self) -> Result<Discovery, TelemetryError> {
        let held = self.lock.take(PATIENCE).map_err(TelemetryError::Lock)?;
        let config = |offset: u16| {
            config_allowed(offset)?;
            self.answer(Call::ConfigDword(offset))
        };
        let found = capabilities(config).and_then(|chain| {
            discovery::discover(
                &chain,
                config,
                |offset| {
                    bar_allowed(self.identity.mapped, offset)?;
                    self.answer(Call::BarDword(offset))
                },
                self.identity.mapped,
            )
        });
        drop(held);
        found.map_err(TelemetryError::Module)
    }

    fn answer(&self, call: Call) -> Result<u32, HwError> {
        let answer = self.calls.call(call)?;
        let word = answer
            .first()
            .copied()
            .ok_or_else(|| HwError::Access(format!("{} gave nothing", call.function())))?;
        Ok(u32::try_from(word & 0xFFFF_FFFF).unwrap_or(u32::MAX))
    }
}

impl Words for Device {
    fn word(&self, offset: u32) -> Result<u32, HwError> {
        self.bar(offset)
    }
}

/// A configuration offset the module reads: aligned, at most FFCh.
fn config_allowed(offset: u16) -> Result<(), HwError> {
    if offset.is_multiple_of(4) && offset <= LAST_CONFIG_OFFSET {
        Ok(())
    } else {
        Err(HwError::Implausible(format!(
            "configuration offset {offset:#05x}: not an aligned word up to FFCh"
        )))
    }
}

/// A BAR0 offset the module reads: aligned, inside what it mapped.
fn bar_allowed(mapped: u32, offset: u32) -> Result<(), HwError> {
    if offset.is_multiple_of(4) && offset < mapped {
        Ok(())
    } else {
        Err(HwError::Implausible(format!(
            "BAR0 offset {offset:#06x}: not an aligned word inside the {mapped:#x} bytes mapped"
        )))
    }
}

/// An extended capability's header, as the PCI Express Base Specification
/// defines it (section "PCI Express Extended Capability Header"): the
/// capability's ID in bits 15:0, its version in 19:16, the next
/// capability's offset in 31:20.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capability {
    /// Where it is in configuration space.
    pub at: u16,
    /// Its ID: 000Bh vendor-specific, 0023h designated vendor-specific.
    pub id: u16,
    /// Its version.
    pub version: u8,
    /// The next capability's offset, nought at the end.
    pub next: u16,
}

impl Capability {
    /// Decodes the header word read at `at`.
    #[must_use]
    pub fn decode(at: u16, header: u32) -> Self {
        Self {
            at,
            id: u16::try_from(header & 0xFFFF).unwrap_or(0),
            version: u8::try_from((header >> 16) & 0xF).unwrap_or(0),
            next: u16::try_from(header >> 20).unwrap_or(0),
        }
    }

    /// What the specification calls the ID, for the two the telemetry is
    /// behind; `None` for any other.
    #[must_use]
    pub fn name(self) -> Option<&'static str> {
        match self.id {
            VENDOR_SPECIFIC => Some("vendor-specific extended capability (VSEC)"),
            DESIGNATED_VENDOR_SPECIFIC => {
                Some("designated vendor-specific extended capability (DVSEC)")
            }
            _ => None,
        }
    }
}

/// The ID of a vendor-specific extended capability (PCI Express Base
/// Specification, section "Vendor-Specific Extended Capability").
pub const VENDOR_SPECIFIC: u16 = 0x000B;

/// The ID of a designated vendor-specific extended capability (PCI
/// Express Base Specification, section "Designated Vendor-Specific
/// Extended Capability (DVSEC)").
pub const DESIGNATED_VENDOR_SPECIFIC: u16 = 0x0023;

/// The vendor-specific header, the word after a VSEC's capability header
/// (PCI Express Base Specification, section "Vendor-Specific Extended
/// Capability"): the VSEC ID in bits 15:0, its revision in 19:16, the
/// capability's length in bytes in 31:20. The same layout is a DVSEC's
/// first header, with the vendor's ID in 15:0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VendorHeader {
    /// The VSEC ID, or a DVSEC's vendor.
    pub id: u16,
    /// Its revision.
    pub revision: u8,
    /// The capability's length in bytes, its headers included.
    pub length: u16,
}

impl VendorHeader {
    /// Decodes the word.
    #[must_use]
    pub fn decode(word: u32) -> Self {
        Self {
            id: u16::try_from(word & 0xFFFF).unwrap_or(0),
            revision: u8::try_from((word >> 16) & 0xF).unwrap_or(0),
            length: u16::try_from(word >> 20).unwrap_or(0),
        }
    }
}

/// The configuration words of 00:0A.0 the register document of Meteor Lake
/// names past the classic header, by offset (Intel, Intel Core Ultra
/// Processors for H-series and U-series Platforms CFG and MEM Registers,
/// ID 795258, version 002, its contents under "D10:F0 Platform Monitoring
/// Technology (PMT) Registers"). Their fields are the PMT specification's
/// ([`discovery`]).
pub const NAMED: &[(u16, &str)] = &[
    (0x100, "TELEM_CAPABILITY_HEADER"),
    (0x104, "TELEM_VSEC_0"),
    (0x108, "TELEM_VSEC_1"),
    (0x10C, "TELEM_VSEC_2"),
    (0x110, "WATCHER_CAPABILITY_HEADER"),
    (0x114, "WATCHER_VSEC_0"),
    (0x118, "WATCHER_VSEC_1"),
    (0x11C, "WATCHER_VSEC_2"),
    (0x120, "CRASHLOG_CAPABILITY_HEADER"),
    (0x124, "CRASHLOG_VSEC_0"),
    (0x128, "CRASHLOG_VSEC_1"),
    (0x12C, "CRASHLOG_VSEC_2"),
];

/// The name [`NAMED`] gives the word at `offset`.
#[must_use]
pub fn named(offset: u16) -> Option<&'static str> {
    NAMED
        .iter()
        .find(|(at, _)| *at == offset)
        .map(|(_, name)| *name)
}

/// The most capabilities followed: configuration space past 100h holds at
/// most 3C0h words, and a chain that comes back to itself ends here.
const MOST_CAPABILITIES: usize = 0x3C0;

/// Follows the extended capabilities from 100h (PCI Express Base
/// Specification, section "PCI Express Extended Capabilities"): each next
/// offset must lie past 100h, be aligned and be one not yet seen; a header
/// of nought, all ones or a next of nought ends the chain.
///
/// # Errors
///
/// Whatever `read` reports for a header; the chain is not followed further.
pub fn capabilities(
    mut read: impl FnMut(u16) -> Result<u32, HwError>,
) -> Result<Vec<Capability>, HwError> {
    let mut found: Vec<Capability> = Vec::new();
    let mut at: u16 = 0x100;
    while found.len() < MOST_CAPABILITIES {
        let header = read(at)?;
        if header == 0 || header == u32::MAX {
            break;
        }
        let capability = Capability::decode(at, header);
        found.push(capability);
        let next = capability.next;
        if next < 0x100
            || !next.is_multiple_of(4)
            || next > LAST_CONFIG_OFFSET
            || found.iter().any(|seen| seen.at == next)
        {
            break;
        }
        at = next;
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex, PoisonError};

    /// Every function of `IntelOOBMSM` of release 0.2.11, and whether it
    /// writes (`IntelOOBMSM.p`, lines 165, 184 and 206): none does.
    const MODULE_FUNCTIONS: [(&str, bool); 3] = [
        ("ioctl_pci_config_read_dword", false),
        ("ioctl_read_dword", false),
        ("ioctl_identity", false),
    ];

    /// Every call there is, by name, input and output - exhaustive by the
    /// match - and each a function of the module that does not write.
    #[test]
    fn every_call_is_a_read_of_the_module() {
        for call in [
            Call::ConfigDword(0x100),
            Call::BarDword(0x40),
            Call::Identity,
        ] {
            match call {
                Call::ConfigDword(offset) => {
                    assert_eq!(call.function(), "ioctl_pci_config_read_dword");
                    assert_eq!(call.input(), [u64::from(offset)]);
                    assert_eq!(call.cells(), 1);
                }
                Call::BarDword(offset) => {
                    assert_eq!(call.function(), "ioctl_read_dword");
                    assert_eq!(call.input(), [u64::from(offset)]);
                    assert_eq!(call.cells(), 1);
                }
                Call::Identity => {
                    assert_eq!(call.function(), "ioctl_identity");
                    assert_eq!(call.input(), [] as [u64; 0]);
                    assert_eq!(call.cells(), 4);
                }
            }
            let known = MODULE_FUNCTIONS
                .iter()
                .find(|(name, _)| *name == call.function());
            assert_eq!(known.map(|(_, writes)| *writes), Some(false), "{call:?}");
        }
        assert!(MODULE_FUNCTIONS.iter().all(|(_, writes)| !writes));
    }

    #[test]
    fn offsets_are_held_to_what_the_module_reads() {
        assert!(config_allowed(0).is_ok());
        assert!(config_allowed(0xFFC).is_ok());
        assert!(config_allowed(0x1000).is_err());
        assert!(config_allowed(0x102).is_err());
        assert!(bar_allowed(0x1_0000, 0xFFFC).is_ok());
        assert!(bar_allowed(0x1_0000, 0x1_0000).is_err());
        assert!(bar_allowed(0x1_0000, 0x2).is_err());
        assert!(bar_allowed(0, 0).is_err());
    }

    #[test]
    fn the_identity_is_unpacked_from_its_four_cells() {
        let identity = Identity::from_cells(&[0x7D0D_8086, 0x0000_0A00, 0x5_0300_0000, 0x1_0000]);
        assert_eq!(
            identity,
            Some(Identity {
                vendor: 0x8086,
                device: 0x7D0D,
                place: (0, 0x0A, 0),
                bar: 0x5_0300_0000,
                mapped: 0x1_0000,
            })
        );
        assert_eq!(Identity::from_cells(&[1, 2, 3]), None);
    }

    /// A chain of three, a loop and an empty space: each ends where the
    /// specification says it does.
    #[test]
    fn the_chain_is_followed_and_ends() {
        let space = |words: Vec<(u16, u32)>| {
            move |at: u16| {
                Ok(words
                    .iter()
                    .find(|(offset, _)| *offset == at)
                    .map_or(0, |(_, word)| *word))
            }
        };
        let chain = capabilities(space(vec![
            (0x100, 0x1101_000B),
            (0x110, 0x1201_000B),
            (0x120, 0x0001_0023),
        ]))
        .unwrap();
        assert_eq!(
            chain
                .iter()
                .map(|c| (c.at, c.id, c.next))
                .collect::<Vec<_>>(),
            [
                (0x100, 0x000B, 0x110),
                (0x110, 0x000B, 0x120),
                (0x120, 0x0023, 0)
            ]
        );
        assert_eq!(chain[0].version, 1);
        let looped = capabilities(space(vec![(0x100, 0x1101_000B), (0x110, 0x1001_000B)])).unwrap();
        assert_eq!(looped.len(), 2);
        assert_eq!(capabilities(space(vec![])).unwrap(), [] as [Capability; 0]);
        assert_eq!(
            capabilities(|_| Ok(u32::MAX)).unwrap(),
            [] as [Capability; 0]
        );
    }

    #[test]
    fn the_named_words_are_aligned_and_in_order() {
        for pair in NAMED.windows(2) {
            assert!(pair[0].0 < pair[1].0, "{pair:?}");
        }
        assert!(
            NAMED
                .iter()
                .all(|(at, _)| at % 4 == 0 && *at <= LAST_CONFIG_OFFSET)
        );
        assert_eq!(named(0x108), Some("TELEM_VSEC_1"));
        assert_eq!(named(0x130), None);
    }

    #[test]
    fn a_vendor_header_is_cut_as_the_specification_has_it() {
        assert_eq!(
            VendorHeader::decode(0x0101_0002),
            VendorHeader {
                id: 2,
                revision: 1,
                length: 0x010
            }
        );
    }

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

    /// The notebook's device, answering from the built image, writing down
    /// every call by its function.
    struct Made {
        image: image::Image,
        log: Log,
    }

    impl Calls for Made {
        fn call(&self, call: Call) -> Result<Vec<u64>, HwError> {
            self.log.write(call.function().to_owned());
            Ok(match call {
                Call::Identity => vec![0x7D0D_8086, 0x0000_0A00, 0x3FF_BFFC_0000, 0x1_0000],
                Call::ConfigDword(at) => vec![u64::from(self.image.config(at))],
                Call::BarDword(at) => vec![u64::from(self.image.bar(at)?)],
            })
        }
    }

    struct MadeLock {
        log: Log,
        refuse: bool,
    }

    struct MadeHeld(Log);

    impl Drop for MadeHeld {
        fn drop(&mut self) {
            self.0.write("unlock".to_owned());
        }
    }

    impl Lock for MadeLock {
        fn take(&self, _patience: Duration) -> Result<Held, HwError> {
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

    fn device(refuse: bool) -> (Result<Device, TelemetryError>, Log) {
        let log = Log::default();
        let device = Device::with(
            Box::new(Made {
                image: image::notebook(),
                log: log.clone(),
            }),
            Box::new(MadeLock {
                log: log.clone(),
                refuse,
            }),
            ModuleSource::Embedded,
        );
        (device, log)
    }

    /// The identity and the discovery are each made under one hold of the
    /// lock - every configuration read and every read of the table inside
    /// it -, and a read of BAR0 afterwards takes none.
    #[test]
    fn the_start_is_under_the_lock_and_a_pass_is_not() {
        let (device, log) = device(false);
        let device = device.expect("opened");
        assert_eq!(device.identity().mapped, 0x1_0000);
        let found = device.discover().expect("discovered");
        assert_eq!(found.found().len(), 1);
        let lines = log.lines();
        assert_eq!(lines[..3], ["lock", "ioctl_identity", "unlock"]);
        assert_eq!(lines[3], "lock");
        assert_eq!(lines.last().map(String::as_str), Some("unlock"));
        let inside = &lines[4..lines.len() - 1];
        assert!(
            inside.iter().all(|line| line.starts_with("ioctl_")),
            "{inside:?}"
        );
        // The chain of three, the telemetry DVSEC's three words past its
        // header, the table's four entries of three words.
        assert_eq!(
            inside
                .iter()
                .filter(|line| *line == "ioctl_pci_config_read_dword")
                .count(),
            6
        );
        assert_eq!(
            inside
                .iter()
                .filter(|line| *line == "ioctl_read_dword")
                .count(),
            12
        );
        let before = log.lines().len();
        device.bar(0x6008).expect("a word");
        assert_eq!(log.lines()[before..], ["ioctl_read_dword"]);
        assert!(device.bar(0x1_0000).is_err());
        assert_eq!(log.lines().len(), before + 1, "refused before the module");
    }

    /// Without the lock nothing is called.
    #[test]
    fn without_the_lock_nothing_is_called() {
        let (device, log) = device(true);
        assert!(matches!(device, Err(TelemetryError::Lock(_))));
        assert_eq!(log.lines(), ["lock refused"]);
    }
}
