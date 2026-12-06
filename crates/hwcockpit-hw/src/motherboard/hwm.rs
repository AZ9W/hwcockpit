// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor, commit 2236d44b1182882a21c51419dc33dfdd97d47d43
//          LibreHardwareMonitorLib/Hardware/Motherboard/Lpc/Nct677X.cs
//            - ReadByte (lines 1249-1292): both access schemes
//            - GetReport (lines 1082-1245): which registers are worth dumping
//          LibreHardwareMonitorLib/Hardware/Motherboard/Lpc/IT87XX.cs
//            - ReadByte (lines 558-567): the ITE scheme and its read back check
//            - GetReport (lines 360-400): the ITE register range
//          LibreHardwareMonitorLib/Hardware/Motherboard/Lpc/Chip.cs: chip ids
//
//! Reading the hardware monitor register block of a Nuvoton chip.
//!
//! Where [`crate::motherboard::superio`] speaks to the chip's *configuration* space through
//! the index ports, this module speaks to the *hardware monitor* block that
//! sits at the base address found there. Temperatures, fan readings, voltages
//! and the fan control registers all live in this space.
//!
//! # Two access schemes
//!
//! Nuvoton uses two different layouts, and reading with the wrong one returns
//! plausible looking nonsense:
//!
//! - **Banked** (NCT6775 family, so NCT6796D/6798D/6799D and relatives): the
//!   16 bit address splits into a bank and a register. The bank register `0x4E`
//!   is selected on the address port, the bank number goes to the data port,
//!   then the register number goes to the address port and the value comes back
//!   from the data port.
//! - **EC space** (NCT6683D/6686D/6687D): a page/index/data window with a
//!   handshake - the page register must read `0xFF` before the window may be
//!   claimed, and is set back to `0xFF` afterwards. MSI boards use this.
//! - **ITE indexed** (IT86xx/IT87xx, common on Gigabyte and ASRock): a plain
//!   index/data pair without banks in the address. The register number is
//!   read back afterwards as an integrity check, which is how a value that
//!   never arrived becomes visible instead of passing for data.
//!
//! # What this does to the hardware
//!
//! Reading a register requires writing the address first; that is how an
//! indexed port pair works, and there is no read-only alternative. Those writes
//! go to address latches, not to configuration or control registers: no fan
//! setting, no mode and no calibration value is touched. Nothing here changes
//! what the chip does, so nothing here needs a `restore()` (AGENTS.md, rule 1).
//!
//! A caller must hold the system wide bus lock for the whole run. A second
//! program writing an address between this module's address write and its data
//! read would hand it the value of a different register without any way to
//! notice.

use std::cell::Cell;
use std::time::{Duration, Instant};

use crate::HwError;

/// Offset of the address port, relative to the base address.
///
/// LHM `Nct677X.cs:23` (`ADDRESS_REGISTER_OFFSET`).
const ADDRESS_PORT_OFFSET: u16 = 0x05;

/// Offset of the data port, relative to the base address.
///
/// LHM `Nct677X.cs:25` (`DATA_REGISTER_OFFSET`).
const DATA_PORT_OFFSET: u16 = 0x06;

/// Register number that selects the bank.
///
/// LHM `Nct677X.cs:24` (`BANK_SELECT_REGISTER`).
const BANK_SELECT_REGISTER: u8 = 0x4E;

/// Offset of the EC space page register. LHM `Nct677X.cs:28`.
const EC_PAGE_PORT_OFFSET: u16 = 0x04;

/// Offset of the EC space index register. LHM `Nct677X.cs:29`.
const EC_INDEX_PORT_OFFSET: u16 = 0x05;

/// Offset of the EC space data register. LHM `Nct677X.cs:30`.
const EC_DATA_PORT_OFFSET: u16 = 0x06;

/// Value the page register carries while the window is free.
///
/// LHM `Nct677X.cs:31` (`EC_SPACE_PAGE_SELECT`). A reader waits for it, claims
/// the window, and writes it back when done.
const EC_PAGE_FREE: u8 = 0xFF;

/// Register that holds the active bank on ITE chips, in bits 5 and 6.
///
/// LHM `IT87XX.cs:625` (`BANK_REGISTER`). Only the IT8689E has more than
/// one bank (`IT87XX.cs:84-88`); every other ITE chip has exactly one.
///
/// HardwareCockpit reads this register and never writes it. Switching banks is a
/// read-modify-write of a register that stays set - a change of chip state,
/// which needs a saved original and a `restore()` (AGENTS.md, rule 1) and
/// therefore has no place in a diagnostic run.
const ITE_BANK_REGISTER: u8 = 0x06;

/// How long to wait for the EC window to become free.
///
/// LHM `Nct677X.cs:1264-1276` waits 500 ms.
const EC_WAIT: Duration = Duration::from_millis(500);

/// Ports that carry one byte of an indexed access.
///
/// Implemented by [`crate::motherboard::superio::LpcIo`], kept as a trait so this module is
/// about register layout only and says nothing about how the bytes travel.
pub(crate) trait PortAccess {
    /// Reads one byte from a port.
    fn port_read(&self, port: u16) -> Result<u8, HwError>;
    /// Writes one byte to a port.
    fn port_write(&self, port: u16, value: u8) -> Result<(), HwError>;
}

/// How the hardware monitor registers of a chip are addressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessScheme {
    /// Bank select plus register: the NCT6775 family layout.
    Banked,
    /// Page/index/data window with a handshake: the NCT6683/6686/6687 layout.
    EcSpace,
    /// Plain index/data pair without banks: the ITE layout.
    IteIndexed,
    /// Plain index/data pair without banks and without a read-back to check
    /// against: the Fintek layout (LHM `F718XX.cs`, `ReadByte`).
    Flat,
}

impl AccessScheme {
    /// Short name for reports.
    pub fn name(self) -> &'static str {
        match self {
            Self::Banked => "banked",
            Self::EcSpace => "ec-space",
            Self::IteIndexed => "ite-indexed",
            Self::Flat => "flat",
        }
    }
}

/// Register rows worth dumping on a banked chip.
///
/// Taken from LHM `Nct677X.cs:1100-1201`. This selection is not derivable from
/// the hardware: it is years of knowing which parts of the address space carry
/// anything at all. That makes it expression rather than fact, which is exactly
/// why this file is MPL-2.0 (`docs/08-legal/licences.md`). Each entry starts a
/// row of 16 registers.
const BANKED_ROWS: [u16; 100] = [
    0x0000, 0x0010, 0x0020, 0x0030, 0x0040, 0x0050, 0x0060, 0x0070, 0x00F0, 0x0100, 0x0110, 0x0120,
    0x0130, 0x0140, 0x0150, 0x0200, 0x0210, 0x0220, 0x0230, 0x0240, 0x0250, 0x0260, 0x0300, 0x0320,
    0x0330, 0x0340, 0x0360, 0x0400, 0x0410, 0x0420, 0x0440, 0x0450, 0x0460, 0x0480, 0x0490, 0x04B0,
    0x04C0, 0x04F0, 0x0500, 0x0550, 0x0560, 0x0600, 0x0610, 0x0620, 0x0630, 0x0640, 0x0650, 0x0660,
    0x0670, 0x0700, 0x0710, 0x0720, 0x0730, 0x0800, 0x0820, 0x0830, 0x0840, 0x0900, 0x0920, 0x0930,
    0x0940, 0x0960, 0x0A00, 0x0A10, 0x0A20, 0x0A30, 0x0A40, 0x0A50, 0x0A60, 0x0A70, 0x0B00, 0x0B10,
    0x0B20, 0x0B30, 0x0B50, 0x0B60, 0x0B70, 0x0C00, 0x0C10, 0x0C20, 0x0C30, 0x0C50, 0x0C60, 0x0C70,
    0x0D00, 0x0D10, 0x0D20, 0x0D30, 0x0D50, 0x0D60, 0x0E00, 0x0E10, 0x0E20, 0x0E30, 0x0F00, 0x0F10,
    0x0F20, 0x0F30, 0x8040, 0x80F0,
];

/// Something that can hand over the content of a register.
///
/// `None` means the register was not read, which a dump makes common: a dump
/// covers the rows worth recording, not the whole address space.
pub trait RegisterAccess {
    /// Reads one register of the hardware monitor block.
    fn byte(&self, address: u16) -> Option<u8>;
}

/// Something that can put a value into a register.
///
/// Deliberately separate from [`RegisterAccess`]: reading is allowed
/// everywhere, writing only where a family has been proven
/// (`crate::motherboard::superio::Verification`). A type that can only be read
/// cannot accidentally be written through.
pub trait RegisterWrite: RegisterAccess {
    /// Puts one byte into a register of the hardware monitor block.
    ///
    /// # Errors
    ///
    /// Where the byte could not be put: a port access that failed, as the
    /// implementation reports it; on a chip's own register block also
    /// [`HwError::Implausible`] where an ITE chip did not keep the register
    /// number the write was sent to, and [`HwError::Busy`] where an EC window
    /// stayed taken.
    fn set_byte(&self, address: u16, value: u8) -> Result<(), HwError>;
}

impl RegisterWrite for HardwareMonitor<'_> {
    fn set_byte(&self, address: u16, value: u8) -> Result<(), HwError> {
        self.write_byte(address, value)
    }
}

impl RegisterAccess for RegisterDump {
    fn byte(&self, address: u16) -> Option<u8> {
        let row = self
            .rows
            .iter()
            .find(|row| row.address == address & !0x0F)?;
        let offset = usize::from(address & 0x0F);
        if *row.valid.get(offset)? {
            row.bytes.get(offset).copied()
        } else {
            None
        }
    }
}

impl RegisterAccess for HardwareMonitor<'_> {
    fn byte(&self, address: u16) -> Option<u8> {
        // A register that could not be read is missing, not zero. Everything
        // above this layer has to be able to tell those apart.
        match self.read_byte(address) {
            Ok((value, true)) => Some(value),
            Ok((_, false)) | Err(_) => None,
        }
    }
}

/// One row of 16 registers.
#[derive(Debug, Clone)]
pub struct DumpRow {
    /// Address of the first register in the row.
    pub address: u16,
    /// The sixteen values read.
    pub bytes: [u8; 16],
    /// Whether each value actually arrived.
    ///
    /// Only the ITE scheme can tell: it reads the register number back after
    /// selecting it. A byte that failed that check is rendered as `??` rather
    /// than passed off as data. Always true for the Nuvoton schemes, which
    /// offer no such check.
    pub valid: [bool; 16],
}

/// A full read of the hardware monitor register block.
#[derive(Debug, Clone)]
pub struct RegisterDump {
    /// Human readable chip designation.
    pub chip: String,
    /// Raw identifier, `(id << 8) | revision`.
    pub id: u16,
    /// Identifier of the table entry the chip was recognised as, which is
    /// what its register layout is chosen by (`ChipInfo::layout_id`).
    pub layout_id: u16,
    /// Revision byte, the low half of [`RegisterDump::id`].
    pub revision: u8,
    /// Base address the block was read from.
    pub base_address: u16,
    /// Which addressing scheme was used.
    pub scheme: AccessScheme,
    /// The rows, in the order they were read.
    pub rows: Vec<DumpRow>,
    /// Anything about this dump a reader has to know to interpret it.
    ///
    /// Currently the active bank of an ITE chip: the dump shows that bank and
    /// no other, and saying so beats a reader assuming bank 0.
    pub note: Option<String>,
}

impl RegisterDump {
    /// Renders the dump in the layout of the reference dumps in
    /// `docs/03-hardware/register-dumps/`.
    ///
    /// Deliberately the same layout: it lets a dump HardwareCockpit took and the
    /// reference dump of the same machine be compared line by line, which is the
    /// cheapest way to find out whether HardwareCockpit reads the chip correctly.
    pub fn to_text(&self) -> String {
        use std::fmt::Write as _;

        let mut text = String::with_capacity(self.rows.len() * 56 + 256);
        let _ = writeln!(text, "Chip:         {}", self.chip);
        let _ = writeln!(text, "Chip Id:      0x{:04X}", self.id);
        let _ = writeln!(text, "Revision:     0x{:02X}", self.revision);
        let _ = writeln!(text, "Base Address: 0x{:04X}", self.base_address);
        let _ = writeln!(text, "Access:       {}", self.scheme.name());
        if let Some(note) = &self.note {
            let _ = writeln!(text, "Note:         {note}");
        }
        let _ = writeln!(text);
        let _ = writeln!(text, "Hardware Monitor Registers");
        let _ = writeln!(text);
        let _ = writeln!(
            text,
            "        00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F"
        );
        let _ = writeln!(text);
        for row in &self.rows {
            let _ = write!(text, " {:04X}  ", row.address);
            for (byte, valid) in row.bytes.iter().zip(row.valid) {
                if valid {
                    let _ = write!(text, " {byte:02X}");
                } else {
                    let _ = write!(text, " ??");
                }
            }
            let _ = writeln!(text);
        }
        text
    }
}

/// Reads the hardware monitor block of one chip.
pub(crate) struct HardwareMonitor<'a> {
    ports: &'a dyn PortAccess,
    base: u16,
    scheme: AccessScheme,
    /// Whether the ITE read back check has to be skipped for this chip.
    skip_read_back: bool,
    /// Whether the EC window stayed busy past [`EC_WAIT`] once already.
    ///
    /// A monitor lives for one hold of the bus lock, and a window another
    /// program has not freed in half a second will not be free for the next
    /// register of the same hold either. Without this a read of an NCT6687D -
    /// some fifty registers - waited half a second for each of them, about
    /// 26 s inside the system wide lock.
    window_busy: Cell<bool>,
}

impl<'a> HardwareMonitor<'a> {
    /// Binds to a chip whose block is reachable at `base`.
    pub(crate) fn new(ports: &'a dyn PortAccess, base: u16, scheme: AccessScheme) -> Self {
        Self {
            ports,
            base,
            scheme,
            skip_read_back: false,
            window_busy: Cell::new(false),
        }
    }

    /// Turns off the ITE read back check for a chip known to fail it.
    ///
    /// LHM does this for the IT8688E (`IT87XX.cs:562-564`).
    pub(crate) fn without_read_back_check(mut self) -> Self {
        self.skip_read_back = true;
        self
    }

    /// Reads the active bank of an ITE chip without changing it.
    pub(crate) fn ite_active_bank(&self) -> Result<u8, HwError> {
        let (value, _) = self.read_ite(u16::from(ITE_BANK_REGISTER))?;
        Ok((value >> 5) & 0x03)
    }

    /// Writes one register.
    ///
    /// Every scheme has its own sequence, and a write sent with the wrong one
    /// would land in a register nobody chose - which on a fan controller means
    /// a fan at an unknown speed.
    ///
    /// Through the EC window a write is a read's sequence with the value sent
    /// in place of the one read: wait for the window, claim it, page, index,
    /// value, release (LHM `Nct677X.cs:1306-1336`, `WriteByte`). Where the
    /// window stays busy the template forces it; here the write fails, as a
    /// read does, rather than take a window another program holds.
    ///
    /// On the flat scheme the register goes to the address port and the value
    /// to the data port, and nothing answers back (LHM `F718XX.cs:239-243`,
    /// `WriteByte`).
    ///
    /// On the ITE scheme the address port is read back after the value went
    /// out, as LHM does after every write (`IT87XX.cs`, `WriteByte`): a
    /// register number that did not stick means the value went somewhere
    /// else, and that is said rather than taken for a write. The IT8688E,
    /// which does not echo, is exempt as on reading.
    pub(crate) fn write_byte(&self, address: u16, value: u8) -> Result<(), HwError> {
        match self.scheme {
            AccessScheme::Banked => {
                let [bank, register] = address.to_be_bytes();
                let address_port = self.base.wrapping_add(ADDRESS_PORT_OFFSET);
                let data_port = self.base.wrapping_add(DATA_PORT_OFFSET);

                self.ports.port_write(address_port, BANK_SELECT_REGISTER)?;
                self.ports.port_write(data_port, bank)?;
                self.ports.port_write(address_port, register)?;
                self.ports.port_write(data_port, value)
            }
            AccessScheme::IteIndexed => {
                let [_, register] = address.to_be_bytes();
                let address_port = self.base.wrapping_add(ADDRESS_PORT_OFFSET);
                let data_port = self.base.wrapping_add(DATA_PORT_OFFSET);

                self.ports.port_write(address_port, register)?;
                self.ports.port_write(data_port, value)?;
                let echoed = self.ports.port_read(address_port)?;
                if echoed == register || self.skip_read_back {
                    Ok(())
                } else {
                    Err(HwError::Implausible(format!(
                        "register 0x{register:02X} did not stick for the write (0x{echoed:02X})"
                    )))
                }
            }
            AccessScheme::Flat => {
                let [_, register] = address.to_be_bytes();
                self.ports
                    .port_write(self.base.wrapping_add(ADDRESS_PORT_OFFSET), register)?;
                self.ports
                    .port_write(self.base.wrapping_add(DATA_PORT_OFFSET), value)
            }
            AccessScheme::EcSpace => self.write_ec_space(address, value),
        }
    }

    /// Reads one register.
    ///
    /// The second value says whether the read can be trusted. Only the ITE
    /// scheme can answer that; the Nuvoton schemes always report `true`
    /// because they offer no way to check.
    pub(crate) fn read_byte(&self, address: u16) -> Result<(u8, bool), HwError> {
        match self.scheme {
            AccessScheme::Banked => self.read_banked(address).map(|value| (value, true)),
            AccessScheme::EcSpace => self.read_ec_space(address).map(|value| (value, true)),
            AccessScheme::IteIndexed => self.read_ite(address),
            AccessScheme::Flat => self.read_flat(address).map(|value| (value, true)),
        }
    }

    /// ITE read: select the register, read the value, read the selection back.
    ///
    /// LHM `IT87XX.cs:558-567`. The read back is what makes a failed access
    /// visible: if the register number does not come back, the value did not
    /// come from the register that was asked for. LHM exempts the IT8688E, which is
    /// known not to return what was written; on that chip every byte is
    /// therefore reported as unchecked rather than as failed.
    fn read_ite(&self, address: u16) -> Result<(u8, bool), HwError> {
        let [_, register] = address.to_be_bytes();
        let address_port = self.base.wrapping_add(ADDRESS_PORT_OFFSET);
        let data_port = self.base.wrapping_add(DATA_PORT_OFFSET);

        self.ports.port_write(address_port, register)?;
        let value = self.ports.port_read(data_port)?;
        let echoed = self.ports.port_read(address_port)?;
        Ok((value, echoed == register || self.skip_read_back))
    }

    /// Flat read: the register to the address port, the value from the data
    /// port. Nothing answers back, so nothing is checked - the address port
    /// is not read back on these chips.
    fn read_flat(&self, address: u16) -> Result<u8, HwError> {
        let [_, register] = address.to_be_bytes();
        self.ports
            .port_write(self.base.wrapping_add(ADDRESS_PORT_OFFSET), register)?;
        self.ports
            .port_read(self.base.wrapping_add(DATA_PORT_OFFSET))
    }

    /// Banked read: select the bank, select the register, read the data.
    ///
    /// LHM `Nct677X.cs:1251-1258`. The bank is written before every read rather
    /// than cached: caching is only sound while nothing else touches the chip, and a
    /// diagnostic run is the wrong place to trade robustness for speed.
    fn read_banked(&self, address: u16) -> Result<u8, HwError> {
        let [bank, register] = address.to_be_bytes();
        let address_port = self.base.wrapping_add(ADDRESS_PORT_OFFSET);
        let data_port = self.base.wrapping_add(DATA_PORT_OFFSET);

        self.ports.port_write(address_port, BANK_SELECT_REGISTER)?;
        self.ports.port_write(data_port, bank)?;
        self.ports.port_write(address_port, register)?;
        self.ports.port_read(data_port)
    }

    /// EC space read: wait for the window, claim a page, read, release.
    ///
    /// LHM `Nct677X.cs:1261-1291`.
    fn read_ec_space(&self, address: u16) -> Result<u8, HwError> {
        let index_port = self.base.wrapping_add(EC_INDEX_PORT_OFFSET);
        let data_port = self.base.wrapping_add(EC_DATA_PORT_OFFSET);
        self.through_window(address, |index| {
            self.ports.port_write(index_port, index)?;
            self.ports.port_read(data_port)
        })
    }

    /// EC space write: wait for the window, claim a page, write, release.
    fn write_ec_space(&self, address: u16, value: u8) -> Result<(), HwError> {
        let index_port = self.base.wrapping_add(EC_INDEX_PORT_OFFSET);
        let data_port = self.base.wrapping_add(EC_DATA_PORT_OFFSET);
        self.through_window(address, |index| {
            self.ports.port_write(index_port, index)?;
            self.ports.port_write(data_port, value)
        })
    }

    /// Waits for the EC window, claims it on `address`'s page, does `access`
    /// with its index, and releases the window - whatever `access` returned.
    ///
    /// The release comes after a failed step as well. A page left claimed is
    /// a window every later access waits half a second for and then gives up
    /// on, this program's and every other's, until the machine restarts: the
    /// write to a fan's mode and the hand-back of it as much as a reading.
    /// LHM releases after the access too, "free access for other
    /// instances" (`Nct677X.cs:1289-1290` reading, `:1335-1336` writing).
    fn through_window<T>(
        &self,
        address: u16,
        access: impl FnOnce(u8) -> Result<T, HwError>,
    ) -> Result<T, HwError> {
        let [page, index] = address.to_be_bytes();
        let page_port = self.base.wrapping_add(EC_PAGE_PORT_OFFSET);

        self.wait_for_window(page_port)?;
        let done = self
            .ports
            .port_write(page_port, EC_PAGE_FREE)
            .and_then(|()| self.ports.port_write(page_port, page))
            .and_then(|()| access(index));
        let released = self.ports.port_write(page_port, EC_PAGE_FREE);
        let value = done?;
        released?;
        Ok(value)
    }

    /// Waits until the EC page register reports the window as free.
    ///
    /// Once in a monitor's life: a window that stayed busy is not waited for
    /// again by the same monitor ([`HardwareMonitor::window_busy`]).
    fn wait_for_window(&self, page_port: u16) -> Result<(), HwError> {
        let busy = || {
            HwError::Busy(
                "EC space stayed busy for 500 ms - another program is holding it".to_owned(),
            )
        };
        if self.window_busy.get() {
            return Err(busy());
        }
        let deadline = Instant::now() + EC_WAIT;
        loop {
            if self.ports.port_read(page_port)? == EC_PAGE_FREE {
                return Ok(());
            }
            if Instant::now() >= deadline {
                self.window_busy.set(true);
                return Err(busy());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Reads every register row this chip is worth dumping.
    ///
    /// Banked chips use the row list from LHM; EC space chips are swept
    /// completely, as LHM does (`Nct677X.cs:1224-1240`), because their address
    /// space is dense.
    pub(crate) fn dump_rows(&self) -> Result<Vec<DumpRow>, HwError> {
        let starts: Vec<u16> = match self.scheme {
            AccessScheme::Banked => BANKED_ROWS.to_vec(),
            AccessScheme::EcSpace => (0..=0xFFu16).map(|row| row << 4).collect(),
            // The ITE environment controller has 176 registers, and LHM dumps
            // exactly those (`IT87XX.cs:380`).
            AccessScheme::IteIndexed => (0..=0x0Au16).map(|row| row << 4).collect(),
            AccessScheme::Flat => (0..=0x0Fu16).map(|row| row << 4).collect(),
        };

        let mut rows = Vec::with_capacity(starts.len());
        for address in starts {
            let mut bytes = [0u8; 16];
            let mut valid = [true; 16];
            for (offset, (byte, is_valid)) in (0u16..).zip(bytes.iter_mut().zip(&mut valid)) {
                let (value, ok) = self.read_byte(address | offset)?;
                *byte = value;
                *is_valid = ok;
            }
            rows.push(DumpRow {
                address,
                bytes,
                valid,
            });
        }
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Records every port access so a read can be checked against the sequence
    /// LibreHardwareMonitor performs.
    struct FakePorts {
        log: RefCell<Vec<String>>,
        value: u8,
    }

    impl FakePorts {
        fn new(value: u8) -> Self {
            Self {
                log: RefCell::new(Vec::new()),
                value,
            }
        }
    }

    impl PortAccess for FakePorts {
        fn port_read(&self, port: u16) -> Result<u8, HwError> {
            self.log.borrow_mut().push(format!("r {port:04X}"));
            Ok(self.value)
        }

        fn port_write(&self, port: u16, value: u8) -> Result<(), HwError> {
            self.log
                .borrow_mut()
                .push(format!("w {port:04X}={value:02X}"));
            Ok(())
        }
    }

    #[test]
    fn banked_read_follows_the_documented_sequence() {
        let ports = FakePorts::new(0x42);
        let hwm = HardwareMonitor::new(&ports, 0x0290, AccessScheme::Banked);

        assert_eq!(hwm.read_byte(0x0473).unwrap(), (0x42, true));
        assert_eq!(
            ports.log.borrow().as_slice(),
            [
                "w 0295=4E", // address port: select the bank register
                "w 0296=04", // data port: bank 4
                "w 0295=73", // address port: register 0x73
                "r 0296",    // data port: the value
            ]
        );
    }

    #[test]
    fn flat_write_is_the_register_then_the_value() {
        let ports = FakePorts::new(0x00);
        let hwm = HardwareMonitor::new(&ports, 0x0A00, AccessScheme::Flat);

        hwm.write_byte(0x0096, 0x0F).unwrap();
        assert_eq!(
            ports.log.borrow().as_slice(),
            [
                "w 0A05=96", // address port: the register
                "w 0A06=0F", // data port: the value
            ]
        );
    }

    #[test]
    fn ec_space_write_claims_writes_and_releases_the_window() {
        let ports = FakePorts::new(EC_PAGE_FREE);
        let hwm = HardwareMonitor::new(&ports, 0x0A20, AccessScheme::EcSpace);

        hwm.write_byte(0x0A28, 0x80).unwrap();
        assert_eq!(
            ports.log.borrow().as_slice(),
            [
                "r 0A24",    // the window is free
                "w 0A24=FF", // claimed
                "w 0A24=0A", // page
                "w 0A25=28", // index
                "w 0A26=80", // the value
                "w 0A24=FF", // released
            ]
        );

        // A window another program holds is not taken.
        let busy = FakePorts::new(0x0A);
        assert!(
            HardwareMonitor::new(&busy, 0x0A20, AccessScheme::EcSpace)
                .write_byte(0x0A28, 0x80)
                .is_err()
        );
    }

    #[test]
    fn ec_space_read_claims_and_releases_the_window() {
        let ports = FakePorts::new(EC_PAGE_FREE);
        let hwm = HardwareMonitor::new(&ports, 0x0A20, AccessScheme::EcSpace);

        hwm.read_byte(0x0123).unwrap();
        let log = ports.log.borrow();
        assert_eq!(log.first().map(String::as_str), Some("r 0A24"));
        assert_eq!(log.last().map(String::as_str), Some("w 0A24=FF"));
        assert!(
            log.contains(&"w 0A24=01".to_owned()),
            "page not selected: {log:?}"
        );
        assert!(
            log.contains(&"w 0A25=23".to_owned()),
            "index not selected: {log:?}"
        );
    }

    /// Answers the EC window's page register as free and refuses every
    /// access to its data register, as a failed request to the driver would.
    struct RefusingData {
        log: RefCell<Vec<String>>,
    }

    impl PortAccess for RefusingData {
        fn port_read(&self, port: u16) -> Result<u8, HwError> {
            self.log.borrow_mut().push(format!("r {port:04X}"));
            if port == 0x0A26 {
                Err(HwError::Denied("refused".to_owned()))
            } else {
                Ok(EC_PAGE_FREE)
            }
        }

        fn port_write(&self, port: u16, value: u8) -> Result<(), HwError> {
            self.log
                .borrow_mut()
                .push(format!("w {port:04X}={value:02X}"));
            if port == 0x0A26 {
                Err(HwError::Denied("refused".to_owned()))
            } else {
                Ok(())
            }
        }
    }

    /// A step that fails with the page claimed still releases it -
    /// otherwise every later access, this program's and every other's, finds
    /// the window busy for the rest of the machine's run.
    #[test]
    fn a_failed_ec_access_still_releases_the_window() {
        let ports = RefusingData {
            log: RefCell::new(Vec::new()),
        };
        let hwm = HardwareMonitor::new(&ports, 0x0A20, AccessScheme::EcSpace);

        assert!(hwm.read_byte(0x0123).is_err());
        assert_eq!(
            ports.log.borrow().as_slice(),
            [
                "r 0A24",    // the window is free
                "w 0A24=FF", // claimed
                "w 0A24=01", // page
                "w 0A25=23", // index
                "r 0A26",    // refused
                "w 0A24=FF", // released all the same
            ]
        );

        ports.log.borrow_mut().clear();
        assert!(hwm.write_byte(0x0A28, 0x80).is_err());
        assert_eq!(
            ports.log.borrow().last().map(String::as_str),
            Some("w 0A24=FF"),
            "{:?}",
            ports.log.borrow()
        );
    }

    /// A window another program holds is waited for once per monitor,
    /// not once per register - a read of an NCT6687D asks for some fifty.
    #[test]
    fn a_busy_ec_window_is_waited_for_once() {
        let busy = FakePorts::new(0x0A);
        let hwm = HardwareMonitor::new(&busy, 0x0A20, AccessScheme::EcSpace);

        let started = Instant::now();
        // Busy, and not a failed access: the service reports it as a held
        // window (ADR-0209).
        assert!(matches!(hwm.read_byte(0x0123), Err(HwError::Busy(_))));
        assert!(started.elapsed() >= EC_WAIT, "{:?}", started.elapsed());

        busy.log.borrow_mut().clear();
        let again = Instant::now();
        assert!(hwm.read_byte(0x0124).is_err());
        assert!(hwm.write_byte(0x0A28, 0x80).is_err());
        assert!(
            again.elapsed() < Duration::from_millis(100),
            "{:?}",
            again.elapsed()
        );
        // Not even looked at again, and nothing claimed that is not ours.
        assert!(busy.log.borrow().is_empty(), "{:?}", busy.log.borrow());

        // A monitor of the next hold of the lock asks again.
        let next = HardwareMonitor::new(&busy, 0x0A20, AccessScheme::EcSpace);
        let _ = next.read_byte(0x0123);
        assert!(!busy.log.borrow().is_empty());
    }

    #[test]
    fn ite_read_checks_that_the_register_was_accepted() {
        let ports = FakePorts::new(0x33);
        let hwm = HardwareMonitor::new(&ports, 0x0A40, AccessScheme::IteIndexed);

        // The fake echoes 0x33 on every read, so selecting register 0x33 passes
        // the read back check and selecting 0x12 fails it.
        assert_eq!(hwm.read_byte(0x0033).unwrap(), (0x33, true));
        assert_eq!(hwm.read_byte(0x0012).unwrap(), (0x33, false));
        assert_eq!(
            ports.log.borrow().as_slice(),
            [
                "w 0A45=33", // address port: select the register
                "r 0A46",    // data port: the value
                "r 0A45",    // address port: did it take the register?
                "w 0A45=12",
                "r 0A46",
                "r 0A45",
            ]
        );
    }

    #[test]
    fn the_it8688e_exemption_marks_bytes_as_readable() {
        let ports = FakePorts::new(0x00);
        let hwm = HardwareMonitor::new(&ports, 0x0A40, AccessScheme::IteIndexed)
            .without_read_back_check();

        // Register 0x12 never comes back, but the chip is known for that.
        assert_eq!(hwm.read_byte(0x0012).unwrap(), (0x00, true));
    }

    #[test]
    fn the_active_ite_bank_comes_from_bits_five_and_six() {
        let ports = FakePorts::new(0b0100_0000);
        let hwm = HardwareMonitor::new(&ports, 0x0A40, AccessScheme::IteIndexed);

        assert_eq!(hwm.ite_active_bank().unwrap(), 2);
        // Selecting the register is the only write a read may perform. Anything
        // written to the data port would be a change of chip state.
        let log = ports.log.borrow();
        assert_eq!(
            log.iter().filter(|entry| entry.starts_with('w')).count(),
            1,
            "{log:?}"
        );
        assert_eq!(log.first().map(String::as_str), Some("w 0A45=06"));
    }

    #[test]
    fn the_row_list_matches_the_source_it_came_from() {
        // Guards against a silent edit: the list is a verbatim copy of LHM's,
        // and its length, both ends and its alignment are cheap to assert.
        assert_eq!(BANKED_ROWS.len(), 100);
        assert_eq!(BANKED_ROWS[0], 0x0000);
        assert_eq!(BANKED_ROWS[BANKED_ROWS.len() - 1], 0x80F0);
        assert!(BANKED_ROWS.iter().all(|row| row % 16 == 0));
    }

    /// The reference dump of an ASUS H87M-PRO with an NCT6791D: registers
    /// recorded on that machine independently of HardwareCockpit, the second
    /// source of ADR-0014.
    ///
    /// Kept as the reference for the banked scheme: it was taken on an ASUS
    /// H87M-PRO.
    const REFERENCE_DUMP: &str = include_str!(
        "../../../../docs/03-hardware/register-dumps/nct6791d-asus-h87m-pro-2026-09-20.txt"
    );

    /// Pulls the row addresses out of a register dump's hex table.
    fn rows_of(report: &str) -> Vec<u16> {
        report
            .lines()
            .filter_map(|line| {
                let line = line.strip_prefix(' ')?;
                let (address, rest) = line.split_once("  ")?;
                // A row carries sixteen two digit values; the header line above
                // the table looks similar enough to need excluding.
                let values = rest.split_whitespace().count();
                if values == 16 && address.len() == 4 {
                    u16::from_str_radix(address, 16).ok()
                } else {
                    None
                }
            })
            .collect()
    }

    /// The same machine, read by HardwareCockpit itself.
    ///
    /// Together with [`REFERENCE_DUMP`] this is the evidence that the banked
    /// scheme reads the register space the reference dump shows.
    const OWN_DUMP: &str = include_str!(
        "../../../../docs/03-hardware/register-dumps/nct6791d-asus-h87m-pro-2026-09-20-hwcockpit.txt"
    );

    /// Pulls address and the sixteen values out of every row of a dump.
    fn registers_of(report: &str) -> Vec<(u16, Vec<u8>)> {
        report
            .lines()
            .filter_map(|line| {
                let line = line.strip_prefix(' ')?;
                let (address, rest) = line.split_once("  ")?;
                let values: Vec<u8> = rest
                    .split_whitespace()
                    .filter_map(|byte| u8::from_str_radix(byte, 16).ok())
                    .collect();
                if values.len() == 16 && address.len() == 4 {
                    Some((u16::from_str_radix(address, 16).ok()?, values))
                } else {
                    None
                }
            })
            .collect()
    }

    #[test]
    fn our_dump_and_the_reference_dump_cover_the_same_registers() {
        let reference = registers_of(REFERENCE_DUMP);
        let own = registers_of(OWN_DUMP);

        assert_eq!(own.len(), reference.len(), "row count");
        let reference_addresses: Vec<u16> = reference.iter().map(|(a, _)| *a).collect();
        let own_addresses: Vec<u16> = own.iter().map(|(a, _)| *a).collect();
        assert_eq!(own_addresses, reference_addresses, "row addresses");
    }

    #[test]
    fn no_register_is_present_in_one_dump_and_absent_in_the_other() {
        // The decisive check. Sensor values differ between two runs and must be
        // allowed to; what may not differ is which registers answer at all. A
        // register reading 0xFF in one dump and a value in the other would mean
        // the two reads are not looking at the same place.
        for ((address, reference), (_, own)) in registers_of(REFERENCE_DUMP)
            .iter()
            .zip(registers_of(OWN_DUMP))
        {
            for (offset, (theirs, ours)) in reference.iter().zip(&own).enumerate() {
                assert_eq!(
                    *theirs == 0xFF,
                    *ours == 0xFF,
                    "register 0x{:04X}: reference 0x{theirs:02X}, own 0x{ours:02X}",
                    address + u16::try_from(offset).unwrap_or(0)
                );
            }
        }
    }

    #[test]
    fn the_mirrored_voltage_block_is_consistent_within_each_dump() {
        // The NCT6791D mirrors the voltage block at 0x20 to 0x480. Reading with
        // a wrong bank would break that mirror inside a single dump, which no
        // comparison of two dumps could catch.
        for (label, dump) in [("reference", REFERENCE_DUMP), ("own", OWN_DUMP)] {
            let rows = registers_of(dump);
            let find = |address: u16| {
                rows.iter()
                    .find(|(start, _)| *start == address)
                    .map(|(_, values)| values.clone())
                    .unwrap_or_default()
            };
            let low = find(0x0020);
            let high = find(0x0480);
            assert_eq!(low[..7], high[..7], "{label}: mirror at 0x20 / 0x480");
        }
    }

    #[test]
    fn the_row_list_matches_the_reference_dump() {
        // The strongest check available without the hardware: the addresses
        // this module asks for are exactly the ones the reference dump holds
        // from a real NCT6791D. A transcription slip in the list would show up here.
        let rows = rows_of(REFERENCE_DUMP);
        assert_eq!(rows.len(), BANKED_ROWS.len(), "row count");
        assert_eq!(rows, BANKED_ROWS.to_vec(), "row addresses");
    }

    #[test]
    fn the_reference_dump_names_the_chip_it_came_from() {
        assert!(REFERENCE_DUMP.contains("Chip Id: 0xC803"), "chip id");
        assert!(
            REFERENCE_DUMP.contains("Base Address: 0x0290"),
            "base address"
        );
    }

    #[test]
    fn a_dump_renders_like_the_reference_dump() {
        let dump = RegisterDump {
            chip: "Nuvoton NCT6798D".to_owned(),
            id: 0xD42B,
            layout_id: 0xD42B,
            revision: 0x2B,
            base_address: 0x0290,
            scheme: AccessScheme::Banked,
            rows: vec![DumpRow {
                address: 0x0400,
                bytes: [0xFF; 16],
                valid: [true; 16],
            }],
            note: None,
        };

        let text = dump.to_text();
        assert!(text.contains("Chip Id:      0xD42B"), "{text}");
        assert!(
            text.contains(" 0400   FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF"),
            "{text}"
        );
    }

    #[test]
    fn an_unreadable_byte_is_marked_instead_of_printed() {
        let mut valid = [true; 16];
        valid[3] = false;
        let dump = RegisterDump {
            chip: "ITE IT8628E".to_owned(),
            id: 0x8628,
            layout_id: 0x8628,
            revision: 0x28,
            base_address: 0x0A40,
            scheme: AccessScheme::IteIndexed,
            rows: vec![DumpRow {
                address: 0x0000,
                bytes: [0x11; 16],
                valid,
            }],
            note: Some("active bank 0, not changed by this run".to_owned()),
        };

        let text = dump.to_text();
        assert!(text.contains(" 11 11 11 ?? 11"), "{text}");
        assert!(text.contains("Note:         active bank 0"), "{text}");
    }
}
