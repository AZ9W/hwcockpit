// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reading an Aquacomputer Aquaero fan controller.
//!
//! An external controller on USB HID - no LPC bus, no kernel driver, no
//! elevation. It pushes a status report that carries its temperatures and the
//! state of its four fan channels.
//!
//! # Status
//!
//! Not untested: a status report from a real Aquaero is kept as a fixture,
//! and in every one of its four fan channels the reported power equals
//! voltage times current. An error in an offset or a divisor would not survive
//! that identity: the device's own arithmetic is the check.
//!
//! Under ADR-0014 the device stays `FromTables` all the same. What is proven
//! is that the numbers are read correctly; what is not is that they mean what
//! their labels claim - that needs a measurement on the device itself.
//!
//! # How the duty was established
//!
//! Two bytes into each fan block sits the duty, in hundredths of a percent.
//! That was settled from the device alone.
//!
//! This device regulates three pin fans by varying their supply voltage, and
//! the supply voltage is in the same block. On the recorded device all four
//! channels read `0x1D4C`, which is 75.00 per cent, while their supplies read
//! 9.03, 9.04, 9.00 and 8.94 volts against a twelve volt rail - 75.25, 75.33,
//! 75.00 and 74.50 per cent. Within half a per cent on every channel, and
//! exact on one.
//!
//! The alternative reading, a maximum speed of 7500, has no relationship to
//! the supply at all, and would require four different fans to carry the same
//! setting by coincidence while turning at 966, 973, 724 and 688 revolutions.
//!
//! What this does not establish is the shape of the relationship away from
//! that one point: everything here was recorded at a single duty. The reading
//! is therefore stated with its evidence rather than asserted.
//!
//! # What is deliberately missing
//!
//! The regulation setup - which scheme a channel follows, what curve, what
//! limits. That lives in a control report of over two and a half kilobytes,
//! which this module does not read. Writing it is the write path, and that
//! needs a saved original state and a proven restoration (AGENTS.md, rule 1).
//! The duty that setup produces is read here; the setup itself is not.

use crate::controller::{Quantity, Sensor};
use crate::sensors::{Control, ControlMode, Fan, Origin, Sensors, Temperature};

pub mod devices;

pub use crate::controller::ReportError;

/// USB vendor identifier of Aquacomputer.
pub const VENDOR_ID: u16 = 0x0C70;

/// USB product identifier of the Aquaero.
///
/// This is the `61441` that a report recorded on the same machine shows as
/// an unknown device.
pub const AQUAERO_PRODUCT_ID: u16 = 0xF001;

/// Offset of the first temperature sensor in the status report.
const TEMPERATURE_START: usize = 0x65;

/// How many physical temperature inputs the Aquaero has.
const TEMPERATURE_COUNT: usize = 8;

/// Offset of the first virtual temperature sensor.
///
/// Virtual sensors are values the device
/// computes for itself, e.g. an average; they are reported separately because
/// they are not a measurement of anything physical.
const VIRTUAL_TEMPERATURE_START: usize = 0x85;

/// How many virtual temperature sensors the Aquaero has.
const VIRTUAL_TEMPERATURE_COUNT: usize = 8;

/// Width of one sensor value in the report: a big-endian sixteen-bit word.
const SENSOR_SIZE: usize = 2;

/// Value a temperature sensor reports when nothing is connected to it.
///
/// Without this check an empty input would read as 327.67 degrees.
const SENSOR_NOT_CONNECTED: u16 = 0x7FFF;

/// Hundredths of a degree per count.
const TEMPERATURE_DIVISOR: f32 = 100.0;

/// Hundredths of a volt per count.
const VOLTAGE_DIVISOR: f32 = 100.0;

/// Where each fan channel's block of values starts.
const FAN_BLOCKS: [usize; 4] = [0x167, 0x173, 0x17F, 0x18B];

/// Offset of the speed inside a fan block.
const FAN_SPEED_OFFSET: usize = 0x00;

/// Offset of the duty inside a fan block.
///
/// Established from the recorded device: see the note on the duty in the
/// module documentation.
const FAN_DUTY_OFFSET: usize = 0x02;

/// Hundredths of a percent per count of the duty field.
const DUTY_DIVISOR: f32 = 100.0;

/// Offset of the supply voltage inside a fan block.
const FAN_VOLTAGE_OFFSET: usize = 0x04;

/// Offset of the supply current inside a fan block.
const FAN_CURRENT_OFFSET: usize = 0x06;

/// Offset of the delivered power inside a fan block.
const FAN_POWER_OFFSET: usize = 0x08;

/// Thousandths of an ampere per count.
///
/// Confirmed by the device's own arithmetic: with this scaling and the two
/// below, the power a channel reports equals its voltage times its current,
/// for every channel of the recorded report.
const CURRENT_DIVISOR: f32 = 1000.0;

/// Hundredths of a watt per count.
///
/// Confirmed the same way as the current above.
const POWER_DIVISOR: f32 = 100.0;

/// Report id of the status report.
///
/// The byte at offset zero, and the anchor every other offset here is counted
/// from.
const STATUS_REPORT_ID: u8 = 0x01;

/// Smallest status report that can hold everything this module reads.
///
/// Derived from the highest offset used above: a shorter report means the assumptions below do not hold, and reading it would
/// produce numbers out of whatever followed in memory.
const MINIMUM_REPORT_LENGTH: usize = 0x18B + FAN_POWER_OFFSET + SENSOR_SIZE;

/// Names of the physical temperature inputs.
///
/// The device numbers them; it does not name them. What each one measures is
/// the user's business, and the configuration carries their own names.
const TEMPERATURE_NAMES: [&str; TEMPERATURE_COUNT] = [
    "Sensor 1", "Sensor 2", "Sensor 3", "Sensor 4", "Sensor 5", "Sensor 6", "Sensor 7", "Sensor 8",
];

/// Names of the virtual temperature sensors.
const VIRTUAL_TEMPERATURE_NAMES: [&str; VIRTUAL_TEMPERATURE_COUNT] = [
    "Virtual 1",
    "Virtual 2",
    "Virtual 3",
    "Virtual 4",
    "Virtual 5",
    "Virtual 6",
    "Virtual 7",
    "Virtual 8",
];

/// Whether this module can read a device.
pub fn supports(vendor_id: u16, product_id: u16) -> bool {
    vendor_id == VENDOR_ID && product_id == AQUAERO_PRODUCT_ID
}

/// Reads a big endian word out of the report.
fn word(report: &[u8], offset: usize) -> Option<u16> {
    let high = *report.get(offset)?;
    let low = *report.get(offset + 1)?;
    Some((u16::from(high) << 8) | u16::from(low))
}

/// Turns a sensor word into a value, honouring the not-connected marker.
fn scaled(report: &[u8], offset: usize, divisor: f32) -> Option<f32> {
    let raw = word(report, offset)?;
    if raw == SENSOR_NOT_CONNECTED {
        return None;
    }
    Some(f32::from(raw) / divisor)
}

/// Decodes an Aquaero status report.
///
/// The offsets are relative to the **start of the report including its id
/// byte**, as the device sends it. A transport that strips
/// the id would shift everything by one; [`ReportError::WrongReport`]
/// exists to make that visible instead of quietly producing nonsense.
///
/// # Errors
///
/// [`ReportError::TooShort`] for a report shorter than the last offset read;
/// [`ReportError::WrongReport`] for one that does not start with the status
/// report's id.
pub fn decode_aquaero(report: &[u8]) -> Result<Sensors, ReportError> {
    if report.len() < MINIMUM_REPORT_LENGTH {
        return Err(ReportError::TooShort {
            got: report.len(),
            need: MINIMUM_REPORT_LENGTH,
        });
    }

    let first = report.first().copied().unwrap_or_default();
    if first != STATUS_REPORT_ID {
        return Err(ReportError::WrongReport {
            got: first,
            expected: STATUS_REPORT_ID,
        });
    }

    let mut temperatures = Vec::with_capacity(TEMPERATURE_COUNT + VIRTUAL_TEMPERATURE_COUNT);
    for (index, name) in TEMPERATURE_NAMES.into_iter().enumerate() {
        temperatures.push(Temperature {
            index,
            name,
            origin: Origin::Input,
            // All of these reading as unconnected is a normal state, not a
            // fault: a controller may drive fans without a single probe
            // plugged into it, and the recorded controller does exactly
            // that.
            celsius: scaled(
                report,
                TEMPERATURE_START + index * SENSOR_SIZE,
                TEMPERATURE_DIVISOR,
            ),
        });
    }

    for (index, name) in VIRTUAL_TEMPERATURE_NAMES.into_iter().enumerate() {
        temperatures.push(Temperature {
            index: TEMPERATURE_COUNT + index,
            name,
            origin: Origin::Input,
            celsius: scaled(
                report,
                VIRTUAL_TEMPERATURE_START + index * SENSOR_SIZE,
                TEMPERATURE_DIVISOR,
            ),
        });
    }

    let mut fans = Vec::with_capacity(FAN_BLOCKS.len());
    for (index, block) in FAN_BLOCKS.into_iter().enumerate() {
        fans.push(Fan {
            index,
            rpm: word(report, block + FAN_SPEED_OFFSET).map(u32::from),
            supply_volts: scaled(report, block + FAN_VOLTAGE_OFFSET, VOLTAGE_DIVISOR),
            current_amps: scaled(report, block + FAN_CURRENT_OFFSET, CURRENT_DIVISOR),
            power_watts: scaled(report, block + FAN_POWER_OFFSET, POWER_DIVISOR),
        });
    }

    let controls = FAN_BLOCKS
        .into_iter()
        .enumerate()
        .map(|(index, block)| Control {
            index,
            duty_percent: scaled(report, block + FAN_DUTY_OFFSET, DUTY_DIVISOR),
            // The status report says what the duty is, not who chose it. This
            // device regulates on its own unless something takes it over, and
            // HardwareCockpit has taken nothing over - so whatever is deciding, it is
            // not HardwareCockpit. Which of the device's own schemes is running lives in
            // the control report, which this module does not read.
            mode: ControlMode::Automatic,
            // These channels vary a supply voltage rather than switching a
            // PWM line, which is what makes the duty readable at all.
            dc_output: true,
        })
        .collect();

    Ok(Sensors {
        // A controller of this kind measures no board rails; what it measures
        // per channel travels with the channel.
        voltages: Vec::new(),
        temperatures,
        fans,
        controls,
    })
}

/// The Aquaero's readings as sensors of the service (ADR-0182): the
/// sixteen temperatures, and per fan channel its speed, its duty, its supply,
/// its current and its power. In the order [`decode_aquaero_into`] fills
/// them.
pub(crate) fn aquaero_sensors() -> Vec<Sensor> {
    const KEYS: [[&str; 5]; 4] = [
        ["fan/0", "pwm/0", "volt/0", "current/0", "power/0"],
        ["fan/1", "pwm/1", "volt/1", "current/1", "power/1"],
        ["fan/2", "pwm/2", "volt/2", "current/2", "power/2"],
        ["fan/3", "pwm/3", "volt/3", "current/3", "power/3"],
    ];
    const FANS: [&str; 4] = ["Fan 1", "Fan 2", "Fan 3", "Fan 4"];
    const TEMPERATURE_KEYS: [&str; TEMPERATURE_COUNT + VIRTUAL_TEMPERATURE_COUNT] = [
        "temp/0", "temp/1", "temp/2", "temp/3", "temp/4", "temp/5", "temp/6", "temp/7", "temp/8",
        "temp/9", "temp/10", "temp/11", "temp/12", "temp/13", "temp/14", "temp/15",
    ];
    let names = TEMPERATURE_NAMES
        .into_iter()
        .chain(VIRTUAL_TEMPERATURE_NAMES);
    let mut sensors: Vec<Sensor> = TEMPERATURE_KEYS
        .into_iter()
        .zip(names)
        .map(|(key, name)| Sensor {
            key,
            name,
            quantity: Quantity::Temperature,
        })
        .collect();
    let quantities = [
        Quantity::Speed,
        Quantity::Duty,
        Quantity::Voltage,
        Quantity::Current,
        Quantity::Power,
    ];
    for (keys, name) in KEYS.into_iter().zip(FANS) {
        for (key, quantity) in keys.into_iter().zip(quantities) {
            sensors.push(Sensor {
                key,
                name,
                quantity,
            });
        }
    }
    sensors
}

/// Decodes a status report into the values of [`aquaero_sensors`].
pub(crate) fn decode_aquaero_into(
    report: &[u8],
    out: &mut [Option<f32>],
) -> Result<(), ReportError> {
    let sensors = decode_aquaero(report)?;
    let temperatures = sensors.temperatures.iter().map(|reading| reading.celsius);
    let channels = sensors.fans.iter().flat_map(|fan| {
        let duty = sensors
            .controls
            .iter()
            .find(|control| control.index == fan.index)
            .and_then(|control| control.duty_percent);
        [
            fan.rpm
                .and_then(|rpm| u16::try_from(rpm).ok())
                .map(f32::from),
            duty,
            fan.supply_volts,
            fan.current_amps,
            fan.power_watts,
        ]
    });
    for (slot, value) in out.iter_mut().zip(temperatures.chain(channels)) {
        *slot = value;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A status report recorded from a real Aquaero.
    ///
    /// The evidence this module rests on, and the reason its readings are more
    /// than a hopeful transcription of a single driver.
    const RECORDED: &str =
        include_str!("../../../../docs/03-hardware/register-dumps/aquaero-2026-09-20.txt");

    /// Rebuilds the recorded report from its hex form.
    fn recorded() -> Vec<u8> {
        RECORDED
            .lines()
            .filter_map(|line| {
                let line = line.strip_prefix(' ')?;
                let (address, rest) = line.split_once("   ")?;
                if address.len() != 4 || u16::from_str_radix(address, 16).is_err() {
                    return None;
                }
                Some(
                    rest.split_whitespace()
                        .filter_map(|byte| u8::from_str_radix(byte, 16).ok())
                        .collect::<Vec<u8>>(),
                )
            })
            .flatten()
            .collect()
    }

    /// A synthetic report of the right length and with the right id.
    fn blank() -> Vec<u8> {
        let mut report = vec![0u8; MINIMUM_REPORT_LENGTH + 16];
        report[0] = STATUS_REPORT_ID;
        report
    }

    /// Writes a big endian word into a report.
    fn put(report: &mut [u8], offset: usize, value: u16) {
        report[offset] = u8::try_from(value >> 8).expect("high byte");
        report[offset + 1] = u8::try_from(value & 0xFF).expect("low byte");
    }

    #[test]
    fn only_the_aquaero_is_claimed() {
        assert!(supports(0x0C70, 0xF001));
        // Another Aquacomputer device: covered by LibreHardwareMonitor, and
        // this module has no business guessing at it.
        assert!(!supports(0x0C70, 0xF00E));
        assert!(!supports(0x1234, 0xF001));
    }

    #[test]
    fn the_recorded_report_is_the_one_this_module_decodes() {
        let report = recorded();
        assert_eq!(report.len(), 1024, "length");
        assert_eq!(report[0], STATUS_REPORT_ID, "the anchor every offset uses");
    }

    #[test]
    fn the_device_arithmetic_confirms_the_fan_offsets_and_scalings() {
        // The strongest evidence available for a device whose layout has only
        // the template's code behind it: power has to be
        // voltage times current. If an offset or a divisor were wrong, that
        // identity would not survive - and it holds for every channel.
        let sensors = decode_aquaero(&recorded()).expect("decode");
        assert_eq!(sensors.fans.len(), 4);

        for fan in &sensors.fans {
            let volts = fan.supply_volts.expect("supply");
            let amps = fan.current_amps.expect("current");
            let watts = fan.power_watts.expect("power");
            assert!(
                (volts * amps - watts).abs() < 0.02,
                "channel {}: {volts} V x {amps} A = {} W, device says {watts} W",
                fan.index,
                volts * amps
            );
        }
    }

    #[test]
    fn the_recorded_fans_turn_at_plausible_speeds() {
        let sensors = decode_aquaero(&recorded()).expect("decode");
        let speeds: Vec<u32> = sensors
            .fans
            .iter()
            .filter_map(|fan| fan.rpm)
            .filter(|rpm| *rpm > 0)
            .collect();
        assert_eq!(speeds.len(), 4, "all four channels were turning");
        for rpm in speeds {
            assert!((300..=3000).contains(&rpm), "{rpm} rpm");
        }
    }

    #[test]
    fn a_controller_without_probes_is_not_a_failure() {
        // Every physical input of the recorded device reads as unconnected,
        // because its fans are driven without a single probe plugged in. An
        // earlier version treated that as a sign of a misread layout and threw
        // the fan data away with it.
        let sensors = decode_aquaero(&recorded()).expect("decode");
        let physical = &sensors.temperatures[..TEMPERATURE_COUNT];
        assert!(
            physical.iter().all(|reading| reading.celsius.is_none()),
            "nothing is plugged in"
        );
        assert!(
            sensors.fans.iter().any(|fan| fan.rpm.unwrap_or(0) > 0),
            "and the fans are read regardless"
        );
    }

    #[test]
    fn a_report_with_the_wrong_id_is_refused() {
        // The one assumption that cannot be checked from the values alone:
        // that offset zero is the report id. If a transport strips it,
        // everything shifts by one and the numbers stay plausible looking.
        let mut report = blank();
        report[0] = 0x02;
        assert_eq!(
            decode_aquaero(&report),
            Err(ReportError::WrongReport {
                got: 0x02,
                expected: STATUS_REPORT_ID,
            })
        );
    }

    #[test]
    fn a_short_report_is_refused_rather_than_read_past() {
        let mut report = vec![0u8; 32];
        report[0] = STATUS_REPORT_ID;
        assert!(matches!(
            decode_aquaero(&report),
            Err(ReportError::TooShort { got: 32, .. })
        ));
    }

    #[test]
    fn a_temperature_is_hundredths_of_a_degree() {
        let mut report = blank();
        put(&mut report, TEMPERATURE_START, 3512);
        let sensors = decode_aquaero(&report).expect("decode");
        assert_eq!(sensors.temperatures[0].celsius, Some(35.12));
        assert_eq!(sensors.temperatures[0].name, "Sensor 1");
    }

    #[test]
    fn an_unconnected_input_is_not_a_reading_of_327_degrees() {
        let mut report = blank();
        put(&mut report, TEMPERATURE_START, 2000);
        put(
            &mut report,
            TEMPERATURE_START + SENSOR_SIZE,
            SENSOR_NOT_CONNECTED,
        );
        let sensors = decode_aquaero(&report).expect("decode");
        assert_eq!(sensors.temperatures[0].celsius, Some(20.0));
        assert_eq!(sensors.temperatures[1].celsius, None);
    }

    #[test]
    fn virtual_sensors_are_kept_apart_from_physical_ones() {
        // They are computed by the device, not measured, and a curve bound to
        // one behaves differently from a curve bound to a probe.
        let sensors = decode_aquaero(&recorded()).expect("decode");
        let virtual_first = &sensors.temperatures[TEMPERATURE_COUNT];
        assert_eq!(virtual_first.name, "Virtual 1");
        assert_eq!(virtual_first.celsius, Some(50.0));
    }

    #[test]
    fn what_a_channel_measures_travels_with_the_channel() {
        // A controller of this kind measures no board rails, so nothing lands
        // in the voltage list; its per channel supply belongs to the channel.
        let sensors = decode_aquaero(&recorded()).expect("decode");
        assert_eq!(sensors.voltages, [] as [crate::sensors::Voltage; 0]);
        assert!(sensors.fans[0].supply_volts.is_some());
    }

    #[test]
    fn the_duty_is_confirmed_by_the_supply_it_produces() {
        // The second physics check, and the one that settled what this field
        // is. A voltage regulating channel at d per cent duty sits at d per
        // cent of its twelve volt rail; a maximum speed would sit nowhere in
        // particular.
        let sensors = decode_aquaero(&recorded()).expect("decode");
        assert_eq!(sensors.controls.len(), 4);

        for control in &sensors.controls {
            let duty = control.duty_percent.expect("duty");
            let volts = sensors.fans[control.index].supply_volts.expect("supply");
            let from_supply = volts / 12.0 * 100.0;
            assert!(
                (duty - from_supply).abs() < 1.0,
                "channel {}: duty {duty} %, supply implies {from_supply} %",
                control.index
            );
        }
    }

    #[test]
    fn the_service_s_sensors_follow_the_decoder() {
        // The layout the service offers, filled from the recorded report:
        // what the decoder reads, in the places the layout names.
        let sensors = aquaero_sensors();
        let mut values = vec![None; sensors.len()];
        decode_aquaero_into(&recorded(), &mut values).expect("decode");
        let decoded = decode_aquaero(&recorded()).expect("decode");
        let at = |key: &str| {
            values[sensors
                .iter()
                .position(|sensor| sensor.key == key)
                .expect("a sensor")]
        };
        assert_eq!(at("temp/8"), Some(50.0), "Virtual 1");
        assert_eq!(at("power/2"), decoded.fans[2].power_watts);
        assert_eq!(at("pwm/3"), decoded.controls[3].duty_percent);
        assert_eq!(
            at("fan/1"),
            decoded.fans[1]
                .rpm
                .and_then(|rpm| u16::try_from(rpm).ok())
                .map(f32::from)
        );
        assert_eq!(
            crate::controller::self_check(&sensors, &values),
            Some(true),
            "P = U x I in every channel, as the recorded report proves"
        );
    }

    #[test]
    fn the_device_is_regulating_by_itself() {
        // HardwareCockpit has written nothing, so whoever decided these duties, it
        // was not HardwareCockpit - which is the distinction that matters before any write.
        let sensors = decode_aquaero(&recorded()).expect("decode");
        assert!(
            sensors
                .controls
                .iter()
                .all(|control| control.mode.is_board_automatic())
        );
    }
}
