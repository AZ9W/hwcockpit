// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>)
//          LibreHardwareMonitorLib/Hardware/Motherboard/Lpc/Nct677X.cs
//            - constructor, lines 140-155: the vendor registers, the fan
//              output registers and the battery monitor of these chips
//            - lines 205-254: the chips handled in the NCT6779D's `case`,
//              their fan and output counts, the fan counters and the voltage
//              registers
//            - lines 259-453: the temperature registers per chip
//            - SetControl, lines 689-713: how an output is taken over
//            - Update(), lines 770-1075: how the registers become readings
//            - lines 1561-1565: the markers of an NCT6701D temperature
//          LibreHardwareMonitorLib/Hardware/Motherboard/Lpc/LpcIO.cs
//            - lines 374-450: the identifiers, and the two chips told apart
//              by their board
//
//! The newer Nuvoton chips: NCT6796D, NCT6796D-R, NCT6797D, NCT6798D,
//! NCT6799D and NCT6701D.
//!
//! LibreHardwareMonitor reads them in the same `case` as the NCT6779D group
//! (lines 205-219) and with the group's access: the bank select, the voltage
//! block at `0x480`, the named temperature inputs at `0x490`, the two
//! configurable channels, the thirteen bit fan counters from `0x4B0` and the
//! output registers from `0x102`/`0x109`. What differs per chip is how many
//! of each there are, where the sixth and seventh outputs report their duty,
//! the seventh monitoring channel and which sources a chip may name. That is
//! what [`Chip`] describes, one row per chip; everything else is the group's
//! code in `super`.
//!
//! # Only what is settled
//!
//! Every number here is one the template gives and the chip's register map
//! leaves no doubt about. Where a register can be read more than one way, it
//! is left out rather than guessed at:
//!
//! - **Voltage inputs 9 to 11** of the NCT6796D-R, 6798D, 6799D and 6701D.
//!   The template reads them at 8 mV a count; the chip may halve them inside,
//!   as it does the supply inputs. Not read.
//! - **The sixteenth voltage input** (`0x48F`): the template reads it; the
//!   voltage block is settled for fifteen. Not read.
//! - **The sixth and seventh outputs of the NCT6796D, 6796D-R and 6701D.**
//!   The template reads their duty at `0x017` and `0x029` (line 149); the
//!   chip may report it at `0xA09` and `0xB09` instead, where the 6797D,
//!   6798D and 6799D report theirs (line 147). A write is checked against the
//!   register an output reports in, so those outputs are not offered.
//! - **The NCT6796D's fans**: six, as the template counts them (lines
//!   220-242); a seventh counter is not read.
//! - **The seventh monitoring channel**, `0x4A0`: the template reads a half
//!   degree from `0x49E` bit 6, which is not settled for this channel. Read
//!   in whole degrees. The NCT6796D and 6797D have seven channels in the
//!   template, and the seventh is not settled on them; they get six.
//! - **`0x496`**: `TSENSOR` in the template's NCT6798D and 6799D, `AUXTIN4`
//!   on other chips of the group. Not read, and neither is the template's
//!   `TSENSOR` channel at `0x4A2`.
//! - **The NCT6701D** the template reads in whole degrees with markers of its
//!   own (lines 1561-1565), and at two monitoring channels only, fan 1's and
//!   fan 5's (lines 259-290). Here the same: whole degrees, those two
//!   channels.
//! - **Source names.** A source is named where the template's enumeration
//!   and the chip's own labels agree; ids 10 to 15 mean different things on
//!   different chips and are left unnamed. Which ids a chip may name at all
//!   is the chip's mask (`Chip::source_mask`), the template keeping none.
//!
//! # Two chips told apart by their board
//!
//! The NCT5585D answers as an NCT6796D-R and the NCT6796D-S as an NCT6799D;
//! the template tells them apart by the board's model (`LpcIO.cs`, lines
//! 381-391 and 432-443), and HardwareCockpit's detection does not. They are read
//! and written with the map of the chip they answer as, and every register
//! that map keeps is the same for both chips: the outputs (`Nct677X.cs`,
//! lines 147-152), the counters and the voltage block. What
//! the template keeps apart for them - its lists of temperature sources - the
//! reading here does not rest on: the named inputs carry the chip's own
//! labels, and a fan channel reports its source beside it (`super`, "Where
//! this parts company with LibreHardwareMonitor"). The board table knows
//! them by the template's placeholders (`board.rs`, `template_chip`).
//!
//! # Status
//!
//! Ported from the tables, never seen on hardware: `FromTables` (ADR-0014),
//! and written unproven, on the published map (ADR-0173) - not as the proven
//! group, whose proof was made on its own output map.

use super::{
    CheckNote, Control, DC_MODE_REGISTER, FAN_CHANNEL_NAMES, MapChannel, MapLine, NAMED_INPUTS,
    Origin, OutputRegisters, RegisterAccess, SOURCE_MASK, SelfCheck, Sensors, Temperature,
    channels_for, checked, fan_lines, output_line, read_celsius, read_control, read_fan,
    read_voltages, setting_lines, temperature_lines, voltage_lines, whole_degrees,
};

/// One of the newer chips, with everything its map takes as settled.
#[derive(Debug)]
pub(super) struct Chip {
    /// The table entry (`superio.rs`), as the layout is chosen by it.
    pub(super) id: u16,
    /// The voltage inputs read, one bit each.
    voltages: u16,
    /// Tacho inputs.
    fans: usize,
    /// Fan outputs offered.
    outputs: usize,
    /// The monitoring channels read, by fan, into [`MONITORING`].
    channels: &'static [usize],
    /// Which temperature source ids the chip may name, one bit each.
    source_mask: u32,
    /// Whole degrees only, with the template's markers for no reading: the
    /// NCT6701D.
    whole_degrees: bool,
}

impl Chip {
    /// Whether the chip may name that source id.
    fn names(&self, id: u8) -> bool {
        id < 32 && self.source_mask & (1u32 << id) != 0
    }
}

/// Inputs 0 to 14: the fifteen the voltage block is settled for.
const FIFTEEN: u16 = 0x7FFF;

/// Inputs 0 to 8 and 12 to 14: without the three whose scale is not settled.
const WITHOUT_9_TO_11: u16 = 0x71FF;

/// The six monitoring channels at `0x073` to `0x07D`.
const SIX: &[usize] = &[0, 1, 2, 3, 4, 5];

/// Those and the seventh at `0x4A0`.
const SEVEN: &[usize] = &[0, 1, 2, 3, 4, 5, 6];

/// Every chip described here.
///
/// The counts are the template's, narrowed where the module's description
/// leaves a part out; the test `every_newer_chip_reads_what_is_settled`
/// holds each row against the template's counts.
const CHIPS: &[Chip] = &[
    Chip {
        id: 0xD423,
        voltages: FIFTEEN,
        fans: 6,
        outputs: 5,
        channels: SIX,
        source_mask: 0xBFFF_0FFE,
        whole_degrees: false,
    },
    Chip {
        id: 0xD42A,
        voltages: WITHOUT_9_TO_11,
        fans: 7,
        outputs: 5,
        channels: SEVEN,
        source_mask: 0xBFFF_0FFE,
        whole_degrees: false,
    },
    // This chip labels its sources as the NCT6795D does, and its mask has no
    // source 7.
    Chip {
        id: 0xD451,
        voltages: FIFTEEN,
        fans: 7,
        outputs: 7,
        channels: SIX,
        source_mask: 0xBFFF_FF7E,
        whole_degrees: false,
    },
    Chip {
        id: 0xD42B,
        voltages: WITHOUT_9_TO_11,
        fans: 7,
        outputs: 7,
        channels: SEVEN,
        source_mask: 0xBFFF_0FFE,
        whole_degrees: false,
    },
    Chip {
        id: 0xD802,
        voltages: WITHOUT_9_TO_11,
        fans: 7,
        outputs: 7,
        channels: SEVEN,
        source_mask: 0xBFFF_2FFE,
        whole_degrees: false,
    },
    // The identifier's upper bits are the NCT6799D's, and so is the mask.
    Chip {
        id: 0xD806,
        voltages: WITHOUT_9_TO_11,
        fans: 7,
        outputs: 5,
        channels: &[0, 4],
        source_mask: 0xBFFF_2FFE,
        whole_degrees: true,
    },
];

/// The row of a chip, or nothing for one not described here.
pub(super) fn describe(chip_id: u16) -> Option<&'static Chip> {
    CHIPS.iter().find(|chip| chip.id == chip_id)
}

/// High bytes of the thirteen bit fan pulse counters, the low byte at the
/// next address.
///
/// LHM `Nct677X.cs:244`; the seventh, `0x4CC`, is a counter, and the
/// seventh fan's speed in revolutions is at `0x4CE` ([`FAN_RPMS`]).
const FAN_COUNTS: [u16; 7] = [0x4B0, 0x4B2, 0x4B4, 0x4B6, 0x4B8, 0x4BA, 0x4CC];

/// Where the chip reports each fan's speed directly, in revolutions: the
/// second answer the self check holds the counters against, as on the group
/// (`super::FAN_RPM_REGISTERS`), with the seventh fan's at `0x4CE`.
const FAN_RPMS: [u16; 7] = [0x4C0, 0x4C2, 0x4C4, 0x4C6, 0x4C8, 0x4CA, 0x4CE];

/// The temperature each fan regulates on, and the source it follows.
///
/// `(value register, half register, half bit, selection register)`, as on
/// the group (`super::FAN_CHANNELS`, LHM `Nct677X.cs:347-353` and `:388-394`),
/// with the seventh in whole degrees: where its half degree is, is not
/// settled.
const MONITORING: [(u16, u16, i32, u16); 7] = [
    (0x073, 0x074, 7, 0x100),
    (0x075, 0x076, 7, 0x200),
    (0x077, 0x078, 7, 0x300),
    (0x079, 0x07A, 7, 0x800),
    (0x07B, 0x07C, 7, 0x900),
    (0x07D, 0x07E, 7, 0xA00),
    (0x4A0, 0, -1, 0xB00),
];

/// Registers holding each output's mode, bits 4 to 6.
///
/// LHM `Nct677X.cs:152` (`FAN_CONTROL_MODE_REG`).
const MODES: [u16; 7] = [0x102, 0x202, 0x302, 0x802, 0x902, 0xA02, 0xB02];

/// Registers a duty is written to.
///
/// LHM `Nct677X.cs:151` (`FAN_PWM_COMMAND_REG`).
const COMMANDS: [u16; 7] = [0x109, 0x209, 0x309, 0x809, 0x909, 0xA09, 0xB09];

/// Registers each output reports the duty it drives in.
///
/// LHM `Nct677X.cs:147-148`, for the chips that report the last two at
/// `0xA09` and `0xB09`; on the others only the first five are offered
/// ([`Chip::outputs`]).
const REPORTS: [u16; 7] = [0x001, 0x003, 0x011, 0x013, 0x015, 0xA09, 0xB09];

// Every row fits the tables it is read through, or the build stops - as on
// the group (`super::KNOWN`).
#[expect(
    clippy::indexing_slicing,
    reason = "evaluated by the compiler: an index out of range stops the build and cannot panic at run time"
)]
const _: () = {
    let mut row = 0;
    while row < CHIPS.len() {
        let chip = &CHIPS[row];
        assert!(chip.fans <= FAN_COUNTS.len());
        assert!(chip.outputs <= REPORTS.len());
        let mut channel = 0;
        while channel < chip.channels.len() {
            assert!(chip.channels[channel] < MONITORING.len());
            channel += 1;
        }
        row += 1;
    }
    assert!(FAN_CHANNEL_NAMES.len() == MONITORING.len());
};

/// What a source id is called on one of these chips, where the name is the
/// same on all of them.
pub(super) fn source_name(chip: &Chip, id: u8) -> Option<&'static str> {
    if !chip.names(id) {
        return None;
    }
    Some(match id {
        1 => "SYSTIN",
        2 => "CPUTIN",
        3 => "AUXTIN0",
        4 => "AUXTIN1",
        5 => "AUXTIN2",
        6 => "AUXTIN3",
        7 => "AUXTIN4",
        8 => "SMBUSMASTER0",
        9 => "SMBUSMASTER1",
        16 => "PECI_0",
        17 => "PECI_1",
        18 => "PCH_CHIP_CPU_MAX_TEMP",
        19 => "PCH_CHIP_TEMP",
        20 => "PCH_CPU_TEMP",
        21 => "PCH_MCH_TEMP",
        22 => "AGENT0_DIMM0",
        23 => "AGENT0_DIMM1",
        24 => "AGENT1_DIMM0",
        25 => "AGENT1_DIMM1",
        26 => "BYTE_TEMP0",
        27 => "BYTE_TEMP1",
        28 => "PECI_0_CAL",
        29 => "PECI_1_CAL",
        31 => "VIRTUAL_TEMP",
        // Ten to fifteen: the template's `TSENSOR` and reserved ids, and
        // virtual temperatures, SMBus masters or `AUXTIN5` depending on the
        // chip. Valid where the mask says so, and unnamed.
        _ => return None,
    })
}

/// Reads every sensor of one of these chips.
pub(super) fn read(chip: &Chip, registers: &dyn RegisterAccess) -> Sensors {
    Sensors {
        voltages: read_voltages(registers, chip.voltages),
        temperatures: read_temperatures(chip, registers),
        fans: FAN_COUNTS
            .iter()
            .take(chip.fans)
            .enumerate()
            .filter_map(|(index, &address)| read_fan(registers, index, address))
            .collect(),
        controls: read_controls(chip, registers),
    }
}

/// A temperature register as this chip is read: with its half degree, or in
/// whole degrees with the template's markers on the NCT6701D.
fn celsius(
    chip: &Chip,
    registers: &dyn RegisterAccess,
    (register, half_register, half_bit): (u16, u16, i32),
) -> Option<f32> {
    if chip.whole_degrees {
        // LHM `Nct677X.cs:1561-1565`: `0x00`, `0xA0` and `0x7E` to `0x80`
        // are no reading. The range check of `read_celsius` refuses all but
        // the first.
        if registers.byte(register)? == 0x00 {
            return None;
        }
        return read_celsius(registers, register, 0, -1);
    }
    read_celsius(registers, register, half_register, half_bit)
}

/// The named inputs, refined by a configurable channel pointed at one, and
/// the chip's monitoring channels - as on the group (`super`).
fn read_temperatures(chip: &Chip, registers: &dyn RegisterAccess) -> Vec<Temperature> {
    let mut out = Vec::with_capacity(NAMED_INPUTS.len() + chip.channels.len());

    for (source_id, name, register) in NAMED_INPUTS {
        let mut celsius_now = registers.byte(register).and_then(whole_degrees);
        for (value_register, half_register, half_bit, _) in channels_for(registers, source_id) {
            if let Some(refined) =
                celsius(chip, registers, (value_register, half_register, half_bit))
            {
                celsius_now = Some(refined);
            }
        }
        out.push(Temperature {
            index: out.len(),
            name,
            origin: Origin::Input,
            celsius: celsius_now,
        });
    }

    for &fan in chip.channels {
        let Some(&(value_register, half_register, half_bit, selection_register)) =
            MONITORING.get(fan)
        else {
            continue;
        };
        let follows = registers
            .byte(selection_register)
            .and_then(|raw| source_name(chip, raw & SOURCE_MASK));
        out.push(Temperature {
            index: out.len(),
            name: FAN_CHANNEL_NAMES.get(fan).copied().unwrap_or("Fan source"),
            origin: Origin::FanChannel { fan, follows },
            celsius: celsius(chip, registers, (value_register, half_register, half_bit)),
        });
    }

    out
}

/// What each offered output is driving, and under whose control.
fn read_controls(chip: &Chip, registers: &dyn RegisterAccess) -> Vec<Control> {
    let dc_bits = registers.byte(DC_MODE_REGISTER);
    REPORTS
        .iter()
        .take(chip.outputs)
        .enumerate()
        .map(|(index, &reported)| {
            read_control(
                registers,
                index,
                reported,
                MODES.get(index).copied(),
                dc_bits,
            )
        })
        .collect()
}

/// `(mode, duty setting, reported duty)` of one offered output.
pub(super) fn output_registers(chip: &Chip, index: usize) -> Option<(u16, u16, u16)> {
    if index >= chip.outputs {
        return None;
    }
    Some((
        *MODES.get(index)?,
        *COMMANDS.get(index)?,
        *REPORTS.get(index)?,
    ))
}

/// The raw bytes of every offered output, for the log.
pub(super) fn read_outputs(chip: &Chip, registers: &dyn RegisterAccess) -> Vec<OutputRegisters> {
    (0..chip.outputs)
        .filter_map(|index| {
            Some(output_line(
                registers,
                index,
                output_registers(chip, index)?,
            ))
        })
        .collect()
}

/// Asks the chip whether it agrees with its map (ADR-0043), as the group is
/// asked (`super::self_check`): the identity and the bank select decide, the
/// rest supports.
///
/// One note differs. Whether a fan channel names a source the chip has is
/// asked of the selection registers against the chip's mask rather than of
/// the names: ids 10 and 11 are valid on most of these chips and mean
/// different things on different chips, and a valid source without a name
/// is no sign of a slipped map.
pub(super) fn self_check(
    chip: &Chip,
    registers: &dyn RegisterAccess,
    sensors: &Sensors,
) -> SelfCheck {
    let mut asked = 0_usize;
    let mut outside = 0_usize;
    for &fan in chip.channels {
        let Some(&(_, _, _, selection)) = MONITORING.get(fan) else {
            continue;
        };
        let Some(raw) = registers.byte(selection) else {
            continue;
        };
        asked += 1;
        if !chip.names(raw & SOURCE_MASK) {
            outside += 1;
        }
    }
    let sources = if outside == 0 {
        CheckNote::passed(
            "fan-sources",
            format!("all {asked} fan channels name a source this chip has"),
        )
    } else {
        CheckNote::failed(
            "fan-sources",
            format!("{outside} of {asked} fan channels name no source this chip has"),
        )
    };
    checked(registers, sensors, sources, &FAN_RPMS)
}

/// Where every reading comes from, for the hardware report - as the group's
/// (`super::register_map`), with this chip's inputs, channels and fans.
pub(super) fn register_map(chip: &Chip, registers: &dyn RegisterAccess) -> Vec<MapLine> {
    let sensors = read(chip, registers);
    let mut lines = setting_lines(chip.id, registers);
    lines.extend(voltage_lines(registers, &sensors, chip.voltages));
    let fan_channels: Vec<MapChannel> = chip
        .channels
        .iter()
        .enumerate()
        .filter_map(|(position, &fan)| {
            Some((NAMED_INPUTS.len() + position, fan, *MONITORING.get(fan)?))
        })
        .collect();
    lines.extend(temperature_lines(
        chip.id,
        registers,
        &sensors,
        &fan_channels,
        !chip.whole_degrees,
    ));
    lines.extend(fan_lines(
        registers,
        &sensors,
        FAN_COUNTS.get(..chip.fans).unwrap_or_default(),
    ));
    lines
}

/// The registers saved before one offered output is taken over: the group's
/// shape (`super::state_registers`).
#[cfg(test)]
fn state_registers(chip: &Chip, index: usize) -> Option<Vec<u16>> {
    let (mode, duty, _) = output_registers(chip, index)?;
    Some(super::state_of(index, mode, duty))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::motherboard::nct::{
        BANK_REGISTER_HIGH, BANK_REGISTER_LOW, CHIP_FAMILY, CHIP_FAMILY_REGISTER, VENDOR_HIGH,
        VENDOR_HIGH_REGISTER, VENDOR_LOW, VENDOR_LOW_REGISTER,
    };
    use crate::sensors::{ControlMode, Role, Verdict};

    /// Registers set by hand: there is no dump of any of these chips.
    struct Image(HashMap<u16, u8>);

    impl RegisterAccess for Image {
        fn byte(&self, address: u16) -> Option<u8> {
            self.0.get(&address).copied()
        }
    }

    fn chip(id: u16) -> &'static Chip {
        describe(id).unwrap_or_else(|| panic!("0x{id:04X} is described"))
    }

    /// A chip as it answers on a working board: its name across both banks,
    /// every voltage input at a count of its index plus 100, the battery
    /// monitor on, the named inputs at 30 to 35 degrees, both configurable
    /// channels pointed nowhere, every monitoring channel at 40.5 degrees
    /// following `PECI_0`, every fan counter at 1350 counts - a thousand
    /// revolutions - with the speed register agreeing, and every output under
    /// Smart Fan IV at a duty of its index plus `0x80`, its setting at `0x20`.
    fn image() -> Image {
        let mut bytes = HashMap::new();
        bytes.insert(VENDOR_LOW_REGISTER, VENDOR_LOW);
        bytes.insert(VENDOR_HIGH_REGISTER, VENDOR_HIGH);
        bytes.insert(CHIP_FAMILY_REGISTER, CHIP_FAMILY);
        bytes.insert(BANK_REGISTER_LOW, 0x00);
        bytes.insert(BANK_REGISTER_HIGH, 0x80);
        for (index, address) in (0x480..=0x48F_u16).enumerate() {
            bytes.insert(address, 100 + u8::try_from(index).unwrap_or(0));
        }
        bytes.insert(0x005D, 0x01);
        for (index, (_, _, register)) in NAMED_INPUTS.iter().enumerate() {
            bytes.insert(*register, 30 + u8::try_from(index).unwrap_or(0));
        }
        bytes.insert(0x496, 77);
        bytes.insert(0x621, 0x00);
        bytes.insert(0x622, 0x00);
        bytes.insert(0x027, 0xFF);
        bytes.insert(0x150, 0xFF);
        for (value, half, _, selection) in MONITORING {
            bytes.insert(value, 40);
            if half != 0 {
                bytes.insert(half, 0x80);
            }
            bytes.insert(selection, 16);
        }
        // The template's half degree bit of the seventh channel, set: a
        // reading that took it would say 40.5.
        bytes.insert(0x49E, 0x40);
        for (&count, &rpm) in FAN_COUNTS.iter().zip(&FAN_RPMS) {
            // 1350 counts: 0x2A high (42 << 5 = 1344), 6 low.
            bytes.insert(count, 0x2A);
            bytes.insert(count + 1, 0x06);
            bytes.insert(rpm, 0x03);
            bytes.insert(rpm + 1, 0xE8);
        }
        for (index, ((&mode, &command), &report)) in
            MODES.iter().zip(&COMMANDS).zip(&REPORTS).enumerate()
        {
            bytes.insert(mode, 0x40);
            bytes.insert(command, 0x20);
            bytes.insert(report, 0x80 + u8::try_from(index).unwrap_or(0));
        }
        // On the outputs whose duty is reported where it is written, the
        // last write is what they report.
        bytes.insert(0xA09, 0x85);
        bytes.insert(0xB09, 0x86);
        bytes.insert(DC_MODE_REGISTER, 0x00);
        // The registers the template reads the NCT6796D's sixth output at.
        bytes.insert(0x017, 0x11);
        bytes.insert(0x029, 0x22);
        Image(bytes)
    }

    /// What a chip is called, for a test's message.
    fn what(chip: &Chip) -> &'static str {
        COUNTS
            .iter()
            .find(|row| row.id == chip.id)
            .map_or("a chip without a row of counts", |row| row.what)
    }

    fn indices<T>(items: &[T], index: impl Fn(&T) -> usize) -> Vec<usize> {
        items.iter().map(index).collect()
    }

    /// What the template gives each chip, and what the map reads of it.
    ///
    /// `(fans, outputs, monitoring channels, voltage inputs)`. The template's
    /// numbers are LHM `Nct677X.cs`, lines 220-242 for fans and outputs,
    /// 252-253 for the voltages and 259-453 for the channels. What is read
    /// is never more, and less wherever the module's description leaves a
    /// part out.
    struct Counts {
        id: u16,
        what: &'static str,
        lhm: (usize, usize, usize, usize),
        read: (usize, usize, usize, usize),
    }

    const COUNTS: &[Counts] = &[
        Counts {
            id: 0xD423,
            what: "Nuvoton NCT6796D",
            lhm: (6, 6, 7, 16),
            read: (6, 5, 6, 15),
        },
        Counts {
            id: 0xD42A,
            what: "Nuvoton NCT6796D-R",
            lhm: (7, 7, 7, 16),
            read: (7, 5, 7, 12),
        },
        Counts {
            id: 0xD451,
            what: "Nuvoton NCT6797D",
            lhm: (7, 7, 7, 16),
            read: (7, 7, 6, 15),
        },
        Counts {
            id: 0xD42B,
            what: "Nuvoton NCT6798D",
            lhm: (7, 7, 8, 16),
            read: (7, 7, 7, 12),
        },
        Counts {
            id: 0xD802,
            what: "Nuvoton NCT6799D",
            lhm: (7, 7, 8, 16),
            read: (7, 7, 7, 12),
        },
        Counts {
            id: 0xD806,
            what: "Nuvoton NCT6701D",
            lhm: (7, 7, 2, 16),
            read: (7, 5, 2, 12),
        },
    ];

    /// Every chip here reads what is settled of it, never more than the
    /// template gives, and every row of counts has its chip.
    #[test]
    fn every_newer_chip_reads_what_is_settled() {
        for chip in CHIPS {
            let row = COUNTS
                .iter()
                .find(|row| row.id == chip.id)
                .unwrap_or_else(|| panic!("{} has no row of counts", what(chip)));
            let voltages = usize::try_from(chip.voltages.count_ones()).unwrap_or_default();
            assert_eq!(
                (chip.fans, chip.outputs, chip.channels.len(), voltages),
                row.read,
                "{}: fans, outputs, monitoring channels, voltage inputs",
                what(chip)
            );
            assert!(
                row.read.0 <= row.lhm.0
                    && row.read.1 <= row.lhm.1
                    && row.read.2 <= row.lhm.2
                    && row.read.3 <= row.lhm.3,
                "{}: more than the template gives",
                what(chip)
            );
        }
        for row in COUNTS {
            assert!(describe(row.id).is_some(), "0x{:04X}", row.id);
        }
    }

    /// None of them is the proven group, and all of them have a map.
    #[test]
    fn a_newer_chip_has_a_map_and_is_not_the_proven_group() {
        for chip in CHIPS {
            assert!(!super::super::supports(chip.id), "{}", what(chip));
            assert!(super::super::has_map(chip.id), "{}", what(chip));
        }
        assert!(super::super::supports(0xC803));
        assert!(super::super::has_map(0xC803));
        assert!(!super::super::has_map(0x8688));
    }

    /// The NCT6796D: fifteen voltages, six fans, five outputs, six channels.
    #[test]
    fn the_nct6796d_reads_what_is_settled_of_it() {
        let sensors = super::super::read(0xD423, &image());

        assert_eq!(
            indices(&sensors.voltages, |voltage| voltage.index),
            (0..15).collect::<Vec<_>>()
        );
        // 8 mV a count, twice that on the supply inputs.
        let volts = |index: usize| {
            sensors
                .voltages
                .iter()
                .find(|voltage| voltage.index == index)
                .map(|voltage| voltage.volts)
                .unwrap_or_default()
        };
        assert!((volts(0) - 0.800).abs() < 1e-5);
        assert!((volts(2) - 2.0 * 0.008 * 102.0).abs() < 1e-5, "AVSB");
        assert!((volts(9) - 0.008 * 109.0).abs() < 1e-5, "VTT at 8 mV here");
        assert_eq!(
            sensors.voltages.get(8).and_then(|voltage| voltage.name),
            Some("VBAT")
        );

        assert_eq!(sensors.fans.len(), 6);
        assert!(sensors.fans.iter().all(|fan| fan.rpm == Some(1000)));

        assert_eq!(sensors.controls.len(), 5, "the sixth reports apart");
        let first = &sensors.controls[0];
        assert!(
            (first.duty_percent.unwrap_or_default() - f32::from(0x80_u8) * 100.0 / 255.0).abs()
                < 1e-4
        );
        assert_eq!(first.mode, ControlMode::SmartFan4);

        let channels: Vec<_> = sensors
            .temperatures
            .iter()
            .filter(|temperature| matches!(temperature.origin, Origin::FanChannel { .. }))
            .collect();
        assert_eq!(channels.len(), 6);
        assert!(channels.iter().all(|channel| channel.celsius == Some(40.5)));
        assert!(channels.iter().all(|channel| matches!(
            channel.origin,
            Origin::FanChannel {
                follows: Some("PECI_0"),
                ..
            }
        )));
    }

    /// The named inputs are the group's six, `0x496` is not among them, and
    /// a configurable channel pointed at one refines it.
    #[test]
    fn the_named_inputs_are_the_group_s_six() {
        let mut image = image();
        // The second channel at CPUTIN, 31.5 degrees.
        image.0.insert(0x622, 2);
        image.0.insert(0x150, 31);
        image.0.insert(0x151, 0x80);
        for id in [0xD423_u16, 0xD42A, 0xD451, 0xD42B, 0xD802] {
            let sensors = super::super::read(id, &image);
            let inputs: Vec<(&str, Option<f32>)> = sensors
                .temperatures
                .iter()
                .filter(|temperature| temperature.origin == Origin::Input)
                .map(|temperature| (temperature.name, temperature.celsius))
                .collect();
            assert_eq!(
                inputs,
                vec![
                    ("SYSTIN", Some(30.0)),
                    ("CPUTIN", Some(31.5)),
                    ("AUXTIN0", Some(32.0)),
                    ("AUXTIN1", Some(33.0)),
                    ("AUXTIN2", Some(34.0)),
                    ("AUXTIN3", Some(35.0)),
                ],
                "0x{id:04X}"
            );
            assert!(
                !sensors
                    .temperatures
                    .iter()
                    .any(|temperature| temperature.celsius == Some(77.0)),
                "0x496 is read by nobody here"
            );
        }
    }

    /// The NCT6796D-R: twelve voltages - not the three whose scale is not
    /// settled - seven fans, five outputs, seven channels.
    #[test]
    fn the_nct6796d_r_leaves_out_the_voltages_of_unsettled_scale() {
        let sensors = super::super::read(0xD42A, &image());
        assert_eq!(
            indices(&sensors.voltages, |voltage| voltage.index),
            vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 12, 13, 14]
        );
        assert_eq!(sensors.fans.len(), 7);
        assert_eq!(sensors.controls.len(), 5);
        assert_eq!(
            sensors
                .temperatures
                .iter()
                .filter(|temperature| matches!(temperature.origin, Origin::FanChannel { .. }))
                .count(),
            7
        );
    }

    /// The seventh fan counts at `0x4CC`.
    #[test]
    fn the_seventh_fan_counts_at_0x4cc() {
        let mut image = image();
        // 675 counts: 2000 revolutions.
        image.0.insert(0x4CC, 0x15);
        image.0.insert(0x4CD, 0x03);
        let sensors = super::super::read(0xD42B, &image);
        assert_eq!(sensors.fans.get(6).and_then(|fan| fan.rpm), Some(2000));
        assert_eq!(sensors.fans.get(5).and_then(|fan| fan.rpm), Some(1000));
    }

    /// The NCT6797D: fifteen voltages, seven fans, seven outputs, six
    /// channels, and no source 7.
    #[test]
    fn the_nct6797d_has_seven_outputs_and_no_source_seven() {
        let mut image = image();
        image.0.insert(0x100, 7);
        image.0.insert(0x200, 3);
        let sensors = super::super::read(0xD451, &image);
        assert_eq!(sensors.voltages.len(), 15);
        assert_eq!(sensors.fans.len(), 7);
        assert_eq!(sensors.controls.len(), 7);
        let duties: Vec<f32> = sensors
            .controls
            .iter()
            .map(|control| control.duty_percent.unwrap_or_default())
            .collect();
        assert!(
            (duties[5] - f32::from(0x85_u8) * 100.0 / 255.0).abs() < 1e-4,
            "0xA09"
        );
        assert!(
            (duties[6] - f32::from(0x86_u8) * 100.0 / 255.0).abs() < 1e-4,
            "0xB09"
        );

        let follows: Vec<Option<&str>> = sensors
            .temperatures
            .iter()
            .filter_map(|temperature| match temperature.origin {
                Origin::FanChannel { follows, .. } => Some(follows),
                Origin::Input => None,
            })
            .collect();
        assert_eq!(follows.len(), 6);
        assert_eq!(follows[0], None, "7 is outside this chip's mask");
        assert_eq!(follows[1], Some("AUXTIN0"));

        assert_eq!(source_name(chip(0xD451), 7), None);
        assert_eq!(source_name(chip(0xD423), 7), Some("AUXTIN4"));
        assert_eq!(source_name(chip(0xD451), 12), None, "valid, named apart");
    }

    /// The NCT6798D: seven outputs, the seventh channel in whole degrees.
    #[test]
    fn the_nct6798d_reads_its_seventh_channel_in_whole_degrees() {
        let sensors = super::super::read(0xD42B, &image());
        assert_eq!(sensors.voltages.len(), 12);
        assert_eq!(sensors.fans.len(), 7);
        assert_eq!(sensors.controls.len(), 7);
        let seventh = sensors
            .temperatures
            .iter()
            .find(|temperature| {
                temperature.origin
                    == Origin::FanChannel {
                        fan: 6,
                        follows: Some("PECI_0"),
                    }
            })
            .expect("the seventh channel");
        assert_eq!(seventh.name, "Fan 7 source");
        assert_eq!(seventh.celsius, Some(40.0), "not 40.5");
    }

    /// The NCT6799D: as the NCT6798D, and its source 13 valid without a name.
    #[test]
    fn the_nct6799d_reads_as_the_nct6798d() {
        let sensors = super::super::read(0xD802, &image());
        assert_eq!(
            indices(&sensors.voltages, |voltage| voltage.index),
            vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 12, 13, 14]
        );
        assert_eq!(sensors.fans.len(), 7);
        assert_eq!(sensors.controls.len(), 7);
        assert!(chip(0xD802).names(13));
        assert!(!chip(0xD42B).names(13));
        assert_eq!(source_name(chip(0xD802), 13), None);
    }

    /// The NCT6701D: whole degrees, fan 1's and fan 5's channels, five
    /// outputs.
    #[test]
    fn the_nct6701d_reads_whole_degrees_at_two_channels() {
        let mut image = image();
        // A configurable channel at CPUTIN with a half degree the template
        // does not read on this chip.
        image.0.insert(0x622, 2);
        image.0.insert(0x150, 31);
        image.0.insert(0x151, 0x80);
        let sensors = super::super::read(0xD806, &image);

        let channels: Vec<(usize, Option<f32>)> = sensors
            .temperatures
            .iter()
            .filter_map(|temperature| match temperature.origin {
                Origin::FanChannel { fan, .. } => Some((fan, temperature.celsius)),
                Origin::Input => None,
            })
            .collect();
        assert_eq!(channels, vec![(0, Some(40.0)), (4, Some(40.0))]);
        let cputin = sensors
            .temperatures
            .iter()
            .find(|temperature| temperature.name == "CPUTIN")
            .and_then(|temperature| temperature.celsius);
        assert_eq!(cputin, Some(31.0));
        assert_eq!(sensors.controls.len(), 5);
        assert_eq!(sensors.fans.len(), 7);

        // The template's markers: no reading.
        for marker in [0x00, 0xA0, 0x7E, 0x7F, 0x80] {
            let mut image = self::image();
            image.0.insert(0x073, marker);
            let sensors = super::super::read(0xD806, &image);
            assert_eq!(
                sensors
                    .temperatures
                    .iter()
                    .find(|temperature| temperature.name == "Fan 1 source")
                    .and_then(|temperature| temperature.celsius),
                None,
                "0x{marker:02X}"
            );
        }
    }

    /// The output registers are those a takeover saves, and only the offered
    /// outputs have any.
    #[test]
    fn the_output_registers_are_the_ones_a_takeover_saves() {
        let image = image();
        for chip in CHIPS {
            let outputs = read_outputs(chip, &image);
            assert_eq!(outputs.len(), chip.outputs, "{}", what(chip));
            for output in &outputs {
                let saved: Vec<u16> = output
                    .registers
                    .iter()
                    .filter(|(role, _)| *role != Role::Reported)
                    .map(|(_, register)| register.address)
                    .collect();
                assert_eq!(Some(saved.clone()), state_registers(chip, output.index));
                assert_eq!(
                    Some(saved),
                    super::super::state_registers_of(chip.id, output.index),
                    "{}",
                    what(chip)
                );
                assert_eq!(output.decoded, ControlMode::SmartFan4);
            }
            assert_eq!(output_registers(chip, chip.outputs), None, "{}", what(chip));
        }
        // The first output saves the DC/PWM register too, as on the group.
        assert_eq!(
            state_registers(chip(0xD42B), 0),
            Some(vec![0x102, 0x109, 0x004])
        );
        assert_eq!(state_registers(chip(0xD42B), 6), Some(vec![0xB02, 0xB09]));
        // And the shape is the group's wherever both have the output.
        for index in 0..6 {
            assert_eq!(
                state_registers(chip(0xD42B), index),
                super::super::state_registers(index),
                "output {index}"
            );
        }
    }

    /// A working board agrees with the map; a wrong maker contradicts it; a
    /// source outside the mask fails the supporting note only.
    #[test]
    fn the_self_check_asks_what_the_group_is_asked() {
        for chip in CHIPS {
            let image = image();
            let check = super::super::self_check_of(chip.id, &image, &read(chip, &image));
            assert_eq!(
                check.verdict,
                Verdict::Agrees,
                "{}: {:?}",
                what(chip),
                check.notes
            );
            let keys: Vec<&str> = check.notes.iter().map(|note| note.key).collect();
            assert_eq!(
                keys,
                vec![
                    "identity",
                    "bank-select",
                    "fan-sources",
                    "fan-rpm",
                    "voltage-rails",
                    "two-paths"
                ]
            );
            assert!(
                check.notes.iter().all(|note| note.passed),
                "{}: {:?}",
                what(chip),
                check.notes
            );
        }

        let mut wrong = image();
        wrong.0.insert(VENDOR_LOW_REGISTER, 0xA2);
        let sensors = read(chip(0xD42B), &wrong);
        assert_eq!(
            super::super::self_check_of(0xD42B, &wrong, &sensors).verdict,
            Verdict::Contradicts
        );

        let mut outside = image();
        outside.0.insert(0x100, 14);
        let sensors = read(chip(0xD42B), &outside);
        let check = super::super::self_check_of(0xD42B, &outside, &sensors);
        assert_eq!(check.verdict, Verdict::Agrees);
        let note = check
            .notes
            .iter()
            .find(|note| note.key == "fan-sources")
            .expect("the note");
        assert!(!note.passed, "{}", note.detail);

        // Source 10 is valid on the NCT6798D, though neither name stands.
        let mut virtual_source = image();
        virtual_source.0.insert(0x100, 10);
        let sensors = read(chip(0xD42B), &virtual_source);
        let check = super::super::self_check_of(0xD42B, &virtual_source, &sensors);
        assert!(
            check.notes.iter().all(|note| note.passed),
            "{:?}",
            check.notes
        );
    }

    /// The seventh fan is held against its speed at `0x4CE`.
    #[test]
    fn the_seventh_fan_is_held_against_its_speed_register() {
        let mut image = image();
        image.0.insert(0x4CE, 0x07);
        image.0.insert(0x4CF, 0xD0);
        let sensors = read(chip(0xD42B), &image);
        let check = super::super::self_check_of(0xD42B, &image, &sensors);
        let note = check
            .notes
            .iter()
            .find(|note| note.key == "fan-rpm")
            .expect("the note");
        assert!(!note.passed, "1000 against 2000: {}", note.detail);
        assert!(note.detail.contains("6 of 7"), "{}", note.detail);
    }

    /// The register map lists this chip's inputs, channels and fans, and its
    /// values are the readings'.
    #[test]
    fn the_register_map_lists_what_the_chip_reads() {
        let image = image();
        for chip in CHIPS {
            let map = super::super::register_map(chip.id, &image);
            let sensors = read(chip, &image);
            assert_eq!(map[0].what, "vbat mon");
            assert_eq!(
                map.iter().filter(|line| line.what.starts_with('V')).count(),
                usize::try_from(chip.voltages.count_ones()).unwrap_or_default(),
                "{}",
                what(chip)
            );
            assert_eq!(
                map.iter().filter(|line| line.what.starts_with('T')).count(),
                NAMED_INPUTS.len() + chip.channels.len(),
                "{}",
                what(chip)
            );
            assert_eq!(
                map.iter().filter(|line| line.what.starts_with('F')).count(),
                chip.fans,
                "{}",
                what(chip)
            );
            for temperature in &sensors.temperatures {
                let Some(celsius) = temperature.celsius else {
                    continue;
                };
                let shown = map
                    .iter()
                    .find(|line| line.what.starts_with(&format!("T{} ", temperature.index)))
                    .expect("a line");
                assert!(
                    shown.meaning.starts_with(&format!("{celsius:.1} C")),
                    "{}: {shown}",
                    what(chip)
                );
            }
        }
        // The NCT6701D's channels are fan 1's and fan 5's, without a half
        // degree register.
        let map = super::super::register_map(0xD806, &image);
        let fan5 = map
            .iter()
            .find(|line| line.what == "T7 fan 5")
            .expect("fan 5's channel");
        assert_eq!(fan5.registers.len(), 2, "value and selection: {fan5}");
    }
}
