// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Ported from LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>),
// LibreHardwareMonitorLib/Hardware/Controller/Nzxt/: NzxtGroup.cs,
// KrakenV2.cs and KrakenV3.cs.
// Copyright (C) LibreHardwareMonitor and Contributors.

//! NZXT's Kraken coolers (ADR-0182): read, and the Kraken X42 to X72
//! written.
//!
//! # The Kraken X42, X52, X62 and X72
//!
//! One product ID for all four (`NzxtGroup.cs`, line 28). The cooler pushes
//! a report with id `0x04` that carries the liquid temperature, the fans'
//! speed and the pump's (`KrakenV2.cs`, lines 142-154). Reading sends
//! nothing: the template asks for the firmware version at detection (lines
//! 51-61), which the reading does not need.
//!
//! Writing does need it (ADR-0288). The template names one version it
//! supports, 6.2.0 (line 43), and calls every other untested (line 111); a
//! cooler is written only where it answered exactly that
//! ([`KrakenXFirmware::written`]). The question is `0x10 0x01` (line 11),
//! the answer the first of at most ten reports that begins `0x11 0x01`, the
//! version its bytes `0x11` to `0x13` (lines 51-61;
//! [`read_kraken_x_firmware`]). That the question sets nothing rests on the
//! template, which sends it at every detection and does nothing else with
//! it; no device here has been asked.
//!
//! Written with one command per channel, `0x02 0x4D`, the channel - `0x00`
//! the fans, `0x40` the pump -, a temperature of nought and the duty
//! (`KrakenV2.cs`, lines 40-41 and 181-185; `kraken_x_duty`). The pump
//! takes 60 % to 100 %, the fans 0 % to 100 % (lines 72 and 87). A duty
//! holds for five seconds: "control value need to be updated every 5
//! seconds or it falls back to default" (line 160), so a writer sends it
//! again before then, and handing back is to stop sending. That the cooler
//! then runs by itself again rests on that comment alone; nothing else in
//! the template or on a device here shows it.
//!
//! # The Kraken X3, Z3, 2023, 2023 Elite and Elite v2
//!
//! These answer a status request, `0x74 0x01`, with a report `0x75 0x01`
//! (`KrakenV3.cs`, lines 14 and 206-215). The request asks; the writes the
//! template makes beside it are the pump's and the fans' targets
//! (`_setPumpTarget`, `_setFanTarget`, lines 12-13 and 141-194) - and it
//! makes them **at detection already**, through the controls' handlers
//! called at lines 100 and 115, which with no software value set the pump to
//! 60 % and the fans to 40 % (lines 156-159 and 183-186). None of that is
//! ported: HardwareCockpit sends the status request and nothing else.
//!
//! The duty the report carries (lines 220 and 238) is read as a reading, the
//! duty the cooler runs at.
//!
//! # Not the GRID+ V3
//!
//! The template sends it three initialising messages whose effect it does
//! not know (`GridV3.cs`, lines 20-23). Until they are known they are not
//! reading in ADR-0087's sense, so the GRID+ V3 is named and not read
//! (ADR-0182).

use std::time::{Duration, Instant};

use crate::HwError;
use crate::controller::{BUFFER_LENGTH, Entry, Link, MOST_QUEUED, Quantity, ReportError, entry};
use crate::hid::{Command, Query};

/// USB vendor identifier of NZXT (`NzxtGroup.cs`, line 22).
pub const VENDOR_ID: u16 = 0x1E71;

/// A channel of the Kraken X42 to X72 that can be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KrakenXChannel {
    /// The fans on the radiator, channel `0x00` (`KrakenV2.cs`, line 40).
    Fans,
    /// The pump, channel `0x40` (line 41).
    Pump,
}

impl KrakenXChannel {
    /// The channel as the command counts it.
    pub fn code(self) -> u8 {
        match self {
            Self::Fans => 0x00,
            Self::Pump => 0x40,
        }
    }

    /// The lowest duty the channel takes: 60 % for the pump, nought for the
    /// fans (`KrakenV2.cs`, lines 72 and 87).
    pub fn lowest(self) -> u8 {
        match self {
            Self::Fans => 0,
            Self::Pump => KRAKEN_X_PUMP_LOWEST,
        }
    }
}

/// The lowest duty the Kraken X42 to X72's pump takes (`KrakenV2.cs`,
/// line 72: the pump's control runs from 60 to 100).
pub const KRAKEN_X_PUMP_LOWEST: u8 = 60;

/// The command that sets a channel of the Kraken X42 to X72: `0x02 0x4D`,
/// the channel, a temperature of nought, the duty (`KrakenV2.cs`, lines
/// 176-185). Held to the channel's range - the pump never below 60 %, nothing
/// above 100 % - so that no other duty can be built.
pub(crate) fn kraken_x_duty(channel: KrakenXChannel, duty: u8) -> Command {
    let duty = duty.clamp(channel.lowest(), 100);
    Command::new(vec![0x02, 0x4D, channel.code(), 0x00, duty])
}

/// The firmware version a Kraken X42 to X72 answers with (`KrakenV2.cs`,
/// line 60: three numbers, joined by dots).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KrakenXFirmware {
    /// The first number, byte `0x11` of the answer.
    pub major: u8,
    /// The second, byte `0x12`.
    pub minor: u8,
    /// The third, byte `0x13`.
    pub patch: u8,
}

impl KrakenXFirmware {
    /// The one version the template supports (`KrakenV2.cs`, line 43), and
    /// so the one a cooler is written at (ADR-0288).
    pub const SUPPORTED: Self = Self {
        major: 6,
        minor: 2,
        patch: 0,
    };

    /// Whether a cooler of this version is written: only at
    /// [`Self::SUPPORTED`], exactly (ADR-0288).
    pub fn written(self) -> bool {
        self == Self::SUPPORTED
    }
}

impl std::fmt::Display for KrakenXFirmware {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// How many reports the answer to the firmware question is looked for in
/// (`KrakenV2.cs`, line 55: ten tries).
const FIRMWARE_TRIES: usize = 10;

/// The first two bytes of the answer (`KrakenV2.cs`, line 59).
const FIRMWARE_REPLY: [u8; 2] = [0x11, 0x01];

/// The question for the firmware version (`KrakenV2.cs`, line 11).
///
/// A question by the template's use of it: sent once at detection (line
/// 51), its answer read (lines 55-61), nothing else done with either.
fn kraken_x_firmware_request() -> Query {
    Query::new(vec![0x10, 0x01])
}

/// The version a report carries, where it is the answer to the firmware
/// question: it begins `0x11 0x01`, and bytes `0x11`, `0x12` and `0x13` are
/// the three numbers (`KrakenV2.cs`, lines 59-60). `None` for any other
/// report, and for an answer too short to hold them.
pub fn kraken_x_firmware(report: &[u8]) -> Option<KrakenXFirmware> {
    if report.get(..2)? != FIRMWARE_REPLY {
        return None;
    }
    Some(KrakenXFirmware {
        major: *report.get(0x11)?,
        minor: *report.get(0x12)?,
        patch: *report.get(0x13)?,
    })
}

/// Asks a Kraken X42 to X72 for its firmware version (ADR-0288).
///
/// What queued before the question is dropped first - the cooler pushes its
/// status by itself, and the answer is looked for in at most ten reports
/// (`KrakenV2.cs`, lines 51-61), which reports from before the question
/// must not use up. `Ok(None)` where none of the ten is the answer, or
/// `wait` ran out first.
///
/// # Errors
///
/// Whatever the link reports when the question cannot be sent or a report
/// cannot be read.
pub fn read_kraken_x_firmware<L: Link + ?Sized>(
    link: &L,
    wait: Duration,
) -> Result<Option<KrakenXFirmware>, HwError> {
    let mut buffer = vec![0u8; BUFFER_LENGTH];
    for _ in 0..MOST_QUEUED {
        if link.receive(&mut buffer, Duration::ZERO)? == 0 {
            break;
        }
    }
    link.ask(&kraken_x_firmware_request())?;
    let deadline = Instant::now() + wait;
    for _ in 0..FIRMWARE_TRIES {
        let Some(left) = deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        let length = link.receive(&mut buffer, left)?;
        if length == 0 {
            break;
        }
        if let Some(version) = kraken_x_firmware(buffer.get(..length).unwrap_or_default()) {
            return Ok(Some(version));
        }
    }
    Ok(None)
}

/// Report id of the Kraken X42 to X72's status (`KrakenV2.cs`, line 145).
pub(crate) const KRAKEN_X_REPORT_ID: u8 = 0x04;

/// First two bytes of the newer Krakens' status report (`KrakenV3.cs`,
/// line 212).
const STATUS_REPLY: [u8; 2] = [0x75, 0x01];

/// The newer Krakens' report length, request and reply (`KrakenV3.cs`,
/// line 21).
const REPORT_LENGTH: usize = 64;

/// The status request (`KrakenV3.cs`, line 14), padded to the report length
/// with zeros as the device's reports are.
///
/// A question: the cooler answers it with its status report and changes
/// nothing - the template sends it on every update and reads the targets
/// back from the answer (lines 206-250).
pub(crate) fn status_request() -> Query {
    Query::new(crate::controller::padded(&[0x74, 0x01], REPORT_LENGTH))
}

/// What a Kraken X42 to X72 report carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KrakenX {
    /// Degrees at 1, tenths at 2.
    Liquid,
    /// Big endian at 3.
    Fans,
    /// Big endian at 5.
    Pump,
}

use Quantity::{Duty, Speed, Temperature};

/// `KrakenV2.cs`, lines 66-96 and 152-154.
const KRAKEN_X: &[Entry<KrakenX>] = &[
    entry("temp/liquid", "Liquid", Temperature, KrakenX::Liquid),
    entry("fan/pump", "Pump", Speed, KrakenX::Pump),
    entry("fan/0", "Fans", Speed, KrakenX::Fans),
];

/// What the newer Krakens' status report carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KrakenV3 {
    /// Degrees at 15, tenths at 16.
    Liquid,
    /// Little endian at 17.
    Pump,
    /// Percent at 19.
    PumpDuty,
    /// Little endian at 23, on the models with fans.
    Fans,
    /// Percent at 25.
    FansDuty,
}

/// `KrakenV3.cs`, lines 90-121 and 214-238, for a model with fans.
const KRAKEN_V3_FANS: &[Entry<KrakenV3>] = &[
    entry("temp/liquid", "Liquid", Temperature, KrakenV3::Liquid),
    entry("fan/pump", "Pump", Speed, KrakenV3::Pump),
    entry("pwm/pump", "Pump", Duty, KrakenV3::PumpDuty),
    entry("fan/0", "Fans", Speed, KrakenV3::Fans),
    entry("pwm/0", "Fans", Duty, KrakenV3::FansDuty),
];

/// The Kraken X3, which has no fan header (`KrakenV3.cs`, lines 60-65).
const KRAKEN_V3_PUMP: &[Entry<KrakenV3>] = &[
    entry("temp/liquid", "Liquid", Temperature, KrakenV3::Liquid),
    entry("fan/pump", "Pump", Speed, KrakenV3::Pump),
    entry("pwm/pump", "Pump", Duty, KrakenV3::PumpDuty),
];

/// The Kraken X42 to X72's sensors, in the order [`decode_kraken_x`] fills
/// them.
pub(crate) fn kraken_x_sensors() -> Vec<crate::controller::Sensor> {
    crate::controller::sensors_of(KRAKEN_X)
}

/// The newer Krakens' sensors.
pub(crate) fn kraken_v3_sensors(fans: bool) -> Vec<crate::controller::Sensor> {
    crate::controller::sensors_of(v3_table(fans))
}

fn v3_table(fans: bool) -> &'static [Entry<KrakenV3>] {
    if fans { KRAKEN_V3_FANS } else { KRAKEN_V3_PUMP }
}

/// Decodes a Kraken X42 to X72 report, report id first.
///
/// A report with a whole degree of nought carries no reading: the template
/// skips it without knowing why the cooler sends it (`KrakenV2.cs`,
/// lines 148-150).
pub(crate) fn decode_kraken_x(report: &[u8], out: &mut [Option<f32>]) -> Result<(), ReportError> {
    const NEED: usize = 7;
    if report.len() < NEED {
        return Err(ReportError::TooShort {
            got: report.len(),
            need: NEED,
        });
    }
    let first = report.first().copied().unwrap_or_default();
    if first != KRAKEN_X_REPORT_ID {
        return Err(ReportError::WrongReport {
            got: first,
            expected: KRAKEN_X_REPORT_ID,
        });
    }
    if report.get(1) == Some(&0) {
        return Err(ReportError::NoReading);
    }
    let byte = |at: usize| report.get(at).copied().map_or(0.0, f32::from);
    let big = |at: usize| {
        crate::controller::pair(report, at).map(|pair| f32::from(u16::from_be_bytes(pair)))
    };
    crate::controller::fill(KRAKEN_X, out, |how| match how {
        KrakenX::Liquid => Some(byte(1) + byte(2) / 10.0),
        KrakenX::Fans => big(3),
        KrakenX::Pump => big(5),
    });
    Ok(())
}

/// Decodes a newer Kraken's status report, report id first.
///
/// A temperature of `0xFF 0xFF` is not one: the cooler sends it when it is
/// not working - when its SATA power is not connected, for one.
pub(crate) fn decode_kraken_v3(
    fans: bool,
    report: &[u8],
    out: &mut [Option<f32>],
) -> Result<(), ReportError> {
    let need = if fans { 26 } else { 20 };
    if report.len() < need {
        return Err(ReportError::TooShort {
            got: report.len(),
            need,
        });
    }
    if report.get(..2) != Some(&STATUS_REPLY[..]) {
        return Err(ReportError::WrongReport {
            got: report.first().copied().unwrap_or_default(),
            expected: STATUS_REPLY[0],
        });
    }
    let byte = |at: usize| report.get(at).copied();
    let little = |at: usize| {
        crate::controller::pair(report, at).map(|pair| f32::from(u16::from_le_bytes(pair)))
    };
    crate::controller::fill(v3_table(fans), out, |how| match how {
        KrakenV3::Liquid => match (byte(15)?, byte(16)?) {
            (0xFF, 0xFF) => None,
            (whole, tenths) => Some(f32::from(whole) + f32::from(tenths) / 10.0),
        },
        KrakenV3::Pump => little(17),
        KrakenV3::PumpDuty => byte(19).map(f32::from),
        KrakenV3::Fans => little(23),
        KrakenV3::FansDuty => byte(25).map(f32::from),
    });
    Ok(())
}

/// Whether a report is the newer Krakens' status reply, the one
/// [`status_request`] asks for.
pub(crate) fn is_status_reply(report: &[u8]) -> bool {
    report.get(..2) == Some(&STATUS_REPLY[..])
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;

    use super::*;
    use crate::controller::Sensor;

    fn at(sensors: &[Sensor], values: &[Option<f32>], key: &str) -> Option<f32> {
        let index = sensors
            .iter()
            .position(|sensor| sensor.key == key)
            .unwrap_or_else(|| panic!("no sensor {key}"));
        values[index]
    }

    fn close(value: Option<f32>, expected: f32) -> bool {
        value.is_some_and(|value| (value - expected).abs() < 0.001)
    }

    #[test]
    fn a_kraken_x_report_reads_at_the_template_s_offsets() {
        let mut report = vec![0u8; 64];
        report[0] = KRAKEN_X_REPORT_ID;
        report[1] = 31;
        report[2] = 4;
        report[3..5].copy_from_slice(&1150u16.to_be_bytes());
        report[5..7].copy_from_slice(&2650u16.to_be_bytes());
        let sensors = kraken_x_sensors();
        let mut values = vec![None; sensors.len()];
        decode_kraken_x(&report, &mut values).expect("decodes");
        assert!(close(at(&sensors, &values, "temp/liquid"), 31.4));
        assert!(close(at(&sensors, &values, "fan/0"), 1150.0));
        assert!(close(at(&sensors, &values, "fan/pump"), 2650.0));
    }

    #[test]
    fn a_kraken_x_duty_is_the_template_s_five_bytes() {
        // `KrakenV2.cs`, line 183: 0x02 0x4D, the channel, nought, the duty.
        assert_eq!(
            kraken_x_duty(KrakenXChannel::Fans, 45).bytes(),
            &[0x02, 0x4D, 0x00, 0x00, 45]
        );
        assert_eq!(
            kraken_x_duty(KrakenXChannel::Pump, 80).bytes(),
            &[0x02, 0x4D, 0x40, 0x00, 80]
        );
    }

    #[test]
    fn no_kraken_x_command_takes_the_pump_below_60_or_anything_above_100() {
        // Lines 72 and 87: the pump's control is 60 to 100, the fans' 0 to
        // 100. A command for anything else cannot be built.
        assert_eq!(kraken_x_duty(KrakenXChannel::Pump, 0).bytes()[4], 60);
        assert_eq!(kraken_x_duty(KrakenXChannel::Pump, 59).bytes()[4], 60);
        assert_eq!(kraken_x_duty(KrakenXChannel::Pump, 250).bytes()[4], 100);
        assert_eq!(kraken_x_duty(KrakenXChannel::Fans, 0).bytes()[4], 0);
        assert_eq!(kraken_x_duty(KrakenXChannel::Fans, 101).bytes()[4], 100);
    }

    #[test]
    fn a_kraken_x_report_of_nought_degrees_carries_no_reading() {
        let mut report = vec![0u8; 64];
        report[0] = KRAKEN_X_REPORT_ID;
        let mut values = vec![None; 3];
        assert_eq!(
            decode_kraken_x(&report, &mut values),
            Err(ReportError::NoReading)
        );
        report[0] = 0x05;
        report[1] = 30;
        assert!(matches!(
            decode_kraken_x(&report, &mut values),
            Err(ReportError::WrongReport { got: 0x05, .. })
        ));
    }

    /// A made-up Kraken X: what it has queued, and what it answers the
    /// firmware question with.
    struct Cooler {
        queued: RefCell<VecDeque<Vec<u8>>>,
        answer: Vec<Vec<u8>>,
        asked: RefCell<Vec<Vec<u8>>>,
    }

    impl Cooler {
        fn answering(answer: Vec<Vec<u8>>) -> Self {
            Self {
                queued: RefCell::new(VecDeque::new()),
                answer,
                asked: RefCell::new(Vec::new()),
            }
        }
    }

    impl Link for Cooler {
        fn receive(&self, buffer: &mut [u8], _timeout: Duration) -> Result<usize, HwError> {
            let Some(report) = self.queued.borrow_mut().pop_front() else {
                return Ok(0);
            };
            buffer[..report.len()].copy_from_slice(&report);
            Ok(report.len())
        }

        fn ask(&self, query: &Query) -> Result<(), HwError> {
            self.asked.borrow_mut().push(query.bytes().to_vec());
            self.queued.borrow_mut().extend(self.answer.iter().cloned());
            Ok(())
        }

        fn ask_by_feature(&self, _query: &Query) -> Result<(), HwError> {
            Ok(())
        }

        fn feature(&self, _buffer: &mut [u8]) -> Result<usize, HwError> {
            Ok(0)
        }
    }

    fn status() -> Vec<u8> {
        let mut report = vec![0u8; 64];
        report[0] = KRAKEN_X_REPORT_ID;
        report[1] = 30;
        report
    }

    fn firmware(major: u8, minor: u8, patch: u8) -> Vec<u8> {
        let mut report = vec![0u8; 64];
        report[..2].copy_from_slice(&FIRMWARE_REPLY);
        report[0x11] = major;
        report[0x12] = minor;
        report[0x13] = patch;
        report
    }

    const WAIT: Duration = Duration::from_millis(50);

    #[test]
    fn the_firmware_question_is_the_template_s_two_bytes() {
        // `KrakenV2.cs`, line 11. A duty would start 0x02 0x4D (line 183);
        // this must never be one.
        let cooler = Cooler::answering(vec![firmware(6, 2, 0)]);
        read_kraken_x_firmware(&cooler, WAIT).expect("asks");
        assert_eq!(*cooler.asked.borrow(), vec![vec![0x10, 0x01]]);
    }

    #[test]
    fn the_firmware_is_read_at_the_template_s_offsets() {
        // Lines 59-60: 0x11 0x01, then the numbers at 0x11, 0x12 and 0x13.
        let version = kraken_x_firmware(&firmware(6, 2, 0)).expect("the answer");
        assert_eq!(version, KrakenXFirmware::SUPPORTED);
        assert_eq!(version.to_string(), "6.2.0");
        assert!(version.written());

        assert_eq!(kraken_x_firmware(&status()), None, "a status report");
        assert_eq!(
            kraken_x_firmware(&firmware(6, 2, 0)[..0x13]),
            None,
            "an answer cut short"
        );
        assert_eq!(kraken_x_firmware(&[]), None);
    }

    #[test]
    fn a_version_that_differs_in_one_number_is_not_written() {
        // ADR-0288: exactly 6.2.0, nothing near it.
        for (major, minor, patch) in [(6, 2, 1), (6, 3, 0), (5, 2, 0), (7, 2, 0), (6, 0, 2)] {
            let version = kraken_x_firmware(&firmware(major, minor, patch)).expect("the answer");
            assert!(!version.written(), "{version}");
        }
    }

    #[test]
    fn the_answer_is_found_among_the_cooler_s_other_reports() {
        // The cooler goes on pushing its status; the template reads up to
        // ten reports for the answer (line 55).
        let cooler = Cooler::answering(vec![status(), status(), firmware(4, 0, 2), status()]);
        // What queued before the question is not counted against the ten.
        cooler
            .queued
            .borrow_mut()
            .extend(std::iter::repeat_n(status(), 30));
        assert_eq!(
            read_kraken_x_firmware(&cooler, WAIT).expect("reads"),
            Some(KrakenXFirmware {
                major: 4,
                minor: 0,
                patch: 2
            })
        );
    }

    #[test]
    fn a_cooler_that_does_not_answer_has_no_version() {
        // Silent.
        let silent = Cooler::answering(Vec::new());
        assert_eq!(read_kraken_x_firmware(&silent, WAIT).expect("reads"), None);
        // Ten reports and none the answer: the eleventh is not looked at.
        let mut reports = vec![status(); FIRMWARE_TRIES];
        reports.push(firmware(6, 2, 0));
        let late = Cooler::answering(reports);
        assert_eq!(read_kraken_x_firmware(&late, WAIT).expect("reads"), None);
    }

    fn v3_report() -> Vec<u8> {
        let mut report = vec![0u8; 64];
        report[..2].copy_from_slice(&STATUS_REPLY);
        report[15] = 29;
        report[16] = 7;
        report[17..19].copy_from_slice(&2100u16.to_le_bytes());
        report[19] = 60;
        report[23..25].copy_from_slice(&980u16.to_le_bytes());
        report[25] = 40;
        report
    }

    #[test]
    fn a_kraken_z3_status_reads_at_the_template_s_offsets() {
        let sensors = kraken_v3_sensors(true);
        let mut values = vec![None; sensors.len()];
        decode_kraken_v3(true, &v3_report(), &mut values).expect("decodes");
        assert!(close(at(&sensors, &values, "temp/liquid"), 29.7));
        assert!(close(at(&sensors, &values, "fan/pump"), 2100.0));
        assert!(close(at(&sensors, &values, "pwm/pump"), 60.0));
        assert!(close(at(&sensors, &values, "fan/0"), 980.0));
        assert!(close(at(&sensors, &values, "pwm/0"), 40.0));
    }

    #[test]
    fn a_kraken_x3_has_no_fans() {
        let sensors = kraken_v3_sensors(false);
        assert_eq!(sensors.len(), 3);
        assert!(
            sensors
                .iter()
                .all(|sensor| !sensor.key.starts_with("fan/0"))
        );
        let mut values = vec![None; sensors.len()];
        decode_kraken_v3(false, &v3_report()[..20], &mut values).expect("decodes");
        assert!(close(at(&sensors, &values, "pwm/pump"), 60.0));
    }

    #[test]
    fn a_kraken_that_is_not_working_has_no_temperature() {
        let mut report = v3_report();
        report[15] = 0xFF;
        report[16] = 0xFF;
        let sensors = kraken_v3_sensors(true);
        let mut values = vec![None; sensors.len()];
        decode_kraken_v3(true, &report, &mut values).expect("decodes");
        assert_eq!(at(&sensors, &values, "temp/liquid"), None);
    }

    #[test]
    fn the_status_request_is_the_template_s_and_nothing_more() {
        // `KrakenV3.cs`, line 14: two bytes, the rest padding. A target
        // would start 0x72 (lines 36-58); this must never be one.
        let request = status_request();
        assert_eq!(&request.bytes()[..2], &[0x74, 0x01]);
        assert!(request.bytes()[2..].iter().all(|byte| *byte == 0));
        assert_ne!(request.bytes()[0], 0x72);
        assert!(is_status_reply(&v3_report()));
        assert!(!is_status_reply(&[0x11, 0x01]));
    }
}
