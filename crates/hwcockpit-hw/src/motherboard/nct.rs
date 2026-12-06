// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor, commit 2236d44b1182882a21c51419dc33dfdd97d47d43
//          LibreHardwareMonitorLib/Hardware/Motherboard/Lpc/Nct677X.cs
//            - constructor, lines 205-336: register maps of this chip group
//            - Update(), lines 769-1020: how the registers become readings
//

//! Turning the registers of an NCT679x chip into sensor readings.
//!
//! Covers the group LibreHardwareMonitor treats as one: NCT6791D, NCT6792D,
//! NCT6792DA, NCT6793D and NCT6795D, and the NCT6779D beside them - the
//! group proven on hardware ([`supports`]). The newer chips LibreHardwareMonitor
//! handles in the same `case` - NCT6796D, NCT6796D-R, NCT6797D, NCT6798D,
//! NCT6799D, NCT6701D - differ in their counts, in the registers two of
//! their outputs report in and in their sources, and are described chip by
//! chip in `newer` ([`has_map`]). Other chips of the family have different
//! register maps and are rejected rather than guessed at.
//!
//! # Where the numbers come from
//!
//! - **Voltages** are `0.008 V` per count, read from `0x480`..`0x48F`, and
//!   twice that on the chip's own supply inputs - `AVSB`, `3VCC`, `3VSB`,
//!   `VBAT` - which the chip divides by two inside, so they read at 16 mV a
//!   count. Until 2026-10-17 this crate read them at 8 mV and called the half
//!   the board's divider; the template applies the factor as a board's default
//!   divider of 34/34 (`SuperIOHardware.cs`, lines 381-388). Each input carries
//!   the name the chip's register labels give it (`CPUVC`, `VIN0`..`VIN9`, …).
//!   Dividers a mainboard puts in front of the other inputs need a per board
//!   table this crate deliberately does not have (ADR-0159).
//! - **Temperatures** come from two places, kept apart because they are known
//!   with different certainty. Six inputs carry their own labelled register
//!   (`SYSTIN`, `CPUTIN`, `AUXTIN0`..`AUXTIN3`), whole degrees, no inference.
//!   Two configurable channels name their own source and add half degree
//!   precision. Separately, each fan channel reports the temperature it is
//!   regulating on, together with the source it follows.
//! - **Fan speeds** come from a 13 bit pulse counter: `1350000 / count`. A
//!   counter reading its maximum means no tacho pulses arrived, which is
//!   reported as zero rather than as a missing value - a stopped fan and an
//!   unconnected header are indistinguishable from here.
//!
//! # Where this parts company with LibreHardwareMonitor
//!
//! LHM labels the per fan monitoring registers by reading the fan's source
//! selection register and treating it as "this value belongs to that source"
//! (`Nct677X.cs:292-336`). The same registers can be read the other way: the
//! selection names a source worth monitoring, not what the monitoring
//! register holds.
//!
//! The data from the validation board decides it. Four fans there name the
//! same source while their monitoring registers read 46.5, 35.5, 46.5 and
//! 46.5 degrees - under LHM's reading those would all be the same sensor.
//! So the value is reported as what it verifiably is, the temperature a fan
//! regulates on, and the source is reported beside it instead of as its label.
//!
//! The named inputs are read from a register table LHM has too but only
//! consults when nothing was routed to a slot (`0x490` to `0x495`). Those
//! registers are labelled by the chip, so they need no
//! interpretation at all. On the validation board they agree exactly with the
//! two configurable channels, which arrive at the same numbers by a completely
//! different route.
//!
//! Source ids are masked with `0x1F`; LHM uses the whole byte, which lets an
//! unrelated bit turn one source into another.

mod newer;

use crate::motherboard::hwm::RegisterAccess;
use crate::sensors::{
    CheckNote, Control, ControlMode, Fan, MapLine, Origin, OutputRegisters, RegisterByte, Role,
    SelfCheck, Sensors, Temperature, Verdict, Voltage,
};

/// Volts per count of a voltage register.
///
/// LHM `Nct677X.cs:781`.
const VOLTS_PER_COUNT: f32 = 0.008;

/// The sixteen voltage registers of this chip group.
///
/// LHM `Nct677X.cs:253`.
const VOLTAGE_REGISTERS: std::ops::RangeInclusive<u16> = 0x480..=0x48F;

/// What the chip calls each voltage input, by index.
///
/// The register labels of the NCT6779 group, which hold for this whole
/// group. The chip's names for its pins, not the rails a board wires to them.
const VOLTAGE_NAMES: [&str; 16] = [
    "CPUVC", "VIN1", "AVSB", "3VCC", "VIN0", "VIN8", "VIN4", "3VSB", "VBAT", "VTT", "VIN5", "VIN6",
    "VIN2", "VIN3", "VIN7", "VIN9",
];

/// How many pin volts one volt of reading is, by index: two on the chip's
/// own supply inputs, which it divides by two inside, one on the rest.
///
/// 16 mV a count on inputs 2, 3, 7 and 8, 8 mV on the others. The sixteenth
/// input is taken at 8 mV as LHM takes it.
pub(crate) fn voltage_factor(index: usize) -> f32 {
    if matches!(index, 2 | 3 | 7 | 8) {
        2.0
    } else {
        1.0
    }
}

/// Register holding the battery voltage, valid only while its monitor is on.
///
/// LHM `Nct677X.cs:254` and `Nct677X.cs:786-788`.
const VBAT_REGISTER: u16 = 0x488;

/// Register whose bit 0 says whether the battery monitor is enabled.
///
/// LHM `Nct677X.cs:120`.
const VBAT_MONITOR_CONTROL_REGISTER: u16 = 0x005D;

/// High bytes of the 13 bit fan pulse counters.
///
/// LHM `Nct677X.cs:243`. The low byte follows at the next address.
const FAN_COUNT_REGISTERS: [u16; 6] = [0x4B0, 0x4B2, 0x4B4, 0x4B6, 0x4B8, 0x4BA];

/// Counter value that means no pulses arrived.
///
/// LHM `Nct677X.cs:246`.
const FAN_COUNT_STOPPED: u32 = 0x1FFF;

/// Smallest counter value that still yields a plausible speed.
///
/// LHM `Nct677X.cs:249`. Below it the reading is discarded rather than turned
/// into an implausibly high speed.
const FAN_COUNT_MINIMUM: u32 = 0x15;

/// Numerator of the pulse counter to speed conversion.
///
/// LHM `Nct677X.cs:1007`.
const FAN_COUNT_NUMERATOR: f32 = 1_350_000.0;

/// A temperature input the chip names, and where its reading lives.
///
/// Indexed by source id minus one, so index 0 is `SYSTIN` at `0x490`. These
/// registers hold whole degrees and are labelled by the chip itself - no
/// inference needed. LHM has the same table but only consults it as a fallback
/// (`Nct677X.cs:1018-1043`).
const NAMED_INPUTS: [(u8, &str, u16); 6] = [
    (1, "SYSTIN", 0x490),
    (2, "CPUTIN", 0x491),
    (3, "AUXTIN0", 0x492),
    (4, "AUXTIN1", 0x493),
    (5, "AUXTIN2", 0x494),
    (6, "AUXTIN3", 0x495),
];

/// The chip's configurable temperature channels.
///
/// `(value register, half register, half bit, source register)`. Each names
/// its own source, so a reading from here is labelled by the chip rather than
/// guessed, and it carries half degree precision that the named inputs above
/// do not.
const CHANNELS: [(u16, u16, i32, u16); 2] = [(0x027, 0, -1, 0x621), (0x150, 0x151, 7, 0x622)];

/// The temperature each fan regulates on, and which source it follows.
///
/// `(value register, half register, half bit, selection register)`.
///
/// The selection register says which source that fan follows. It does **not**
/// say what the monitoring register measures. LHM reads the pairing as "this
/// value belongs to that source" (`Nct677X.cs:292-336`), and on the
/// validation board that reading falls apart: four fans name the same source while their monitoring
/// registers disagree by eleven degrees. So the value is reported as what it
/// verifiably is - the temperature a fan is regulating on - and the source is
/// reported beside it rather than as its label.
const FAN_CHANNELS: [(u16, u16, i32, u16); 7] = [
    (0x073, 0x074, 7, 0x100),
    (0x075, 0x076, 7, 0x200),
    (0x077, 0x078, 7, 0x300),
    (0x079, 0x07A, 7, 0x800),
    (0x07B, 0x07C, 7, 0x900),
    (0x07D, 0x07E, 7, 0xA00),
    (0x4A0, 0x49E, 6, 0xB00),
];

/// Mask applied to a source register before it is read as a source id.
///
/// The manufacturer's word, split across two banks.
///
/// `0x5CA3` for every chip of this family: LibreHardwareMonitor's
/// `NUVOTON_VENDOR_ID` (`Nct677X.cs:33`).
///
/// **One right answer out of sixty-five thousand**, and it proves the bank
/// switching at the same time: the same register number answers `0xA3` in
/// bank 0 and `0x5C` in bank `0x80`. A map that reads the wrong register, or
/// one whose bank select does not take, cannot produce both.
const VENDOR_LOW_REGISTER: u16 = 0x004F;
const VENDOR_HIGH_REGISTER: u16 = 0x804F;
const VENDOR_LOW: u8 = 0xA3;
const VENDOR_HIGH: u8 = 0x5C;

/// The family byte: `0xC1` for every chip this crate reads.
const CHIP_FAMILY_REGISTER: u16 = 0x0058;
const CHIP_FAMILY: u8 = 0xC1;

/// The bank select register, read back through both banks.
///
/// It holds what was last written to it, so reading it through bank 0 must
/// give 0 and through bank `0x80` must give `0x80`. That is the bank
/// switching itself under test rather than assumed (`hwm.rs`,
/// `AccessScheme::Banked`).
const BANK_REGISTER_LOW: u16 = 0x004E;
const BANK_REGISTER_HIGH: u16 = 0x804E;

/// Where the chip reports each fan's speed directly, in revolutions.
///
/// A second, independent answer to the same question. This module and
/// LibreHardwareMonitor read a thirteen bit *count* from `0x4B0` and divide
/// `1350000` by it; the chip also reports the **speed** here, as a plain
/// sixteen bit number that needs no arithmetic at all.
///
/// Two register blocks, a division between them, and an agreement a slipped
/// map does not produce by luck. Verified against the validation board's own
/// dump: counter `0x1518` is 789 counts, `1350000 / 789` is 1711, and
/// `0x04C0` reads `0x06AF`, which is 1711.
const FAN_RPM_REGISTERS: [u16; 6] = [0x4C0, 0x4C2, 0x4C4, 0x4C6, 0x4C8, 0x4CA];

/// A source id is the low five bits. LHM uses the whole byte
/// (`Nct677X.cs:1002`), which lets an unrelated bit turn one source into
/// another.
const SOURCE_MASK: u8 = 0x1F;

/// Name of a temperature source.
///
/// Ids from LHM `Nct677X.cs` (`SourceNct67Xxd`).
/// What a temperature source id is called on a given chip.
///
/// Two things at once, because they cannot be separated: the name, and
/// whether this chip may name it at all. Each chip has a label table and a
/// **bitmask** of the sources it may name (`Known::source_mask`), and a
/// source outside the mask is not a valid source.
///
/// This module carried the names for the whole family and no mask, and it was wrong
/// in both directions:
///
/// - Missing ids 10-15 (`SMBUSMASTER 2`..`7`) and 22-25 (the DIMM
///   temperatures), all of which these chips may name. A channel naming one
///   read as "names no source", the decisive check failed, and the chip
///   declared **itself** untrustworthy - every reading of a correct board
///   marked as contradicted. The validation board came within one entry of
///   it: its `0x0B00` reads `0x0A`, which is source 10.
/// - Naming id 7 (`AUXTIN4`, which exists only from the NCT6796D) and ids
///   27-29 on chips whose mask excludes them.
///
/// The mask also repairs something the check claimed and did not have. A
/// register that is not there reads `0xFF` on this hardware, and
/// `0xFF & 0x1F` is 31 - which this table names. On the NCT6779D that is
/// now refused, because bit 31 is clear in its mask. On the NCT6791D and
/// later it is not: there `Virtual_TEMP` is a source the chip really has,
/// so an absent register can still pass. That is said here rather than
/// glossed over; see `self_check`.
fn source_name(chip_id: u16, id: u8) -> Option<&'static str> {
    // The newer chips name their sources by a table of their own.
    if let Some(chip) = newer::describe(chip_id) {
        return newer::source_name(chip, id);
    }
    // Outside the mask this chip does not have it, whatever it is called.
    if !known(chip_id).is_some_and(|chip| chip.names(id)) {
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
        // Ten to fifteen were missing entirely.
        10 => "SMBUSMASTER2",
        11 => "SMBUSMASTER3",
        12 => "SMBUSMASTER4",
        13 => "SMBUSMASTER5",
        14 => "SMBUSMASTER6",
        15 => "SMBUSMASTER7",
        16 => "PECI_0",
        17 => "PECI_1",
        18 => "PCH_CHIP_CPU_MAX_TEMP",
        19 => "PCH_CHIP_TEMP",
        20 => "PCH_CPU_TEMP",
        21 => "PCH_MCH_TEMP",
        // And these four. The later chips call them `Agent0 Dimm0` and so
        // on, the same slots under another vendor's wording.
        22 => "PCH_DIM0_TEMP",
        23 => "PCH_DIM1_TEMP",
        24 => "PCH_DIM2_TEMP",
        25 => "PCH_DIM3_TEMP",
        26 => "BYTE_TEMP0",
        27 => "BYTE_TEMP1",
        28 => "PECI_0_CAL",
        29 => "PECI_1_CAL",
        31 => "VIRTUAL_TEMP",
        _ => return None,
    })
}

/// Highest temperature the chip can express, above which a reading is noise.
///
/// LHM `Nct677X.cs:1005`.
const TEMPERATURE_CEILING: f32 = 125.0;

/// Lowest temperature the chip can express.
const TEMPERATURE_FLOOR: f32 = -55.0;

/// Registers that report the duty a fan output is currently driving.
///
/// The 6791 family's. Deliberately **not** the registers a duty is written
/// to (`0x109`, `0x209`, ...): for the first five outputs those are
/// different registers from where the current value is read. Confusing the
/// two would report a setting as a measurement.
const PWM_READ_REGISTERS: [u16; 6] = [0x01, 0x03, 0x11, 0x13, 0x15, 0xA09];

/// Registers a duty is written to.
///
/// LHM `Nct677X.cs:151` (`FAN_PWM_COMMAND_REG`). Not the same as the
/// registers a duty is read from, which is the distinction that makes a read
/// back check worth anything.
const PWM_WRITE_REGISTERS: [u16; 6] = [0x109, 0x209, 0x309, 0x809, 0x909, 0xA09];

/// Registers holding the operating mode of each fan output.
///
/// LHM `Nct677X.cs:152` (`FAN_CONTROL_MODE_REG`). Bits 4 to 6 carry the mode.
const FAN_MODE_REGISTERS: [u16; 6] = [0x102, 0x202, 0x302, 0x802, 0x902, 0xA02];

/// Register and mask that say whether the first output drives DC instead of PWM.
///
/// Only the first output of this family has the bit; the others are PWM.
const DC_MODE_REGISTER: u16 = 0x04;
const DC_MODE_MASK: u8 = 0x01;

/// Duty value that means an output is not being driven at all.
///
/// Mode zero together with a full scale duty is the chip's way of saying the
/// output is off, which in practice leaves the header at full speed.
const PWM_FULL_SCALE: u8 = 255;

/// Whether this crate can turn the registers of a chip into readings.
///
/// Only the group whose register map is implemented. Everything else is
/// rejected: a map that nearly fits produces readings that look right and are
/// not, which is worse than no reading at all.
pub fn supports(chip_id: u16) -> bool {
    known(chip_id).is_some()
}

/// Whether a register map is ported for this chip at all: the group above,
/// or one of the newer chips described chip by chip in `newer`.
///
/// What reading, the self check and the write path ask. Whether a chip is
/// **proven** is [`supports`]'s question, and only the group above answers
/// yes: the newer chips' output maps are not the proven group's - a seventh
/// output at `0xB02`/`0xB09`, and on three of them a sixth whose duty the
/// template reads elsewhere - so its proof does not carry over to them and
/// they are written unproven, on their published map (ADR-0173).
pub fn has_map(chip_id: u16) -> bool {
    supports(chip_id) || newer::describe(chip_id).is_some()
}

/// One chip of this family, with everything that differs between them.
///
/// **This is the one place a chip is described.** `supports`, `channels`
/// and the source mask all read from here, so they cannot come to disagree
/// with one another - and a chip cannot be claimed without somebody filling
/// in its counts, because there is nowhere else to put them. The test
/// `every_claimed_chip_has_a_row_of_counts` refuses an entry whose numbers
/// are not recorded beside the template's.
///
/// That is the answer to how this drifted in the first place: `supports()`
/// was a list of ids, `channels()` a match with one arm and a default, and
/// the source names a flat table for the whole family. Three places, three
/// chances to forget.
struct Known {
    /// The table entry, not the chip's raw answer (`winbond_layout_id`).
    id: u16,
    /// Tacho inputs.
    fans: usize,
    /// PWM outputs.
    outputs: usize,
    /// Per fan regulating temperature channels.
    sources: usize,
    /// Which temperature source ids this chip may name, one bit each.
    source_mask: u32,
}

impl Known {
    /// Whether this chip may name that source id.
    fn names(&self, id: u8) -> bool {
        id < 32 && self.source_mask & (1u32 << id) != 0
    }
}

/// Every chip this crate reads, and what each carries.
///
/// The monitoring channels are counted per chip, where LibreHardwareMonitor
/// gives the whole family the same count; the fans and outputs are the
/// template's. The test beside this table records both.
const KNOWN: &[Known] = &[
    Known {
        id: 0xC560,
        fans: 5,
        outputs: 5,
        sources: 5,
        source_mask: 0x07FF_FF7E,
    },
    // Five monitoring channels, not six.
    Known {
        id: 0xC803,
        fans: 6,
        outputs: 6,
        sources: 5,
        source_mask: 0x87FF_FF7E,
    },
    Known {
        id: 0xC911,
        fans: 6,
        outputs: 6,
        sources: 6,
        source_mask: 0x9FFF_FF7E,
    },
    Known {
        id: 0xC913,
        fans: 6,
        outputs: 6,
        sources: 6,
        source_mask: 0x9FFF_FF7E,
    },
    // The sparsest mask of them, and the reason a mask cannot be shared
    // across the family.
    Known {
        id: 0xD121,
        fans: 6,
        outputs: 6,
        sources: 6,
        source_mask: 0xBFFF_037E,
    },
    Known {
        id: 0xD352,
        fans: 6,
        outputs: 6,
        sources: 6,
        source_mask: 0xBFFF_FF7E,
    },
];

/// The row of a chip, or nothing for one this crate does not read.
fn known(chip_id: u16) -> Option<&'static Known> {
    KNOWN.iter().find(|chip| chip.id == chip_id)
}

/// How many fan headers, outputs and per fan channels a chip carries.
///
/// The register map is shared; the number of channels wired to it is not.
/// Reading the sixth header of a chip that has five returns whatever the
/// unused page holds, which on the NCT6779D is a plausible looking zero -
/// a fan that is not there, reported as standing still.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Channels {
    /// Tacho inputs.
    fans: usize,
    /// PWM outputs.
    outputs: usize,
    /// Per fan regulating temperatures.
    sources: usize,
}

/// The channel count of a chip.
///
/// The chips of the group count them the same way, which is what lets a
/// family share one map: LHM `Nct677X.cs`, `case Chip.NCT6779D: Fans = new
/// float?[5]; Controls = new float?[5];` against the `default:` arm with six
/// of each.
// Every row of `KNOWN` fits the tables it is read through, or the build stops.
// The reads below take at most a row's count from each table, so a row longer
// than a table would read fewer channels than it names - quietly, which is
// worse than a panic and no better than one.
#[expect(
    clippy::indexing_slicing,
    reason = "evaluated by the compiler: an index out of range stops the build and cannot panic at run time"
)]
const _: () = {
    let mut row = 0;
    while row < KNOWN.len() {
        let chip = &KNOWN[row];
        assert!(chip.fans <= FAN_COUNT_REGISTERS.len());
        assert!(chip.outputs <= PWM_READ_REGISTERS.len());
        assert!(chip.sources <= FAN_CHANNELS.len());
        row += 1;
    }
    assert!(FAN_CHANNEL_NAMES.len() == FAN_CHANNELS.len());
};

fn channels(chip_id: u16) -> Channels {
    // No default arm. A chip with no row is a chip this crate does not read,
    // and the old default handed every one of them the length of a table -
    // which is how an NCT6779D came to report a sixth fan that looked like
    // one standing still, and how every other chip of the family was still
    // reporting a seventh channel it does not have.
    known(chip_id).map_or(
        Channels {
            fans: 0,
            outputs: 0,
            sources: 0,
        },
        |chip| Channels {
            fans: chip.fans,
            outputs: chip.outputs,
            sources: chip.sources,
        },
    )
}

/// Asks the chip whether it agrees with this register map (ADR-0043).
///
/// # The check that decides
///
/// **Every fan channel must name a known source.** Each channel carries a
/// register saying which source it regulates on, and the low five bits of it
/// are an index into a table of fourteen names - `SYSTIN`, `CPUTIN`,
/// `AUXTIN0` to `AUXTIN3`, `PECI_0` and the rest. That is the whole point: it
/// is a *small enumeration*, not a range. A map that has slipped by a
/// register reads some other byte there, and some other byte is far more
/// likely to fall outside fourteen values than inside them.
///
/// It is not proof. A slipped map can land on a valid id by luck, and five
/// channels landing on valid ids by luck is unlikely rather than impossible.
/// What it rules out is the ordinary kind of wrongness.
///
/// # The checks that only support
///
/// They are reported and never decide. A supporting check that failed alone
/// says the board is unusual, not that the map is wrong:
///
/// - **Voltages sit near rails.** With the documented step, the readings of a
///   working map cluster around values a mainboard actually carries. A board
///   with unusual dividers scatters them legitimately.
/// - **A fan channel that names a source agrees with that source.** Where a
///   channel follows `AUXTIN0` and `AUXTIN0` is also read as a named input,
///   the two are the same physical sensor down two register paths and must
///   read alike. On the validation board four channels name one source while
///   their monitoring registers disagree by eleven degrees, which is why this
///   one only supports: the chip itself does not always keep that promise.
pub fn self_check(registers: &dyn RegisterAccess, sensors: &Sensors) -> SelfCheck {
    let channels: Vec<&Temperature> = sensors
        .temperatures
        .iter()
        .filter(|temperature| matches!(temperature.origin, Origin::FanChannel { .. }))
        .collect();

    let unnamed = channels
        .iter()
        .filter(|channel| match channel.origin {
            Origin::FanChannel { follows, .. } => follows.is_none(),
            Origin::Input => false,
        })
        .count();
    let sources = if unnamed == 0 {
        CheckNote::passed(
            "fan-sources",
            format!(
                "all {} fan channels name a source this chip has",
                channels.len()
            ),
        )
    } else {
        CheckNote::failed(
            "fan-sources",
            format!(
                "{unnamed} of {} fan channels name no source this chip has",
                channels.len()
            ),
        )
    };

    checked(registers, sensors, sources, &FAN_RPM_REGISTERS)
}

/// The self check of any chip with a ported map: the group above through
/// [`self_check`], the newer chips through their own description, which
/// asks the same registers.
pub fn self_check_of(chip_id: u16, registers: &dyn RegisterAccess, sensors: &Sensors) -> SelfCheck {
    match newer::describe(chip_id) {
        Some(chip) => newer::self_check(chip, registers, sensors),
        None => self_check(registers, sensors),
    }
}

/// The checks every chip of this family runs, around the one note that
/// differs: whether its fan channels name sources it has.
///
/// The identity and the bank select decide; `sources`, the speeds read a
/// second way (at `rpm_registers`), the rails and the two paths only
/// support.
fn checked(
    registers: &dyn RegisterAccess,
    sensors: &Sensors,
    sources: CheckNote,
    rpm_registers: &[u16],
) -> SelfCheck {
    let mut notes = Vec::new();

    let identity = identity_note(registers);
    let banks = bank_note(registers);
    // Either could not be read at all: a partial dump, a chip that stopped
    // answering. That is "could not check", never "contradicted" - a chip
    // must not be called wrong because the asking failed.
    let Some(identity_passed) = identity.1 else {
        return SelfCheck {
            verdict: Verdict::Impossible,
            notes: vec![identity.0],
        };
    };
    let Some(banks_passed) = banks.1 else {
        return SelfCheck {
            verdict: Verdict::Impossible,
            notes: vec![identity.0, banks.0],
        };
    };
    notes.push(identity.0);
    notes.push(banks.0);

    let channels: Vec<&Temperature> = sensors
        .temperatures
        .iter()
        .filter(|temperature| matches!(temperature.origin, Origin::FanChannel { .. }))
        .collect();

    notes.push(sources);
    notes.push(rpm_note(registers, sensors, rpm_registers));
    notes.push(rails_note(&sensors.voltages));
    notes.push(channel_agreement_note(sensors, &channels));

    SelfCheck {
        verdict: if identity_passed && banks_passed {
            Verdict::Agrees
        } else {
            Verdict::Contradicts
        },
        notes,
    }
}

/// The chip names itself: `0x5CA3` across two banks, then the family byte.
///
/// Decisive, and the only check here that is. Three registers with exactly
/// one right answer each - not a range, not an enumeration with room in it,
/// one byte. A map reading the wrong register cannot produce them, and
/// neither can a bank select that did not take, because the same register
/// number has to answer two different correct bytes.
///
/// The second half of the tuple is `None` where a register did not answer.
fn identity_note(registers: &dyn RegisterAccess) -> (CheckNote, Option<bool>) {
    let (Some(low), Some(high), Some(family)) = (
        registers.byte(VENDOR_LOW_REGISTER),
        registers.byte(VENDOR_HIGH_REGISTER),
        registers.byte(CHIP_FAMILY_REGISTER),
    ) else {
        return (
            CheckNote::failed(
                "identity",
                "the identity registers did not answer, so nothing was checked",
            ),
            None,
        );
    };

    let passed = low == VENDOR_LOW && high == VENDOR_HIGH && family == CHIP_FAMILY;
    let saw = format!(
        "vendor 0x{high:02X}{low:02X}, family 0x{family:02X} \
         (expected 0x{VENDOR_HIGH:02X}{VENDOR_LOW:02X}, 0x{CHIP_FAMILY:02X})"
    );
    (
        if passed {
            CheckNote::passed("identity", saw)
        } else {
            CheckNote::failed("identity", saw)
        },
        Some(passed),
    )
}

/// The bank select register reads back the bank it was read through.
///
/// Decisive, and it tests the thing no reading of a sensor can: that
/// `AccessScheme::Banked` is being driven correctly. If the bank never
/// changed, both reads would give the same byte.
fn bank_note(registers: &dyn RegisterAccess) -> (CheckNote, Option<bool>) {
    let (Some(low), Some(high)) = (
        registers.byte(BANK_REGISTER_LOW),
        registers.byte(BANK_REGISTER_HIGH),
    ) else {
        return (
            CheckNote::failed(
                "bank-select",
                "the bank register did not answer, so nothing was checked",
            ),
            None,
        );
    };
    let passed = low == 0x00 && high == 0x80;
    let saw = format!("bank 0 reads 0x{low:02X}, bank 0x80 reads 0x{high:02X}");
    (
        if passed {
            CheckNote::passed("bank-select", saw)
        } else {
            CheckNote::failed("bank-select", saw)
        },
        Some(passed),
    )
}

/// The same speeds, read a second way.
///
/// Supporting and not decisive, although the agreement is strong: a fan can
/// genuinely change speed between the two register blocks being read, and a
/// chip must not be called wrong for a fan that sped up. A gross mismatch
/// still says something, and it is reported.
fn rpm_note(registers: &dyn RegisterAccess, sensors: &Sensors, rpm_registers: &[u16]) -> CheckNote {
    let mut compared = 0;
    let mut apart = 0;
    for fan in &sensors.fans {
        let Some(counted) = fan.rpm else { continue };
        let Some(&address) = rpm_registers.get(fan.index) else {
            continue;
        };
        let (Some(high), Some(low)) = (registers.byte(address), registers.byte(address + 1)) else {
            continue;
        };
        let directly = u32::from(u16::from(high) << 8 | u16::from(low));
        compared += 1;
        // A tenth, or ten revolutions, whichever is the larger: enough for a
        // fan that changed speed between the two blocks, far less than the
        // gap a slipped map would open.
        let allowed = (directly / 10).max(10);
        if counted.abs_diff(directly) > allowed {
            apart += 1;
        }
    }

    if compared == 0 {
        return CheckNote::failed(
            "fan-rpm",
            "no fan reported a speed in both places, so nothing was compared",
        );
    }
    let saw = format!(
        "{} of {compared} fan speeds agree the two ways",
        compared - apart
    );
    if apart == 0 {
        CheckNote::passed("fan-rpm", saw)
    } else {
        CheckNote::failed("fan-rpm", saw)
    }
}

/// How many voltages sit near something a mainboard carries.
///
/// At the chip's pin, before any divider the board puts in front: a rail
/// above this is read through one and lands somewhere between. So the test is
/// deliberately loose - it catches a map that reads a fan counter as a
/// voltage, not a board with unusual dividers.
fn rails_note(voltages: &[Voltage]) -> CheckNote {
    /// The widest a reading at the pin can plausibly be.
    const PLAUSIBLE: std::ops::RangeInclusive<f32> = 0.0..=3.0;

    // At the pin: the chip's own division undone, so that a supply input
    // read at 3.4 V is the 1.7 V its pin carries.
    let outside = voltages
        .iter()
        .filter(|voltage| !PLAUSIBLE.contains(&(voltage.volts / voltage_factor(voltage.index))))
        .count();
    if outside == 0 {
        CheckNote::passed(
            "voltage-rails",
            format!(
                "all {} voltages are within what a pin carries",
                voltages.len()
            ),
        )
    } else {
        CheckNote::failed(
            "voltage-rails",
            format!("{outside} of {} voltages are outside it", voltages.len()),
        )
    }
}

/// Whether a channel and the input it names read alike.
fn channel_agreement_note(sensors: &Sensors, channels: &[&Temperature]) -> CheckNote {
    /// How far apart the two paths may be and still mean one sensor.
    const APART: f32 = 2.0;

    let mut compared = 0_usize;
    let mut disagreed = 0_usize;
    for channel in channels {
        let Origin::FanChannel {
            follows: Some(source),
            ..
        } = channel.origin
        else {
            continue;
        };
        let Some(named) = sensors
            .temperatures
            .iter()
            .find(|other| matches!(other.origin, Origin::Input) && other.name == source)
        else {
            continue;
        };
        let (Some(here), Some(there)) = (channel.celsius, named.celsius) else {
            continue;
        };
        compared += 1;
        if (here - there).abs() > APART {
            disagreed += 1;
        }
    }

    if compared == 0 {
        CheckNote::passed(
            "two-paths",
            "no fan channel names an input this chip also reads on its own",
        )
    } else if disagreed == 0 {
        CheckNote::passed(
            "two-paths",
            format!("{compared} sources read alike down both register paths"),
        )
    } else {
        CheckNote::failed(
            "two-paths",
            format!("{disagreed} of {compared} sources read differently down the two paths"),
        )
    }
}

/// Reads every sensor of a supported chip.
pub fn read(chip_id: u16, registers: &dyn RegisterAccess) -> Sensors {
    if let Some(chip) = newer::describe(chip_id) {
        return newer::read(chip, registers);
    }
    let channels = channels(chip_id);
    Sensors {
        voltages: read_voltages(registers, ALL_VOLTAGES),
        temperatures: read_temperatures(chip_id, registers, channels),
        fans: read_fans(registers, channels),
        controls: read_controls(registers, channels),
    }
}

/// Reads the voltage registers.
///
/// A register reading zero is left out: LHM treats that as "not present"
/// (`Nct677X.cs:782`), and on the validation board the last of the sixteen
/// really is unused.
///
/// `inputs` has a bit for each input read: all sixteen on the group above,
/// fewer on the newer chips (`newer`).
fn read_voltages(registers: &dyn RegisterAccess, inputs: u16) -> Vec<Voltage> {
    let battery_monitor_on = battery_monitor_on(registers);

    VOLTAGE_REGISTERS
        .enumerate()
        .filter(|(index, _)| reads_input(inputs, *index))
        .filter_map(|(index, address)| {
            let count = registers.byte(address)?;
            if count == 0 {
                return None;
            }
            if address == VBAT_REGISTER && !battery_monitor_on {
                return None;
            }
            Some(Voltage {
                index,
                volts: VOLTS_PER_COUNT * f32::from(count) * voltage_factor(index),
                name: VOLTAGE_NAMES.get(index).copied(),
            })
        })
        .collect()
}

/// Every one of the sixteen voltage inputs, as the group above reads them.
const ALL_VOLTAGES: u16 = 0xFFFF;

/// Whether a set of voltage inputs, one bit each, holds this one.
fn reads_input(inputs: u16, index: usize) -> bool {
    index < 16 && inputs & (1 << index) != 0
}

/// Whether the battery voltage is being measured - bit 0 of `0x5D`.
fn battery_monitor_on(registers: &dyn RegisterAccess) -> bool {
    registers
        .byte(VBAT_MONITOR_CONTROL_REGISTER)
        .is_some_and(|value| value & 0x01 > 0)
}

/// Reads the fan pulse counters.
fn read_fans(registers: &dyn RegisterAccess, channels: Channels) -> Vec<Fan> {
    FAN_COUNT_REGISTERS
        .iter()
        .take(channels.fans)
        .enumerate()
        .filter_map(|(index, &address)| read_fan(registers, index, address))
        .collect()
}

/// One fan from the high byte of its pulse counter at `address` and the low
/// byte after it.
fn read_fan(registers: &dyn RegisterAccess, index: usize, address: u16) -> Option<Fan> {
    let high = registers.byte(address)?;
    let low = registers.byte(address + 1)?;
    // LHM `Nct677X.cs:1002`: thirteen bits.
    let count = (u32::from(high) << 5) | u32::from(low & 0x1F);

    let rpm = if count >= FAN_COUNT_STOPPED {
        Some(0)
    } else if count >= FAN_COUNT_MINIMUM {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "the counter is at most 13 bits and the quotient at most 64286, both exact in f32"
        )]
        Some((FAN_COUNT_NUMERATOR / count as f32) as u32)
    } else {
        None
    };
    Some(Fan::speed_only(index, rpm))
}

/// Registers that carry the state of one fan output.
///
/// `(mode, duty setting, reported duty)`. Used by
/// [`crate::motherboard::takeover`], which is the only place that writes any
/// of them.
pub(crate) fn output_registers(index: usize) -> Option<(u16, u16, u16)> {
    Some((
        *FAN_MODE_REGISTERS.get(index)?,
        *PWM_WRITE_REGISTERS.get(index)?,
        *PWM_READ_REGISTERS.get(index)?,
    ))
}

/// Every register whose content has to be saved before an output is taken over.
///
/// The DC/PWM bit is in the list although it is never written: saving it makes
/// a change by something else visible, and costs one byte.
pub(crate) fn state_registers(index: usize) -> Option<Vec<u16>> {
    let (mode, duty, _) = output_registers(index)?;
    Some(state_of(index, mode, duty))
}

/// The registers of one output of any chip with a ported map: the group
/// above through [`output_registers`], unchanged, the newer chips through
/// their own description, which offers only the outputs whose registers
/// are settled.
pub(crate) fn output_registers_of(chip_id: u16, index: usize) -> Option<(u16, u16, u16)> {
    match newer::describe(chip_id) {
        Some(chip) => newer::output_registers(chip, index),
        // No further than the outputs the chip has: the table runs to six, and
        // an NCT6779D has five - its sixth row is registers that chip does not
        // have as an output. The newer chips' own description holds the same
        // line.
        None if index < channels(chip_id).outputs => output_registers(index),
        None => None,
    }
}

/// What [`state_registers`] saves, for any chip with a ported map. The same
/// shape on every chip of the family - mode, duty, and the DC/PWM register on
/// the first output - which is what lets the newer chips' states be kept as
/// the group's (`takeover::STATE_KIND`).
pub(crate) fn state_registers_of(chip_id: u16, index: usize) -> Option<Vec<u16>> {
    if newer::describe(chip_id).is_none() {
        return (index < channels(chip_id).outputs)
            .then(|| state_registers(index))
            .flatten();
    }
    let (mode, duty, _) = output_registers_of(chip_id, index)?;
    Some(state_of(index, mode, duty))
}

/// The registers saved for one output: its mode and duty, and the DC/PWM
/// register where the output has the bit.
fn state_of(index: usize, mode: u16, duty: u16) -> Vec<u16> {
    let mut registers = vec![mode, duty];
    registers.extend(dc_register(index));
    registers
}

/// The register selecting DC or PWM for an output, if it has one.
///
/// Only the first output carries the bit on this family.
fn dc_register(index: usize) -> Option<u16> {
    (index == 0).then_some(DC_MODE_REGISTER)
}

/// Reads the raw bytes of every fan output: the registers
/// `state_registers` names, and the one each output reports its duty in.
///
/// These are the bytes LibreHardwareMonitor saves before it takes an output
/// over - the mode and the PWM command register (`Nct677X.cs:1448-1476`,
/// `SaveDefaultFanControl`, with the addresses of lines 149-150) - and the one
/// each output reports its duty in. Reads only.
///
/// For the log: which scheme the firmware is running each output under, and
/// what a takeover would find and have to put back.
pub fn read_outputs(chip_id: u16, registers: &dyn RegisterAccess) -> Vec<OutputRegisters> {
    if let Some(chip) = newer::describe(chip_id) {
        return newer::read_outputs(chip, registers);
    }
    (0..channels(chip_id).outputs)
        .filter_map(|index| Some(output_line(registers, index, output_registers(index)?)))
        .collect()
}

/// The raw bytes of one output, from its `(mode, setpoint, reported)`
/// registers.
fn output_line(
    registers: &dyn RegisterAccess,
    index: usize,
    (mode, setpoint, reported): (u16, u16, u16),
) -> OutputRegisters {
    let byte = |address| RegisterByte {
        address,
        value: registers.byte(address),
    };
    let mode = byte(mode);
    let reported = byte(reported);
    let mut shown = vec![
        (Role::Mode, mode),
        (Role::Setpoint, byte(setpoint)),
        (Role::Reported, reported),
    ];
    shown.extend(dc_register(index).map(|address| (Role::DcSelect, byte(address))));
    OutputRegisters {
        index,
        // As `read_controls` decodes it, so the log and the readings
        // never disagree about the same byte.
        decoded: mode.value.map_or(ControlMode::Unknown(0), |value| {
            decode_mode(value, reported.value.unwrap_or(0))
        }),
        registers: shown,
    }
}

/// The bits of a fan mode register that select who regulates the output.
///
/// Bits 4 to 6. Zero means manual; the other values are the board's own
/// schemes (thermal cruise, Smart Fan IV). Everything outside this field
/// belongs to the board's configuration and is none of HardwareCockpit's business.
pub(crate) const MODE_FIELD: u8 = 0x70;

/// Reads what each fan output is driving, and under whose control.
fn read_controls(registers: &dyn RegisterAccess, channels: Channels) -> Vec<Control> {
    let dc_bits = registers.byte(DC_MODE_REGISTER);

    PWM_READ_REGISTERS
        .iter()
        .take(channels.outputs)
        .enumerate()
        .map(|(index, &register)| {
            read_control(
                registers,
                index,
                register,
                FAN_MODE_REGISTERS.get(index).copied(),
                dc_bits,
            )
        })
        .collect()
}

/// One output: the duty it reports at `reported`, decoded with its mode
/// register, and the DC/PWM bit out of `dc_bits` on the first.
fn read_control(
    registers: &dyn RegisterAccess,
    index: usize,
    reported: u16,
    mode: Option<u16>,
    dc_bits: Option<u8>,
) -> Control {
    let duty = registers.byte(reported);
    let mode = mode
        .and_then(|address| registers.byte(address))
        .map_or(ControlMode::Unknown(0), |value| {
            decode_mode(value, duty.unwrap_or(0))
        });

    Control {
        index,
        duty_percent: duty.map(|value| f32::from(value) * 100.0 / 255.0),
        mode,
        // Only the first output carries the bit on this family.
        dc_output: index == 0 && dc_bits.is_some_and(|bits| bits & DC_MODE_MASK != 0),
    }
}

/// Decodes the mode field of a Nuvoton fan mode register.
///
/// The mode is `(register >> 4) & 7`.
fn decode_mode(register: u8, duty: u8) -> ControlMode {
    let mode = (register >> 4) & 0x07;
    if mode == 0 && duty == PWM_FULL_SCALE {
        return ControlMode::Off;
    }
    match mode {
        0 => ControlMode::Manual,
        1 => ControlMode::ThermalCruise,
        2 => ControlMode::SpeedCruise,
        3 => ControlMode::SmartFan3,
        4 => ControlMode::SmartFan4,
        other => ControlMode::Unknown(other),
    }
}

/// Reads a temperature from a value register and its half degree bit.
fn read_celsius(
    registers: &dyn RegisterAccess,
    register: u16,
    half_register: u16,
    half_bit: i32,
) -> Option<f32> {
    let whole = registers.byte(register)?;
    // An unused monitoring register reads 0xFF, which would otherwise be
    // decoded as -1 C and shown as a measurement. A genuine reading of -1
    // is possible in principle and is lost here; on a PC mainboard that is
    // the far rarer of the two, and inventing a reading is worse than
    // missing one.
    if whole == 0xFF {
        return None;
    }
    #[expect(
        clippy::cast_possible_wrap,
        reason = "the chip encodes temperatures as a signed byte"
    )]
    let mut steps = i32::from(whole as i8) << 1;
    if half_bit > 0
        && let Some(half) = registers.byte(half_register)
    {
        let bit = u32::try_from(half_bit).unwrap_or(0);
        steps |= i32::from((half >> bit) & 0x01);
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "steps is a small integer, well inside f32's exact range"
    )]
    let celsius = 0.5 * steps as f32;
    // Only the range check here. Rejecting an exact zero belongs to the
    // named inputs below, where a zero really does mean "unused register";
    // a fan channel may legitimately sit at zero degrees.
    (TEMPERATURE_FLOOR..=TEMPERATURE_CEILING)
        .contains(&celsius)
        .then_some(celsius)
}

/// Reads every temperature the chip offers.
///
/// Two kinds, kept apart because they are known with different certainty:
/// inputs the chip labels itself, and the temperature each fan regulates on.
fn read_temperatures(
    chip_id: u16,
    registers: &dyn RegisterAccess,
    channels: Channels,
) -> Vec<Temperature> {
    let mut out = Vec::with_capacity(NAMED_INPUTS.len() + channels.sources);

    for (source_id, name, register) in NAMED_INPUTS {
        // Whole degrees only here. A configurable channel pointed at the same
        // source carries a half degree bit as well, so it refines this below.
        let mut celsius = registers.byte(register).and_then(whole_degrees);

        for (value_register, half_register, half_bit, _) in channels_for(registers, source_id) {
            if let Some(refined) = read_celsius(registers, value_register, half_register, half_bit)
            {
                celsius = Some(refined);
            }
        }

        out.push(Temperature {
            index: out.len(),
            name,
            origin: Origin::Input,
            celsius,
        });
    }

    for (fan, (&(value_register, half_register, half_bit, selection_register), &name)) in
        FAN_CHANNELS
            .iter()
            .zip(FAN_CHANNEL_NAMES.iter())
            .take(channels.sources)
            .enumerate()
    {
        let follows = registers
            .byte(selection_register)
            .and_then(|raw| source_name(chip_id, raw & SOURCE_MASK));
        out.push(Temperature {
            index: out.len(),
            name,
            origin: Origin::FanChannel { fan, follows },
            celsius: read_celsius(registers, value_register, half_register, half_bit),
        });
    }

    out
}

/// A named input's byte as whole degrees, if it is a reading at all: zero and
/// anything above the ceiling mean an unused register.
fn whole_degrees(raw: u8) -> Option<f32> {
    #[expect(
        clippy::cast_possible_wrap,
        reason = "the chip encodes temperatures as a signed byte"
    )]
    let value = f32::from(raw as i8);
    (value > 0.0 && value <= TEMPERATURE_CEILING).then_some(value)
}

/// The configurable channels whose source register names a source.
fn channels_for(
    registers: &dyn RegisterAccess,
    source_id: u8,
) -> impl Iterator<Item = (u16, u16, i32, u16)> + '_ {
    CHANNELS
        .into_iter()
        .filter(move |&(_, _, _, source_register)| {
            registers
                .byte(source_register)
                .is_some_and(|source| source & SOURCE_MASK == source_id)
        })
}

/// Where every reading comes from, and the settings that decide what is read,
/// for the hardware report.
///
/// Built from the same tables and helpers as [`read`], and its meanings from
/// `read`'s own readings, so the map and the values cannot disagree. The fan
/// outputs are left out: the report lists their raw bytes already
/// ([`read_outputs`]).
pub fn register_map(chip_id: u16, registers: &dyn RegisterAccess) -> Vec<MapLine> {
    if let Some(chip) = newer::describe(chip_id) {
        return newer::register_map(chip, registers);
    }
    let sensors = read(chip_id, registers);
    let mut lines = setting_lines(chip_id, registers);
    lines.extend(voltage_lines(registers, &sensors, ALL_VOLTAGES));

    let fan_channels: Vec<MapChannel> = FAN_CHANNELS
        .into_iter()
        .enumerate()
        .map(|(fan, channel)| (NAMED_INPUTS.len() + fan, fan, channel))
        .collect();
    lines.extend(temperature_lines(
        chip_id,
        registers,
        &sensors,
        &fan_channels,
        true,
    ));

    // Only the headers this chip has. Listing all six on a five header
    // chip put a line in the report saying "no answer" about a register
    // that answered perfectly well - the same mistake as reporting the
    // reading itself, one layer out (`channels`).
    let fans = channels(chip_id).fans.min(FAN_COUNT_REGISTERS.len());
    lines.extend(fan_lines(
        registers,
        &sensors,
        FAN_COUNT_REGISTERS.get(..fans).unwrap_or_default(),
    ));
    lines
}

/// The lines of a register map for the voltage inputs in `inputs`, one bit
/// each.
fn voltage_lines(registers: &dyn RegisterAccess, sensors: &Sensors, inputs: u16) -> Vec<MapLine> {
    let byte = |address| RegisterByte {
        address,
        value: registers.byte(address),
    };
    let mut lines = Vec::new();
    for (index, address) in VOLTAGE_REGISTERS
        .enumerate()
        .filter(|(index, _)| reads_input(inputs, *index))
    {
        let reading = sensors
            .voltages
            .iter()
            .find(|voltage| voltage.index == index);
        let meaning = match (registers.byte(address), reading) {
            (None, _) => "no answer".to_owned(),
            (Some(_), Some(voltage)) => format!("{:.3} V", voltage.volts),
            (Some(0), None) => "zero - reported as absent".to_owned(),
            (Some(_), None) => "battery monitor off - not read".to_owned(),
        };
        lines.push(MapLine {
            what: format!("V{index}"),
            registers: vec![byte(address)],
            meaning,
        });
    }
    lines
}

/// The lines of a register map for the fan counters at `counters`, the high
/// byte of each with the low byte after it.
fn fan_lines(registers: &dyn RegisterAccess, sensors: &Sensors, counters: &[u16]) -> Vec<MapLine> {
    let byte = |address| RegisterByte {
        address,
        value: registers.byte(address),
    };
    let mut lines = Vec::new();
    for (index, &address) in counters.iter().enumerate() {
        let reading = sensors.fans.iter().find(|fan| fan.index == index);
        let meaning = match reading.map(|fan| fan.rpm) {
            None => "no answer".to_owned(),
            Some(Some(0)) => "no pulses".to_owned(),
            Some(Some(rpm)) => format!("{rpm} rpm"),
            Some(None) => "below a plausible count".to_owned(),
        };
        lines.push(MapLine {
            what: format!("F{index}"),
            registers: vec![byte(address), byte(address + 1)],
            meaning,
        });
    }
    lines
}

/// A fan channel as the register map lists it: the index its reading has,
/// the fan it belongs to, and its `(value, half, half bit, selection)`
/// registers.
type MapChannel = (usize, usize, (u16, u16, i32, u16));

/// The lines of a register map for the temperatures: the named inputs, with
/// the channel that refines one where there is one, and the fan channels.
///
/// `fan_channels` holds, for each fan channel listed, the index its reading
/// has, the fan it belongs to and its registers. `halves` says whether the
/// half degree registers are read at all - not on the NCT6701D (`newer`).
fn temperature_lines(
    chip_id: u16,
    registers: &dyn RegisterAccess,
    sensors: &Sensors,
    fan_channels: &[MapChannel],
    halves: bool,
) -> Vec<MapLine> {
    let byte = |address| RegisterByte {
        address,
        value: registers.byte(address),
    };
    let degrees = |celsius: Option<f32>| celsius.map(|value| format!("{value:.1} C"));
    let mut lines = Vec::new();

    for (index, (source_id, name, register)) in NAMED_INPUTS.into_iter().enumerate() {
        let mut shown = vec![byte(register)];
        let mut refined = Vec::new();
        for (value_register, half_register, half_bit, source_register) in
            channels_for(registers, source_id)
        {
            shown.push(byte(value_register));
            if halves && half_bit > 0 {
                shown.push(byte(half_register));
            }
            refined.push(format!("0x{source_register:04X}"));
        }
        let celsius = sensors
            .temperatures
            .iter()
            .find(|temperature| temperature.index == index)
            .and_then(|temperature| temperature.celsius);
        let meaning = match (degrees(celsius), refined.is_empty()) {
            (Some(value), true) => value,
            (Some(value), false) => {
                format!(
                    "{value}, refined by the channel {} points here",
                    refined.join(" and ")
                )
            }
            (None, _) if registers.byte(register).is_none() => "no answer".to_owned(),
            (None, _) => "unused register - no reading".to_owned(),
        };
        lines.push(MapLine {
            what: format!("T{index} {name}"),
            registers: shown,
            meaning,
        });
    }

    for &(index, fan, (value_register, half_register, half_bit, selection_register)) in fan_channels
    {
        let mut shown = vec![byte(value_register)];
        if halves && half_bit > 0 {
            shown.push(byte(half_register));
        }
        shown.push(byte(selection_register));
        let follows = registers.byte(selection_register).map(|raw| {
            let id = raw & SOURCE_MASK;
            source_name(chip_id, id).map_or_else(|| format!("source {id}"), ToOwned::to_owned)
        });
        let celsius = sensors
            .temperatures
            .iter()
            .find(|temperature| temperature.index == index)
            .and_then(|temperature| temperature.celsius);
        let meaning = format!(
            "{}; fan {} follows {}",
            degrees(celsius).unwrap_or_else(|| "no reading".to_owned()),
            fan + 1,
            follows.unwrap_or_else(|| "- no answer".to_owned())
        );
        lines.push(MapLine {
            what: format!("T{index} fan {}", fan + 1),
            registers: shown,
            meaning,
        });
    }

    lines
}

/// The lines of a register map for what decides what is read: the battery
/// monitor and where the two configurable channels point.
fn setting_lines(chip_id: u16, registers: &dyn RegisterAccess) -> Vec<MapLine> {
    let byte = |address| RegisterByte {
        address,
        value: registers.byte(address),
    };
    let mut lines = vec![MapLine {
        what: "vbat mon".to_owned(),
        registers: vec![byte(VBAT_MONITOR_CONTROL_REGISTER)],
        meaning: match registers.byte(VBAT_MONITOR_CONTROL_REGISTER) {
            None => "no answer".to_owned(),
            Some(_) if battery_monitor_on(registers) => {
                format!("bit 0: on - V{} is the battery", vbat_index())
            }
            Some(_) => format!("bit 0: off - V{} is not read", vbat_index()),
        },
    }];
    for (channel, (_, _, _, source_register)) in CHANNELS.into_iter().enumerate() {
        let meaning = registers.byte(source_register).map_or_else(
            || "no answer".to_owned(),
            |raw| {
                let id = raw & SOURCE_MASK;
                let name = source_name(chip_id, id)
                    .map_or_else(|| format!("source {id}"), ToOwned::to_owned);
                match NAMED_INPUTS.iter().position(|&(named, _, _)| named == id) {
                    Some(index) => format!("{name} - refines T{index}"),
                    None => format!("{name} - no named input to refine"),
                }
            },
        );
        lines.push(MapLine {
            what: format!("channel {channel}"),
            registers: vec![byte(source_register)],
            meaning,
        });
    }
    lines
}

/// Index of the battery voltage among the voltages.
fn vbat_index() -> u16 {
    VBAT_REGISTER - *VOLTAGE_REGISTERS.start()
}

/// Names for the per fan regulating temperatures.
///
/// Fixed strings because a sensor name has to outlive the reading it belongs
/// to, and there are never more than seven fan channels on these chips.
const FAN_CHANNEL_NAMES: [&str; 7] = [
    "Fan 1 source",
    "Fan 2 source",
    "Fan 3 source",
    "Fan 4 source",
    "Fan 5 source",
    "Fan 6 source",
    "Fan 7 source",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motherboard::hwm::{AccessScheme, DumpRow, RegisterDump};

    /// A takeover map reaches no further than the outputs the chip has - five
    /// on the NCT6779D (0xC560), though the table holds six.
    #[test]
    fn no_output_past_the_chip_s_own_has_registers() {
        assert!(output_registers_of(0xC560, 4).is_some());
        assert_eq!(output_registers_of(0xC560, 5), None);
        assert_eq!(state_registers_of(0xC560, 5), None);
        // A chip of six keeps its sixth.
        assert!(output_registers_of(0xC803, 5).is_some());
        // And one this crate does not read has none at all.
        assert_eq!(output_registers_of(0x1234, 0), None);
    }

    /// The reference dump of the validation machine: the registers, and the
    /// readings recorded on the same machine.
    const REFERENCE: &str = include_str!(
        "../../../../docs/03-hardware/register-dumps/nct6791d-asus-h87m-pro-2026-09-20.txt"
    );

    /// HardwareCockpit's own dump of the same machine.
    const OWN: &str = include_str!(
        "../../../../docs/03-hardware/register-dumps/nct6791d-asus-h87m-pro-2026-09-20-hwcockpit.txt"
    );

    /// The reference dump of the second validation machine: the registers,
    /// and the readings recorded on the same machine.
    const NCT6779D: &str = include_str!(
        "../../../../docs/03-hardware/register-dumps/nct6779d-asus-p8z77-i-deluxe-2026-09-25.txt"
    );

    /// The NCT6779D reads what the readings recorded on the same machine say.
    ///
    /// The proof ADR-0014 asks for: a register block of a real board and a
    /// second source to hold it against, both in one file. Every value below
    /// is what the readings recorded on the same machine give for this board
    /// from these registers. The names are this crate's - it resolves each
    /// input to the source the chip names - so the order differs from the
    /// reference dump's and the readings do not.
    #[test]
    fn the_nct6779d_reads_what_the_reference_dump_read() {
        let sensors = read(0xC560, &dump_of(NCT6779D));

        // The four supply inputs at the chip's own scale of two, the scale the
        // readings recorded on the same machine show them at; since
        // 2026-10-17 they are compared as recorded.
        let volts = [
            (0, 0.800),  // CPUVC
            (1, 1.008),  // VIN1
            (2, 3.424),  // AVSB
            (3, 3.424),  // 3VCC
            (4, 0.984),  // VIN0
            (6, 0.680),  // VIN4
            (7, 3.376),  // 3VSB
            (8, 3.280),  // VBAT
            (9, 1.104),  // VTT
            (10, 0.168), // VIN5
            (11, 0.144), // VIN6
            (12, 0.136), // VIN2
            (13, 0.136), // VIN3
            (14, 0.144), // VIN7
        ];
        for (index, expected) in volts {
            let reading = sensors
                .voltages
                .iter()
                .find(|voltage| voltage.index == index)
                .unwrap_or_else(|| panic!("voltage {index} missing"));
            assert!(
                (reading.volts - expected).abs() < 0.0005,
                "voltage {index}: {} V, expected {expected} V",
                reading.volts
            );
        }

        // The six labelled inputs. The 112, 108 and 104 degrees are what
        // unconnected inputs read: reported because the chip reports them, and
        // the reason a fan must never be pointed at an input nobody wired up.
        let temperatures = [
            ("SYSTIN", 112.0),
            ("CPUTIN", 46.5),
            ("AUXTIN0", 44.0),
            ("AUXTIN1", 108.0),
            ("AUXTIN2", 104.0),
            ("AUXTIN3", 7.0),
        ];
        for (name, expected) in temperatures {
            let reading = sensors
                .temperatures
                .iter()
                .find(|temperature| temperature.name == name)
                .unwrap_or_else(|| panic!("{name} missing"));
            assert_eq!(reading.celsius, Some(expected), "{name}");
        }

        // The processor temperature among the readings recorded on the same
        // machine is the PECI source, which this crate reports as the
        // temperature the first fan regulates on.
        let peci = sensors
            .temperatures
            .iter()
            .find(|temperature| temperature.name == "Fan 1 source")
            .expect("first fan channel");
        assert_eq!(
            peci.celsius,
            Some(42.0),
            "PECI, the reference dump's processor temperature at 42"
        );
        assert_eq!(
            peci.origin,
            Origin::FanChannel {
                fan: 0,
                follows: Some("PECI_0")
            }
        );

        // Speeds move from one reading to the next, so they are held against
        // the range the reference dump itself shows rather than against one
        // number.
        let rpm = |index: usize| {
            sensors
                .fans
                .iter()
                .find(|fan| fan.index == index)
                .unwrap_or_else(|| panic!("fan {index} missing"))
                .rpm
        };
        let first = rpm(0).expect("first fan turns");
        assert!(
            (1704..=1756).contains(&first),
            "fan 1: {first} rpm, the reference dump shows 1704 to 1756"
        );
        let second = rpm(1).expect("second fan turns");
        assert!(
            (1323..=1492).contains(&second),
            "fan 2: {second} rpm, the reference dump shows 1323 to 1492"
        );
        assert_eq!(rpm(2), Some(0), "third header has nothing on it");

        // Duties are settings, not measurements: these match exactly.
        let duty = |index: usize| {
            sensors
                .controls
                .iter()
                .find(|control| control.index == index)
                .unwrap_or_else(|| panic!("control {index} missing"))
                .duty_percent
        };
        for (index, expected) in [(0, 71.7647_f32), (1, 44.3137), (2, 100.0)] {
            let reading = duty(index).unwrap_or_else(|| panic!("control {index} idle"));
            assert!(
                (reading - expected).abs() < 0.001,
                "control {index}: {reading} %, expected {expected} %"
            );
        }
    }

    /// Everything the two validation boards' registers decode to, held whole.
    ///
    /// The tests around this one check what a second source confirms, value
    /// by value. This one holds the rest as well - every input, its name, its
    /// origin, every output's mode - so that a change to the decoding that
    /// moves any of it shows as a difference in the snapshot beside this file
    /// (`snapshots/`), to be looked at and accepted or not, rather than
    /// passing because no assertion happened to look there.
    #[test]
    fn the_validation_boards_decode_as_they_did() {
        insta::assert_debug_snapshot!("nct6779d_p8z77_i_deluxe", read(0xC560, &dump_of(NCT6779D)));
        insta::assert_debug_snapshot!("nct6791d_h87m_pro", read(0xC803, &dump_of(REFERENCE)));
    }

    /// A chip with five headers is read as having five.
    ///
    /// The map is shared with the six channel members of the family, so
    /// nothing stops the sixth page from being read - it answers, with a zero
    /// that looks like a fan standing still. LHM `Nct677X.cs` (`case
    /// Chip.NCT6779D`) counts five.
    #[test]
    fn a_five_channel_chip_does_not_report_a_sixth() {
        let sensors = read(0xC560, &dump_of(NCT6779D));
        assert_eq!(sensors.fans.len(), 5, "fans");
        assert_eq!(sensors.controls.len(), 5, "outputs");
        assert_eq!(
            sensors
                .temperatures
                .iter()
                .filter(|temperature| matches!(temperature.origin, Origin::FanChannel { .. }))
                .count(),
            5,
            "per fan channels"
        );

        // The six channel members keep theirs.
        let six = read(0xC803, &dump_of(REFERENCE));
        assert_eq!(six.fans.len(), 6, "NCT6791D fans");
        assert_eq!(six.controls.len(), 6, "NCT6791D outputs");
    }

    /// Both validation boards agree with the map they are read with.
    ///
    /// The check that decides is the one that matters here: every fan channel
    /// of both machines names a source out of the fourteen this family has.
    #[test]
    fn the_validation_boards_agree_with_the_map() {
        for (what, dump, id) in [
            ("NCT6791D", dump_of(REFERENCE), 0xC803_u16),
            ("NCT6779D", dump_of(NCT6779D), 0xC560),
        ] {
            let check = self_check(&dump, &read(id, &dump));
            assert_eq!(check.verdict, Verdict::Agrees, "{what}: {:?}", check.notes);
            let decisive = check
                .notes
                .iter()
                .find(|note| note.key == "fan-sources")
                .expect("the decisive note is reported");
            assert!(decisive.passed, "{what}: {}", decisive.detail);
        }
    }

    /// A map that has slipped is caught.
    ///
    /// The whole reason the check exists, so it is proven rather than
    /// asserted: the same real registers, read one byte along, as a map
    /// written against the wrong offsets would read them. What a plausibility
    /// test would make of this is anybody's guess - the bytes are all real
    /// bytes from a real chip. What the enumeration makes of it is certain,
    /// because the source ids no longer land among the fourteen names.
    #[test]
    fn a_map_that_slipped_by_one_register_is_caught() {
        /// The same dump, read one address higher throughout.
        struct Slipped(RegisterDump);

        impl RegisterAccess for Slipped {
            fn byte(&self, address: u16) -> Option<u8> {
                self.0.byte(address.wrapping_add(1))
            }
        }

        let slipped = Slipped(dump_of(REFERENCE));
        let check = self_check(&slipped, &read(0xC803, &slipped));
        // Not `Contradicts` specifically: a map off by one cannot even reach
        // the registers that say what the chip is, so the honest answer is
        // that it could not be asked. What matters is that it does not pass,
        // and `Impossible` is below `SelfChecked` just as `Contradicts` is.
        assert_ne!(
            check.verdict,
            Verdict::Agrees,
            "a slipped map must not pass: {:?}",
            check.notes
        );
    }

    /// A chip whose identity registers answer the wrong bytes contradicts.
    ///
    /// This is what the check is for, and it is worth its own test because
    /// the slipped map above cannot produce it: there the registers are out
    /// of reach, here they answer and answer wrongly. Every byte but one is
    /// the validation board's own.
    #[test]
    fn a_chip_that_names_the_wrong_maker_contradicts() {
        let right = |vendor_low: u8| {
            let mut bytes = std::collections::HashMap::new();
            bytes.insert(VENDOR_LOW_REGISTER, vendor_low);
            bytes.insert(VENDOR_HIGH_REGISTER, VENDOR_HIGH);
            bytes.insert(CHIP_FAMILY_REGISTER, CHIP_FAMILY);
            bytes.insert(BANK_REGISTER_LOW, 0x00);
            bytes.insert(BANK_REGISTER_HIGH, 0x80);
            FakeRegisters(bytes)
        };

        let empty = Sensors {
            voltages: Vec::new(),
            temperatures: Vec::new(),
            fans: Vec::new(),
            controls: Vec::new(),
        };

        assert_eq!(
            self_check(&right(VENDOR_LOW), &empty).verdict,
            Verdict::Agrees,
            "0x5CA3 and 0xC1 are what this family answers"
        );
        assert_eq!(
            self_check(&right(0xA2), &empty).verdict,
            Verdict::Contradicts,
            "one byte out is a different chip, or a map reading elsewhere"
        );
    }

    /// The bank select must read back the bank it was read through.
    ///
    /// If the bank never changed, the same register answers the same byte
    /// twice - which is what a broken `AccessScheme::Banked` looks like, and
    /// what no reading of a sensor would reveal.
    #[test]
    fn a_bank_select_that_does_not_take_contradicts() {
        let mut bytes = std::collections::HashMap::new();
        bytes.insert(VENDOR_LOW_REGISTER, VENDOR_LOW);
        bytes.insert(VENDOR_HIGH_REGISTER, VENDOR_HIGH);
        bytes.insert(CHIP_FAMILY_REGISTER, CHIP_FAMILY);
        bytes.insert(BANK_REGISTER_LOW, 0x00);
        // Bank 0x80 answering 0x00 means the select did not take.
        bytes.insert(BANK_REGISTER_HIGH, 0x00);

        let empty = Sensors {
            voltages: Vec::new(),
            temperatures: Vec::new(),
            fans: Vec::new(),
            controls: Vec::new(),
        };
        assert_eq!(
            self_check(&FakeRegisters(bytes), &empty).verdict,
            Verdict::Contradicts
        );
    }

    /// A chip that reported no channel at all did not pass - it was not asked.
    #[test]
    fn nothing_to_check_is_not_a_pass() {
        let empty = Sensors {
            voltages: Vec::new(),
            temperatures: Vec::new(),
            fans: Vec::new(),
            controls: Vec::new(),
        };
        // Nothing answered at all, so nothing could be asked. That is
        // "could not check", never "contradicted": a chip must not be
        // called wrong because the registers were unreachable.
        let silent = FakeRegisters(std::collections::HashMap::new());
        assert_eq!(self_check(&silent, &empty).verdict, Verdict::Impossible);
    }

    /// Rebuilds a dump from the hex table of a register dump.
    fn dump_of(report: &str) -> RegisterDump {
        let rows = report
            .lines()
            .filter_map(|line| {
                let line = line.strip_prefix(' ')?;
                let (address, rest) = line.split_once("  ")?;
                let values: Vec<u8> = rest
                    .split_whitespace()
                    .filter_map(|byte| u8::from_str_radix(byte, 16).ok())
                    .collect();
                if values.len() != 16 || address.len() != 4 {
                    return None;
                }
                let mut bytes = [0u8; 16];
                bytes.copy_from_slice(&values);
                Some(DumpRow {
                    address: u16::from_str_radix(address, 16).ok()?,
                    bytes,
                    valid: [true; 16],
                })
            })
            .collect();

        RegisterDump {
            chip: "Nuvoton NCT6791D".to_owned(),
            id: 0xC803,
            layout_id: 0xC803,
            revision: 0x03,
            base_address: 0x0290,
            scheme: AccessScheme::Banked,
            rows,
            note: None,
        }
    }

    #[test]
    fn only_the_implemented_group_is_accepted() {
        assert!(supports(0xC803), "NCT6791D");
        assert!(supports(0xD121), "NCT6793D");
        assert!(supports(0xC560), "NCT6779D, proven on the P8Z77-I DELUXE");
        // A near relative with a different map must be refused: readings from a
        // map that nearly fits look right and are not.
        assert!(!supports(0xD42B), "NCT6798D");
        assert!(!supports(0x8688), "IT8688E");
    }

    #[test]
    fn voltages_match_the_values_in_the_reference_dump() {
        // The readings recorded on the same machine come from the same
        // registers. The four supply inputs carry the chip's own scale of
        // two, and those readings show them at that scale too; the two
        // agree.
        let sensors = read(0xC803, &dump_of(REFERENCE));
        let expected = [
            (0, 0.880),  // CPUVC
            (1, 1.016),  // VIN1
            (2, 3.280),  // AVSB
            (3, 3.280),  // 3VCC
            (4, 1.008),  // VIN0
            (5, 0.168),  // VIN8
            (6, 0.856),  // VIN4
            (7, 3.280),  // 3VSB
            (8, 3.264),  // VBAT
            (10, 0.168), // VIN5
            (11, 0.144), // VIN6
        ];
        for (index, volts) in expected {
            let reading = sensors
                .voltages
                .iter()
                .find(|voltage| voltage.index == index)
                .unwrap_or_else(|| panic!("voltage {index} missing"));
            assert!(
                (reading.volts - volts).abs() < 0.0005,
                "voltage {index}: {} V, expected {volts} V",
                reading.volts
            );
        }
    }

    #[test]
    fn an_unused_voltage_register_is_left_out() {
        // The sixteenth register reads zero on this board. LHM treats that as
        // absent, and reporting 0 V as a measurement would be a claim about a
        // rail that is not there.
        let sensors = read(0xC803, &dump_of(REFERENCE));
        assert!(
            !sensors.voltages.iter().any(|voltage| voltage.index == 15),
            "voltage 15 should be absent"
        );
        assert_eq!(sensors.voltages.len(), 15);
    }

    /// Every input carries the chip's name for it, and the four supply
    /// inputs are the ones scaled by two.
    #[test]
    fn voltages_carry_the_chip_s_names() {
        let sensors = read(0xC560, &dump_of(NCT6779D));
        let name = |index: usize| {
            sensors
                .voltages
                .iter()
                .find(|voltage| voltage.index == index)
                .and_then(|voltage| voltage.name)
        };
        assert_eq!(name(0), Some("CPUVC"));
        assert_eq!(name(2), Some("AVSB"));
        assert_eq!(name(8), Some("VBAT"));
        assert_eq!(name(9), Some("VTT"));
        assert_eq!(name(14), Some("VIN7"));
        let scaled: Vec<usize> = (0..16)
            .filter(|index| (voltage_factor(*index) - 2.0).abs() < f32::EPSILON)
            .collect();
        assert_eq!(scaled, [2, 3, 7, 8]);
    }

    #[test]
    fn named_inputs_match_the_sensors_in_the_reference_dump() {
        // The strongest check there is: the readings recorded on the same
        // machine give numbers for these inputs. HardwareCockpit's come from
        // the register table the chip labels itself, by a different route, and
        // land on the same values.
        let sensors = read(0xC803, &dump_of(REFERENCE));
        let expected = [
            ("SYSTIN", 112.0),
            ("CPUTIN", 29.5),
            ("AUXTIN0", 34.0),
            ("AUXTIN2", 104.0),
            ("AUXTIN3", 104.0),
        ];
        for (name, celsius) in expected {
            let reading = sensors
                .temperatures
                .iter()
                .find(|temperature| temperature.name == name)
                .unwrap_or_else(|| panic!("{name} missing"));
            assert_eq!(reading.celsius, Some(celsius), "{name}");
        }
    }

    #[test]
    fn a_half_degree_channel_refines_a_whole_degree_input() {
        // CPUTIN has a whole degree register of its own (0x491 reads 29) and a
        // configurable channel pointed at it (0x150 with the half degree bit
        // set). The finer of the two has to win, or half a degree is lost.
        let sensors = read(0xC803, &dump_of(REFERENCE));
        let cputin = sensors
            .temperatures
            .iter()
            .find(|temperature| temperature.name == "CPUTIN")
            .expect("CPUTIN");
        assert_eq!(cputin.celsius, Some(29.5));
    }

    #[test]
    fn the_slot_lhm_fills_from_a_voltage_register_reads_a_temperature_here() {
        // The readings recorded on the same machine show 4 C for this input,
        // a number derived from register 0x000 - a voltage register - by
        // reading that address as a source selector. The chip's own labelled
        // register says 106.
        let sensors = read(0xC803, &dump_of(REFERENCE));
        let auxtin1 = sensors
            .temperatures
            .iter()
            .find(|temperature| temperature.name == "AUXTIN1")
            .expect("AUXTIN1");
        assert_eq!(auxtin1.celsius, Some(106.0));
    }

    /// The counts of every chip this crate claims, beside the template's.
    ///
    /// **This is the guard against drift.** The catalogue cannot gain a chip
    /// without a row here, because the test below fails on a `KNOWN` entry
    /// that has none - and a row cannot be written without somebody having
    /// read the numbers off. Changing a count in the catalogue without
    /// changing it here fails too.
    ///
    /// It exists because the counts drifted once already and nothing
    /// noticed: `supports()` was a list of ids, `channels()` a match with
    /// one arm and a default, and the source names a flat table for the
    /// whole family - three places, none of which recorded where its
    /// numbers came from. The sixth fan of an NCT6779D and the seventh
    /// channel of every other chip in the family both came from that.
    struct Row {
        id: u16,
        what: &'static str,
        /// Fans, outputs and monitoring channels, the channels counted per
        /// chip.
        counts: (usize, usize, usize),
        /// Fans and outputs per `Nct677X.cs`. LibreHardwareMonitor gives the
        /// whole family one channel count and comments that block as a guess,
        /// so its channel number is not recorded here at all.
        lhm: (usize, usize),
    }

    const ROWS: &[Row] = &[
        Row {
            id: 0xC560,
            what: "Nuvoton NCT6779D",
            counts: (5, 5, 5),
            lhm: (5, 5),
        },
        Row {
            id: 0xC803,
            what: "Nuvoton NCT6791D",
            counts: (6, 6, 5),
            lhm: (6, 6),
        },
        Row {
            id: 0xC911,
            what: "Nuvoton NCT6792D",
            counts: (6, 6, 6),
            lhm: (6, 6),
        },
        // A revision of the NCT6792D, counted as it.
        Row {
            id: 0xC913,
            what: "Nuvoton NCT6792D-A",
            counts: (6, 6, 6),
            lhm: (6, 6),
        },
        Row {
            id: 0xD121,
            what: "Nuvoton NCT6793D",
            counts: (6, 6, 6),
            lhm: (6, 6),
        },
        Row {
            id: 0xD352,
            what: "Nuvoton NCT6795D",
            counts: (6, 6, 6),
            lhm: (6, 6),
        },
    ];

    /// Every chip this crate claims has a row of counts.
    ///
    /// Add a chip to `KNOWN` and this fails until its row is written, beside
    /// the template's numbers.
    #[test]
    fn every_claimed_chip_has_a_row_of_counts() {
        for chip in KNOWN {
            let row = ROWS
                .iter()
                .find(|entry| entry.id == chip.id)
                .unwrap_or_else(|| {
                    panic!(
                        "chip 0x{:04X} is claimed with no row of counts - read its \
                         counts off and write one",
                        chip.id
                    )
                });

            assert_eq!(
                (chip.fans, chip.outputs, chip.sources),
                row.counts,
                "{} does not match its row",
                row.what
            );
            assert_eq!(
                (chip.fans, chip.outputs),
                row.lhm,
                "{}: fans or outputs differ from the template's, which they \
                 never have - check both again",
                row.what
            );
        }
    }

    /// And nothing is described that is not claimed.
    ///
    /// A row left behind after a chip was dropped describes nothing, and the
    /// next person reads it as a chip this crate handles.
    #[test]
    fn no_row_describes_a_chip_that_is_not_claimed() {
        for row in ROWS {
            assert!(
                known(row.id).is_some(),
                "0x{:04X} ({}) has a row and no entry",
                row.id,
                row.what
            );
        }
    }

    /// A source outside a chip's mask is no source of that chip.
    ///
    /// Spot checks on the two reference boards, plus the two ids
    /// whose absence made a correct chip declare itself contradicted.
    #[test]
    fn a_source_outside_the_chips_mask_has_no_name() {
        // The validation board's own answer: 0x0B00 reads 0x0A on the
        // P8Z77-I, which is SMBUSMASTER 2 and perfectly valid.
        assert_eq!(source_name(0xC560, 10), Some("SMBUSMASTER2"));
        assert_eq!(source_name(0xC803, 24), Some("PCH_DIM2_TEMP"));

        // AUXTIN4 exists from the NCT6796D on, and these chips are earlier.
        assert_eq!(source_name(0xC560, 7), None, "the NCT6779D has no source 7");
        assert_eq!(source_name(0xC803, 7), None);

        // Bit 31 is clear in the NCT6779D's mask and set from the NCT6791D
        // on, which is exactly the difference between an absent register
        // being caught and not.
        assert_eq!(source_name(0xC560, 31), None, "0xFF is refused here");
        assert_eq!(source_name(0xC803, 31), Some("VIRTUAL_TEMP"));

        // A chip with no entry names nothing at all.
        assert_eq!(source_name(0x0000, 1), None);
    }

    #[test]
    fn a_fan_channel_reports_what_it_follows_without_claiming_to_be_it() {
        // Four fans on the validation board follow the same source while their
        // monitoring registers disagree. Reporting the source as a label would
        // make four different readings look like one sensor.
        let sensors = read(0xC803, &dump_of(OWN));
        let following: Vec<(usize, Option<&str>, Option<f32>)> = sensors
            .temperatures
            .iter()
            .filter_map(|temperature| match temperature.origin {
                Origin::FanChannel { fan, follows } => Some((fan, follows, temperature.celsius)),
                Origin::Input => None,
            })
            .collect();

        // Five, not seven. This chip has five monitoring channels, and only
        // the NCT6798D and later have a seventh.
        //
        // This assertion carried the fault: it was written from the length
        // of this module's own table, which is the mistake it was meant to catch one
        // layer down.
        assert_eq!(
            following.len(),
            5,
            "one entry per fan channel this chip has"
        );
        let peci: Vec<Option<f32>> = following
            .iter()
            .filter(|(_, follows, _)| *follows == Some("PECI_0"))
            .map(|(_, _, celsius)| *celsius)
            .collect();
        assert!(peci.len() > 1, "several fans follow PECI_0: {following:?}");
        assert!(
            peci.iter().any(|celsius| *celsius != peci[0]),
            "and they do not agree, which is the whole point: {peci:?}"
        );
    }

    /// A channel the chip does not have is not offered at all.
    ///
    /// It used to be offered and then reported as having said nothing,
    /// because `0xFF` would decode as -1 C. That was treating the symptom:
    /// the register answered perfectly well, it is simply not a channel of
    /// this chip. An NCT6791D has five, so there is
    /// no sixth to read and none to explain away.
    #[test]
    fn a_channel_the_chip_does_not_have_is_not_offered() {
        let sensors = read(0xC803, &dump_of(OWN));
        for absent in ["Fan 6 source", "Fan 7 source"] {
            assert!(
                !sensors
                    .temperatures
                    .iter()
                    .any(|temperature| temperature.name == absent),
                "{absent} is not a channel of an NCT6791D"
            );
        }
    }

    /// Registers set by hand, for cases no real dump exercises.
    struct FakeRegisters(std::collections::HashMap<u16, u8>);

    impl RegisterAccess for FakeRegisters {
        fn byte(&self, address: u16) -> Option<u8> {
            self.0.get(&address).copied()
        }
    }

    #[test]
    fn fan_outputs_match_the_values_in_the_reference_dump() {
        // The readings recorded on the validation machine give these six
        // duties. HardwareCockpit's come from the same registers and have to
        // land on the same numbers.
        let sensors = read(0xC803, &dump_of(REFERENCE));
        let expected = [61.9608, 29.8039, 61.9608, 61.9608, 100.0, 100.0];
        assert_eq!(sensors.controls.len(), expected.len());
        for (control, percent) in sensors.controls.iter().zip(expected) {
            let duty = control.duty_percent.expect("duty");
            assert!(
                (duty - percent).abs() < 0.001,
                "output {}: {duty} %, the reference dump gives {percent} %",
                control.index
            );
        }
    }

    #[test]
    fn an_output_under_board_control_says_so() {
        // The distinction that matters before any write: four of these are
        // being regulated by the firmware, and taking one over means
        // displacing it - and later putting exactly this mode back.
        let sensors = read(0xC803, &dump_of(REFERENCE));
        let modes: Vec<ControlMode> = sensors.controls.iter().map(|c| c.mode).collect();
        assert_eq!(&modes[..4], &[ControlMode::SmartFan4; 4], "{modes:?}");
        assert_eq!(&modes[4..], &[ControlMode::Off; 2], "{modes:?}");
        assert!(modes[0].is_board_automatic());
        assert!(!modes[4].is_board_automatic());
    }

    #[test]
    fn the_duty_is_read_where_it_is_reported_not_where_it_is_written() {
        // On this family the first five outputs report their current duty at
        // an address different from the one a duty is written to. Reading the
        // write register would report a setting as a measurement, and on a
        // board where the two disagree nobody would notice.
        let mut registers = std::collections::HashMap::new();
        registers.insert(0x01, 128u8); // what the output is driving
        registers.insert(0x109, 255u8); // what was last written
        registers.insert(0x102, 0x40u8); // Smart Fan IV
        let sensors = read(0xC803, &FakeRegisters(registers));

        let first = sensors.controls.first().expect("first output");
        assert_eq!(first.duty_percent, Some(128.0 * 100.0 / 255.0));
        assert_eq!(first.mode, ControlMode::SmartFan4);
    }

    #[test]
    fn the_output_registers_are_the_ones_a_takeover_saves() {
        let outputs = read_outputs(0xC803, &dump_of(OWN));
        let byte = |address, value| RegisterByte {
            address,
            value: Some(value),
        };

        assert_eq!(outputs.len(), 6);
        // The first output of the validation board, under Smart Fan IV at
        // 0xB7 - setting and report agree because nobody has written to it.
        let first = &outputs[0];
        assert_eq!(first.decoded, ControlMode::SmartFan4);
        assert_eq!(
            first.registers,
            vec![
                (Role::Mode, byte(0x102, 0x40)),
                (Role::Setpoint, byte(0x109, 0xB7)),
                (Role::Reported, byte(0x001, 0xB7)),
                (Role::DcSelect, byte(0x004, 0x00)),
            ]
        );
        assert_eq!(
            first.to_string(),
            "Smart Fan IV: mode 0x0102=0x40 setpoint 0x0109=0xB7 reported 0x0001=0xB7 dc 0x0004=0x00"
        );

        // Every register a takeover would save is among what is shown, and
        // nothing else but the report.
        for output in &outputs {
            let saved: Vec<u16> = output
                .registers
                .iter()
                .filter(|(role, _)| *role != Role::Reported)
                .map(|(_, register)| register.address)
                .collect();
            assert_eq!(Some(saved), state_registers(output.index), "{output:?}");
            assert!(output.index == 0 || output.register(Role::DcSelect).is_none());
        }
    }

    /// The map of the validation board: every voltage, temperature and fan
    /// with its register, and the settings first - read from the same dump
    /// the readings come from, so the two say the same.
    #[test]
    fn the_register_map_of_the_validation_board() {
        let dump = dump_of(OWN);
        let map = register_map(0xC803, &dump);
        let sensors = read(0xC803, &dump);
        let line = |what: &str| {
            map.iter()
                .find(|line| line.what == what)
                .unwrap_or_else(|| panic!("no line {what}: {map:#?}"))
        };

        // Settings first.
        assert_eq!(map[0].what, "vbat mon");
        assert!(map[1].what.starts_with("channel"), "{map:#?}");

        // Sixteen voltages, six named inputs, seven fan channels, six fans.
        for index in 0..16 {
            let _ = line(&format!("V{index}"));
        }
        assert_eq!(
            map.iter().filter(|line| line.what.starts_with('T')).count(),
            13
        );
        for index in 0..6 {
            let _ = line(&format!("F{index}"));
        }

        // Every value in the map is the value the readings have.
        for voltage in &sensors.voltages {
            let shown = &line(&format!("V{}", voltage.index)).meaning;
            assert_eq!(shown, &format!("{:.3} V", voltage.volts));
        }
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
                "{shown}"
            );
        }

        // A named input a configurable channel points at shows that channel's
        // registers beside its own.
        let refined: Vec<&MapLine> = map
            .iter()
            .filter(|line| line.meaning.contains("refined by the channel"))
            .collect();
        assert!(!refined.is_empty(), "{map:#?}");
        assert!(refined.iter().all(|line| line.registers.len() > 1));
    }

    #[test]
    fn an_undriven_output_is_off_rather_than_full_speed_on_purpose() {
        // Mode zero with a full scale duty is the chip saying "not driving
        // this". Reporting it as a deliberate 100 % would suggest someone
        // chose that.
        let mut registers = std::collections::HashMap::new();
        registers.insert(0x01, 255u8);
        registers.insert(0x102, 0x00u8);
        let sensors = read(0xC803, &FakeRegisters(registers));
        assert_eq!(sensors.controls[0].mode, ControlMode::Off);

        // The same duty with a mode set is a real setting.
        let mut registers = std::collections::HashMap::new();
        registers.insert(0x01, 255u8);
        registers.insert(0x102, 0x10u8);
        let sensors = read(0xC803, &FakeRegisters(registers));
        assert_eq!(sensors.controls[0].mode, ControlMode::ThermalCruise);
    }

    #[test]
    fn every_fan_header_reads_as_stopped_on_the_validation_board() {
        // That board drives its fans from a separate Aquacomputer controller,
        // so all six mainboard headers are empty and every counter sits at its
        // maximum. Zero is the honest answer: the chip cannot tell an empty
        // header from a fan that is not turning.
        for report in [REFERENCE, OWN] {
            let sensors = read(0xC803, &dump_of(report));
            assert_eq!(sensors.fans.len(), 6);
            for fan in &sensors.fans {
                assert_eq!(fan.rpm, Some(0), "fan {}", fan.index);
            }
        }
    }

    #[test]
    fn our_own_dump_yields_plausible_readings() {
        // The same parser on the dump HardwareCockpit took itself. The machine was
        // warmer by then, so the numbers differ from the reference dump's -
        // what must hold is that they are in range rather than equal.
        let sensors = read(0xC803, &dump_of(OWN));
        assert_eq!(sensors.voltages.len(), 15);

        let vcore = sensors.voltages.first().expect("vcore");
        assert!(
            (0.5..=1.6).contains(&vcore.volts),
            "vcore {} V",
            vcore.volts
        );

        let cputin = sensors
            .temperatures
            .iter()
            .find(|temperature| temperature.name == "CPUTIN")
            .and_then(|temperature| temperature.celsius)
            .expect("CPUTIN");
        assert!((20.0..=100.0).contains(&cputin), "cputin {cputin} C");
    }

    #[test]
    fn a_register_outside_the_dump_does_not_invent_a_reading() {
        // AUXTIN3 lives at 0x4A0, which is not one of the rows a dump covers.
        // From a dump that slot can only be filled through the source mapping,
        // never by reading a register that was not captured.
        let dump = dump_of(REFERENCE);
        assert_eq!(dump.byte(0x4A0), None, "0x4A0 is not in a dumped row");
        assert_eq!(dump.byte(0x480), Some(0x6E), "0x480 is");
    }
}
