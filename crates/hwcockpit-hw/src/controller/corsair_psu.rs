// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Ported from LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>),
// LibreHardwareMonitorLib/Hardware/Psu/Corsair/: CorsairPsu.cs and
// UsbApi.cs.
// Copyright (C) 2020 Wilken Gottwalt <wilken.gottwalt@posteo.net>
// Copyright (C) LibreHardwareMonitor and Contributors.

//! Corsair's HXi and RMi power supplies (ADR-0182), read; nothing is written.
//!
//! The supply answers requests of three bytes - length, command, argument -
//! with an echo of the first two and the value after them (`UsbApi.cs`,
//! lines 126-172). Reports carry no id; the id of nought leads each one.
//! What a rail command answers depends on the rail selected before it,
//! command `0x00` (lines 174-194): the selection picks what is answered, as
//! a bank register does on a chip, and sets nothing of the supply's - which
//! is how ADR-0087 counts reading.
//!
//! # Not sent: the initialising command
//!
//! The template opens every supply with command `0xFE`, "INIT", whose length
//! and command bytes are swapped and whose answer it drops (`UsbApi.cs`,
//! lines 46-53; `CorsairPsu.cs`, line 26). What it does to the supply the
//! template does not say. ADR-0182 left the GRID+ V3 unread for messages of
//! that kind, so HardwareCockpit does not send it either. A supply that answers
//! only after it is therefore not read, and says so by having no readings.
//!
//! # What is left out
//!
//! The limits (`GetCriticals`, lines 76-98), the over-current mode, the
//! uptimes and the vendor and product strings: they are more requests for
//! what is either no reading or no sensor kind of HardwareCockpit's.

use crate::controller::{Entry, Quantity, ReportError, entry};
use crate::hid::Query;

/// USB vendor identifier of Corsair.
pub const VENDOR_ID: u16 = 0x1B1C;

/// Length of a request, report id included (`UsbApi.cs`, lines 157 and 160).
pub(crate) const REQUEST_LENGTH: usize = 65;

/// Selects the rail the next rail command answers for (line 17).
const SELECT_RAIL: u8 = 0x00;

/// A request: what is asked, and of which rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Ask {
    /// The command (`UsbApi.cs`, lines 15-37).
    pub(crate) command: u8,
    /// The rail selected first, for a rail command: 0 is 12 V, 1 is 5 V, 2
    /// is 3.3 V (`CorsairPsu.cs`, lines 206-211).
    pub(crate) rail: Option<u8>,
}

const fn ask(command: u8) -> Ask {
    Ask {
        command,
        rail: None,
    }
}

const fn on_rail(command: u8, rail: u8) -> Ask {
    Ask {
        command,
        rail: Some(rail),
    }
}

/// The commands (`UsbApi.cs`, lines 22-35).
const IN_VOLTS: u8 = 0x88;
const IN_AMPS: u8 = 0x89;
const RAIL_VOLTS: u8 = 0x8B;
const RAIL_AMPS: u8 = 0x8C;
const TEMP0: u8 = 0x8D;
const TEMP1: u8 = 0x8E;
const FAN_RPM: u8 = 0x90;
const RAIL_WATTS: u8 = 0x96;
const TOTAL_WATTS: u8 = 0xEE;

use Quantity::{Current, Power, Speed, Temperature, Voltage};

/// `CorsairPsu.cs`, lines 61-153. The input current is asked as well and
/// is missing on a supply that does not answer it (lines 111-114).
const SENSORS: &[Entry<Ask>] = &[
    entry("temp/vrm", "VRM", Temperature, ask(TEMP0)),
    entry("temp/case", "Case", Temperature, ask(TEMP1)),
    entry("fan/0", "Fan", Speed, ask(FAN_RPM)),
    entry("volt/in", "Input", Voltage, ask(IN_VOLTS)),
    entry("volt/12v", "+12V", Voltage, on_rail(RAIL_VOLTS, 0)),
    entry("volt/5v", "+5V", Voltage, on_rail(RAIL_VOLTS, 1)),
    entry("volt/3v3", "+3.3V", Voltage, on_rail(RAIL_VOLTS, 2)),
    entry("current/in", "Input", Current, ask(IN_AMPS)),
    entry("current/12v", "+12V", Current, on_rail(RAIL_AMPS, 0)),
    entry("current/5v", "+5V", Current, on_rail(RAIL_AMPS, 1)),
    entry("current/3v3", "+3.3V", Current, on_rail(RAIL_AMPS, 2)),
    entry("power/12v", "+12V", Power, on_rail(RAIL_WATTS, 0)),
    entry("power/5v", "+5V", Power, on_rail(RAIL_WATTS, 1)),
    entry("power/3v3", "+3.3V", Power, on_rail(RAIL_WATTS, 2)),
    entry("power/total", "Total", Power, ask(TOTAL_WATTS)),
];

/// Its sensors, in the order [`asks`] asks for them.
pub(crate) fn sensors() -> Vec<crate::controller::Sensor> {
    crate::controller::sensors_of(SENSORS)
}

/// What is asked for each sensor, in the order of [`sensors`].
pub(crate) fn asks() -> impl Iterator<Item = Ask> {
    SENSORS.iter().map(|entry| entry.how)
}

/// A request of `length` bytes, the report id of nought first (lines
/// 160-166).
fn request(length: u8, command: u8, argument: u8) -> Query {
    Query::new(crate::controller::padded(
        &[0, length, command, argument],
        REQUEST_LENGTH,
    ))
}

/// Selects a rail: length 2, command `0x00`, the rail (line 184).
pub(crate) fn select_rail(rail: u8) -> Query {
    request(2, SELECT_RAIL, rail)
}

/// Asks for a value: length 3, the command, nought (line 193).
pub(crate) fn command(command: u8) -> Query {
    request(3, command, 0)
}

/// Whether a reply, report id first, answers a request of this length and
/// command (line 171).
pub(crate) fn answers(reply: &[u8], length: u8, command: u8) -> bool {
    reply.get(1) == Some(&length) && reply.get(2) == Some(&command)
}

/// The value in the reply to [`command`]: a little endian word after the
/// echo, in the LINEAR11 format (lines 66-70).
pub(crate) fn decode(reply: &[u8], asked: u8) -> Result<f32, ReportError> {
    let [_, _, _, low, high, ..] = *reply else {
        return Err(ReportError::TooShort {
            got: reply.len(),
            need: 5,
        });
    };
    if !answers(reply, 3, asked) {
        return Err(ReportError::WrongReport {
            got: reply.get(2).copied().unwrap_or_default(),
            expected: asked,
        });
    }
    Ok(linear11(u16::from_le_bytes([low, high])))
}

/// LINEAR11: a signed five-bit exponent over a signed eleven-bit mantissa
/// (`UsbApi.cs`, lines 196-201).
pub(crate) fn linear11(raw: u16) -> f32 {
    let signed = raw.cast_signed();
    let exponent = i32::from(signed >> 11);
    let mantissa = i32::from(((raw & 0x7FF) << 5).cast_signed() >> 5);
    #[expect(
        clippy::cast_precision_loss,
        reason = "an eleven-bit mantissa is exact in a float"
    )]
    let mantissa = mantissa as f32;
    mantissa * 2f32.powi(exponent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear11_reads_both_signs() {
        let close = |raw: u16, expected: f32| (linear11(raw) - expected).abs() < 1e-6;
        // 12.0 V: mantissa 0x0C0 (192) at an exponent of -4 (0b11100).
        assert!(close((0b11100 << 11) | 0x0C0, 12.0));
        // 450 W: mantissa 450 at an exponent of nought.
        assert!(close(450, 450.0));
        // A negative mantissa: 0x7FF is minus one.
        assert!(close(0x7FF, -1.0));
        // 0xD34D is 845 at an exponent of -6: 13.2 V.
        assert!((linear11(0xD34D) - 13.203_125).abs() < 1e-6);
    }

    #[test]
    fn the_requests_are_the_template_s() {
        let select = select_rail(1);
        assert_eq!(&select.bytes()[..4], &[0, 2, 0x00, 1]);
        assert_eq!(select.bytes().len(), REQUEST_LENGTH);
        let asked = command(RAIL_VOLTS);
        assert_eq!(&asked.bytes()[..4], &[0, 3, 0x8B, 0]);
        // Never the initialising command, which swaps its first two bytes:
        // 0xFE, then 3 (`UsbApi.cs`, line 52).
        for query in [select, asked] {
            assert_ne!(query.bytes()[1], 0xFE);
            assert_ne!(query.bytes()[2], 0x03);
        }
    }

    #[test]
    fn a_reply_is_read_after_its_echo() {
        let mut reply = vec![0u8; 65];
        reply[1] = 3;
        reply[2] = TOTAL_WATTS;
        reply[3..5].copy_from_slice(&450u16.to_le_bytes());
        assert_eq!(decode(&reply, TOTAL_WATTS), Ok(450.0));
        assert!(matches!(
            decode(&reply, FAN_RPM),
            Err(ReportError::WrongReport { .. })
        ));
    }

    #[test]
    fn every_rail_command_selects_its_rail_first() {
        for (sensor, asked) in sensors().iter().zip(asks()) {
            let on_a_rail = matches!(asked.command, RAIL_VOLTS | RAIL_AMPS | RAIL_WATTS);
            assert_eq!(asked.rail.is_some(), on_a_rail, "{}", sensor.key);
        }
    }
}
