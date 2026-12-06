// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Ported from LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>),
// LibreHardwareMonitorLib/Hardware/Controller/Arctic/: ArcticGroup.cs,
// ArcticFanController.cs and README.MD.
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.

//! The Arctic fan controller (ADR-0182), read and written.
//!
//! Ten channels. The controller pushes a 32-byte report about once a second:
//! id `0x01`, the duty of every channel as a percentage in bytes 1 to 10,
//! and every channel's speed as a little endian word from byte 11
//! (`README.MD`, "RPM Reading (IN Report)"; `ArcticFanController.cs`,
//! lines 241-283).
//!
//! # Writing
//!
//! A write is the same id with the ten duties, 0 to 100, and padding to 32
//! bytes (`README.MD`, "PWM Control (OUT Report)";
//! `ArcticFanController.cs`, lines 299-312): every channel at once, so a
//! write for one channel carries the others as they are to stay
//! (`duties`). The device runs nothing by itself, and the duties its report
//! carries are its whole state (`duties_of`); saved before the first write,
//! they are what a hand-back plays back (ADR-0182, "How each writer hands
//! back") - a channel found below half at half, since nothing regulates it
//! afterwards (ADR-0254; `ARCTIC_HAND_BACK_FLOOR` in
//! [`crate::controller::writing`]). The template sets every channel to 30 %
//! when it closes instead (line 148), whatever ran before; that is not
//! ported.

use crate::controller::{Entry, Quantity, ReportError, entry};
use crate::hid::Command;

/// USB vendor identifier of Arctic (`ArcticGroup.cs`, line 20).
pub const VENDOR_ID: u16 = 0x3904;

/// Product identifier of the fan controller (`ArcticGroup.cs`, line 21).
pub const PRODUCT_ID: u16 = 0xF001;

/// Report id of the pushed report (`README.MD`, "Report ID").
pub(crate) const REPORT_ID: u8 = 0x01;

/// Length of the report, its id included (`ArcticFanController.cs`,
/// line 17; the template takes nothing shorter, line 214).
const REPORT_LENGTH: usize = 32;

/// How many channels it has (`ArcticFanController.cs`, line 16).
pub const CHANNEL_COUNT: usize = 10;

/// The highest duty a channel takes (`ArcticFanController.cs`, line 19).
const MOST: u8 = 100;

/// The command that sets the ten duties: the report id, the duties in
/// channel order, nought to the report's length (`README.MD`, "OUT
/// Transaction"; `ArcticFanController.cs`, lines 302-310). A duty above 100
/// is sent as 100, the template's clamp (line 94).
pub(crate) fn duties(duties: [u8; CHANNEL_COUNT]) -> Command {
    let mut bytes = crate::controller::padded(&[REPORT_ID], REPORT_LENGTH);
    // The ten duties after the id, one per channel.
    for (slot, duty) in bytes.iter_mut().skip(1).zip(duties) {
        *slot = duty.min(MOST);
    }
    Command::new(bytes)
}

/// The ten duties a report carries, report id first; `None` for anything
/// that is not the controller's report (`ArcticFanController.cs`, lines
/// 243-256).
pub(crate) fn duties_of(report: &[u8]) -> Option<[u8; CHANNEL_COUNT]> {
    if report.len() < REPORT_LENGTH || report.first() != Some(&REPORT_ID) {
        return None;
    }
    let mut duties = [0u8; CHANNEL_COUNT];
    duties.copy_from_slice(report.get(1..=CHANNEL_COUNT)?);
    Some(duties)
}

/// A channel's duty or its speed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    /// The speed, a little endian word at `11 + 2 n`.
    Speed(usize),
    /// The duty in percent, the byte at `1 + n`.
    Duty(usize),
}

use Quantity::{Duty, Speed};

const CHANNELS: &[Entry<Field>] = &[
    entry("fan/0", "Fan 1", Speed, Field::Speed(0)),
    entry("fan/1", "Fan 2", Speed, Field::Speed(1)),
    entry("fan/2", "Fan 3", Speed, Field::Speed(2)),
    entry("fan/3", "Fan 4", Speed, Field::Speed(3)),
    entry("fan/4", "Fan 5", Speed, Field::Speed(4)),
    entry("fan/5", "Fan 6", Speed, Field::Speed(5)),
    entry("fan/6", "Fan 7", Speed, Field::Speed(6)),
    entry("fan/7", "Fan 8", Speed, Field::Speed(7)),
    entry("fan/8", "Fan 9", Speed, Field::Speed(8)),
    entry("fan/9", "Fan 10", Speed, Field::Speed(9)),
    entry("pwm/0", "Fan 1", Duty, Field::Duty(0)),
    entry("pwm/1", "Fan 2", Duty, Field::Duty(1)),
    entry("pwm/2", "Fan 3", Duty, Field::Duty(2)),
    entry("pwm/3", "Fan 4", Duty, Field::Duty(3)),
    entry("pwm/4", "Fan 5", Duty, Field::Duty(4)),
    entry("pwm/5", "Fan 6", Duty, Field::Duty(5)),
    entry("pwm/6", "Fan 7", Duty, Field::Duty(6)),
    entry("pwm/7", "Fan 8", Duty, Field::Duty(7)),
    entry("pwm/8", "Fan 9", Duty, Field::Duty(8)),
    entry("pwm/9", "Fan 10", Duty, Field::Duty(9)),
];

/// Its sensors, in the order [`decode`] fills them.
pub(crate) fn sensors() -> Vec<crate::controller::Sensor> {
    crate::controller::sensors_of(CHANNELS)
}

/// Decodes a report, its id first.
pub(crate) fn decode(report: &[u8], out: &mut [Option<f32>]) -> Result<(), ReportError> {
    if report.len() < REPORT_LENGTH {
        return Err(ReportError::TooShort {
            got: report.len(),
            need: REPORT_LENGTH,
        });
    }
    let first = report.first().copied().unwrap_or_default();
    if first != REPORT_ID {
        return Err(ReportError::WrongReport {
            got: first,
            expected: REPORT_ID,
        });
    }
    crate::controller::fill(CHANNELS, out, |how| match *how {
        Field::Speed(channel) => {
            let at = 11 + 2 * channel;
            crate::controller::pair(report, at).map(|pair| f32::from(u16::from_le_bytes(pair)))
        }
        Field::Duty(channel) => report.get(1 + channel).map(|duty| f32::from(*duty)),
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_readme_s_example_reads_as_it_says() {
        // `README.MD`, "IN Transaction": 50 % and 1500 rpm on the first
        // channel, 75 % and 2000 rpm on the others.
        let mut report = vec![0u8; REPORT_LENGTH];
        report[0] = REPORT_ID;
        report[1] = 0x32;
        for duty in &mut report[2..11] {
            *duty = 0x4B;
        }
        report[11] = 0xDC;
        report[12] = 0x05;
        for channel in 1..10 {
            report[11 + 2 * channel] = 0xD0;
            report[12 + 2 * channel] = 0x07;
        }
        let sensors = sensors();
        let mut values = vec![None; sensors.len()];
        decode(&report, &mut values).expect("decodes");
        assert_eq!(values[0], Some(1500.0), "fan/0");
        assert_eq!(values[9], Some(2000.0), "fan/9");
        assert_eq!(values[10], Some(50.0), "pwm/0");
        assert_eq!(values[19], Some(75.0), "pwm/9");
        assert_eq!(sensors[10].key, "pwm/0");
    }

    #[test]
    fn the_readme_s_out_transaction_is_what_a_command_sends() {
        // `README.MD`, "OUT Transaction": 50 % on the first channel, 75 % on
        // the others, the rest nought.
        let command = duties([50, 75, 75, 75, 75, 75, 75, 75, 75, 75]);
        let mut expected = vec![0u8; REPORT_LENGTH];
        expected[0] = 0x01;
        expected[1] = 0x32;
        expected[2..11].fill(0x4B);
        assert_eq!(command.bytes(), expected.as_slice());
        // Above 100 is 100, the template's clamp.
        assert_eq!(
            duties([200; CHANNEL_COUNT]).bytes()[1..11],
            [100; CHANNEL_COUNT]
        );
    }

    #[test]
    fn the_duties_a_report_carries_are_its_whole_state() {
        let mut report = vec![0u8; REPORT_LENGTH];
        report[0] = REPORT_ID;
        report[1..11].copy_from_slice(&[30, 40, 50, 60, 70, 80, 90, 100, 0, 5]);
        report[11] = 0xDC;
        assert_eq!(
            duties_of(&report),
            Some([30, 40, 50, 60, 70, 80, 90, 100, 0, 5])
        );
        // What was read plays back as the same bytes.
        let played = duties(duties_of(&report).expect("read"));
        assert_eq!(&played.bytes()[1..11], &report[1..11]);
        assert_eq!(duties_of(&report[..16]), None);
        report[0] = 0x02;
        assert_eq!(duties_of(&report), None);
    }

    #[test]
    fn a_short_report_or_another_id_is_refused() {
        let mut values = vec![None; 20];
        let mut report = vec![0u8; 16];
        report[0] = REPORT_ID;
        assert!(matches!(
            decode(&report, &mut values),
            Err(ReportError::TooShort { got: 16, .. })
        ));
        let mut report = vec![0u8; REPORT_LENGTH];
        report[0] = 0x02;
        assert!(matches!(
            decode(&report, &mut values),
            Err(ReportError::WrongReport { got: 0x02, .. })
        ));
    }
}
