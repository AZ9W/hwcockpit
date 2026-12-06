// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>)
//          LibreHardwareMonitorLib/Hardware/Memory/MemoryGroup.cs
//            - lines 145-174: every SPD address of a bus, one module each
//            - line 189: a module named by its place on the bus, not by a
//              socket
//          LibreHardwareMonitorLib/Hardware/Memory/DimmMemory.cs
//            - lines 21-41: a temperature only where the module reports a
//              sensor
//            - lines 55-58: one reading per update
//          LibreHardwareMonitorLib/Hardware/Memory/Sensors/SpdThermalSensor.cs
//            - lines 14-22: a reading that fails leaves the value as it is
//              there; here it is a missing value (ADR-0026)
//          LibreHardwareMonitorLib/RAMSPDToolkitDriver.cs
//            - lines 10-13 and 25-64: the controller's PawnIO module, loaded
//              by its kind
//
//! The memory modules' temperatures over the SMBus (F-035, ADR-0180).
//!
//! # Reads only, by construction (ADR-0180)
//!
//! The SMBus is one bus per controller, shared by everything the board maker
//! put on it: the modules' SPD EEPROMs, whose contents a stray "write byte"
//! changes, and on DDR4 the commands beside them that lock a quarter of an
//! EEPROM for good. The PawnIO modules do not stand in the way - their
//! transfer takes any address, either direction and every protocol
//! (`SmbusI801.p`, lines 786-820; `SmbusPIIX4.p`, lines 623-655, release
//! 0.2.11) - so what goes on the bus is decided here, and here there is
//! nothing but reading:
//!
//! - [`Read`] is the one transaction there is: "read byte data" or "read
//!   word data", nothing else. There is no write variant to refuse.
//! - Its device is a [`Device`]: a module's thermal sensor at 18h-1Fh or its
//!   SPD device at 50h-57h, made from a [`Slot`] of 0 to 7. No other address
//!   can be named.
//! - [`Read::transfer`] is the only place the module's arguments are made,
//!   and its direction is the constant read. The tests pin it for every read
//!   that can be built, and pin every transaction a scan and a cycle send
//!   against a recorded log.
//! - The module itself is called through [`Call`] alone, and [`Call`] has
//!   three cases: the read transfer, the Intel module's question whether the
//!   firmware set the SPD write disable, and the AMD module's question which
//!   port is selected, asked with -1. Two of the modules' functions write as
//!   soon as they are given anything else - `ioctl_piix4_port_sel` moves the
//!   port, `ioctl_clock_freq` sets the clock (`SmbusPIIX4.p`, lines 473-484
//!   and 615-618) -, so the port is never asked with anything but -1 and the
//!   clock never at all. A test pins every module call a scan makes, on
//!   either controller, against a recorded log.
//!
//! # What the modules write to the controller
//!
//! Reading over the bus writes nothing to a device on it, but the module
//! drives the controller's own registers to do it, and puts back what it
//! changes - the register of the transfer is the controller's, not a
//! device's:
//!
//! - **`SmbusI801`:** takes the in-use semaphore and releases it with the
//!   status flags (`SmbusI801.p`, lines 596-622), clears stale status flags
//!   (239-256), clears the CRC bit of the auxiliary control (640-646, as the
//!   transfer's own setting), turns interrupts off for the transfer and
//!   restores the host control (326-338), fills the address and command
//!   registers (485-526), and where the PCI command register has memory
//!   decoding off, turns it on for the call and off again (826-839,
//!   995-1008).
//! - **`SmbusPIIX4`:** resets stale status flags (191-207, also before the
//!   port is asked, line 447), fills the address, command and control
//!   registers (306-358), starts the transfer and clears its status
//!   (237-299), and where the PCI command register has I/O decoding off,
//!   turns it on for the call and off again (661-674, 744-758).
//!
//! Every SMBus read of a register is itself a short write on the wire - the
//! device's address and the register's number, then a repeated start and the
//! read. It sets the device's pointer and nothing else: reading in the sense
//! of ADR-0087.
//!
//! # Which bus is touched (ADR-0180)
//!
//! Only where the firmware's table names DDR3, DDR4 or DDR5
//! ([`Generation::of`], `firmware::Module::kind`): soldered LP kinds have no
//! SPD device on the bus, and with no table, or only LP kinds, nothing is
//! touched.
//!
//! # What is looked for (ADR-0180)
//!
//! Sources: JEDEC JESD21-C (the JC-42.4 thermal sensor, the DDR3 and DDR4
//! SPD annexes) and JESD300-5 (the SPD5118 hub). The template's tree has none
//! of these registers; they come from a package it pulls in.
//!
//! - **DDR3 and DDR4:** the slot's SPD EEPROM at 50h+n answers a read of its
//!   byte 0, or there is no module. Its thermal sensor at 18h+n counts only
//!   where its capability (00h), configuration (01h), maker (06h) and device
//!   (07h) registers match the JC-42.4 pattern - the reserved bits of the
//!   first two clear, a maker that is neither nought nor all ones, and on
//!   DDR4 a device of 22xxh. Each register is 16 bits, most significant byte
//!   first. A sensor whose configuration has bit 8 set is switched off, and
//!   switching it on would be a write: the reason "sensor disabled".
//! - **DDR5:** the hub at 50h+n counts where MR0:MR1 read 51h 18h; MR5 bit 1
//!   says it has a sensor, MR26 bit 0 that the sensor is switched off. MR11
//!   is read: bit 3 is two-byte addressing, and bits 2-0 the page. A hub that
//!   answers MR0:MR1 with noughts while MR11 names a page other than 0 hides
//!   its registers until that page is changed - a write - or the machine
//!   loses power; JESD300-5 keeps them reachable, at least one maker's hub
//!   does not. Both are the reason "not readable" with their own code.
//!
//! # The two formats
//!
//! - **JC-42.4** (DDR3, DDR4), register 05h: bits 12-0 two's complement in
//!   1/16 °C, bits 15-13 alarm flags ([`jc42_celsius`]).
//! - **SPD5118** (DDR5), MR49:MR50, least significant byte first: bits 12-2
//!   two's complement in 1/4 °C ([`spd5118_celsius`]).
//!
//! # Where this parts company with the template
//!
//! - **No page is ever switched.** The template switches the page to read
//!   each module's maker and part number for its name (`MemoryGroup.cs`,
//!   line 186); the firmware's table names the modules already (ADR-0154),
//!   and a write on this bus has no restart for a remedy.
//! - **DDR3 sensors are read.** The template offers a temperature from DDR4
//!   on (`DimmMemory.cs`, lines 25-32); a DDR3 module that carries a JC-42.4
//!   sensor has the same register.
//! - **A module that cannot be read says why** ([`Unreadable`]), instead of
//!   being left out.
//! - **No retry task.** The template looks again four times 2.5 s apart when
//!   nothing answered (`MemoryGroup.cs`, lines 125-143); here the scan runs
//!   once, after waiting for the lock as a detection does, and a lock that
//!   stayed held is a reason of its own ([`Unscanned::BusBusy`]).

use std::time::Duration;

use crate::HwError;
use crate::cpu::Vendor;
use crate::modules::{self, Module, ModuleSource};
use crate::motherboard::bus_lock::{BusLock, DEFAULT_TIMEOUT};
use crate::pawnio::{Executor, Library};

/// A module's place on the bus: 0 to 7, its SPD address less 50h.
///
/// Not a socket: nothing read without a page says which socket an address
/// is, and the firmware's place names are not guessed at (ADR-0180).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Slot(u8);

impl Slot {
    /// Every place there is, in order.
    pub const ALL: [Slot; 8] = [
        Slot(0),
        Slot(1),
        Slot(2),
        Slot(3),
        Slot(4),
        Slot(5),
        Slot(6),
        Slot(7),
    ];

    /// The place `number`, where there is one.
    #[must_use]
    pub fn new(number: u8) -> Option<Self> {
        (number < 8).then_some(Self(number))
    }

    /// Its number, 0 to 7.
    #[must_use]
    pub fn number(self) -> u8 {
        self.0
    }
}

/// A device on a module, and the only devices HardwareCockpit talks to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    /// The thermal sensor of a DDR3 or DDR4 module, at 18h + slot.
    Sensor(Slot),
    /// The SPD device: a DDR3 or DDR4 module's EEPROM, a DDR5 module's hub,
    /// at 50h + slot.
    Spd(Slot),
}

/// Where the thermal sensors begin.
const SENSOR_BASE: u8 = 0x18;
/// Where the SPD devices begin.
const SPD_BASE: u8 = 0x50;

impl Device {
    /// Its 7-bit address: 18h-1Fh or 50h-57h, and nothing else.
    #[must_use]
    pub fn address(self) -> u8 {
        match self {
            Self::Sensor(slot) => SENSOR_BASE + slot.0,
            Self::Spd(slot) => SPD_BASE + slot.0,
        }
    }
}

/// How much one read brings back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Width {
    /// "Read byte data": one byte.
    Byte,
    /// "Read word data": two bytes, the first on the wire in the low half.
    Word,
}

/// The direction of a transfer in the module's arguments: read
/// (`SmbusI801.p`, lines 37-38; `SmbusPIIX4.p`, lines 40-41). The write
/// marker is nought, and it is written nowhere in this file.
const SMBUS_READ: u64 = 1;
/// The protocol "byte data" (`SmbusI801.p`, line 44; `SmbusPIIX4.p`,
/// line 47).
const PROTOCOL_BYTE_DATA: u64 = 2;
/// The protocol "word data" (`SmbusI801.p`, line 45; `SmbusPIIX4.p`,
/// line 48).
const PROTOCOL_WORD_DATA: u64 = 3;

/// One SMBus transaction - and the only kind there is: a read of one
/// register of a module's device (ADR-0180).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Read {
    device: Device,
    register: u8,
    width: Width,
}

impl Read {
    /// "Read byte data" of `register`.
    #[must_use]
    pub const fn byte(device: Device, register: u8) -> Self {
        Self {
            device,
            register,
            width: Width::Byte,
        }
    }

    /// "Read word data" of `register` and the one after it.
    #[must_use]
    pub const fn word(device: Device, register: u8) -> Self {
        Self {
            device,
            register,
            width: Width::Word,
        }
    }

    /// The device it goes to.
    #[must_use]
    pub fn device(self) -> Device {
        self.device
    }

    /// The register it reads.
    #[must_use]
    pub fn register(self) -> u8 {
        self.register
    }

    /// How much it brings back.
    #[must_use]
    pub fn width(self) -> Width {
        self.width
    }

    /// The arguments of `ioctl_smbus_xfer`: address, direction, command,
    /// protocol (`SmbusI801.p`, line 795; `SmbusPIIX4.p`, line 630). The
    /// direction is read, always; no data follows, because a read carries
    /// none.
    #[must_use]
    pub fn transfer(self) -> [u64; 4] {
        let protocol = match self.width {
            Width::Byte => PROTOCOL_BYTE_DATA,
            Width::Word => PROTOCOL_WORD_DATA,
        };
        [
            u64::from(self.device.address()),
            SMBUS_READ,
            u64::from(self.register),
            protocol,
        ]
    }

    /// The value it brought back, cut to its width.
    fn cut(self, raw: u64) -> u16 {
        match self.width {
            Width::Byte => (raw & 0xFF) as u16,
            Width::Word => (raw & 0xFFFF) as u16,
        }
    }
}

/// A bus that answers reads. Nothing else can be asked of it.
pub trait Bus {
    /// Sends one read and gives what came back: a byte in the low half, or a
    /// word with the first byte on the wire in the low half. An error where
    /// nothing answered or the controller refused - a scan cannot tell the
    /// two apart and does not need to.
    ///
    /// # Errors
    ///
    /// Where nothing answered or the controller refused - for a module's bus,
    /// what [`Calls::call`] reports.
    fn read(&mut self, read: Read) -> Result<u16, HwError>;
}

/// A generation of memory whose modules may carry a temperature on the bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Generation {
    /// DDR3: an EEPROM, and a JC-42.4 sensor where the maker fitted one.
    Ddr3,
    /// DDR4: an EEPROM, and a JC-42.4 sensor of device 22xxh where fitted.
    Ddr4,
    /// DDR5: an SPD5118 hub with its own sensor.
    Ddr5,
}

impl Generation {
    /// The generation the firmware's kind names (`firmware::Module::kind`),
    /// where it is one whose modules sit on the bus. LPDDR kinds are
    /// soldered and have no SPD device there.
    #[must_use]
    pub fn of(kind: &str) -> Option<Self> {
        match kind {
            "DDR3" => Some(Self::Ddr3),
            "DDR4" => Some(Self::Ddr4),
            "DDR5" => Some(Self::Ddr5),
            _ => None,
        }
    }

    /// The generations of a list of kinds, each once, in order - nothing
    /// where none is on the bus, and then the bus is not touched.
    #[must_use]
    pub fn of_all<'a>(kinds: impl IntoIterator<Item = &'a str>) -> Vec<Self> {
        let mut found: Vec<Self> = kinds.into_iter().filter_map(Self::of).collect();
        found.sort_unstable();
        found.dedup();
        found
    }
}

/// What a temperature is read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Thermometer {
    /// A JC-42.4 sensor of a DDR3 or DDR4 module, at 18h + slot.
    Jc42,
    /// The sensor of a DDR5 module's SPD5118 hub, at 50h + slot.
    Spd5118,
}

impl Thermometer {
    /// A language-neutral code: `jc42` or `spd5118`.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Jc42 => "jc42",
            Self::Spd5118 => "spd5118",
        }
    }
}

/// Why a module that is there has no temperature that can be read
/// (ADR-0180): each would need a write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unreadable {
    /// A DDR3 or DDR4 module with no JC-42.4 sensor at 18h + slot, or a DDR5
    /// hub that says it has none.
    NoSensor,
    /// A sensor switched off: JC-42.4 configuration bit 8, MR26 bit 0.
    SensorDisabled,
    /// A DDR5 hub that hides its registers while a page other than 0 is
    /// selected.
    RegistersHidden,
    /// A DDR5 hub in two-byte addressing, MR11 bit 3.
    TwoByteAddressing,
}

impl Unreadable {
    /// A language-neutral code the window translates.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::NoSensor => "no_sensor",
            Self::SensorDisabled => "sensor_disabled",
            Self::RegistersHidden => "registers_hidden",
            Self::TwoByteAddressing => "two_byte_addressing",
        }
    }
}

/// A module that answered on the bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    /// Its place on the bus.
    pub slot: Slot,
    /// What its temperature is read from, or why it cannot be.
    pub temperature: Result<Thermometer, Unreadable>,
}

// --- The registers ---------------------------------------------------------

/// JC-42.4: the capability register.
const JC42_CAPABILITY: u8 = 0x00;
/// JC-42.4: the configuration register.
const JC42_CONFIGURATION: u8 = 0x01;
/// JC-42.4: the temperature.
const JC42_TEMPERATURE: u8 = 0x05;
/// JC-42.4: the maker.
const JC42_MAKER: u8 = 0x06;
/// JC-42.4: the device and its revision.
const JC42_DEVICE: u8 = 0x07;
/// JC-42.4 capability bits 15-8: reserved, read as nought.
const JC42_CAPABILITY_RESERVED: u16 = 0xFF00;
/// JC-42.4 configuration bits 15-11: reserved, read as nought.
const JC42_CONFIGURATION_RESERVED: u16 = 0xF800;
/// JC-42.4 configuration bit 8: the sensor is shut down.
const JC42_SHUTDOWN: u16 = 1 << 8;
/// The device of a DDR4 module's sensor (TSE2004av), in its high byte.
const JC42_DDR4_DEVICE: u16 = 0x2200;

/// DDR3/DDR4 SPD: byte 0 of the EEPROM, read to see whether one answers.
const SPD_FIRST_BYTE: u8 = 0x00;

/// SPD5118: MR0, the device type's high byte; MR1 follows it.
const HUB_TYPE: u8 = 0x00;
/// What MR0:MR1 read on an SPD5118 hub, as a word: MR0 51h low, MR1 18h high.
const HUB_TYPE_WORD: u16 = 0x1851;
/// SPD5118: MR5, the capabilities.
const HUB_CAPABILITY: u8 = 0x05;
/// MR5 bit 1: the hub has a temperature sensor.
const HUB_HAS_SENSOR: u16 = 1 << 1;
/// SPD5118: MR11, the legacy mode: the page and the addressing.
const HUB_LEGACY_MODE: u8 = 0x0B;
/// MR11 bits 2-0: the page selected.
const HUB_PAGE: u16 = 0x07;
/// MR11 bit 3: two-byte addressing.
const HUB_TWO_BYTE: u16 = 1 << 3;
/// MR11 bits 7-4: reserved, read as nought.
const HUB_LEGACY_RESERVED: u16 = 0xF0;
/// SPD5118: MR26, the sensor's configuration.
const HUB_SENSOR_CONFIGURATION: u8 = 0x1A;
/// MR26 bit 0: the sensor is switched off.
const HUB_SENSOR_DISABLED: u16 = 1 << 0;
/// SPD5118: MR49, the temperature's low byte; MR50 follows it.
const HUB_TEMPERATURE: u8 = 0x31;

// --- Detection --------------------------------------------------------------

/// Looks at every slot for the generations the firmware names, in slot
/// order, and says what answered (ADR-0180).
///
/// Nothing at all for no generation. The caller holds the SMBus lock.
pub fn detect(bus: &mut dyn Bus, generations: &[Generation]) -> Vec<Found> {
    let hubs = generations.contains(&Generation::Ddr5);
    let eeproms = generations
        .iter()
        .any(|generation| matches!(generation, Generation::Ddr3 | Generation::Ddr4));
    // A DDR4 sensor is a TSE2004av; a DDR3 sensor may be any JC-42.4 part.
    let only_ddr4 = eeproms && !generations.contains(&Generation::Ddr3);

    let mut found = Vec::new();
    for slot in Slot::ALL {
        if hubs && let Some(temperature) = hub_at(bus, slot) {
            found.push(Found { slot, temperature });
            continue;
        }
        if eeproms
            && bus
                .read(Read::byte(Device::Spd(slot), SPD_FIRST_BYTE))
                .is_ok()
        {
            found.push(Found {
                slot,
                temperature: sensor_at(bus, slot, only_ddr4),
            });
        }
    }
    found
}

/// The JC-42.4 sensor of the module at `slot`, whose EEPROM answered.
fn sensor_at(bus: &mut dyn Bus, slot: Slot, only_ddr4: bool) -> Result<Thermometer, Unreadable> {
    let device = Device::Sensor(slot);
    // Most significant byte first on the wire, so the halves are swapped.
    let mut register = |number| {
        bus.read(Read::word(device, number))
            .map(u16::swap_bytes)
            .ok()
    };
    let (Some(capability), Some(configuration), Some(maker), Some(identity)) = (
        register(JC42_CAPABILITY),
        register(JC42_CONFIGURATION),
        register(JC42_MAKER),
        register(JC42_DEVICE),
    ) else {
        return Err(Unreadable::NoSensor);
    };
    let pattern = capability & JC42_CAPABILITY_RESERVED == 0
        && configuration & JC42_CONFIGURATION_RESERVED == 0
        && maker != 0x0000
        && maker != 0xFFFF
        && (!only_ddr4 || identity & 0xFF00 == JC42_DDR4_DEVICE);
    if !pattern {
        // Something answered at 18h + slot that is not a JC-42.4 sensor: it
        // is not read further.
        return Err(Unreadable::NoSensor);
    }
    if configuration & JC42_SHUTDOWN != 0 {
        return Err(Unreadable::SensorDisabled);
    }
    Ok(Thermometer::Jc42)
}

/// The SPD5118 hub at `slot`, or `None` where none answers as one.
fn hub_at(bus: &mut dyn Bus, slot: Slot) -> Option<Result<Thermometer, Unreadable>> {
    let device = Device::Spd(slot);
    let identity = bus.read(Read::word(device, HUB_TYPE)).ok()?;
    match identity {
        HUB_TYPE_WORD => Some(hub_sensor(bus, device)),
        // Noughts where the type should be: a hub that hides its registers
        // behind a page other than 0 answers MR11 alone.
        0x0000 => {
            let mode = bus.read(Read::byte(device, HUB_LEGACY_MODE)).ok()?;
            if mode & HUB_LEGACY_RESERVED != 0 {
                return None;
            }
            if mode & HUB_TWO_BYTE != 0 {
                return Some(Err(Unreadable::TwoByteAddressing));
            }
            (mode & HUB_PAGE != 0).then_some(Err(Unreadable::RegistersHidden))
        }
        _ => None,
    }
}

/// What the hub that named itself says of its sensor.
fn hub_sensor(bus: &mut dyn Bus, device: Device) -> Result<Thermometer, Unreadable> {
    let mut register = |number| bus.read(Read::byte(device, number)).ok();
    let Some(mode) = register(HUB_LEGACY_MODE) else {
        return Err(Unreadable::NoSensor);
    };
    if mode & HUB_TWO_BYTE != 0 {
        return Err(Unreadable::TwoByteAddressing);
    }
    match register(HUB_CAPABILITY) {
        Some(capability) if capability & HUB_HAS_SENSOR != 0 => {}
        _ => return Err(Unreadable::NoSensor),
    }
    match register(HUB_SENSOR_CONFIGURATION) {
        Some(configuration) if configuration & HUB_SENSOR_DISABLED == 0 => Ok(Thermometer::Spd5118),
        Some(_) => Err(Unreadable::SensorDisabled),
        None => Err(Unreadable::NoSensor),
    }
}

// --- Reading ----------------------------------------------------------------

/// The temperature of the module at `slot`, in °C, from `thermometer` - one
/// cycle's transactions. The caller holds the SMBus lock.
///
/// On a hub the type is read first: a hub whose registers another program
/// has hidden since the scan answers MR49:MR50 with noughts, and nought
/// degrees would be a made-up value (ADR-0026).
///
/// # Errors
///
/// What [`Bus::read`] reports for a register; [`HwError::NotFound`] where a
/// hub no longer names itself in MR0:MR1.
pub fn temperature(
    bus: &mut dyn Bus,
    slot: Slot,
    thermometer: Thermometer,
) -> Result<f64, HwError> {
    match thermometer {
        Thermometer::Jc42 => {
            let raw = bus.read(Read::word(Device::Sensor(slot), JC42_TEMPERATURE))?;
            Ok(jc42_celsius(raw.swap_bytes()))
        }
        Thermometer::Spd5118 => {
            let device = Device::Spd(slot);
            let identity = bus.read(Read::word(device, HUB_TYPE))?;
            if identity != HUB_TYPE_WORD {
                return Err(HwError::NotFound(format!(
                    "the hub at 0x{:02X} no longer names itself (MR0:MR1 0x{identity:04X})",
                    device.address()
                )));
            }
            Ok(spd5118_celsius(
                bus.read(Read::word(device, HUB_TEMPERATURE))?,
            ))
        }
    }
}

/// A JC-42.4 temperature register, most significant byte in the high half:
/// bits 12-0 two's complement in 1/16 °C; the alarm flags in 15-13 are
/// dropped.
#[must_use]
pub fn jc42_celsius(register: u16) -> f64 {
    // Bit 12 to the top, then back with the sign carried down.
    #[expect(
        clippy::cast_possible_wrap,
        reason = "the shift puts the sign bit at bit 15 on purpose"
    )]
    let signed = ((register << 3) as i16) >> 3;
    f64::from(signed) / 16.0
}

/// An SPD5118 temperature, MR49 in the low half and MR50 in the high: bits
/// 12-2 two's complement in 1/4 °C.
#[must_use]
pub fn spd5118_celsius(registers: u16) -> f64 {
    // Bit 12 to the top, then down to bit 0 with the sign carried.
    #[expect(
        clippy::cast_possible_wrap,
        reason = "the shift puts the sign bit at bit 15 on purpose"
    )]
    let signed = ((registers << 3) as i16) >> 5;
    f64::from(signed) / 4.0
}

// --- The controller --------------------------------------------------------

/// An SMBus controller HardwareCockpit reads through (ADR-0180).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Controller {
    /// Intel's, through `SmbusI801`.
    I801,
    /// AMD's FCH of the Zen generations, through `SmbusPIIX4`.
    Piix4,
}

impl Controller {
    /// The controller of a machine with this processor; `None` for a vendor
    /// neither module serves.
    #[must_use]
    pub fn for_vendor(vendor: Vendor) -> Option<Self> {
        match vendor {
            Vendor::Intel => Some(Self::I801),
            Vendor::Amd => Some(Self::Piix4),
            Vendor::Other => None,
        }
    }

    /// A language-neutral code: `i801` or `piix4`.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::I801 => "i801",
            Self::Piix4 => "piix4",
        }
    }

    /// The PawnIO module it is reached through.
    #[must_use]
    pub fn module(self) -> &'static Module {
        match self {
            Self::I801 => &modules::SMBUS_I801,
            Self::Piix4 => &modules::SMBUS_PIIX4,
        }
    }
}

/// The argument -1 of `ioctl_piix4_port_sel`: "no change", which only says
/// which port is selected (`SmbusPIIX4.p`, lines 469-471 and 524). As a cell
/// of 64 bits.
const PORT_UNCHANGED: u64 = u64::MAX;

/// One call into a controller's module - and the only ones there are
/// (module head, "Reads only, by construction").
///
/// `ioctl_clock_freq` is not among them: it sets the clock as soon as it is
/// given a frequency (`SmbusPIIX4.p`, lines 590-621), and HardwareCockpit has no
/// use for the clock. Nor is `ioctl_identity`, which would be harmless but
/// is not needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Call {
    /// `ioctl_smbus_xfer` with a read.
    Transfer(Read),
    /// `ioctl_write_protection` of the Intel module: returns what the module
    /// read of the host configuration at load and touches nothing
    /// (`SmbusI801.p`, lines 773-784).
    WriteProtection,
    /// `ioctl_piix4_port_sel` of the AMD module with -1: says which port is
    /// selected and moves nothing (`SmbusPIIX4.p`, lines 469-471).
    CurrentPort,
}

impl Call {
    /// The module function's name and its arguments.
    #[must_use]
    pub fn arguments(self) -> (&'static str, Vec<u64>) {
        match self {
            Self::Transfer(read) => ("ioctl_smbus_xfer", read.transfer().to_vec()),
            Self::WriteProtection => ("ioctl_write_protection", Vec::new()),
            Self::CurrentPort => ("ioctl_piix4_port_sel", vec![PORT_UNCHANGED]),
        }
    }
}

/// A controller's module, called through [`Call`] alone: the first cell it
/// gives back, or an error where it refused or gave nothing.
pub trait Calls {
    /// Makes one call.
    ///
    /// # Errors
    ///
    /// Where the module refused or gave nothing. For [`Smbus`]:
    /// [`HwError::Hresult`] when the call into the module fails, and
    /// [`HwError::Access`] when it gave no cell back.
    fn call(&mut self, call: Call) -> Result<u64, HwError>;
}

/// Every module is a bus: a read is a transfer.
impl<T: Calls + ?Sized> Bus for T {
    fn read(&mut self, read: Read) -> Result<u16, HwError> {
        self.call(Call::Transfer(read)).map(|raw| read.cut(raw))
    }
}

/// What the controller says of itself before a scan, under the SMBus lock:
/// Intel's SPD write disable, AMD's port - each asked only of its own
/// module.
fn ask(
    calls: &mut dyn Calls,
    controller: Controller,
) -> (Option<bool>, Result<Option<i64>, HwError>) {
    match controller {
        Controller::I801 => (
            calls
                .call(Call::WriteProtection)
                .ok()
                .map(|answer| answer != 0),
            Ok(None),
        ),
        #[expect(
            clippy::cast_possible_wrap,
            reason = "a Pawn cell is signed; -1 comes back as all ones"
        )]
        Controller::Piix4 => (
            None,
            calls.call(Call::CurrentPort).map(|port| Some(port as i64)),
        ),
    }
}

/// What [`survey`] found: the controller's answers, and the modules or why
/// the bus was not scanned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Survey {
    /// Intel's SPD write disable; `None` on AMD, or where it was not said.
    pub spd_write_disabled: Option<bool>,
    /// AMD's port; `None` on Intel.
    pub port: Option<i64>,
    /// The modules that answered, or why the bus was not scanned and what
    /// went wrong, in English.
    pub outcome: Result<Vec<Found>, (Unscanned, Option<String>)>,
    /// Every call made to the module, in the order it was made, with its
    /// answer: what the diagnostic report shows of a scan (ADR-0160).
    pub calls: Vec<Logged>,
}

/// One call a survey made, and what the module answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Logged {
    /// The call - one of [`Call`]'s three, as everything sent is.
    pub call: Call,
    /// The first cell the module gave back, or why it gave none, in
    /// English.
    pub answer: Result<u64, String>,
}

/// A module behind a borrowed `dyn Calls` that writes down every call it
/// passes on, with its answer - and so is a sized bus as well.
struct Logging<'a> {
    calls: &'a mut dyn Calls,
    log: Vec<Logged>,
}

impl Calls for Logging<'_> {
    fn call(&mut self, call: Call) -> Result<u64, HwError> {
        let answer = self.calls.call(call);
        self.log.push(Logged {
            call,
            answer: answer
                .as_ref()
                .map(|cell| *cell)
                .map_err(ToString::to_string),
        });
        answer
    }
}

/// The part of a scan that talks to the module, once the caller holds the
/// SMBus lock: the controller's answers, then the modules - or the reason
/// the bus is not scanned. Apart from [`scan`] so that a test can pin every
/// call, and so that `examples/probe-spd.rs` can print them.
pub fn survey(calls: &mut dyn Calls, controller: Controller, generations: &[Generation]) -> Survey {
    let mut logging = Logging {
        calls,
        log: Vec::new(),
    };
    let (spd_write_disabled, port) = ask(&mut logging, controller);
    let (port, outcome) = match port {
        Err(error) => (
            None,
            Err((Unscanned::NoController, Some(error.to_string()))),
        ),
        Ok(port) if port.is_some_and(|port| port != 0) => (port, Err((Unscanned::OtherPort, None))),
        Ok(port) => (port, Ok(detect(&mut logging, generations))),
    };
    Survey {
        spd_write_disabled,
        port,
        outcome,
        calls: logging.log,
    }
}

/// An SMBus controller with its module loaded, called through [`Call`]
/// alone.
#[derive(Debug)]
pub struct Smbus {
    executor: Executor<'static>,
    controller: Controller,
    module_source: ModuleSource,
}

impl Smbus {
    /// Loads the module of `controller`. Fails where the module does not
    /// load - which is what it does on a machine without that controller,
    /// or with one that fails its checks (`SmbusI801.p`, lines 153-223;
    /// `SmbusPIIX4.p`, lines 110-190).
    ///
    /// # Errors
    ///
    /// [`HwError::Hresult`] when the driver will not open an executor or load
    /// the module - on a machine without the controller, too -,
    /// [`HwError::BlobMismatch`] for a blob that is not the one shipped, and
    /// [`HwError::Access`] for a blob file that cannot be read.
    pub fn open(library: &'static Library, controller: Controller) -> Result<Self, HwError> {
        let mut executor = library.open_executor()?;
        let (blob, module_source) = controller.module().resolve()?;
        executor.load_module(&blob)?;
        Ok(Self {
            executor,
            controller,
            module_source,
        })
    }

    /// Which controller it is.
    #[must_use]
    pub fn controller(&self) -> Controller {
        self.controller
    }

    /// Where the module's blob came from.
    #[must_use]
    pub fn module_source(&self) -> &ModuleSource {
        &self.module_source
    }
}

impl Calls for Smbus {
    fn call(&mut self, call: Call) -> Result<u64, HwError> {
        let (name, arguments) = call.arguments();
        let mut out = [0u64; 1];
        let written = self.executor.execute(name, &arguments, &mut out)?;
        if written < 1 {
            return Err(HwError::Access(format!("{name} gave nothing back")));
        }
        Ok(out[0])
    }
}

// --- The scan, and the reading after it ------------------------------------

/// Why the bus was not scanned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unscanned {
    /// No controller HardwareCockpit reads through: another vendor, or a module
    /// that would not load on this machine.
    NoController,
    /// Another program held the SMBus lock for as long as the scan waited.
    BusBusy,
    /// The lock object shuts this program out (ADR-0101).
    BusRefused,
    /// The lock could not be made at all - an unelevated process, for one.
    NoLock,
    /// AMD's controller has a port other than the first selected, and it is
    /// not moved (ADR-0180).
    OtherPort,
}

impl Unscanned {
    /// A language-neutral code the window translates.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoController => "no_controller",
            Self::BusBusy => "bus_busy",
            Self::BusRefused => "bus_refused",
            Self::NoLock => "no_lock",
            Self::OtherPort => "other_port",
        }
    }
}

/// What a scan of the bus came to: what it found and how, without the bus
/// it found it on - what the service says and keeps for the diagnostic
/// report (ADR-0160).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanRecord {
    /// The controller whose module loaded; `None` where none did.
    pub controller: Option<Controller>,
    /// Whether the SMBus lock was taken; `false` where the scan ended
    /// before asking for it, or did not get it.
    pub lock_taken: bool,
    /// Whether its last holder had died holding it.
    pub lock_abandoned: bool,
    /// Intel's SPD write disable as the firmware set it; `None` on AMD, or
    /// where it could not be asked.
    pub spd_write_disabled: Option<bool>,
    /// The port AMD's controller had selected; `None` on Intel.
    pub port: Option<i64>,
    /// The modules that answered, or why the bus was not scanned.
    pub outcome: Result<Vec<Found>, Unscanned>,
    /// What went wrong, in English, for the log - where something did.
    pub problem: Option<String>,
    /// Every call made to the module under the lock, in order, with its
    /// answer ([`Survey::calls`]); empty where the lock was not taken.
    pub calls: Vec<Logged>,
}

/// What a scan of the bus came to, and the bus.
#[derive(Debug)]
pub struct Scan {
    /// What it found, and how.
    pub record: ScanRecord,
    /// The bus, kept for the readings where at least one module can be read.
    pub thermometers: Option<Thermometers>,
}

impl Scan {
    /// A scan that never reached the bus.
    fn unscanned(controller: Option<Controller>, why: Unscanned, problem: Option<String>) -> Self {
        Self {
            record: ScanRecord {
                controller,
                lock_taken: false,
                lock_abandoned: false,
                spd_write_disabled: None,
                port: None,
                outcome: Err(why),
                problem,
                calls: Vec::new(),
            },
            thermometers: None,
        }
    }
}

/// Scans the bus of this machine's controller for the modules of
/// `generations`, under the SMBus lock (ADR-0180).
///
/// Waits for the lock as a detection does; without it nothing is read. On
/// AMD the port is asked first, and a port other than the first ends the
/// scan. The caller has asked the firmware's table already: with no
/// generation, it does not call this.
pub fn scan(library: &'static Library, vendor: Vendor, generations: &[Generation]) -> Scan {
    let Some(controller) = Controller::for_vendor(vendor) else {
        return Scan::unscanned(None, Unscanned::NoController, None);
    };
    let mut smbus = match Smbus::open(library, controller) {
        Ok(smbus) => smbus,
        Err(error) => {
            return Scan::unscanned(None, Unscanned::NoController, Some(error.to_string()));
        }
    };
    let lock = match BusLock::acquire_smbus_patiently() {
        Ok(lock) => lock,
        Err(error) => {
            let why = match error {
                HwError::BusBusy { .. } => Unscanned::BusBusy,
                HwError::BusRefused { .. } => Unscanned::BusRefused,
                _ => Unscanned::NoLock,
            };
            return Scan::unscanned(Some(controller), why, Some(error.to_string()));
        }
    };
    let lock_abandoned = lock.was_abandoned;
    let Survey {
        spd_write_disabled,
        port,
        outcome,
        calls,
    } = survey(&mut smbus, controller, generations);
    drop(lock);
    let (outcome, problem) = match outcome {
        Ok(found) => (Ok(found), None),
        Err((why, problem)) => (Err(why), problem),
    };
    let readable: Vec<(Slot, Thermometer)> = outcome
        .iter()
        .flatten()
        .filter_map(|module| module.temperature.ok().map(|kind| (module.slot, kind)))
        .collect();
    Scan {
        record: ScanRecord {
            controller: Some(controller),
            lock_taken: true,
            lock_abandoned,
            spd_write_disabled,
            port,
            outcome,
            problem,
            calls,
        },
        thermometers: (!readable.is_empty()).then_some(Thermometers { smbus, readable }),
    }
}

/// The modules whose temperature can be read, and the bus they are on.
#[derive(Debug)]
pub struct Thermometers {
    smbus: Smbus,
    readable: Vec<(Slot, Thermometer)>,
}

impl Thermometers {
    /// The modules that can be read, in slot order.
    #[must_use]
    pub fn readable(&self) -> &[(Slot, Thermometer)] {
        &self.readable
    }

    /// The controller they are read through.
    #[must_use]
    pub fn controller(&self) -> Controller {
        self.smbus.controller()
    }

    /// The temperature of the module at `slot`, in °C: one attempt at the
    /// lock, with `patience` - a reading of the modules may as well be
    /// missing as late. [`HwError::BusBusy`] where another program holds it.
    ///
    /// # Errors
    ///
    /// [`HwError::NotFound`] for a slot no temperature is read at;
    /// [`HwError::BusBusy`], [`HwError::BusRefused`] or [`HwError::Access`]
    /// without the SMBus lock; then what [`temperature`] reports.
    pub fn read(&mut self, slot: Slot, patience: Duration) -> Result<f64, HwError> {
        let Some(&(_, thermometer)) = self.readable.iter().find(|(at, _)| *at == slot) else {
            return Err(HwError::NotFound(format!(
                "no temperature is read at slot {}",
                slot.number()
            )));
        };
        let _lock = BusLock::acquire_smbus(patience.min(DEFAULT_TIMEOUT))?;
        temperature(&mut self.smbus, slot, thermometer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A bus of made-up registers that writes down every transaction it is
    /// sent, as `<address> <register> <b|w>` - and has no way to be sent
    /// anything else.
    #[derive(Default)]
    struct Recorded {
        registers: HashMap<(u8, u8), u16>,
        log: Vec<String>,
    }

    impl Recorded {
        /// A byte register, or a word as the controller gives it back: the
        /// first byte on the wire in the low half.
        fn with(mut self, address: u8, register: u8, value: u16) -> Self {
            self.registers.insert((address, register), value);
            self
        }

        /// A JC-42.4 register, given most significant byte first as the
        /// standard writes it, stored as the controller hands it over.
        fn jc42(self, address: u8, register: u8, value: u16) -> Self {
            self.with(address, register, value.swap_bytes())
        }

        /// A DDR4 module at `slot`: its EEPROM, and a TSE2004av sensor that
        /// reads `register` in its temperature register.
        fn ddr4(self, slot: u8, register: u16) -> Self {
            let sensor = SENSOR_BASE + slot;
            self.with(SPD_BASE + slot, 0x00, 0x23)
                .jc42(sensor, 0x00, 0x006F)
                .jc42(sensor, 0x01, 0x0000)
                .jc42(sensor, 0x05, register)
                .jc42(sensor, 0x06, 0x1131)
                .jc42(sensor, 0x07, 0x2203)
        }
    }

    impl Bus for Recorded {
        fn read(&mut self, read: Read) -> Result<u16, HwError> {
            let address = read.device().address();
            let width = match read.width() {
                Width::Byte => "b",
                Width::Word => "w",
            };
            self.log
                .push(format!("{address:02X} {:02X} {width}", read.register()));
            self.registers
                .get(&(address, read.register()))
                .copied()
                .ok_or_else(|| HwError::Access("no answer".to_owned()))
        }
    }

    fn slot(number: u8) -> Slot {
        Slot::new(number).expect("a slot")
    }

    /// A module that writes down every call it is made, as `<function>
    /// <arguments>`, and answers the transfers from a [`Recorded`] bus.
    struct Module {
        bus: Recorded,
        port: u64,
        calls: Vec<String>,
    }

    impl Calls for Module {
        fn call(&mut self, call: Call) -> Result<u64, HwError> {
            let (name, arguments) = call.arguments();
            let said: Vec<String> = arguments.iter().map(|cell| format!("{cell:X}")).collect();
            self.calls.push(format!("{name} [{}]", said.join(" ")));
            match call {
                Call::Transfer(read) => self.bus.read(read).map(u64::from),
                Call::WriteProtection => Ok(1),
                Call::CurrentPort => Ok(self.port),
            }
        }
    }

    /// Every call there is, by name and arguments: the read transfer, the
    /// write disable, the port with -1 - and never the clock. Exhaustive by
    /// the match: a fourth call would not compile here without a line.
    #[test]
    fn the_module_is_called_with_reads_and_two_questions_only() {
        for call in [
            Call::Transfer(Read::word(Device::Sensor(slot(0)), 0x05)),
            Call::WriteProtection,
            Call::CurrentPort,
        ] {
            let (name, arguments) = call.arguments();
            match call {
                Call::Transfer(read) => {
                    assert_eq!(name, "ioctl_smbus_xfer");
                    assert_eq!(arguments, read.transfer().to_vec());
                }
                Call::WriteProtection => {
                    assert_eq!(name, "ioctl_write_protection");
                    assert_eq!(arguments, [] as [u64; 0]);
                }
                Call::CurrentPort => {
                    assert_eq!(name, "ioctl_piix4_port_sel");
                    assert_eq!(arguments, vec![u64::MAX], "-1, which moves nothing");
                }
            }
            assert_ne!(name, "ioctl_clock_freq");
        }
    }

    /// Every module call a scan makes on Intel's controller, pinned: the
    /// write disable, then the reads of one DDR4 module with its sensor.
    #[test]
    fn a_scan_on_intel_makes_these_calls_and_no_others() {
        let mut module = Module {
            bus: Recorded::default().ddr4(1, 0x0190),
            port: 0,
            calls: Vec::new(),
        };
        let survey = survey(&mut module, Controller::I801, &[Generation::Ddr4]);
        assert_eq!(survey.spd_write_disabled, Some(true));
        assert_eq!(survey.port, None);
        assert_eq!(
            survey.outcome,
            Ok(vec![Found {
                slot: slot(1),
                temperature: Ok(Thermometer::Jc42)
            }])
        );
        assert_eq!(
            module.calls,
            [
                "ioctl_write_protection []",
                "ioctl_smbus_xfer [50 1 0 2]",
                "ioctl_smbus_xfer [51 1 0 2]",
                "ioctl_smbus_xfer [19 1 0 3]",
                "ioctl_smbus_xfer [19 1 1 3]",
                "ioctl_smbus_xfer [19 1 6 3]",
                "ioctl_smbus_xfer [19 1 7 3]",
                "ioctl_smbus_xfer [52 1 0 2]",
                "ioctl_smbus_xfer [53 1 0 2]",
                "ioctl_smbus_xfer [54 1 0 2]",
                "ioctl_smbus_xfer [55 1 0 2]",
                "ioctl_smbus_xfer [56 1 0 2]",
                "ioctl_smbus_xfer [57 1 0 2]",
            ]
        );
        // And the survey's own record of them, for the diagnostic report:
        // the same calls in the same order, each with its answer.
        assert_eq!(survey.calls.len(), module.calls.len());
        assert_eq!(
            survey.calls[0],
            Logged {
                call: Call::WriteProtection,
                answer: Ok(1)
            }
        );
        assert_eq!(
            survey.calls[1],
            Logged {
                call: Call::Transfer(Read::byte(Device::Spd(slot(0)), 0x00)),
                answer: Err(HwError::Access("no answer".to_owned()).to_string())
            }
        );
        assert_eq!(
            survey.calls[2],
            Logged {
                call: Call::Transfer(Read::byte(Device::Spd(slot(1)), 0x00)),
                answer: Ok(0x23)
            }
        );
    }

    /// On AMD's: the port, asked with -1, then the reads; and on a port
    /// other than the first nothing after the question.
    #[test]
    fn a_scan_on_amd_asks_the_port_with_minus_one_and_never_moves_it() {
        let mut module = Module {
            bus: Recorded::default(),
            port: 0,
            calls: Vec::new(),
        };
        let surveyed = survey(&mut module, Controller::Piix4, &[Generation::Ddr5]);
        assert_eq!(
            (surveyed.spd_write_disabled, surveyed.port),
            (None, Some(0))
        );
        assert_eq!(surveyed.outcome, Ok(Vec::new()));
        assert_eq!(module.calls[0], "ioctl_piix4_port_sel [FFFFFFFFFFFFFFFF]");
        assert_eq!(module.calls.len(), 9, "{:?}", module.calls);
        assert!(
            module.calls[1..]
                .iter()
                .all(|call| call.starts_with("ioctl_smbus_xfer [5") && call.ends_with(" 1 0 3]")),
            "{:?}",
            module.calls
        );

        let mut elsewhere = Module {
            bus: Recorded::default().ddr4(0, 0x0190),
            port: 2,
            calls: Vec::new(),
        };
        let surveyed = survey(&mut elsewhere, Controller::Piix4, &[Generation::Ddr4]);
        assert_eq!(surveyed.port, Some(2));
        assert_eq!(surveyed.outcome, Err((Unscanned::OtherPort, None)));
        assert_eq!(elsewhere.calls, ["ioctl_piix4_port_sel [FFFFFFFFFFFFFFFF]"]);
    }

    /// Whatever read can be built, the module is asked to read -
    /// direction 1, the byte or word protocol, an address of a module and
    /// no data. Every slot, both devices, every register, both widths.
    #[test]
    fn every_transfer_that_can_be_built_is_a_read_of_a_module() {
        for slot in Slot::ALL {
            for device in [Device::Sensor(slot), Device::Spd(slot)] {
                for register in 0..=u8::MAX {
                    for read in [Read::byte(device, register), Read::word(device, register)] {
                        let [address, direction, command, protocol] = read.transfer();
                        assert_eq!(direction, SMBUS_READ, "{read:?}");
                        assert!(
                            (0x18..=0x1F).contains(&address) || (0x50..=0x57).contains(&address),
                            "{read:?}"
                        );
                        assert_eq!(command, u64::from(register));
                        assert!(
                            protocol == PROTOCOL_BYTE_DATA || protocol == PROTOCOL_WORD_DATA,
                            "{read:?}"
                        );
                    }
                }
            }
        }
        assert_eq!(
            SMBUS_READ, 1,
            "the module's read marker (SmbusI801.p, line 37)"
        );
        assert_eq!(Slot::new(8), None, "there is no ninth place");
    }

    /// Only DDR3, DDR4 and DDR5 are on the bus.
    #[test]
    fn only_the_kinds_on_the_bus_are_looked_for() {
        assert_eq!(Generation::of_all(["LPDDR5", "LPDDR4X"]), Vec::new());
        assert_eq!(Generation::of_all([]), Vec::new());
        assert_eq!(
            Generation::of_all(["DDR4", "DDR4", "Unknown"]),
            vec![Generation::Ddr4]
        );

        // And with nothing to look for, nothing is sent.
        let mut bus = Recorded::default().ddr4(0, 0x0190);
        assert_eq!(detect(&mut bus, &[]), Vec::new());
        assert!(bus.log.is_empty(), "{:?}", bus.log);
    }

    /// Every transaction a scan and a cycle send, pinned. Two DDR4
    /// modules with sensors at slots 0 and 2, nothing elsewhere.
    #[test]
    fn a_scan_and_a_cycle_send_these_reads_and_nothing_else() {
        let mut bus = Recorded::default().ddr4(0, 0x0190).ddr4(2, 0x01C4);

        let found = detect(&mut bus, &[Generation::Ddr4]);
        assert_eq!(
            found,
            vec![
                Found {
                    slot: slot(0),
                    temperature: Ok(Thermometer::Jc42)
                },
                Found {
                    slot: slot(2),
                    temperature: Ok(Thermometer::Jc42)
                },
            ]
        );
        assert_eq!(
            bus.log,
            [
                "50 00 b", "18 00 w", "18 01 w", "18 06 w", "18 07 w", // slot 0
                "51 00 b", // slot 1: nothing
                "52 00 b", "1A 00 w", "1A 01 w", "1A 06 w", "1A 07 w", // slot 2
                "53 00 b", "54 00 b", "55 00 b", "56 00 b", "57 00 b",
            ]
        );

        bus.log.clear();
        let first = temperature(&mut bus, slot(0), Thermometer::Jc42).expect("a reading");
        let second = temperature(&mut bus, slot(2), Thermometer::Jc42).expect("a reading");
        assert_eq!(bus.log, ["18 05 w", "1A 05 w"]);
        assert!((first - 25.0).abs() < f64::EPSILON, "{first}");
        assert!((second - 28.25).abs() < f64::EPSILON, "{second}");
    }

    /// The same for DDR5: one hub with its sensor, one that hides its
    /// registers behind page 3.
    #[test]
    fn a_ddr5_scan_and_cycle_send_these_reads_and_nothing_else() {
        let mut bus = Recorded::default()
            .with(0x50, 0x00, HUB_TYPE_WORD)
            .with(0x50, 0x0B, 0x00)
            .with(0x50, 0x05, 0x02)
            .with(0x50, 0x1A, 0x00)
            .with(0x50, 0x31, 0x00A0 << 2)
            .with(0x51, 0x00, 0x0000)
            .with(0x51, 0x0B, 0x03);

        let found = detect(&mut bus, &[Generation::Ddr5]);
        assert_eq!(
            found,
            vec![
                Found {
                    slot: slot(0),
                    temperature: Ok(Thermometer::Spd5118)
                },
                Found {
                    slot: slot(1),
                    temperature: Err(Unreadable::RegistersHidden)
                },
            ]
        );
        assert_eq!(
            bus.log,
            [
                "50 00 w", "50 0B b", "50 05 b", "50 1A b", // slot 0
                "51 00 w", "51 0B b", // slot 1
                "52 00 w", "53 00 w", "54 00 w", "55 00 w", "56 00 w", "57 00 w",
            ]
        );

        bus.log.clear();
        let reading = temperature(&mut bus, slot(0), Thermometer::Spd5118).expect("a reading");
        assert_eq!(bus.log, ["50 00 w", "50 31 w"]);
        assert!((reading - 40.0).abs() < f64::EPSILON, "{reading}");
    }

    /// A DDR3 module whose maker fitted no sensor - most likely the test
    /// machine's: the EEPROM answers, 18h + slot does not.
    #[test]
    fn a_module_without_a_sensor_says_so() {
        let mut bus = Recorded::default().with(0x50, 0x00, 0x92);
        let found = detect(&mut bus, &[Generation::Ddr3]);
        assert_eq!(
            found,
            vec![Found {
                slot: slot(0),
                temperature: Err(Unreadable::NoSensor)
            }]
        );
        assert_eq!(&bus.log[..2], ["50 00 b", "18 00 w"]);
    }

    /// The JC-42.4 pattern: reserved bits set, a maker of all ones, or on
    /// DDR4 a device that is not 22xxh, and it is not a sensor.
    #[test]
    fn a_device_that_does_not_match_the_pattern_is_no_sensor() {
        let cases: [(u8, u16, Generation); 4] = [
            (0x00, 0x016F, Generation::Ddr4), // capability bit 8
            (0x01, 0x0800, Generation::Ddr4), // configuration bit 11
            (0x06, 0xFFFF, Generation::Ddr4), // maker all ones
            (0x07, 0x0801, Generation::Ddr4), // not a TSE2004av
        ];
        for (register, value, generation) in cases {
            let mut bus = Recorded::default()
                .ddr4(0, 0x0190)
                .jc42(0x18, register, value);
            assert_eq!(
                detect(&mut bus, &[generation])[0].temperature,
                Err(Unreadable::NoSensor),
                "register {register:02X} = {value:04X}"
            );
        }

        // On DDR3 any JC-42.4 part is a sensor, 22xxh or not.
        let mut bus = Recorded::default().ddr4(0, 0x0190).jc42(0x18, 0x07, 0x0801);
        assert_eq!(
            detect(&mut bus, &[Generation::Ddr3])[0].temperature,
            Ok(Thermometer::Jc42)
        );
    }

    /// Switched off is a reason of its own: switching it on is a write.
    #[test]
    fn a_sensor_switched_off_is_not_switched_on() {
        let mut bus = Recorded::default().ddr4(0, 0x0190).jc42(0x18, 0x01, 0x0100);
        assert_eq!(
            detect(&mut bus, &[Generation::Ddr4])[0].temperature,
            Err(Unreadable::SensorDisabled)
        );

        let mut hub = Recorded::default()
            .with(0x50, 0x00, HUB_TYPE_WORD)
            .with(0x50, 0x0B, 0x00)
            .with(0x50, 0x05, 0x02)
            .with(0x50, 0x1A, 0x01);
        assert_eq!(
            detect(&mut hub, &[Generation::Ddr5])[0].temperature,
            Err(Unreadable::SensorDisabled)
        );
    }

    /// A hub in two-byte addressing, whether it named itself or not, and a
    /// hub without a sensor.
    #[test]
    fn a_hub_in_two_byte_addressing_or_without_a_sensor_says_so() {
        let mut named = Recorded::default()
            .with(0x50, 0x00, HUB_TYPE_WORD)
            .with(0x50, 0x0B, 0x08);
        assert_eq!(
            detect(&mut named, &[Generation::Ddr5])[0].temperature,
            Err(Unreadable::TwoByteAddressing)
        );

        let mut hidden = Recorded::default()
            .with(0x50, 0x00, 0x0000)
            .with(0x50, 0x0B, 0x0A);
        assert_eq!(
            detect(&mut hidden, &[Generation::Ddr5])[0].temperature,
            Err(Unreadable::TwoByteAddressing)
        );

        let mut without = Recorded::default()
            .with(0x50, 0x00, HUB_TYPE_WORD)
            .with(0x50, 0x0B, 0x00)
            .with(0x50, 0x05, 0x00);
        assert_eq!(
            detect(&mut without, &[Generation::Ddr5])[0].temperature,
            Err(Unreadable::NoSensor)
        );
    }

    /// Noughts on page 0, or reserved bits in MR11, are no hub at all.
    #[test]
    fn noughts_without_a_page_are_no_hub() {
        for mode in [0x00, 0x13] {
            let mut bus = Recorded::default()
                .with(0x50, 0x00, 0x0000)
                .with(0x50, 0x0B, mode);
            assert_eq!(
                detect(&mut bus, &[Generation::Ddr5]),
                Vec::new(),
                "{mode:02X}"
            );
        }
        // And a hub whose registers were hidden after the scan gives no
        // reading rather than nought degrees.
        let mut bus = Recorded::default().with(0x50, 0x00, 0x0000);
        assert!(temperature(&mut bus, slot(0), Thermometer::Spd5118).is_err());
    }

    /// JC-42.4, register 05h: 1/16 °C in bits 12-0, the flags dropped.
    #[test]
    fn the_jc42_format_is_decoded() {
        let cases: [(u16, f64); 7] = [
            (0x0190, 25.0),
            (0x01C4, 28.25),
            (0x0001, 0.0625),
            (0x0000, 0.0),
            (0x1FFF, -0.0625),
            (0x1E70, -25.0),
            (0xE190, 25.0), // the three alarm flags set
        ];
        for (register, celsius) in cases {
            let decoded = jc42_celsius(register);
            assert!(
                (decoded - celsius).abs() < f64::EPSILON,
                "{register:04X}: {decoded}"
            );
        }
    }

    /// SPD5118, MR49:MR50: 1/4 °C in bits 12-2.
    #[test]
    fn the_spd5118_format_is_decoded() {
        let cases: [(u16, f64); 6] = [
            (0x0280, 40.0),
            (0x0284, 40.25),
            (0x0004, 0.25),
            (0x0003, 0.0), // bits 1-0 are not part of it
            (0x1FFC, -0.25),
            (0x1F60, -10.0),
        ];
        for (registers, celsius) in cases {
            let decoded = spd5118_celsius(registers);
            assert!(
                (decoded - celsius).abs() < f64::EPSILON,
                "{registers:04X}: {decoded}"
            );
        }
    }

    #[test]
    fn the_codes_are_the_ones_the_window_knows() {
        assert_eq!(Thermometer::Jc42.code(), "jc42");
        assert_eq!(Thermometer::Spd5118.code(), "spd5118");
        assert_eq!(
            [
                Unreadable::NoSensor,
                Unreadable::SensorDisabled,
                Unreadable::RegistersHidden,
                Unreadable::TwoByteAddressing
            ]
            .map(Unreadable::code),
            [
                "no_sensor",
                "sensor_disabled",
                "registers_hidden",
                "two_byte_addressing"
            ]
        );
        assert_eq!(
            [
                Unscanned::NoController,
                Unscanned::BusBusy,
                Unscanned::BusRefused,
                Unscanned::NoLock,
                Unscanned::OtherPort
            ]
            .map(|why| why.code()),
            [
                "no_controller",
                "bus_busy",
                "bus_refused",
                "no_lock",
                "other_port"
            ]
        );
        assert_eq!(
            Controller::for_vendor(Vendor::Intel),
            Some(Controller::I801)
        );
        assert_eq!(Controller::for_vendor(Vendor::Amd), Some(Controller::Piix4));
        assert_eq!(Controller::for_vendor(Vendor::Other), None);
        assert_eq!(Controller::I801.module().name, "SmbusI801");
        assert_eq!(Controller::Piix4.module().name, "SmbusPIIX4");
    }
}
