// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor, commit 2236d44b1182882a21c51419dc33dfdd97d47d43
//          LibreHardwareMonitorLib/Hardware/Motherboard/Lpc/Nct677X.cs
//            - constructor, the case of NCT6683D, NCT6686D and NCT6687D: the
//              counts, the temperature registers 0x100 to 0x114, the voltage
//              registers in the template's order, the fan registers and 0x852
//            - Update(): the voltages' twelve bits and their factors, the
//              temperatures' half degree, the fans, the 13-bit fan, the duties
//            - SetControl, lines 689-765, SaveDefaultFanControl and
//              RestoreDefaultFanControl, lines 1449-1531: the request around a
//              change, the bit of 0xA00, the duty at 0xA28
//
//! Turning the registers of a Nuvoton NCT6683D, NCT6686D or NCT6687D - the
//! chips behind an embedded controller's window, common on MSI boards - into
//! sensor readings.
//!
//! Reached through the page, index and data ports of the EC window
//! (`crate::motherboard::hwm`, `AccessScheme::EcSpace`).
//!
//! # What the template writes, and this file does not
//!
//! The template, building its object, starts the chip's monitoring (`0x180`
//! bit 7) and assigns five monitor channels to the supply voltages
//! (`0x1BB` to `0x1BF`). Its fixed map of voltages holds because of that
//! write. HardwareCockpit writes nothing in order to read (ADR-0087), so it reads
//! what each channel is assigned to instead (`0x1A0 + n`), and a channel the
//! board assigned to something else is no reading of what the template
//! expects there.
//!
//! # Where this file and the template part
//!
//! - **The doubled supplies.** This file reads the sources VCC, VSB, AVSB
//!   and VBAT at twice the step of the others, by what the channel says it
//!   measures; the template does not double them.
//! - **Three of the template's factors** - twelve on its first voltage, five
//!   on its second, two on its fifth - are the dividers of the boards it was
//!   written for, kept in its chip code rather than its board table. Here
//!   they are the board table's (`crate::motherboard::board`), and the
//!   readings are the pin's.
//! - **A seventeenth fan** at `0x852`, a 13-bit counter, is the template's
//!   alone. Read here.
//! - **Whether an output is driven by hand** is a bit of `0xA00`, the
//!   template's alone.
//! - **How an output is written** (ADR-0173): the template sets the output's
//!   bit of `0xA00` and the duty inside a request to `0xA01`, waiting 50 ms
//!   after it opens and after it closes. Followed here, bit and all: without
//!   the bit the board's own regulation keeps the output. Where the bit is not
//!   needed, on a board that leaves the output to whoever writes, setting it
//!   changes nothing; the hand-back puts it back.
//! - **The NCT6687D-R** is not written: its map is the template's own, which
//!   this file does not cover (ADR-0173). It is read as an NCT6687D - see the
//!   status below.
//!
//! # Indices
//!
//! Voltages in the template's order (its fourteen registers); temperature
//! `n` is monitor channel `n`; fans and outputs in the chip's order.
//!
//! # Status
//!
//! Ported from the tables, never seen on hardware: `FromTables` (ADR-0014).
//! The NCT6687D-R of some MSI boards has a map of its own in the template,
//! which this file does not cover; it is read as an NCT6687D.

use crate::motherboard::hwm::RegisterAccess;
use crate::sensors::{
    CheckNote, Control, ControlMode, Fan, MapLine, Origin, OutputRegisters, RegisterByte, Role,
    SelfCheck, Sensors, Temperature, Verdict, Voltage,
};

/// The chips this file covers.
const CHIPS: [(u16, &str); 4] = [
    (0xC732, "Nuvoton NCT6683D"),
    (0xD440, "Nuvoton NCT6686D"),
    (0xD441, "Nuvoton NCT6686D"),
    (0xD592, "Nuvoton NCT6687D"),
];

/// Monitor channel `n` reads at `0x100 + 2n`.
const MONITOR_BASE: u16 = 0x100;

/// What channel `n` measures, at `0x1A0 + n`, the low seven bits.
const MONITOR_CONFIG_BASE: u16 = 0x1A0;

/// From this value on a channel measures a voltage.
const VOLTAGE_SOURCES: u8 = 0x60;

/// The voltage sources, from `0x60` on, by the names the chip's labels give.
const VOLTAGE_SOURCE_NAMES: [&str; 23] = [
    "VCC", "VSB", "AVSB", "VTT", "VBAT", "VREF", "VIN0", "VIN1", "VIN2", "VIN3", "VIN4", "VIN5",
    "VIN6", "VIN7", "VIN8", "VIN9", "VIN10", "VIN11", "VIN12", "VIN13", "VIN14", "VIN15", "VIN16",
];

/// The template's voltage registers, in its order: channels 16 to 24, then
/// 29, 31, 27, 28 and 30. LHM `Nct677X.cs`, `_voltageRegisters` of these chips.
const VOLTAGE_REGISTERS: [u16; 14] = [
    0x120, 0x122, 0x124, 0x126, 0x128, 0x12A, 0x12C, 0x12E, 0x130, 0x13A, 0x13E, 0x136, 0x138,
    0x13C,
];

/// The template's temperatures: channels 0 to 10. LHM `Nct677X.cs`,
/// `_temperaturesSource` of these chips.
const TEMPERATURES: usize = 11;

/// The channels' names, for the temperatures read from them.
const CHANNEL_NAMES: [&str; 11] = [
    "MON0", "MON1", "MON2", "MON3", "MON4", "MON5", "MON6", "MON7", "MON8", "MON9", "MON10",
];

/// Sixteen fans with their speed in rpm at `0x140 + 2n`, there where bit 7
/// of `0x1C0 + n` is set. LHM `_fanRpmRegister`.
const FAN_RPM_BASE: u16 = 0x140;
const FAN_CONFIG_BASE: u16 = 0x1C0;
const FANS: usize = 16;

/// The template's seventeenth fan, a 13-bit counter. LHM `_fanCountRegister`
/// and `Update13BitFan`.
const FAN_COUNTER: u16 = 0x852;
const FAN_COUNT_STOPPED: u16 = 0x1FFF;
const FAN_COUNT_MINIMUM: u16 = 0x15;

/// Eight outputs reporting their duty at `0x160 + n`, there where bit 7 of
/// `0x1D0 + n` is set.
const DUTY_BASE: u16 = 0x160;
const OUTPUT_CONFIG_BASE: u16 = 0x1D0;
const OUTPUTS: usize = 8;

/// Where a duty is written, and the template's bit per output that says it
/// is driven by hand. LHM the set path.
const DUTY_WRITE_BASE: u16 = 0xA28;
const MANUAL_BITS: u16 = 0xA00;

/// A change of an output is asked for and closed here: `0x80` opens the
/// request, `0x40` closes it, and the template waits 50 ms after each. LHM
/// `NCT668X_FAN_CFG_REQUEST`, `NCT668X_FAN_CFG_COMPLETE`, `FAN_PWM_REQUEST_REG`.
const REQUEST: u16 = 0xA01;
const REQUEST_OPEN: u8 = 0x80;
const REQUEST_CLOSE: u8 = 0x40;
const REQUEST_SETTLE: std::time::Duration = std::time::Duration::from_millis(50);

/// Bit 7: the monitoring runs.
const MONITORING: u16 = 0x180;

/// Who made the board, as the chip's firmware says, read as sixteen bits.
const CUSTOMER_ID: u16 = 0x602;

/// Whether a map covers this chip.
pub fn supports(chip_id: u16) -> bool {
    CHIPS.iter().any(|(id, _)| *id == chip_id)
}

/// Human readable designation of a chip this module covers.
pub fn name(chip_id: u16) -> Option<&'static str> {
    CHIPS
        .iter()
        .find(|(id, _)| *id == chip_id)
        .map(|(_, name)| *name)
}

/// Reads every sensor of a chip. `None` where no map covers it.
pub fn read(chip_id: u16, registers: &dyn RegisterAccess) -> Option<Sensors> {
    supports(chip_id).then(|| Sensors {
        voltages: read_voltages(registers),
        temperatures: read_temperatures(registers),
        fans: read_fans(registers),
        controls: read_controls(registers),
    })
}

/// What channel `n` measures: the low seven bits of its configuration.
fn source(registers: &dyn RegisterAccess, channel: u16) -> Option<u8> {
    registers
        .byte(MONITOR_CONFIG_BASE + channel)
        .map(|byte| byte & 0x7F)
}

/// The channel a monitor register belongs to.
fn channel_of(register: u16) -> u16 {
    (register - MONITOR_BASE) / 2
}

/// Whether a voltage source is read at twice the step: VCC, VSB, AVSB and
/// VBAT.
fn doubled(name: &str) -> bool {
    matches!(name, "VCC" | "VSB" | "AVSB" | "VBAT")
}

/// The voltages: twelve bits, a millivolt a count (LHM `Update()`), doubled
/// where the channel measures a supply the chip halves. A channel that
/// measures no voltage is no reading.
fn read_voltages(registers: &dyn RegisterAccess) -> Vec<Voltage> {
    VOLTAGE_REGISTERS
        .iter()
        .enumerate()
        .filter_map(|(index, &register)| {
            let source = source(registers, channel_of(register))?;
            let name =
                *VOLTAGE_SOURCE_NAMES.get(usize::from(source.checked_sub(VOLTAGE_SOURCES)?))?;
            let high = registers.byte(register)?;
            let low = registers.byte(register + 1)?;
            let millivolts = 16 * u16::from(high) + u16::from(low >> 4);
            let factor = if doubled(name) { 2.0 } else { 1.0 };
            Some(Voltage {
                index,
                volts: f32::from(millivolts) * 0.001 * factor,
                name: Some(name),
            })
        })
        .collect()
}

/// The template's own factors on its first, second and fifth voltage: the
/// dividers of the boards it was written for (LHM `Update()`).
pub(crate) fn template_divider(index: usize) -> f32 {
    match index {
        0 => 12.0,
        1 => 5.0,
        4 => 2.0,
        _ => 1.0,
    }
}

/// The temperatures: a signed whole degree and a half in bit 7 of the next
/// register (LHM `Update()`). A channel that measures no temperature is no
/// reading.
fn read_temperatures(registers: &dyn RegisterAccess) -> Vec<Temperature> {
    CHANNEL_NAMES
        .iter()
        .take(TEMPERATURES)
        .enumerate()
        .map(|(index, &name)| {
            let channel = u16::try_from(index).unwrap_or(0);
            let register = MONITOR_BASE + 2 * channel;
            let celsius = source(registers, channel)
                .filter(|&source| source != 0 && source < VOLTAGE_SOURCES)
                .and_then(|_| {
                    let whole = registers.byte(register)?.cast_signed();
                    let half = registers.byte(register + 1)? >> 7;
                    Some(f32::from(whole) + 0.5 * f32::from(half))
                });
            Temperature {
                index,
                name,
                origin: Origin::Input,
                celsius,
            }
        })
        .collect()
}

/// The fans the chip says are there, in rpm, and the template's seventeenth.
fn read_fans(registers: &dyn RegisterAccess) -> Vec<Fan> {
    let mut fans: Vec<Fan> = (0..FANS)
        .filter_map(|index| {
            let step = u16::try_from(index).ok()?;
            let present = registers.byte(FAN_CONFIG_BASE + step)? & 0x80 != 0;
            present.then(|| {
                let register = FAN_RPM_BASE + 2 * step;
                let rpm = registers
                    .byte(register)
                    .zip(registers.byte(register + 1))
                    .map(|(high, low)| u32::from(u16::from_be_bytes([high, low])));
                Fan::speed_only(index, rpm)
            })
        })
        .collect();
    if let (Some(high), Some(low)) = (registers.byte(FAN_COUNTER), registers.byte(FAN_COUNTER + 1))
    {
        // LHM `Update13BitFan`: no pulses at the limit, nothing to say below
        // the smallest count a speed can come from; on the NCT6687D 0xFF
        // and 0xF8 mean no fan.
        let count = (u16::from(high) << 5) | u16::from(low & 0x1F);
        let rpm = if high == 0xFF && low == 0xF8 || count >= FAN_COUNT_STOPPED {
            Some(0)
        } else if count >= FAN_COUNT_MINIMUM {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a positive speed below 1.35 million"
            )]
            Some((1_350_000.0 / f32::from(count)).round() as u32)
        } else {
            None
        };
        fans.push(Fan::speed_only(FANS, rpm));
    }
    fans
}

/// The outputs the chip says are there, with the duty they report.
fn read_controls(registers: &dyn RegisterAccess) -> Vec<Control> {
    let manual = registers.byte(MANUAL_BITS);
    (0..OUTPUTS)
        .filter_map(|index| {
            let step = u16::try_from(index).ok()?;
            let present = registers.byte(OUTPUT_CONFIG_BASE + step)? & 0x80 != 0;
            present.then(|| Control {
                index,
                duty_percent: registers
                    .byte(DUTY_BASE + step)
                    .map(|duty| f32::from(duty) * 100.0 / 255.0),
                mode: match manual {
                    Some(bits) if bits & (1 << index) != 0 => ControlMode::Manual,
                    Some(_) => ControlMode::Automatic,
                    None => ControlMode::Unknown(0xFF),
                },
                dc_output: false,
            })
        })
        .collect()
}

/// Every output as raw bytes: the template's bit, where a duty is written,
/// and where it is reported.
pub fn read_outputs(chip_id: u16, registers: &dyn RegisterAccess) -> Option<Vec<OutputRegisters>> {
    if !supports(chip_id) {
        return None;
    }
    let byte = |address| RegisterByte {
        address,
        value: registers.byte(address),
    };
    Some(
        read_controls(registers)
            .into_iter()
            .map(|control| {
                let step = u16::try_from(control.index).unwrap_or(0);
                OutputRegisters {
                    index: control.index,
                    decoded: control.mode,
                    registers: vec![
                        (Role::Mode, byte(MANUAL_BITS)),
                        (Role::Setpoint, byte(DUTY_WRITE_BASE + step)),
                        (Role::Reported, byte(DUTY_BASE + step)),
                    ],
                }
            })
            .collect(),
    )
}

/// How one output is taken over and given back (ADR-0173).
///
/// - **Saved:** `0xA00` and the duty at `0xA28 + n` - the template saves the
///   output's bit and the duty (`SaveDefaultFanControl`).
/// - **Taken over:** inside one request to `0xA01`, the output's bit of
///   `0xA00` set - driven by hand - and the duty written.
/// - **Reported:** at `0x160 + n`, read once the request is closed.
/// - **Given back:** the duty and the bit, in one request.
pub(crate) fn output_map(
    chip_id: u16,
    index: usize,
) -> Option<crate::motherboard::takeover::OutputMap> {
    use crate::motherboard::takeover::{Bits, EC_STATE_KIND, Envelope, Field, OutputMap};

    if !supports(chip_id) || index >= OUTPUTS {
        return None;
    }
    let step = u16::try_from(index).ok()?;
    let bit = 1u8 << index;
    Some(OutputMap {
        kind: EC_STATE_KIND,
        saved: vec![MANUAL_BITS, DUTY_WRITE_BASE + step],
        mode: MANUAL_BITS,
        mode_bits: Bits {
            register: MANUAL_BITS,
            mask: bit,
            value: bit,
        },
        mode_own: bit,
        before: Vec::new(),
        after: Vec::new(),
        envelope: Some(Envelope {
            register: REQUEST,
            open: REQUEST_OPEN,
            close: REQUEST_CLOSE,
            settle: REQUEST_SETTLE,
        }),
        duty: Field::byte(DUTY_WRITE_BASE + step),
        reported: Field::byte(DUTY_BASE + step),
    })
}

/// The board's maker as the chip's firmware gives it, where both bytes answer.
fn customer(registers: &dyn RegisterAccess) -> Option<u16> {
    Some(u16::from_be_bytes([
        registers.byte(CUSTOMER_ID)?,
        registers.byte(CUSTOMER_ID + 1)?,
    ]))
}

/// Nothing here contradicts the map; what can be said is whether the chip
/// monitors, and whose firmware it runs.
pub fn self_check(registers: &dyn RegisterAccess, _sensors: &Sensors) -> SelfCheck {
    let monitoring = registers.byte(MONITORING);
    SelfCheck {
        verdict: Verdict::Impossible,
        notes: vec![
            CheckNote {
                key: "monitoring",
                passed: monitoring.is_some_and(|byte| byte & 0x80 != 0),
                detail: monitoring.map_or_else(
                    || "the configuration register did not answer".to_owned(),
                    |byte| format!("configuration 0x{byte:02X}"),
                ),
            },
            CheckNote {
                key: "customer",
                passed: customer(registers).is_some(),
                detail: customer(registers).map_or_else(
                    || "the customer register did not answer".to_owned(),
                    |id| format!("customer 0x{id:04X}"),
                ),
            },
        ],
    }
}

/// Where every reading comes from, for the hardware report.
pub fn register_map(chip_id: u16, registers: &dyn RegisterAccess) -> Option<Vec<MapLine>> {
    let sensors = read(chip_id, registers)?;
    let byte = |address| RegisterByte {
        address,
        value: registers.byte(address),
    };
    let mut lines = vec![
        MapLine {
            what: "monitoring".to_owned(),
            registers: vec![byte(MONITORING)],
            meaning: "bit 7: the monitoring runs".to_owned(),
        },
        MapLine {
            what: "customer".to_owned(),
            registers: vec![byte(CUSTOMER_ID), byte(CUSTOMER_ID + 1)],
            meaning: customer(registers)
                .map_or_else(|| "no answer".to_owned(), |id| format!("0x{id:04X}")),
        },
    ];
    for (index, &register) in VOLTAGE_REGISTERS.iter().enumerate() {
        let reading = sensors
            .voltages
            .iter()
            .find(|voltage| voltage.index == index);
        lines.push(MapLine {
            what: format!("V{index}"),
            registers: vec![
                byte(register),
                byte(register + 1),
                byte(MONITOR_CONFIG_BASE + channel_of(register)),
            ],
            meaning: reading.map_or_else(
                || "the channel measures no voltage".to_owned(),
                |voltage| format!("{:.3} V {}", voltage.volts, voltage.name.unwrap_or("")),
            ),
        });
    }
    for temperature in &sensors.temperatures {
        let channel = u16::try_from(temperature.index).unwrap_or(0);
        lines.push(MapLine {
            what: format!("T{} {}", temperature.index, temperature.name),
            registers: vec![
                byte(MONITOR_BASE + 2 * channel),
                byte(MONITOR_BASE + 2 * channel + 1),
                byte(MONITOR_CONFIG_BASE + channel),
            ],
            meaning: temperature.celsius.map_or_else(
                || "the channel measures no temperature".to_owned(),
                |value| format!("{value:.1} C"),
            ),
        });
    }
    Some(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    struct Registers(BTreeMap<u16, u8>);

    impl RegisterAccess for Registers {
        fn byte(&self, address: u16) -> Option<u8> {
            self.0.get(&address).copied()
        }
    }

    fn registers(pairs: &[(u16, u8)]) -> Registers {
        Registers(pairs.iter().copied().collect())
    }

    const NCT6687D: u16 = 0xD592;

    #[test]
    fn a_voltage_is_read_where_its_channel_measures_one() {
        let chip = registers(&[
            // Channel 16 measures VIN0 (0x66): 0x40 and 0x80 -> 1024 + 8 mV.
            (0x1B0, 0x66),
            (0x120, 0x40),
            (0x121, 0x80),
            // Channel 27 measures VSB (0x61), which is read doubled.
            (0x1BB, 0x61),
            (0x136, 0x6E),
            (0x137, 0x00),
            // Channel 29 measures a temperature: no voltage there.
            (0x1BD, 0x08),
            (0x13A, 0x50),
            (0x13B, 0x00),
        ]);
        let sensors = read(NCT6687D, &chip).expect("a map");
        let at = |index| {
            sensors
                .voltages
                .iter()
                .find(|voltage| voltage.index == index)
        };
        let vin0 = at(0).expect("V0");
        assert_eq!(vin0.name, Some("VIN0"));
        assert!((vin0.volts - 1.032).abs() < 1e-5);
        let vsb = at(11).expect("V11");
        assert_eq!(vsb.name, Some("VSB"));
        assert!((vsb.volts - 3.52).abs() < 1e-5);
        assert!(at(9).is_none());
    }

    #[test]
    fn a_temperature_is_read_where_its_channel_measures_one() {
        let chip = registers(&[
            (0x1A0, 0x20),
            (0x100, 47),
            (0x101, 0x80),
            (0x1A1, 0x00),
            (0x102, 30),
            (0x103, 0),
        ]);
        let sensors = read(NCT6687D, &chip).expect("a map");
        assert_eq!(sensors.temperatures[0].celsius, Some(47.5));
        // A disabled channel.
        assert_eq!(sensors.temperatures[1].celsius, None);
    }

    #[test]
    fn only_the_fans_and_outputs_the_chip_names_are_read() {
        let chip = registers(&[
            (0x1C0, 0x80),
            (0x140, 0x04),
            (0x141, 0xB0),
            (0x1C1, 0x00),
            (0x1D0, 0x80),
            (0x160, 0x80),
            (0xA00, 0x01),
        ]);
        let sensors = read(NCT6687D, &chip).expect("a map");
        assert_eq!(sensors.fans.len(), 1);
        assert_eq!(sensors.fans[0].rpm, Some(1200));
        assert_eq!(sensors.controls.len(), 1);
        assert_eq!(sensors.controls[0].mode, ControlMode::Manual);
    }

    #[test]
    fn the_seventeenth_fan_is_a_13_bit_counter() {
        // 1350000 / 675 = 2000 rpm: 675 is 0x15 << 5 | 0x03.
        let chip = registers(&[(0x852, 0x15), (0x853, 0x03)]);
        let sensors = read(NCT6687D, &chip).expect("a map");
        let fan = sensors
            .fans
            .iter()
            .find(|fan| fan.index == 16)
            .expect("fan 17");
        assert_eq!(fan.rpm, Some(2000));
    }

    #[test]
    fn the_template_s_factors_are_its_board_s() {
        assert!((template_divider(0) - 12.0).abs() < f32::EPSILON);
        assert!((template_divider(2) - 1.0).abs() < f32::EPSILON);
    }
}
