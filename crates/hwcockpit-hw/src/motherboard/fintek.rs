// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor, commit 2236d44b1182882a21c51419dc33dfdd97d47d43
//          LibreHardwareMonitorLib/Hardware/Motherboard/Lpc/F718XX.cs
//            - the constructor: counts per chip
//            - Update(): voltages, temperatures, fans, duties
//            - ReadByte() and the constants: the plain address/data pair,
//              VOLTAGE_BASE_REG, TEMPERATURE_BASE_REG, TEMPERATURE_CONFIG_REG,
//              FAN_TACHOMETER_REG, FAN_PWM_REG
//            - SetControl, SaveDefaultFanPwmControl,
//              RestoreDefaultFanPwmControl and WriteByte, lines 52-243: the
//              duty written to FAN_PWM_REG, and how a byte is written
//
//! Turning the registers of a Fintek F718xx chip into sensor readings.
//!
//! A plain address and data pair behind the base, one flat space of 256
//! registers, no banks and nothing to check a read against
//! (`crate::motherboard::hwm`, `AccessScheme::Flat`).
//!
//! # Where this file parts from the template
//!
//! - **The F71858's temperatures**: sixteen bits, and in two of the four
//!   table modes this file reads the sign differently from the template;
//!   above 0 and below 128 °C the two agree. The template's two markers of
//!   no reading (`0xBB`, `0xCC`) are kept.
//! - **The F71858's fans**: four in the template, three here.
//! - **A fan counter at nought**: no reading in the template, nought here,
//!   as for a counter at its limit.
//! - **Outputs**: the template reads a duty on three chips only, and on the
//!   F71878AD from a register of its own (`PWM_VALUES_OFFSET`); here every
//!   chip has three or four outputs, the duty at `0xA3 + 16n` in PWM mode
//!   and none that can be read in speed mode.
//! - **The F71808E's seventh voltage input** is reserved: the template reports
//!   nought for it. Left out here.
//! - **Which chips are written.** The template writes three (the F71882, the
//!   F71889AD and the F71878AD, also known as the F71868A). Written here is
//!   every chip of the table, decided on 2026-10-18 - but not the F71858,
//!   whose outputs have no manual duty (below), and not the F71811, which
//!   the template alone describes.
//! - **How an output is taken over.** The template writes the duty and never
//!   the mode, so on an output the board regulates its duty is the board's
//!   again at once, and in speed mode it lands in the low byte of the speed
//!   target. Here the output is set to manual PWM mode, both bits, whatever
//!   it was in - decided on 2026-10-18, so that every output is regulated by
//!   its duty - and the hand-back puts both back. The F71858 has no manual
//!   PWM mode - its field value 3 is reserved, and manual with the PWM bit
//!   set is refused - so it is read and not written.
//!
//! # Indices
//!
//! Voltages and temperatures keep the template's order, which the board table
//! names them by: voltage `n` at `0x20 + n`, temperature `n` the chip's
//! `n`-th input.
//!
//! # Status
//!
//! Ported from the tables, never seen on hardware: `FromTables` (ADR-0014).

use crate::motherboard::hwm::RegisterAccess;
use crate::sensors::{
    CheckNote, Control, ControlMode, Fan, MapLine, Origin, OutputRegisters, RegisterByte, Role,
    SelfCheck, Sensors, Temperature, Verdict, Voltage,
};

/// The first voltage register; `n` at `0x20 + n`. LHM `VOLTAGE_BASE_REG`.
const VOLTAGE_BASE: u16 = 0x20;

/// 8 mV a count, on every input. LHM `Update()`.
const VOLTS_PER_COUNT: f32 = 0.008;

/// Temperatures: `0x70 + 2(n + 1)` on most chips, sixteen bits from
/// `0x70 + 2n` on the F71858. LHM `TEMPERATURE_BASE_REG`.
const TEMPERATURE_BASE: u16 = 0x70;

/// The F71858's temperature table mode. LHM `TEMPERATURE_CONFIG_REG`.
const TEMPERATURE_CONFIG: u16 = 0x69;

/// The fan counters, big endian, `0xA0 + 16n`. LHM `FAN_TACHOMETER_REG`.
const FAN_BASE: u16 = 0xA0;

/// `1500000 / count`. LHM `Update()`.
const FAN_NUMERATOR: f32 = 1_500_000.0;

/// A count at or above this is a fan that sends no pulses. LHM `Update()`.
const FAN_COUNT_STOPPED: u16 = 0x0FFF;

/// The duty, `0xA3 + 16n`. LHM `FAN_PWM_REG`.
const DUTY_BASE: u16 = 0xA3;

/// The speed target's high byte, `0xA2 + 16n`: in speed mode the duty's
/// register is its low byte.
const TARGET_BASE: u16 = 0xA2;

/// Two bits per output: `2n` PWM (set) or speed (clear), `2n + 1` manual
/// (set) or automatic (clear).
const PWM_ENABLE: u16 = 0x96;

/// Bit 2: powered down; bits 0 and 1 both clear: monitoring off.
const START: u16 = 0x01;

/// How a chip reads its temperatures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Temperatures {
    /// A signed byte, from `0x72` on.
    Bytes(usize),
    /// Sixteen bits from `0x70` on: the F71858.
    Words,
}

/// One chip's map.
#[derive(Debug)]
struct Layout {
    id: u16,
    name: &'static str,
    voltages: usize,
    /// A voltage input the chip reserves.
    reserved_voltage: Option<usize>,
    temperatures: Temperatures,
    fans: usize,
    outputs: usize,
}

/// Counts from the template's constructor; outputs and the F71858's fans as
/// the head of this file says.
const LAYOUTS: &[Layout] = &[
    Layout {
        id: 0x0507,
        name: "Fintek F71858",
        voltages: 3,
        reserved_voltage: None,
        temperatures: Temperatures::Words,
        fans: 3,
        outputs: 3,
    },
    Layout {
        id: 0x0541,
        name: "Fintek F71882",
        voltages: 9,
        reserved_voltage: None,
        temperatures: Temperatures::Bytes(3),
        fans: 4,
        outputs: 4,
    },
    Layout {
        id: 0x0601,
        name: "Fintek F71862",
        voltages: 9,
        reserved_voltage: None,
        temperatures: Temperatures::Bytes(3),
        fans: 3,
        outputs: 3,
    },
    Layout {
        id: 0x0723,
        name: "Fintek F71889F",
        voltages: 9,
        reserved_voltage: None,
        temperatures: Temperatures::Bytes(3),
        fans: 3,
        outputs: 3,
    },
    Layout {
        id: 0x0814,
        name: "Fintek F71869",
        voltages: 9,
        reserved_voltage: None,
        temperatures: Temperatures::Bytes(3),
        fans: 3,
        outputs: 3,
    },
    Layout {
        id: 0x0901,
        name: "Fintek F71808E",
        voltages: 9,
        reserved_voltage: Some(6),
        temperatures: Temperatures::Bytes(2),
        fans: 3,
        outputs: 3,
    },
    Layout {
        id: 0x0909,
        name: "Fintek F71889ED",
        voltages: 9,
        reserved_voltage: None,
        temperatures: Temperatures::Bytes(3),
        fans: 3,
        outputs: 3,
    },
    Layout {
        id: 0x1005,
        name: "Fintek F71889AD",
        voltages: 9,
        reserved_voltage: None,
        temperatures: Temperatures::Bytes(3),
        fans: 3,
        outputs: 3,
    },
    Layout {
        id: 0x1007,
        name: "Fintek F71869A/F71811",
        voltages: 9,
        reserved_voltage: None,
        temperatures: Temperatures::Bytes(3),
        fans: 3,
        outputs: 3,
    },
    Layout {
        id: 0x1106,
        name: "Fintek F71878AD",
        voltages: 9,
        reserved_voltage: None,
        temperatures: Temperatures::Bytes(3),
        fans: 3,
        outputs: 3,
    },
    Layout {
        id: 0x1118,
        name: "Fintek F71811",
        voltages: 9,
        reserved_voltage: None,
        temperatures: Temperatures::Bytes(3),
        fans: 3,
        outputs: 3,
    },
];

fn layout(chip_id: u16) -> Option<&'static Layout> {
    LAYOUTS.iter().find(|layout| layout.id == chip_id)
}

/// Whether a map covers this chip.
pub fn supports(chip_id: u16) -> bool {
    layout(chip_id).is_some()
}

/// Human readable designation of a chip this module covers.
pub fn name(chip_id: u16) -> Option<&'static str> {
    layout(chip_id).map(|layout| layout.name)
}

/// Reads every sensor of a chip. `None` where no map covers it.
pub fn read(chip_id: u16, registers: &dyn RegisterAccess) -> Option<Sensors> {
    let layout = layout(chip_id)?;
    Some(Sensors {
        voltages: read_voltages(layout, registers),
        temperatures: read_temperatures(layout, registers),
        fans: read_fans(layout, registers),
        controls: read_controls(layout, registers),
    })
}

fn read_voltages(layout: &Layout, registers: &dyn RegisterAccess) -> Vec<Voltage> {
    (0..layout.voltages)
        .filter(|&index| Some(index) != layout.reserved_voltage)
        .filter_map(|index| {
            let register = VOLTAGE_BASE + u16::try_from(index).ok()?;
            Some(Voltage {
                index,
                volts: f32::from(registers.byte(register)?) * VOLTS_PER_COUNT,
                name: None,
            })
        })
        .collect()
}

/// The input names: `TEMP1` to `TEMP3`.
const TEMPERATURE_NAMES: [&str; 3] = ["TEMP1", "TEMP2", "TEMP3"];

fn read_temperatures(layout: &Layout, registers: &dyn RegisterAccess) -> Vec<Temperature> {
    let (count, words) = match layout.temperatures {
        Temperatures::Bytes(count) => (count, false),
        Temperatures::Words => (3, true),
    };
    let config = registers.byte(TEMPERATURE_CONFIG);
    // Every layout names at most the three inputs there are names for.
    TEMPERATURE_NAMES
        .iter()
        .take(count)
        .enumerate()
        .map(|(index, &name)| {
            let offset = u16::try_from(index).unwrap_or(0) * 2;
            let celsius = if words {
                word_celsius(
                    config,
                    registers.byte(TEMPERATURE_BASE + offset),
                    registers.byte(TEMPERATURE_BASE + offset + 1),
                )
            } else {
                registers
                    .byte(TEMPERATURE_BASE + offset + 2)
                    .and_then(byte_celsius)
            };
            Temperature {
                index,
                name,
                origin: Origin::Input,
                celsius,
            }
        })
        .collect()
}

/// A signed byte, a reading only above nought and below 127 (LHM `Update()`).
fn byte_celsius(raw: u8) -> Option<f32> {
    let value = raw.cast_signed();
    (value > 0 && value < i8::MAX).then(|| f32::from(value))
}

/// The F71858's sixteen bits: with bit 0 of the table mode set the sign is
/// bit 0 and the value eleven bits from bit 5, otherwise the sign is bit 15
/// and the value ten bits; an eighth of a degree a count, less 128 °C where
/// the sign is set. A high byte of `0xBB` or `0xCC` is no reading (LHM
/// `Update()`).
fn word_celsius(config: Option<u8>, high: Option<u8>, low: Option<u8>) -> Option<f32> {
    let (config, high, low) = (config?, high?, low?);
    if high == 0xBB || high == 0xCC {
        return None;
    }
    let raw = u16::from_be_bytes([high, low]);
    let (negative, value) = if config & 0x01 != 0 {
        (raw & 0x0001 != 0, (raw >> 5) & 0x07FF)
    } else {
        (raw & 0x8000 != 0, (raw >> 5) & 0x03FF)
    };
    let celsius = f32::from(value) * 0.125;
    Some(if negative { celsius - 128.0 } else { celsius })
}

fn read_fans(layout: &Layout, registers: &dyn RegisterAccess) -> Vec<Fan> {
    (0..layout.fans)
        .map(|index| {
            let base = FAN_BASE + 16 * u16::try_from(index).unwrap_or(0);
            let rpm = registers
                .byte(base)
                .zip(registers.byte(base + 1))
                .map(|(high, low)| {
                    let count = u16::from_be_bytes([high, low]);
                    if count == 0 || count >= FAN_COUNT_STOPPED {
                        return 0;
                    }
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "a positive speed below 1.5 million"
                    )]
                    let rpm = (FAN_NUMERATOR / f32::from(count)).round() as u32;
                    rpm
                });
            Fan::speed_only(index, rpm)
        })
        .collect()
}

/// What an output's two bits of `0x96` say: automatic where the manual bit
/// is clear; a duty where it is set in PWM mode; a speed target where it is
/// set in speed mode.
fn decode_mode(enable: Option<u8>, index: usize) -> ControlMode {
    let Some(enable) = enable else {
        return ControlMode::Unknown(0xFF);
    };
    let bits = (enable >> (2 * index)) & 0x03;
    match bits {
        0 | 1 => ControlMode::Automatic,
        3 => ControlMode::Manual,
        _ => ControlMode::SpeedCruise,
    }
}

fn read_controls(layout: &Layout, registers: &dyn RegisterAccess) -> Vec<Control> {
    let enable = registers.byte(PWM_ENABLE);
    (0..layout.outputs)
        .map(|index| {
            let pwm_mode = enable.is_some_and(|byte| byte & (1 << (2 * index)) != 0);
            let register = DUTY_BASE + 16 * u16::try_from(index).unwrap_or(0);
            Control {
                index,
                // The register is a duty in PWM mode only; in speed mode it
                // is the low byte of a target.
                duty_percent: if pwm_mode {
                    registers
                        .byte(register)
                        .map(|duty| f32::from(duty) * 100.0 / 255.0)
                } else {
                    None
                },
                mode: decode_mode(enable, index),
                dc_output: false,
            }
        })
        .collect()
}

/// Every output as raw bytes: what a takeover would save - the mode
/// register, the duty, and the speed target's high byte that shares it.
pub fn read_outputs(chip_id: u16, registers: &dyn RegisterAccess) -> Option<Vec<OutputRegisters>> {
    let layout = layout(chip_id)?;
    let byte = |address| RegisterByte {
        address,
        value: registers.byte(address),
    };
    let enable = registers.byte(PWM_ENABLE);
    Some(
        (0..layout.outputs)
            .map(|index| {
                let step = 16 * u16::try_from(index).unwrap_or(0);
                OutputRegisters {
                    index,
                    decoded: decode_mode(enable, index),
                    registers: vec![
                        (Role::Mode, byte(PWM_ENABLE)),
                        (Role::Setpoint, byte(DUTY_BASE + step)),
                        (Role::Setpoint, byte(TARGET_BASE + step)),
                    ],
                }
            })
            .collect(),
    )
}

/// The chips whose outputs are written in manual PWM mode: every chip of the
/// table but the F71858 (`0x0507`, no such mode) and the F71811 (`0x1118`,
/// which the template alone describes).
const WRITTEN: [u16; 9] = [
    0x0541, 0x0601, 0x0723, 0x0814, 0x0901, 0x0909, 0x1005, 0x1007, 0x1106,
];

/// How one output of a chip is taken over and given back (ADR-0173).
///
/// - **Saved:** `0x96`, the duty, and the speed target's high byte beside it
///   - what `read_outputs` shows.
/// - **Taken over:** the output's two bits of `0x96` set - manual, PWM - and
///   the other outputs' bits kept, then the duty to `0xA3 + 16n`. The PWM
///   bit is set as well as the manual bit (see the head of this file).
/// - **Reported:** where it is written; the duty is read back there, and the
///   check confirms only the write.
/// - **Given back:** the duty byte first - in speed mode the low byte of the
///   target - then of `0x96` only this output's two bits.
pub(crate) fn output_map(
    chip_id: u16,
    index: usize,
) -> Option<crate::motherboard::takeover::OutputMap> {
    use crate::motherboard::takeover::{Bits, FINTEK_STATE_KIND, Field, OutputMap};

    let layout = layout(chip_id)?;
    if !WRITTEN.contains(&chip_id) || index >= layout.outputs {
        return None;
    }
    let step = 16 * u16::try_from(index).ok()?;
    let field = 0b11u8 << (2 * index);
    let mode_bits = Bits {
        register: PWM_ENABLE,
        mask: field,
        value: field,
    };
    let duty = Field::byte(DUTY_BASE + step);
    Some(OutputMap {
        kind: FINTEK_STATE_KIND,
        saved: vec![PWM_ENABLE, DUTY_BASE + step, TARGET_BASE + step],
        mode: PWM_ENABLE,
        mode_bits,
        mode_own: field,
        before: Vec::new(),
        after: Vec::new(),
        envelope: None,
        duty,
        reported: duty,
    })
}

/// Nothing in the monitor's registers can contradict the map: the vendor is
/// in the configuration space. What can be said is whether the chip
/// monitors at all.
pub fn self_check(registers: &dyn RegisterAccess, _sensors: &Sensors) -> SelfCheck {
    let start = registers.byte(START);
    let running = start.is_some_and(|byte| byte & 0x04 == 0 && byte & 0x03 != 0);
    SelfCheck {
        verdict: Verdict::Impossible,
        notes: vec![CheckNote {
            key: "monitoring",
            passed: running,
            detail: start.map_or_else(
                || "the start register did not answer".to_owned(),
                |byte| format!("start register 0x{byte:02X}"),
            ),
        }],
    }
}

/// Where every reading comes from, for the hardware report.
pub fn register_map(chip_id: u16, registers: &dyn RegisterAccess) -> Option<Vec<MapLine>> {
    let layout = layout(chip_id)?;
    let sensors = read(chip_id, registers)?;
    let byte = |address| RegisterByte {
        address,
        value: registers.byte(address),
    };
    let mut lines = vec![
        MapLine {
            what: "start".to_owned(),
            registers: vec![byte(START)],
            meaning: "bit 2 powered down, bits 0-1 monitoring".to_owned(),
        },
        MapLine {
            what: "pwm enable".to_owned(),
            registers: vec![byte(PWM_ENABLE)],
            meaning: "per output: bit 2n PWM, bit 2n+1 manual".to_owned(),
        },
    ];
    for voltage in &sensors.voltages {
        let register = VOLTAGE_BASE + u16::try_from(voltage.index).unwrap_or(0);
        lines.push(MapLine {
            what: format!("V{}", voltage.index),
            registers: vec![byte(register)],
            meaning: format!("{:.3} V", voltage.volts),
        });
    }
    for temperature in &sensors.temperatures {
        let offset = u16::try_from(temperature.index).unwrap_or(0) * 2;
        let list = match layout.temperatures {
            Temperatures::Words => vec![
                byte(TEMPERATURE_BASE + offset),
                byte(TEMPERATURE_BASE + offset + 1),
                byte(TEMPERATURE_CONFIG),
            ],
            Temperatures::Bytes(_) => vec![byte(TEMPERATURE_BASE + offset + 2)],
        };
        lines.push(MapLine {
            what: format!("T{} {}", temperature.index, temperature.name),
            registers: list,
            meaning: temperature
                .celsius
                .map_or_else(|| "no reading".to_owned(), |value| format!("{value:.1} C")),
        });
    }
    for fan in &sensors.fans {
        let base = FAN_BASE + 16 * u16::try_from(fan.index).unwrap_or(0);
        lines.push(MapLine {
            what: format!("F{}", fan.index),
            registers: vec![byte(base), byte(base + 1)],
            meaning: fan
                .rpm
                .map_or_else(|| "no reading".to_owned(), |rpm| format!("{rpm} rpm")),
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

    const F71882: u16 = 0x0541;
    const F71808E: u16 = 0x0901;
    const F71858: u16 = 0x0507;

    #[test]
    fn voltages_are_eight_millivolts_a_count() {
        let chip = registers(&[(0x20, 125), (0x28, 200)]);
        let sensors = read(F71882, &chip).expect("a map");
        assert!((sensors.voltages[0].volts - 1.0).abs() < 1e-5);
        assert!(
            (sensors
                .voltages
                .iter()
                .find(|v| v.index == 8)
                .expect("V8")
                .volts
                - 1.6)
                .abs()
                < 1e-5
        );
    }

    #[test]
    fn the_f71808e_reserves_its_seventh_input() {
        let chip = registers(
            &(0x20..0x29)
                .map(|register| (register, 100))
                .collect::<Vec<_>>(),
        );
        let sensors = read(F71808E, &chip).expect("a map");
        assert!(sensors.voltages.iter().all(|voltage| voltage.index != 6));
        assert_eq!(sensors.voltages.len(), 8);
        assert_eq!(sensors.temperatures.len(), 2);
    }

    #[test]
    fn temperatures_are_signed_bytes_from_0x72() {
        let chip = registers(&[(0x72, 41), (0x74, 0), (0x76, 0x7F)]);
        let sensors = read(F71882, &chip).expect("a map");
        assert_eq!(sensors.temperatures[0].celsius, Some(41.0));
        // Nought and 127 are no readings.
        assert_eq!(sensors.temperatures[1].celsius, None);
        assert_eq!(sensors.temperatures[2].celsius, None);
    }

    #[test]
    fn the_f71858_reads_sixteen_bits() {
        // 45.5 °C: 364 eighths, bits 5..14 of the word with mode 0.
        let raw: u16 = 364 << 5;
        let [high, low] = raw.to_be_bytes();
        let chip = registers(&[
            (0x69, 0x00),
            (0x70, high),
            (0x71, low),
            (0x72, 0xBB),
            (0x73, 0),
        ]);
        let sensors = read(F71858, &chip).expect("a map");
        assert_eq!(sensors.temperatures[0].celsius, Some(45.5));
        assert_eq!(sensors.temperatures[1].celsius, None);
    }

    #[test]
    fn a_fan_is_one_and_a_half_million_over_its_count() {
        let chip = registers(&[
            (0xA0, 0x02),
            (0xA1, 0xEE),
            (0xB0, 0),
            (0xB1, 0),
            (0xC0, 0x0F),
            (0xC1, 0xFF),
        ]);
        let sensors = read(F71882, &chip).expect("a map");
        assert_eq!(sensors.fans[0].rpm, Some(2000));
        assert_eq!(sensors.fans[1].rpm, Some(0));
        assert_eq!(sensors.fans[2].rpm, Some(0));
    }

    #[test]
    fn an_output_s_duty_is_read_in_pwm_mode_only() {
        // Output 0: manual PWM (bits 0 and 1); output 1: automatic.
        let chip = registers(&[(0x96, 0b0000_0011), (0xA3, 0x80), (0xB3, 0x40)]);
        let sensors = read(F71882, &chip).expect("a map");
        assert_eq!(sensors.controls[0].mode, ControlMode::Manual);
        assert!(sensors.controls[0].duty_percent.is_some());
        assert_eq!(sensors.controls[1].mode, ControlMode::Automatic);
        assert_eq!(sensors.controls[1].duty_percent, None);
    }

    #[test]
    fn the_self_check_has_nothing_to_decide() {
        let chip = registers(&[(0x01, 0x03)]);
        let sensors = read(F71882, &chip).expect("a map");
        let check = self_check(&chip, &sensors);
        assert_eq!(check.verdict, Verdict::Impossible);
        assert!(check.notes[0].passed);
    }
}
