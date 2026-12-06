// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! External controllers, coolers and power supplies, reached over USB HID
//! (ADR-0015, ADR-0182).
//!
//! A different world from the mainboard chips: no kernel driver, no bus lock,
//! no administrator rights, and devices that come and go while the service
//! runs. The transport is [`crate::hid`]; the modules here say which devices
//! HardwareCockpit knows ([`MODELS`]), decode what each reports, and read it
//! ([`Reader`]).
//!
//! # Read, and three families written
//!
//! ADR-0182 decided that every family LibreHardwareMonitor reads by listening
//! or asking is read - the Aqua Computer devices ([`aquacomputer`]), the NZXT
//! Krakens ([`nzxt`]), the Arctic controller ([`arctic`]), the MSI coolers
//! ([`msi`]), the Razer controller ([`razer`]), the AeroCool hubs
//! ([`aerocool`]) and the Corsair and MSI power supplies ([`corsair_psu`],
//! [`msi_psu`]). Where a device has to be asked, the question is a
//! [`crate::hid::Query`] its module makes, with the template's lines showing
//! it sets nothing.
//!
//! Three families are written as well (ADR-0182): the Arctic controller, the
//! MSI coolers and the Kraken X42 to X72. What can be sent to them is a
//! [`crate::hid::Command`] their modules make for a duty and nothing else, and
//! what a device held before is read and played back by [`writing`] - under
//! AGENTS.md rule 1 and ADR-0173's safeguards, which the service applies per
//! device. Every other family is read only.
//!
//! # Status
//!
//! Every family but the Aquaero is "from tables" (ADR-0014) and measured on
//! nothing: no such device is at hand. Each decoder is tested against reports
//! built from the template's offsets. Where a device reports voltage, current
//! and power per channel - the Aquaero, the Octo, the Quadro - its reading
//! proves itself on every machine it is found on ([`self_check`]).

pub mod aerocool;
pub mod aquacomputer;
pub mod arctic;
pub mod corsair_psu;
mod guard;
pub mod msi;
pub mod msi_psu;
pub mod nzxt;
pub mod razer;
pub mod writing;

use std::time::{Duration, Instant};

use crate::HwError;
use crate::hid::{Command, DeviceInfo, Query};

/// What a reading measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Quantity {
    /// Degrees Celsius.
    Temperature,
    /// Revolutions per minute - a fan's or a pump's.
    Speed,
    /// The duty an output runs at, in percent, as the device reports it.
    Duty,
    /// Litres an hour.
    Flow,
    /// Volts.
    Voltage,
    /// Amperes.
    Current,
    /// Watts.
    Power,
}

/// One sensor of a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sensor {
    /// The end of its identifier: the quantity, then the channel -
    /// `temp/liquid`, `fan/pump`, `pwm/0`, `volt/12v`.
    pub key: &'static str,
    /// The name the template gives it.
    pub name: &'static str,
    /// What it measures.
    pub quantity: Quantity,
}

/// A sensor of a family's table, and how the family reads it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Entry<H> {
    pub(crate) key: &'static str,
    pub(crate) name: &'static str,
    pub(crate) quantity: Quantity,
    pub(crate) how: H,
}

/// One line of a family's table.
pub(crate) const fn entry<H>(
    key: &'static str,
    name: &'static str,
    quantity: Quantity,
    how: H,
) -> Entry<H> {
    Entry {
        key,
        name,
        quantity,
        how,
    }
}

/// The sensors of a table, in its order.
pub(crate) fn sensors_of<H>(table: &[Entry<H>]) -> Vec<Sensor> {
    table
        .iter()
        .map(|entry| Sensor {
            key: entry.key,
            name: entry.name,
            quantity: entry.quantity,
        })
        .collect()
}

/// Fills `out` in the table's order: the table is what keeps the sensors and
/// their values in step.
pub(crate) fn fill<H>(
    table: &[Entry<H>],
    out: &mut [Option<f32>],
    mut value: impl FnMut(&H) -> Option<f32>,
) {
    for (slot, entry) in out.iter_mut().zip(table) {
        *slot = value(&entry.how);
    }
}

/// A report of `length` bytes that starts with `head`, nought after it - the
/// shape of every request and command the families send.
///
/// Built rather than indexed into, so that no byte of a request is a place
/// that can panic (AGENTS.md, rule 5). A head
/// longer than `length` is kept whole; none of the callers has one.
pub(crate) fn padded(head: &[u8], length: usize) -> Vec<u8> {
    let mut bytes = head.to_vec();
    bytes.resize(length.max(head.len()), 0);
    bytes
}

/// The two bytes at `at` of a report, or `None` where it is too short.
pub(crate) fn pair(report: &[u8], at: usize) -> Option<[u8; 2]> {
    report.get(at..at.checked_add(2)?)?.try_into().ok()
}

/// Why a report could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReportError {
    /// The report is shorter than the offsets its decoder uses.
    #[error("report is {got} bytes, need at least {need}")]
    TooShort {
        /// Length that arrived.
        got: usize,
        /// Length required.
        need: usize,
    },
    /// The report does not start with the expected id.
    ///
    /// Every offset is counted from that byte. If a transport strips it,
    /// everything shifts by one and the readings become plausible looking
    /// nonsense - so the anchor is checked rather than assumed.
    #[error("report starts with 0x{got:02X}, expected 0x{expected:02X}")]
    WrongReport {
        /// The first byte that arrived.
        got: u8,
        /// The report id this decoder reads.
        expected: u8,
    },
    /// The report is the right one and carries no reading this time.
    #[error("the report carries no reading")]
    NoReading,
}

/// How HardwareCockpit reads a family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    /// The Aquaero, decoded from facts alone (ADR-0015).
    Aquaero,
    /// The other Aqua Computer devices ([`aquacomputer::devices`]).
    AquaComputer(aquacomputer::devices::Device),
    /// The Kraken X42 to X72 ([`nzxt`]).
    KrakenX,
    /// The Kraken X3, Z3, 2023, 2023 Elite and Elite v2; the X3 has no fans.
    KrakenV3 {
        /// Whether the model has a fan header.
        fans: bool,
    },
    /// The Arctic fan controller ([`arctic`]).
    Arctic,
    /// An MSI CoreLiquid cooler ([`msi`]).
    CoreLiquid {
        /// The S360, whose fans the template names apart.
        s360: bool,
    },
    /// The Razer PWM PC fan controller ([`razer`]).
    Razer,
    /// An AeroCool P7-H1 hub ([`aerocool`]).
    AeroCool,
    /// A Corsair HXi or RMi power supply ([`corsair_psu`]).
    CorsairPsu,
    /// MSI's MEG Ai1300P ([`msi_psu`]).
    MsiPsu,
}

/// How a family's readings arrive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// The device pushes a report by itself.
    Pushed,
    /// The device answers a question with a report.
    Asked,
    /// The device hands over a feature report.
    Feature,
    /// The Corsair supplies: a question per value, a rail selected first.
    Exchanges,
    /// The Razer controller: a feature report asked per channel.
    PerChannel,
}

impl Family {
    /// The sensors this family reads, in the order [`Reader::read`] fills
    /// them.
    pub fn sensors(self) -> Vec<Sensor> {
        match self {
            Self::Aquaero => aquacomputer::aquaero_sensors(),
            Self::AquaComputer(device) => device.sensors(),
            Self::KrakenX => nzxt::kraken_x_sensors(),
            Self::KrakenV3 { fans } => nzxt::kraken_v3_sensors(fans),
            Self::Arctic => arctic::sensors(),
            Self::CoreLiquid { s360 } => msi::sensors(s360),
            Self::Razer => razer::sensors(),
            Self::AeroCool => aerocool::sensors(),
            Self::CorsairPsu => corsair_psu::sensors(),
            Self::MsiPsu => msi_psu::sensors(),
        }
    }

    /// Whether the family's reports carry voltage, current and power per
    /// channel, so that its reading proves itself ([`self_check`]).
    pub fn checks_itself(self) -> bool {
        matches!(
            self,
            Self::Aquaero
                | Self::AquaComputer(
                    aquacomputer::devices::Device::Octo | aquacomputer::devices::Device::Quadro
                )
        )
    }

    /// Whether the family is read without sending it anything: it pushes
    /// its reports, or hands over a feature report.
    pub fn only_listened_to(self) -> bool {
        matches!(self.way(), Way::Pushed | Way::Feature)
    }

    /// How the family is written, for the three ADR-0182 writes;
    /// `None` for every family that is read only.
    pub fn written(self) -> Option<writing::Written> {
        match self {
            Self::Arctic => Some(writing::Written::Arctic),
            Self::CoreLiquid { s360 } => Some(writing::Written::CoreLiquid { s360 }),
            Self::KrakenX => Some(writing::Written::KrakenX),
            _ => None,
        }
    }

    fn way(self) -> Way {
        match self {
            Self::AquaComputer(device) if device.feature().is_some() => Way::Feature,
            Self::Aquaero
            | Self::AquaComputer(_)
            | Self::KrakenX
            | Self::Arctic
            | Self::AeroCool => Way::Pushed,
            Self::KrakenV3 { .. } | Self::CoreLiquid { .. } | Self::MsiPsu => Way::Asked,
            Self::CorsairPsu => Way::Exchanges,
            Self::Razer => Way::PerChannel,
        }
    }

    /// Whether the family's reports carry no id, so that Windows leads each
    /// with a nought the transport drops (`crate::hid`): the decoders count
    /// as the template does, with the nought.
    fn unnumbered(self) -> bool {
        matches!(self, Self::AeroCool | Self::CorsairPsu | Self::MsiPsu)
    }

    /// Decodes a report, its id first, into `out`, which holds a place for
    /// each of [`Self::sensors`].
    ///
    /// Public for the fuzz target `hid_reports` (`fuzz/fuzz_targets/`): a
    /// report is whatever a device on the bus sends, and the service decodes
    /// it as LocalSystem, so its decoders are fuzzed without a device
    /// (`docs/06-quality/fuzzing.md`). The service itself reaches it only
    /// through [`Reader::read`].
    ///
    /// # Errors
    ///
    /// [`ReportError`] when the report is not one the family's decoder
    /// reads, and [`ReportError::NoReading`] for the families read value by
    /// value rather than report by report.
    pub fn decode(self, report: &[u8], out: &mut [Option<f32>]) -> Result<(), ReportError> {
        match self {
            Self::Aquaero => aquacomputer::decode_aquaero_into(report, out),
            Self::AquaComputer(device) => device.decode(report, out),
            Self::KrakenX => nzxt::decode_kraken_x(report, out),
            Self::KrakenV3 { fans } => nzxt::decode_kraken_v3(fans, report, out),
            Self::Arctic => arctic::decode(report, out),
            Self::CoreLiquid { s360 } => msi::decode(s360, report, out),
            Self::AeroCool => aerocool::decode(report, out),
            Self::MsiPsu => msi_psu::decode(report, out),
            // Read value by value, not report by report.
            Self::Razer | Self::CorsairPsu => Err(ReportError::NoReading),
        }
    }
}

/// A device HardwareCockpit knows by its vendor and product identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    /// USB vendor identifier.
    pub vendor_id: u16,
    /// USB product identifier.
    pub product_id: u16,
    /// The maker, as the window names it.
    pub maker: &'static str,
    /// The model, as the window names it.
    pub name: &'static str,
    /// The identifier segment of its sensors: `hid/<slug>/<n>/...`.
    pub slug: &'static str,
    /// How it is read; `None` for a device the template knows that HardwareCockpit
    /// does not read (ADR-0182).
    pub family: Option<Family>,
    /// The interface its readings come on, where the template names one.
    pub interface: Option<i32>,
}

impl Model {
    /// Maker and model: `NZXT Kraken X`.
    pub fn title(&self) -> String {
        format!("{} {}", self.maker, self.name)
    }
}

const fn read(
    vendor_id: u16,
    product_id: u16,
    maker: &'static str,
    name: &'static str,
    slug: &'static str,
    family: Family,
) -> Model {
    Model {
        vendor_id,
        product_id,
        maker,
        name,
        slug,
        family: Some(family),
        interface: None,
    }
}

const fn named(
    vendor_id: u16,
    product_id: u16,
    maker: &'static str,
    name: &'static str,
    slug: &'static str,
) -> Model {
    Model {
        vendor_id,
        product_id,
        maker,
        name,
        slug,
        family: None,
        interface: None,
    }
}

const fn hub(product_id: u16, name: &'static str, slug: &'static str) -> Model {
    Model {
        vendor_id: aerocool::VENDOR_ID,
        product_id,
        maker: "AeroCool",
        name,
        slug,
        family: Some(Family::AeroCool),
        interface: Some(aerocool::INTERFACE),
    }
}

use aquacomputer::devices::Device as Aqua;

const AQUA: &str = "Aqua Computer";
const AQUA_ID: u16 = aquacomputer::VENDOR_ID;
const NZXT: u16 = nzxt::VENDOR_ID;
const CORSAIR: u16 = corsair_psu::VENDOR_ID;

/// Every device the template knows by its identifiers, read or not.
///
/// The product identifiers are the template's: `AquaComputerGroup.cs`,
/// lines 27-104 (and the Aquaero's own, ADR-0015); `NzxtGroup.cs`,
/// lines 28-56; `ArcticGroup.cs`, lines 20-21; `MsiConstants.cs`,
/// lines 14-20; `RazerGroup.cs`, line 32; `AeroCoolGroup.cs`, lines 22-25.
/// The power supplies' identifiers are the devices' own; of them the
/// AX1600i is named and not read, with no protocol of its ported.
pub const MODELS: &[Model] = &[
    read(AQUA_ID, 0xF001, AQUA, "Aquaero", "aquaero", Family::Aquaero),
    read(
        AQUA_ID,
        0xF00E,
        AQUA,
        "D5 Next",
        "d5-next",
        Family::AquaComputer(Aqua::D5Next),
    ),
    read(
        AQUA_ID,
        0xF011,
        AQUA,
        "Octo",
        "octo",
        Family::AquaComputer(Aqua::Octo),
    ),
    read(
        AQUA_ID,
        0xF00D,
        AQUA,
        "Quadro",
        "quadro",
        Family::AquaComputer(Aqua::Quadro),
    ),
    read(
        AQUA_ID,
        0xF00A,
        AQUA,
        "Farbwerk",
        "farbwerk",
        Family::AquaComputer(Aqua::Farbwerk),
    ),
    read(
        AQUA_ID,
        0xF010,
        AQUA,
        "Farbwerk 360",
        "farbwerk-360",
        Family::AquaComputer(Aqua::Farbwerk360),
    ),
    read(
        AQUA_ID,
        0xF012,
        AQUA,
        "High Flow Next",
        "high-flow-next",
        Family::AquaComputer(Aqua::HighFlowNext),
    ),
    read(
        AQUA_ID,
        0xF00B,
        AQUA,
        "Aquastream Ultimate",
        "aquastream-ultimate",
        Family::AquaComputer(Aqua::AquastreamUltimate),
    ),
    read(
        AQUA_ID,
        0xF0B6,
        AQUA,
        "Aquastream XT",
        "aquastream-xt",
        Family::AquaComputer(Aqua::AquastreamXt),
    ),
    read(
        AQUA_ID,
        0xF003,
        AQUA,
        "MPS",
        "mps",
        Family::AquaComputer(Aqua::Mps),
    ),
    read(
        NZXT,
        0x170E,
        "NZXT",
        "Kraken X",
        "kraken-x",
        Family::KrakenX,
    ),
    read(
        NZXT,
        0x2007,
        "NZXT",
        "Kraken X3",
        "kraken-x3",
        Family::KrakenV3 { fans: false },
    ),
    read(
        NZXT,
        0x2014,
        "NZXT",
        "Kraken X3",
        "kraken-x3",
        Family::KrakenV3 { fans: false },
    ),
    read(
        NZXT,
        0x3008,
        "NZXT",
        "Kraken Z3",
        "kraken-z3",
        Family::KrakenV3 { fans: true },
    ),
    read(
        NZXT,
        0x300C,
        "NZXT",
        "Kraken 2023 Elite",
        "kraken-2023-elite",
        Family::KrakenV3 { fans: true },
    ),
    read(
        NZXT,
        0x300E,
        "NZXT",
        "Kraken 2023",
        "kraken-2023",
        Family::KrakenV3 { fans: true },
    ),
    read(
        NZXT,
        0x3012,
        "NZXT",
        "Kraken Elite v2",
        "kraken-elite-v2",
        Family::KrakenV3 { fans: true },
    ),
    named(NZXT, 0x1711, "NZXT", "GRID+ V3", "grid-plus-v3"),
    read(
        arctic::VENDOR_ID,
        arctic::PRODUCT_ID,
        "Arctic",
        "Fan Controller",
        "arctic-fan-controller",
        Family::Arctic,
    ),
    read(
        msi::VENDOR_ID,
        0x6A04,
        "MSI",
        "CoreLiquid S280",
        "coreliquid-s280",
        Family::CoreLiquid { s360: false },
    ),
    read(
        msi::VENDOR_ID,
        0x6A05,
        "MSI",
        "CoreLiquid S360",
        "coreliquid-s360",
        Family::CoreLiquid { s360: true },
    ),
    read(
        msi::MEG_VENDOR_ID,
        0x6A05,
        "MSI",
        "CoreLiquid S360 MEG",
        "coreliquid-s360-meg",
        Family::CoreLiquid { s360: false },
    ),
    read(
        msi::VENDOR_ID,
        0x6A11,
        "MSI",
        "CoreLiquid X360",
        "coreliquid-x360",
        Family::CoreLiquid { s360: false },
    ),
    read(
        msi::VENDOR_ID,
        0x6A10,
        "MSI",
        "CoreLiquid X240",
        "coreliquid-x240",
        Family::CoreLiquid { s360: false },
    ),
    read(
        msi::VENDOR_ID,
        0x6A15,
        "MSI",
        "CoreLiquid D360",
        "coreliquid-d360",
        Family::CoreLiquid { s360: false },
    ),
    read(
        msi::VENDOR_ID,
        0x6A16,
        "MSI",
        "CoreLiquid D240",
        "coreliquid-d240",
        Family::CoreLiquid { s360: false },
    ),
    read(
        razer::VENDOR_ID,
        razer::PRODUCT_ID,
        "Razer",
        "PWM PC Fan Controller",
        "razer-pwm-fan-controller",
        Family::Razer,
    ),
    hub(0x1001, "P7-H1 #1", "p7-h1-1"),
    hub(0x1002, "P7-H1 #2", "p7-h1-2"),
    hub(0x1003, "P7-H1 #3", "p7-h1-3"),
    hub(0x1004, "P7-H1 #4", "p7-h1-4"),
    hub(0x1005, "P7-H1 #5", "p7-h1-5"),
    hub(0x1006, "P7-H1 #6", "p7-h1-6"),
    hub(0x1007, "P7-H1 #7", "p7-h1-7"),
    hub(0x1008, "P7-H1 #8", "p7-h1-8"),
    read(
        CORSAIR,
        0x1C03,
        "Corsair",
        "HX550i",
        "hx550i",
        Family::CorsairPsu,
    ),
    read(
        CORSAIR,
        0x1C04,
        "Corsair",
        "HX650i",
        "hx650i",
        Family::CorsairPsu,
    ),
    read(
        CORSAIR,
        0x1C05,
        "Corsair",
        "HX750i",
        "hx750i",
        Family::CorsairPsu,
    ),
    read(
        CORSAIR,
        0x1C06,
        "Corsair",
        "HX850i",
        "hx850i",
        Family::CorsairPsu,
    ),
    read(
        CORSAIR,
        0x1C07,
        "Corsair",
        "HX1000i",
        "hx1000i",
        Family::CorsairPsu,
    ),
    read(
        CORSAIR,
        0x1C1E,
        "Corsair",
        "HX1000i",
        "hx1000i",
        Family::CorsairPsu,
    ),
    read(
        CORSAIR,
        0x1C08,
        "Corsair",
        "HX1200i",
        "hx1200i",
        Family::CorsairPsu,
    ),
    read(
        CORSAIR,
        0x1C1F,
        "Corsair",
        "HX1500i",
        "hx1500i",
        Family::CorsairPsu,
    ),
    read(
        CORSAIR,
        0x1C09,
        "Corsair",
        "RM550i",
        "rm550i",
        Family::CorsairPsu,
    ),
    read(
        CORSAIR,
        0x1C0A,
        "Corsair",
        "RM650i",
        "rm650i",
        Family::CorsairPsu,
    ),
    read(
        CORSAIR,
        0x1C0B,
        "Corsair",
        "RM750i",
        "rm750i",
        Family::CorsairPsu,
    ),
    read(
        CORSAIR,
        0x1C0C,
        "Corsair",
        "RM850i",
        "rm850i",
        Family::CorsairPsu,
    ),
    read(
        CORSAIR,
        0x1C0D,
        "Corsair",
        "RM1000i",
        "rm1000i",
        Family::CorsairPsu,
    ),
    named(CORSAIR, 0x1C11, "Corsair", "AX1600i", "ax1600i"),
    read(
        msi_psu::VENDOR_ID,
        msi_psu::PRODUCT_ID,
        "MSI",
        "MEG Ai1300P",
        "meg-ai1300p",
        Family::MsiPsu,
    ),
];

/// Every vendor the template knows, in the order the report lists them.
pub const VENDORS: &[(u16, &str)] = &[
    (AQUA_ID, AQUA),
    (NZXT, "NZXT"),
    (arctic::VENDOR_ID, "Arctic"),
    (msi::VENDOR_ID, "MSI"),
    (msi::MEG_VENDOR_ID, "MSI"),
    (razer::VENDOR_ID, "Razer"),
    (aerocool::VENDOR_ID, "AeroCool"),
    (CORSAIR, "Corsair"),
];

/// The model of a device, where HardwareCockpit knows it.
pub fn model(vendor_id: u16, product_id: u16) -> Option<&'static Model> {
    MODELS
        .iter()
        .find(|model| model.vendor_id == vendor_id && model.product_id == product_id)
}

/// One device found: its model, and the interface it is reached through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// What it is.
    pub model: &'static Model,
    /// The interface its readings come on.
    pub device: DeviceInfo,
    /// Its number among the devices of its slug, from nought: the `<n>` of
    /// `hid/<slug>/<n>`.
    pub number: usize,
}

impl Found {
    /// The prefix of its sensors' identifiers, `hid/<slug>/<n>`.
    pub fn prefix(&self) -> String {
        format!("hid/{}/{}", self.model.slug, self.number)
    }
}

/// The devices among `interfaces` that HardwareCockpit knows, one per physical
/// device, numbered per slug.
///
/// One physical device presents several interfaces, and only one carries its
/// readings - the Aquaero a keyboard, a system control and the one that
/// counts (ADR-0015). An interface the template names is taken; otherwise
/// one on a vendor defined usage page, the lowest numbered first, and only
/// failing that the lowest numbered of all. Devices are told apart by their
/// serial number: two identical devices without one are found as one.
///
/// Numbered by slug, in the order of their serial numbers and paths, so that
/// a device keeps its number for as long as the same devices are attached.
pub fn found(interfaces: &[DeviceInfo]) -> Vec<Found> {
    let mut groups: Vec<(&'static Model, Vec<&DeviceInfo>)> = Vec::new();
    for interface in interfaces {
        let Some(model) = model(interface.vendor_id, interface.product_id) else {
            continue;
        };
        match groups.iter_mut().find(|(known, members)| {
            std::ptr::eq(*known, model)
                && members.first().map(|first| &first.serial) == Some(&interface.serial)
        }) {
            Some((_, members)) => members.push(interface),
            None => groups.push((model, vec![interface])),
        }
    }
    let mut chosen: Vec<(&'static Model, DeviceInfo)> = groups
        .into_iter()
        .filter_map(|(model, members)| {
            let pick = match model.interface {
                Some(number) => members
                    .iter()
                    .find(|member| member.interface == number)
                    .copied(),
                None => members
                    .iter()
                    .filter(|member| member.is_vendor_defined())
                    .min_by_key(|member| member.interface)
                    .or_else(|| members.iter().min_by_key(|member| member.interface))
                    .copied(),
            }?;
            Some((model, pick.clone()))
        })
        .collect();
    chosen.sort_by(|(a, first), (b, second)| {
        (a.slug, &first.serial, &first.path).cmp(&(b.slug, &second.serial, &second.path))
    });
    let mut numbered = Vec::with_capacity(chosen.len());
    for (model, device) in chosen {
        let number = numbered
            .iter()
            .filter(|found: &&Found| found.model.slug == model.slug)
            .count();
        numbered.push(Found {
            model,
            device,
            number,
        });
    }
    numbered
}

/// What a reader needs of a device: [`crate::hid::Device`] on a machine, a
/// made-up device in a test.
pub trait Link {
    /// Waits up to `timeout` for the next input report; `Ok(0)` when none
    /// came.
    ///
    /// # Errors
    ///
    /// Whatever the link reports when reading fails - [`HwError::Access`] for
    /// a [`crate::hid::Device`].
    fn receive(&self, buffer: &mut [u8], timeout: Duration) -> Result<usize, HwError>;
    /// Sends a question as an output report.
    ///
    /// # Errors
    ///
    /// Whatever the link reports when the report cannot be sent -
    /// [`HwError::Access`] for a [`crate::hid::Device`].
    fn ask(&self, query: &Query) -> Result<(), HwError>;
    /// Sends a question as a feature report.
    ///
    /// # Errors
    ///
    /// Whatever the link reports when the report cannot be sent -
    /// [`HwError::Access`] for a [`crate::hid::Device`].
    fn ask_by_feature(&self, query: &Query) -> Result<(), HwError>;
    /// Reads a feature report, `buffer[0]` naming it.
    ///
    /// # Errors
    ///
    /// Whatever the link reports when the report cannot be read -
    /// [`HwError::Access`] for a [`crate::hid::Device`].
    fn feature(&self, buffer: &mut [u8]) -> Result<usize, HwError>;
    /// Sends a command as an output report: a write ([`writing`]).
    ///
    /// The default refuses - a link that is only read writes nothing, and a
    /// made-up device in a test that is not about writing says so rather
    /// than swallowing a command.
    ///
    /// # Errors
    ///
    /// [`HwError::NotPermitted`] unless the link writes; a link that does
    /// reports what it reports when the report cannot be sent -
    /// [`HwError::Access`] for a [`crate::hid::Device`].
    fn send(&self, command: &Command) -> Result<(), HwError> {
        let _ = command;
        Err(HwError::NotPermitted("this link writes nothing".to_owned()))
    }
}

impl<T: Link + ?Sized> Link for Box<T> {
    fn receive(&self, buffer: &mut [u8], timeout: Duration) -> Result<usize, HwError> {
        (**self).receive(buffer, timeout)
    }

    fn ask(&self, query: &Query) -> Result<(), HwError> {
        (**self).ask(query)
    }

    fn ask_by_feature(&self, query: &Query) -> Result<(), HwError> {
        (**self).ask_by_feature(query)
    }

    fn feature(&self, buffer: &mut [u8]) -> Result<usize, HwError> {
        (**self).feature(buffer)
    }

    fn send(&self, command: &Command) -> Result<(), HwError> {
        (**self).send(command)
    }
}

impl Link for crate::hid::Device {
    fn receive(&self, buffer: &mut [u8], timeout: Duration) -> Result<usize, HwError> {
        self.read_report(buffer, timeout)
    }

    fn ask(&self, query: &Query) -> Result<(), HwError> {
        crate::hid::Device::ask(self, query)
    }

    fn ask_by_feature(&self, query: &Query) -> Result<(), HwError> {
        crate::hid::Device::ask_by_feature(self, query)
    }

    fn feature(&self, buffer: &mut [u8]) -> Result<usize, HwError> {
        crate::hid::Device::feature(self, buffer)
    }

    fn send(&self, command: &Command) -> Result<(), HwError> {
        crate::hid::Device::send(self, command)
    }
}

/// The largest report any family reads, its id included.
pub(crate) const BUFFER_LENGTH: usize = 1025;

/// How many queued reports are looked at before the newest is taken.
pub(crate) const MOST_QUEUED: usize = 64;

/// How long the first read waits for a pushed report when none has queued.
/// Long enough for a device that pushes once a second. Later reads do not
/// wait: the last report stands in until a newer one comes, so a pass is
/// never held up by a device's rhythm.
pub(crate) const PUSH_WAIT: Duration = Duration::from_millis(1200);

/// How long a pushed report's values stand in for a newer one.
const STALE_AFTER: Duration = Duration::from_secs(5);

/// How long an answer is waited for: HardwareCockpit's choice. The template waits
/// up to five seconds for a cooler (`KrakenV3.cs`, line 73), which would
/// hold a power supply's fifteen questions for over a minute where it does
/// not answer.
pub(crate) const ANSWER_WAIT: Duration = Duration::from_millis(500);

/// How many questions in a row may go unanswered before a power supply's
/// read gives up for this pass.
const UNANSWERED_IN_A_ROW: usize = 2;

/// How long the template waits between a question and its answer, for the
/// devices that need it: 10 ms for the MSI coolers
/// (`MsiCoreLiquidController.cs`, line 421), 5 ms for the Razer controller
/// (`RazerFanController.cs`, line 19).
pub(crate) const MSI_PAUSE: Duration = Duration::from_millis(10);
const RAZER_PAUSE: Duration = Duration::from_millis(5);

/// How long the Razer controller may stay busy (`RazerFanController.cs`,
/// line 20) and how long its lock is waited for (line 284).
const RAZER_BUSY: Duration = Duration::from_millis(500);
const RAZER_LOCK: Duration = Duration::from_millis(250);

/// How long the MSI coolers' lock is waited for
/// (`MsiCoreLiquidController.cs`, line 18).
pub(crate) const MSI_LOCK: Duration = Duration::from_millis(500);

/// One device, opened and read.
pub struct Reader<L> {
    link: L,
    family: Family,
    sensors: Vec<Sensor>,
    buffer: Vec<u8>,
    scratch: Vec<Option<f32>>,
    /// The last values a pushed report gave, and when.
    last: Option<(Instant, Vec<Option<f32>>)>,
    /// The last report that decoded, as the template counts it.
    decoded: Vec<u8>,
}

impl<L> std::fmt::Debug for Reader<L> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Reader")
            .field("family", &self.family)
            .finish_non_exhaustive()
    }
}

impl<L: Link> Reader<L> {
    /// A reader for a device of this family, over this link.
    pub fn new(link: L, family: Family) -> Self {
        let sensors = family.sensors();
        Self {
            link,
            family,
            scratch: vec![None; sensors.len()],
            sensors,
            buffer: vec![0; BUFFER_LENGTH],
            last: None,
            decoded: Vec::new(),
        }
    }

    /// Its sensors, in the order [`Self::read`] fills them.
    pub fn sensors(&self) -> &[Sensor] {
        &self.sensors
    }

    /// The family it reads.
    pub fn family(&self) -> Family {
        self.family
    }

    /// The last report that decoded, its id first - for the diagnostic
    /// report, which shows what the device said beside what it was read
    /// as. Empty for a family read value by value.
    pub fn report(&self) -> &[u8] {
        &self.decoded
    }

    /// Reads every sensor into `out`, in the order of [`Self::sensors`]. A
    /// value the device did not give this time is `None`.
    ///
    /// # Errors
    ///
    /// The device could not be reached at all - unplugged, or held by
    /// another program.
    pub fn read(&mut self, out: &mut [Option<f32>]) -> Result<(), HwError> {
        out.fill(None);
        match self.family.way() {
            Way::Pushed => self.pushed(out),
            Way::Asked => self.asked(out),
            Way::Feature => self.feature(out),
            Way::Exchanges => self.exchanges(out),
            Way::PerChannel => self.per_channel(out),
        }
    }

    /// Waits up to `timeout` for a report and leaves it in the buffer as the
    /// template counts it; the length, or nought.
    fn receive(&mut self, timeout: Duration) -> Result<usize, HwError> {
        if self.family.unnumbered() {
            let Some((id, rest)) = self.buffer.split_first_mut() else {
                return Ok(0);
            };
            *id = 0;
            let length = self.link.receive(rest, timeout)?;
            Ok(if length == 0 { 0 } else { length + 1 })
        } else {
            self.link.receive(&mut self.buffer, timeout)
        }
    }

    /// Decodes what [`Self::receive`] left into the scratch values.
    fn decode_received(&mut self, length: usize) -> Result<(), ReportError> {
        let report = self.buffer.get(..length).unwrap_or_default();
        self.family.decode(report, &mut self.scratch)?;
        self.decoded.clear();
        self.decoded.extend_from_slice(report);
        Ok(())
    }

    /// The newest of the reports that queued since the last look; at the
    /// first look, waiting for one where none did.
    fn pushed(&mut self, out: &mut [Option<f32>]) -> Result<(), HwError> {
        let mut fresh = false;
        for _ in 0..MOST_QUEUED {
            let length = self.receive(Duration::ZERO)?;
            if length == 0 {
                break;
            }
            fresh |= self.decode_received(length).is_ok();
        }
        if !fresh && self.last.is_none() {
            let deadline = Instant::now() + PUSH_WAIT;
            while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                let length = self.receive(left)?;
                if length == 0 {
                    break;
                }
                if self.decode_received(length).is_ok() {
                    fresh = true;
                    break;
                }
            }
        }
        if fresh {
            self.last = Some((Instant::now(), self.scratch.clone()));
        }
        if let Some((at, values)) = &self.last
            && at.elapsed() < STALE_AFTER
        {
            copy_into(out, values);
        }
        Ok(())
    }

    /// Drops whatever queued since the last look: an answer is to be read
    /// after its question.
    fn drain(&mut self) -> Result<(), HwError> {
        for _ in 0..MOST_QUEUED {
            if self.receive(Duration::ZERO)? == 0 {
                break;
            }
        }
        Ok(())
    }

    /// Waits for the report that answers, by `answers`; its length, or
    /// `None` when none came in time.
    fn answer(&mut self, answers: impl Fn(&[u8]) -> bool) -> Result<Option<usize>, HwError> {
        let deadline = Instant::now() + ANSWER_WAIT;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let length = self.receive(left)?;
            if length == 0 {
                return Ok(None);
            }
            if answers(self.buffer.get(..length).unwrap_or_default()) {
                return Ok(Some(length));
            }
        }
        Ok(None)
    }

    fn asked(&mut self, out: &mut [Option<f32>]) -> Result<(), HwError> {
        let (query, answers): (Query, fn(&[u8]) -> bool) = match self.family {
            Family::KrakenV3 { .. } => (nzxt::status_request(), nzxt::is_status_reply),
            Family::CoreLiquid { .. } => (msi::status_request(), msi::is_status),
            _ => (msi_psu::values_request(), msi_psu::answers),
        };
        // The MSI coolers' exchange is held under their lock, where somebody
        // made it ([`guard`]).
        let _turn = match self.family {
            Family::CoreLiquid { .. } => guard::take(guard::USB_SENSORS, MSI_LOCK)?,
            _ => None,
        };
        self.drain()?;
        self.link.ask(&query)?;
        if matches!(self.family, Family::CoreLiquid { .. }) {
            std::thread::sleep(MSI_PAUSE);
        }
        if let Some(length) = self.answer(answers)?
            && self.decode_received(length).is_ok()
        {
            copy_into(out, &self.scratch);
        }
        Ok(())
    }

    fn feature(&mut self, out: &mut [Option<f32>]) -> Result<(), HwError> {
        let Family::AquaComputer(device) = self.family else {
            return Ok(());
        };
        let Some(id) = device.feature() else {
            return Ok(());
        };
        // The buffer is sized for the longest report of every family; one
        // too short reads nothing rather than panicking.
        let Some(report) = self.buffer.get_mut(..aquacomputer::devices::FEATURE_LENGTH) else {
            return Ok(());
        };
        report.fill(0);
        if let Some(first) = report.first_mut() {
            *first = id;
        }
        let length = self.link.feature(report)?;
        if self.decode_received(length).is_ok() {
            copy_into(out, &self.scratch);
        }
        Ok(())
    }

    /// One question and its answer, matched by its echo.
    fn exchange(&mut self, query: &Query) -> Result<Option<usize>, HwError> {
        let length = query.bytes().get(1).copied().unwrap_or_default();
        let command = query.bytes().get(2).copied().unwrap_or_default();
        self.drain()?;
        self.link.ask(query)?;
        self.answer(|reply| corsair_psu::answers(reply, length, command))
    }

    fn exchanges(&mut self, out: &mut [Option<f32>]) -> Result<(), HwError> {
        let mut unanswered = 0;
        for (slot, asked) in out.iter_mut().zip(corsair_psu::asks()) {
            if unanswered >= UNANSWERED_IN_A_ROW {
                break;
            }
            if let Some(rail) = asked.rail
                && self.exchange(&corsair_psu::select_rail(rail))?.is_none()
            {
                unanswered += 1;
                continue;
            }
            match self.exchange(&corsair_psu::command(asked.command))? {
                Some(length) => {
                    unanswered = 0;
                    let reply = self.buffer.get(..length).unwrap_or_default();
                    *slot = corsair_psu::decode(reply, asked.command).ok();
                }
                None => unanswered += 1,
            }
        }
        Ok(())
    }

    fn per_channel(&mut self, out: &mut [Option<f32>]) -> Result<(), HwError> {
        let _turn = guard::take(guard::RAZER, RAZER_LOCK)?;
        for (channel, slot) in out.iter_mut().enumerate().take(razer::CHANNELS) {
            self.link.ask_by_feature(&razer::speed_request(channel))?;
            std::thread::sleep(RAZER_PAUSE);
            let since = Instant::now();
            // The buffer is sized for the longest report of every family; one
            // too short asks nothing rather than panicking.
            while let Some(packet) = self.buffer.get_mut(..razer::PACKET_LENGTH) {
                packet.fill(0);
                let length = self.link.feature(packet)?;
                let packet = self.buffer.get(..length).unwrap_or_default();
                if razer::status_of(packet) != Some(razer::STATUS_BUSY) {
                    *slot = razer::decode_speed(packet).ok();
                    break;
                }
                if since.elapsed() >= RAZER_BUSY {
                    break;
                }
                std::thread::sleep(RAZER_PAUSE);
            }
        }
        Ok(())
    }
}

/// What a device's own arithmetic says of its reading (ADR-0043's
/// self-check, the Aquaero's proof in ADR-0015).
///
/// Every channel with a voltage, a current and a power - `volt/x`,
/// `current/x` and `power/x` - and a current worth measuring must have
/// P = U · I. `Some(true)` where every such channel agrees, `Some(false)`
/// where one does not - the map is wrong -, `None` where no channel draws
/// current and the identity says nothing.
///
/// The tolerance is the rounding of the three fields - hundredths of a volt,
/// thousandths of an ampere, hundredths of a watt - with room to spare.
pub fn self_check(sensors: &[Sensor], values: &[Option<f32>]) -> Option<bool> {
    let value = |key: String| {
        sensors
            .iter()
            .position(|sensor| sensor.key == key)
            .and_then(|index| values.get(index).copied().flatten())
    };
    let mut verdict = None;
    for sensor in sensors {
        let Some(channel) = sensor.key.strip_prefix("power/") else {
            continue;
        };
        let (Some(volts), Some(amps), Some(watts)) = (
            value(format!("volt/{channel}")),
            value(format!("current/{channel}")),
            value(format!("power/{channel}")),
        ) else {
            continue;
        };
        if amps < 0.01 {
            continue;
        }
        let agrees = (volts * amps - watts).abs() <= 0.05 + 0.03 * watts.abs();
        verdict = Some(verdict.unwrap_or(true) && agrees);
    }
    verdict
}

/// Copies decoded values into the caller's slots, as many as both have.
///
/// `copy_from_slice` panics where the two lengths differ, and the caller's
/// slice is the caller's to size; a panic here is a panic in the service's
/// sampler (AGENTS.md, rule 5).
fn copy_into(out: &mut [Option<f32>], values: &[Option<f32>]) {
    for (slot, value) in out.iter_mut().zip(values) {
        *slot = *value;
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;

    use super::*;

    /// Slots of another length than the values are filled as far as
    /// both go, not a panic in the sampler.
    #[test]
    fn values_are_copied_as_far_as_both_go() {
        let mut short = [None; 2];
        copy_into(&mut short, &[Some(1.0), Some(2.0), Some(3.0)]);
        assert_eq!(short, [Some(1.0), Some(2.0)]);

        let mut long = [Some(9.0); 3];
        copy_into(&mut long, &[None]);
        assert_eq!(long, [None, Some(9.0), Some(9.0)]);
    }

    #[test]
    fn every_model_is_known_once_and_reads_by_a_slug_of_its_own() {
        for (index, model) in MODELS.iter().enumerate() {
            assert!(
                MODELS[index + 1..]
                    .iter()
                    .all(|other| (other.vendor_id, other.product_id)
                        != (model.vendor_id, model.product_id)),
                "{:04X}:{:04X} twice",
                model.vendor_id,
                model.product_id
            );
            assert!(
                model
                    .slug
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "{}",
                model.slug
            );
            assert!(
                VENDORS.iter().any(|(vendor, _)| *vendor == model.vendor_id),
                "{} has its vendor listed",
                model.slug
            );
        }
    }

    #[test]
    fn the_product_table_is_the_template_s() {
        // A sample of each group, against the template's own lines.
        let id = |vendor, product| model(vendor, product).map(|model| model.slug);
        assert_eq!(id(0x0C70, 0xF00E), Some("d5-next"));
        assert_eq!(id(0x0C70, 0xF011), Some("octo"));
        assert_eq!(id(0x0C70, 0xF0B6), Some("aquastream-xt"));
        assert_eq!(id(0x1E71, 0x170E), Some("kraken-x"));
        assert_eq!(id(0x1E71, 0x2014), Some("kraken-x3"));
        assert_eq!(id(0x1E71, 0x3012), Some("kraken-elite-v2"));
        assert_eq!(id(0x3904, 0xF001), Some("arctic-fan-controller"));
        assert_eq!(id(0x0DB0, 0x6A05), Some("coreliquid-s360"));
        assert_eq!(id(0x1462, 0x6A05), Some("coreliquid-s360-meg"));
        assert_eq!(id(0x1532, 0x0F3C), Some("razer-pwm-fan-controller"));
        assert_eq!(id(0x2E97, 0x1003), Some("p7-h1-3"));
        assert_eq!(id(0x1B1C, 0x1C1F), Some("hx1500i"));
        assert_eq!(id(0x1B1C, 0x1C0D), Some("rm1000i"));
        assert_eq!(id(0x0DB0, 0x56D4), Some("meg-ai1300p"));
        // Not the template's: an Aqua Computer device it does not know, an
        // AeroCool hub number nine.
        assert_eq!(id(0x0C70, 0xF0FF), None);
        assert_eq!(id(0x2E97, 0x1009), None);
    }

    #[test]
    fn the_devices_named_and_not_read_are_the_grid_and_the_ax1600i() {
        let named: Vec<&str> = MODELS
            .iter()
            .filter(|model| model.family.is_none())
            .map(|model| model.slug)
            .collect();
        assert_eq!(named, vec!["grid-plus-v3", "ax1600i"]);
    }

    #[test]
    fn only_the_aquaero_the_octo_and_the_quadro_check_themselves() {
        let checking: Vec<&str> = MODELS
            .iter()
            .filter(|model| model.family.is_some_and(Family::checks_itself))
            .map(|model| model.slug)
            .collect();
        assert_eq!(checking, vec!["aquaero", "octo", "quadro"]);
    }

    fn interface(product_id: u16, interface: i32, usage_page: u16, serial: &str) -> DeviceInfo {
        DeviceInfo {
            vendor_id: aquacomputer::VENDOR_ID,
            product_id,
            product: None,
            serial: Some(serial.to_owned()),
            path: format!("{product_id:04X}-{serial}-{interface}"),
            interface,
            usage_page,
            usage: 1,
        }
    }

    #[test]
    fn of_an_aquaero_s_three_interfaces_the_vendor_defined_one_is_taken() {
        let found = found(&[
            interface(0xF001, 0, 0x0001, "A"),
            interface(0xF001, 1, 0x000C, "A"),
            interface(0xF001, 2, 0xFF00, "A"),
        ]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].device.interface, 2);
        assert_eq!(found[0].prefix(), "hid/aquaero/0");
    }

    #[test]
    fn two_devices_of_a_kind_are_numbered_by_serial() {
        let found = found(&[
            interface(0xF011, 0, 0xFF00, "B"),
            interface(0xF011, 0, 0xFF00, "A"),
            interface(0xF00D, 0, 0xFF00, "C"),
            // Unknown to the template: left out.
            interface(0xF0FF, 0, 0xFF00, "D"),
        ]);
        let prefixes: Vec<(String, Option<String>)> = found
            .iter()
            .map(|found| (found.prefix(), found.device.serial.clone()))
            .collect();
        assert_eq!(
            prefixes,
            vec![
                ("hid/octo/0".to_owned(), Some("A".to_owned())),
                ("hid/octo/1".to_owned(), Some("B".to_owned())),
                ("hid/quadro/0".to_owned(), Some("C".to_owned())),
            ]
        );
    }

    #[test]
    fn an_aerocool_hub_is_read_on_the_interface_the_template_names() {
        let mut first = interface(0x1002, 0, 0xFF00, "H");
        first.vendor_id = aerocool::VENDOR_ID;
        let mut second = first.clone();
        second.interface = 2;
        second.usage_page = 0x0001;
        let found = found(&[first, second]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].device.interface, 2);
        assert_eq!(found[0].prefix(), "hid/p7-h1-2/0");
    }

    /// A made-up device: reports it has queued or will answer, questions it
    /// was sent.
    #[derive(Default)]
    struct Fake {
        queued: RefCell<VecDeque<Vec<u8>>>,
        answers: RefCell<VecDeque<Vec<u8>>>,
        asked: RefCell<Vec<Vec<u8>>>,
        features: RefCell<VecDeque<Vec<u8>>>,
    }

    impl Link for Fake {
        fn receive(&self, buffer: &mut [u8], _timeout: Duration) -> Result<usize, HwError> {
            let Some(report) = self.queued.borrow_mut().pop_front() else {
                return Ok(0);
            };
            buffer[..report.len()].copy_from_slice(&report);
            Ok(report.len())
        }

        fn ask(&self, query: &Query) -> Result<(), HwError> {
            self.asked.borrow_mut().push(query.bytes().to_vec());
            if let Some(answer) = self.answers.borrow_mut().pop_front() {
                self.queued.borrow_mut().push_back(answer);
            }
            Ok(())
        }

        fn ask_by_feature(&self, query: &Query) -> Result<(), HwError> {
            self.asked.borrow_mut().push(query.bytes().to_vec());
            Ok(())
        }

        fn feature(&self, buffer: &mut [u8]) -> Result<usize, HwError> {
            let Some(report) = self.features.borrow_mut().pop_front() else {
                return Ok(0);
            };
            buffer[..report.len()].copy_from_slice(&report);
            Ok(report.len())
        }
    }

    fn arctic_report(rpm: u16) -> Vec<u8> {
        let mut report = vec![0u8; 32];
        report[0] = arctic::REPORT_ID;
        report[1] = 40;
        report[11..13].copy_from_slice(&rpm.to_le_bytes());
        report
    }

    #[test]
    fn of_the_queued_reports_the_newest_is_read() {
        let fake = Fake::default();
        fake.queued.borrow_mut().extend([
            arctic_report(900),
            arctic_report(950),
            // Not a report this decoder reads: passed over.
            vec![0x02; 32],
            arctic_report(1000),
        ]);
        let mut reader = Reader::new(fake, Family::Arctic);
        let mut values = vec![None; reader.sensors().len()];
        reader.read(&mut values).expect("reads");
        assert_eq!(values[0], Some(1000.0));
        assert_eq!(values[10], Some(40.0), "pwm/0");
        assert!(reader.link.asked.borrow().is_empty(), "nothing is sent");
    }

    #[test]
    fn a_pushed_report_stands_in_until_it_is_stale() {
        let fake = Fake::default();
        fake.queued.borrow_mut().push_back(arctic_report(900));
        let mut reader = Reader::new(fake, Family::Arctic);
        let mut values = vec![None; reader.sensors().len()];
        reader.read(&mut values).expect("reads");
        // Nothing new: the last report's values, for now.
        reader.read(&mut values).expect("reads");
        assert_eq!(values[0], Some(900.0));
        // Long past: nothing.
        let long_ago = Instant::now()
            .checked_sub(STALE_AFTER + Duration::from_secs(1))
            .expect("the machine has been up for a few seconds");
        reader.last = reader.last.take().map(|(_, values)| (long_ago, values));
        reader.read(&mut values).expect("reads");
        assert_eq!(values[0], None);
    }

    #[test]
    fn an_unnumbered_report_gets_its_nought_back() {
        // The transport drops the id of nought; the decoder counts with it.
        let fake = Fake::default();
        let mut report = vec![0u8; 15];
        report[1..3].copy_from_slice(&1234u16.to_be_bytes());
        fake.queued.borrow_mut().push_back(report);
        let mut reader = Reader::new(fake, Family::AeroCool);
        let mut values = vec![None; reader.sensors().len()];
        reader.read(&mut values).expect("reads");
        assert_eq!(values[0], Some(1234.0));
    }

    #[test]
    fn a_kraken_is_asked_its_status_and_nothing_else() {
        let fake = Fake::default();
        let mut reply = vec![0u8; 64];
        reply[..2].copy_from_slice(&[0x75, 0x01]);
        reply[15] = 30;
        fake.answers.borrow_mut().push_back(reply);
        // A stale report from before the question is dropped, not read.
        let mut stale = vec![0u8; 64];
        stale[..2].copy_from_slice(&[0x75, 0x01]);
        stale[15] = 99;
        fake.queued.borrow_mut().push_back(stale);
        let mut reader = Reader::new(fake, Family::KrakenV3 { fans: true });
        let mut values = vec![None; reader.sensors().len()];
        reader.read(&mut values).expect("reads");
        assert_eq!(values[0], Some(30.0));
        let asked = reader.link.asked.borrow();
        assert_eq!(asked.len(), 1);
        assert_eq!(&asked[0][..2], &[0x74, 0x01]);
    }

    #[test]
    fn a_device_that_does_not_answer_has_no_values() {
        let mut reader = Reader::new(Fake::default(), Family::CoreLiquid { s360: false });
        let mut values = vec![Some(1.0); reader.sensors().len()];
        reader.read(&mut values).expect("reads");
        assert!(values.iter().all(Option::is_none));
    }

    /// A power supply's reply as the transport hands it over: the id of
    /// nought dropped, the echo first.
    fn reply(length: u8, command: u8, value: u16) -> Vec<u8> {
        let mut reply = vec![0u8; 64];
        reply[0] = length;
        reply[1] = command;
        reply[2..4].copy_from_slice(&value.to_le_bytes());
        reply
    }

    #[test]
    fn a_power_supply_selects_each_rail_before_asking_for_it() {
        let fake = Fake::default();
        for asked in corsair_psu::asks() {
            if let Some(rail) = asked.rail {
                fake.answers
                    .borrow_mut()
                    .push_back(reply(2, 0x00, u16::from(rail)));
            }
            fake.answers
                .borrow_mut()
                .push_back(reply(3, asked.command, u16::from(asked.command)));
        }
        let mut reader = Reader::new(fake, Family::CorsairPsu);
        let mut values = vec![None; reader.sensors().len()];
        reader.read(&mut values).expect("reads");
        // Every value answered with its command as a LINEAR11 mantissa, in
        // the order of the sensors.
        let expected: Vec<Option<f32>> = corsair_psu::asks()
            .map(|asked| Some(corsair_psu::linear11(u16::from(asked.command))))
            .collect();
        assert_eq!(values, expected);
        let asked = reader.link.asked.borrow();
        let first_rail = asked
            .iter()
            .position(|query| query[2] == 0x00)
            .expect("a rail selected");
        assert_eq!(asked[first_rail][3], 0, "the 12 V rail first");
        assert_eq!(asked[first_rail + 1][2], 0x8B, "its voltage after it");
        assert!(asked.iter().all(|query| query[1] != 0xFE), "no INIT");
    }

    #[test]
    fn a_power_supply_that_does_not_answer_is_given_up_on_quickly() {
        let mut reader = Reader::new(Fake::default(), Family::CorsairPsu);
        let mut values = vec![None; reader.sensors().len()];
        reader.read(&mut values).expect("reads");
        assert!(values.iter().all(Option::is_none));
        assert_eq!(
            reader.link.asked.borrow().len(),
            UNANSWERED_IN_A_ROW,
            "two questions, then the pass ends"
        );
    }

    #[test]
    fn the_razer_controller_is_asked_each_channel_s_speed() {
        let fake = Fake::default();
        for channel in 0..razer::CHANNELS {
            let mut busy = vec![0u8; razer::PACKET_LENGTH];
            busy[1] = razer::STATUS_BUSY;
            let mut done = vec![0u8; razer::PACKET_LENGTH];
            done[1] = 0x02;
            let rpm = 1000 + u16::try_from(channel).expect("small");
            done[13..15].copy_from_slice(&rpm.to_be_bytes());
            fake.features.borrow_mut().extend([busy, done]);
        }
        let mut reader = Reader::new(fake, Family::Razer);
        let mut values = vec![None; reader.sensors().len()];
        reader.read(&mut values).expect("reads");
        assert_eq!(values[0], Some(1000.0));
        assert_eq!(values[7], Some(1007.0));
        let asked = reader.link.asked.borrow();
        assert_eq!(asked.len(), razer::CHANNELS);
        assert!(
            asked.iter().all(|query| query[8] == 0x81),
            "speed requests only"
        );
    }

    #[test]
    fn a_feature_report_is_named_and_read() {
        let fake = Fake::default();
        let mut report = vec![0u8; 64];
        report[0] = 0x02;
        report[45..47].copy_from_slice(&2500u16.to_le_bytes());
        fake.features.borrow_mut().push_back(report);
        let mut reader = Reader::new(
            fake,
            Family::AquaComputer(aquacomputer::devices::Device::Mps),
        );
        let mut values = vec![None; reader.sensors().len()];
        reader.read(&mut values).expect("reads");
        assert_eq!(values[0], Some(25.0), "temp/liquid");
        assert!(reader.link.asked.borrow().is_empty(), "nothing is sent");
    }

    #[test]
    fn a_channel_that_draws_nothing_proves_nothing() {
        let sensors = [
            Sensor {
                key: "volt/0",
                name: "Fan 1",
                quantity: Quantity::Voltage,
            },
            Sensor {
                key: "current/0",
                name: "Fan 1",
                quantity: Quantity::Current,
            },
            Sensor {
                key: "power/0",
                name: "Fan 1",
                quantity: Quantity::Power,
            },
        ];
        assert_eq!(
            self_check(&sensors, &[Some(12.0), Some(0.0), Some(0.0)]),
            None
        );
        assert_eq!(
            self_check(&sensors, &[Some(12.0), Some(0.2), Some(2.4)]),
            Some(true)
        );
        assert_eq!(
            self_check(&sensors, &[Some(12.0), Some(0.2), Some(1.2)]),
            Some(false)
        );
    }
}
