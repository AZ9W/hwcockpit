// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Follows LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>),
// LibreHardwareMonitorLib/Hardware/Battery/:
//   - BatteryGroup.cs, lines 32-131: the batteries found through their
//     device interface, the tag taken with a wait of nought, the static
//     information, and only a system battery counted
//   - Battery.cs, lines 47-79: the chemistry's four bytes and their names
//     (BatteryChemistry.cs)
//   - Battery.cs, lines 131-137 and 287-346: a failed query takes a new tag
//     and the static information again, and tries once more
// Copyright (C) LibreHardwareMonitor and Contributors.
// The interface itself is Microsoft's (`batclass.h`, *Battery Information*
// and *Enumerating Battery Devices*), called through the `windows` crate.

//! The notebook's battery, read through Windows' own battery class (ADR-0186).
//!
//! Every value comes from the battery class's three queries on a handle to
//! the battery's device interface, served by Windows' own driver - on the
//! notebook `CmBatt`, the ACPI control method battery. No PawnIO module, no
//! driver of HardwareCockpit's, no bus lock.
//!
//! # Nothing here writes, by construction
//!
//! - The handle is opened `GENERIC_READ` alone ([`ACCESS`]). The one request
//!   of the class that sets something, `IOCTL_BATTERY_SET_INFORMATION`, is
//!   defined with `FILE_WRITE_ACCESS`, and the I/O manager refuses it on such
//!   a handle before it reaches the driver (*Defining I/O Control Codes*,
//!   "Access").
//! - What can be sent is the closed set [`Query`]: the tag, the status, and
//!   [`IOCTL_BATTERY_QUERY_INFORMATION`] at the five levels of [`Level`].
//!   Nothing else reaches `DeviceIoControl`; the tests hold the set to the
//!   three read codes and those five levels.
//!
//! # Never asked (ADR-0186)
//!
//! `BatterySerialNumber`, `BatteryUniqueID` - which contains the serial and
//! the manufacture date - and `BatteryManufactureDate` identify the battery
//! and with it the machine. [`Level`] has no variant for them, so they cannot
//! be asked: not read, not shown, not stored, not in a report or a log line.
//!
//! # Units and what is not known
//!
//! The class reports capacities in mWh, the rate in mW - signed, positive
//! while charging - the voltage in mV, times in seconds and the temperature
//! in tenths of a kelvin. Each unknown value Microsoft defines is a missing
//! reading here ([`Status::reading`]); so is a temperature outside
//! [`COLDEST`] to [`WARMEST`], and a charge level where the full charge is
//! nought. A battery whose capabilities say `BATTERY_CAPACITY_RELATIVE`
//! reports capacity and rate "not in any specific units": it gives a charge
//! level and its full charge as a share of its design, never watt-hours or
//! watts.

use std::fmt;

/// `IOCTL_BATTERY_QUERY_TAG`: device type `0x29`, function `0x10`,
/// `METHOD_BUFFERED`, `FILE_READ_ACCESS` (`batclass.h`; the `windows`
/// crate, `Win32::System::Power`, which the tests hold this to).
pub const IOCTL_BATTERY_QUERY_TAG: u32 = 0x0029_4040;

/// `IOCTL_BATTERY_QUERY_INFORMATION`: function `0x11`, `FILE_READ_ACCESS`.
pub const IOCTL_BATTERY_QUERY_INFORMATION: u32 = 0x0029_4044;

/// `IOCTL_BATTERY_QUERY_STATUS`: function `0x13`, `FILE_READ_ACCESS`.
pub const IOCTL_BATTERY_QUERY_STATUS: u32 = 0x0029_404C;

/// The access the battery's handle is opened with: `GENERIC_READ`, and
/// nothing else (ADR-0186).
pub const ACCESS: u32 = 0x8000_0000;

/// `BATTERY_SYSTEM_BATTERY`: the battery "can provide general power to run
/// the system".
pub const SYSTEM_BATTERY: u32 = 0x8000_0000;

/// `BATTERY_CAPACITY_RELATIVE`: capacity and rate are "not in any specific
/// units".
pub const CAPACITY_RELATIVE: u32 = 0x4000_0000;

/// `BATTERY_IS_SHORT_TERM`: "the normal operation is for a fail-safe
/// function" - Microsoft's example calls it the UPS.
pub const SHORT_TERM: u32 = 0x2000_0000;

/// `BATTERY_POWER_ON_LINE`: the machine runs on mains.
pub const POWER_ON_LINE: u32 = 0x1;
/// `BATTERY_DISCHARGING`.
pub const DISCHARGING: u32 = 0x2;
/// `BATTERY_CHARGING`.
pub const CHARGING: u32 = 0x4;
/// `BATTERY_CRITICAL`: a hardware condition the battery's maker sets, not
/// anybody's alarm.
pub const CRITICAL: u32 = 0x8;

/// `BATTERY_UNKNOWN_CAPACITY`.
pub const UNKNOWN_CAPACITY: u32 = 0xFFFF_FFFF;
/// `BATTERY_UNKNOWN_VOLTAGE`.
pub const UNKNOWN_VOLTAGE: u32 = 0xFFFF_FFFF;
/// `BATTERY_UNKNOWN_RATE`, the rate's bits as an unsigned word.
pub const UNKNOWN_RATE: u32 = 0x8000_0000;
/// `BATTERY_UNKNOWN_TIME`.
pub const UNKNOWN_TIME: u32 = 0xFFFF_FFFF;
/// `BATTERY_TAG_INVALID`: there is no battery behind the interface now.
pub const TAG_INVALID: u32 = 0;

/// The coldest temperature taken as a reading, in °C (ADR-0186).
pub const COLDEST: f64 = -20.0;
/// The warmest, in °C.
pub const WARMEST: f64 = 80.0;

/// Kelvin at nought degrees Celsius.
const ZERO_CELSIUS: f64 = 273.15;

/// How many batteries are looked for at most: Microsoft's example stops at a
/// hundred, which is far past any machine.
#[cfg(windows)]
const MOST: u32 = 100;

/// Room for a name the class answers, in UTF-16 units:
/// `MAX_BATTERY_STRING_SIZE`.
const STRING_UNITS: usize = 128;

/// The levels of `IOCTL_BATTERY_QUERY_INFORMATION` HardwareCockpit asks - all of
/// them, and the only ones.
///
/// No variant for `BatterySerialNumber`, `BatteryUniqueID` or
/// `BatteryManufactureDate` (ADR-0186), nor for
/// `BatteryGranularityInformation`, which nothing here needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Level {
    /// `BatteryInformation`: capabilities, chemistry, the design and
    /// full-charge capacity, the cycle count.
    Information,
    /// `BatteryTemperature`, in tenths of a kelvin.
    Temperature,
    /// `BatteryEstimatedTime`, in seconds, at the present rate.
    EstimatedTime,
    /// `BatteryDeviceName`.
    DeviceName,
    /// `BatteryManufactureName`.
    ManufactureName,
}

impl Level {
    /// Every level there is.
    pub const ALL: [Self; 5] = [
        Self::Information,
        Self::Temperature,
        Self::EstimatedTime,
        Self::DeviceName,
        Self::ManufactureName,
    ];

    /// The value of `BATTERY_QUERY_INFORMATION_LEVEL` this level is.
    pub const fn raw(self) -> i32 {
        match self {
            Self::Information => 0,
            Self::Temperature => 2,
            Self::EstimatedTime => 3,
            Self::DeviceName => 4,
            Self::ManufactureName => 6,
        }
    }
}

/// One question to the battery class: the closed set of what HardwareCockpit may
/// send to a battery (ADR-0186).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Query {
    /// The battery's tag, with a wait of nought.
    Tag,
    /// One level of information, for the tag the battery has.
    Information {
        /// The tag the query carries.
        tag: u32,
        /// What is asked.
        level: Level,
    },
    /// The status, for the tag, returning at once.
    Status {
        /// The tag the query carries.
        tag: u32,
    },
}

impl Query {
    /// The control code the query is sent with.
    pub const fn code(self) -> u32 {
        match self {
            Self::Tag => IOCTL_BATTERY_QUERY_TAG,
            Self::Information { .. } => IOCTL_BATTERY_QUERY_INFORMATION,
            Self::Status { .. } => IOCTL_BATTERY_QUERY_STATUS,
        }
    }

    /// The bytes the query is sent with, as the class reads them: a wait of
    /// nought for the tag; `BATTERY_QUERY_INFORMATION` - tag, level, and an
    /// `AtRate` of nought - for information; `BATTERY_WAIT_STATUS` with the
    /// tag and nothing else, so that it returns at once, for the status.
    pub fn input(self) -> Vec<u8> {
        match self {
            Self::Tag => 0_u32.to_le_bytes().to_vec(),
            Self::Information { tag, level } => {
                let mut bytes = Vec::with_capacity(12);
                bytes.extend_from_slice(&tag.to_le_bytes());
                bytes.extend_from_slice(&level.raw().to_le_bytes());
                bytes.extend_from_slice(&0_u32.to_le_bytes());
                bytes
            }
            Self::Status { tag } => {
                let mut bytes = tag.to_le_bytes().to_vec();
                bytes.resize(20, 0);
                bytes
            }
        }
    }

    /// How many bytes the answer takes at most.
    pub const fn answer_length(self) -> usize {
        match self {
            Self::Tag
            | Self::Information {
                level: Level::Temperature | Level::EstimatedTime,
                ..
            } => 4,
            Self::Information {
                level: Level::Information,
                ..
            } => INFORMATION_LENGTH,
            Self::Information {
                level: Level::DeviceName | Level::ManufactureName,
                ..
            } => STRING_UNITS * 2,
            Self::Status { .. } => STATUS_LENGTH,
        }
    }
}

/// The length of `BATTERY_INFORMATION`.
const INFORMATION_LENGTH: usize = 36;

/// The length of `BATTERY_STATUS`.
const STATUS_LENGTH: usize = 16;

/// Why the battery class refused a query, by the Windows error it failed
/// with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The tag is stale - `ERROR_NO_SUCH_DEVICE`, or `ERROR_FILE_NOT_FOUND`
    /// up to Windows 10 1809 (*IOCTL_BATTERY_QUERY_STATUS*).
    StaleTag,
    /// The battery does not support the level - `ERROR_INVALID_FUNCTION`.
    Unsupported,
    /// No battery stands behind the interface: the tag is
    /// `BATTERY_TAG_INVALID`.
    NoBattery,
    /// The answer was shorter than its structure.
    Short,
    /// Any other error, with its Windows code.
    Other(u32),
}

impl fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StaleTag => formatter.write_str("the battery's tag is stale"),
            Self::Unsupported => formatter.write_str("not supported (ERROR_INVALID_FUNCTION)"),
            Self::NoBattery => formatter.write_str("no battery behind the interface"),
            Self::Short => formatter.write_str("the answer was too short"),
            Self::Other(code) => write!(formatter, "refused with error {code}"),
        }
    }
}

/// The way to one battery: the machine's battery class, or a made-up one in
/// a test.
pub trait Link {
    /// Sends one query and writes the answer into `answer`, which is
    /// [`Query::answer_length`] bytes long. Returns how many were written.
    ///
    /// # Errors
    ///
    /// The [`Refusal`] the class answered.
    fn ask(&mut self, query: Query, answer: &mut [u8]) -> Result<usize, Refusal>;
}

impl<L: Link + ?Sized> Link for Box<L> {
    fn ask(&mut self, query: Query, answer: &mut [u8]) -> Result<usize, Refusal> {
        (**self).ask(query, answer)
    }
}

/// What a battery's chemistry is, where its four bytes are one of
/// Microsoft's abbreviations (*BATTERY_INFORMATION*; the template's names,
/// `BatteryChemistry.cs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chemistry {
    /// `PbAc`.
    LeadAcid,
    /// `LION` or `Li-I`.
    LithiumIon,
    /// `NiCd`.
    NickelCadmium,
    /// `NiMH`.
    NickelMetalHydride,
    /// `NiZn`.
    NickelZinc,
    /// `RAM`, rechargeable alkaline-manganese.
    AlkalineManganese,
}

impl Chemistry {
    /// The chemistry the four bytes name, or `None` for bytes in none of
    /// Microsoft's abbreviations - "other chemistries may appear", and the
    /// notebook's says `OTI0`.
    pub fn from_bytes(bytes: [u8; 4]) -> Option<Self> {
        // "Not necessarily zero-terminated": a shorter name is padded with
        // noughts, and `RAM` is three letters.
        let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(4);
        match bytes.get(..end)? {
            b"PbAc" => Some(Self::LeadAcid),
            b"LION" | b"Li-I" => Some(Self::LithiumIon),
            b"NiCd" => Some(Self::NickelCadmium),
            b"NiMH" => Some(Self::NickelMetalHydride),
            b"NiZn" => Some(Self::NickelZinc),
            b"RAM" => Some(Self::AlkalineManganese),
            _ => None,
        }
    }

    /// The language-neutral code the protocol carries.
    pub const fn code(self) -> &'static str {
        match self {
            Self::LeadAcid => "lead_acid",
            Self::LithiumIon => "lithium_ion",
            Self::NickelCadmium => "nickel_cadmium",
            Self::NickelMetalHydride => "nickel_metal_hydride",
            Self::NickelZinc => "nickel_zinc",
            Self::AlkalineManganese => "alkaline_manganese",
        }
    }
}

/// `BATTERY_INFORMATION`, the fields of it that are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Information {
    /// `Capabilities`.
    pub capabilities: u32,
    /// `Technology`: 0 not rechargeable, 1 rechargeable.
    pub technology: u8,
    /// `Chemistry`, four bytes, not necessarily zero-terminated.
    pub chemistry: [u8; 4],
    /// `DesignedCapacity`, in mWh - or relative units.
    pub designed_capacity: u32,
    /// `FullChargedCapacity`, likewise.
    pub full_charged_capacity: u32,
    /// `CycleCount`; nought where the battery has no counter.
    pub cycle_count: u32,
}

impl Information {
    /// Reads the structure from the bytes the class answered, at the
    /// offsets of `BATTERY_INFORMATION` (held to the `windows` crate's
    /// definition below).
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < INFORMATION_LENGTH {
            return None;
        }
        Some(Self {
            capabilities: word(bytes, 0)?,
            technology: *bytes.get(4)?,
            chemistry: bytes.get(8..12)?.try_into().ok()?,
            designed_capacity: word(bytes, 12)?,
            full_charged_capacity: word(bytes, 16)?,
            cycle_count: word(bytes, 32)?,
        })
    }
}

/// `BATTERY_STATUS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RawStatus {
    /// `PowerState`: [`POWER_ON_LINE`], [`DISCHARGING`], [`CHARGING`],
    /// [`CRITICAL`].
    pub power_state: u32,
    /// `Capacity`, in mWh - or relative units.
    pub capacity: u32,
    /// `Voltage`, in mV.
    pub voltage: u32,
    /// `Rate`, in mW, signed - or relative units per hour.
    pub rate: i32,
}

impl RawStatus {
    /// Reads the structure from the bytes the class answered.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < STATUS_LENGTH {
            return None;
        }
        Some(Self {
            power_state: word(bytes, 0)?,
            capacity: word(bytes, 4)?,
            voltage: word(bytes, 8)?,
            rate: i32::from_le_bytes(bytes.get(12..16)?.try_into().ok()?),
        })
    }
}

/// A little-endian word at `at`.
fn word(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

/// A name the class answered: UTF-16, up to its first nought.
fn text(bytes: &[u8]) -> Option<String> {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|unit| *unit != 0)
        .collect();
    let name = String::from_utf16_lossy(&units).trim().to_owned();
    (!name.is_empty()).then_some(name)
}

/// What a battery is, read once and again on a new tag (ADR-0186).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Described {
    /// The static information.
    pub information: Information,
    /// The name the battery gives itself, where it answered.
    pub name: Option<String>,
    /// Its maker's name, where it answered.
    pub maker: Option<String>,
    /// Whether the temperature answered when this was read: it is asked in
    /// each pass only then.
    pub reports_temperature: bool,
}

impl Described {
    /// Whether it can run the system (`BATTERY_SYSTEM_BATTERY`).
    pub fn system(&self) -> bool {
        self.information.capabilities & SYSTEM_BATTERY != 0
    }

    /// Whether it is a short-term battery, a UPS (`BATTERY_IS_SHORT_TERM`).
    pub fn short_term(&self) -> bool {
        self.information.capabilities & SHORT_TERM != 0
    }

    /// Whether this battery counts: a system battery that is not short-term
    /// (ADR-0186).
    pub fn counts(&self) -> bool {
        self.system() && !self.short_term()
    }

    /// Whether capacity and rate are relative, in no unit
    /// (`BATTERY_CAPACITY_RELATIVE`).
    pub fn relative(&self) -> bool {
        self.information.capabilities & CAPACITY_RELATIVE != 0
    }

    /// Whether it is rechargeable.
    pub fn rechargeable(&self) -> bool {
        self.information.technology == 1
    }

    /// The chemistry, where Microsoft's list names it.
    pub fn chemistry(&self) -> Option<Chemistry> {
        Chemistry::from_bytes(self.information.chemistry)
    }

    /// The chemistry's four bytes as text, for the report: printable ASCII
    /// kept, anything else as a dot.
    pub fn chemistry_bytes(&self) -> String {
        self.information
            .chemistry
            .iter()
            .take_while(|byte| **byte != 0)
            .map(|byte| {
                if byte.is_ascii_graphic() {
                    char::from(*byte)
                } else {
                    '.'
                }
            })
            .collect()
    }

    /// The design capacity in Wh; `None` where it is unknown or relative.
    pub fn design_wh(&self) -> Option<f64> {
        self.absolute(self.information.designed_capacity)
    }

    /// The full-charge capacity in Wh; `None` where it is unknown or
    /// relative.
    pub fn full_wh(&self) -> Option<f64> {
        self.absolute(self.information.full_charged_capacity)
    }

    /// The full charge as a share of the design capacity, in percent -
    /// unclamped, and in a relative battery's units as well, where both are
    /// the same units (ADR-0186). `None` where either is
    /// unknown or the design is nought.
    pub fn full_share(&self) -> Option<f64> {
        let design = known(self.information.designed_capacity)?;
        let full = known(self.information.full_charged_capacity)?;
        (design > 0).then(|| f64::from(full) * 100.0 / f64::from(design))
    }

    /// The cycle count; `None` where it is nought, which Microsoft says
    /// means the battery has no counter (ADR-0186).
    pub fn cycles(&self) -> Option<u32> {
        (self.information.cycle_count != 0).then_some(self.information.cycle_count)
    }

    /// A capacity in Wh, where it is known and not relative.
    fn absolute(&self, capacity: u32) -> Option<f64> {
        if self.relative() {
            return None;
        }
        known(capacity).map(|milli| f64::from(milli) / 1000.0)
    }
}

/// A capacity, where it is not `BATTERY_UNKNOWN_CAPACITY`.
fn known(capacity: u32) -> Option<u32> {
    (capacity != UNKNOWN_CAPACITY).then_some(capacity)
}

/// What one pass read (ADR-0186).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Status {
    /// The status.
    pub raw: RawStatus,
    /// `BatteryEstimatedTime`, where it answered.
    pub estimated_time: Option<u32>,
    /// `BatteryTemperature` in tenths of a kelvin, where it answered.
    pub temperature: Option<u32>,
}

impl Status {
    /// Whether the machine runs on mains.
    pub fn on_mains(&self) -> bool {
        self.raw.power_state & POWER_ON_LINE != 0
    }

    /// Whether the battery is charging.
    pub fn charging(&self) -> bool {
        self.raw.power_state & CHARGING != 0
    }

    /// Whether it is discharging.
    pub fn discharging(&self) -> bool {
        self.raw.power_state & DISCHARGING != 0
    }

    /// Whether its maker's hardware calls it critical.
    pub fn critical(&self) -> bool {
        self.raw.power_state & CRITICAL != 0
    }

    /// The readings, in HardwareCockpit's units, with every unknown value missing
    /// (ADR-0186).
    pub fn reading(&self, described: &Described) -> Reading {
        let relative = described.relative();
        let capacity = known(self.raw.capacity);
        let full = known(described.information.full_charged_capacity);
        let level = match (capacity, full) {
            (Some(capacity), Some(full)) if full > 0 => {
                Some(f64::from(capacity) * 100.0 / f64::from(full))
            }
            _ => None,
        };
        // The sign kept as Windows gives it: positive charging, negative
        // discharging (ADR-0186).
        #[expect(
            clippy::cast_sign_loss,
            reason = "the rate's bits compared with the unknown value's"
        )]
        let unknown_rate = self.raw.rate as u32 == UNKNOWN_RATE;
        Reading {
            level,
            remaining_wh: if relative {
                None
            } else {
                capacity.map(|milli| f64::from(milli) / 1000.0)
            },
            full_wh: described.full_wh(),
            rate_w: (!relative && !unknown_rate).then(|| f64::from(self.raw.rate) / 1000.0),
            voltage_v: (self.raw.voltage != UNKNOWN_VOLTAGE)
                .then(|| f64::from(self.raw.voltage) / 1000.0),
            remaining_s: self
                .estimated_time
                .filter(|seconds| *seconds != UNKNOWN_TIME)
                .map(f64::from),
            temperature_c: self.temperature.and_then(celsius),
        }
    }
}

/// Tenths of a kelvin as °C, where the result lies between [`COLDEST`] and
/// [`WARMEST`] (ADR-0186) - a battery that answers nought would
/// read -273 °C otherwise.
pub fn celsius(tenths_of_kelvin: u32) -> Option<f64> {
    let celsius = f64::from(tenths_of_kelvin) / 10.0 - ZERO_CELSIUS;
    (COLDEST..=WARMEST).contains(&celsius).then_some(celsius)
}

/// One pass's readings, in HardwareCockpit's units; `None` is a missing reading.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Reading {
    /// The charge level, in percent of the full charge.
    pub level: Option<f64>,
    /// The energy left, in Wh.
    pub remaining_wh: Option<f64>,
    /// The energy when full, in Wh.
    pub full_wh: Option<f64>,
    /// The rate, in W: positive charging, negative discharging.
    pub rate_w: Option<f64>,
    /// The voltage, in V.
    pub voltage_v: Option<f64>,
    /// The estimated time left, in seconds.
    pub remaining_s: Option<f64>,
    /// The temperature, in °C.
    pub temperature_c: Option<f64>,
}

/// What one pass gave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pass {
    /// The status, the estimated time and the temperature.
    pub status: Status,
    /// Whether the tag changed and what is static was read again.
    pub renewed: bool,
}

/// One battery, read through a [`Link`].
pub struct Battery<L> {
    link: L,
    tag: u32,
    described: Described,
}

impl<L> fmt::Debug for Battery<L> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Battery")
            .field("tag", &self.tag)
            .field("described", &self.described)
            .finish_non_exhaustive()
    }
}

impl<L: Link> Battery<L> {
    /// Takes the tag and reads what is static.
    ///
    /// # Errors
    ///
    /// Where no tag or no `BatteryInformation` could be had.
    pub fn open(mut link: L) -> Result<Self, Refusal> {
        let tag = take_tag(&mut link)?;
        let described = describe(&mut link, tag)?;
        Ok(Self {
            link,
            tag,
            described,
        })
    }

    /// What is static, as read last.
    pub fn described(&self) -> &Described {
        &self.described
    }

    /// The tag in force.
    pub fn tag(&self) -> u32 {
        self.tag
    }

    /// One pass: the tag, the status, the estimated time, and the
    /// temperature where it answered once (ADR-0186).
    ///
    /// A new tag - the battery swapped, or "a change in any of the data that
    /// would normally be static" - reads what is static again. A status
    /// refused for a stale tag takes the new tag and what is static, and is
    /// asked once more.
    ///
    /// # Errors
    ///
    /// Where the tag or the status could not be had.
    pub fn read(&mut self) -> Result<Pass, Refusal> {
        let mut renewed = false;
        let tag = take_tag(&mut self.link)?;
        if tag != self.tag {
            self.renew(tag)?;
            renewed = true;
        }
        let raw = match self.status() {
            Err(Refusal::StaleTag) => {
                let tag = take_tag(&mut self.link)?;
                self.renew(tag)?;
                renewed = true;
                self.status()?
            }
            other => other?,
        };
        let estimated_time = self
            .number(Level::EstimatedTime)
            .ok()
            .filter(|seconds| *seconds != UNKNOWN_TIME);
        let temperature = if self.described.reports_temperature {
            self.number(Level::Temperature).ok()
        } else {
            None
        };
        Ok(Pass {
            status: Status {
                raw,
                estimated_time,
                temperature,
            },
            renewed,
        })
    }

    fn renew(&mut self, tag: u32) -> Result<(), Refusal> {
        self.described = describe(&mut self.link, tag)?;
        self.tag = tag;
        Ok(())
    }

    fn status(&mut self) -> Result<RawStatus, Refusal> {
        let query = Query::Status { tag: self.tag };
        let answer = ask(&mut self.link, query)?;
        RawStatus::from_bytes(&answer).ok_or(Refusal::Short)
    }

    fn number(&mut self, level: Level) -> Result<u32, Refusal> {
        let query = Query::Information {
            tag: self.tag,
            level,
        };
        word(&ask(&mut self.link, query)?, 0).ok_or(Refusal::Short)
    }
}

impl<L: Link + Send + 'static> Battery<L> {
    /// The same battery behind a boxed link, for a caller that holds
    /// batteries of more than one kind of link.
    pub fn boxed(self) -> Battery<Box<dyn Link + Send>> {
        Battery {
            link: Box::new(self.link),
            tag: self.tag,
            described: self.described,
        }
    }
}

/// Sends one query and keeps the bytes the answer filled.
fn ask(link: &mut impl Link, query: Query) -> Result<Vec<u8>, Refusal> {
    let mut answer = vec![0; query.answer_length()];
    let length = link.ask(query, &mut answer)?;
    answer.truncate(length.min(answer.len()));
    Ok(answer)
}

/// The tag, with a wait of nought; [`Refusal::NoBattery`] for
/// `BATTERY_TAG_INVALID`.
fn take_tag(link: &mut impl Link) -> Result<u32, Refusal> {
    let tag = word(&ask(link, Query::Tag)?, 0).ok_or(Refusal::Short)?;
    if tag == TAG_INVALID {
        return Err(Refusal::NoBattery);
    }
    Ok(tag)
}

/// What is static, for one tag: `BatteryInformation`, which must answer;
/// the two names and the temperature, which may not.
fn describe(link: &mut impl Link, tag: u32) -> Result<Described, Refusal> {
    let information = Information::from_bytes(&ask(
        link,
        Query::Information {
            tag,
            level: Level::Information,
        },
    )?)
    .ok_or(Refusal::Short)?;
    let mut name_of = |level| {
        ask(link, Query::Information { tag, level })
            .ok()
            .and_then(|bytes| text(&bytes))
    };
    let name = name_of(Level::DeviceName);
    let maker = name_of(Level::ManufactureName);
    let reports_temperature = ask(
        link,
        Query::Information {
            tag,
            level: Level::Temperature,
        },
    )
    .is_ok_and(|bytes| bytes.len() >= 4);
    Ok(Described {
        information,
        name,
        maker,
        reports_temperature,
    })
}

/// One battery interface the class found.
#[derive(Debug)]
pub struct Found<L> {
    /// Its place in the interface order, from nought (ADR-0186).
    pub index: u32,
    /// The battery, or why it could not be opened or described.
    pub battery: Result<Battery<L>, Refusal>,
}

/// What `GetSystemPowerStatus` sums up for the whole machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SystemPower {
    /// `ACLineStatus`: 0 offline, 1 online, 255 unknown.
    pub ac_line: u8,
    /// `BatteryFlag`: 1 high, 2 low, 4 critical, 8 charging, 128 no system
    /// battery, 255 unknown.
    pub flag: u8,
    /// `BatteryLifePercent`: 0 to 100, 255 unknown.
    pub percent: u8,
    /// `SystemStatusFlag`: 1 where battery saver is on.
    pub status: u8,
    /// `BatteryLifeTime` in seconds, `u32::MAX` where unknown.
    pub life_time: u32,
    /// `BatteryFullLifeTime` in seconds, `u32::MAX` where unknown.
    pub full_life_time: u32,
}

impl SystemPower {
    /// Whether battery saver is on.
    pub fn saver(&self) -> bool {
        self.status & 1 != 0
    }

    /// Whether Windows says the machine has no system battery.
    pub fn no_system_battery(&self) -> bool {
        self.flag != 255 && self.flag & 128 != 0
    }
}

#[cfg(windows)]
pub use machine::{Device, Interface, find, interfaces, system_power};

#[cfg(windows)]
mod machine {
    use std::mem::{offset_of, size_of};

    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, GUID_DEVCLASS_BATTERY, HDEVINFO,
        SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W, SetupDiDestroyDeviceInfoList,
        SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
    };
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_INVALID_FUNCTION, ERROR_NO_MORE_ITEMS,
        ERROR_NO_SUCH_DEVICE, GENERIC_READ, HANDLE,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::Win32::System::Power::{
        BATTERY_INFORMATION, BATTERY_QUERY_INFORMATION, BATTERY_STATUS, BATTERY_WAIT_STATUS,
        GetSystemPowerStatus, SYSTEM_POWER_STATUS,
    };
    use windows::core::PCWSTR;

    use super::{
        ACCESS, Battery, Found, INFORMATION_LENGTH, Link, MOST, Query, Refusal, STATUS_LENGTH,
        SystemPower,
    };
    use crate::HwError;

    // The structures are read and written as bytes at these offsets; these
    // assertions tie them to the `windows` crate's definitions, so that a
    // crate that changed one stops compiling rather than reading the wrong
    // bytes.
    const _: () = assert!(size_of::<BATTERY_INFORMATION>() == INFORMATION_LENGTH);
    const _: () = assert!(offset_of!(BATTERY_INFORMATION, Technology) == 4);
    const _: () = assert!(offset_of!(BATTERY_INFORMATION, Chemistry) == 8);
    const _: () = assert!(offset_of!(BATTERY_INFORMATION, DesignedCapacity) == 12);
    const _: () = assert!(offset_of!(BATTERY_INFORMATION, FullChargedCapacity) == 16);
    const _: () = assert!(offset_of!(BATTERY_INFORMATION, CycleCount) == 32);
    const _: () = assert!(size_of::<BATTERY_STATUS>() == STATUS_LENGTH);
    const _: () = assert!(offset_of!(BATTERY_STATUS, Capacity) == 4);
    const _: () = assert!(offset_of!(BATTERY_STATUS, Voltage) == 8);
    const _: () = assert!(offset_of!(BATTERY_STATUS, Rate) == 12);
    const _: () = assert!(size_of::<BATTERY_QUERY_INFORMATION>() == 12);
    const _: () = assert!(offset_of!(BATTERY_QUERY_INFORMATION, InformationLevel) == 4);
    const _: () = assert!(size_of::<BATTERY_WAIT_STATUS>() == 20);
    const _: () = assert!(ACCESS == GENERIC_READ.0);

    /// One battery interface: its place in the order and its path.
    ///
    /// The path names the device instance - `ACPI\PNP0C0A\1` on the
    /// notebook - and no serial number.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Interface {
        /// Its place in the interface order, from nought.
        pub index: u32,
        /// The path `CreateFileW` opens.
        pub path: String,
    }

    /// The device information set, destroyed when this goes.
    struct Set(HDEVINFO);

    impl Drop for Set {
        fn drop(&mut self) {
            // SAFETY: the set came from SetupDiGetClassDevsW, is destroyed
            // once, and is not used afterwards.
            let _ = unsafe { SetupDiDestroyDeviceInfoList(self.0) };
        }
    }

    /// The battery interfaces present, in the class's order: Microsoft's
    /// way (*Enumerating Battery Devices*) - the class `GUID_DEVCLASS_BATTERY`,
    /// `DIGCF_PRESENT | DIGCF_DEVICEINTERFACE`, each interface's path.
    ///
    /// # Errors
    ///
    /// Where the device information set cannot be had.
    pub fn interfaces() -> Result<Vec<Interface>, HwError> {
        let class = GUID_DEVCLASS_BATTERY;
        // SAFETY: a GUID that outlives the call, no enumerator and no
        // window.
        let set = unsafe {
            SetupDiGetClassDevsW(
                Some(&raw const class),
                PCWSTR::null(),
                None,
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            )
        }
        .map_err(|error| HwError::Access(format!("SetupDiGetClassDevsW: {error}")))?;
        let set = Set(set);

        let mut found = Vec::new();
        for index in 0..MOST {
            let mut data = SP_DEVICE_INTERFACE_DATA {
                cbSize: u32::try_from(size_of::<SP_DEVICE_INTERFACE_DATA>()).unwrap_or(0),
                ..SP_DEVICE_INTERFACE_DATA::default()
            };
            // SAFETY: the set is open, the GUID outlives the call, and
            // `data` has its size filled in and outlives the call.
            let listed = unsafe {
                SetupDiEnumDeviceInterfaces(set.0, None, &raw const class, index, &raw mut data)
            };
            match listed {
                Ok(()) => {}
                Err(error) if error.code() == ERROR_NO_MORE_ITEMS.to_hresult() => break,
                Err(error) => {
                    return Err(HwError::Access(format!(
                        "SetupDiEnumDeviceInterfaces: {error}"
                    )));
                }
            }
            if let Some(path) = path_of(&set, &data) {
                found.push(Interface { index, path });
            }
        }
        Ok(found)
    }

    /// The path of one interface, or `None` where it cannot be had.
    fn path_of(set: &Set, data: &SP_DEVICE_INTERFACE_DATA) -> Option<String> {
        let mut required = 0_u32;
        // SAFETY: the set is open, `data` came from it, and no buffer is
        // passed: the call says how large one must be.
        let _ = unsafe {
            SetupDiGetDeviceInterfaceDetailW(set.0, data, None, 0, Some(&raw mut required), None)
        };
        let bytes = usize::try_from(required).ok()?;
        let header = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
        if bytes < header {
            return None;
        }
        // Words, so that the structure's four-byte alignment holds.
        let mut buffer = vec![0_u32; bytes.div_ceil(4)];
        let detail = buffer
            .as_mut_ptr()
            .cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
        // SAFETY: the buffer is at least `header` bytes long and aligned
        // for the structure; `cbSize` is its first field.
        unsafe {
            (*detail).cbSize = u32::try_from(header).ok()?;
        }
        // SAFETY: the buffer is `required` bytes long, as the first call
        // asked, and outlives the call.
        unsafe {
            SetupDiGetDeviceInterfaceDetailW(set.0, data, Some(detail), required, None, None)
        }
        .ok()?;
        let at = offset_of!(SP_DEVICE_INTERFACE_DETAIL_DATA_W, DevicePath);
        let units: Vec<u16> = buffer
            .iter()
            .flat_map(|word| word.to_le_bytes())
            .collect::<Vec<u8>>()
            .get(at..bytes)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .take_while(|unit| *unit != 0)
            .collect();
        let path = String::from_utf16_lossy(&units);
        (!path.is_empty()).then_some(path)
    }

    /// An open battery, read through the class's queries.
    pub struct Device {
        handle: HANDLE,
    }

    // SAFETY: the handle is a file handle `CreateFileW` opened on the
    // battery's device. A kernel handle belongs to the process, not to the
    // thread that opened it, and `DeviceIoControl` through it may come from
    // any thread - opened without `FILE_FLAG_OVERLAPPED`, each call waits for
    // its own answer. No context is handed to Windows that would outlive a
    // call. Moving the value hands the handle over whole; it is not `Sync`,
    // so no two threads ask through it together.
    unsafe impl Send for Device {}

    impl std::fmt::Debug for Device {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter
                .debug_struct("battery::Device")
                .finish_non_exhaustive()
        }
    }

    impl Drop for Device {
        fn drop(&mut self) {
            // SAFETY: the handle came from CreateFileW, is closed once, and
            // is not used afterwards.
            let _ = unsafe { CloseHandle(self.handle) };
        }
    }

    impl Device {
        /// Opens one interface for reading alone ([`ACCESS`]).
        ///
        /// # Errors
        ///
        /// The Windows error, as [`Refusal::Other`].
        pub fn open(interface: &Interface) -> Result<Self, Refusal> {
            let path: Vec<u16> = interface.path.encode_utf16().chain([0]).collect();
            // SAFETY: `path` is a NUL-terminated wide string that outlives
            // the call; no security attributes or template file are passed.
            let opened = unsafe {
                CreateFileW(
                    PCWSTR(path.as_ptr()),
                    ACCESS,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    None,
                    OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL,
                    None,
                )
            };
            opened
                .map(|handle| Self { handle })
                .map_err(|error| refusal(&error))
        }
    }

    impl Link for Device {
        #[expect(
            clippy::map_err_ignore,
            reason = "a length that does not fit a `u32` or a `usize` is all the conversions say, and `Short` says it"
        )]
        fn ask(&mut self, query: Query, answer: &mut [u8]) -> Result<usize, Refusal> {
            let input = query.input();
            let input_length = u32::try_from(input.len()).map_err(|_| Refusal::Short)?;
            let answer_length = u32::try_from(answer.len()).map_err(|_| Refusal::Short)?;
            let mut returned = 0_u32;
            // SAFETY: both buffers are as long as said and outlive the call;
            // the code is one of the three read queries (`Query::code`), and
            // the class reads the question from the one and writes its answer
            // into the other.
            let sent = unsafe {
                DeviceIoControl(
                    self.handle,
                    query.code(),
                    Some(input.as_ptr().cast()),
                    input_length,
                    Some(answer.as_mut_ptr().cast()),
                    answer_length,
                    Some(&raw mut returned),
                    None,
                )
            };
            sent.map_err(|error| refusal(&error))?;
            usize::try_from(returned).map_err(|_| Refusal::Short)
        }
    }

    /// The refusal a Windows error is.
    fn refusal(error: &windows::core::Error) -> Refusal {
        let code = error.code();
        if code == ERROR_NO_SUCH_DEVICE.to_hresult() || code == ERROR_FILE_NOT_FOUND.to_hresult() {
            Refusal::StaleTag
        } else if code == ERROR_INVALID_FUNCTION.to_hresult() {
            Refusal::Unsupported
        } else {
            #[expect(
                clippy::cast_sign_loss,
                reason = "the HRESULT's bits, from which the Windows code is taken"
            )]
            let bits = code.0 as u32;
            Refusal::Other(bits & 0xFFFF)
        }
    }

    /// Every battery interface, each opened for reading and described.
    ///
    /// # Errors
    ///
    /// Where the interfaces cannot be listed at all.
    pub fn find() -> Result<Vec<Found<Device>>, HwError> {
        Ok(interfaces()?
            .iter()
            .map(|interface| Found {
                index: interface.index,
                battery: Device::open(interface).and_then(Battery::open),
            })
            .collect())
    }

    /// What `GetSystemPowerStatus` says, or `None` where it fails.
    pub fn system_power() -> Option<SystemPower> {
        let mut status = SYSTEM_POWER_STATUS::default();
        // SAFETY: `status` is a structure the call writes into and that
        // outlives it.
        unsafe { GetSystemPowerStatus(&raw mut status) }.ok()?;
        Some(SystemPower {
            ac_line: status.ACLineStatus,
            flag: status.BatteryFlag,
            percent: status.BatteryLifePercent,
            status: status.SystemStatusFlag,
            life_time: status.BatteryLifeTime,
            full_life_time: status.BatteryFullLifeTime,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The notebook's battery as measured on 2026-10-20 (ADR-0186): a
    /// system battery in mWh, chemistry `OTI0`, design 75 002, full
    /// 75 034, no cycle counter.
    fn notebook() -> Information {
        Information {
            capabilities: SYSTEM_BATTERY,
            technology: 1,
            chemistry: *b"OTI0",
            designed_capacity: 75_002,
            full_charged_capacity: 75_034,
            cycle_count: 0,
        }
    }

    fn information_bytes(information: Information) -> Vec<u8> {
        let mut bytes = vec![0; INFORMATION_LENGTH];
        bytes[0..4].copy_from_slice(&information.capabilities.to_le_bytes());
        bytes[4] = information.technology;
        bytes[8..12].copy_from_slice(&information.chemistry);
        bytes[12..16].copy_from_slice(&information.designed_capacity.to_le_bytes());
        bytes[16..20].copy_from_slice(&information.full_charged_capacity.to_le_bytes());
        bytes[32..36].copy_from_slice(&information.cycle_count.to_le_bytes());
        bytes
    }

    fn status_bytes(status: RawStatus) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(STATUS_LENGTH);
        bytes.extend_from_slice(&status.power_state.to_le_bytes());
        bytes.extend_from_slice(&status.capacity.to_le_bytes());
        bytes.extend_from_slice(&status.voltage.to_le_bytes());
        bytes.extend_from_slice(&status.rate.to_le_bytes());
        bytes
    }

    fn described(information: Information) -> Described {
        Described {
            information,
            name: None,
            maker: None,
            reports_temperature: false,
        }
    }

    /// The notebook on mains, neither charging nor discharging, as measured.
    fn on_mains() -> RawStatus {
        RawStatus {
            power_state: POWER_ON_LINE,
            capacity: 59_665,
            voltage: 16_526,
            rate: 0,
        }
    }

    // --- the closed set (ADR-0186) ---------------------------------

    fn every_query() -> Vec<Query> {
        let mut queries = vec![Query::Tag, Query::Status { tag: 1 }];
        queries.extend(
            Level::ALL
                .into_iter()
                .map(|level| Query::Information { tag: 1, level }),
        );
        queries
    }

    #[test]
    fn the_call_set_is_the_three_queries_and_nothing_that_sets() {
        let mut codes: Vec<u32> = every_query().into_iter().map(Query::code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(
            codes,
            vec![
                IOCTL_BATTERY_QUERY_TAG,
                IOCTL_BATTERY_QUERY_INFORMATION,
                IOCTL_BATTERY_QUERY_STATUS
            ]
        );
        for code in codes {
            // CTL_CODE: device type in the high word, access in bits 14-15.
            assert_eq!(code >> 16, 0x29, "the battery device type: {code:#x}");
            assert_eq!((code >> 14) & 3, 1, "FILE_READ_ACCESS alone: {code:#x}");
            assert_ne!(code, 0x0029_8048, "never IOCTL_BATTERY_SET_INFORMATION");
        }
    }

    #[test]
    fn the_three_private_levels_cannot_be_asked() {
        // BatteryManufactureDate 5, BatteryUniqueID 7, BatterySerialNumber 8;
        // and the granularity, 1, which nothing needs.
        let raw: Vec<i32> = Level::ALL.into_iter().map(Level::raw).collect();
        assert_eq!(raw, vec![0, 2, 3, 4, 6]);
        for private in [5, 7, 8] {
            assert!(!raw.contains(&private), "level {private} is never asked");
        }
    }

    #[test]
    #[cfg(windows)]
    fn the_codes_and_levels_are_microsoft_s() {
        use windows::Win32::System::Power as power;

        assert_eq!(IOCTL_BATTERY_QUERY_TAG, power::IOCTL_BATTERY_QUERY_TAG);
        assert_eq!(
            IOCTL_BATTERY_QUERY_INFORMATION,
            power::IOCTL_BATTERY_QUERY_INFORMATION
        );
        assert_eq!(
            IOCTL_BATTERY_QUERY_STATUS,
            power::IOCTL_BATTERY_QUERY_STATUS
        );
        assert_eq!(power::IOCTL_BATTERY_SET_INFORMATION, 0x0029_8048);
        assert_eq!(Level::Information.raw(), power::BatteryInformation.0);
        assert_eq!(Level::Temperature.raw(), power::BatteryTemperature.0);
        assert_eq!(Level::EstimatedTime.raw(), power::BatteryEstimatedTime.0);
        assert_eq!(Level::DeviceName.raw(), power::BatteryDeviceName.0);
        assert_eq!(
            Level::ManufactureName.raw(),
            power::BatteryManufactureName.0
        );
        for private in [
            power::BatterySerialNumber,
            power::BatteryUniqueID,
            power::BatteryManufactureDate,
        ] {
            assert!(Level::ALL.iter().all(|level| level.raw() != private.0));
        }
        assert_eq!(SYSTEM_BATTERY, power::BATTERY_SYSTEM_BATTERY);
        assert_eq!(CAPACITY_RELATIVE, power::BATTERY_CAPACITY_RELATIVE);
        assert_eq!(SHORT_TERM, power::BATTERY_IS_SHORT_TERM);
        assert_eq!(UNKNOWN_CAPACITY, power::BATTERY_UNKNOWN_CAPACITY);
        assert_eq!(UNKNOWN_VOLTAGE, power::BATTERY_UNKNOWN_VOLTAGE);
        assert_eq!(UNKNOWN_RATE, power::BATTERY_UNKNOWN_RATE);
        assert_eq!(UNKNOWN_TIME, power::BATTERY_UNKNOWN_TIME);
        assert_eq!(
            [POWER_ON_LINE, DISCHARGING, CHARGING, CRITICAL],
            [
                power::BATTERY_POWER_ON_LINE,
                power::BATTERY_DISCHARGING,
                power::BATTERY_CHARGING,
                power::BATTERY_CRITICAL
            ]
        );
    }

    #[test]
    fn a_query_carries_its_tag_and_level_and_waits_for_nothing() {
        assert_eq!(Query::Tag.input(), vec![0, 0, 0, 0]);
        assert_eq!(
            Query::Information {
                tag: 7,
                level: Level::Temperature
            }
            .input(),
            vec![7, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0]
        );
        let status = Query::Status { tag: 7 }.input();
        assert_eq!(status.len(), 20);
        assert_eq!(&status[..4], &[7, 0, 0, 0]);
        assert!(
            status[4..].iter().all(|byte| *byte == 0),
            "a timeout of nought"
        );
    }

    // --- decoding --------------------------------------------------------------

    #[test]
    fn the_notebook_s_information_decodes() {
        let information =
            Information::from_bytes(&information_bytes(notebook())).expect("long enough");
        assert_eq!(information, notebook());
        let battery = described(information);
        assert!(battery.counts());
        assert!(!battery.relative());
        assert!(battery.rechargeable());
        assert_eq!(battery.chemistry(), None, "OTI0 is in none of the lists");
        assert_eq!(battery.chemistry_bytes(), "OTI0");
        assert_eq!(battery.design_wh(), Some(75.002));
        assert_eq!(battery.full_wh(), Some(75.034));
        assert_eq!(battery.cycles(), None, "nought is no counter");
        assert!(Information::from_bytes(&[0; 35]).is_none());
    }

    #[test]
    fn wear_is_the_full_charge_s_share_of_the_design_unclamped() {
        let share = described(notebook()).full_share().expect("both known");
        assert!((share - 100.042_665).abs() < 1e-4, "{share}");
        let worn = described(Information {
            full_charged_capacity: 60_001,
            ..notebook()
        });
        assert!((worn.full_share().expect("known") - 79.998).abs() < 1e-2);
        let no_design = described(Information {
            designed_capacity: 0,
            ..notebook()
        });
        assert_eq!(no_design.full_share(), None);
        let unknown = described(Information {
            designed_capacity: UNKNOWN_CAPACITY,
            ..notebook()
        });
        assert_eq!(unknown.full_share(), None);
        assert_eq!(unknown.design_wh(), None);
    }

    #[test]
    fn the_status_reads_in_the_service_s_units() {
        let raw = RawStatus::from_bytes(&status_bytes(on_mains())).expect("long enough");
        assert_eq!(raw, on_mains());
        let status = Status {
            raw,
            estimated_time: None,
            temperature: None,
        };
        assert!(status.on_mains());
        assert!(!status.charging() && !status.discharging() && !status.critical());
        let reading = status.reading(&described(notebook()));
        let level = reading.level.expect("a level");
        assert!((level - 79.517_285).abs() < 1e-4, "{level}");
        assert_eq!(reading.remaining_wh, Some(59.665));
        assert_eq!(reading.full_wh, Some(75.034));
        assert_eq!(reading.voltage_v, Some(16.526));
        assert_eq!(reading.rate_w, Some(0.0));
        assert_eq!(reading.remaining_s, None);
        assert_eq!(reading.temperature_c, None);
    }

    #[test]
    fn the_rate_keeps_its_sign() {
        let notebook = described(notebook());
        let charging = Status {
            raw: RawStatus {
                power_state: POWER_ON_LINE | CHARGING,
                rate: 23_400,
                ..on_mains()
            },
            ..Status::default()
        };
        assert!(charging.charging());
        assert_eq!(charging.reading(&notebook).rate_w, Some(23.4));
        let discharging = Status {
            raw: RawStatus {
                power_state: DISCHARGING,
                rate: -9_120,
                ..on_mains()
            },
            estimated_time: Some(19_800),
            temperature: None,
        };
        assert!(discharging.discharging() && !discharging.on_mains());
        let reading = discharging.reading(&notebook);
        assert_eq!(reading.rate_w, Some(-9.12));
        assert_eq!(reading.remaining_s, Some(19_800.0));
    }

    #[test]
    fn every_unknown_value_is_a_missing_reading() {
        #[expect(
            clippy::cast_possible_wrap,
            reason = "the unknown rate is the bits 0x80000000"
        )]
        let unknown_rate = UNKNOWN_RATE as i32;
        let status = Status {
            raw: RawStatus {
                power_state: DISCHARGING,
                capacity: UNKNOWN_CAPACITY,
                voltage: UNKNOWN_VOLTAGE,
                rate: unknown_rate,
            },
            estimated_time: Some(UNKNOWN_TIME),
            temperature: None,
        };
        let reading = status.reading(&described(notebook()));
        assert_eq!(reading.level, None);
        assert_eq!(reading.remaining_wh, None);
        assert_eq!(reading.rate_w, None);
        assert_eq!(reading.voltage_v, None);
        assert_eq!(reading.remaining_s, None);
        assert_eq!(
            reading.full_wh,
            Some(75.034),
            "the full charge is still known"
        );
    }

    #[test]
    fn a_full_charge_of_nought_gives_no_level() {
        let empty = described(Information {
            full_charged_capacity: 0,
            ..notebook()
        });
        let status = Status {
            raw: on_mains(),
            ..Status::default()
        };
        assert_eq!(status.reading(&empty).level, None);
    }

    #[test]
    fn a_relative_battery_gives_a_level_and_a_share_and_no_units() {
        let relative = described(Information {
            capabilities: SYSTEM_BATTERY | CAPACITY_RELATIVE,
            designed_capacity: 1000,
            full_charged_capacity: 870,
            ..notebook()
        });
        assert!(relative.relative());
        assert_eq!(relative.design_wh(), None);
        assert_eq!(relative.full_wh(), None);
        assert!((relative.full_share().expect("a share") - 87.0).abs() < 1e-9);
        let status = Status {
            raw: RawStatus {
                power_state: DISCHARGING,
                capacity: 435,
                voltage: 11_100,
                rate: -120,
            },
            ..Status::default()
        };
        let reading = status.reading(&relative);
        assert!((reading.level.expect("a level") - 50.0).abs() < 1e-9);
        assert_eq!(reading.remaining_wh, None);
        assert_eq!(reading.full_wh, None);
        assert_eq!(reading.rate_w, None, "no rate in no unit");
        assert_eq!(reading.voltage_v, Some(11.1), "the voltage is in mV still");
    }

    #[test]
    fn the_temperature_is_tenths_of_a_kelvin_within_its_bounds() {
        let warm = celsius(3032).expect("30.05 °C");
        assert!((warm - 30.05).abs() < 1e-9, "{warm}");
        assert_eq!(celsius(0), None, "nought would be -273 °C");
        assert_eq!(celsius(2500), None, "-23.15 °C is below the bound");
        assert!(celsius(2532).is_some(), "-19.95 °C is within");
        assert!(celsius(3531).is_some(), "79.95 °C is within");
        assert_eq!(celsius(3532), None, "80.05 °C is above the bound");
    }

    #[test]
    fn a_short_term_battery_does_not_count() {
        let ups = described(Information {
            capabilities: SYSTEM_BATTERY | SHORT_TERM,
            ..notebook()
        });
        assert!(ups.system() && ups.short_term());
        assert!(!ups.counts());
        let mains_only = described(Information {
            capabilities: 0,
            ..notebook()
        });
        assert!(!mains_only.counts(), "not a system battery");
    }

    #[test]
    fn microsoft_s_chemistries_are_named() {
        assert_eq!(Chemistry::from_bytes(*b"LION"), Some(Chemistry::LithiumIon));
        assert_eq!(Chemistry::from_bytes(*b"Li-I"), Some(Chemistry::LithiumIon));
        assert_eq!(
            Chemistry::from_bytes(*b"NiMH"),
            Some(Chemistry::NickelMetalHydride)
        );
        assert_eq!(
            Chemistry::from_bytes(*b"RAM\0"),
            Some(Chemistry::AlkalineManganese)
        );
        assert_eq!(Chemistry::from_bytes(*b"PbAc"), Some(Chemistry::LeadAcid));
        assert_eq!(Chemistry::from_bytes(*b"OTI0"), None);
        assert_eq!(Chemistry::LithiumIon.code(), "lithium_ion");
    }

    #[test]
    fn the_system_s_sum_says_battery_saver_and_no_battery() {
        let notebook = SystemPower {
            ac_line: 1,
            flag: 1,
            percent: 80,
            status: 0,
            life_time: u32::MAX,
            full_life_time: u32::MAX,
        };
        assert!(!notebook.saver());
        assert!(!notebook.no_system_battery());
        let desktop = SystemPower {
            flag: 128,
            ..notebook
        };
        assert!(desktop.no_system_battery());
        let unknown = SystemPower {
            flag: 255,
            ..notebook
        };
        assert!(!unknown.no_system_battery(), "unknown is not none");
        assert!(
            SystemPower {
                status: 1,
                ..notebook
            }
            .saver()
        );
    }

    // --- the tag (ADR-0186) -------------------------------------------

    /// A made-up battery: the tag it has, what it answers, and every query
    /// it was sent.
    struct Made {
        tag: u32,
        information: Information,
        status: RawStatus,
        temperature: Option<u32>,
        /// How many status queries are refused as stale before one answers.
        stale: u32,
        sent: Vec<Query>,
    }

    impl Made {
        fn notebook() -> Self {
            Self {
                tag: 1,
                information: notebook(),
                status: on_mains(),
                temperature: None,
                stale: 0,
                sent: Vec::new(),
            }
        }
    }

    impl Link for Made {
        fn ask(&mut self, query: Query, answer: &mut [u8]) -> Result<usize, Refusal> {
            self.sent.push(query);
            let bytes = match query {
                Query::Tag => self.tag.to_le_bytes().to_vec(),
                Query::Information { tag, .. } | Query::Status { tag } if tag != self.tag => {
                    return Err(Refusal::StaleTag);
                }
                Query::Status { .. } if self.stale > 0 => {
                    self.stale -= 1;
                    self.tag += 1;
                    return Err(Refusal::StaleTag);
                }
                Query::Status { .. } => status_bytes(self.status),
                Query::Information { level, .. } => match level {
                    Level::Information => information_bytes(self.information),
                    Level::Temperature => match self.temperature {
                        Some(value) => value.to_le_bytes().to_vec(),
                        None => return Err(Refusal::Unsupported),
                    },
                    Level::EstimatedTime => UNKNOWN_TIME.to_le_bytes().to_vec(),
                    Level::DeviceName => "Battery"
                        .encode_utf16()
                        .chain([0])
                        .flat_map(u16::to_le_bytes)
                        .collect(),
                    Level::ManufactureName => return Err(Refusal::Unsupported),
                },
            };
            answer[..bytes.len()].copy_from_slice(&bytes);
            Ok(bytes.len())
        }
    }

    #[test]
    fn a_battery_is_described_once_and_read_each_pass() {
        let mut battery = Battery::open(Made::notebook()).expect("opens");
        assert_eq!(battery.described().name.as_deref(), Some("Battery"));
        assert_eq!(battery.described().maker, None);
        assert!(!battery.described().reports_temperature);
        battery.link.sent.clear();

        let pass = battery.read().expect("reads");
        assert!(!pass.renewed);
        assert_eq!(pass.status.raw, on_mains());
        assert_eq!(pass.status.estimated_time, None, "unknown on mains");
        assert_eq!(
            battery.link.sent,
            vec![
                Query::Tag,
                Query::Status { tag: 1 },
                Query::Information {
                    tag: 1,
                    level: Level::EstimatedTime
                },
            ],
            "no temperature asked where it never answered"
        );
    }

    #[test]
    fn a_temperature_that_answered_once_is_asked_each_pass() {
        let mut made = Made::notebook();
        made.temperature = Some(3032);
        let mut battery = Battery::open(made).expect("opens");
        assert!(battery.described().reports_temperature);
        let pass = battery.read().expect("reads");
        assert_eq!(pass.status.temperature, Some(3032));
    }

    #[test]
    fn a_new_tag_reads_what_is_static_again() {
        let mut battery = Battery::open(Made::notebook()).expect("opens");
        battery.link.tag = 2;
        battery.link.information.full_charged_capacity = 74_000;
        let pass = battery.read().expect("reads");
        assert!(pass.renewed);
        assert_eq!(battery.tag(), 2);
        assert_eq!(
            battery.described().information.full_charged_capacity,
            74_000
        );
    }

    #[test]
    fn a_stale_tag_is_taken_again_once() {
        let mut battery = Battery::open(Made::notebook()).expect("opens");
        battery.link.stale = 1;
        let pass = battery.read().expect("the second try answers");
        assert!(pass.renewed);
        assert_eq!(battery.tag(), 2);

        // Twice stale in one pass is not tried a third time.
        battery.link.stale = 2;
        assert_eq!(battery.read().map(|_| ()), Err(Refusal::StaleTag));
    }

    #[test]
    fn no_battery_behind_the_interface_is_said() {
        let mut made = Made::notebook();
        made.tag = TAG_INVALID;
        assert_eq!(Battery::open(made).map(|_| ()), Err(Refusal::NoBattery));
    }

    #[test]
    fn nothing_but_the_closed_set_is_ever_sent() {
        let mut made = Made::notebook();
        made.temperature = Some(3000);
        let mut battery = Battery::open(made).expect("opens");
        battery.link.stale = 1;
        for _ in 0..3 {
            let _ = battery.read();
        }
        battery.link.tag = 9;
        let _ = battery.read();
        let every = every_query();
        for query in &battery.link.sent {
            let normal = match *query {
                Query::Tag => Query::Tag,
                Query::Status { .. } => Query::Status { tag: 1 },
                Query::Information { level, .. } => Query::Information { tag: 1, level },
            };
            assert!(every.contains(&normal), "{query:?}");
        }
    }
}
