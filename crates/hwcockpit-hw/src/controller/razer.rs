// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Ported from LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>),
// LibreHardwareMonitorLib/Hardware/Controller/Razer/: RazerGroup.cs and
// RazerFanController.cs.
// Copyright (C) LibreHardwareMonitor and Contributors.

//! Razer's PWM PC fan controller (ADR-0182), read and never written.
//!
//! Eight channels, reached through feature reports of 91 bytes: a request is
//! sent as one, and the answer read back as one (`RazerFanController.cs`,
//! lines 196-274). Only the speed is asked, channel by channel, with the
//! command `0x81` of the class `0x0D` (lines 144-159 and 317-322).
//!
//! # What the template writes, and this does not
//!
//! At detection it calls each channel's control handler (line 76), which in
//! its default mode switches the channel to manual and sets it to 50 %
//! (lines 120-139), with a note that the automatic mode should have been put
//! back instead (line 122). Setting a duty is command `0x0D`, setting a mode
//! `0x02` (lines 319-320). None of that is ported: the speed request reads.
//!
//! # Taking turns
//!
//! A feature report's answer is whatever the device holds when it is read,
//! so the Razer software's requests and HardwareCockpit's must not interleave. The
//! template takes the Razer software's own lock around every exchange
//! (lines 48, 94 and 284); so does HardwareCockpit, where that software made it
//! (`crate::controller::guard`).

use crate::controller::{Entry, Quantity, ReportError, entry};
use crate::hid::Query;

/// USB vendor identifier of Razer (`RazerGroup.cs`, line 24).
pub const VENDOR_ID: u16 = 0x1532;

/// Product identifier of the PWM PC fan controller (`RazerGroup.cs`,
/// line 32).
pub const PRODUCT_ID: u16 = 0x0F3C;

/// Length of a packet, report id included (`RazerFanController.cs`,
/// line 381).
pub(crate) const PACKET_LENGTH: usize = 91;

/// The command class of the fan channels (line 314).
const CLASS_PWM: u8 = 0x0D;

/// The command that asks for a channel's speed (line 321).
const GET_CHANNEL_SPEED: u8 = 0x81;

/// The status of an answer that is not ready yet (line 299).
pub(crate) const STATUS_BUSY: u8 = 0x01;

/// The status of an answer that holds what was asked (line 300).
#[cfg(test)]
const STATUS_SUCCESS: u8 = 0x02;

/// The statuses the template names as failures: error, timeout, invalid
/// (lines 301-303).
const STATUS_FAILED: [u8; 3] = [0x03, 0x04, 0x05];

/// How many channels (line 21).
pub(crate) const CHANNELS: usize = 8;

/// The sequence number the template's counter hands out (lines 394-406):
/// it starts at nought, steps by eight past it, and is never stepped again.
const SEQUENCE: u8 = 0x08;

/// The speed request for one channel, with its checksum.
///
/// A question: the template sends it on every update and reads the speed
/// from the answer (lines 144-159 and 282-294). The two writes it knows are
/// other commands of the same class, `0x02` and `0x0D` (lines 319-320).
pub(crate) fn speed_request(channel: usize) -> Query {
    let mut packet = crate::controller::padded(
        &[
            // Report id 0, status 0, the sequence, then nought up to the
            // data length: remaining count and protocol (lines 338-346).
            0,
            0,
            SEQUENCE,
            0,
            0,
            0,
            6, // the data length (line 149)
            CLASS_PWM,
            GET_CHANNEL_SPEED,
            0x01,                                      // line 154
            0x05 + u8::try_from(channel).unwrap_or(0), // line 155
        ],
        PACKET_LENGTH,
    );
    let sum = checksum(&packet);
    if let Some(place) = packet.get_mut(89) {
        *place = sum;
    }
    Query::new(packet)
}

/// The exclusive or of bytes 3 to 88 (lines 383-391).
fn checksum(packet: &[u8]) -> u8 {
    packet
        .get(3..89)
        .unwrap_or_default()
        .iter()
        .fold(0, |sum, byte| sum ^ byte)
}

/// The status byte of an answer (line 364).
pub(crate) fn status_of(packet: &[u8]) -> Option<u8> {
    packet.get(1).copied()
}

/// One channel's speed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Channel(pub(crate) usize);

use Quantity::Speed;

const FANS: &[Entry<Channel>] = &[
    entry("fan/0", "Fan 1", Speed, Channel(0)),
    entry("fan/1", "Fan 2", Speed, Channel(1)),
    entry("fan/2", "Fan 3", Speed, Channel(2)),
    entry("fan/3", "Fan 4", Speed, Channel(3)),
    entry("fan/4", "Fan 5", Speed, Channel(4)),
    entry("fan/5", "Fan 6", Speed, Channel(5)),
    entry("fan/6", "Fan 7", Speed, Channel(6)),
    entry("fan/7", "Fan 8", Speed, Channel(7)),
];

/// Its sensors, one per channel in channel order.
pub(crate) fn sensors() -> Vec<crate::controller::Sensor> {
    crate::controller::sensors_of(FANS)
}

/// The speed in an answer to [`speed_request`]: bytes 4 and 5 of its data,
/// big endian (line 158) - bytes 13 and 14 of the packet.
///
/// An answer still busy, or one whose status the template names as a
/// failure, is no reading. The template waits out the first (lines
/// 216-228) and reads the speed out of the others regardless; a failure's
/// data is not a speed, so it is not taken as one here.
pub(crate) fn decode_speed(packet: &[u8]) -> Result<f32, ReportError> {
    if packet.len() < PACKET_LENGTH {
        return Err(ReportError::TooShort {
            got: packet.len(),
            need: PACKET_LENGTH,
        });
    }
    let status = status_of(packet).unwrap_or_default();
    if status == STATUS_BUSY || STATUS_FAILED.contains(&status) {
        return Err(ReportError::NoReading);
    }
    crate::controller::pair(packet, 13)
        .map(|pair| f32::from(u16::from_be_bytes(pair)))
        .ok_or(ReportError::NoReading)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_speed_request_is_the_template_s_packet() {
        let request = speed_request(3);
        let bytes = request.bytes();
        assert_eq!(bytes.len(), PACKET_LENGTH);
        assert_eq!(
            &bytes[..11],
            &[0, 0, 0x08, 0, 0, 0, 6, 0x0D, 0x81, 0x01, 0x08]
        );
        // The checksum covers bytes 3 to 88: here the length, class,
        // command and the two data bytes.
        assert_eq!(bytes[89], 6 ^ 0x0D ^ 0x81 ^ 0x01 ^ 0x08);
        assert_eq!(bytes[90], 0);
        // Never one of the template's two writes.
        assert!(bytes[8] != 0x0D && bytes[8] != 0x02);
    }

    fn answer(status: u8, rpm: u16) -> Vec<u8> {
        let mut packet = vec![0u8; PACKET_LENGTH];
        packet[1] = status;
        packet[7] = CLASS_PWM;
        packet[8] = GET_CHANNEL_SPEED;
        packet[13..15].copy_from_slice(&rpm.to_be_bytes());
        packet
    }

    #[test]
    fn a_successful_answer_carries_the_speed_big_endian() {
        assert_eq!(decode_speed(&answer(STATUS_SUCCESS, 1350)), Ok(1350.0));
    }

    #[test]
    fn a_busy_or_failed_answer_is_no_reading() {
        assert_eq!(
            decode_speed(&answer(STATUS_BUSY, 1350)),
            Err(ReportError::NoReading)
        );
        assert_eq!(
            decode_speed(&answer(0x03, 1350)),
            Err(ReportError::NoReading)
        );
        assert_eq!(
            decode_speed(&answer(0x05, 1350)),
            Err(ReportError::NoReading)
        );
    }
}
