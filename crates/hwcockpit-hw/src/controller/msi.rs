// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Ported from LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>),
// LibreHardwareMonitorLib/Hardware/Controller/MSI/: MsiConstants.cs,
// MsiGroup.cs and MsiCoreLiquidController.cs.
// Copyright (C) Florian K. (Blacktempel)
// Copyright (C) LibreHardwareMonitor and Contributors.

//! MSI's CoreLiquid coolers (ADR-0182), read and written.
//!
//! The cooler answers a request for its status, `0xD0 0x31`, with its fans'
//! speeds and its temperatures (`MsiCoreLiquidController.cs`, lines 241-272).
//! The request asks and sets nothing.
//!
//! # Writing: the cooler's own configuration
//!
//! The cooler regulates its five fans itself, each by a configuration of
//! eight bytes for its duties and eight for its temperatures - a mode, then
//! the points of a curve (`MsiFan.cs`, lines 30-48; the modes in
//! `MsiFanMode.cs`). Both halves are asked for, `0xD0 0x32` and `0xD0 0x33`
//! (lines 274-320), and sent whole, `0xD0 0x40` and `0xD0 0x41` (lines
//! 322-354): [`Configuration`]. A fixed duty is the mode "Custom" with a
//! curve flat at that duty up to 90 degrees and at 100 % from 91 (lines
//! 164-167 and 204-219: `Configuration::fixed`).
//!
//! The template reads the configuration before every write and hands back
//! by setting the mode "Bios" (lines 169-170), whatever was set before.
//! HardwareCockpit reads it before the first write, keeps a fan's sixteen bytes,
//! and plays them back on hand-back instead (ADR-0182, "How each writer
//! hands back"). Whether the cooler keeps a configuration it is sent across
//! a loss of power - in its flash - the template does not say.
//!
//! # What is left out
//!
//! The configured duty the template shows as each fan's control (lines
//! 100-128) is the first point of a configuration the cooler may not be
//! following - in any mode but "Custom" it is a curve's first point, not the
//! duty the fan runs at - and reading it takes a second request,
//! `0xD0 0x32`. The status carries five words the template reads as duties
//! (lines 265-269) and shows nowhere, without a unit. Neither is read: what
//! is offered is what the status says unambiguously.
//!
//! # Taking turns
//!
//! The template takes the lock `Global\Access_USB_Sensors` around each
//! request and its answer (lines 402-438); so does HardwareCockpit, where somebody
//! made it (`crate::controller::guard`).

use crate::controller::{Entry, Quantity, ReportError, entry};
use crate::hid::{Command, Query};

/// USB vendor identifier of the coolers (`MsiConstants.cs`, lines 14-20).
pub const VENDOR_ID: u16 = 0x0DB0;

/// The vendor identifier the S360 MEG carries instead (`MsiConstants.cs`,
/// line 16).
pub const MEG_VENDOR_ID: u16 = 0x1462;

/// Report id of the request and of its answer (`MsiCoreLiquidController.cs`,
/// line 244).
const REPORT_ID: u8 = 0xD0;

/// The status request's second byte, echoed in the answer (lines 245 and
/// 249).
const STATUS: u8 = 0x31;

/// Length of a request and of an answer (line 19).
pub(crate) const REPORT_LENGTH: usize = 64;

/// The status request, padded to the report length.
///
/// A question: the template sends it on every update and reads the
/// answer (lines 45-53 and 241-272); what it writes are the requests `0x40`
/// and `0x41` (lines 322-354), which this module does not know.
pub(crate) fn status_request() -> Query {
    Query::new(crate::controller::padded(
        &[REPORT_ID, STATUS],
        REPORT_LENGTH,
    ))
}

/// The second byte of the request for the fans' duty configuration, echoed
/// in the answer (lines 276-284).
const DUTY_CONFIGURATION: u8 = 0x32;

/// The second byte of the request for their temperature configuration
/// (lines 300-302); the answer echoes it, or `0x32` - the template takes
/// either (line 306).
const TEMPERATURE_CONFIGURATION: u8 = 0x33;

/// The second byte of the command that sends the duty configuration
/// (line 326).
const SET_DUTY_CONFIGURATION: u8 = 0x40;

/// The second byte of the command that sends the temperature configuration
/// (line 343).
const SET_TEMPERATURE_CONFIGURATION: u8 = 0x41;

/// How many fans a configuration has (lines 289-293).
pub const FANS: usize = 5;

/// The length of one fan's half of a configuration: a mode and seven points
/// (`MsiFan.cs`, lines 34-47).
pub const HALF: usize = 8;

/// Where the first fan's half starts in a request or an answer (line 287).
const FIRST: usize = 2;

/// The mode "Custom": the cooler follows the curve it is sent
/// (`MsiFanMode.cs`, line 61; set at lines 166-167).
const CUSTOM: u8 = 3;

/// The request for the fans' duty configuration (lines 276-278): a
/// question, read before the first write; the write is another request,
/// [`Configuration::commands`].
pub(crate) fn duty_configuration_request() -> Query {
    Query::new(crate::controller::padded(
        &[REPORT_ID, DUTY_CONFIGURATION],
        REPORT_LENGTH,
    ))
}

/// The request for their temperature configuration (lines 300-302).
pub(crate) fn temperature_configuration_request() -> Query {
    Query::new(crate::controller::padded(
        &[REPORT_ID, TEMPERATURE_CONFIGURATION],
        REPORT_LENGTH,
    ))
}

/// Whether a report answers the request for the duty configuration
/// (line 282).
pub(crate) fn answers_duty_configuration(report: &[u8]) -> bool {
    report.get(1) == Some(&DUTY_CONFIGURATION)
}

/// Whether a report answers the request for the temperature configuration:
/// its echo, or `0x32`, as the template takes it (line 306).
pub(crate) fn answers_temperature_configuration(report: &[u8]) -> bool {
    matches!(
        report.get(1),
        Some(&TEMPERATURE_CONFIGURATION | &DUTY_CONFIGURATION)
    )
}

/// One fan's configuration: eight bytes of duties, eight of temperatures,
/// each a mode and seven points (`MsiFan.cs`, lines 22-27 and 30-48).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FanConfiguration {
    /// The duty half: the mode, then the duty of each point in percent.
    pub duty: [u8; HALF],
    /// The temperature half: its own mode byte, then each point's
    /// temperature in degrees.
    pub temperature: [u8; HALF],
}

/// The cooler's configuration of all five fans, as asked for and as sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Configuration {
    /// Each fan's, in the template's order (lines 289-293).
    pub fans: [FanConfiguration; FANS],
}

impl Configuration {
    /// The configuration two answers carry - the duty half's and the
    /// temperature half's, report id first (lines 287-293 and 311-317);
    /// `None` where either is too short or answers something else.
    pub(crate) fn of(duty: &[u8], temperature: &[u8]) -> Option<Self> {
        if !answers_duty_configuration(duty) || !answers_temperature_configuration(temperature) {
            return None;
        }
        let half = |report: &[u8], fan: usize| -> Option<[u8; HALF]> {
            let at = FIRST + HALF * fan;
            let mut bytes = [0u8; HALF];
            bytes.copy_from_slice(report.get(at..at + HALF)?);
            Some(bytes)
        };
        let mut fans = [FanConfiguration {
            duty: [0; HALF],
            temperature: [0; HALF],
        }; FANS];
        for (fan, slot) in fans.iter_mut().enumerate() {
            *slot = FanConfiguration {
                duty: half(duty, fan)?,
                temperature: half(temperature, fan)?,
            };
        }
        Some(Self { fans })
    }

    /// One fan's configuration; `None` past the fifth.
    pub fn fan(&self, fan: usize) -> Option<FanConfiguration> {
        self.fans.get(fan).copied()
    }

    /// Sets one fan's configuration to what it was - a hand-back.
    pub(crate) fn set(&mut self, fan: usize, held: FanConfiguration) {
        if let Some(slot) = self.fans.get_mut(fan) {
            *slot = held;
        }
    }

    /// Sets one fan to a fixed duty, as the template does (lines 164-167 and
    /// 193-219): the mode "Custom", the duty at nought and at 90 degrees, and
    /// 100 % at 91 and 95 degrees - "failsafe to prevent fan from stopping at
    /// high temperatures if user sets low duty" (line 211). The other points
    /// and the temperature half's mode stay as they were. A duty above 100
    /// is 100 (lines 199-202).
    pub(crate) fn fixed(&mut self, fan: usize, duty: u8) {
        let Some(slot) = self.fans.get_mut(fan) else {
            return;
        };
        let duty = duty.min(100);
        slot.duty[0] = CUSTOM;
        // The first four points after the mode, in both halves.
        let points = slot
            .duty
            .iter_mut()
            .skip(1)
            .zip(slot.temperature.iter_mut().skip(1));
        for ((duty_point, degrees_point), (percent, degrees)) in
            points.zip([(duty, 0), (duty, 90), (100, 91), (100, 95)])
        {
            *duty_point = percent;
            *degrees_point = degrees;
        }
    }

    /// The two commands that send it whole: the duty half, `0xD0 0x40`, and
    /// the temperature half, `0xD0 0x41` (lines 322-354), each padded to the
    /// report length.
    pub(crate) fn commands(&self) -> [Command; 2] {
        let build = |second: u8, half: fn(&FanConfiguration) -> [u8; HALF]| {
            let mut bytes = crate::controller::padded(&[REPORT_ID, second], REPORT_LENGTH);
            // Five halves of eight from the third byte: up to byte 42 of 64.
            let places = bytes.get_mut(FIRST..).unwrap_or_default().chunks_mut(HALF);
            for (place, configuration) in places.zip(&self.fans) {
                if let Some(place) = place.get_mut(..HALF) {
                    place.copy_from_slice(&half(configuration));
                }
            }
            Command::new(bytes)
        };
        [
            build(SET_DUTY_CONFIGURATION, |fan| fan.duty),
            build(SET_TEMPERATURE_CONFIGURATION, |fan| fan.temperature),
        ]
    }
}

/// What the status carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    /// A fan's speed, a little endian word at `2 + 2 n`.
    Speed(usize),
    /// The inlet's whole degrees, the byte at 12.
    Inlet,
    /// The liquid's whole degrees, the byte at 14 - "Liquid_Temp" in the
    /// maker's words (line 87).
    Liquid,
    /// An external probe, a word at 16 or 18; 125 with nothing connected
    /// (lines 88-89).
    Probe(usize),
}

use Quantity::{Speed, Temperature};

/// The S360's fans: the radiator's, the pump's own fan and the pump
/// (`MsiCoreLiquidController.cs`, lines 71-76).
const S360: &[Entry<Field>] = &[
    entry("temp/inlet", "Inlet", Temperature, Field::Inlet),
    entry("temp/liquid", "Liquid", Temperature, Field::Liquid),
    entry("temp/0", "Sensor 1", Temperature, Field::Probe(16)),
    entry("temp/1", "Sensor 2", Temperature, Field::Probe(18)),
    entry("fan/0", "Radiator Fan", Speed, Field::Speed(0)),
    entry("fan/3", "Pump Fan", Speed, Field::Speed(3)),
    entry("fan/4", "Pump", Speed, Field::Speed(4)),
];

/// Every other model: five fans by number, as the template names them
/// (lines 77-84).
const OTHERS: &[Entry<Field>] = &[
    entry("temp/inlet", "Inlet", Temperature, Field::Inlet),
    entry("temp/liquid", "Liquid", Temperature, Field::Liquid),
    entry("temp/0", "Sensor 1", Temperature, Field::Probe(16)),
    entry("temp/1", "Sensor 2", Temperature, Field::Probe(18)),
    entry("fan/0", "Fan 1", Speed, Field::Speed(0)),
    entry("fan/1", "Fan 2", Speed, Field::Speed(1)),
    entry("fan/2", "Fan 3", Speed, Field::Speed(2)),
    entry("fan/3", "Fan 4", Speed, Field::Speed(3)),
    entry("fan/4", "Fan 5", Speed, Field::Speed(4)),
];

fn table(s360: bool) -> &'static [Entry<Field>] {
    if s360 { S360 } else { OTHERS }
}

/// A cooler's sensors, in the order [`decode`] fills them.
pub(crate) fn sensors(s360: bool) -> Vec<crate::controller::Sensor> {
    crate::controller::sensors_of(table(s360))
}

/// Whether a report answers the status request (line 249).
pub(crate) fn is_status(report: &[u8]) -> bool {
    report.get(1) == Some(&STATUS)
}

/// Decodes the answer to the status request, report id first.
pub(crate) fn decode(
    s360: bool,
    report: &[u8],
    out: &mut [Option<f32>],
) -> Result<(), ReportError> {
    const NEED: usize = 20;
    if report.len() < NEED {
        return Err(ReportError::TooShort {
            got: report.len(),
            need: NEED,
        });
    }
    if !is_status(report) {
        return Err(ReportError::WrongReport {
            got: report.get(1).copied().unwrap_or_default(),
            expected: STATUS,
        });
    }
    let word = |at: usize| crate::controller::pair(report, at).map(u16::from_le_bytes);
    crate::controller::fill(table(s360), out, |how| match *how {
        Field::Speed(fan) => word(2 + 2 * fan).map(f32::from),
        Field::Inlet => report.get(12).map(|degrees| f32::from(*degrees)),
        Field::Liquid => report.get(14).map(|degrees| f32::from(*degrees)),
        Field::Probe(at) => word(at).filter(|raw| *raw != 125).map(f32::from),
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status() -> Vec<u8> {
        let mut report = vec![0u8; REPORT_LENGTH];
        report[0] = REPORT_ID;
        report[1] = STATUS;
        for (fan, speed) in [1200u16, 1210, 1220, 1500, 2800].into_iter().enumerate() {
            report[2 + 2 * fan..4 + 2 * fan].copy_from_slice(&speed.to_le_bytes());
        }
        report[12] = 27;
        report[14] = 33;
        report[16..18].copy_from_slice(&125u16.to_le_bytes());
        report[18..20].copy_from_slice(&41u16.to_le_bytes());
        report
    }

    #[test]
    fn an_s360_names_its_pump_and_its_radiator() {
        let sensors = sensors(true);
        let mut values = vec![None; sensors.len()];
        decode(true, &status(), &mut values).expect("decodes");
        let named: Vec<(&str, Option<f32>)> = sensors
            .iter()
            .map(|sensor| sensor.name)
            .zip(values.iter().copied())
            .collect();
        assert_eq!(
            named,
            vec![
                ("Inlet", Some(27.0)),
                ("Liquid", Some(33.0)),
                ("Sensor 1", None),
                ("Sensor 2", Some(41.0)),
                ("Radiator Fan", Some(1200.0)),
                ("Pump Fan", Some(1500.0)),
                ("Pump", Some(2800.0)),
            ]
        );
    }

    #[test]
    fn another_model_reads_five_fans_by_number() {
        let sensors = sensors(false);
        let mut values = vec![None; sensors.len()];
        decode(false, &status(), &mut values).expect("decodes");
        assert_eq!(sensors.len(), 9);
        assert_eq!(values[8], Some(2800.0), "fan/4");
        assert_eq!(sensors[8].key, "fan/4");
    }

    #[test]
    fn an_answer_to_another_request_is_refused() {
        let mut report = status();
        report[1] = 0x32;
        let mut values = vec![None; 9];
        assert!(matches!(
            decode(false, &report, &mut values),
            Err(ReportError::WrongReport { got: 0x32, .. })
        ));
    }

    /// The two answers of a cooler whose fans run their own curves: the
    /// mode "Game" (2) on every fan, points of the fan's number.
    fn configured() -> (Vec<u8>, Vec<u8>) {
        let mut duty = vec![0u8; REPORT_LENGTH];
        duty[0] = REPORT_ID;
        duty[1] = 0x32;
        let mut temperature = vec![0u8; REPORT_LENGTH];
        temperature[0] = REPORT_ID;
        temperature[1] = 0x33;
        for (fan, number) in (0..FANS).zip(0u8..) {
            let at = 2 + 8 * fan;
            duty[at] = 2;
            temperature[at] = 7;
            for point in 1u8..8 {
                let index = at + usize::from(point);
                duty[index] = 20 + 10 * number + point;
                temperature[index] = 30 + 5 * point;
            }
        }
        (duty, temperature)
    }

    #[test]
    fn the_configuration_requests_are_the_template_s_questions() {
        // Lines 276-278 and 300-302; the writes are 0x40 and 0x41.
        assert_eq!(&duty_configuration_request().bytes()[..2], &[0xD0, 0x32]);
        assert_eq!(
            &temperature_configuration_request().bytes()[..2],
            &[0xD0, 0x33]
        );
        for request in [
            duty_configuration_request(),
            temperature_configuration_request(),
        ] {
            assert!(request.bytes()[2..].iter().all(|byte| *byte == 0));
            assert_eq!(request.bytes().len(), REPORT_LENGTH);
        }
    }

    #[test]
    fn a_configuration_read_plays_back_as_the_same_bytes() {
        // Lines 287-293 read eight bytes per fan from byte 2; lines 328-334
        // write them back from byte 2. What is read and sent unchanged is
        // what was there.
        let (duty, temperature) = configured();
        let read = Configuration::of(&duty, &temperature).expect("read");
        let [duties, temperatures] = read.commands();
        assert_eq!(&duties.bytes()[..2], &[0xD0, 0x40]);
        assert_eq!(&temperatures.bytes()[..2], &[0xD0, 0x41]);
        assert_eq!(&duties.bytes()[2..42], &duty[2..42]);
        assert_eq!(&temperatures.bytes()[2..42], &temperature[2..42]);
        assert!(duties.bytes()[42..].iter().all(|byte| *byte == 0));
        assert_eq!(duties.bytes().len(), REPORT_LENGTH);
    }

    #[test]
    fn a_fixed_duty_is_the_template_s_flat_curve_with_its_failsafe() {
        let (duty, temperature) = configured();
        let mut configuration = Configuration::of(&duty, &temperature).expect("read");
        configuration.fixed(4, 70);
        let fan = configuration.fan(4).expect("five fans");
        // Mode "Custom", 70 % at 0 and 90 degrees, 100 % at 91 and 95; the
        // last three points and the temperature half's mode as they were.
        assert_eq!(fan.duty, [3, 70, 70, 100, 100, 65, 66, 67]);
        assert_eq!(fan.temperature, [7, 0, 90, 91, 95, 55, 60, 65]);
        // The other fans untouched.
        assert_eq!(
            configuration.fan(0),
            Configuration::of(&duty, &temperature).expect("read").fan(0)
        );
        // Above 100 is 100.
        configuration.fixed(0, 180);
        assert_eq!(configuration.fan(0).expect("a fan").duty[1], 100);
    }

    #[test]
    fn a_fan_handed_back_has_its_sixteen_bytes_again() {
        let (duty, temperature) = configured();
        let found = Configuration::of(&duty, &temperature).expect("read");
        let held = found.fan(2).expect("a fan");
        let mut configuration = found;
        configuration.fixed(2, 40);
        assert_ne!(configuration, found);
        configuration.set(2, held);
        assert_eq!(configuration, found);
    }

    #[test]
    fn an_answer_to_another_question_is_no_configuration() {
        let (duty, temperature) = configured();
        let mut status = duty.clone();
        status[1] = 0x31;
        assert_eq!(Configuration::of(&status, &temperature), None);
        assert_eq!(Configuration::of(&duty[..20], &temperature), None);
        // The temperature half may echo 0x32 (line 306).
        let mut echoed = temperature.clone();
        echoed[1] = 0x32;
        assert!(Configuration::of(&duty, &echoed).is_some());
    }

    #[test]
    fn the_status_request_is_the_template_s_and_no_write() {
        // A write would be 0x40 or 0x41 in the second byte (lines 326 and
        // 343); the request is 0x31 and padding.
        let request = status_request();
        assert_eq!(&request.bytes()[..2], &[0xD0, 0x31]);
        assert!(request.bytes()[2..].iter().all(|byte| *byte == 0));
        assert_eq!(request.bytes().len(), REPORT_LENGTH);
    }
}
