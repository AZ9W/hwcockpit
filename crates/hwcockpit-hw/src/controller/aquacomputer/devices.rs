// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Ported from LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>),
// LibreHardwareMonitorLib/Hardware/Controller/AquaComputer/: D5Next.cs,
// Octo.cs, Quadro.cs, Farbwerk.cs, Farbwerk360.cs, HighFlowNext.cs,
// AquastreamUltimate.cs, AquastreamXT.cs, MPS.cs and AquaComputerGroup.cs.
// Copyright (C) LibreHardwareMonitor and Contributors.

//! The Aqua Computer devices other than the Aquaero (ADR-0182).
//!
//! Each one but two pushes a status report, report id 1, and its readings sit
//! in it as big endian words at offsets the template names; the Aquastream XT
//! and the MPS hand theirs over in a feature report, little endian. Nothing
//! is sent to any of them: reading a feature report is the device handing
//! over what it holds.
//!
//! # Status
//!
//! From tables (ADR-0014), measured on nothing - no such device is at hand.
//! Every offset and divisor is the template's, tested here against reports
//! built from them and nothing else. The Octo and the Quadro report voltage,
//! current and power per fan channel, so their reading proves itself on the
//! first machine they are found on: P = U · I holds or the map is wrong
//! ([`crate::controller::self_check`], the Aquaero's proof in ADR-0015).
//!
//! # What is left out
//!
//! What has no kind of sensor in HardwareCockpit - the Farbwerks' colours, the High
//! Flow Next's water quality, conductivity and alarms, the Aquastream
//! Ultimate's pressure - and what the template itself marks as untested or
//! unknown on the Aquastream XT (`AquastreamXT.cs`, lines 137-155): the
//! external fan's speed, its temperature and the external probe, the pump's
//! flow and its maximum frequency.

use crate::controller::{Entry, Quantity, ReportError, entry};

/// Which device, for the tables below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    /// D5 Next pump (`AquaComputerGroup.cs`, line 29: `0xF00E`).
    D5Next,
    /// Octo fan controller (line 72: `0xF011`).
    Octo,
    /// Quadro fan controller (line 56: `0xF00D`).
    Quadro,
    /// Farbwerk lighting controller with temperature inputs (line 80:
    /// `0xF00A`).
    Farbwerk,
    /// Farbwerk 360 (line 89: `0xF010`).
    Farbwerk360,
    /// High Flow Next flow sensor (line 98: `0xF012`).
    HighFlowNext,
    /// Aquastream Ultimate pump (line 64: `0xF00B`).
    AquastreamUltimate,
    /// Aquastream XT pump (line 37: `0xF0B6`).
    AquastreamXt,
    /// MPS flow sensor (line 47: `0xF003`).
    Mps,
}

/// Report id of the pushed status report.
///
/// `D5Next.cs`, line 17 ("ID 1; Length 158; INPUT"); `Farbwerk.cs`,
/// lines 93-96, refuses any other first byte.
pub(crate) const STATUS_REPORT_ID: u8 = 0x01;

/// Feature report the Aquastream XT is read through (`AquastreamXT.cs`,
/// lines 125-135).
pub(crate) const XT_FEATURE_ID: u8 = 0x04;

/// Feature report the MPS is read through (`MPS.cs`, line 17).
pub(crate) const MPS_FEATURE_ID: u8 = 0x02;

/// Length of either feature report, report id included (`AquastreamXT.cs`,
/// line 23; `MPS.cs`, line 20).
pub(crate) const FEATURE_LENGTH: usize = 64;

/// How a big endian word of the status report becomes a value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Word {
    /// Offset of the high byte, report id included.
    offset: usize,
    /// Counts per unit.
    divisor: f32,
    /// What says that nothing is connected.
    marker: Marker,
}

/// The marker of an input with nothing connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marker {
    /// None: every value is a value.
    None,
    /// A high byte of `0x7F` - the template's `GetConvertedValue` on the
    /// Octo, the Quadro and the Aquastream Ultimate (`Octo.cs`,
    /// lines 180-186).
    HighByte,
    /// The word `0x7FFF`, as the Farbwerks and the High Flow Next's external
    /// probe say it (`Farbwerk.cs`, line 22; `HighFlowNext.cs`,
    /// lines 91-102).
    Word,
}

const fn word(offset: usize, divisor: f32) -> Word {
    Word {
        offset,
        divisor,
        marker: Marker::None,
    }
}

const fn checked(offset: usize, divisor: f32) -> Word {
    Word {
        offset,
        divisor,
        marker: Marker::HighByte,
    }
}

const fn probe(offset: usize) -> Word {
    Word {
        offset,
        divisor: 100.0,
        marker: Marker::Word,
    }
}

use Quantity::{Current, Duty, Flow, Power, Speed, Temperature, Voltage};

/// `D5Next.cs`, lines 96-107.
const D5_NEXT: &[Entry<Word>] = &[
    entry("temp/liquid", "Water", Temperature, word(87, 100.0)),
    entry("fan/pump", "Pump", Speed, word(116, 1.0)),
    entry("fan/0", "Fan", Speed, word(103, 1.0)),
    entry("pwm/pump", "Pump", Duty, word(108, 100.0)),
    entry("pwm/0", "Fan", Duty, word(95, 100.0)),
    entry("flow/0", "Virtual Flow", Flow, word(89, 10.0)),
    entry("volt/pump", "Pump", Voltage, word(110, 100.0)),
    entry("volt/0", "Fan", Voltage, word(97, 100.0)),
    entry("volt/5v", "+5V", Voltage, word(57, 100.0)),
    entry("volt/12v", "+12V", Voltage, word(55, 100.0)),
    entry("power/pump", "Pump", Power, word(114, 100.0)),
    entry("power/0", "Fan", Power, word(101, 100.0)),
];

/// `Octo.cs`, lines 90-130 and the offsets of lines 133-178: a fan
/// channel's block is 13 bytes, voltage, current, power and speed in that
/// order.
const OCTO: &[Entry<Word>] = &[
    entry("temp/0", "Temperature 1", Temperature, checked(61, 100.0)),
    entry("temp/1", "Temperature 2", Temperature, checked(63, 100.0)),
    entry("temp/2", "Temperature 3", Temperature, checked(65, 100.0)),
    entry("temp/3", "Temperature 4", Temperature, checked(67, 100.0)),
    entry("fan/0", "Fan 1", Speed, checked(133, 1.0)),
    entry("fan/1", "Fan 2", Speed, checked(146, 1.0)),
    entry("fan/2", "Fan 3", Speed, checked(159, 1.0)),
    entry("fan/3", "Fan 4", Speed, checked(172, 1.0)),
    entry("fan/4", "Fan 5", Speed, checked(185, 1.0)),
    entry("fan/5", "Fan 6", Speed, checked(198, 1.0)),
    entry("fan/6", "Fan 7", Speed, checked(211, 1.0)),
    entry("fan/7", "Fan 8", Speed, checked(224, 1.0)),
    entry("volt/in", "Input", Voltage, checked(117, 100.0)),
    entry("volt/0", "Fan 1", Voltage, checked(127, 100.0)),
    entry("volt/1", "Fan 2", Voltage, checked(140, 100.0)),
    entry("volt/2", "Fan 3", Voltage, checked(153, 100.0)),
    entry("volt/3", "Fan 4", Voltage, checked(166, 100.0)),
    entry("volt/4", "Fan 5", Voltage, checked(179, 100.0)),
    entry("volt/5", "Fan 6", Voltage, checked(192, 100.0)),
    entry("volt/6", "Fan 7", Voltage, checked(205, 100.0)),
    entry("volt/7", "Fan 8", Voltage, checked(218, 100.0)),
    entry("current/0", "Fan 1", Current, checked(129, 1000.0)),
    entry("current/1", "Fan 2", Current, checked(142, 1000.0)),
    entry("current/2", "Fan 3", Current, checked(155, 1000.0)),
    entry("current/3", "Fan 4", Current, checked(168, 1000.0)),
    entry("current/4", "Fan 5", Current, checked(181, 1000.0)),
    entry("current/5", "Fan 6", Current, checked(194, 1000.0)),
    entry("current/6", "Fan 7", Current, checked(207, 1000.0)),
    entry("current/7", "Fan 8", Current, checked(220, 1000.0)),
    entry("power/0", "Fan 1", Power, checked(131, 100.0)),
    entry("power/1", "Fan 2", Power, checked(144, 100.0)),
    entry("power/2", "Fan 3", Power, checked(157, 100.0)),
    entry("power/3", "Fan 4", Power, checked(170, 100.0)),
    entry("power/4", "Fan 5", Power, checked(183, 100.0)),
    entry("power/5", "Fan 6", Power, checked(196, 100.0)),
    entry("power/6", "Fan 7", Power, checked(209, 100.0)),
    entry("power/7", "Fan 8", Power, checked(222, 100.0)),
];

/// `Quadro.cs`, lines 97-124 and the offsets of lines 130-160: the same
/// 13-byte blocks as the Octo's, and a flow sensor.
const QUADRO: &[Entry<Word>] = &[
    entry("temp/0", "Temperature 1", Temperature, checked(52, 100.0)),
    entry("temp/1", "Temperature 2", Temperature, checked(54, 100.0)),
    entry("temp/2", "Temperature 3", Temperature, checked(56, 100.0)),
    entry("temp/3", "Temperature 4", Temperature, checked(58, 100.0)),
    entry("fan/0", "Fan 1", Speed, checked(120, 1.0)),
    entry("fan/1", "Fan 2", Speed, checked(133, 1.0)),
    entry("fan/2", "Fan 3", Speed, checked(146, 1.0)),
    entry("fan/3", "Fan 4", Speed, checked(159, 1.0)),
    entry("flow/0", "Flow", Flow, checked(110, 10.0)),
    entry("volt/in", "Input", Voltage, checked(108, 100.0)),
    entry("volt/0", "Fan 1", Voltage, checked(114, 100.0)),
    entry("volt/1", "Fan 2", Voltage, checked(127, 100.0)),
    entry("volt/2", "Fan 3", Voltage, checked(140, 100.0)),
    entry("volt/3", "Fan 4", Voltage, checked(153, 100.0)),
    entry("current/0", "Fan 1", Current, checked(116, 1000.0)),
    entry("current/1", "Fan 2", Current, checked(129, 1000.0)),
    entry("current/2", "Fan 3", Current, checked(142, 1000.0)),
    entry("current/3", "Fan 4", Current, checked(155, 1000.0)),
    entry("power/0", "Fan 1", Power, checked(118, 100.0)),
    entry("power/1", "Fan 2", Power, checked(131, 100.0)),
    entry("power/2", "Fan 3", Power, checked(144, 100.0)),
    entry("power/3", "Fan 4", Power, checked(157, 100.0)),
];

/// `Farbwerk.cs`, lines 17-18 and 100-110: four probes from offset
/// 27 + 20.
const FARBWERK: &[Entry<Word>] = &[
    entry("temp/0", "Temperature 1", Temperature, probe(47)),
    entry("temp/1", "Temperature 2", Temperature, probe(49)),
    entry("temp/2", "Temperature 3", Temperature, probe(51)),
    entry("temp/3", "Temperature 4", Temperature, probe(53)),
];

/// `Farbwerk360.cs`, lines 17-18 and 99-109: from offset 30 + 20.
const FARBWERK_360: &[Entry<Word>] = &[
    entry("temp/0", "Temperature 1", Temperature, probe(50)),
    entry("temp/1", "Temperature 2", Temperature, probe(52)),
    entry("temp/2", "Temperature 3", Temperature, probe(54)),
    entry("temp/3", "Temperature 4", Temperature, probe(56)),
];

/// `HighFlowNext.cs`, lines 88-123. The dissipated power is the device's
/// own reckoning and needs the external probe (lines 109-118); it is
/// whole watts.
const HIGH_FLOW_NEXT: &[Entry<Word>] = &[
    entry("temp/liquid", "Water", Temperature, word(85, 100.0)),
    entry("temp/external", "External", Temperature, probe(87)),
    entry("flow/0", "Flow", Flow, word(81, 10.0)),
    entry("power/dissipated", "Dissipated", Power, word(91, 1.0)),
    entry("volt/vcc", "VCC", Voltage, word(97, 100.0)),
    entry("volt/usb", "VCC USB", Voltage, word(99, 100.0)),
];

/// `AquastreamUltimate.cs`, lines 91-107. The fan's block starts at
/// `0x41`: current, voltage, power and speed two bytes apart. The flow is
/// taken as it comes, without a divisor (line 106).
const AQUASTREAM_ULTIMATE: &[Entry<Word>] = &[
    entry("temp/liquid", "Coolant", Temperature, checked(0x2D, 100.0)),
    entry(
        "temp/external",
        "External",
        Temperature,
        checked(0x2F, 100.0),
    ),
    entry("fan/pump", "Pump", Speed, checked(0x51, 1.0)),
    entry("fan/0", "Fan", Speed, checked(0x47, 1.0)),
    entry("flow/0", "Flow", Flow, checked(0x37, 1.0)),
    entry("volt/pump", "Pump", Voltage, checked(0x3D, 100.0)),
    entry("volt/0", "Fan", Voltage, checked(0x43, 100.0)),
    entry("current/pump", "Pump", Current, checked(0x53, 1000.0)),
    entry("current/0", "Fan", Current, checked(0x41, 1000.0)),
    entry("power/pump", "Pump", Power, checked(0x55, 100.0)),
    entry("power/0", "Fan", Power, checked(0x45, 100.0)),
];

/// What the Aquastream XT's feature report carries that the template marks
/// as tested (`AquastreamXT.cs`, lines 141-157).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Xt {
    /// The water temperature, hundredths of a degree at 17.
    Water,
    /// The pump's speed, from the period of its frequency at 19.
    PumpSpeed,
    /// The pump's voltage, sixty-firsts of a volt at 9.
    PumpVoltage,
    /// The pump's power: its voltage times the word at 11, over 625.
    PumpPower,
    /// The external fan's voltage, sixty-firsts of a volt at 7.
    FanVoltage,
    /// The external fan's duty, the byte at 31 out of 255.
    FanDuty,
}

const AQUASTREAM_XT: &[Entry<Xt>] = &[
    entry("temp/liquid", "Water", Temperature, Xt::Water),
    entry("fan/pump", "Pump", Speed, Xt::PumpSpeed),
    entry("pwm/0", "External Fan", Duty, Xt::FanDuty),
    entry("volt/pump", "Pump", Voltage, Xt::PumpVoltage),
    entry("volt/0", "External Fan", Voltage, Xt::FanVoltage),
    entry("power/pump", "Pump", Power, Xt::PumpPower),
];

/// What the MPS's feature report carries (`MPS.cs`, lines 14-16 and
/// 93-106), little endian.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mps {
    /// Tenths of a litre an hour at 35.
    Flow,
    /// The external probe at 43, `0x7FFF` with nothing connected.
    External,
    /// The water at 45.
    Water,
}

const MPS: &[Entry<Mps>] = &[
    entry("temp/liquid", "Water", Temperature, Mps::Water),
    entry("temp/external", "External", Temperature, Mps::External),
    entry("flow/0", "Flow", Flow, Mps::Flow),
];

impl Device {
    /// The pushed table of this device, or `None` for the two that are read
    /// through a feature report.
    fn pushed(self) -> Option<&'static [Entry<Word>]> {
        match self {
            Self::D5Next => Some(D5_NEXT),
            Self::Octo => Some(OCTO),
            Self::Quadro => Some(QUADRO),
            Self::Farbwerk => Some(FARBWERK),
            Self::Farbwerk360 => Some(FARBWERK_360),
            Self::HighFlowNext => Some(HIGH_FLOW_NEXT),
            Self::AquastreamUltimate => Some(AQUASTREAM_ULTIMATE),
            Self::AquastreamXt | Self::Mps => None,
        }
    }

    /// The feature report this device is read through, where it is read
    /// that way.
    pub(crate) fn feature(self) -> Option<u8> {
        match self {
            Self::AquastreamXt => Some(XT_FEATURE_ID),
            Self::Mps => Some(MPS_FEATURE_ID),
            _ => None,
        }
    }

    /// Its sensors, in the order [`Device::decode`] fills them.
    pub(crate) fn sensors(self) -> Vec<crate::controller::Sensor> {
        match self {
            Self::AquastreamXt => crate::controller::sensors_of(AQUASTREAM_XT),
            Self::Mps => crate::controller::sensors_of(MPS),
            other => other
                .pushed()
                .map(crate::controller::sensors_of)
                .unwrap_or_default(),
        }
    }

    /// Decodes a report as the template counts it - the report id first.
    pub(crate) fn decode(self, report: &[u8], out: &mut [Option<f32>]) -> Result<(), ReportError> {
        match self {
            Self::AquastreamXt => decode_xt(report, out),
            Self::Mps => decode_mps(report, out),
            other => decode_pushed(other.pushed().unwrap_or_default(), report, out),
        }
    }
}

/// The highest offset a table reads, plus the word.
fn length_of(table: &[Entry<Word>]) -> usize {
    table
        .iter()
        .map(|entry| entry.how.offset + 2)
        .max()
        .unwrap_or(1)
}

fn big(report: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_be_bytes([
        *report.get(offset)?,
        *report.get(offset + 1)?,
    ]))
}

fn little(report: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes([
        *report.get(offset)?,
        *report.get(offset + 1)?,
    ]))
}

fn decode_pushed(
    table: &[Entry<Word>],
    report: &[u8],
    out: &mut [Option<f32>],
) -> Result<(), ReportError> {
    let need = length_of(table);
    if report.len() < need {
        return Err(ReportError::TooShort {
            got: report.len(),
            need,
        });
    }
    let first = report.first().copied().unwrap_or_default();
    if first != STATUS_REPORT_ID {
        return Err(ReportError::WrongReport {
            got: first,
            expected: STATUS_REPORT_ID,
        });
    }
    crate::controller::fill(table, out, |how| {
        let raw = big(report, how.offset)?;
        let unconnected = match how.marker {
            Marker::None => false,
            Marker::HighByte => raw >> 8 == 0x7F,
            Marker::Word => raw == 0x7FFF,
        };
        (!unconnected).then(|| f32::from(raw) / how.divisor)
    });
    Ok(())
}

/// Checks the length and the report id of a feature report.
fn feature_report(report: &[u8], id: u8) -> Result<(), ReportError> {
    if report.len() < FEATURE_LENGTH {
        return Err(ReportError::TooShort {
            got: report.len(),
            need: FEATURE_LENGTH,
        });
    }
    let first = report.first().copied().unwrap_or_default();
    if first == id {
        Ok(())
    } else {
        Err(ReportError::WrongReport {
            got: first,
            expected: id,
        })
    }
}

fn decode_xt(report: &[u8], out: &mut [Option<f32>]) -> Result<(), ReportError> {
    feature_report(report, XT_FEATURE_ID)?;
    let pump_volts = little(report, 9).map(|raw| f32::from(raw) / 61.0);
    crate::controller::fill(AQUASTREAM_XT, out, |how| match how {
        Xt::Water => little(report, 17).map(|raw| f32::from(raw) / 100.0),
        Xt::PumpVoltage => pump_volts,
        Xt::FanVoltage => little(report, 7).map(|raw| f32::from(raw) / 61.0),
        // A signed word: `BitConverter.ToInt16` (line 143).
        Xt::PumpPower => {
            let current = little(report, 11).map(|raw| f32::from(raw.cast_signed()))?;
            pump_volts.map(|volts| volts * current / 625.0)
        }
        // 750 000 over the period is the frequency, sixty times that the
        // speed (lines 149-150). A period of nought or less is no speed.
        Xt::PumpSpeed => {
            let period = little(report, 19)?.cast_signed();
            (period > 0).then(|| 750_000.0 / f32::from(period) * 60.0)
        }
        Xt::FanDuty => report.get(31).map(|raw| 100.0 / 255.0 * f32::from(*raw)),
    });
    Ok(())
}

fn decode_mps(report: &[u8], out: &mut [Option<f32>]) -> Result<(), ReportError> {
    feature_report(report, MPS_FEATURE_ID)?;
    crate::controller::fill(MPS, out, |how| match how {
        Mps::Flow => little(report, 35).map(|raw| f32::from(raw) / 10.0),
        Mps::External => little(report, 43)
            .filter(|raw| *raw != 0x7FFF)
            .map(|raw| f32::from(raw) / 100.0),
        Mps::Water => little(report, 45).map(|raw| f32::from(raw) / 100.0),
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::{Sensor, self_check};

    /// A status report of `length` bytes with the right id.
    fn status(length: usize) -> Vec<u8> {
        let mut report = vec![0u8; length];
        report[0] = STATUS_REPORT_ID;
        report
    }

    fn put(report: &mut [u8], offset: usize, value: u16) {
        report[offset..offset + 2].copy_from_slice(&value.to_be_bytes());
    }

    fn put_le(report: &mut [u8], offset: usize, value: u16) {
        report[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    /// The value of the sensor with this key.
    fn at(sensors: &[Sensor], values: &[Option<f32>], key: &str) -> Option<f32> {
        let index = sensors
            .iter()
            .position(|sensor| sensor.key == key)
            .unwrap_or_else(|| panic!("no sensor {key}"));
        values[index]
    }

    fn decoded(device: Device, report: &[u8]) -> (Vec<Sensor>, Vec<Option<f32>>) {
        let sensors = device.sensors();
        let mut values = vec![None; sensors.len()];
        device.decode(report, &mut values).expect("decodes");
        (sensors, values)
    }

    fn close(value: Option<f32>, expected: f32) -> bool {
        value.is_some_and(|value| (value - expected).abs() < 0.001)
    }

    #[test]
    fn a_d5_next_report_reads_at_the_template_s_offsets() {
        let mut report = status(158);
        put(&mut report, 87, 3125);
        put(&mut report, 116, 2400);
        put(&mut report, 103, 900);
        put(&mut report, 108, 5000);
        put(&mut report, 95, 4250);
        put(&mut report, 89, 1234);
        put(&mut report, 110, 1200);
        put(&mut report, 57, 501);
        put(&mut report, 55, 1203);
        put(&mut report, 114, 655);
        let (sensors, values) = decoded(Device::D5Next, &report);
        assert!(close(at(&sensors, &values, "temp/liquid"), 31.25));
        assert!(close(at(&sensors, &values, "fan/pump"), 2400.0));
        assert!(close(at(&sensors, &values, "fan/0"), 900.0));
        assert!(close(at(&sensors, &values, "pwm/pump"), 50.0));
        assert!(close(at(&sensors, &values, "pwm/0"), 42.5));
        assert!(close(at(&sensors, &values, "flow/0"), 123.4));
        assert!(close(at(&sensors, &values, "volt/pump"), 12.0));
        assert!(close(at(&sensors, &values, "volt/5v"), 5.01));
        assert!(close(at(&sensors, &values, "volt/12v"), 12.03));
        assert!(close(at(&sensors, &values, "power/pump"), 6.55));
    }

    /// An Octo report with every channel's U, I and P set so that
    /// P = U · I, at the template's offsets.
    fn octo() -> Vec<u8> {
        let mut report = status(1025);
        put(&mut report, 61, 2875);
        put(&mut report, 63, 0x7FFF);
        put(&mut report, 65, 0x7FFF);
        put(&mut report, 67, 0x7FFF);
        put(&mut report, 117, 1210);
        for channel in 0..8 {
            let block = 127 + 13 * channel;
            put(&mut report, block, 1200); // 12.00 V
            put(&mut report, block + 2, 150); // 0.150 A
            put(&mut report, block + 4, 180); // 1.80 W
            put(
                &mut report,
                block + 6,
                1100 + 10 * u16::try_from(channel).expect("small"),
            );
        }
        report
    }

    #[test]
    fn an_octo_report_reads_at_the_template_s_offsets() {
        let (sensors, values) = decoded(Device::Octo, &octo());
        assert!(close(at(&sensors, &values, "temp/0"), 28.75));
        assert_eq!(at(&sensors, &values, "temp/1"), None, "nothing connected");
        assert!(close(at(&sensors, &values, "volt/in"), 12.1));
        assert!(close(at(&sensors, &values, "fan/0"), 1100.0));
        assert!(close(at(&sensors, &values, "fan/7"), 1170.0));
        assert!(close(at(&sensors, &values, "volt/7"), 12.0));
        assert!(close(at(&sensors, &values, "current/3"), 0.15));
        assert!(close(at(&sensors, &values, "power/5"), 1.8));
    }

    #[test]
    fn the_octo_proves_its_own_reading() {
        // P = U · I in every channel of a report built from the offsets.
        let (sensors, values) = decoded(Device::Octo, &octo());
        assert_eq!(self_check(&sensors, &values), Some(true));

        // A map that slipped by a byte reads the power from somewhere else,
        // and the identity breaks.
        let mut slipped = octo();
        put(&mut slipped, 131, 900);
        let (sensors, values) = decoded(Device::Octo, &slipped);
        assert_eq!(self_check(&sensors, &values), Some(false));
    }

    #[test]
    fn a_quadro_report_reads_at_the_template_s_offsets_and_proves_itself() {
        let mut report = status(210);
        put(&mut report, 52, 3010);
        put(&mut report, 108, 1205);
        put(&mut report, 110, 987);
        for channel in 0..4 {
            let block = 114 + 13 * channel;
            put(&mut report, block, 1000); // 10.00 V
            put(&mut report, block + 2, 200); // 0.200 A
            put(&mut report, block + 4, 200); // 2.00 W
            put(&mut report, block + 6, 800);
        }
        let (sensors, values) = decoded(Device::Quadro, &report);
        assert!(close(at(&sensors, &values, "temp/0"), 30.1));
        assert!(close(at(&sensors, &values, "flow/0"), 98.7));
        assert!(close(at(&sensors, &values, "volt/in"), 12.05));
        assert!(close(at(&sensors, &values, "fan/3"), 800.0));
        assert!(close(at(&sensors, &values, "current/2"), 0.2));
        assert_eq!(self_check(&sensors, &values), Some(true));
    }

    #[test]
    fn the_farbwerks_read_their_probes_and_skip_an_empty_one() {
        let mut report = status(140);
        put(&mut report, 47, 2450);
        put(&mut report, 49, 0x7FFF);
        let (sensors, values) = decoded(Device::Farbwerk, &report);
        assert!(close(at(&sensors, &values, "temp/0"), 24.5));
        assert_eq!(at(&sensors, &values, "temp/1"), None);

        let mut report = status(140);
        put(&mut report, 50, 2610);
        let (sensors, values) = decoded(Device::Farbwerk360, &report);
        assert!(close(at(&sensors, &values, "temp/0"), 26.1));
    }

    #[test]
    fn a_high_flow_next_report_reads_at_the_template_s_offsets() {
        let mut report = status(1025);
        put(&mut report, 85, 2990);
        put(&mut report, 87, 0x7FFF);
        put(&mut report, 81, 1502);
        put(&mut report, 91, 37);
        put(&mut report, 97, 500);
        put(&mut report, 99, 498);
        let (sensors, values) = decoded(Device::HighFlowNext, &report);
        assert!(close(at(&sensors, &values, "temp/liquid"), 29.9));
        assert_eq!(at(&sensors, &values, "temp/external"), None);
        assert!(close(at(&sensors, &values, "flow/0"), 150.2));
        assert!(close(at(&sensors, &values, "power/dissipated"), 37.0));
        assert!(close(at(&sensors, &values, "volt/usb"), 4.98));
    }

    #[test]
    fn an_aquastream_ultimate_report_reads_at_the_template_s_offsets() {
        let mut report = status(104);
        put(&mut report, 0x2D, 3300);
        put(&mut report, 0x51, 4100);
        put(&mut report, 0x47, 750);
        put(&mut report, 0x37, 210);
        put(&mut report, 0x3D, 1190);
        put(&mut report, 0x53, 420);
        put(&mut report, 0x55, 500);
        put(&mut report, 0x41, 0x7F00);
        let (sensors, values) = decoded(Device::AquastreamUltimate, &report);
        assert!(close(at(&sensors, &values, "temp/liquid"), 33.0));
        assert!(close(at(&sensors, &values, "fan/pump"), 4100.0));
        assert!(close(at(&sensors, &values, "fan/0"), 750.0));
        assert!(close(at(&sensors, &values, "flow/0"), 210.0));
        assert!(close(at(&sensors, &values, "volt/pump"), 11.9));
        assert!(close(at(&sensors, &values, "current/pump"), 0.42));
        assert!(close(at(&sensors, &values, "power/pump"), 5.0));
        assert_eq!(
            at(&sensors, &values, "current/0"),
            None,
            "a high byte of 0x7F"
        );
    }

    #[test]
    fn an_aquastream_xt_feature_report_reads_little_endian() {
        let mut report = vec![0u8; FEATURE_LENGTH];
        report[0] = XT_FEATURE_ID;
        put_le(&mut report, 7, 610); // 10 V
        put_le(&mut report, 9, 732); // 12 V
        put_le(&mut report, 11, 250); // 12 V x 250 / 625 = 4.8 W
        put_le(&mut report, 17, 2875);
        put_le(&mut report, 19, 9375); // 80 Hz, 4800 rpm
        report[31] = 255;
        let (sensors, values) = decoded(Device::AquastreamXt, &report);
        assert!(close(at(&sensors, &values, "volt/0"), 10.0));
        assert!(close(at(&sensors, &values, "volt/pump"), 12.0));
        assert!(close(at(&sensors, &values, "power/pump"), 4.8));
        assert!(close(at(&sensors, &values, "temp/liquid"), 28.75));
        assert!(close(at(&sensors, &values, "fan/pump"), 4800.0));
        assert!(close(at(&sensors, &values, "pwm/0"), 100.0));
    }

    #[test]
    fn an_aquastream_xt_without_a_period_has_no_speed() {
        let mut report = vec![0u8; FEATURE_LENGTH];
        report[0] = XT_FEATURE_ID;
        let (sensors, values) = decoded(Device::AquastreamXt, &report);
        assert_eq!(at(&sensors, &values, "fan/pump"), None);
    }

    #[test]
    fn an_mps_feature_report_reads_little_endian() {
        let mut report = vec![0u8; FEATURE_LENGTH];
        report[0] = MPS_FEATURE_ID;
        put_le(&mut report, 35, 1500);
        put_le(&mut report, 43, 0x7FFF);
        put_le(&mut report, 45, 2722);
        let (sensors, values) = decoded(Device::Mps, &report);
        assert!(close(at(&sensors, &values, "flow/0"), 150.0));
        assert_eq!(at(&sensors, &values, "temp/external"), None);
        assert!(close(at(&sensors, &values, "temp/liquid"), 27.22));
    }

    #[test]
    fn a_report_with_the_wrong_id_or_too_short_is_refused() {
        let mut report = status(1025);
        report[0] = 0x02;
        let mut values = vec![None; Device::Octo.sensors().len()];
        assert!(matches!(
            Device::Octo.decode(&report, &mut values),
            Err(ReportError::WrongReport { got: 0x02, .. })
        ));
        assert!(matches!(
            Device::Octo.decode(&status(100), &mut values),
            Err(ReportError::TooShort { got: 100, .. })
        ));
        let mut short = vec![0u8; 20];
        short[0] = MPS_FEATURE_ID;
        let mut values = vec![None; Device::Mps.sensors().len()];
        assert!(matches!(
            Device::Mps.decode(&short, &mut values),
            Err(ReportError::TooShort { .. })
        ));
    }

    #[test]
    fn every_key_is_unique_within_a_device() {
        for device in [
            Device::D5Next,
            Device::Octo,
            Device::Quadro,
            Device::Farbwerk,
            Device::Farbwerk360,
            Device::HighFlowNext,
            Device::AquastreamUltimate,
            Device::AquastreamXt,
            Device::Mps,
        ] {
            let sensors = device.sensors();
            let mut keys: Vec<&str> = sensors.iter().map(|sensor| sensor.key).collect();
            keys.sort_unstable();
            keys.dedup();
            assert_eq!(keys.len(), sensors.len(), "{device:?}");
        }
    }
}
