// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Ported from LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>),
// LibreHardwareMonitorLib/Hardware/Psu/Msi/: MsiPsu.cs and UsbApi.cs.
// Copyright (C) 2024 demorfi <demorfi@gmail.com>
// Copyright (C) LibreHardwareMonitor and Contributors.

//! MSI's MEG Ai1300P power supply (ADR-0182), read; nothing is written.
//!
//! The supply answers the request `0x51 0xE0` with twenty values in the
//! LINEAR11 format, little endian, two bytes apart (`UsbApi.cs`,
//! lines 75-89). Reports carry no id; the id of nought leads each one. The
//! request asks: the template sends it on every update, and the only other
//! requests it knows ask for the product name and the running time
//! (lines 42-53 and 92-93), neither of them a setting.
//!
//! The efficiency and the running time are left out: neither is a kind of
//! sensor HardwareCockpit has. So are the five 12 V sub-rails the template does not
//! show either (lines 16-25).

use crate::controller::{Entry, Quantity, ReportError, entry};
use crate::hid::Query;

/// USB vendor identifier.
pub const VENDOR_ID: u16 = 0x0DB0;

/// Product identifier of the MEG Ai1300P.
pub const PRODUCT_ID: u16 = 0x56D4;

/// Length of a request, report id included (`UsbApi.cs`, line 64).
const REQUEST_LENGTH: usize = 64;

/// The request's first byte, echoed in the reply (lines 72 and 80).
const ASK: u8 = 0x51;

/// The request for the twenty values (`UsbApi.cs`, line 80), the report id
/// of nought first and padded to the request's length (lines 64-66).
pub(crate) fn values_request() -> Query {
    Query::new(crate::controller::padded(&[0, ASK, 0xE0], REQUEST_LENGTH))
}

/// Which of the twenty values (`UsbApi.cs`, lines 16-39).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Index(usize);

use Quantity::{Current, Power, Speed, Temperature, Voltage};

/// `MsiPsu.cs`, lines 42-55.
const SENSORS: &[Entry<Index>] = &[
    entry("temp/case", "Case", Temperature, Index(18)),
    entry("fan/0", "Fan", Speed, Index(19)),
    entry("volt/12v", "+12V", Voltage, Index(10)),
    entry("volt/5v", "+5V", Voltage, Index(12)),
    entry("volt/3v3", "+3.3V", Voltage, Index(14)),
    entry("current/12v", "+12V", Current, Index(11)),
    entry("current/5v", "+5V", Current, Index(13)),
    entry("current/3v3", "+3.3V", Current, Index(15)),
    entry("power/out", "Output", Power, Index(16)),
];

/// Its sensors, in the order [`decode`] fills them.
pub(crate) fn sensors() -> Vec<crate::controller::Sensor> {
    crate::controller::sensors_of(SENSORS)
}

/// Whether a reply, report id first, answers [`values_request`] (line 72).
pub(crate) fn answers(reply: &[u8]) -> bool {
    reply.first() == Some(&0) && reply.get(1) == Some(&ASK)
}

/// Decodes the reply, report id first: value `n` is the word at `3 + 2 n`
/// (lines 69-70 and 84-89).
pub(crate) fn decode(reply: &[u8], out: &mut [Option<f32>]) -> Result<(), ReportError> {
    const NEED: usize = 3 + 2 * 20;
    if reply.len() < NEED {
        return Err(ReportError::TooShort {
            got: reply.len(),
            need: NEED,
        });
    }
    if !answers(reply) {
        return Err(ReportError::WrongReport {
            got: reply.get(1).copied().unwrap_or_default(),
            expected: ASK,
        });
    }
    crate::controller::fill(SENSORS, out, |Index(index)| {
        let at = 3 + 2 * index;
        crate::controller::pair(reply, at)
            .map(|pair| crate::controller::corsair_psu::linear11(u16::from_le_bytes(pair)))
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_values_sit_two_bytes_apart_after_the_echo() {
        let mut reply = vec![0u8; 64];
        reply[1] = ASK;
        let mut put = |index: usize, raw: u16| {
            reply[3 + 2 * index..5 + 2 * index].copy_from_slice(&raw.to_le_bytes());
        };
        put(10, (0b11100 << 11) | 0x0C0); // 12 V
        put(16, 450); // 450 W
        put(18, 41); // 41 °C
        put(19, 0); // the fan stands
        let sensors = sensors();
        let mut values = vec![None; sensors.len()];
        decode(&reply, &mut values).expect("decodes");
        assert_eq!(values[0], Some(41.0), "temp/case");
        assert_eq!(values[1], Some(0.0), "fan/0");
        assert_eq!(values[2], Some(12.0), "volt/12v");
        assert_eq!(values[8], Some(450.0), "power/out");
    }

    #[test]
    fn the_request_is_the_template_s() {
        let request = values_request();
        assert_eq!(&request.bytes()[..3], &[0, 0x51, 0xE0]);
        assert_eq!(request.bytes().len(), REQUEST_LENGTH);
        let mut wrong = vec![0u8; 64];
        wrong[1] = 0xFA;
        assert!(!answers(&wrong));
    }
}
