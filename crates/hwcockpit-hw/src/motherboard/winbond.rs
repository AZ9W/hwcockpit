// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor, commit 2236d44b1182882a21c51419dc33dfdd97d47d43
//          LibreHardwareMonitorLib/Hardware/Motherboard/Lpc/W836XX.cs
//            - constructor, lines 40-171: vendor check, PECI flags, register
//              lists and counts per chip
//            - Update(), lines 300-402: how the registers become readings
//            - lines 504-527: register constants, fan divisor bits
//            - lines 78-171 and SetControl, SaveDefaultFanPwmControl and
//              RestoreDefaultFanPwmControl, lines 194-297: the outputs each
//              chip is written at, and the bits a takeover clears
//
//! Turning the registers of a Winbond W836xx chip into sensor readings.
//!
//! The Nuvoton chips descend from these, and the access is the same: an
//! address and a data port behind the base, a bank selected through `0x4E`
//! (`crate::motherboard::hwm`, `AccessScheme::Banked`). What differs is the
//! map, and it differs between two groups:
//!
//! - **W83627EHF, W83627DHG(-P), W83667HG(-B)**: voltages at 8 mV a count,
//!   five fans, three outputs.
//! - **W83627HF, W83627THF, W83687THF**: voltages at 16 mV a count with a
//!   second formula for the core voltage, three fans.
//!
//! # Where this file parts from the template
//!
//! - **The core voltage on the W83627HF.** The template applies the VRM9
//!   formula to all three chips of the second group with an offset of
//!   0.69 V. Here it applies on the THF and the 687THF only, which have the
//!   register that selects it, with an offset of 0.70 V.
//! - **A fan counter at nought.** The template divides by it and reports an
//!   infinite speed; here it reads nought, as for a counter at its limit.
//! - **Which fan divisor to use.** The template works out a better divisor
//!   and never writes it. Here none is worked out and none written: the
//!   divisor the board set is the one read (ADR-0087).
//! - **The low bits of a W83627THF output's duty** are reserved and masked
//!   here; the template does not mask them.
//! - **Outputs of the W83687THF.** The template offers none. Three are read
//!   and written here, at the THF's registers, decided on 2026-10-18; its
//!   duty is the whole byte, the reserved bits being the W83627THF's alone.
//! - **A duty written to a W83627THF** keeps the reserved low bits as they
//!   are; the template writes the whole byte.
//! - **What a hand-back puts back.** The template puts back only the mode
//!   bits it cleared and leaves the duty where it set it, and on the
//!   W83627HF, which has no mode bits, it puts back nothing. Here every saved
//!   byte goes back, the duty first (`crate::motherboard::takeover`).
//!
//! # Indices
//!
//! Voltages and temperatures keep the template's order, because the board
//! table names them by it (`crate::motherboard::board`): voltages in the
//! order of the template's register list, temperatures `CPUTIN`, `AUXTIN`,
//! `SYSTIN`.
//!
//! # Status
//!
//! Ported from the tables, never seen on hardware: `FromTables` (ADR-0014).
//! Every function is exercised by tests against hand-set registers.

use crate::motherboard::hwm::RegisterAccess;
use crate::sensors::{
    CheckNote, Control, ControlMode, Fan, MapLine, Origin, OutputRegisters, RegisterByte, Role,
    SelfCheck, Sensors, Temperature, Verdict, Voltage,
};

/// The vendor register: `0x4F`, low byte with bit 7 of the bank register
/// clear, high byte with it set. LHM `W836XX.cs:487-491, 509-514`.
const VENDOR_LOW_REGISTER: u16 = 0x004F;
const VENDOR_HIGH_REGISTER: u16 = 0x804F;

/// Winbond's vendor identifier. LHM `W836XX.cs:518` (`WINBOND_VENDOR_ID`).
const VENDOR: u16 = 0x5CA3;

/// The battery monitor's enable, bit 0. LHM `W836XX.cs:334`.
const VBAT_MONITOR_REGISTER: u16 = 0x005D;

/// The battery input. LHM `W836XX.cs:307, 512` (bank 5, `0x51`).
const VBAT_REGISTER: u16 = 0x0551;

/// Selects the core voltage formula on the THF and the 687THF, bit 0.
const VRM_REGISTER: u16 = 0x0018;

/// Which temperature inputs read PECI. LHM `W836XX.cs:51-69, 509`.
const TEMPERATURE_SOURCE_REGISTER: u16 = 0x0049;

/// The temperature inputs in the template's order. LHM `W836XX.cs:522-523`:
/// bank 1 `0x50`, bank 2 `0x50`, bank 0 `0x27`.
const TEMPERATURES: [(u16, &str); 3] = [(0x0150, "CPUTIN"), (0x0250, "AUXTIN"), (0x0027, "SYSTIN")];

/// What a temperature may read and still be one. LHM `W836XX.cs:355`.
const TEMPERATURE_CEILING: f32 = 125.0;
const TEMPERATURE_FLOOR: f32 = -55.0;

/// The fan counters. LHM `W836XX.cs:520-521`.
const FAN_COUNT_REGISTERS: [u16; 5] = [0x0028, 0x0029, 0x002A, 0x003F, 0x0553];

/// Where each fan's divisor bits are: (register, bit) for bits 0, 1 and 2.
/// LHM `W836XX.cs:516-519`, as bit positions in the five registers read as
/// one number.
const FAN_DIVISOR_BITS: [[(u16, u8); 3]; 5] = [
    [(0x47, 4), (0x47, 5), (0x5D, 5)],
    [(0x47, 6), (0x47, 7), (0x5D, 6)],
    [(0x4B, 6), (0x4B, 7), (0x5D, 7)],
    [(0x59, 0), (0x59, 1), (0x4C, 7)],
    [(0x59, 2), (0x59, 3), (0x59, 7)],
];

/// Smart Fan IV, one bit an output, on the W83667HG(-B). LHM
/// `W836XX.cs:125-126`.
const SMART_FAN_4_REGISTER: u16 = 0x7C;

/// The register the template clears a bit of beside it, LHM
/// `W836XX.cs:127-128`. On the chips that have a fourth output `0x62` holds
/// that output's mode and tolerance; the W83667HG has none, and what the bit
/// does there is not known.
const TERTIARY_REGISTER: u16 = 0x62;

/// The fan counter's limit: no pulses. LHM `W836XX.cs:380`.
const FAN_COUNT_STOPPED: u8 = 0xFF;

/// `1350000 / (count * divisor)`. LHM `W836XX.cs:380`.
const FAN_NUMERATOR: f32 = 1_350_000.0;

/// One fan output: where its duty is, and where its mode is.
#[derive(Debug, Clone, Copy)]
struct Output {
    /// The duty register: written and read.
    duty: u16,
    /// The mode field: register and shift of its two bits; none on the
    /// W83627HF, whose outputs have no automatic mode.
    mode: Option<(u16, u8)>,
    /// The DC/PWM selection bit in the mode register.
    dc_bit: Option<u8>,
    /// The bit in `0x7C` that says Smart Fan IV, on the W83667HG(-B).
    smart_fan_4: Option<u8>,
    /// The bit in `0x62` the template clears beside it, on the W83667HG(-B)'s
    /// first and third output (LHM `W836XX.cs:127-128`).
    tertiary: Option<u8>,
}

/// The outputs of the first group. Duty LHM `W836XX.cs:89`; mode fields
/// `{0x04, 0x04, 0x12}` with shifts `{2, 4, 1}`, DC bits `{0, 1, 0}`.
const EHF_OUTPUTS: [Output; 3] = [
    Output {
        duty: 0x01,
        mode: Some((0x04, 2)),
        dc_bit: Some(0),
        smart_fan_4: None,
        tertiary: None,
    },
    Output {
        duty: 0x03,
        mode: Some((0x04, 4)),
        dc_bit: Some(1),
        smart_fan_4: None,
        tertiary: None,
    },
    Output {
        duty: 0x11,
        mode: Some((0x12, 1)),
        dc_bit: Some(0),
        smart_fan_4: None,
        tertiary: None,
    },
];

/// The same with the Smart Fan IV bits of `0x7C` and the bits of `0x62`,
/// LHM `W836XX.cs:122-128`.
const HG_OUTPUTS: [Output; 3] = [
    Output {
        smart_fan_4: Some(4),
        tertiary: Some(4),
        ..EHF_OUTPUTS[0]
    },
    Output {
        smart_fan_4: Some(5),
        ..EHF_OUTPUTS[1]
    },
    Output {
        smart_fan_4: Some(6),
        tertiary: Some(5),
        ..EHF_OUTPUTS[2]
    },
];

/// The THF's and 687THF's: the same registers, and no DC selection known.
const THF_OUTPUTS: [Output; 3] = [
    Output {
        dc_bit: None,
        ..EHF_OUTPUTS[0]
    },
    Output {
        dc_bit: None,
        ..EHF_OUTPUTS[1]
    },
    Output {
        dc_bit: None,
        ..EHF_OUTPUTS[2]
    },
];

/// The W83627HF's: two duties, nothing else. LHM `W836XX.cs:143`.
const HF_OUTPUTS: [Output; 2] = [
    Output {
        duty: 0x5A,
        mode: None,
        dc_bit: None,
        smart_fan_4: None,
        tertiary: None,
    },
    Output {
        duty: 0x5B,
        mode: None,
        dc_bit: None,
        smart_fan_4: None,
        tertiary: None,
    },
];

/// How the core voltage is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Core {
    /// Like every other input.
    Plain,
    /// VRM9 where `0x18` bit 0 says so: 4.88 mV a count and 0.70 V.
    Vrm9Selectable,
}

/// Which inputs read PECI, by the template's reading of `0x49`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Peci {
    /// No PECI.
    None,
    /// W83667HG(-B): bit 2 for the first input, bit 6 for the second.
    Hg,
    /// W83627DHG(-P): any source in the low or high three bits.
    Dhg,
}

/// One chip's map.
#[derive(Debug)]
struct Layout {
    id: u16,
    name: &'static str,
    /// The voltage registers, in the template's order.
    voltages: &'static [u16],
    volts_per_count: f32,
    core: Core,
    fans: usize,
    outputs: &'static [Output],
    peci: Peci,
    /// Whether the W83627THF's reserved low duty bits are masked.
    duty_mask: u8,
}

/// The first group's ten voltages; the DHG and HG have the first nine.
/// LHM `W836XX.cs:83-84, 98-99, 114-115`.
const EHF_VOLTAGES: [u16; 10] = [
    0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x550, 0x551, 0x552,
];

/// The second group's seven, as the template reads them. LHM
/// `W836XX.cs:138-139, 150-151, 165-166`. The W83627HF also has inputs at
/// `0x25` and `0x26`, which the template's board table has no index for.
const HF_VOLTAGES: [u16; 7] = [0x20, 0x21, 0x22, 0x23, 0x24, 0x550, 0x551];

const LAYOUTS: &[Layout] = &[
    Layout {
        id: 0x8850,
        name: "Winbond W83627EHF",
        voltages: &EHF_VOLTAGES,
        volts_per_count: 0.008,
        core: Core::Plain,
        fans: 5,
        outputs: &EHF_OUTPUTS,
        peci: Peci::None,
        duty_mask: 0xFF,
    },
    Layout {
        id: 0x8860,
        name: "Winbond W83627EHF",
        voltages: &EHF_VOLTAGES,
        volts_per_count: 0.008,
        core: Core::Plain,
        fans: 5,
        outputs: &EHF_OUTPUTS,
        peci: Peci::None,
        duty_mask: 0xFF,
    },
    Layout {
        id: 0xA020,
        name: "Winbond W83627DHG",
        voltages: EHF_NINE,
        volts_per_count: 0.008,
        core: Core::Plain,
        fans: 5,
        outputs: &EHF_OUTPUTS,
        peci: Peci::Dhg,
        duty_mask: 0xFF,
    },
    Layout {
        id: 0xB070,
        name: "Winbond W83627DHG-P",
        voltages: EHF_NINE,
        volts_per_count: 0.008,
        core: Core::Plain,
        fans: 5,
        outputs: &EHF_OUTPUTS,
        peci: Peci::Dhg,
        duty_mask: 0xFF,
    },
    Layout {
        id: 0xA510,
        name: "Winbond W83667HG",
        voltages: EHF_NINE,
        volts_per_count: 0.008,
        core: Core::Plain,
        fans: 5,
        outputs: &HG_OUTPUTS,
        peci: Peci::Hg,
        duty_mask: 0xFF,
    },
    Layout {
        id: 0xB350,
        name: "Winbond W83667HG-B",
        voltages: EHF_NINE,
        volts_per_count: 0.008,
        core: Core::Plain,
        fans: 5,
        outputs: &HG_OUTPUTS,
        peci: Peci::Hg,
        duty_mask: 0xFF,
    },
    Layout {
        id: 0x5217,
        name: "Winbond W83627HF",
        voltages: &HF_VOLTAGES,
        volts_per_count: 0.016,
        core: Core::Plain,
        fans: 3,
        outputs: &HF_OUTPUTS,
        peci: Peci::None,
        duty_mask: 0xFF,
    },
    Layout {
        id: 0x523A,
        name: "Winbond W83627HF",
        voltages: &HF_VOLTAGES,
        volts_per_count: 0.016,
        core: Core::Plain,
        fans: 3,
        outputs: &HF_OUTPUTS,
        peci: Peci::None,
        duty_mask: 0xFF,
    },
    Layout {
        id: 0x5241,
        name: "Winbond W83627HF",
        voltages: &HF_VOLTAGES,
        volts_per_count: 0.016,
        core: Core::Plain,
        fans: 3,
        outputs: &HF_OUTPUTS,
        peci: Peci::None,
        duty_mask: 0xFF,
    },
    Layout {
        id: 0x8280,
        name: "Winbond W83627THF",
        voltages: &HF_VOLTAGES,
        volts_per_count: 0.016,
        core: Core::Vrm9Selectable,
        fans: 3,
        outputs: &THF_OUTPUTS,
        peci: Peci::None,
        // Bits 0-3 are reserved on the THF.
        duty_mask: 0xF0,
    },
    Layout {
        id: 0x8541,
        name: "Winbond W83687THF",
        voltages: &HF_VOLTAGES,
        volts_per_count: 0.016,
        core: Core::Vrm9Selectable,
        fans: 3,
        outputs: &THF_OUTPUTS,
        peci: Peci::None,
        duty_mask: 0xFF,
    },
];

/// The first nine of the first group's voltages.
const EHF_NINE: &[u16] = EHF_VOLTAGES.split_at(9).0;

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

/// The voltages. A register at nought is no reading (LHM `W836XX.cs:326-329`);
/// the battery only while its monitor is on (`W836XX.cs:331-343`).
fn read_voltages(layout: &Layout, registers: &dyn RegisterAccess) -> Vec<Voltage> {
    let vrm9 = layout.core == Core::Vrm9Selectable
        && registers
            .byte(VRM_REGISTER)
            .is_some_and(|byte| byte & 0x01 != 0);
    layout
        .voltages
        .iter()
        .enumerate()
        .filter_map(|(index, &register)| {
            if register == VBAT_REGISTER
                && registers
                    .byte(VBAT_MONITOR_REGISTER)
                    .is_none_or(|byte| byte & 0x01 == 0)
            {
                return None;
            }
            let count = registers.byte(register)?;
            if count == 0 {
                return None;
            }
            let volts = if index == 0 && vrm9 {
                // (count * 488 + 70000) / 100 mV.
                f32::from(count).mul_add(0.004_88, 0.70)
            } else {
                f32::from(count) * layout.volts_per_count
            };
            Some(Voltage {
                index,
                volts,
                name: None,
            })
        })
        .collect()
}

/// The temperatures. A whole degree in a signed byte at the first register,
/// and on the banked two its half in bit 7 of the next; out of range, or a
/// PECI input, is no reading. LHM `W836XX.cs:345-361`.
fn read_temperatures(layout: &Layout, registers: &dyn RegisterAccess) -> Vec<Temperature> {
    let source = registers.byte(TEMPERATURE_SOURCE_REGISTER);
    TEMPERATURES
        .iter()
        .enumerate()
        .map(|(index, &(register, name))| {
            let peci = match (layout.peci, source, index) {
                (Peci::Hg, Some(byte), 0) => byte & 0x04 != 0,
                (Peci::Hg, Some(byte), 1) => byte & 0x40 != 0,
                (Peci::Dhg, Some(byte), 0) => byte & 0x07 != 0,
                (Peci::Dhg, Some(byte), 1) => byte & 0x70 != 0,
                _ => false,
            };
            let celsius = registers.byte(register).and_then(|whole| {
                let mut halves = i32::from(whole.cast_signed()) * 2;
                if register > 0xFF {
                    halves += i32::from(registers.byte(register + 1)? >> 7);
                }
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "a few hundred halves of a degree"
                )]
                let celsius = halves as f32 / 2.0;
                (!peci && (TEMPERATURE_FLOOR..=TEMPERATURE_CEILING).contains(&celsius))
                    .then_some(celsius)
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

/// A fan's divisor, as the board set it: `1 << bits`.
fn divisor_bits(registers: &dyn RegisterAccess, fan: usize) -> Option<u8> {
    let mut bits = 0u8;
    for (position, &(register, bit)) in FAN_DIVISOR_BITS.get(fan)?.iter().enumerate() {
        if registers.byte(register)? & (1 << bit) != 0 {
            bits |= 1 << position;
        }
    }
    Some(bits)
}

/// The fans. A counter at its limit or at nought is a fan that sends no
/// pulses.
fn read_fans(layout: &Layout, registers: &dyn RegisterAccess) -> Vec<Fan> {
    (0..layout.fans)
        .map(|index| {
            let rpm = FAN_COUNT_REGISTERS.get(index).and_then(|&register| {
                let count = registers.byte(register)?;
                if count == 0 || count == FAN_COUNT_STOPPED {
                    return Some(0);
                }
                // At most 1 << 7: three bits.
                let divisor = f32::from(1u16 << divisor_bits(registers, index)?);
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "a positive speed below 1.35 million"
                )]
                Some((FAN_NUMERATOR / (f32::from(count) * divisor)).round() as u32)
            });
            Fan::speed_only(index, rpm)
        })
        .collect()
}

/// What an output's mode field says.
///
/// 0 manual, 1 Thermal Cruise, 2 Speed Cruise, 3 Smart Fan III; the W83667HG's
/// Smart Fan IV in `0x7C` (LHM `W836XX.cs:122-128`). An output without a mode
/// field is driven by its duty alone.
fn decode_mode(output: &Output, registers: &dyn RegisterAccess) -> ControlMode {
    let smart_fan_4 = output.smart_fan_4.is_some_and(|bit| {
        registers
            .byte(SMART_FAN_4_REGISTER)
            .is_some_and(|byte| byte & (1 << bit) != 0)
    });
    if smart_fan_4 {
        return ControlMode::SmartFan4;
    }
    let Some((register, shift)) = output.mode else {
        return ControlMode::Manual;
    };
    match registers.byte(register).map(|byte| (byte >> shift) & 0x03) {
        Some(0) => ControlMode::Manual,
        Some(1) => ControlMode::ThermalCruise,
        Some(2) => ControlMode::SpeedCruise,
        Some(3) => ControlMode::SmartFan3,
        Some(other) => ControlMode::Unknown(other),
        None => ControlMode::Unknown(0xFF),
    }
}

/// The outputs: the duty from its register, read back where it is written
/// (LHM `W836XX.cs:398-402`).
fn read_controls(layout: &Layout, registers: &dyn RegisterAccess) -> Vec<Control> {
    layout
        .outputs
        .iter()
        .enumerate()
        .map(|(index, output)| Control {
            index,
            duty_percent: registers
                .byte(output.duty)
                .map(|duty| f32::from(duty & layout.duty_mask) * 100.0 / 255.0),
            mode: decode_mode(output, registers),
            dc_output: match (output.mode, output.dc_bit) {
                (Some((register, _)), Some(bit)) => registers
                    .byte(register)
                    .is_some_and(|byte| byte & (1 << bit) != 0),
                _ => false,
            },
        })
        .collect()
}

/// Every output as raw bytes: what a takeover would save.
pub fn read_outputs(chip_id: u16, registers: &dyn RegisterAccess) -> Option<Vec<OutputRegisters>> {
    let layout = layout(chip_id)?;
    let byte = |address| RegisterByte {
        address,
        value: registers.byte(address),
    };
    Some(
        layout
            .outputs
            .iter()
            .enumerate()
            .map(|(index, output)| {
                let mut list = Vec::new();
                if let Some((register, _)) = output.mode {
                    list.push((Role::Mode, byte(register)));
                }
                if output.smart_fan_4.is_some() {
                    list.push((Role::Mode, byte(SMART_FAN_4_REGISTER)));
                }
                if output.tertiary.is_some() {
                    list.push((Role::Mode, byte(TERTIARY_REGISTER)));
                }
                list.push((Role::Setpoint, byte(output.duty)));
                OutputRegisters {
                    index,
                    decoded: decode_mode(output, registers),
                    registers: list,
                }
            })
            .collect(),
    )
}

/// How one output of a chip is taken over and given back (ADR-0173).
///
/// - **Saved:** the mode register, the Smart Fan IV register and `0x62`
///   where the chip has them, and the duty register - what `read_outputs`
///   shows.
/// - **Taken over:** the output's two mode bits cleared - manual, the rest of
///   the register kept, because `0x04` holds the first two outputs' fields
///   and their DC/PWM bits - then on the W83667HG(-B) its bits of `0x7C` and
///   `0x62` cleared, then the duty. LHM `W836XX.cs:204-223` (`SetControl`).
///   The W83627HF's outputs have no mode: the duty alone. On the W83627THF
///   the duty keeps the reserved low bits: its high nibble is written, the
///   low nibble as read back.
/// - **Reported:** where it is written; these chips have no separate
///   register, and the check confirms only the write.
/// - **Given back:** of `0x04`, `0x7C` and `0x62` only this output's bits.
pub(crate) fn output_map(
    chip_id: u16,
    index: usize,
) -> Option<crate::motherboard::takeover::OutputMap> {
    use crate::motherboard::takeover::{Bits, Field, OutputMap, WINBOND_STATE_KIND};

    let layout = layout(chip_id)?;
    let output = layout.outputs.get(index)?;
    let clear = |register: u16, bit: u8| Bits {
        register,
        mask: 1 << bit,
        value: 0,
    };
    let (mode, mode_bits) = match output.mode {
        Some((register, shift)) => (
            register,
            Bits {
                register,
                mask: 0x03 << shift,
                value: 0,
            },
        ),
        None => (output.duty, Bits::none(output.duty)),
    };
    let after: Vec<Bits> = output
        .smart_fan_4
        .map(|bit| clear(SMART_FAN_4_REGISTER, bit))
        .into_iter()
        .chain(output.tertiary.map(|bit| clear(TERTIARY_REGISTER, bit)))
        .collect();
    let mut saved = Vec::new();
    if output.mode.is_some() {
        saved.push(mode);
    }
    saved.push(output.duty);
    saved.extend(after.iter().map(|bits| bits.register));
    let duty = Field {
        register: output.duty,
        mask: layout.duty_mask,
        shift: 0,
    };
    Some(OutputMap {
        kind: WINBOND_STATE_KIND,
        saved,
        mode,
        mode_own: mode_bits.mask,
        mode_bits,
        before: Vec::new(),
        after,
        envelope: None,
        duty,
        reported: duty,
    })
}

/// The vendor identifier, where both of its bytes answered.
fn vendor(registers: &dyn RegisterAccess) -> Option<u16> {
    let low = registers.byte(VENDOR_LOW_REGISTER)?;
    let high = registers.byte(VENDOR_HIGH_REGISTER)?;
    Some(u16::from_be_bytes([high, low]))
}

/// The chip names its maker, and the template refuses it otherwise (LHM
/// `W836XX.cs:46-47`). Decisive where both bytes
/// answer; nothing to check where they do not.
pub fn self_check(registers: &dyn RegisterAccess, _sensors: &Sensors) -> SelfCheck {
    let found = vendor(registers);
    let note = CheckNote {
        key: "vendor",
        passed: found == Some(VENDOR),
        detail: found.map_or_else(
            || "the vendor register did not answer".to_owned(),
            |id| format!("vendor 0x{id:04X}, Winbond is 0x{VENDOR:04X}"),
        ),
    };
    SelfCheck {
        verdict: match found {
            Some(VENDOR) => Verdict::Agrees,
            Some(_) => Verdict::Contradicts,
            None => Verdict::Impossible,
        },
        notes: vec![note],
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
            what: "vendor".to_owned(),
            registers: vec![byte(VENDOR_HIGH_REGISTER), byte(VENDOR_LOW_REGISTER)],
            meaning: vendor(registers)
                .map_or_else(|| "no answer".to_owned(), |id| format!("0x{id:04X}")),
        },
        MapLine {
            what: "vbat mon".to_owned(),
            registers: vec![byte(VBAT_MONITOR_REGISTER)],
            meaning: "bit 0: battery input read".to_owned(),
        },
    ];
    if layout.core == Core::Vrm9Selectable {
        lines.push(MapLine {
            what: "vrm".to_owned(),
            registers: vec![byte(VRM_REGISTER)],
            meaning: "bit 0: core voltage by the VRM9 formula".to_owned(),
        });
    }
    if layout.peci != Peci::None {
        lines.push(MapLine {
            what: "temp source".to_owned(),
            registers: vec![byte(TEMPERATURE_SOURCE_REGISTER)],
            meaning: "which inputs read PECI".to_owned(),
        });
    }
    for (index, &register) in layout.voltages.iter().enumerate() {
        let reading = sensors
            .voltages
            .iter()
            .find(|voltage| voltage.index == index);
        lines.push(MapLine {
            what: format!("V{index}"),
            registers: vec![byte(register)],
            meaning: reading.map_or_else(
                || "no reading".to_owned(),
                |voltage| format!("{:.3} V", voltage.volts),
            ),
        });
    }
    for (index, &(register, name)) in TEMPERATURES.iter().enumerate() {
        let mut list = vec![byte(register)];
        if register > 0xFF {
            list.push(byte(register + 1));
        }
        let celsius = sensors
            .temperatures
            .get(index)
            .and_then(|reading| reading.celsius);
        lines.push(MapLine {
            what: format!("T{index} {name}"),
            registers: list,
            meaning: celsius
                .map_or_else(|| "no reading".to_owned(), |value| format!("{value:.1} C")),
        });
    }
    for fan in &sensors.fans {
        let Some(&register) = FAN_COUNT_REGISTERS.get(fan.index) else {
            continue;
        };
        lines.push(MapLine {
            what: format!("F{}", fan.index),
            registers: vec![byte(register)],
            meaning: match (fan.rpm, divisor_bits(registers, fan.index)) {
                (Some(rpm), Some(bits)) => format!("{rpm} rpm, divisor {}", 1u32 << bits),
                _ => "no reading".to_owned(),
            },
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

    const EHF: u16 = 0x8850;
    const THF: u16 = 0x8280;

    #[test]
    fn voltages_are_eight_millivolts_a_count_on_the_first_group() {
        let chip = registers(&[(0x20, 100), (0x22, 0), (0x551, 200), (0x5D, 0x01)]);
        let sensors = read(EHF, &chip).expect("a map");
        let volts = |index| {
            sensors
                .voltages
                .iter()
                .find(|voltage| voltage.index == index)
                .map(|voltage| voltage.volts)
        };
        assert!((volts(0).expect("V0") - 0.8).abs() < 1e-5);
        // Nought is no reading.
        assert_eq!(volts(2), None);
        // The battery, at index 8, while its monitor is on.
        assert!((volts(8).expect("VBAT") - 1.6).abs() < 1e-5);
    }

    #[test]
    fn the_battery_is_not_read_while_its_monitor_is_off() {
        let chip = registers(&[(0x551, 200), (0x5D, 0x00)]);
        let sensors = read(EHF, &chip).expect("a map");
        assert!(sensors.voltages.iter().all(|voltage| voltage.index != 8));
    }

    #[test]
    fn the_thf_core_voltage_follows_the_vrm_register() {
        let vrm8 = registers(&[(0x20, 100), (0x18, 0x00)]);
        let vrm9 = registers(&[(0x20, 100), (0x18, 0x01)]);
        let core = |chip: &Registers| read(THF, chip).expect("a map").voltages[0].volts;
        assert!((core(&vrm8) - 1.6).abs() < 1e-5);
        assert!((core(&vrm9) - (0.488 + 0.70)).abs() < 1e-4);
    }

    #[test]
    fn temperatures_carry_a_half_degree_on_the_banked_inputs() {
        let chip = registers(&[
            (0x150, 45),
            (0x151, 0x80),
            (0x250, 0xF6),
            (0x251, 0x00),
            (0x27, 38),
        ]);
        let sensors = read(EHF, &chip).expect("a map");
        assert_eq!(sensors.temperatures[0].name, "CPUTIN");
        assert_eq!(sensors.temperatures[0].celsius, Some(45.5));
        assert_eq!(sensors.temperatures[1].celsius, Some(-10.0));
        assert_eq!(sensors.temperatures[2].celsius, Some(38.0));
    }

    #[test]
    fn a_peci_input_is_no_reading() {
        let chip = registers(&[(0x150, 45), (0x151, 0), (0x49, 0x04)]);
        let sensors = read(0xA510, &chip).expect("a map");
        assert_eq!(sensors.temperatures[0].celsius, None);
    }

    #[test]
    fn a_fan_divides_by_its_divisor_and_nought_counts_as_stopped() {
        // Fan 1: divisor bits 1 (0x47 bit 4) -> divisor 2; count 135.
        let chip = registers(&[
            (0x28, 135),
            (0x29, 0),
            (0x2A, 0xFF),
            (0x47, 0x10),
            (0x4B, 0),
            (0x5D, 0),
        ]);
        let sensors = read(EHF, &chip).expect("a map");
        assert_eq!(sensors.fans[0].rpm, Some(5000));
        assert_eq!(sensors.fans[1].rpm, Some(0));
        assert_eq!(sensors.fans[2].rpm, Some(0));
    }

    #[test]
    fn an_output_says_its_mode_and_the_thf_masks_its_low_bits() {
        let chip = registers(&[(0x01, 0x8F), (0x04, 0b0000_0100), (0x12, 0)]);
        let ehf = read(EHF, &chip).expect("a map");
        assert_eq!(ehf.controls[0].mode, ControlMode::ThermalCruise);
        assert_eq!(ehf.controls[1].mode, ControlMode::Manual);
        let thf = read(THF, &chip).expect("a map");
        assert!(
            (thf.controls[0].duty_percent.expect("duty") - f32::from(0x80u8) * 100.0 / 255.0).abs()
                < 1e-3
        );
    }

    #[test]
    fn the_vendor_decides_the_self_check() {
        let winbond = registers(&[(0x4F, 0xA3), (0x804F, 0x5C)]);
        let other = registers(&[(0x4F, 0x34), (0x804F, 0x12)]);
        let sensors = read(EHF, &winbond).expect("a map");
        assert_eq!(self_check(&winbond, &sensors).verdict, Verdict::Agrees);
        assert_eq!(self_check(&other, &sensors).verdict, Verdict::Contradicts);
        assert_eq!(
            self_check(&registers(&[]), &sensors).verdict,
            Verdict::Impossible
        );
    }
}
