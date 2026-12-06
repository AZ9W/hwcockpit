// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor, commit 2236d44b1182882a21c51419dc33dfdd97d47d43
//          LibreHardwareMonitorLib/Hardware/Motherboard/Lpc/LpcIO.cs
//          LibreHardwareMonitorLib/Hardware/Motherboard/Lpc/LpcPort.cs
//          LibreHardwareMonitorLib/Hardware/Motherboard/Lpc/Chip.cs
//          LibreHardwareMonitorLib/PawnIo/LpcIO.cs
//
//! Detection of Super I/O chips on the LPC bus.
//!
//! The chip is reached through a stateful pair of ports: one write selects a
//! register, the next read returns its value. Everything here therefore runs
//! under the system wide bus lock ([`crate::motherboard::bus_lock`]).
//!
//! # What this does to the hardware
//!
//! Detection is not purely read-only, and pretending otherwise would be
//! dishonest: to read the chip id the chip must be put into configuration mode,
//! which is a write to the index port. Per slot, with the Winbond sequence:
//!
//! 1. `0x87` twice on the index port - enter configuration mode
//! 2. `0x0B` into register `0x07` - select the hardware monitor logical device,
//!    so its base address can be read
//! 3. `0xAA` on the index port - leave configuration mode
//!
//! And, when that found nothing, with the ITE sequence:
//!
//! 1. `0x87`, `0x01`, `0x55`, then `0x55` or `0xAA` depending on the slot
//! 2. `0x04` into register `0x07` - select the environment controller
//! 3. `0x02` into register `0x02` - leave configuration mode, skipped on the
//!    second slot because leaving is what breaks an IT8792E there
//!
//! # Rule 2: what counts as reading (ADR-0087)
//!
//! Rule 2 of AGENTS.md forbids writing to an unknown chip. ADR-0087 (decided
//! 2026-10-03) says what "writing" means there: a write to a register that
//! controls what the chip does - a fan mode, a duty, a threshold, enabling a
//! device, a base address. An access that only chooses which register is read
//! next, and leaves no state behind that changes how the chip behaves, counts
//! as reading: the entry and exit sequences above, the logical device
//! selection, and the index, bank and address registers of the hardware
//! monitor ([`crate::motherboard::hwm`]).
//!
//! Three kinds of answer, and they are treated differently:
//!
//! - **A chip that named itself** - an id in the tables - is selected, its
//!   base address read, its sensors read. Whether it is ever written is the
//!   verification gate's (ADR-0014, [`may_write`]).
//! - **A revision of a known chip** - an id that matches a known one only
//!   under the family mask - is read like its relative: logical device
//!   selection, base address, sensors. It is **never** written: its
//!   verification is the lowest there is, so the gate refuses it whatever its
//!   relative may do. LibreHardwareMonitor does the same reading for a chip
//!   it recognised (`LpcIO.cs:466-475`, `FindBars` and `Select` before the
//!   base address).
//! - **Anything else** is reported with its configuration space and left
//!   alone: no logical device selection, no base address, nothing after the
//!   exit sequence (LHM `LpcIO.cs:457-462` reports and exits the same way).
//!
//! The module doc used to say that only chips that named themselves were
//! addressed any further; the family path did more than that, and it is what
//! ADR-0087 decided to allow.
//!
//! # What this does not do yet
//!
//! Two of the three entry sequences are implemented: Winbond/Nuvoton/Fintek
//! and ITE. SMSC uses a third one and is still missing
//! (`DetectWinbondFintek`, `DetectIT87`, `DetectSmsc` in LHM `LpcIO.cs`). A
//! chip of that family therefore never enters configuration mode here, and
//! whatever its id registers return is meaningless. [`ChipModel`] says so
//! instead of presenting the value as a chip.
//!
//! Each family has its own id table, and a probe looks only in its own. A
//! value read from a chip that ignored this module's sequence can coincide with
//! a valid id of the other family, and attributing it would be a claim that
//! cannot be backed.
//!
//! No sensor register, no fan register and no chip configuration is written.
//! Two writes that LibreHardwareMonitor performs are deliberately **not** done
//! here, because they change the state of the chip and are only needed once
//! sensors are actually read: enabling the logical device (register `0x30`) and
//! clearing the I/O space lock (register `0x28`, bit 4).

use std::time::Duration;

use crate::modules::{self, ModuleSource};
use crate::motherboard::bus_lock::{BusLock, Wait};
use crate::motherboard::hwm::{AccessScheme, HardwareMonitor, PortAccess, RegisterDump};
use crate::motherboard::takeover::{self, SavedState, Watch, Watched};
use crate::pawnio::{Executor, Library};
use crate::{ChipInfo, ConfigDump, Detected, HwError};

/// Index ports of the two possible chip slots.
///
/// LHM `LpcIO.cs:801-803`.
const INDEX_PORTS: [(u64, u16); 2] = [(0, 0x2E), (1, 0x4E)];

/// Value written twice to the index port to enter configuration mode.
///
/// LHM `LpcPort.cs:66-70`.
const ENTER_CONFIG: u64 = 0x87;

/// Value written to the index port to leave configuration mode.
///
/// LHM `LpcPort.cs:72-75`. An exit sequence can also write `0x02` into
/// register `0x02`; this module follows LHM and writes `0xAA` alone.
const EXIT_CONFIG: u64 = 0xAA;

/// Register holding the chip id.
///
/// Read as a word together with the revision in register `0x21`: LHM
/// `LpcIO.cs:782-783` and `LpcIO.cs:608`.
const CHIP_ID_REGISTER: u64 = 0x20;

/// Register that selects the logical device.
///
/// LHM `LpcPort.cs:61-64`.
const LOGICAL_DEVICE_REGISTER: u64 = 0x07;

/// Index port of the second slot.
///
/// Named because the ITE probe treats it differently: LHM neither enters a
/// chip there that already answers, nor leaves configuration mode again
/// (`LpcIO.cs:606-613`, `LpcPort.cs` `IT87Exit`).
const SECOND_INDEX_PORT: u16 = 0x4E;

/// What an empty slot reads as.
const EMPTY_SLOT_ID: u16 = 0xFFFF;

/// Values written to the index port to enter ITE configuration mode.
///
/// The fourth byte depends on the slot: `0x55` on `0x2E`, `0xAA` on `0x4E`.
/// LHM `LpcPort.cs` (`IT87Enter`).
const ENTER_CONFIG_ITE: [u64; 3] = [0x87, 0x01, 0x55];

/// Register that ends ITE configuration mode when `0x02` is written to it.
///
/// LHM `LpcPort.cs` (`IT87Exit`).
const ITE_CONFIG_CONTROL_REGISTER: u64 = 0x02;

/// Id of the one ITE chip that fails the read back check.
///
/// LHM `IT87XX.cs:562-564`.
const IT8688E_ID: u16 = 0x8688;

/// Register holding the base address of the hardware monitor block.
///
/// LHM `LpcIO.cs:471`.
const BASE_ADDRESS_REGISTER: u64 = 0x60;

/// A chip known by id, together with how it is reached.
///
/// The values come from LibreHardwareMonitor's detection switch
/// (`LpcIO.cs:100-460` for the Winbond sequence, `LpcIO.cs:613-641` for ITE) and
/// **not** from its `Chip` enum. The two disagree: `Chip.W83627HF` is `0x5200`,
/// while that chip answers `0x5217`, `0x523A` or `0x5241`. What matters here is
/// what a chip actually reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownChip {
    /// Raw identifier, registers `0x20` and `0x21` read as one word.
    pub id: u16,
    /// Which bits of a response have to match.
    ///
    /// `0xFFFF` for an exact id. Some Winbond chips are recognised by the upper
    /// nibble of the revision only, which LHM writes as `switch (revision &
    /// 0xF0)`; those carry `0xFFF0`.
    pub mask: u16,
    /// Human readable designation.
    pub name: &'static str,
    /// Logical device number of the hardware monitor block on this chip.
    ///
    /// Not a constant across vendors: Nuvoton and Winbond use `0x0B`, Fintek
    /// `0x04`, and the F71858 `0x02`. Selecting the wrong one yields a base
    /// address that belongs to something else entirely.
    pub logical_device: u64,
    /// How this chip's hardware monitor registers are addressed.
    ///
    /// `None` for chips HardwareCockpit recognises but cannot read yet. Naming such a
    /// chip is still worth more than reporting an unattributable number. The
    /// Winbond W836xx are banked as the Nuvoton chips are, and read since
    /// 2026-10-18 (`crate::motherboard::winbond`).
    pub access: Option<AccessScheme>,
}

/// Chips that answer the Winbond, Nuvoton and Fintek entry sequence.
const WINBOND_CHIPS: &[KnownChip] = &[
    KnownChip {
        id: 0x0507,
        mask: 0xFFFF,
        name: "Fintek F71858",
        logical_device: 0x02,
        access: Some(AccessScheme::Flat),
    },
    KnownChip {
        id: 0x0541,
        mask: 0xFFFF,
        name: "Fintek F71882",
        logical_device: 0x04,
        access: Some(AccessScheme::Flat),
    },
    KnownChip {
        id: 0x0601,
        mask: 0xFFFF,
        name: "Fintek F71862",
        logical_device: 0x04,
        access: Some(AccessScheme::Flat),
    },
    KnownChip {
        id: 0x0723,
        mask: 0xFFFF,
        name: "Fintek F71889F",
        logical_device: 0x04,
        access: Some(AccessScheme::Flat),
    },
    KnownChip {
        id: 0x0814,
        mask: 0xFFFF,
        name: "Fintek F71869",
        logical_device: 0x04,
        access: Some(AccessScheme::Flat),
    },
    KnownChip {
        id: 0x0901,
        mask: 0xFFFF,
        name: "Fintek F71808E",
        logical_device: 0x04,
        access: Some(AccessScheme::Flat),
    },
    KnownChip {
        id: 0x0909,
        mask: 0xFFFF,
        name: "Fintek F71889ED",
        logical_device: 0x04,
        access: Some(AccessScheme::Flat),
    },
    KnownChip {
        id: 0x1005,
        mask: 0xFFFF,
        name: "Fintek F71889AD",
        logical_device: 0x04,
        access: Some(AccessScheme::Flat),
    },
    KnownChip {
        id: 0x1007,
        mask: 0xFFFF,
        name: "Fintek F71869A/F71811",
        logical_device: 0x04,
        access: Some(AccessScheme::Flat),
    },
    KnownChip {
        id: 0x1106,
        mask: 0xFFFF,
        name: "Fintek F71878AD",
        logical_device: 0x04,
        access: Some(AccessScheme::Flat),
    },
    KnownChip {
        id: 0x1118,
        mask: 0xFFFF,
        name: "Fintek F71811",
        logical_device: 0x04,
        access: Some(AccessScheme::Flat),
    },
    KnownChip {
        id: 0x5217,
        mask: 0xFFFF,
        name: "Winbond W83627HF",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0x523A,
        mask: 0xFFFF,
        name: "Winbond W83627HF",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0x5241,
        mask: 0xFFFF,
        name: "Winbond W83627HF",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0x8280,
        mask: 0xFFF0,
        name: "Winbond W83627THF",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0x8541,
        mask: 0xFFFF,
        name: "Winbond W83687THF",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0x8850,
        mask: 0xFFF0,
        name: "Winbond W83627EHF",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0x8860,
        mask: 0xFFF0,
        name: "Winbond W83627EHF",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0xA020,
        mask: 0xFFF0,
        name: "Winbond W83627DHG",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0xA510,
        mask: 0xFFF0,
        name: "Winbond W83667HG",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0xB070,
        mask: 0xFFF0,
        name: "Winbond W83627DHG-P",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0xB350,
        mask: 0xFFF0,
        name: "Winbond W83667HG-B",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0xB470,
        mask: 0xFFF0,
        name: "Nuvoton NCT6771F",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0xC330,
        mask: 0xFFF0,
        name: "Nuvoton NCT6776F",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0xC450,
        mask: 0xFFF0,
        name: "Nuvoton NCT6102D/NCT6104D/NCT6106D",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0xC560,
        mask: 0xFFF0,
        name: "Nuvoton NCT6779D",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0xC732,
        mask: 0xFFFF,
        name: "Nuvoton NCT6683D",
        logical_device: 0x0B,
        access: Some(AccessScheme::EcSpace),
    },
    KnownChip {
        id: 0xC803,
        mask: 0xFFFF,
        name: "Nuvoton NCT6791D",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0xC911,
        mask: 0xFFFF,
        name: "Nuvoton NCT6792D",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0xC913,
        mask: 0xFFFF,
        name: "Nuvoton NCT6792D-A",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0xD121,
        mask: 0xFFFF,
        name: "Nuvoton NCT6793D",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0xD352,
        mask: 0xFFFF,
        name: "Nuvoton NCT6795D",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0xD423,
        mask: 0xFFFF,
        name: "Nuvoton NCT6796D",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        // LHM tells a second variant of this id apart by board model;
        // without a board table this module reports the common one.
        id: 0xD42A,
        mask: 0xFFFF,
        name: "Nuvoton NCT6796D-R",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0xD42B,
        mask: 0xFFFF,
        name: "Nuvoton NCT6798D",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0xD440,
        mask: 0xFFFF,
        name: "Nuvoton NCT6686D",
        logical_device: 0x0B,
        access: Some(AccessScheme::EcSpace),
    },
    KnownChip {
        id: 0xD441,
        mask: 0xFFFF,
        name: "Nuvoton NCT6686D",
        logical_device: 0x0B,
        access: Some(AccessScheme::EcSpace),
    },
    KnownChip {
        id: 0xD451,
        mask: 0xFFFF,
        name: "Nuvoton NCT6797D",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        // LHM tells a second variant of this id apart by board model;
        // without a board table this module reports the common one.
        id: 0xD592,
        mask: 0xFFFF,
        name: "Nuvoton NCT6687D",
        logical_device: 0x0B,
        access: Some(AccessScheme::EcSpace),
    },
    KnownChip {
        // LHM tells a second variant of this id apart by board model;
        // without a board table this module reports the common one.
        id: 0xD802,
        mask: 0xFFFF,
        name: "Nuvoton NCT6799D",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
    KnownChip {
        id: 0xD806,
        mask: 0xFFFF,
        name: "Nuvoton NCT6701D",
        logical_device: 0x0B,
        access: Some(AccessScheme::Banked),
    },
];

/// Chips that answer the ITE entry sequence.
///
/// Ids from LHM `LpcIO.cs:613-641`. Common on Gigabyte and ASRock
/// boards, which is why this list is worth having in full.
const ITE_CHIPS: &[KnownChip] = &[
    KnownChip {
        id: 0x8613,
        mask: 0xFFFF,
        name: "ITE IT8613E",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8620,
        mask: 0xFFFF,
        name: "ITE IT8620E",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8625,
        mask: 0xFFFF,
        name: "ITE IT8625E",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8628,
        mask: 0xFFFF,
        name: "ITE IT8628E",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8631,
        mask: 0xFFFF,
        name: "ITE IT8631E",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8638,
        mask: 0xFFFF,
        name: "ITE IT8638E",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8655,
        mask: 0xFFFF,
        name: "ITE IT8655E",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8665,
        mask: 0xFFFF,
        name: "ITE IT8665E",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8686,
        mask: 0xFFFF,
        name: "ITE IT8686E",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8688,
        mask: 0xFFFF,
        name: "ITE IT8688E",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8689,
        mask: 0xFFFF,
        name: "ITE IT8689E",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8695,
        mask: 0xFFFF,
        name: "ITE IT87952E",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8696,
        mask: 0xFFFF,
        name: "ITE IT8696E",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8705,
        mask: 0xFFFF,
        name: "ITE IT8705F",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8712,
        mask: 0xFFFF,
        name: "ITE IT8712F",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8716,
        mask: 0xFFFF,
        name: "ITE IT8716F",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8718,
        mask: 0xFFFF,
        name: "ITE IT8718F",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8720,
        mask: 0xFFFF,
        name: "ITE IT8720F",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8721,
        mask: 0xFFFF,
        name: "ITE IT8721F",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8726,
        mask: 0xFFFF,
        name: "ITE IT8726F",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8728,
        mask: 0xFFFF,
        name: "ITE IT8728F",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8733,
        mask: 0xFFFF,
        name: "ITE IT8792E",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8771,
        mask: 0xFFFF,
        name: "ITE IT8771E",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8772,
        mask: 0xFFFF,
        name: "ITE IT8772E",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
    KnownChip {
        id: 0x8790,
        mask: 0xFFFF,
        name: "ITE IT8790E",
        logical_device: 0x04,
        access: Some(AccessScheme::IteIndexed),
    },
];

/// How far a chip has been verified, and therefore what may be done with it.
///
/// ADR-0014. A chip that has only been ported from the tables is still
/// useful - it is detected and named - but nothing about it has been
/// seen on hardware, and saying so is the "honest about the hardware"
/// guardrail applied to HardwareCockpit itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verification {
    /// The chip's own registers contradict the map they are read with
    /// (ADR-0043). The readings are still reported - somebody who knows their
    /// board spots a wrong one in a second, and that is the only way this ever
    /// gets found (F3) - but nothing here is to be believed.
    Contradicted,
    /// Ported from LibreHardwareMonitor, never seen on hardware and not
    /// checked against itself either, because this family offers nothing to
    /// check against.
    FromTables,
    /// The chip's own structure agrees with the map (ADR-0043).
    ///
    /// **Consistency, not correctness.** A map that is wrong in a consistent
    /// way passes this; what it rules out is a map that has slipped, because
    /// then the chip's own cross references stop lining up. Together with a
    /// published map of the family it is a good deal more than a guess, and a
    /// good deal less than a dump.
    SelfChecked,
    /// A register dump of a real machine of this family exists as a fixture
    /// and was held against a second source.
    ReadVerified,
    /// In addition, taking an output over and handing it back has been proven
    /// on hardware, with a measurable change in fan speed. Fans may be set.
    WriteVerified,
}

/// What writing to a chip's family rests on (ADR-0173).
///
/// Its own axis and not a step of [`Verification`], which says how far the
/// readings are to be believed: a chip whose readings are only self-checked
/// may be written unproven, and a chip whose own registers
/// contradict its map is never written whatever its family's release says -
/// a single scale would have to give up one of the two (decided on
/// 2026-10-18).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Writing {
    /// Not written: no write path is built for the family.
    Never,
    /// Written on the family's published map, proven on no machine: the window
    /// marks its outputs, and an output with a speed sensor is regulated only
    /// once it is calibrated on the machine (ADR-0173).
    Unproven,
    /// Written, and the family's write path proven on a machine (ADR-0014; for
    /// the banked Nuvoton chips, ADR-0100).
    Proven,
}

impl Writing {
    /// A language-neutral code, for the protocol.
    pub fn code(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::Unproven => "unproven",
            Self::Proven => "proven",
        }
    }
}

/// A register family: the chips that share one register map, the unit a level
/// is given to (ADR-0014).
///
/// Which family a chip belongs to is [`ChipModel::register_family`]'s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegisterFamily {
    /// The banked Nuvoton chips of one shared map
    /// (`crate::motherboard::nct::supports`).
    NuvotonBanked,
    /// The newer banked Nuvoton chips, NCT6796D to NCT6701D, whose output
    /// maps are not that group's (`crate::motherboard::nct::has_map`).
    NuvotonNewer,
    /// The Nuvoton chips behind an EC window
    /// (`crate::motherboard::nuvoton_ec::supports`).
    NuvotonEc,
    /// The ITE chips (`crate::motherboard::ite::supports`).
    Ite,
    /// The Winbond chips (`crate::motherboard::winbond::supports`).
    Winbond,
    /// The Fintek chips that have an output map
    /// (`takeover::FINTEK_STATE_KIND`).
    Fintek,
}

/// A recording a family's level rests on (ADR-0290).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recording {
    /// The file's name in `docs/03-hardware/register-dumps/`.
    pub file: &'static str,
    /// What was recorded, in the words of the compatibility list's column
    /// "Checked on".
    pub of: &'static str,
}

impl Recording {
    /// What the name of a proof run's record begins with (ADR-0290).
    pub const PROOF: &'static str = "write-proof-";

    /// Whether this is the record of a proof run and not a recording of
    /// registers.
    pub fn is_proof(&self) -> bool {
        self.file.starts_with(Self::PROOF)
    }
}

/// One row of [`LEVELS`]: a family, how far it is verified, what writing to
/// it rests on, and the recordings both rest on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level {
    /// The family.
    pub family: RegisterFamily,
    /// How far its readings are verified, before a chip's check against itself
    /// raises or lowers that on a machine (ADR-0043).
    pub verification: Verification,
    /// What writing to it rests on.
    pub writing: Writing,
    /// The recordings the two rest on.
    pub recordings: &'static [Recording],
}

/// The level of every register family, each with its evidence (ADR-0290).
///
/// The one place a level is given: [`ChipModel::verification`] and
/// [`ChipModel::writing`] read it, and the mainboard chips' table of the
/// compatibility list is generated from it ([`compatibility_table`]). A chip
/// of no family here is read from the tables at most and never written.
///
/// A level cannot be raised without its evidence. The test
/// `every_level_names_the_recordings_it_rests_on` holds every row from
/// [`Verification::ReadVerified`] up to a recording of registers that exists
/// and that a test of this crate reads, and every row at
/// [`Verification::WriteVerified`] or [`Writing::Proven`] to the record of a
/// proof run. A row below may name a recording and need not.
pub const LEVELS: [Level; 6] = [
    // Reading: proven against a register dump of a real machine, held
    // against readings recorded on the same machine (tests
    // `the_nct6779d_reads_what_the_reference_dump_read` and its neighbours
    // in `nct.rs`).
    //
    // Writing: proven on 2026-10-06 on an NCT6779D (ASUS P8Z77-I DELUXE).
    // Output 1 was taken over and driven to 255 of 255, the fan went from
    // 1089 to 2428 rpm - against 62 rpm of wobble of its own - every saved
    // byte came back, and the fan returned to 1095 rpm under the board's own
    // regulation. The run that produced the record is
    // `taking_an_output_over_moves_the_fan_and_giving_it_back_brings_it_home`.
    //
    // The unit is the family and not the model (ADR-0014, decision B2): the
    // chips grouped here share one register map. That is what makes one
    // machine enough - and it is the whole reason this project is not
    // waiting for 66 of them.
    Level {
        family: RegisterFamily::NuvotonBanked,
        verification: Verification::WriteVerified,
        writing: Writing::Proven,
        recordings: &[
            Recording {
                file: "nct6779d-asus-p8z77-i-deluxe-2026-09-25.txt",
                of: "an NCT6779D on an ASUS Z77 board, read",
            },
            Recording {
                file: "nct6791d-asus-h87m-pro-2026-09-20.txt",
                of: "an NCT6791D on an ASUS H87 board, read",
            },
            Recording {
                file: "nct6791d-asus-h87m-pro-2026-09-20-hwcockpit.txt",
                of: "an NCT6791D on an ASUS H87 board, read",
            },
            Recording {
                file: "write-proof-nct6779d-asus-p8z77-i-deluxe-2026-10-06.txt",
                of: "an NCT6779D on an ASUS Z77 board, written",
            },
        ],
    },
    // Ported from the tables, never seen on hardware: their output maps are
    // not the proven group's, so they inherit nothing from its proof.
    // Written unproven since 2026-10-19 (ADR-0173).
    Level {
        family: RegisterFamily::NuvotonNewer,
        verification: Verification::FromTables,
        writing: Writing::Unproven,
        recordings: &[],
    },
    Level {
        family: RegisterFamily::NuvotonEc,
        verification: Verification::FromTables,
        writing: Writing::Unproven,
        recordings: &[],
    },
    // The recording is read by a test
    // (`the_it8688e_reads_what_its_recorded_registers_hold` in `ite.rs`),
    // against this crate's own readings of the same registers. Nothing else
    // was recorded beside them on that machine, so the readings have no
    // second source and the level stays where it is (ADR-0290).
    Level {
        family: RegisterFamily::Ite,
        verification: Verification::FromTables,
        writing: Writing::Unproven,
        recordings: &[Recording {
            file: "it8688e-b550i-aorus-pro-ax-2026-10-21.txt",
            of: "the registers of an IT8688E on a Gigabyte B550 board, \
                 with no second source for its readings; nothing written",
        }],
    },
    Level {
        family: RegisterFamily::Winbond,
        verification: Verification::FromTables,
        writing: Writing::Unproven,
        recordings: &[],
    },
    Level {
        family: RegisterFamily::Fintek,
        verification: Verification::FromTables,
        writing: Writing::Unproven,
        recordings: &[],
    },
];

impl Level {
    /// The word of the compatibility list's column "Reading" (ADR-0290).
    pub fn reading_word(&self) -> &'static str {
        if self.verification >= Verification::ReadVerified {
            "Checked"
        } else {
            "From tables"
        }
    }

    /// The word of the compatibility list's column "Controlling" (ADR-0290).
    pub fn controlling_word(&self) -> &'static str {
        match self.writing {
            Writing::Proven => "Checked",
            Writing::Unproven => "Experimental",
            Writing::Never => "Read only",
        }
    }

    /// The names of the family's chips, in the order of the tables, each
    /// once, the maker said once per run of its chips.
    fn chips(&self) -> String {
        let mut names: Vec<&'static str> = Vec::new();
        for chip in WINBOND_CHIPS.iter().chain(ITE_CHIPS) {
            if ChipModel::Known(chip).register_family() == Some(self.family)
                && !names.contains(&chip.name)
            {
                names.push(chip.name);
            }
        }
        let mut cell = String::new();
        let mut maker = "";
        for name in names {
            let (of, model) = name.split_once(' ').unwrap_or(("", name));
            if !cell.is_empty() {
                cell.push_str(", ");
            }
            if of == maker {
                cell.push_str(model);
            } else {
                cell.push_str(name);
                maker = of;
            }
        }
        cell
    }

    /// The column "Checked on": what each recording is of, each said once.
    fn checked_on(&self) -> String {
        let mut said: Vec<&'static str> = Vec::new();
        for recording in self.recordings {
            if !said.contains(&recording.of) {
                said.push(recording.of);
            }
        }
        if said.is_empty() {
            "no board".to_owned()
        } else {
            said.join("; ")
        }
    }
}

/// The mainboard chips' table of `docs/user-guide/compatibility.md`, one row
/// per family of [`LEVELS`] (ADR-0290).
///
/// Markdown, lines ending in a line feed. Printed by the example
/// `compatibility-table`, which `scripts/generate-compatibility.ps1` writes
/// into the list between its two marker lines.
pub fn compatibility_table() -> String {
    let mut table =
        String::from("| Chip | Reading | Controlling | Checked on |\n|---|---|---|---|\n");
    for level in &LEVELS {
        for cell in [
            level.chips().as_str(),
            level.reading_word(),
            level.controlling_word(),
            level.checked_on().as_str(),
        ] {
            table.push_str("| ");
            table.push_str(cell);
            table.push(' ');
        }
        table.push_str("|\n");
    }
    table
}

impl Verification {
    /// Whether a reading of such a chip is worth believing.
    ///
    /// **Not a gate any more** (ADR-0043). Reading hangs on whether a
    /// register map is implemented at all, not on this; what this decides is
    /// how the interface marks the number. The name says "trust", not
    /// "allow", so that nobody restores the old meaning by accident.
    pub fn trustworthy(self) -> bool {
        self >= Self::SelfChecked
    }

    /// Whether HardwareCockpit may write to such a chip.
    ///
    /// Never true without a proven restoration (AGENTS.md, rule 1). The banked
    /// Nuvoton group has reached it, on a machine with fans on the mainboard
    /// headers (`ChipModel::verification`); writing a family below it is
    /// ADR-0173's ([`ChipModel::writing`]).
    pub fn may_write(self) -> bool {
        self >= Self::WriteVerified
    }

    /// Whether the chip's own registers contradict its map, which rules out
    /// writing whatever the family's release says (ADR-0173).
    pub fn contradicted(self) -> bool {
        self == Self::Contradicted
    }

    /// A language-neutral code, for the protocol.
    ///
    /// Separate from [`Verification::name`] on purpose: that one is English
    /// prose for a report a developer reads, this one is what the interface
    /// translates for whoever is looking at the number (AGENTS.md, and
    /// `docs/02-architecture/ipc.md`).
    pub fn code(self) -> &'static str {
        match self {
            Self::Contradicted => "contradicted",
            Self::FromTables => "from-tables",
            Self::SelfChecked => "self-checked",
            Self::ReadVerified => "read-verified",
            Self::WriteVerified => "write-verified",
        }
    }

    /// Short name for reports and logs.
    pub fn name(self) -> &'static str {
        match self {
            Self::Contradicted => "contradicted by the chip itself",
            Self::FromTables => "from tables, unconfirmed",
            Self::SelfChecked => "checked against the chip itself",
            Self::ReadVerified => "reading verified on hardware",
            Self::WriteVerified => "writing verified on hardware",
        }
    }
}

/// A Super I/O chip, as far as it can be named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChipModel {
    /// A chip whose id is known exactly.
    Known(&'static KnownChip),
    /// A chip that is not known, with its raw id.
    ///
    /// Unknown chips are only ever read, never written (AGENTS.md, rule 2).
    Unknown(u16),
}

impl ChipModel {
    /// Looks an id up among the chips the Winbond entry sequence reaches.
    ///
    /// Deliberately searches only that table. A probe must not attribute a
    /// value to a chip family whose entry sequence it never performed: the
    /// registers of a chip that stayed out of configuration mode can hold
    /// anything, including something that looks like a valid id of the other
    /// family.
    pub fn from_winbond_id(id: u16) -> Self {
        Self::lookup(WINBOND_CHIPS, id)
    }

    /// Looks an id up among the chips the ITE entry sequence reaches.
    pub fn from_ite_id(id: u16) -> Self {
        Self::lookup(ITE_CHIPS, id)
    }

    /// Searches one table, honouring each entry's mask.
    fn lookup(table: &'static [KnownChip], id: u16) -> Self {
        match table
            .iter()
            .find(|chip| id & chip.mask == chip.id & chip.mask)
        {
            Some(chip) => Self::Known(chip),
            None => Self::Unknown(id),
        }
    }

    /// A relative of an id the Winbond table does not hold exactly.
    ///
    /// Masks the low three bits (`0xFFF8`), which is how a revision nobody has
    /// seen yet is still found. A new revision of a known chip is then at
    /// least reported as what it is, and can be read with its relative's
    /// scheme, instead of being discarded.
    /// It does **not** make the chip writable.
    pub fn family(id: u16) -> Option<&'static KnownChip> {
        WINBOND_CHIPS
            .iter()
            .find(|chip| chip.access.is_some() && chip.id & 0xFFF8 == id & 0xFFF8)
    }

    /// How this chip's register block is addressed, when that is known.
    pub fn access(self) -> Option<AccessScheme> {
        match self {
            Self::Known(chip) => chip.access,
            Self::Unknown(_) => None,
        }
    }

    /// Which logical device holds the hardware monitor block.
    pub fn logical_device(self) -> Option<u64> {
        match self {
            Self::Known(chip) => Some(chip.logical_device),
            Self::Unknown(_) => None,
        }
    }

    /// How far this chip has been verified (ADR-0014).
    ///
    /// The unit is the register family, not the individual model: chips that
    /// share a register map inherit the level of a verified member.
    ///
    /// The family's row of [`LEVELS`] says it, with its evidence (ADR-0290).
    /// A chip of no family there is ported from the tables at most and has
    /// been seen on no hardware.
    pub fn verification(self) -> Verification {
        self.level()
            .map_or(Verification::FromTables, |level| level.verification)
    }

    /// What writing to this chip rests on (ADR-0173).
    ///
    /// The family's row of [`LEVELS`] says it: the banked Nuvoton chips
    /// proven (ADR-0100); the newer Nuvoton chips (NCT6796D to NCT6701D),
    /// whose output maps are not the proven group's, the chips behind an EC
    /// window and the ITE, Winbond and Fintek chips written unproven since
    /// 2026-10-18, the newer Nuvoton chips since 2026-10-19. A chip of no
    /// family there is not written until its write path is built. A chip
    /// whose family is released and that has no output map - the F71858 -
    /// belongs to no family and is never written (`has_takeover_map`).
    pub fn writing(self) -> Writing {
        self.level().map_or(Writing::Never, |level| level.writing)
    }

    /// The register family this chip belongs to (ADR-0014); `None` for a chip
    /// no map of this crate is written for.
    pub fn register_family(self) -> Option<RegisterFamily> {
        match self.access() {
            Some(AccessScheme::Banked) if crate::motherboard::nct::supports(self.id()) => {
                Some(RegisterFamily::NuvotonBanked)
            }
            Some(AccessScheme::Banked) if crate::motherboard::nct::has_map(self.id()) => {
                Some(RegisterFamily::NuvotonNewer)
            }
            Some(AccessScheme::Banked) if crate::motherboard::winbond::supports(self.id()) => {
                Some(RegisterFamily::Winbond)
            }
            Some(AccessScheme::IteIndexed) if crate::motherboard::ite::supports(self.id()) => {
                Some(RegisterFamily::Ite)
            }
            Some(AccessScheme::Flat)
                if takeover::state_kind(self.id()) == Some(takeover::FINTEK_STATE_KIND) =>
            {
                Some(RegisterFamily::Fintek)
            }
            Some(AccessScheme::EcSpace) if crate::motherboard::nuvoton_ec::supports(self.id()) => {
                Some(RegisterFamily::NuvotonEc)
            }
            _ => None,
        }
    }

    /// The row of [`LEVELS`] for this chip's family.
    pub fn level(self) -> Option<&'static Level> {
        let family = self.register_family()?;
        LEVELS.iter().find(|level| level.family == family)
    }

    /// The raw identifier, for the chips known exactly.
    fn id(self) -> u16 {
        match self {
            Self::Known(chip) => chip.id,
            Self::Unknown(id) => id,
        }
    }
}

impl std::fmt::Display for ChipModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Known(chip) => f.write_str(chip.name),
            Self::Unknown(id) => match Self::family(*id) {
                // Named after a relative, not after a family: the mask can
                // cover several chips, and picking one of them as the family
                // name would invent a grouping that does not exist.
                Some(relative) => {
                    write!(f, "unknown chip 0x{id:04X} (related to {})", relative.name)
                }
                // Without a matching family the value may not be a chip id at
                // all: a chip whose entry sequence this module does not perform never
                // enters configuration mode, so its registers returned
                // something arbitrary.
                None => write!(f, "no known chip recognised (registers read 0x{id:04X})"),
            },
        }
    }
}

/// What one slot answered.
///
/// Keeping these apart matters: a recognised chip, a response that cannot be
/// attributed and an empty slot are three different findings, and reporting the
/// middle one as a chip would be a claim that cannot be backed.
enum Probe {
    /// A recognised chip, at least by family.
    Chip(Box<ChipInfo>),
    /// Something answered, but it matches no known family.
    ///
    /// Carries the configuration space as it looked while this probe still
    /// had the chip in configuration mode. Reading it later would mean
    /// entering again, and the value of the bytes depends on which sequence
    /// was used to get in.
    Unrecognised {
        /// What the id registers returned.
        raw: u16,
        /// Registers `0x00` to `0xFF`.
        config: Vec<u8>,
    },
    /// Nothing there.
    Empty,
}

/// Access to the Super I/O chips through the PawnIO `LpcIO` module.
pub struct LpcIo<'lib> {
    executor: Executor<'lib>,
    module_source: ModuleSource,
    /// The slot the module serves port access for, once [`Self::arm_ports`] has
    /// set it up; `None` before that and after any other slot was selected.
    armed: std::cell::Cell<Option<u8>>,
}

impl std::fmt::Debug for LpcIo<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LpcIo")
            .field("armed", &self.armed.get())
            .finish_non_exhaustive()
    }
}

impl<'lib> LpcIo<'lib> {
    /// Opens an executor and loads the `LpcIO` module into it.
    ///
    /// Needs administrator rights; the driver grants access only to SYSTEM and
    /// Administrators.
    ///
    /// # Errors
    ///
    /// [`HwError::Hresult`] when no executor can be opened or the module will
    /// not load; what [`modules::Module::resolve`] reports when the blob
    /// cannot be had.
    pub fn open(library: &'lib Library) -> Result<Self, HwError> {
        let mut executor = library.open_executor()?;
        let (blob, module_source) = modules::LPC_IO.resolve()?;
        executor.load_module(&blob)?;

        Ok(Self {
            executor,
            module_source,
            armed: std::cell::Cell::new(None),
        })
    }

    /// Where the loaded module blob came from.
    pub fn module_source(&self) -> &ModuleSource {
        &self.module_source
    }

    /// Calls a module function and returns the requested number of values.
    fn call(&self, name: &str, input: &[u64], out_len: usize) -> Result<Vec<u64>, HwError> {
        let mut out = vec![0u64; out_len];
        let written = self.executor.execute(name, input, &mut out)?;
        out.truncate(written.min(out_len));
        Ok(out)
    }

    /// Selects which chip slot the following calls address.
    ///
    /// The module forgets the port ranges it served when a slot is selected
    /// (`LpcIO.p:136-152`, `reset`), so whatever [`Self::arm_ports`] set up is
    /// gone with it - forgotten here as well, before the call, so that a
    /// failed selection does not leave a stale answer behind.
    fn select_slot(&self, slot: u64) -> Result<(), HwError> {
        self.armed.set(None);
        self.call("ioctl_select_slot", &[slot], 0).map(|_| ())
    }

    /// Writes a byte to a port.
    fn port_write_raw(&self, port: u16, value: u64) -> Result<(), HwError> {
        self.call("ioctl_pio_outb", &[u64::from(port), value], 0)
            .map(|_| ())
    }

    /// Reads a byte from a port.
    ///
    /// The module only serves ports inside the ranges `ioctl_find_bars`
    /// recorded, which is what keeps this from being arbitrary port access.
    #[expect(
        clippy::map_err_ignore,
        reason = "an out-of-range conversion says nothing the message, which carries the value, does not"
    )]
    fn port_read_raw(&self, port: u16) -> Result<u8, HwError> {
        let out = self.call("ioctl_pio_inb", &[u64::from(port)], 1)?;
        let value = out
            .first()
            .ok_or_else(|| HwError::Access("module returned no value".into()))?;
        u8::try_from(*value)
            .map_err(|_| HwError::Implausible(format!("port value out of range: {value}")))
    }

    /// Reads one configuration register.
    #[expect(
        clippy::map_err_ignore,
        reason = "an out-of-range conversion says nothing the message, which carries the value, does not"
    )]
    fn read_register(&self, register: u64) -> Result<u8, HwError> {
        let out = self.call("ioctl_superio_inb", &[register], 1)?;
        let value = out
            .first()
            .ok_or_else(|| HwError::Access("module returned no value".into()))?;
        u8::try_from(*value)
            .map_err(|_| HwError::Implausible(format!("register value out of range: {value}")))
    }

    /// Reads the whole configuration register space of the current slot.
    ///
    /// Taken when a slot answered but could not be attributed, and only then.
    /// The point is to make a second trip to the machine unnecessary: if the
    /// chip did enter configuration mode and merely carries an id that is not
    /// known, its configuration space says what it is - vendor registers,
    /// logical device table, base addresses. If it never entered, the bytes
    /// are noise, and their shape says that too.
    ///
    /// Index writes and data reads only. Selecting a logical device needs a
    /// write to the *data* port, and that never happens here, so rule 2 holds:
    /// an unknown chip is read, not configured.
    fn read_config_space(&self) -> Result<Vec<u8>, HwError> {
        let mut bytes = Vec::with_capacity(0x100);
        for register in 0..=0xFFu64 {
            bytes.push(self.read_register(register)?);
        }
        Ok(bytes)
    }

    /// Reads two consecutive registers as one word.
    #[expect(
        clippy::map_err_ignore,
        reason = "an out-of-range conversion says nothing the message, which carries the value, does not"
    )]
    fn read_word(&self, register: u64) -> Result<u16, HwError> {
        let out = self.call("ioctl_superio_inw", &[register], 1)?;
        let value = out
            .first()
            .ok_or_else(|| HwError::Access("module returned no value".into()))?;
        u16::try_from(*value)
            .map_err(|_| HwError::Implausible(format!("word value out of range: {value}")))
    }

    /// Writes one configuration register.
    fn write_register(&self, register: u64, value: u64) -> Result<(), HwError> {
        self.call("ioctl_superio_outb", &[register, value], 0)
            .map(|_| ())
    }

    /// Detects the Super I/O chips of this machine.
    ///
    /// Holds the system wide bus lock for the whole run, as the shared mutex
    /// convention has it (`LpcIO.cs:23-28`). Leaving configuration mode is attempted even
    /// when a step fails: a chip left in configuration mode would confuse
    /// every other process that reads it.
    ///
    /// Each slot is offered to the probes in the order LHM uses
    /// (`LpcIO.cs:71-77`): Winbond/Nuvoton/Fintek first, ITE second. SMSC is
    /// still missing, so a chip of that family lands in
    /// [`Detected::unrecognised`].
    ///
    /// # Errors
    ///
    /// What [`BusLock::acquire_patiently`] gives up with, and
    /// [`HwError::Hresult`] where a call into the `LpcIO` module fails;
    /// [`HwError::Access`] or [`HwError::Implausible`] where it answers with
    /// no value or one out of range. A slot without a chip is no error.
    pub fn detect(&self) -> Result<Detected, HwError> {
        // Patiently. This runs once, at startup, and losing the lock here means
        // no LPC backend for the whole run - if another monitoring program
        // happened to be mid-update in that one moment, HardwareCockpit would
        // show no motherboard at all until somebody restarted it. Two seconds
        // of waiting at startup is not a price anybody notices.
        let lock = BusLock::acquire_patiently()?;
        let mut found = Detected::default();

        for (slot, index_port) in INDEX_PORTS {
            self.select_slot(slot)?;

            let mut chip = None;
            let mut raws = Vec::new();

            let mut configs = Vec::new();

            match self.probe_nuvoton(slot, index_port)? {
                Probe::Chip(info) => chip = Some(info),
                Probe::Unrecognised { raw, config } => {
                    raws.push(raw);
                    configs.push(ConfigDump {
                        slot: u8::try_from(slot).unwrap_or(0),
                        probe: "Winbond/Nuvoton/Fintek",
                        response: raw,
                        bytes: config,
                    });
                }
                Probe::Empty => {}
            }

            if chip.is_none() {
                match self.probe_ite(slot, index_port)? {
                    Probe::Chip(info) => chip = Some(info),
                    Probe::Unrecognised { raw, config } => {
                        raws.push(raw);
                        configs.push(ConfigDump {
                            slot: u8::try_from(slot).unwrap_or(0),
                            probe: "ITE",
                            response: raw,
                            bytes: config,
                        });
                    }
                    Probe::Empty => {}
                }
            }

            if let Some(info) = chip {
                found.chips.push(*info);
            } else {
                // Both probes read the same registers, only in different
                // modes, so they often see the same value. Reporting it
                // twice would suggest two findings where there is one.
                raws.dedup();
                found.unrecognised.append(&mut raws);
                found.config_dumps.append(&mut configs);
            }
        }

        drop(lock);
        // The NCT6687D-R answers as an NCT6687D; only the board's names in the
        // firmware tell it apart (ADR-0173). Asked here, where a chip is
        // described, so that the gate of this layer refuses it for every caller
        // and not only for the service (ADR-0207). Outside the bus lock: the
        // firmware tables need no driver.
        let board = crate::memory::firmware::read_board().ok().flatten();
        for chip in &mut found.chips {
            refuse_by_board(chip, board.as_ref());
        }
        Ok(found)
    }

    /// Makes the module serve port access for this chip again.
    ///
    /// The module answers port reads only for the ranges `ioctl_find_bars`
    /// recorded, and it records them for the currently selected slot. After
    /// detection has walked both slots that state belongs to the last one, so
    /// it is set up again here. Which entry sequence regains access depends on
    /// the family the chip belongs to.
    ///
    /// **Once per slot, not once per cycle**. The ranges live in the module instance
    /// this value owns (`LpcIO.p:31-33`, `g_register_port` and `g_bars`) and stay
    /// until a slot is selected again - the same persistence every call here already
    /// relies on between the selection and the reads that follow it. Doing it every
    /// cycle entered the chip's configuration mode every second, on ITE as well,
    /// where entering again is exactly what puts an IT8792E into the state
    /// `probe_ite` takes care to avoid. LibreHardwareMonitor sets this up only while
    /// detecting: it calls `FindBars` in `DetectWinbondFintek` and `DetectIT87` and
    /// nowhere on the read path (`LpcIO.cs:468`, `:654`). Detecting again - after a
    /// wake or a rescan - selects a slot and so sets it up afresh.
    fn arm_ports(
        &self,
        chip: &ChipInfo,
        index_port: u16,
        access: AccessScheme,
    ) -> Result<(), HwError> {
        if self.armed.get() == Some(chip.slot) {
            return Ok(());
        }
        self.select_slot(u64::from(chip.slot))?;
        let ite = access == AccessScheme::IteIndexed;
        if ite {
            self.enter_config_ite(index_port)?;
        } else {
            self.enter_config(index_port)?;
        }
        let armed = self.call("ioctl_find_bars", &[], 0);
        let exit = if ite {
            self.exit_config_ite(index_port)
        } else {
            self.exit_config(index_port)
        };
        armed?;
        exit?;
        self.armed.set(Some(chip.slot));
        Ok(())
    }

    /// Binds a register reader to a chip, with its quirks applied.
    fn monitor<'a>(
        &'a self,
        chip: &ChipInfo,
        base: u16,
        access: AccessScheme,
    ) -> HardwareMonitor<'a> {
        let monitor = HardwareMonitor::new(self, base, access);
        // The IT8688E does not return the register number it was given, so the
        // read back check would mark every byte as failed (LHM `IT87XX.cs:562`).
        if chip.id == IT8688E_ID {
            monitor.without_read_back_check()
        } else {
            monitor
        }
    }

    /// Reads every sensor of a chip whose layout is implemented.
    ///
    /// Reads only the registers the sensor layout names - a few dozen instead
    /// of the sixteen hundred a full dump costs - so this is the path the
    /// control loop can afford once per cycle.
    ///
    /// # Errors
    ///
    /// [`HwError::Unsupported`] where the chip has no sensor layout, no base
    /// address or no register layout; [`HwError::NotFound`] where its slot is
    /// not one detection walks; what [`BusLock::acquire_default`] gives up
    /// with; and [`HwError::Hresult`] where a module call fails while port
    /// access is set up. A register that does not answer is a missing reading,
    /// not an error.
    pub fn read_sensors(&self, chip: &ChipInfo) -> Result<crate::sensors::Sensors, HwError> {
        if !crate::sensors::supports(chip.layout_id) {
            return Err(HwError::Unsupported(format!(
                "no sensor layout implemented for {}",
                chip.model
            )));
        }
        let base = chip.base_address.ok_or_else(|| {
            HwError::Unsupported(
                "no base address - the hardware monitor block is unavailable".to_owned(),
            )
        })?;
        let access = layout_of(chip)?;
        let index_port = index_port_of(chip)?;

        let lock = BusLock::acquire_default()?;
        self.arm_ports(chip, index_port, access)?;
        let monitor = self.monitor(chip, base, access);
        let sensors = crate::sensors::read(chip.layout_id, &monitor).ok_or_else(|| {
            HwError::Unsupported(format!("no sensor layout implemented for {}", chip.model))
        })?;
        drop(lock);
        Ok(sensors)
    }

    /// Reads the sensors and asks the chip whether it agrees with the map they
    /// were read with (ADR-0043).
    ///
    /// Both in one register session, and that is the point of the method
    /// existing at all. The decisive checks are about registers the sensor
    /// layout never touches - the chip's own name, the bank select read
    /// back, the speeds the chip reports a second way - so they cannot be
    /// answered from a [`crate::sensors::Sensors`] alone. Reading them in a
    /// session of their own would let the two disagree about a fan that
    /// changed speed in between.
    ///
    /// # Errors
    ///
    /// As [`Self::read_sensors`].
    pub fn read_and_check(
        &self,
        chip: &ChipInfo,
    ) -> Result<(crate::sensors::Sensors, crate::sensors::SelfCheck), HwError> {
        let base = chip.base_address.ok_or_else(|| {
            HwError::Unsupported(
                "no base address - the hardware monitor block is unavailable".to_owned(),
            )
        })?;
        let access = layout_of(chip)?;
        let index_port = index_port_of(chip)?;

        let lock = BusLock::acquire_default()?;
        self.arm_ports(chip, index_port, access)?;
        let monitor = self.monitor(chip, base, access);
        let sensors = crate::sensors::read(chip.layout_id, &monitor).ok_or_else(|| {
            HwError::Unsupported(format!("no sensor layout implemented for {}", chip.model))
        })?;
        let check = crate::sensors::self_check(chip.layout_id, &monitor, &sensors);
        drop(lock);
        Ok((sensors, check))
    }

    /// Reads the raw bytes of every fan output of a chip whose output map is
    /// implemented, or `None` for one without.
    ///
    /// A handful of registers per output, for the log at its most detailed
    /// level (`crate::sensors::read_outputs`). Reads only.
    ///
    /// # Errors
    ///
    /// As [`Self::read_sensors`], except that a chip without a sensor layout
    /// is `Ok(None)`.
    pub fn read_output_registers(
        &self,
        chip: &ChipInfo,
    ) -> Result<Option<Vec<crate::sensors::OutputRegisters>>, HwError> {
        if !crate::sensors::supports(chip.layout_id) {
            return Ok(None);
        }
        let base = chip.base_address.ok_or_else(|| {
            HwError::Unsupported(
                "no base address - the hardware monitor block is unavailable".to_owned(),
            )
        })?;
        let access = layout_of(chip)?;
        let index_port = index_port_of(chip)?;

        let lock = BusLock::acquire_default()?;
        self.arm_ports(chip, index_port, access)?;
        let monitor = self.monitor(chip, base, access);
        let outputs = crate::sensors::read_outputs(chip.layout_id, &monitor);
        drop(lock);
        Ok(outputs)
    }

    /// Saves the original state of one fan output. Reads only.
    ///
    /// The bytes [`takeover::save`] reads, under the bus lock. Needs no
    /// permission to write - but a chip without a takeover map has nothing
    /// that could be saved.
    ///
    /// # Errors
    ///
    /// [`HwError::Unsupported`] where the chip has no takeover map, no base
    /// address or no register layout; [`HwError::NotFound`] where its slot is
    /// not one detection walks; what [`BusLock::acquire_patiently`] gives up
    /// with; [`HwError::Hresult`] where a module call fails while port access
    /// is set up; and [`HwError::Takeover`] with what [`takeover::save`]
    /// reports.
    pub fn save_output(&self, chip: &ChipInfo, index: usize) -> Result<SavedState, HwError> {
        if !has_takeover_map(chip) {
            return Err(no_takeover_map(chip));
        }
        Ok(self.with_monitor(chip, Wait::Patiently, |monitor| {
            takeover::save(monitor, chip.layout_id, index)
        })??)
    }

    /// Looks at a taken-over output again and says whether the saved state
    /// still describes it (ADR-0067).
    ///
    /// Reads only, so it is not behind the verification gate: finding out that
    /// the firmware has reset a chip changes nothing on it. What follows from
    /// the answer might, and that goes through [`Self::drive_output`] like
    /// everything else.
    ///
    /// # Errors
    ///
    /// As [`Self::save_output`], with [`HwError::Takeover`] carrying what
    /// [`takeover::look_again`] reports.
    pub fn look_at_output_again(
        &self,
        chip: &ChipInfo,
        saved: &SavedState,
        ours: Option<takeover::Written>,
    ) -> Result<takeover::Afterwards, HwError> {
        if !has_takeover_map(chip) {
            return Err(no_takeover_map(chip));
        }
        Ok(self.with_monitor(chip, Wait::Patiently, |monitor| {
            takeover::look_again(monitor, saved, ours)
        })??)
    }

    /// Whether a handed-back output holds again what was saved (ADR-0173):
    /// [`takeover::as_found`], under the bus lock. Reads only, so it is not
    /// behind the verification gate.
    ///
    /// # Errors
    ///
    /// As [`Self::save_output`], without an error of the takeover's own.
    pub fn output_as_found(&self, chip: &ChipInfo, saved: &SavedState) -> Result<bool, HwError> {
        if !has_takeover_map(chip) {
            return Err(no_takeover_map(chip));
        }
        Ok(self.with_monitor(chip, Wait::Patiently, |monitor| {
            takeover::as_found(monitor, saved)
        })??)
    }

    /// Takes a fan output over and drives it at `duty`, in counts of 255.
    ///
    /// The one call that changes what a fan does, and the one behind the
    /// verification gate (ADR-0014): refused unless [`may_write`] says the
    /// chip's family has been proven on hardware. `saved` is the proof that the
    /// original state exists (AGENTS.md, rule 1).
    ///
    /// What is written, and in which order, is [`takeover::apply`]: the mode
    /// first - on a Nuvoton chip only the mode field of the mode register -,
    /// then the duty (test `taking_over_sets_the_mode_before_the_duty` in
    /// `takeover.rs`). LHM writes the same two registers in the same order: it
    /// sets the whole mode register to manual and then the command
    /// (`Nct677X.cs`, `SetControl`, "set manual mode" and "set output value",
    /// lines 709-713 in LHM 0.9.6). `ours` is what this run last wrote to that
    /// output, or `None` on the first write of a takeover. The answer says what
    /// the output held before - see [`takeover::Applied`].
    ///
    /// # Errors
    ///
    /// [`HwError::NotPermitted`] where [`may_write`] refuses the chip;
    /// [`HwError::Access`] where `saved` was taken on another chip;
    /// [`HwError::Unsupported`] where the chip has no base address or no
    /// register layout; [`HwError::NotFound`] where its slot is not one
    /// detection walks; what [`BusLock::acquire_default`] gives up with;
    /// [`HwError::Hresult`] where a module call fails while port access is set
    /// up; and [`HwError::Takeover`] with what [`takeover::apply`] reports,
    /// which may come after something was written.
    pub fn drive_output(
        &self,
        chip: &ChipInfo,
        saved: &SavedState,
        index: usize,
        duty: u8,
        ours: Option<takeover::Written>,
        watch: Option<Watch<'_>>,
    ) -> Result<takeover::Applied, HwError> {
        if !may_write(chip) {
            return Err(HwError::NotPermitted(format!(
                "{} is not verified for writing (ADR-0014)",
                chip.model
            )));
        }
        saved_on(chip, saved)?;
        Ok(self.with_monitor(chip, Wait::Once, |monitor| {
            takeover::apply(&Watched::new(monitor, watch), saved, index, duty, ours)
        })??)
    }

    /// Takes several fan outputs of one chip over at their duties, under one
    /// hold of the bus lock - on a chip behind an EC window in one request
    /// (ADR-0199, [`takeover::apply_all`]). Each answer in the order asked.
    ///
    /// Behind the same gate as [`Self::drive_output`], for every output at
    /// once: the gate is the chip's. A saved state of another chip is that
    /// output's refusal and nobody else's.
    ///
    /// # Errors
    ///
    /// The whole call fails where the gate refuses or the bus lock cannot
    /// be taken; each output fails on its own otherwise.
    pub fn drive_outputs(
        &self,
        chip: &ChipInfo,
        wanted: &[takeover::Wanted<'_>],
        watch: Option<Watch<'_>>,
    ) -> Result<Vec<Result<takeover::Applied, HwError>>, HwError> {
        if !may_write(chip) {
            return Err(HwError::NotPermitted(format!(
                "{} is not verified for writing (ADR-0014)",
                chip.model
            )));
        }
        let own: Vec<(usize, takeover::Wanted<'_>)> = wanted
            .iter()
            .enumerate()
            .filter(|(_, one)| saved_on(chip, one.saved).is_ok())
            .map(|(at, &one)| (at, one))
            .collect();
        let asked: Vec<takeover::Wanted<'_>> = own.iter().map(|&(_, one)| one).collect();
        let answered = self.with_monitor(chip, Wait::Once, |monitor| {
            takeover::apply_all(&Watched::new(monitor, watch), &asked)
        })?;
        // A saved state of another chip is that output's answer; every other
        // answer comes from the chip.
        let mut answers: Vec<Result<takeover::Applied, HwError>> = wanted
            .iter()
            .map(|one| {
                saved_on(chip, one.saved).and(Err(HwError::from(
                    takeover::TakeoverError::NotSaved { index: one.index },
                )))
            })
            .collect();
        for ((at, _), answer) in own.into_iter().zip(answered) {
            // `at` is a position in `wanted`, which `answers` has one entry
            // for each of.
            if let Some(slot) = answers.get_mut(at) {
                *slot = answer.map_err(HwError::from);
            }
        }
        Ok(answers)
    }

    /// Puts several fan outputs of one chip back as they were saved, under
    /// one hold of the bus lock - on a chip behind an EC window in one
    /// request (ADR-0199, [`takeover::restore_all`]). Not behind the gate,
    /// as [`Self::restore_output`] is not. Each answer in the order asked.
    ///
    /// # Errors
    ///
    /// The whole call fails where the chip has no takeover map or the bus
    /// lock cannot be taken; each output fails on its own otherwise.
    pub fn restore_outputs(
        &self,
        chip: &ChipInfo,
        saved: &[&SavedState],
        watch: Option<Watch<'_>>,
        wait: Wait,
    ) -> Result<Vec<Result<(), HwError>>, HwError> {
        if !has_takeover_map(chip) {
            return Err(no_takeover_map(chip));
        }
        let own: Vec<(usize, &SavedState)> = saved
            .iter()
            .enumerate()
            .filter(|(_, one)| saved_on(chip, one).is_ok())
            .map(|(at, &one)| (at, one))
            .collect();
        let asked: Vec<&SavedState> = own.iter().map(|&(_, one)| one).collect();
        let answered = self.with_monitor(chip, wait, |monitor| {
            takeover::restore_all(&Watched::new(monitor, watch), &asked)
        })?;
        let mut answers: Vec<Result<(), HwError>> =
            saved.iter().map(|one| saved_on(chip, one)).collect();
        for ((at, _), answer) in own.into_iter().zip(answered) {
            // `at` is a position in `saved`, as in `answers`.
            if let Some(slot) = answers.get_mut(at) {
                *slot = answer.map_err(HwError::from);
            }
        }
        Ok(answers)
    }

    /// Puts a fan output back exactly as it was saved.
    ///
    /// Deliberately **not** behind the verification gate. Giving back never
    /// needs permission: a build that no longer trusts a family must still be
    /// able to return an output a build before it took over, or the fan stays
    /// at the last duty anybody wrote.
    ///
    /// `wait` is the caller's to choose: a clean stop waits until its deadline,
    /// the control loop and a suspend try once.
    ///
    /// # Errors
    ///
    /// [`HwError::Unsupported`] where the chip has no takeover map, no base
    /// address or no register layout; [`HwError::Access`] where `saved` was
    /// taken on another chip; [`HwError::NotFound`] where its slot is not one
    /// detection walks; what `wait` gives up with ([`Wait::take`]);
    /// [`HwError::Hresult`] where a module call fails while port access is set
    /// up; and [`HwError::Takeover`] with what [`takeover::restore`] reports.
    pub fn restore_output(
        &self,
        chip: &ChipInfo,
        saved: &SavedState,
        watch: Option<Watch<'_>>,
        wait: Wait,
    ) -> Result<(), HwError> {
        if !has_takeover_map(chip) {
            return Err(no_takeover_map(chip));
        }
        saved_on(chip, saved)?;
        Ok(self.with_monitor(chip, wait, |monitor| {
            takeover::restore(&Watched::new(monitor, watch), saved)
        })??)
    }

    /// Runs `work` against a chip's hardware monitor block, under the bus
    /// lock.
    ///
    /// `wait` decides how hard the bus lock is fought for. Patiently where
    /// losing it costs more than waiting does - saving a control's original
    /// state happens once, and without it rule 1 forbids driving that control
    /// at all. Once on the control loop's own path, where a cycle that arrives
    /// late is worse than a reading that is missing. Until a deadline for a
    /// caller that knows how long it has.
    fn with_monitor<R>(
        &self,
        chip: &ChipInfo,
        wait: Wait,
        work: impl FnOnce(&HardwareMonitor<'_>) -> R,
    ) -> Result<R, HwError> {
        let base = chip.base_address.ok_or_else(|| {
            HwError::Unsupported(
                "no base address - the hardware monitor block is unavailable".to_owned(),
            )
        })?;
        let access = layout_of(chip)?;
        let index_port = index_port_of(chip)?;

        let lock = wait.take()?;
        self.arm_ports(chip, index_port, access)?;
        let monitor = self.monitor(chip, base, access);
        let result = work(&monitor);
        drop(lock);
        Ok(result)
    }

    /// Reads the whole hardware monitor register block of one detected chip.
    ///
    /// Meant for diagnosis and for capturing fixtures: the result is a
    /// snapshot of what the chip reports, not an interpretation of it.
    ///
    /// Reads only. The address writes an indexed read needs are described in
    /// [`crate::motherboard::hwm`]; no configuration and no control register is written.
    ///
    /// # Errors
    ///
    /// [`HwError::Unsupported`] where the chip has no base address or no
    /// register layout; [`HwError::NotFound`] where its slot is not one
    /// detection walks; what [`BusLock::acquire_default`] gives up with; and
    /// [`HwError::Hresult`] where a module call fails while port access is set
    /// up or a register is read.
    pub fn dump_hardware_monitor(&self, chip: &ChipInfo) -> Result<RegisterDump, HwError> {
        let base = chip.base_address.ok_or_else(|| {
            HwError::Unsupported(
                "no base address - the hardware monitor block is unavailable".to_owned(),
            )
        })?;
        let index_port = index_port_of(chip)?;

        let access = layout_of(chip)?;
        let lock = BusLock::acquire_default()?;
        self.arm_ports(chip, index_port, access)?;
        let monitor = self.monitor(chip, base, access);

        // Read before the dump, because it says which bank the dump shows. It
        // is never written: switching banks changes chip state and belongs in a
        // write path with a saved original (AGENTS.md, rule 1).
        let note = if access == AccessScheme::IteIndexed {
            match monitor.ite_active_bank() {
                Ok(bank) => Some(format!("active bank {bank}, not changed by this run")),
                Err(error) => Some(format!("active bank could not be read: {error}")),
            }
        } else {
            None
        };

        let rows = monitor.dump_rows()?;

        drop(lock);
        Ok(RegisterDump {
            chip: chip.model.clone(),
            id: chip.id,
            layout_id: chip.layout_id,
            revision: u8::try_from(chip.id & 0xFF).unwrap_or(0),
            base_address: base,
            scheme: access,
            rows,
            note,
        })
    }

    /// Tries the Winbond, Nuvoton and Fintek entry sequence on one slot.
    fn probe_nuvoton(&self, slot: u64, index_port: u16) -> Result<Probe, HwError> {
        self.enter_config(index_port)?;
        let result = self.identify_nuvoton(slot);
        let exit = self.exit_config(index_port);
        let probe = result?;
        exit?;
        Ok(probe)
    }

    /// Reads chip id and base address after the Winbond entry sequence.
    fn identify_nuvoton(&self, slot: u64) -> Result<Probe, HwError> {
        let raw = self.read_word(CHIP_ID_REGISTER)?;

        // An empty slot reads as all zeroes or all ones.
        if raw == 0x0000 || raw == 0xFFFF {
            return Ok(Probe::Empty);
        }

        let model = ChipModel::from_winbond_id(raw);

        // Three outcomes, and they are genuinely different. An exact match
        // brings its own scheme and logical device. A family match means a
        // revision not seen before of a known chip, which can be read like
        // its relative - that is what the family mask is for. Anything
        // else carries no meaning: most likely a chip whose entry sequence was
        // never performed. Report it and stop, because reading a base address
        // would select a logical device on a chip that is not understood, which
        // rule 2 forbids.
        let (access, logical_device) = match (model.access(), model.logical_device()) {
            (access, Some(ldn)) => (access, ldn),
            _ => match ChipModel::family(raw) {
                Some(relative) => (relative.access, relative.logical_device),
                None => {
                    return Ok(Probe::Unrecognised {
                        raw,
                        config: self.read_config_space()?,
                    });
                }
            },
        };

        // A failure here says something about this one chip, not about the
        // machine: report it with the chip instead of aborting the scan.
        let base = match self.read_base_address(logical_device) {
            Ok(address) => (Some(address), None),
            Err(error) => (None, Some(error.to_string())),
        };

        Ok(Probe::Chip(Box::new(found(model, raw, slot, base, access))))
    }

    /// Tries the ITE entry sequence on one slot.
    ///
    /// LHM `LpcIO.cs:597-700`. Two quirks are carried over deliberately:
    ///
    /// - On the second slot the id is read **before** entering. An IT8792E that
    ///   is already in configuration mode reports a wrong id (`0x8883`) when it
    ///   is entered again, so a chip that already answers is left alone
    ///   (`LpcIO.cs:606-613`).
    /// - Configuration mode is not left again on the second slot, because
    ///   leaving it is what puts that chip into the broken state
    ///   (`LpcPort.cs`, `IT87Exit`).
    ///
    /// The GPIO base address LHM also reads is skipped: it is not needed to
    /// reach the sensors, and every extra register access on an unfamiliar chip
    /// is a risk without a reward.
    fn probe_ite(&self, slot: u64, index_port: u16) -> Result<Probe, HwError> {
        let mut raw = if index_port == SECOND_INDEX_PORT {
            self.read_word(CHIP_ID_REGISTER)?
        } else {
            EMPTY_SLOT_ID
        };

        if raw == EMPTY_SLOT_ID {
            self.enter_config_ite(index_port)?;
            raw = match self.read_word(CHIP_ID_REGISTER) {
                Ok(raw) => raw,
                Err(error) => {
                    // Left even when the read failed, as `detect` promises: a
                    // chip left in configuration mode confuses every other tool
                    // on the system.
                    let _ = self.exit_config_ite(index_port);
                    return Err(error);
                }
            };
        }

        if raw == 0x0000 || raw == EMPTY_SLOT_ID {
            self.exit_config_ite(index_port)?;
            return Ok(Probe::Empty);
        }

        let model = ChipModel::from_ite_id(raw);
        let (Some(logical_device), access) = (model.logical_device(), model.access()) else {
            // Read before leaving: the bytes are only meaningful while this
            // sequence still has the chip open.
            let config = self.read_config_space();
            self.exit_config_ite(index_port)?;
            return Ok(Probe::Unrecognised {
                raw,
                config: config?,
            });
        };

        let result = self.read_base_address(logical_device);
        let exit = self.exit_config_ite(index_port);
        let base = match result {
            Ok(address) => (Some(address), None),
            Err(error) => (None, Some(error.to_string())),
        };
        exit?;

        Ok(Probe::Chip(Box::new(found(model, raw, slot, base, access))))
    }

    /// Reads the base address of a logical device's register block.
    ///
    /// The value is read twice with a pause in between and only accepted when
    /// both reads agree - the chip may still be settling (LHM `LpcIO.cs:471-477`
    /// for Nuvoton, `LpcIO.cs:657-660` for ITE).
    fn read_base_address(&self, logical_device: u64) -> Result<u16, HwError> {
        // Order matters: the module refuses this call until a slot has been
        // selected, because `is_ready()` tests its register port against zero
        // (`LpcIO.p`, `ioctl_find_bars`). LHM calls it here as well, right
        // before selecting the logical device (`LpcIO.cs:468`). It widens the
        // module's port allow list to the base address registers it finds,
        // which the next step needs to read sensors.
        self.call("ioctl_find_bars", &[], 0)?;

        self.write_register(LOGICAL_DEVICE_REGISTER, logical_device)?;

        let first = self.read_word(BASE_ADDRESS_REGISTER)?;
        std::thread::sleep(Duration::from_millis(1));
        let second = self.read_word(BASE_ADDRESS_REGISTER)?;
        if first != second {
            return Err(HwError::Implausible(format!(
                "base address unstable: 0x{first:04X} then 0x{second:04X}"
            )));
        }

        // Fintek style chips report an address ending in 5; LHM masks the lower
        // three bits in that case (`LpcIO.cs:509-510`).
        let address = if first & 0x07 == 0x05 {
            first & 0xFFF8
        } else {
            first
        };

        // A zero base address is its own case, not an implausible value: the
        // logical device exists but is switched off. LHM turns it on by setting
        // bit 0 of register 0x30 (`LpcIO.cs:465-467`). HardwareCockpit deliberately
        // does not: that write
        // changes the configuration of a chip whose firmware may have disabled
        // the block on purpose - common on notebooks, where the embedded
        // controller owns the fans. It becomes an explicit, announced step once
        // sensors are read.
        if address == 0 {
            return Err(HwError::Unsupported(
                "hardware monitor block is disabled (base address 0)".to_owned(),
            ));
        }

        // LHM `LpcIO.cs:755-758` for Nuvoton and `LpcIO.cs:681` for ITE - the
        // same check in both places.
        if address < 0x100 || (address & 0xF007) != 0 {
            return Err(HwError::Implausible(format!(
                "implausible base address 0x{address:04X}"
            )));
        }
        Ok(address)
    }

    /// Puts the chip into configuration mode.
    fn enter_config(&self, index_port: u16) -> Result<(), HwError> {
        self.port_write_raw(index_port, ENTER_CONFIG)?;
        self.port_write_raw(index_port, ENTER_CONFIG)
    }

    /// Leaves configuration mode.
    fn exit_config(&self, index_port: u16) -> Result<(), HwError> {
        self.port_write_raw(index_port, EXIT_CONFIG)
    }

    /// Puts the chip into ITE configuration mode.
    fn enter_config_ite(&self, index_port: u16) -> Result<(), HwError> {
        for value in ENTER_CONFIG_ITE {
            self.port_write_raw(index_port, value)?;
        }
        let last = if index_port == SECOND_INDEX_PORT {
            0xAA
        } else {
            0x55
        };
        self.port_write_raw(index_port, last)
    }

    /// Leaves ITE configuration mode - except on the second slot.
    ///
    /// LHM skips the exit there on purpose: leaving configuration mode is
    /// what puts an IT8792E into the state where it reports a wrong id
    /// (`LpcPort.cs`, `IT87Exit`).
    fn exit_config_ite(&self, index_port: u16) -> Result<(), HwError> {
        if index_port == SECOND_INDEX_PORT {
            return Ok(());
        }
        self.write_register(ITE_CONFIG_CONTROL_REGISTER, 0x02)
    }
}

/// Whether HardwareCockpit may take a fan output of this chip over (ADR-0014).
///
/// Asked of the verification table, not of `chip.writable`: a [`ChipInfo`] is
/// plain data that anybody can build, and the permission to write has to come
/// from the one place that decides it. Only chips with a takeover map qualify
/// at all (`has_takeover_map`: the Nuvoton, Winbond, ITE and Fintek chips,
/// and those behind an EC window, whose maps are ported - written unproven
/// until a machine proves them, ADR-0173), and none whose registers
/// contradict their map.
pub fn may_write(chip: &ChipInfo) -> bool {
    let model = if chip.access == Some(AccessScheme::IteIndexed) {
        ChipModel::from_ite_id(chip.id)
    } else {
        ChipModel::from_winbond_id(chip.id)
    };
    // The chip's own `writing` can only take the permission away - an
    // NCT6687D-R told apart by its board (ADR-0207) - never give it: a
    // `ChipInfo` that says `Unproven` for a chip the table says `Never`
    // for is still refused by the line before.
    has_takeover_map(chip)
        && model.writing() != Writing::Never
        && chip.writing != Writing::Never
        && !chip.verification.contradicted()
}

/// Takes the permission to write from a chip its board says is one of a kind
/// this build does not write: the NCT6687D-R of some MSI boards, which answers
/// as an NCT6687D and has a map of its own in the template
/// (`board::is_nct6687d_r`, ADR-0173, ADR-0207).
///
/// And from a chip that answers as an NCT6687D on a board whose maker or
/// product the firmware does not name, or whose tables could not be read:
/// the template tells the two apart by those two strings alone (`LpcIO.cs`,
/// lines 411-425) and takes the chip for an NCT6687D where they say nothing.
/// Here that is not enough to write by - without them nothing says which of
/// the two maps the chip has, and it is read only (decided on 2026-11-28).
fn refuse_by_board(chip: &mut ChipInfo, board: Option<&crate::memory::firmware::Board>) {
    let named = |name: fn(&crate::memory::firmware::Board) -> &Option<String>| {
        board
            .and_then(|board| name(board).as_deref())
            .map(str::trim)
            .filter(|text| !text.is_empty())
    };
    let maker = named(|board| &board.maker);
    let product = named(|board| &board.product);
    let unnamed = chip.layout_id == NCT6687D && (maker.is_none() || product.is_none());
    if unnamed || crate::motherboard::board::is_nct6687d_r(chip.layout_id, maker, product) {
        chip.writing = Writing::Never;
        chip.writable = false;
    }
}

/// The ID an NCT6687D answers with, and the NCT6687D-R of some MSI boards
/// with it (`LpcIO.cs`, lines 409-425).
const NCT6687D: u16 = 0xD592;

/// What a probe reports about a chip it could attribute - exactly, or by
/// family.
///
/// One place for both families of entry sequence, so that whether a chip may
/// be written is decided the same way however it was found: by its own
/// verification, which a chip known only by its family never passes
/// (ADR-0087).
fn found(
    model: ChipModel,
    raw: u16,
    slot: u64,
    (base_address, problem): (Option<u16>, Option<String>),
    access: Option<AccessScheme>,
) -> ChipInfo {
    ChipInfo {
        model: model.to_string(),
        id: raw,
        layout_id: model.id(),
        slot: u8::try_from(slot).unwrap_or(0),
        base_address,
        access,
        verification: model.verification(),
        writing: model.writing(),
        writable: model.writing() != Writing::Never,
        problem,
    }
}

/// Whether a chip has the register map a takeover works with.
fn has_takeover_map(chip: &ChipInfo) -> bool {
    match chip.access {
        // Each family through its own door, and the Winbond chips only where
        // their family writes them (`winbond::output_map`).
        Some(AccessScheme::Banked) => {
            crate::motherboard::nct::has_map(chip.layout_id)
                || (crate::motherboard::winbond::supports(chip.layout_id)
                    && takeover::state_kind(chip.layout_id).is_some())
        }
        Some(AccessScheme::IteIndexed) => crate::motherboard::ite::supports(chip.layout_id),
        Some(AccessScheme::Flat) => {
            crate::motherboard::fintek::supports(chip.layout_id)
                && takeover::state_kind(chip.layout_id).is_some()
        }
        Some(AccessScheme::EcSpace) => crate::motherboard::nuvoton_ec::supports(chip.layout_id),
        _ => false,
    }
}

/// The refusal for a chip without one.
fn no_takeover_map(chip: &ChipInfo) -> HwError {
    HwError::Unsupported(format!("no takeover map for {}", chip.model))
}

/// Refuses a state saved on another chip than this one.
///
/// The map a state's registers are written by is chosen by the chip it was
/// saved on, the access scheme by the chip it is given to; with two chips on a
/// board a mix-up anywhere above would write the one's registers through the
/// other's scheme.
fn saved_on(chip: &ChipInfo, saved: &SavedState) -> Result<(), HwError> {
    if saved.chip() == chip.layout_id {
        Ok(())
    } else {
        Err(HwError::Access(format!(
            "the state of output {} was saved on chip 0x{:04X}, not on {} (0x{:04X})",
            saved.index(),
            saved.chip(),
            chip.model,
            chip.layout_id
        )))
    }
}

/// The register layout of a chip, or a message saying there is none.
fn layout_of(chip: &ChipInfo) -> Result<AccessScheme, HwError> {
    chip.access.ok_or_else(|| {
        HwError::Unsupported(format!(
            "no register layout implemented for {} - detection only",
            chip.model
        ))
    })
}

/// The index port belonging to a chip's slot.
fn index_port_of(chip: &ChipInfo) -> Result<u16, HwError> {
    INDEX_PORTS
        .iter()
        .find(|(slot, _)| *slot == u64::from(chip.slot))
        .map(|(_, port)| *port)
        .ok_or_else(|| HwError::NotFound(format!("unknown chip slot {}", chip.slot)))
}

/// Lets [`crate::motherboard::hwm`] address the chip without knowing about PawnIO.
impl PortAccess for LpcIo<'_> {
    fn port_read(&self, port: u16) -> Result<u8, HwError> {
        self.port_read_raw(port)
    }

    fn port_write(&self, port: u16, value: u8) -> Result<(), HwError> {
        self.port_write_raw(port, u64::from(value))
    }
}

/// The identifier a register layout is chosen by, for what a Winbond,
/// Nuvoton or Fintek chip answered.
///
/// Two numbers that look alike and are not: a chip answers `0xC562` where
/// its table entry is `0xC560`, because that entry carries a mask. Whatever
/// picks a register map must ask with the **entry**; whatever reports what
/// the chip said must use the **answer**.
///
/// The resolution has a name because confusing the two cost this project
/// eight call sites in a single day - and because a name is something a
/// reader can look up, where `chip.id` and `chip.layout_id` are two fields
/// that differ by one word.
#[must_use]
pub fn winbond_layout_id(answer: u16) -> u16 {
    ChipModel::from_winbond_id(answer).id()
}

#[cfg(test)]
mod tests {
    use super::*;

    /* ---------------------------------------------------------------------
    The first write release, stage 1 (docs/03-hardware/first-write-enable.md)

    These two exist here and not as an example, and they are the only place
    in the crate that writes a fan register outside the service. Both
    reasons are ADR-0100's:

    * An example is its own crate and sees only what is public. The way to
      real registers is `LpcIo::with_monitor`, which is private, and
      `HardwareMonitor`, which is `pub(crate)` - that pair *is* the gate
      ADR-0014 describes, and it is not going to be opened for a test. A
      test module is a child of this module and sees both without anything
      being widened.
    * `#[cfg(test)]` keeps this out of every build, including
      `cargo build --all-features`. What it does not keep it out of is every
      *run*: `cargo test --workspace --all-features` is a command somebody
      types. So the run asks for an output by name, and there is no default.
    --------------------------------------------------------------------- */

    /// Which output a hardware run may touch, out of the environment.
    ///
    /// `None` - and the test does nothing - unless
    /// `HWCOCKPIT_HW_TEST_OUTPUT` holds an index. Deliberately without a
    /// default: which index hangs off which header, and what is plugged into
    /// it, is not something a constant in this file can know, and guessing it
    /// would move a fan somebody did not offer.
    #[cfg(all(windows, feature = "hw-tests"))]
    fn output_under_test() -> Option<usize> {
        let asked = std::env::var("HWCOCKPIT_HW_TEST_OUTPUT").ok()?;
        match asked.trim().parse::<usize>() {
            Ok(index) => Some(index),
            Err(problem) => {
                // Said rather than swallowed: a typo here means the run that
                // somebody prepared a machine for quietly did nothing.
                panic!("HWCOCKPIT_HW_TEST_OUTPUT is not an index: {asked:?} ({problem})");
            }
        }
    }

    /// Stage 1: save an output's original state and give it straight back.
    ///
    /// **This writes.** It writes the bytes that are already in those
    /// registers, so no fan changes speed and there is nothing to put back
    /// afterwards - but it is a write, through the same path a takeover uses,
    /// and it is the first one this project has ever done on hardware.
    ///
    /// What it proves: that `save` reads the registers a takeover must save,
    /// that `restore` writes them back in the order ADR-0014 decided (duty
    /// before mode), and that the read-back agrees. What it cannot prove is
    /// that HardwareCockpit can move a fan - that is stage 2.
    ///
    /// **The one thing that could still go wrong**, and it is worth naming
    /// rather than calling this harmless: the values written are certainly
    /// right, because they are what was just read; the *addresses* are only as
    /// right as `nct::state_registers`. A wrong address would put a correct
    /// byte somewhere it does not belong. That is what `Afterwards::Untouched`
    /// at the end is for, and it is why this stage exists at all instead of
    /// going straight to driving a fan.
    ///
    /// No guard around the restore here, unlike stage 2: nothing is written
    /// that differs from what stands there, so a panic at any point leaves the
    /// output exactly as it was found. The guard arrives with the duty.
    #[test]
    #[cfg(all(windows, feature = "hw-tests"))]
    #[expect(
        clippy::print_stdout,
        reason = "a hardware run is watched by a person, and what it printed is the record of it"
    )]
    fn saving_an_output_and_giving_it_straight_back_leaves_it_as_it_was() {
        let Some(index) = output_under_test() else {
            return;
        };

        let library = Library::load().expect("PawnIO must be installed");
        let lpc = LpcIo::open(&library).expect("the LPC module must load (administrator rights)");
        let detected = lpc.detect().expect("detection must work");

        let chip = detected
            .chips
            .iter()
            .find(|chip| has_takeover_map(chip) && chip.base_address.is_some())
            .expect("a chip with a takeover map and a monitor block");
        println!("chip:   {} (layout 0x{:04X})", chip.model, chip.layout_id);
        println!("output: {index}");

        let saved = lpc
            .save_output(chip, index)
            .expect("the original state must be readable before anything is written");
        for (address, byte) in saved.registers() {
            println!("saved:  0x{address:04X} = 0x{byte:02X}");
        }

        // The write. The same bytes, to the same addresses, in the order a
        // hand-back uses.
        lpc.restore_output(chip, &saved, None, Wait::Patiently)
            .expect("giving it back must work - this is the path rule 1 rests on");

        // And the read-back, which is the whole point of the stage.
        let afterwards = lpc
            .look_at_output_again(chip, &saved, None)
            .expect("looking again must work");
        assert_eq!(
            afterwards,
            takeover::Afterwards::Untouched,
            "after saving and giving back, every register must hold the saved byte"
        );
        println!("after:  untouched - every saved byte is back where it was");
    }

    /// Which output a **driving** run may take over, out of the environment.
    ///
    /// A key of its own and not stage 1's, although both name an output. Stage
    /// 1 writes the bytes that are already there; this one moves a fan.
    /// Somebody who set the stage 1 variable and then ran the whole suite
    /// would otherwise find a fan at full speed and no idea why - and the
    /// whole reason these runs ask for a name is that nothing about them
    /// should happen by accident.
    #[cfg(all(windows, feature = "hw-tests"))]
    fn output_to_drive() -> Option<usize> {
        let asked = std::env::var("HWCOCKPIT_HW_TEST_DRIVE").ok()?;
        match asked.trim().parse::<usize>() {
            Ok(index) => Some(index),
            Err(problem) => {
                panic!("HWCOCKPIT_HW_TEST_DRIVE is not an index: {asked:?} ({problem})")
            }
        }
    }

    /// Gives the output back when it goes out of scope, however it goes.
    ///
    /// ADR-0100 asks for this, and it is not tidiness. A failed assertion is a
    /// panic, and a run that hands back only on the happy path is exactly the
    /// write path without `restore()` that rule 1 of `AGENTS.md` forbids -
    /// inside the one test meant to show that rule 1 holds. It weighs more
    /// here than it would on a desk: the machine this runs on is unattended.
    #[cfg(all(windows, feature = "hw-tests"))]
    struct GivesBack<'a> {
        /// The way to the chip.
        lpc: &'a LpcIo<'a>,
        /// The chip itself.
        chip: &'a ChipInfo,
        /// What the output held before anybody wrote to it.
        saved: &'a SavedState,
        /// Whether the run has already handed it back itself.
        given: bool,
    }

    #[cfg(all(windows, feature = "hw-tests"))]
    impl GivesBack<'_> {
        /// The ordinary hand-back, whose answer the run checks.
        fn give(&mut self) -> Result<(), HwError> {
            let done = self
                .lpc
                .restore_output(self.chip, self.saved, None, Wait::Patiently);
            self.given = done.is_ok();
            done
        }
    }

    #[cfg(all(windows, feature = "hw-tests"))]
    #[expect(
        clippy::print_stdout,
        reason = "what the guard did is the most important line of the record"
    )]
    impl Drop for GivesBack<'_> {
        fn drop(&mut self) {
            if self.given {
                return;
            }
            println!("guard:  the run did not hand it back - doing it here");
            match self
                .lpc
                .restore_output(self.chip, self.saved, None, Wait::Patiently)
            {
                Ok(()) => println!("guard:  handed back"),
                Err(problem) => println!(
                    "guard:  HAND-BACK FAILED: {problem}\n\
                     guard:  the output is in manual at the last duty that was written. \
                     ADR-0078 says such an output runs at full, which is where this run \
                     left it - loud, and cooling."
                ),
            }
        }
    }

    /// Reads the output's fan speed once a second for `seconds`.
    #[cfg(all(windows, feature = "hw-tests"))]
    fn watch_rpm(lpc: &LpcIo<'_>, chip: &ChipInfo, index: usize, seconds: u32) -> Vec<u32> {
        let mut seen = Vec::new();
        for _ in 0..seconds {
            if let Ok(read) = lpc.read_sensors(chip)
                && let Some(fan) = read.fans.get(index)
                && let Some(rpm) = fan.rpm
            {
                seen.push(rpm);
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        seen
    }

    /// The middle reading of a run, which a single outlier cannot move.
    #[cfg(all(windows, feature = "hw-tests"))]
    fn middle(readings: &[u32]) -> u32 {
        let mut sorted = readings.to_vec();
        sorted.sort_unstable();
        sorted.get(sorted.len() / 2).copied().unwrap_or(0)
    }

    /// Stage 2: take an output over, move the fan, and give it back.
    ///
    /// The run ADR-0014 asks for before a register family may be written at
    /// all. Three things have to hold together, and the plan
    /// (`docs/03-hardware/first-write-enable.md`) says why none of them is
    /// enough alone: the speed changes by more than the fan moves on its own,
    /// every saved byte comes back, and the speed returns towards where it
    /// started.
    ///
    /// **Only upwards.** A fan set slower than the firmware wanted is a
    /// thermal risk; one set faster is loud. On the test machine, both outputs
    /// belong to the processor's cooler, which makes the rule matter more and
    /// makes the failure case safe: ADR-0078 leaves an output nobody can
    /// release at full speed, and full speed on a processor cooler is the best
    /// state there is when nothing is regulating.
    ///
    /// **It goes past `drive_output` on purpose.** That is the verification
    /// gate, and it refuses - this run is what would let it stop refusing
    /// (ADR-0100). So the write goes through `takeover::apply` under
    /// `with_monitor`, which a test module can reach and nothing outside the
    /// crate can.
    #[test]
    #[cfg(all(windows, feature = "hw-tests"))]
    #[expect(
        clippy::print_stdout,
        reason = "a hardware run is watched by a person, and what it printed is the record of it"
    )]
    fn taking_an_output_over_moves_the_fan_and_giving_it_back_brings_it_home() {
        use crate::motherboard::takeover;

        /// Full, in counts of 255. The only duty this run ever writes, because
        /// upwards is the one direction that is safe on a processor cooler.
        const FULL: u8 = 255;

        let Some(index) = output_to_drive() else {
            return;
        };

        let library = Library::load().expect("PawnIO must be installed");
        let lpc = LpcIo::open(&library).expect("the LPC module must load (administrator rights)");
        let detected = lpc.detect().expect("detection must work");
        let chip = detected
            .chips
            .iter()
            .find(|chip| has_takeover_map(chip) && chip.base_address.is_some())
            .expect("a chip with a takeover map and a monitor block");
        println!("chip:   {}", chip.model);
        println!("output: {index}");

        let saved = lpc
            .save_output(chip, index)
            .expect("the original state must be readable before anything is written");
        for (address, byte) in saved.registers() {
            println!("saved:  0x{address:04X} = 0x{byte:02X}");
        }

        // Step 2: what the fan does on its own. Both the level and the spread
        // come from here - the spread is what "a measurable change" is
        // measured against, so that no number from another machine is needed.
        let before = watch_rpm(&lpc, chip, index, 15);
        assert!(
            before.len() >= 10,
            "the fan must report a speed to be measured: {before:?}"
        );
        let resting = middle(&before);
        let wobble = before.iter().max().unwrap_or(&0) - before.iter().min().unwrap_or(&0);
        println!(
            "before: {resting} rpm, wobbling by {wobble} over {} reads",
            before.len()
        );

        // Step 3: up, never down.
        let mut guard = GivesBack {
            lpc: &lpc,
            chip,
            saved: &saved,
            given: false,
        };
        let applied = lpc
            .with_monitor(chip, Wait::Patiently, |monitor| {
                takeover::apply(&Watched::new(monitor, None), &saved, index, FULL, None)
            })
            .expect("the bus")
            .expect("taking the output over");
        println!(
            "drove:  to {FULL} of 255; it displaced {:?}",
            applied.displaced
        );

        // Step 4: let it spin up, then measure - and stop if it fell.
        std::thread::sleep(Duration::from_secs(3));
        let driven = watch_rpm(&lpc, chip, index, 15);
        let moving = middle(&driven);
        println!("driven: {moving} rpm");
        assert!(
            moving >= resting,
            "the fan went SLOWER after being driven to full ({resting} -> {moving}). \
             The mode value means something other than the register map says. \
             The guard is handing the output back now."
        );

        // The change has to beat what the fan does by itself - three times the
        // spread it just showed - and be a tenth of where it started. Two
        // relative tests and no rpm from somebody else's machine.
        let beats_noise = moving - resting > 3 * wobble;
        let beats_a_tenth = moving - resting > resting / 10;
        assert!(
            beats_noise && beats_a_tenth,
            "the change must be unmistakable: {resting} -> {moving}, \
             wobble {wobble} (needs > {}), a tenth is {}",
            3 * wobble,
            resting / 10
        );

        // Step 5: the hand-back the run is really about.
        guard.give().expect("giving the output back must work");

        // Step 6: every saved byte, on the chip, as it was.
        let afterwards = lpc
            .look_at_output_again(chip, &saved, None)
            .expect("looking again must work");
        assert_eq!(
            afterwards,
            takeover::Afterwards::Untouched,
            "after the hand-back every register must hold the saved byte"
        );

        // Step 7: and the firmware is really regulating again. Not an exact
        // comparison: its setpoint moves with the temperature all by itself
        // (seen in stage 1, 0x5D to 0x65 with nobody writing), so what is
        // asked is only that the fan came home rather than stayed out.
        std::thread::sleep(Duration::from_secs(3));
        let after = watch_rpm(&lpc, chip, index, 15);
        let home = middle(&after);
        println!("after:  {home} rpm");
        assert!(
            home.abs_diff(resting) < home.abs_diff(moving),
            "the fan must come back towards where it was: started {resting}, \
             driven {moving}, ended {home}"
        );
        println!("result: moved, handed back, every byte home, fan back under the firmware");
    }

    #[test]
    fn the_chip_from_the_desktop_report_is_recognised() {
        // An ASUS H87M-PRO answered 0xC803 and HardwareCockpit called it unknown,
        // because the table had been built from a handful of chips instead of
        // from LibreHardwareMonitor's full detection switch. This is that bug.
        assert_eq!(
            ChipModel::from_winbond_id(0xC803).to_string(),
            "Nuvoton NCT6791D"
        );
        assert_eq!(
            ChipModel::from_winbond_id(0xC803).access(),
            Some(AccessScheme::Banked)
        );
    }

    #[test]
    fn ids_come_from_the_detection_switch_not_the_chip_enum() {
        // LHM's `Chip.W83627HF` is 0x5200, a value no chip ever reports:
        // that one answers 0x5217, 0x523A or 0x5241. The detection switch is
        // what a chip actually says, so that is what this table holds.
        for id in [0x5217u16, 0x523A, 0x5241] {
            assert_eq!(
                ChipModel::from_winbond_id(id).to_string(),
                "Winbond W83627HF",
                "0x{id:04X}"
            );
        }
        assert!(matches!(
            ChipModel::from_winbond_id(0x5200),
            ChipModel::Unknown(0x5200)
        ));

        // And one chip can answer with more than one revision: LHM lets
        // 0x40 and 0x41 fall through to the same NCT6686D.
        for id in [0xD440u16, 0xD441] {
            assert_eq!(
                ChipModel::from_winbond_id(id).to_string(),
                "Nuvoton NCT6686D",
                "0x{id:04X}"
            );
        }
    }

    #[test]
    fn known_winbond_ids_map_to_their_models() {
        for (id, name) in [
            (0xD42Bu16, "Nuvoton NCT6798D"),
            (0xD802, "Nuvoton NCT6799D"),
            (0xD592, "Nuvoton NCT6687D"),
            (0xC732, "Nuvoton NCT6683D"),
            (0xD121, "Nuvoton NCT6793D"),
        ] {
            assert_eq!(ChipModel::from_winbond_id(id).to_string(), name);
        }
    }

    #[test]
    fn known_ite_ids_map_to_their_models() {
        assert_eq!(ChipModel::from_ite_id(0x8688).to_string(), "ITE IT8688E");
        assert_eq!(ChipModel::from_ite_id(0x8628).to_string(), "ITE IT8628E");
        assert_eq!(ChipModel::from_ite_id(0x8733).to_string(), "ITE IT8792E");
    }

    #[test]
    fn a_masked_entry_matches_a_range_of_revisions() {
        // LHM writes these as `switch (revision & 0xF0)`, so every revision in
        // the nibble belongs to the same chip.
        for revision in 0x70..=0x7Fu16 {
            assert_eq!(
                ChipModel::from_winbond_id(0xB000 | revision).to_string(),
                "Winbond W83627DHG-P",
                "revision 0x{revision:02X}"
            );
        }
    }

    #[test]
    fn a_probe_never_attributes_an_id_of_the_other_family() {
        // The decisive guarantee of the two table design. A chip that ignored
        // this module's entry sequence leaves arbitrary values in its registers,
        // and one of them may well look like a valid id of the family that was
        // not asked. Claiming that chip would be a claim that cannot be backed.
        assert!(matches!(
            ChipModel::from_winbond_id(0x8688),
            ChipModel::Unknown(0x8688)
        ));
        assert!(matches!(
            ChipModel::from_ite_id(0xC803),
            ChipModel::Unknown(0xC803)
        ));
    }

    #[test]
    fn the_fintek_and_winbond_chips_are_read_since_2026_10_18() {
        // Detected and named only, until both families got a map: Fintek
        // through a plain address and data pair, Winbond banked as the
        // Nuvoton chips are.
        let fintek = ChipModel::from_winbond_id(0x0541);
        assert_eq!(fintek.to_string(), "Fintek F71882");
        assert_eq!(fintek.access(), Some(AccessScheme::Flat));
        assert_eq!(fintek.logical_device(), Some(0x04));
        let winbond = ChipModel::from_winbond_id(0x8850);
        assert_eq!(winbond.access(), Some(AccessScheme::Banked));
        // Neither is proven on a machine: read, not written (ADR-0014).
        assert_eq!(fintek.verification(), Verification::FromTables);
        assert_eq!(winbond.verification(), Verification::FromTables);
    }

    #[test]
    fn the_logical_device_follows_the_vendor() {
        // Nuvoton and Winbond use 0x0B, Fintek 0x04, the F71858 0x02. Reading
        // the base address from the wrong one yields an address that belongs to
        // something else entirely.
        assert_eq!(
            ChipModel::from_winbond_id(0xC803).logical_device(),
            Some(0x0B)
        );
        assert_eq!(
            ChipModel::from_winbond_id(0x0507).logical_device(),
            Some(0x02)
        );
        assert_eq!(ChipModel::from_ite_id(0x8688).logical_device(), Some(0x04));
    }

    #[test]
    fn each_table_is_free_of_conflicting_entries() {
        for table in [WINBOND_CHIPS, ITE_CHIPS] {
            for (index, chip) in table.iter().enumerate() {
                for other in &table[index + 1..] {
                    let overlap = chip.mask & other.mask;
                    assert!(
                        chip.id & overlap != other.id & overlap,
                        "0x{:04X} ({}) and 0x{:04X} ({}) match the same response",
                        chip.id,
                        chip.name,
                        other.id,
                        other.name
                    );
                }
            }
        }
    }

    #[test]
    fn the_msi_chips_are_the_only_ones_on_the_ec_window() {
        for chip in WINBOND_CHIPS {
            let expected = match chip.id {
                0xC732 | 0xD440 | 0xD441 | 0xD592 => Some(AccessScheme::EcSpace),
                _ => chip.access,
            };
            assert_eq!(chip.access, expected, "{}", chip.name);
            if chip.access == Some(AccessScheme::EcSpace) {
                assert!(
                    matches!(chip.id, 0xC732 | 0xD440 | 0xD441 | 0xD592),
                    "unexpected EC space chip {}",
                    chip.name
                );
            }
        }
    }

    #[test]
    fn every_ite_chip_uses_the_indexed_scheme() {
        for chip in ITE_CHIPS {
            assert_eq!(chip.access, Some(AccessScheme::IteIndexed), "{}", chip.name);
        }
    }

    /// A chip known only by its family is read like its relative and never
    /// written (ADR-0087): neither what it reports nor the gate of the write
    /// path lets a control register through, whatever its relative may do.
    /// Built the way detection builds it.
    #[test]
    fn a_chip_known_only_by_its_family_is_never_written() {
        let raw = 0xD429;
        let model = ChipModel::from_winbond_id(raw);
        assert!(matches!(model, ChipModel::Unknown(_)));
        let relative = ChipModel::family(raw).expect("an NCT6796D-R relative");

        let chip = found(model, raw, 0, (Some(0x0290), None), relative.access);

        assert_eq!(
            chip.access,
            Some(AccessScheme::Banked),
            "read like its relative"
        );
        assert!(!chip.writable);
        assert!(!chip.verification.may_write());
        assert!(!may_write(&chip), "the write path's gate refuses it");
    }

    #[test]
    fn an_unseen_revision_is_read_like_its_relative() {
        let model = ChipModel::from_winbond_id(0xD429);
        assert!(matches!(model, ChipModel::Unknown(0xD429)));
        assert_eq!(
            model.to_string(),
            "unknown chip 0xD429 (related to Nuvoton NCT6796D-R)"
        );
        let relative = ChipModel::family(0xD429).expect("family");
        assert_eq!(relative.access, Some(AccessScheme::Banked));
    }

    /// A chip recognised through a mask is read by its entry, not by itself.
    ///
    /// An NCT6779D answers `0xC562`; the table holds it as `0xC560` with
    /// mask `0xFFF0`. The verification gate asked by the entry and let it
    /// through, the reader asked by the raw id and found no layout - so a
    /// machine whose chip had just been named reported having no mainboard,
    /// and the report printed a register block with nothing derived from it.
    /// Until this chip, every entry matched exactly and the two were the
    /// same number. Seen on an ASUS P8Z77-I DELUXE, 2026-09-25.
    #[test]
    fn a_masked_entry_is_read_by_its_entry_and_not_its_raw_id() {
        let chip = chip_info(0xC562, AccessScheme::Banked, false);
        assert_eq!(chip.id, 0xC562, "raw, for the report and the log");
        assert_eq!(chip.layout_id, 0xC560, "entry, for choosing the layout");

        // What `read_sensors` and `read_outputs` ask before they read.
        assert!(
            crate::sensors::supports(chip.layout_id),
            "a layout is found by the entry id"
        );
        assert!(
            !crate::sensors::supports(chip.id),
            "and none by the raw id - asking by that was the fault"
        );
        assert!(
            chip.verification.trustworthy(),
            "while the level said its readings were trustworthy all along"
        );
    }

    #[test]
    fn a_response_without_a_family_is_not_presented_as_a_chip() {
        assert_eq!(
            ChipModel::from_winbond_id(0x5120).to_string(),
            "no known chip recognised (registers read 0x5120)"
        );
        assert_eq!(ChipModel::family(0x5120), None);
    }

    #[test]
    fn the_family_with_a_fixture_is_the_one_marked_as_write_verified() {
        // NCT6791D was read out on a real machine and its dump is in the
        // repository; the writing was proven on its relative the NCT6779D on
        // 2026-10-06, and they share the register map (ADR-0014).
        assert_eq!(
            ChipModel::from_winbond_id(0xC803).verification(),
            Verification::WriteVerified
        );
        assert!(
            ChipModel::from_winbond_id(0xC803)
                .verification()
                .trustworthy()
        );

        // A chip of another family has been read out of tables only.
        assert_eq!(
            ChipModel::from_ite_id(0x8688).verification(),
            Verification::FromTables
        );
        assert!(!ChipModel::from_ite_id(0x8688).verification().trustworthy());
    }

    /// Every source file of this crate, for the question which recordings
    /// its tests read.
    fn sources() -> Vec<String> {
        fn gather(folder: &std::path::Path, into: &mut Vec<String>) {
            for entry in std::fs::read_dir(folder).expect("the crate's sources") {
                let path = entry.expect("an entry of the crate's sources").path();
                if path.is_dir() {
                    gather(&path, into);
                } else if path.extension().is_some_and(|ext| ext == "rs") {
                    into.push(std::fs::read_to_string(&path).expect("a source file"));
                }
            }
        }
        let mut sources = Vec::new();
        gather(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut sources,
        );
        sources
    }

    /// Whether a recording exists where the recordings are kept.
    fn kept(file: &str) -> bool {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/03-hardware/register-dumps")
            .join(file)
            .is_file()
    }

    /// Whether a test of this crate reads a recording: its name ends the
    /// path of an `include_str!` that stands in a file's tests.
    fn read_by_a_test(file: &str, sources: &[String]) -> bool {
        let path_end = format!("register-dumps/{file}\"");
        sources.iter().any(|source| {
            let Some(tests) = source.find("#[cfg(test)]") else {
                return false;
            };
            source.match_indices(&path_end).any(|(at, _)| {
                at > tests
                    && source
                        .get(..at)
                        .and_then(|before| before.rsplit_once("include_str!("))
                        .is_some_and(|(_, path)| !path.contains(')'))
            })
        })
    }

    /// What a row claims without the evidence ADR-0290 asks of it; empty
    /// where it claims nothing more than it shows.
    fn unsupported(level: &Level, sources: &[String]) -> Vec<String> {
        let mut missing = Vec::new();
        for recording in level.recordings {
            if !kept(recording.file) {
                missing.push(format!("{} is not among the recordings", recording.file));
            }
        }
        if level.verification >= Verification::ReadVerified
            && !level
                .recordings
                .iter()
                .any(|recording| !recording.is_proof() && read_by_a_test(recording.file, sources))
        {
            missing.push("no recording of registers that a test reads".to_owned());
        }
        if (level.verification >= Verification::WriteVerified || level.writing == Writing::Proven)
            && !level.recordings.iter().any(Recording::is_proof)
        {
            missing.push("no record of a proof run".to_owned());
        }
        missing
    }

    /// ADR-0290: no level without its evidence. Every recording a row names
    /// exists; a row from `ReadVerified` up names a recording of registers
    /// that a test of this crate reads; a row at `WriteVerified` or `Proven`
    /// names the record of a proof run.
    #[test]
    fn every_level_names_the_recordings_it_rests_on() {
        let sources = sources();
        for level in &LEVELS {
            assert_eq!(
                unsupported(level, &sources),
                [] as [String; 0],
                "{:?}",
                level.family
            );
        }
    }

    /// The check above bites: a row raised without its evidence is said,
    /// each missing piece for itself.
    #[test]
    fn a_level_raised_without_its_evidence_is_refused() {
        const ITE: Recording = Recording {
            file: "it8688e-b550i-aorus-pro-ax-2026-10-21.txt",
            of: "",
        };
        const PROOF: Recording = Recording {
            file: "write-proof-nct6779d-asus-p8z77-i-deluxe-2026-10-06.txt",
            of: "",
        };
        // A recording that is kept and that no test reads.
        const UNREAD: Recording = Recording {
            file: "smu-ryzen-5-3600-2026-10-21.txt",
            of: "",
        };
        const ABSENT: Recording = Recording {
            file: "it8689e-of-no-board.txt",
            of: "",
        };

        let sources = sources();
        let row = |verification, writing, recordings| Level {
            family: RegisterFamily::Ite,
            verification,
            writing,
            recordings,
        };

        // Reading: nothing named, a file that is not there, a file no test
        // reads, a proof run's record alone.
        let read = Verification::ReadVerified;
        assert_eq!(
            unsupported(&row(read, Writing::Unproven, &[]), &sources),
            ["no recording of registers that a test reads"]
        );
        assert_eq!(
            unsupported(&row(read, Writing::Unproven, &[ABSENT]), &sources),
            [
                "it8689e-of-no-board.txt is not among the recordings",
                "no recording of registers that a test reads"
            ]
        );
        assert!(kept(UNREAD.file));
        assert_eq!(
            unsupported(&row(read, Writing::Unproven, &[UNREAD]), &sources),
            ["no recording of registers that a test reads"]
        );
        assert_eq!(
            unsupported(&row(read, Writing::Unproven, &[PROOF]), &sources),
            ["no recording of registers that a test reads"]
        );
        // With its recording the row stands - the ITE family's, once its
        // readings have a second source.
        assert_eq!(
            unsupported(&row(read, Writing::Unproven, &[ITE]), &sources),
            [] as [String; 0]
        );

        // Writing: a recording of registers is no proof run, on either axis.
        assert_eq!(
            unsupported(&row(read, Writing::Proven, &[ITE]), &sources),
            ["no record of a proof run"]
        );
        assert_eq!(
            unsupported(
                &row(Verification::WriteVerified, Writing::Unproven, &[ITE]),
                &sources
            ),
            ["no record of a proof run"]
        );
        assert_eq!(
            unsupported(
                &row(Verification::WriteVerified, Writing::Proven, &[ITE, PROOF]),
                &sources
            ),
            [] as [String; 0]
        );

        // Below `ReadVerified` a row may name a recording and need not, but
        // one it names has to be there.
        let tables = Verification::FromTables;
        assert_eq!(
            unsupported(&row(tables, Writing::Unproven, &[]), &sources),
            [] as [String; 0]
        );
        assert_eq!(
            unsupported(&row(tables, Writing::Never, &[ABSENT]), &sources),
            ["it8689e-of-no-board.txt is not among the recordings"]
        );
    }

    /// Every family has its row, once, and every chip a map is written for
    /// finds it.
    #[test]
    fn every_family_has_one_row() {
        for family in [
            RegisterFamily::NuvotonBanked,
            RegisterFamily::NuvotonNewer,
            RegisterFamily::NuvotonEc,
            RegisterFamily::Ite,
            RegisterFamily::Winbond,
            RegisterFamily::Fintek,
        ] {
            assert_eq!(
                LEVELS.iter().filter(|level| level.family == family).count(),
                1,
                "{family:?}"
            );
            assert!(
                WINBOND_CHIPS
                    .iter()
                    .chain(ITE_CHIPS)
                    .any(|chip| ChipModel::Known(chip).register_family() == Some(family)),
                "{family:?} has no chip"
            );
        }
        for chip in WINBOND_CHIPS.iter().chain(ITE_CHIPS) {
            let model = ChipModel::Known(chip);
            assert_eq!(
                model.level().map(|level| level.family),
                model.register_family(),
                "{}",
                chip.name
            );
        }
        assert_eq!(ChipModel::Unknown(0x1234).level(), None);
    }

    /// The words of the compatibility list follow the two values (ADR-0290):
    /// reading "Checked" from `ReadVerified` up, controlling by what writing
    /// rests on.
    #[test]
    fn the_list_s_words_follow_the_two_values() {
        let row = |verification, writing| Level {
            family: RegisterFamily::Winbond,
            verification,
            writing,
            recordings: &[],
        };
        for (verification, word) in [
            (Verification::Contradicted, "From tables"),
            (Verification::FromTables, "From tables"),
            (Verification::SelfChecked, "From tables"),
            (Verification::ReadVerified, "Checked"),
            (Verification::WriteVerified, "Checked"),
        ] {
            assert_eq!(row(verification, Writing::Never).reading_word(), word);
        }
        for (writing, word) in [
            (Writing::Never, "Read only"),
            (Writing::Unproven, "Experimental"),
            (Writing::Proven, "Checked"),
        ] {
            assert_eq!(
                row(Verification::FromTables, writing).controlling_word(),
                word
            );
        }
    }

    /// The list's table has a row per family: the proven group checked on
    /// its two boards, a family without a recording on none.
    #[test]
    fn the_list_names_every_family_s_chips_and_what_they_were_checked_on() {
        let table = compatibility_table();
        let rows: Vec<&str> = table.lines().collect();
        assert_eq!(rows.len(), 2 + LEVELS.len());
        assert_eq!(rows[0], "| Chip | Reading | Controlling | Checked on |");
        assert!(
            rows[2].starts_with("| Nuvoton NCT6779D, ")
                && rows[2].ends_with(
                    "| Checked | Checked | an NCT6779D on an ASUS Z77 board, read; \
                 an NCT6791D on an ASUS H87 board, read; \
                 an NCT6779D on an ASUS Z77 board, written |"
                ),
            "{}",
            rows[2]
        );
        let ite = rows
            .iter()
            .find(|row| row.starts_with("| ITE "))
            .expect("the ITE family's row");
        assert!(ite.contains("IT8688E"), "{ite}");
        assert!(ite.contains("| From tables | Experimental | the registers of an IT8688E"));
        assert!(
            rows.iter()
                .any(|row| row.ends_with("| From tables | Experimental | no board |"))
        );
        // No chip stands in two rows.
        for chip in WINBOND_CHIPS.iter().chain(ITE_CHIPS) {
            let model = chip
                .name
                .split_once(' ')
                .map_or(chip.name, |(_, model)| model);
            let cells = rows
                .iter()
                .skip(2)
                .filter(|row| {
                    row.split('|').nth(1).is_some_and(|cell| {
                        cell.split(", ").any(|name| {
                            name.trim().ends_with(model) && {
                                let name = name.trim();
                                name == model || name == chip.name
                            }
                        })
                    })
                })
                .count();
            assert!(cells <= 1, "{} stands in {cells} rows", chip.name);
        }
    }

    /// A chip whose readings are not trusted is read all the same (ADR-0043).
    ///
    /// This is the reversal that ADR set out to make, and the reason it is
    /// worth a test of its own: the IT8688E is one of the commonest chips
    /// Gigabyte fits, its register map has been implemented and tested
    /// against fixtures for weeks, and until this changed the level kept it
    /// silent. A machine carrying one reported having no mainboard at all.
    #[test]
    fn a_chip_that_is_not_trusted_is_still_read() {
        let gigabyte = ChipModel::from_ite_id(0x8688);
        assert!(
            crate::sensors::supports(gigabyte.id()),
            "the map is implemented, so the chip is read"
        );
        assert!(
            !gigabyte.verification().trustworthy(),
            "and the readings are marked, because nothing has confirmed them"
        );
    }

    #[test]
    fn a_family_without_its_own_proof_is_still_refused() {
        // The release is per register family (ADR-0014), so proving the
        // NCT6775-banked map says nothing about the others. This is the half of
        // the gate that still has to refuse - and the half that would go
        // unnoticed if the promotion had been written too broadly.
        for chip in ITE_CHIPS {
            assert!(
                !ChipModel::Known(chip).verification().may_write(),
                "{} is another family and has no proof of its own",
                chip.name
            );
        }
        for chip in WINBOND_CHIPS
            .iter()
            .filter(|chip| !crate::motherboard::nct::supports(chip.id))
        {
            assert!(
                !ChipModel::Known(chip).verification().may_write(),
                "{} does not share the proven register map",
                chip.name
            );
        }
    }

    #[test]
    fn only_the_proven_family_is_writable() {
        for chip in WINBOND_CHIPS.iter().chain(ITE_CHIPS) {
            let model = ChipModel::Known(chip);
            let banked = model.access() == Some(AccessScheme::Banked)
                && crate::motherboard::nct::supports(chip.id);
            assert_eq!(
                model.verification().may_write(),
                banked,
                "{} - only the family proven on hardware may be written",
                chip.name
            );
        }
        // An id nobody knows belongs to no family, so it inherits nothing.
        assert!(!ChipModel::Unknown(0x1234).verification().may_write());
    }

    /// The newer Nuvoton chips have a map of their own since 2026-10-19: read
    /// from the tables, written unproven - not as the proven group, whose
    /// output map is not theirs (ADR-0173).
    #[test]
    fn the_newer_nuvoton_chips_are_written_unproven() {
        for (id, name) in [
            (0xD423_u16, "Nuvoton NCT6796D"),
            (0xD42A, "Nuvoton NCT6796D-R"),
            (0xD451, "Nuvoton NCT6797D"),
            (0xD42B, "Nuvoton NCT6798D"),
            (0xD802, "Nuvoton NCT6799D"),
            (0xD806, "Nuvoton NCT6701D"),
        ] {
            let model = ChipModel::from_winbond_id(id);
            assert_eq!(model.to_string(), name);
            assert_eq!(model.verification(), Verification::FromTables, "{name}");
            assert!(!model.verification().may_write(), "{name}");
            assert_eq!(model.writing(), Writing::Unproven, "{name}");

            let mut chip = chip_info(id, AccessScheme::Banked, true);
            assert!(crate::sensors::supports(chip.layout_id), "{name} is read");
            assert!(has_takeover_map(&chip), "{name}");
            assert!(may_write(&chip), "{name}");
            chip.verification = Verification::Contradicted;
            assert!(!may_write(&chip), "{name}, contradicted, is not written");
            assert!(!has_takeover_map(&chip_info(
                id,
                AccessScheme::EcSpace,
                true
            )));
        }
        // The proven group keeps its level.
        assert_eq!(
            ChipModel::from_winbond_id(0xC803).writing(),
            Writing::Proven
        );
        assert_eq!(
            ChipModel::from_winbond_id(0xC560).verification(),
            Verification::WriteVerified
        );
    }

    /// A detected chip as the service would hold it.
    fn chip_info(id: u16, access: AccessScheme, writable: bool) -> ChipInfo {
        ChipInfo {
            // What a probe would have resolved, so a test cannot accidentally
            // prove something the real path never does.
            layout_id: ChipModel::from_winbond_id(id).id(),
            model: format!("chip 0x{id:04X}"),
            id,
            slot: 0,
            base_address: Some(0x0290),
            access: Some(access),
            verification: Verification::ReadVerified,
            // As `found` sets it, from the chip's own entry (ADR-0207: the
            // gate takes this field into account, and only to refuse).
            writing: if access == AccessScheme::IteIndexed {
                ChipModel::from_ite_id(id).writing()
            } else {
                ChipModel::from_winbond_id(id).writing()
            },
            writable,
            problem: None,
        }
    }

    /// ADR-0207: this layer's gate refuses the NCT6687D-R by itself, told
    /// apart by its board, and leaves the NCT6687D of another board alone.
    #[test]
    fn the_gate_refuses_the_nct6687d_r_by_its_board() {
        use crate::memory::firmware::Board;
        let msi = |product: &str| Board {
            maker: Some("Micro-Star International Co., Ltd.".to_owned()),
            product: Some(product.to_owned()),
        };

        let mut r = chip_info(0xD592, AccessScheme::EcSpace, true);
        assert!(may_write(&r), "an NCT6687D as such is written unproven");
        refuse_by_board(&mut r, Some(&msi("MAG X870 TOMAHAWK WIFI (MS-7E51)")));
        assert!(!may_write(&r), "the NCT6687D-R of that board is not");
        assert_eq!(r.writing, Writing::Never);

        let mut plain = chip_info(0xD592, AccessScheme::EcSpace, true);
        refuse_by_board(&mut plain, Some(&msi("MAG B650 TOMAHAWK WIFI (MS-7D75)")));
        assert!(may_write(&plain), "another board's NCT6687D is written");

        // Without the two names nothing tells the chips apart: not written.
        let nameless = Board {
            maker: Some("Micro-Star International Co., Ltd.".to_owned()),
            product: Some("  ".to_owned()),
        };
        let no_maker = Board {
            maker: None,
            product: Some("MAG B650 TOMAHAWK WIFI (MS-7D75)".to_owned()),
        };
        for board in [None, Some(&nameless), Some(&no_maker)] {
            let mut unnamed = chip_info(0xD592, AccessScheme::EcSpace, true);
            refuse_by_board(&mut unnamed, board);
            assert!(!may_write(&unnamed), "{board:?}");
            assert_eq!(unnamed.writing, Writing::Never);
        }

        // Another chip does not need its board named.
        let mut other = chip_info(0xD440, AccessScheme::EcSpace, true);
        let before = may_write(&other);
        refuse_by_board(&mut other, None);
        assert_eq!(
            may_write(&other),
            before,
            "an NCT6686D is not told by its board"
        );

        // A ChipInfo cannot grant what the table refuses.
        let mut claims = chip_info(0x1234, AccessScheme::Banked, true);
        claims.writing = Writing::Unproven;
        assert!(!may_write(&claims));
    }

    /// A state is given back only to the chip it was saved on.
    #[test]
    fn a_state_saved_on_another_chip_is_refused() {
        let registers: Vec<(u16, u8)> = crate::motherboard::nct::state_registers_of(0xC803, 0)
            .expect("the NCT6791D's first output")
            .into_iter()
            .map(|address| (address, 0))
            .collect();
        let saved = SavedState::from_persisted(0xC803, 0, registers).expect("a valid state");

        let own = chip_info(0xC803, AccessScheme::Banked, true);
        assert_eq!(own.layout_id, saved.chip());
        assert!(saved_on(&own, &saved).is_ok());

        let other = chip_info(0xC560, AccessScheme::Banked, true);
        assert!(saved_on(&other, &saved).is_err());
    }

    /// The gate asks the verification table, never the chip's own flag: a
    /// `ChipInfo` that claims to be writable does not make it so. Today that
    /// leaves every chip shut, the validated NCT6791D included.
    #[test]
    fn the_write_gate_asks_the_table_not_the_chip() {
        let claims = chip_info(0xC803, AccessScheme::Banked, true);
        assert!(may_write(&claims), "NCT6791D shares the proven map");
        assert!(has_takeover_map(&claims), "and it has the map");

        // ITE has a map since 2026-10-18 and is written unproven (ADR-0173) -
        // unless its own registers contradict the map.
        let mut ite = chip_info(0x8688, AccessScheme::IteIndexed, true);
        assert!(has_takeover_map(&ite), "the ITE map");
        assert!(may_write(&ite));
        assert_eq!(ChipModel::from_ite_id(0x8688).writing(), Writing::Unproven);
        ite.verification = Verification::Contradicted;
        assert!(
            !may_write(&ite),
            "a chip that contradicts its map is never written"
        );

        // The right id through the wrong door is not the chip the map is for.
        let wrong_scheme = chip_info(0xC803, AccessScheme::EcSpace, true);
        assert!(!has_takeover_map(&wrong_scheme));
        assert!(!has_takeover_map(&chip_info(
            0x8688,
            AccessScheme::Banked,
            true
        )));

        // Winbond the same since 2026-10-18, the W83687THF included.
        let winbond = chip_info(0xA510, AccessScheme::Banked, true);
        assert!(has_takeover_map(&winbond), "the Winbond map");
        assert!(may_write(&winbond));
        assert_eq!(
            ChipModel::from_winbond_id(0xA510).writing(),
            Writing::Unproven
        );
        assert!(has_takeover_map(&chip_info(
            0x8541,
            AccessScheme::Banked,
            true
        )));

        // The chips behind an EC window, too (ADR-0173).
        let ec = chip_info(0xD592, AccessScheme::EcSpace, true);
        assert!(has_takeover_map(&ec), "the EC map");
        assert!(may_write(&ec));
        assert_eq!(
            ChipModel::from_winbond_id(0xD592).writing(),
            Writing::Unproven
        );

        // Fintek too - but not the F71858, which has no manual duty.
        let fintek = chip_info(0x0541, AccessScheme::Flat, true);
        assert!(has_takeover_map(&fintek), "the Fintek map");
        assert!(may_write(&fintek));
        assert_eq!(
            ChipModel::from_winbond_id(0x0541).writing(),
            Writing::Unproven
        );
        let f71858 = chip_info(0x0507, AccessScheme::Flat, true);
        assert!(!has_takeover_map(&f71858));
        assert_eq!(ChipModel::from_winbond_id(0x0507).writing(), Writing::Never);
    }
}
