// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Ported from LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>),
// LibreHardwareMonitorLib/Hardware/Controller/: Arctic/ArcticFanController.cs
// and Arctic/README.MD, MSI/MsiCoreLiquidController.cs and MSI/MsiFan.cs,
// Nzxt/KrakenV2.cs.
// Copyright (C) LibreHardwareMonitor and Contributors.
// Copyright (C) Florian K. (Blacktempel)
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.

//! The three USB families that are written (ADR-0182): what each offers, what
//! it held before the first write, and the commands that set a duty or put back
//! what it held.
//!
//! Nothing here keeps state or decides when to write: that is the service's,
//! with ADR-0173's safeguards per device. What lives here is the protocol -
//! which bytes are a duty, which bytes are the original state, and what plays
//! that state back - so that every write the service can make is one of
//! these, tested against reports built from the template's lines.
//!
//! # How each family hands back (ADR-0182, "How each writer hands back")
//!
//! - **The Arctic controller** runs nothing by itself; the ten duties its
//!   report carries are its whole state ([`crate::controller::arctic`]). An
//!   output's duty is saved before the first write and sent again on
//!   hand-back - not the template's fixed 30 %. A duty found below
//!   [`ARCTIC_HAND_BACK_FLOOR`] is sent back as the floor instead
//!   (ADR-0254): nothing regulates the channel once it is handed back. The
//!   saved state keeps the duty as found; only what is sent is held to the
//!   floor ([`Held::handed_back`]).
//! - **An MSI cooler** regulates its fans itself, by a configuration it is
//!   asked for ([`crate::controller::msi::Configuration`]). A fan's sixteen
//!   bytes are saved before the first write and sent again on hand-back -
//!   not the template's mode "Bios" whatever ran before.
//! - **The Kraken X42 to X72** takes a duty for five seconds and falls back
//!   to its own control unless it is sent again (`KrakenV2.cs`, line 160).
//!   Nothing is saved but which channel it was; handing back is to stop
//!   sending ([`Wanted::Back`] builds no command). That the cooler then runs
//!   by itself rests on the template's comment alone.
//!
//! # A pump never below its floor
//!
//! An output that is a pump by the device's word - the Kraken's pump, the
//! MSI S360's - is never sent less than [`PUMP_FLOOR`] (ADR-0019, ADR-0079).
//! On the other MSI models the template does not say which of the five
//! channels the pump is on ("May need other mapping for different devices",
//! `MsiCoreLiquidController.cs`, line 77), so every one of them is held as a
//! pump would be.

use std::time::{Duration, Instant};

use crate::HwError;
use crate::controller::nzxt::KrakenXChannel;
use crate::controller::{
    ANSWER_WAIT, BUFFER_LENGTH, Link, MOST_QUEUED, MSI_LOCK, MSI_PAUSE, arctic, guard, msi, nzxt,
};
use crate::hid::{Command, DeviceInfo, Query};

/// The lowest duty a pump is sent: ADR-0079's floor for a pump without a
/// minimum of its own, which is also the lowest the Kraken X42 to X72's pump
/// takes (`KrakenV2.cs`, line 72).
pub const PUMP_FLOOR: u8 = 60;

const _: () = assert!(PUMP_FLOOR == nzxt::KRAKEN_X_PUMP_LOWEST);

/// The lowest duty an Arctic channel is handed back at, in percent
/// (ADR-0254): a duty found below it is sent back as this, one found at it
/// or above exactly as found.
///
/// A deliberate exception to "every saved byte comes back" (AGENTS.md,
/// rule 1; ADR-0182). The controller has no automatic of its own: a channel
/// handed back holds the duty it is sent, whatever the temperature, until
/// the controller next loses its power - and the duty found may be nought,
/// as after a wake that found the controller reset. 50 % turns nearly every
/// fan, above the 40 % the alarms take as the start of a fan nobody
/// calibrated (`UNCALIBRATED_START` in `crates/hwcockpitd/src/alarms.rs`),
/// without the noise of full speed.
///
/// Only what a hand-back sends is held to it: the saved state keeps the duty
/// as found ([`Held`]). The MSI coolers and the Kraken X give their fans to
/// their own control on hand-back and are not held to it.
pub const ARCTIC_HAND_BACK_FLOOR: u8 = 50;

/// One of the three families that are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
    /// The Arctic fan controller.
    Arctic,
    /// An MSI CoreLiquid cooler; the S360 names its fans and its pump.
    CoreLiquid {
        /// Whether it is the S360 (`MsiCoreLiquidController.cs`, line 71).
        s360: bool,
    },
    /// The Kraken X42, X52, X62 or X72.
    KrakenX,
}

/// Where an output is on its device, as the protocol counts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    /// An Arctic channel, nought to nine.
    Arctic(usize),
    /// An MSI fan, nought to four, in the template's order.
    CoreLiquid(usize),
    /// A Kraken X channel.
    KrakenX(KrakenXChannel),
}

impl Channel {
    /// The channel as one byte, for the saved state: the Arctic's and the
    /// MSI's number, the Kraken's code.
    pub fn code(self) -> u8 {
        match self {
            Self::Arctic(number) | Self::CoreLiquid(number) => {
                u8::try_from(number).unwrap_or(u8::MAX)
            }
            Self::KrakenX(channel) => channel.code(),
        }
    }
}

/// One output a written family offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Output {
    /// The identifier segment after the device's prefix: `control/0`.
    pub key: &'static str,
    /// Its name, as the template names the fan.
    pub name: &'static str,
    /// The key of the speed sensor that measures it: `fan/0`.
    pub tachometer: &'static str,
    /// Whether it is held as a pump: one by the device's word, or one of
    /// the channels of an MSI model whose pump the template does not name
    /// (the module's head).
    pub pump: bool,
    /// Where it is on the device.
    pub channel: Channel,
}

impl Output {
    /// The lowest duty it is sent: [`PUMP_FLOOR`] for a pump, nought
    /// otherwise.
    pub fn floor(&self) -> u8 {
        if self.pump { PUMP_FLOOR } else { 0 }
    }
}

const fn output(
    key: &'static str,
    name: &'static str,
    tachometer: &'static str,
    pump: bool,
    channel: Channel,
) -> Output {
    Output {
        key,
        name,
        tachometer,
        pump,
        channel,
    }
}

/// The Arctic's ten channels (`ArcticFanController.cs`, lines 47-58).
const ARCTIC: &[Output] = &[
    output("control/0", "Fan 1", "fan/0", false, Channel::Arctic(0)),
    output("control/1", "Fan 2", "fan/1", false, Channel::Arctic(1)),
    output("control/2", "Fan 3", "fan/2", false, Channel::Arctic(2)),
    output("control/3", "Fan 4", "fan/3", false, Channel::Arctic(3)),
    output("control/4", "Fan 5", "fan/4", false, Channel::Arctic(4)),
    output("control/5", "Fan 6", "fan/5", false, Channel::Arctic(5)),
    output("control/6", "Fan 7", "fan/6", false, Channel::Arctic(6)),
    output("control/7", "Fan 8", "fan/7", false, Channel::Arctic(7)),
    output("control/8", "Fan 9", "fan/8", false, Channel::Arctic(8)),
    output("control/9", "Fan 10", "fan/9", false, Channel::Arctic(9)),
];

/// The S360's radiator fan, its pump's fan and its pump: the three fans the
/// template gives a control (`MsiCoreLiquidController.cs`, lines 71-76 and
/// 132-137).
const S360: &[Output] = &[
    output(
        "control/0",
        "Radiator Fan",
        "fan/0",
        false,
        Channel::CoreLiquid(0),
    ),
    output(
        "control/3",
        "Pump Fan",
        "fan/3",
        false,
        Channel::CoreLiquid(3),
    ),
    output("control/4", "Pump", "fan/4", true, Channel::CoreLiquid(4)),
];

/// Every other model's five fans, by number (lines 77-84) - each held as a
/// pump, since nothing says which one is.
const CORELIQUID: &[Output] = &[
    output("control/0", "Fan 1", "fan/0", true, Channel::CoreLiquid(0)),
    output("control/1", "Fan 2", "fan/1", true, Channel::CoreLiquid(1)),
    output("control/2", "Fan 3", "fan/2", true, Channel::CoreLiquid(2)),
    output("control/3", "Fan 4", "fan/3", true, Channel::CoreLiquid(3)),
    output("control/4", "Fan 5", "fan/4", true, Channel::CoreLiquid(4)),
];

/// The Kraken X's pump and fans (`KrakenV2.cs`, lines 70-97).
const KRAKEN_X: &[Output] = &[
    output(
        "control/pump",
        "Pump",
        "fan/pump",
        true,
        Channel::KrakenX(KrakenXChannel::Pump),
    ),
    output(
        "control/0",
        "Fans",
        "fan/0",
        false,
        Channel::KrakenX(KrakenXChannel::Fans),
    ),
];

impl Written {
    /// Its outputs, in the order they are offered.
    pub fn outputs(self) -> &'static [Output] {
        match self {
            Self::Arctic => ARCTIC,
            Self::CoreLiquid { s360: true } => S360,
            Self::CoreLiquid { s360: false } => CORELIQUID,
            Self::KrakenX => KRAKEN_X,
        }
    }

    /// The output under this key, `control/0`.
    pub fn output(self, key: &str) -> Option<Output> {
        self.outputs()
            .iter()
            .find(|output| output.key == key)
            .copied()
    }

    /// The output on this channel, by its code ([`Channel::code`]).
    pub fn output_on(self, code: u8) -> Option<Output> {
        self.outputs()
            .iter()
            .find(|output| output.channel.code() == code)
            .copied()
    }

    /// The name of the saved state's shape (the service's `OriginalState`).
    pub fn kind(self) -> &'static str {
        match self {
            Self::Arctic => "hid-arctic-v1",
            Self::CoreLiquid { .. } => "hid-msi-cooler-v1",
            Self::KrakenX => "hid-kraken-x-v1",
        }
    }

    /// Whether a duty it holds runs out unless it is sent again: the Kraken
    /// X's, after five seconds (`KrakenV2.cs`, line 160).
    pub fn lapses(self) -> bool {
        matches!(self, Self::KrakenX)
    }
}

/// What one output held before the first write, as found: what a hand-back
/// puts back - an Arctic channel's duty at [`ARCTIC_HAND_BACK_FLOOR`] at
/// least ([`Held::handed_back`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// An Arctic channel's duty, in percent.
    Arctic(u8),
    /// An MSI fan's sixteen bytes of configuration.
    CoreLiquid(msi::FanConfiguration),
    /// A Kraken X channel: nothing - it falls back by itself.
    KrakenX,
}

impl Held {
    /// What a hand-back puts on the device for it, and what the device
    /// should hold once the hand-back went through: what it held - an Arctic
    /// channel's duty at [`ARCTIC_HAND_BACK_FLOOR`] at least (ADR-0254). An
    /// MSI fan's configuration and the Kraken X's nothing are what they
    /// were.
    #[must_use]
    pub fn handed_back(self) -> Self {
        match self {
            Self::Arctic(duty) => Self::Arctic(duty.max(ARCTIC_HAND_BACK_FLOOR)),
            held @ (Self::CoreLiquid(_) | Self::KrakenX) => held,
        }
    }

    /// The bytes the service keeps of it, in order.
    pub fn bytes(&self) -> Vec<u8> {
        match self {
            Self::Arctic(duty) => vec![*duty],
            Self::CoreLiquid(fan) => fan.duty.iter().chain(&fan.temperature).copied().collect(),
            Self::KrakenX => Vec::new(),
        }
    }

    /// What [`Held::bytes`] gave, read back for a family; `None` for bytes
    /// that are not its shape.
    pub fn from_bytes(written: Written, bytes: &[u8]) -> Option<Self> {
        match written {
            Written::Arctic => match bytes {
                [duty] => Some(Self::Arctic(*duty)),
                _ => None,
            },
            Written::CoreLiquid { .. } => {
                if bytes.len() != 2 * msi::HALF {
                    return None;
                }
                let mut fan = msi::FanConfiguration {
                    duty: [0; msi::HALF],
                    temperature: [0; msi::HALF],
                };
                fan.duty.copy_from_slice(bytes.get(..msi::HALF)?);
                fan.temperature.copy_from_slice(bytes.get(msi::HALF..)?);
                Some(Self::CoreLiquid(fan))
            }
            Written::KrakenX => bytes.is_empty().then_some(Self::KrakenX),
        }
    }
}

/// What a device holds now, as read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Now {
    /// The Arctic's ten duties.
    Arctic([u8; arctic::CHANNEL_COUNT]),
    /// An MSI cooler's configuration.
    CoreLiquid(msi::Configuration),
    /// A Kraken X: nothing that can be read back; its report carries speeds
    /// and no duty (`KrakenV2.cs`, lines 152-154).
    KrakenX,
}

impl Now {
    /// What one output holds in it; `None` for an output of another family.
    pub fn held(&self, output: &Output) -> Option<Held> {
        match (self, output.channel) {
            (Self::Arctic(duties), Channel::Arctic(number)) => {
                duties.get(number).copied().map(Held::Arctic)
            }
            (Self::CoreLiquid(configuration), Channel::CoreLiquid(fan)) => {
                configuration.fan(fan).map(Held::CoreLiquid)
            }
            (Self::KrakenX, Channel::KrakenX(_)) => Some(Held::KrakenX),
            _ => None,
        }
    }

    /// Sets one output in it to `wanted`, as the command would; a duty held
    /// to the output's floor, an Arctic channel handed back to
    /// [`ARCTIC_HAND_BACK_FLOOR`].
    fn set(&mut self, output: &Output, wanted: Wanted) {
        match (self, output.channel, wanted) {
            (Self::Arctic(duties), Channel::Arctic(number), Wanted::Duty(duty)) => {
                if let Some(slot) = duties.get_mut(number) {
                    *slot = duty.clamp(output.floor(), 100);
                }
            }
            (
                Self::Arctic(duties),
                Channel::Arctic(number),
                Wanted::Back(held @ Held::Arctic(_)),
            ) => {
                // Half at least, whatever was found (ADR-0254): every
                // hand-back's command is built here.
                if let (Some(slot), Held::Arctic(duty)) =
                    (duties.get_mut(number), held.handed_back())
                {
                    *slot = duty;
                }
            }
            (Self::CoreLiquid(configuration), Channel::CoreLiquid(fan), Wanted::Duty(duty)) => {
                configuration.fixed(fan, duty.clamp(output.floor(), 100));
            }
            (
                Self::CoreLiquid(configuration),
                Channel::CoreLiquid(fan),
                Wanted::Back(Held::CoreLiquid(held)),
            ) => configuration.set(fan, held),
            _ => {}
        }
    }
}

/// What one output is to hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    /// This duty, in percent - a pump's never below its floor.
    Duty(u8),
    /// What it held before the first write: a hand-back, which sends
    /// [`Held::handed_back`].
    Back(Held),
}

/// The commands that set `wanted` on a device that holds `base`, every
/// other output as `base` has it; nothing where nothing is wanted.
///
/// - The Arctic: one command with all ten duties, a channel handed back at
///   [`ARCTIC_HAND_BACK_FLOOR`] at least.
/// - An MSI cooler: its whole configuration, the duty half and the
///   temperature half, as the template sends it.
/// - The Kraken X: a command per channel given a duty; a channel handed back
///   is sent nothing.
pub fn commands(base: &Now, wanted: &[(Output, Wanted)]) -> Vec<Command> {
    if wanted.is_empty() {
        return Vec::new();
    }
    match base {
        Now::Arctic(_) | Now::CoreLiquid(_) => {
            let mut next = *base;
            for (output, want) in wanted {
                next.set(output, *want);
            }
            match next {
                Now::Arctic(duties) => vec![arctic::duties(duties)],
                Now::CoreLiquid(configuration) => configuration.commands().to_vec(),
                Now::KrakenX => Vec::new(),
            }
        }
        Now::KrakenX => wanted
            .iter()
            .filter_map(|(output, want)| match (output.channel, want) {
                (Channel::KrakenX(channel), Wanted::Duty(duty)) => Some(nzxt::kraken_x_duty(
                    channel,
                    (*duty).clamp(output.floor(), 100),
                )),
                _ => None,
            })
            .collect(),
    }
}

/// What `base` becomes once `wanted` is set: what the device should hold
/// after [`commands`], for a read-back to compare with.
pub fn after(base: &Now, wanted: &[(Output, Wanted)]) -> Now {
    let mut next = *base;
    for (output, want) in wanted {
        next.set(output, *want);
    }
    next
}

/// Reads what a device holds now.
///
/// - The Arctic: the newest of its pushed reports; where none has queued,
///   one is waited for up to `wait` (it pushes about once a second,
///   `README.MD`).
/// - An MSI cooler: its configuration, asked for under its lock where
///   somebody made it (`guard`).
/// - The Kraken X: nothing to read; what queued is dropped.
///
/// `Ok(None)` where the device said nothing in time.
///
/// # Errors
///
/// The device could not be reached, or its lock was held past its time.
pub fn read_now<L: Link + ?Sized>(
    written: Written,
    link: &L,
    wait: Duration,
) -> Result<Option<Now>, HwError> {
    let mut buffer = vec![0u8; BUFFER_LENGTH];
    match written {
        Written::Arctic => {
            let mut newest = None;
            for _ in 0..MOST_QUEUED {
                let length = link.receive(&mut buffer, Duration::ZERO)?;
                if length == 0 {
                    break;
                }
                newest = arctic::duties_of(buffer.get(..length).unwrap_or_default()).or(newest);
            }
            let deadline = Instant::now() + wait;
            while newest.is_none() {
                let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                    break;
                };
                let length = link.receive(&mut buffer, left)?;
                if length == 0 {
                    break;
                }
                newest = arctic::duties_of(buffer.get(..length).unwrap_or_default());
            }
            Ok(newest.map(Now::Arctic))
        }
        Written::CoreLiquid { .. } => {
            let _turn = guard::take(guard::USB_SENSORS, MSI_LOCK)?;
            let Some(duty) = exchange(
                link,
                &msi::duty_configuration_request(),
                msi::answers_duty_configuration,
                &mut buffer,
            )?
            else {
                return Ok(None);
            };
            let Some(temperature) = exchange(
                link,
                &msi::temperature_configuration_request(),
                msi::answers_temperature_configuration,
                &mut buffer,
            )?
            else {
                return Ok(None);
            };
            Ok(msi::Configuration::of(&duty, &temperature).map(Now::CoreLiquid))
        }
        Written::KrakenX => {
            for _ in 0..MOST_QUEUED {
                if link.receive(&mut buffer, Duration::ZERO)? == 0 {
                    break;
                }
            }
            Ok(Some(Now::KrakenX))
        }
    }
}

/// Sends commands to a device, an MSI cooler's under its lock where
/// somebody made it, as the template sends them (`MsiCoreLiquidController.cs`,
/// lines 440-465).
///
/// # Errors
///
/// A command could not be sent; the ones after it are not.
pub fn send<L: Link + ?Sized>(
    written: Written,
    link: &L,
    commands: &[Command],
) -> Result<(), HwError> {
    let _turn = match written {
        Written::CoreLiquid { .. } => guard::take(guard::USB_SENSORS, MSI_LOCK)?,
        Written::Arctic | Written::KrakenX => None,
    };
    for command in commands {
        link.send(command)?;
    }
    Ok(())
}

/// One question and the report that answers it, by `answers`: what queued
/// before the question is dropped first; `None` where no answer came in
/// time. The template waits 10 ms between the two (line 421).
fn exchange<L: Link + ?Sized>(
    link: &L,
    query: &Query,
    answers: fn(&[u8]) -> bool,
    buffer: &mut [u8],
) -> Result<Option<Vec<u8>>, HwError> {
    for _ in 0..MOST_QUEUED {
        if link.receive(buffer, Duration::ZERO)? == 0 {
            break;
        }
    }
    link.ask(query)?;
    std::thread::sleep(MSI_PAUSE);
    let deadline = Instant::now() + ANSWER_WAIT;
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        let length = link.receive(buffer, left)?;
        if length == 0 {
            return Ok(None);
        }
        let report = buffer.get(..length).unwrap_or_default();
        if answers(report) {
            return Ok(Some(report.to_vec()));
        }
    }
    Ok(None)
}

/// Which device a saved state belongs to: its vendor, its product, and a
/// fingerprint of its serial number.
///
/// The places `hid/<slug>/<n>` are numbered among the devices attached now
/// and are not kept across a restart with two alike; the serial number is
/// what tells them apart (`crate::hid::DeviceInfo::serial`). Kept as a
/// fingerprint rather than the number itself, so that the state file names
/// no serial number. Two alike without one share the fingerprint, as they
/// share a place (`crate::controller::found`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Identity {
    /// USB vendor identifier.
    pub vendor_id: u16,
    /// USB product identifier.
    pub product_id: u16,
    /// The 64-bit FNV-1a hash of the serial number's bytes; of nothing where
    /// the device reports none.
    pub serial: u64,
}

impl Identity {
    /// The identity of a device found.
    pub fn of(device: &DeviceInfo) -> Self {
        Self {
            vendor_id: device.vendor_id,
            product_id: device.product_id,
            serial: fingerprint(device.serial.as_deref().unwrap_or_default()),
        }
    }

    /// The identity as a word, `1E71:170E:<sixteen hex digits>`, for the
    /// registry of proofs.
    pub fn word(&self) -> String {
        format!(
            "{:04X}:{:04X}:{:016X}",
            self.vendor_id, self.product_id, self.serial
        )
    }
}

/// FNV-1a, 64 bits: a fingerprint that is the same on every build, with no
/// dependency for it.
fn fingerprint(text: &str) -> u64 {
    const OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01B3;
    text.bytes().fold(OFFSET, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(PRIME)
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;

    use super::*;

    /// What a made-up device of a written family does: it holds a state,
    /// takes the commands the template shows, and answers or pushes as the
    /// template reads it - the fixture of ADR-0173, built from the
    /// template's lines rather than dumped from a device.
    #[derive(Debug)]
    struct Device {
        family: Written,
        /// The Arctic's duties.
        duties: RefCell<[u8; arctic::CHANNEL_COUNT]>,
        /// The MSI cooler's two halves, as answers carry them.
        configuration: RefCell<(Vec<u8>, Vec<u8>)>,
        /// The Kraken X: what each channel was last sent, and when.
        kraken: RefCell<Vec<(u8, u8, Instant)>>,
        queued: RefCell<VecDeque<Vec<u8>>>,
        sent: RefCell<Vec<Vec<u8>>>,
    }

    impl Device {
        fn new(family: Written) -> Self {
            let mut duty = vec![0u8; msi::REPORT_LENGTH];
            duty[0] = 0xD0;
            duty[1] = 0x32;
            let mut temperature = vec![0u8; msi::REPORT_LENGTH];
            temperature[0] = 0xD0;
            temperature[1] = 0x33;
            for (fan, number) in (0..msi::FANS).zip(0u8..) {
                let at = 2 + 8 * fan;
                // Mode "Smart" (5), its own curve.
                duty[at] = 5;
                temperature[at] = 1;
                for point in 1u8..8 {
                    duty[at + usize::from(point)] = 25 + 5 * number + point;
                    temperature[at + usize::from(point)] = 25 + 8 * point;
                }
            }
            Self {
                family,
                duties: RefCell::new([30, 35, 40, 45, 50, 55, 60, 65, 70, 75]),
                configuration: RefCell::new((duty, temperature)),
                kraken: RefCell::new(Vec::new()),
                queued: RefCell::new(VecDeque::new()),
                sent: RefCell::new(Vec::new()),
            }
        }

        /// The Arctic's report, pushed.
        fn push(&self) {
            let mut report = vec![0u8; 32];
            report[0] = 0x01;
            report[1..11].copy_from_slice(&*self.duties.borrow());
            self.queued.borrow_mut().push_back(report);
        }

        /// What the device holds, in bytes a test compares.
        fn state(&self) -> Vec<u8> {
            match self.family {
                Written::Arctic => self.duties.borrow().to_vec(),
                Written::CoreLiquid { .. } => {
                    let (duty, temperature) = &*self.configuration.borrow();
                    duty[2..42]
                        .iter()
                        .chain(&temperature[2..42])
                        .copied()
                        .collect()
                }
                Written::KrakenX => Vec::new(),
            }
        }

        /// The Kraken X channels that still run at a duty sent, `lapse`
        /// after which they fall back - the template's five seconds.
        fn kraken_driven(&self, now: Instant, lapse: Duration) -> Vec<u8> {
            self.kraken
                .borrow()
                .iter()
                .filter(|(_, _, when)| now.duration_since(*when) < lapse)
                .map(|(channel, _, _)| *channel)
                .collect()
        }
    }

    impl Link for Device {
        fn receive(&self, buffer: &mut [u8], _timeout: Duration) -> Result<usize, HwError> {
            let Some(report) = self.queued.borrow_mut().pop_front() else {
                return Ok(0);
            };
            buffer[..report.len()].copy_from_slice(&report);
            Ok(report.len())
        }

        fn ask(&self, query: &Query) -> Result<(), HwError> {
            let (duty, temperature) = self.configuration.borrow().clone();
            match query.bytes().get(1) {
                Some(0x32) => self.queued.borrow_mut().push_back(duty),
                Some(0x33) => self.queued.borrow_mut().push_back(temperature),
                _ => {}
            }
            Ok(())
        }

        fn ask_by_feature(&self, _query: &Query) -> Result<(), HwError> {
            Ok(())
        }

        fn feature(&self, _buffer: &mut [u8]) -> Result<usize, HwError> {
            Ok(0)
        }

        fn send(&self, command: &Command) -> Result<(), HwError> {
            let bytes = command.bytes().to_vec();
            match (self.family, bytes.as_slice()) {
                (Written::Arctic, [0x01, rest @ ..]) => {
                    self.duties.borrow_mut().copy_from_slice(&rest[..10]);
                }
                (Written::CoreLiquid { .. }, [0xD0, 0x40, ..]) => {
                    self.configuration.borrow_mut().0[2..42].copy_from_slice(&bytes[2..42]);
                }
                (Written::CoreLiquid { .. }, [0xD0, 0x41, ..]) => {
                    self.configuration.borrow_mut().1[2..42].copy_from_slice(&bytes[2..42]);
                }
                (Written::KrakenX, [0x02, 0x4D, channel, 0x00, duty]) => {
                    let mut kraken = self.kraken.borrow_mut();
                    kraken.retain(|(known, _, _)| known != channel);
                    kraken.push((*channel, *duty, Instant::now()));
                }
                _ => panic!("a command the template does not show: {bytes:02X?}"),
            }
            self.sent.borrow_mut().push(bytes);
            Ok(())
        }
    }

    /// Takes every output over, writes a duty to each, hands each back, and
    /// gives what the device held before and after, and what was saved of
    /// each output.
    fn take_over_write_hand_back(device: &Device) -> (Vec<u8>, Vec<u8>, Vec<(Output, Held)>) {
        let family = device.family;
        let before = device.state();
        if family == Written::Arctic {
            device.push();
        }
        let found = read_now(family, device, Duration::ZERO)
            .expect("reads")
            .expect("answers");
        // Saved before the first write, per output (AGENTS.md, rule 1).
        let held: Vec<(Output, Held)> = family
            .outputs()
            .iter()
            .map(|output| (*output, found.held(output).expect("its family")))
            .collect();

        let wanted: Vec<(Output, Wanted)> = held
            .iter()
            .map(|(output, _)| (*output, Wanted::Duty(80)))
            .collect();
        send(family, device, &commands(&found, &wanted)).expect("sent");
        if family != Written::KrakenX {
            assert_ne!(device.state(), before, "the write changed something");
        }

        if family == Written::Arctic {
            device.push();
        }
        let now = read_now(family, device, Duration::ZERO)
            .expect("reads")
            .expect("answers");
        let back: Vec<(Output, Wanted)> = held
            .iter()
            .map(|(output, held)| (*output, Wanted::Back(*held)))
            .collect();
        send(family, device, &commands(&now, &back)).expect("sent");
        (before, device.state(), held)
    }

    /// S1 for the Arctic: every duty back where it was, not 30 % - one found
    /// below [`ARCTIC_HAND_BACK_FLOOR`] at the floor (ADR-0254) -, and what
    /// was saved of each channel is its duty as found.
    #[test]
    fn the_arctic_hands_back_the_ten_duties_it_had_at_half_at_least() {
        let device = Device::new(Written::Arctic);
        *device.duties.borrow_mut() = [0, 20, 49, 50, 51, 60, 75, 90, 100, 30];
        let (before, after, held) = take_over_write_hand_back(&device);
        assert_eq!(after, vec![50, 50, 50, 50, 51, 60, 75, 90, 100, 50]);
        let saved: Vec<u8> = held.iter().flat_map(|(_, held)| held.bytes()).collect();
        assert_eq!(saved, before, "saved as found, the floor not in it");
        let sent = device.sent.borrow();
        assert_eq!(sent.len(), 2, "one write, one hand-back");
        assert_eq!(&sent[0][1..11], &[80; 10]);
        assert_eq!(&sent[1][1..11], &after[..]);
    }

    /// ADR-0254 for one channel: the floor is the handed-back channel's
    /// alone - the others are carried as they stand, below half or not -, a
    /// duty found at half or above comes back exactly, and what a hand-back
    /// should leave is what its command sends.
    #[test]
    fn an_arctic_channel_found_below_half_is_handed_back_at_half() {
        let found = Now::Arctic([0, 20, 40, 45, 50, 55, 60, 65, 70, 75]);
        let first = Written::Arctic.output("control/0").expect("a channel");
        let sixth = Written::Arctic.output("control/5").expect("a channel");
        for (output, held, back) in [(first, 0, 50), (sixth, 55, 55)] {
            assert_eq!(found.held(&output), Some(Held::Arctic(held)));
            let wanted = [(output, Wanted::Back(Held::Arctic(held)))];
            let sent = commands(&found, &wanted);
            assert_eq!(sent.len(), 1);
            let mut expected = [0, 20, 40, 45, 50, 55, 60, 65, 70, 75];
            if let Channel::Arctic(number) = output.channel {
                expected[number] = back;
            }
            assert_eq!(&sent[0].bytes()[1..11], &expected, "{}", output.key);
            assert_eq!(
                after(&found, &wanted).held(&output),
                Some(Held::Arctic(held).handed_back()),
                "{}",
                output.key
            );
            assert_eq!(Held::Arctic(held).handed_back(), Held::Arctic(back));
        }
        for (held, back) in [(0, 50), (49, 50), (50, 50), (51, 51), (100, 100)] {
            assert_eq!(Held::Arctic(held).handed_back(), Held::Arctic(back));
        }
    }

    /// ADR-0254's floor is the Arctic's alone: an MSI fan whose
    /// configuration runs below half and the Kraken X are handed back as
    /// they were, though every USB output carries `no_firmware_automatic`.
    #[test]
    fn the_hand_back_floor_is_the_arctic_s_alone() {
        let device = Device::new(Written::CoreLiquid { s360: false });
        let found = read_now(device.family, &device, Duration::ZERO)
            .expect("reads")
            .expect("answers");
        let output = Written::CoreLiquid { s360: false }
            .output("control/0")
            .expect("a fan");
        let slow = msi::FanConfiguration {
            duty: [5, 0, 10, 20, 30, 40, 45, 49],
            temperature: [1, 20, 30, 40, 50, 60, 70, 80],
        };
        let held = Held::CoreLiquid(slow);
        assert_eq!(held.handed_back(), held);
        let back = after(&found, &[(output, Wanted::Back(held))]);
        assert_eq!(back.held(&output), Some(held), "byte for byte");
        let Now::CoreLiquid(configuration) = back else {
            panic!("an MSI cooler");
        };
        let sent = commands(&found, &[(output, Wanted::Back(held))]);
        assert_eq!(sent, configuration.commands().to_vec());

        assert_eq!(Held::KrakenX.handed_back(), Held::KrakenX);
        let fans = Written::KrakenX.output("control/0").expect("the fans");
        assert!(
            commands(&Now::KrakenX, &[(fans, Wanted::Back(Held::KrakenX))]).is_empty(),
            "still nothing sent"
        );
    }

    /// S1 for the MSI coolers: every fan's configuration back, byte for
    /// byte - not the mode "Bios", and no duty below half raised to it
    /// (ADR-0254 is the Arctic's).
    #[test]
    fn an_msi_cooler_hands_back_the_configuration_it_had() {
        for s360 in [true, false] {
            let device = Device::new(Written::CoreLiquid { s360 });
            let (before, after, _) = take_over_write_hand_back(&device);
            assert_eq!(after, before, "s360: {s360}");
            assert!(
                device
                    .sent
                    .borrow()
                    .iter()
                    .all(|command| command[1] == 0x40 || command[1] == 0x41),
                "only the two configuration commands"
            );
        }
    }

    /// S1 for the Kraken X: the hand-back sends nothing, and the cooler is
    /// back on its own once its last duty lapsed - on the word of the
    /// template's comment (`KrakenV2.cs`, line 160).
    #[test]
    fn a_kraken_x_handed_back_is_sent_nothing_and_falls_back() {
        let device = Device::new(Written::KrakenX);
        let (_, _, _) = take_over_write_hand_back(&device);
        let sent = device.sent.borrow();
        assert_eq!(
            *sent,
            vec![
                vec![0x02, 0x4D, 0x40, 0x00, 80],
                vec![0x02, 0x4D, 0x00, 0x00, 80]
            ],
            "the duties, and nothing for the hand-back"
        );
        drop(sent);
        let lapse = Duration::from_secs(5);
        let later = Instant::now() + lapse;
        assert_eq!(device.kraken_driven(later, lapse), [] as [u8; 0]);
    }

    #[test]
    fn a_pump_is_never_sent_less_than_its_floor() {
        // The Kraken's pump, the S360's pump, and every fan of an MSI model
        // whose pump nothing names.
        let kraken = Written::KrakenX.output("control/pump").expect("a pump");
        let sent = commands(&Now::KrakenX, &[(kraken, Wanted::Duty(10))]);
        assert_eq!(sent[0].bytes()[4], PUMP_FLOOR);

        let device = Device::new(Written::CoreLiquid { s360: true });
        let found = read_now(device.family, &device, Duration::ZERO)
            .expect("reads")
            .expect("answers");
        let pump = Written::CoreLiquid { s360: true }
            .output("control/4")
            .expect("the S360's pump");
        let fan = Written::CoreLiquid { s360: true }
            .output("control/0")
            .expect("its radiator fan");
        let next = after(&found, &[(pump, Wanted::Duty(0)), (fan, Wanted::Duty(0))]);
        let Now::CoreLiquid(configuration) = next else {
            panic!("an MSI cooler");
        };
        assert_eq!(configuration.fan(4).expect("a fan").duty[1], PUMP_FLOOR);
        assert_eq!(configuration.fan(0).expect("a fan").duty[1], 0);
        assert!(
            Written::CoreLiquid { s360: false }
                .outputs()
                .iter()
                .all(|output| output.pump && output.floor() == PUMP_FLOOR)
        );
        assert!(Written::Arctic.outputs().iter().all(|output| !output.pump));
    }

    #[test]
    fn an_arctic_write_for_one_channel_keeps_the_others_as_they_are() {
        let found = Now::Arctic([30, 35, 40, 45, 50, 55, 60, 65, 70, 75]);
        let third = Written::Arctic.output("control/2").expect("a channel");
        let sent = commands(&found, &[(third, Wanted::Duty(90))]);
        assert_eq!(sent.len(), 1);
        assert_eq!(
            &sent[0].bytes()[1..11],
            &[30, 35, 90, 45, 50, 55, 60, 65, 70, 75]
        );
        assert!(
            commands(&found, &[]).is_empty(),
            "nothing wanted, nothing sent"
        );
    }

    #[test]
    fn what_is_held_reads_back_from_its_bytes() {
        for family in [
            Written::Arctic,
            Written::CoreLiquid { s360: true },
            Written::KrakenX,
        ] {
            let device = Device::new(family);
            if family == Written::Arctic {
                device.push();
            }
            let found = read_now(family, &device, Duration::ZERO)
                .expect("reads")
                .expect("answers");
            for output in family.outputs() {
                let held = found.held(output).expect("its family");
                assert_eq!(Held::from_bytes(family, &held.bytes()), Some(held));
                assert_eq!(family.output_on(output.channel.code()), Some(*output));
            }
        }
        assert_eq!(Held::from_bytes(Written::Arctic, &[1, 2]), None);
        assert_eq!(Held::from_bytes(Written::KrakenX, &[1]), None);
        assert_eq!(
            Held::from_bytes(Written::CoreLiquid { s360: false }, &[0; 15]),
            None
        );
    }

    #[test]
    fn an_arctic_that_pushes_nothing_holds_nothing_known() {
        let device = Device::new(Written::Arctic);
        assert_eq!(
            read_now(Written::Arctic, &device, Duration::ZERO).expect("reads"),
            None
        );
    }

    #[test]
    fn the_kinds_are_one_per_family() {
        assert_eq!(Written::Arctic.kind(), "hid-arctic-v1");
        assert_eq!(
            Written::CoreLiquid { s360: true }.kind(),
            "hid-msi-cooler-v1"
        );
        assert_eq!(Written::KrakenX.kind(), "hid-kraken-x-v1");
        assert!(Written::KrakenX.lapses());
        assert!(!Written::Arctic.lapses());
    }

    #[test]
    fn an_identity_fingerprints_the_serial_and_keeps_the_model() {
        let device = |serial: Option<&str>| DeviceInfo {
            vendor_id: 0x1E71,
            product_id: 0x170E,
            product: None,
            serial: serial.map(str::to_owned),
            path: String::new(),
            interface: 0,
            usage_page: 0xFF00,
            usage: 1,
        };
        let one = Identity::of(&device(Some("A1")));
        assert_eq!(one, Identity::of(&device(Some("A1"))));
        assert_ne!(one, Identity::of(&device(Some("A2"))));
        // The published FNV-1a value of the empty input.
        assert_eq!(Identity::of(&device(None)).serial, 0xCBF2_9CE4_8422_2325);
        // The serial number itself is not in it: the model, and sixteen hex
        // digits of fingerprint.
        let word = one.word();
        let parts: Vec<&str> = word.split(':').collect();
        assert_eq!(parts[..2], ["1E71", "170E"]);
        assert_eq!(parts[2].len(), 16);
        assert_eq!(parts[2], format!("{:016X}", fingerprint("A1")));
    }
}
