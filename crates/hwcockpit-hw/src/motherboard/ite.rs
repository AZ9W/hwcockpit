// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor, commit 2236d44b1182882a21c51419dc33dfdd97d47d43
//          LibreHardwareMonitorLib/Hardware/Motherboard/Lpc/IT87XX.cs
//            - constructor, lines 77-235: register maps and per chip counts
//            - Update(), lines 450-530: how the registers become readings
//            - SetControl(), SaveDefaultFanPwmControl(), lines 303-343 and
//              576-590: which registers taking an output over touches
//
//! Turning the registers of an ITE IT86xx/IT87xx chip into sensor readings.
//!
//! Common on Gigabyte and ASRock boards. Every register used here is one whose
//! meaning is settled, which is worth stating because on the Nuvoton side not
//! everything is (see [`crate::motherboard::nct`]). On the counts
//! per chip, though, this file parts company with LibreHardwareMonitor in
//! places - see `LAYOUTS`.
//!
//! # Where the numbers come from
//!
//! - **Voltages** are a fixed number of millivolts per count, and how many
//!   depends on the chip: 12, 11, 10.9 or 16. As with every chip, these are
//!   pin voltages - mainboard dividers are not undone here.
//! - **Temperatures** are plain signed bytes from consecutive registers, up to
//!   six. No source selection, no half degrees: simpler than Nuvoton, and
//!   there is correspondingly less that can be misread - except that the last
//!   three share their registers with voltages ten to twelve (see `LAYOUTS`).
//! - **Fan speeds** come from a 16 bit counter split over two registers:
//!   `1350000 / (count * 2)`. A count at full scale means no pulses.
//! - **Fan outputs** carry their mode in the top bit. While the board
//!   regulates, the duty **cannot be read at all** - the chip does not expose
//!   it. That is reported as a missing value rather than as a guess. How many
//!   outputs a chip has is its own number, not its fan count, and two chips
//!   keep their later outputs in other registers.
//!
//! # Status
//!
//! Ported from the tables. Under ADR-0014 that makes this family
//! `FromTables`: its chips are read and marked as read from tables, and
//! written as an unproven family (ADR-0173). One chip has been seen on
//! hardware: the registers of an IT8688E, recorded on a Gigabyte B550I AORUS
//! PRO AX on 2026-10-21, which the test
//! `the_it8688e_reads_what_its_recorded_registers_hold` reads. The file holds
//! the registers and what this crate made of them on that machine, not a
//! second source to hold them against, so it pins the map to a real chip and
//! does not prove it. Every other function here is exercised by tests against
//! hand-set registers, which proves the decoding but not the addresses.

use crate::motherboard::hwm::RegisterAccess;
use crate::sensors::{
    CheckNote, Control, ControlMode, Fan, MapLine, Origin, OutputRegisters, RegisterByte, Role,
    SelfCheck, Sensors, Temperature, Verdict, Voltage,
};

/// The voltage registers, in the chip's own order.
///
/// LHM `IT87XX.cs:636`, down to the out of sequence tail.
const VOLTAGE_REGISTERS: [u16; 13] = [
    0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2F, 0x2C, 0x2D, 0x2E,
];

/// First of the consecutive temperature registers.
///
/// LHM `IT87XX.cs:632`. Up to six:
/// `0x29` to `0x2E`. The last three are the same registers as voltages ten to
/// twelve (`VOLTAGE_REGISTERS`), and which of the two they are is the board's
/// choice - see [`LAYOUTS`].
const TEMPERATURE_BASE: u16 = 0x29;

/// Register that says, two bits per register, what `0x2C`, `0x2D` and `0x2E`
/// are on the chips that let the board choose.
///
/// Bits 0-1 for `0x2C`, 2-3 for `0x2D`, 4-5 for `0x2E`; two or three means a
/// temperature (four to six), one a voltage (ten to twelve), zero neither.
/// LHM does not read it. Asked only on the chips it is known for
/// ([`Layout::configurable`]).
const SHARED_INPUT_SELECT: u16 = 0x77;

/// Index of the first temperature and of the first voltage that live in the
/// shared registers.
const SHARED_TEMPERATURE_FIRST: usize = 3;
const SHARED_VOLTAGE_FIRST: usize = 10;

/// What one of the three shared registers is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SharedInput {
    /// A temperature, the next after the three fixed ones.
    Temperature,
    /// A voltage, the next after the chip's fixed ones.
    Voltage,
    /// Neither - or not known, which is treated the same: a register nobody
    /// can say the meaning of is not reported as anything.
    Unused,
}

/// What the three shared registers are, by what the chip says.
///
/// All three unused on a chip that does not let the board choose - its
/// counts in [`LAYOUTS`] already say what it reads - and when the register
/// does not answer.
fn shared_inputs(registers: &dyn RegisterAccess, layout: &Layout) -> [SharedInput; 3] {
    let select = if layout.configurable {
        registers.byte(SHARED_INPUT_SELECT)
    } else {
        None
    };
    std::array::from_fn(
        |position| match select.map(|bits| (bits >> (2 * position)) & 0x03) {
            Some(2 | 3) => SharedInput::Temperature,
            Some(1) => SharedInput::Voltage,
            _ => SharedInput::Unused,
        },
    )
}

/// Low bytes of the first five 16 bit fan counters.
///
/// LHM `IT87XX.cs:641` (`FAN_TACHOMETER_REG`). The sixth is a chip's own
/// matter - see [`SixthFan`].
const FAN_COUNT_LOW: [u16; 5] = [0x0D, 0x0E, 0x0F, 0x80, 0x82];

/// High bytes of the first five 16 bit fan counters.
///
/// LHM `IT87XX.cs:640` (`FAN_TACHOMETER_EXT_REG`).
const FAN_COUNT_HIGH: [u16; 5] = [0x18, 0x19, 0x1A, 0x81, 0x83];

/// Register whose bits say whether fan counters four and five are enabled.
///
/// LHM `IT87XX.cs:626` and `:249-253`: bit 4 for fan 4, bit 5 for fan 5. A
/// disabled counter reads as noise, so it is reported as no reading rather
/// than as a speed. Where the sixth one's bit is depends on the chip
/// ([`SixthFan`]).
const FAN_ENABLE_REGISTER: u16 = 0x0C;

/// Where a chip keeps its sixth fan counter, and the bit that says it runs.
#[derive(Debug, Clone, Copy)]
struct SixthFan {
    /// Low byte of the counter.
    low: u16,
    /// High byte of the counter.
    high: u16,
    /// Register holding the enable bit.
    enable_register: u16,
    /// The enable bit in it.
    enable_bit: u8,
}

/// The usual place.
///
/// LHM `IT87XX.cs:640-641` (last entries) and `:264`.
const SIXTH_FAN: SixthFan = SixthFan {
    low: 0x4C,
    high: 0x4D,
    enable_register: FAN_ENABLE_REGISTER,
    enable_bit: 2,
};

/// The IT8625E: its sixth counter elsewhere, enabled as usual.
///
/// LHM `IT87XX.cs:108` (`_hasAlt6thFanReg`) and `:642-643`
/// (`FAN_TACHOMETER_REG_ALT`, `FAN_TACHOMETER_EXT_REG_ALT`).
const SIXTH_FAN_ALTERNATE: SixthFan = SixthFan {
    low: 0x93,
    high: 0x94,
    ..SIXTH_FAN
};

/// The IT8665E: the same counter as the IT8625E, and its enable bit is bit 3
/// of `0x0B` instead.
///
/// LHM `IT87XX.cs:257-261` and `:627` (`FAN_TACHOMETER_16BIT_REGISTER_ALT`).
const SIXTH_FAN_IT8665E: SixthFan = SixthFan {
    enable_register: 0x0B,
    enable_bit: 3,
    ..SIXTH_FAN_ALTERNATE
};

/// Registers holding the mode of each fan output.
///
/// LHM `IT87XX.cs:81` (default variant). Bit 7 set means the board is
/// regulating.
const PWM_MODE_REGISTERS: [u16; 6] = [0x15, 0x16, 0x17, 0x7F, 0xA7, 0xAF];

/// The same for the IT8665E and IT8625E, which keep outputs four to six
/// elsewhere.
///
/// LHM `IT87XX.cs:79`.
const PWM_MODE_REGISTERS_ALTERNATE: [u16; 6] = [0x15, 0x16, 0x17, 0x1E, 0x1F, 0x92];

/// Register whose bits 0 to 2 switch outputs one to three between on/off and
/// PWM operation.
///
/// LHM `IT87XX.cs:648` (`FAN_MAIN_CTRL_REG`). LHM sets the bit when it takes
/// an output over (`IT87XX.cs:319-320`) and saves it first
/// (`IT87XX.cs:582-583`), so it belongs to what a takeover would have to put
/// back.
const FAN_MAIN_CONTROL: u16 = 0x13;

/// How many outputs have a bit in [`FAN_MAIN_CONTROL`].
const OUTPUTS_WITH_ENABLE: usize = 3;

/// Registers holding the duty of each fan output, on chips that have them.
///
/// LHM `IT87XX.cs:639` (`FAN_PWM_CTRL_EXT_REG`).
const PWM_DUTY_REGISTERS: [u16; 6] = [0x63, 0x6B, 0x73, 0x7B, 0xA3, 0xAB];

/// Bit of a mode register that says the board is regulating this output.
///
/// LHM `IT87XX.cs:457`. While it is set the duty is not readable.
const PWM_BOARD_CONTROLLED: u8 = 0x80;

/// Smallest fan counter value that still yields a plausible speed.
///
/// LHM `IT87XX.cs:493`.
const FAN_COUNT_MINIMUM: u32 = 0x3F;

/// Counter value that means no pulses arrived.
const FAN_COUNT_STOPPED: u32 = 0xFFFF;

/// Numerator of the pulse counter to speed conversion.
///
/// LHM `IT87XX.cs:494`. The counter of these chips ticks twice per revolution,
/// hence the extra factor of two in the divisor.
const FAN_COUNT_NUMERATOR: f32 = 1_350_000.0;

/// Highest temperature these chips express.
///
/// LHM `IT87XX.cs:469` rejects anything outside `0 < value < 127`.
const TEMPERATURE_CEILING: f32 = 126.0;

/// What one chip of this family offers, and how its voltages scale.
#[derive(Debug, Clone, Copy)]
struct Layout {
    /// Raw identifier, registers `0x20` and `0x21` read as one word.
    id: u16,
    /// Human readable designation.
    name: &'static str,
    /// Volts per count of a voltage register.
    volts_per_count: f32,
    /// How many voltage registers this chip populates.
    voltages: usize,
    /// How many temperature registers.
    temperatures: usize,
    /// How many fan headers.
    fans: usize,
    /// Where the sixth fan counter is, on a chip that has one.
    sixth_fan: SixthFan,
    /// How many fan outputs - its own number, not the fan count: several
    /// chips count more headers than they drive.
    outputs: usize,
    /// Where the mode of each output lives.
    pwm: &'static [u16; 6],
    /// Whether the chip has the separate duty registers.
    ///
    /// LHM `IT87XX.cs:90-104` (`_hasExtReg`). Without them the duty lives in
    /// the lower seven bits of the mode register and has a coarser scale.
    extended_duty: bool,
    /// Whether [`SHARED_INPUT_SELECT`] says what `0x2C` to `0x2E` are. Then
    /// `voltages` and `temperatures` count only the fixed inputs, and the
    /// chip adds up to three of either.
    ///
    /// The IT8620E, IT8628E and IT8689E, and only those: the register's
    /// meaning is known for these and no others.
    configurable: bool,
}

/// The chips of this family whose layout is known.
///
/// Counts and gains from LHM `IT87XX.cs:105-235`.
///
/// The number of outputs is LHM's `Controls` count for the chip. Where this
/// table needs more than that count:
///
/// - **IT8620E:** five, as LHM says, and no register beyond them is read as
///   an output.
/// - **IT8771E, duty register:** LHM leaves the chip out of `_hasExtReg`
///   (`IT87XX.cs:90-104`) and reads the duty from the low bits of the mode
///   register; on this chip those bits are a temperature map instead. Read
///   LHM's way they would report a channel number as a duty. The separate
///   duty registers are read here until a dump decides.
/// - **IT8665E, IT8625E:** their alternate output registers rest on LHM's
///   code alone, with no dump to confirm them.
///
/// The voltage and temperature counts are LHM's, with one correction. Registers `0x2C` to `0x2E` serve as temperatures four to six
/// **or** as voltages ten to twelve: a configuration register says which
/// ([`SHARED_INPUT_SELECT`], `0x77`), and `0x2F` is never a temperature - it
/// is voltage nine, AVCC3, on the chips that have it. LHM does neither and in
/// two places reads one register as both. No count here does that:
///
/// - **IT8628E:** ten voltages in LHM (`IT87XX.cs:126`); the chip has no
///   AVCC3. Nine here.
/// - **IT8665E:** nine voltages, as LHM says (`IT87XX.cs:147`); the table
///   said ten.
/// - **IT8688E:** LHM's eleventh voltage is `0x2C` (`IT87XX.cs:162`), which it
///   also reads as the fourth of six temperatures. Ten here.
/// - **IT8686E:** LHM's seventh temperature is `0x2F` (`IT87XX.cs:156`),
///   which it also reads as the tenth voltage. Six here; the table said five.
///
/// On the IT8620E, IT8628E and IT8689E - the chips the register is known
/// for - the configuration register decides, and the counts below are the
/// fixed inputs only ([`Layout::configurable`]). The IT8620E gains
/// temperatures that way which LHM does not list: the chip says it has them.
/// Everywhere else temperatures four to six are read as temperatures without
/// asking, as LHM does - nothing gives the register a meaning for those
/// chips.
///
/// The fan count is LHM's `Fans` count, except:
///
/// - **IT8620E:** five, as LHM says.
/// - **IT8771E, IT8772E:** LHM five, but as its default for chips it does not
///   list (`IT87XX.cs:218-221`), not as a count of these. Three here.
/// - **IT8686E, IT8688E:** six, as LHM says (`IT87XX.cs:157`, `:164`).
///   Earlier versions of this table said five.
const LAYOUTS: &[Layout] = &[
    layout(0x8613, "ITE IT8613E", 0.012, 10, 4, 5, 4, true),
    configurable(layout(0x8620, "ITE IT8620E", 0.012, 9, 3, 5, 5, true)),
    alternate(layout(0x8625, "ITE IT8625E", 0.011, 7, 3, 6, 6, true)),
    configurable(layout(0x8628, "ITE IT8628E", 0.012, 9, 3, 6, 6, true)),
    layout(0x8631, "ITE IT8631E", 0.012, 9, 2, 2, 2, true),
    layout(0x8638, "ITE IT8638E", 0.012, 9, 2, 2, 2, true),
    layout(0x8655, "ITE IT8655E", 0.0109, 9, 6, 3, 3, true),
    with_sixth_fan(
        alternate(layout(0x8665, "ITE IT8665E", 0.0109, 9, 6, 6, 6, true)),
        SIXTH_FAN_IT8665E,
    ),
    layout(0x8686, "ITE IT8686E", 0.012, 10, 6, 6, 5, true),
    layout(0x8688, "ITE IT8688E", 0.012, 10, 6, 6, 5, true),
    configurable(layout(0x8689, "ITE IT8689E", 0.012, 10, 3, 6, 6, true)),
    layout(0x8695, "ITE IT87952E", 0.011, 9, 3, 3, 3, true),
    layout(0x8696, "ITE IT8696E", 0.012, 10, 6, 6, 6, true),
    layout(0x8728, "ITE IT8728F", 0.012, 9, 3, 5, 3, true),
    layout(0x8733, "ITE IT8792E", 0.011, 9, 3, 3, 3, true),
    layout(0x8771, "ITE IT8771E", 0.012, 9, 3, 3, 3, true),
    layout(0x8772, "ITE IT8772E", 0.012, 9, 3, 3, 3, true),
];

/// Shorthand for the table above.
#[expect(
    clippy::too_many_arguments,
    reason = "one row of a table: named fields would make it several times as long and no clearer"
)]
const fn layout(
    id: u16,
    name: &'static str,
    volts_per_count: f32,
    voltages: usize,
    temperatures: usize,
    fans: usize,
    outputs: usize,
    extended_duty: bool,
) -> Layout {
    Layout {
        id,
        name,
        volts_per_count,
        voltages,
        temperatures,
        fans,
        sixth_fan: SIXTH_FAN,
        outputs,
        pwm: &PWM_MODE_REGISTERS,
        extended_duty,
        configurable: false,
    }
}

/// The same layout, on a chip that lets the board choose what `0x2C` to
/// `0x2E` are.
const fn configurable(layout: Layout) -> Layout {
    Layout {
        configurable: true,
        ..layout
    }
}

/// The same layout, with the later outputs and the sixth fan counter where the
/// IT8665E and IT8625E keep them.
const fn alternate(layout: Layout) -> Layout {
    Layout {
        pwm: &PWM_MODE_REGISTERS_ALTERNATE,
        sixth_fan: SIXTH_FAN_ALTERNATE,
        ..layout
    }
}

/// The same layout, with its sixth fan counter enabled elsewhere.
const fn with_sixth_fan(layout: Layout, sixth_fan: SixthFan) -> Layout {
    Layout {
        sixth_fan,
        ..layout
    }
}

/// Where the chip names its maker: `0x90`, or `0x7F` on some parts.
///
/// LHM `IT87XX.cs:633` (`VENDOR_ID_REGISTER`), which refuses a chip whose
/// answer is not one of the accepted bytes.
const VENDOR_ID_REGISTER: u16 = 0x58;

/// The configuration register, whose top bit is clear on a chip that is
/// there.
const CONFIG_REGISTER: u16 = 0x00;

/// Names of the temperature inputs, in register order.
///
/// These chips route their inputs fixedly, so a slot is what it is - no source
/// registers, no remapping. That is the whole difference to Nuvoton.
const TEMPERATURE_NAMES: [&str; 6] = ["TMPIN0", "TMPIN1", "TMPIN2", "TMPIN3", "TMPIN4", "TMPIN5"];

/// Whether this crate can turn the registers of a chip into readings.
pub fn supports(chip_id: u16) -> bool {
    LAYOUTS.iter().any(|layout| layout.id == chip_id)
}

/// Asks the chip whether it agrees with this register map (ADR-0043).
///
/// # What decides
///
/// The chip's identity (`identity_note`): the vendor register and bit 7 of
/// the configuration register have one right answer each. Where they agree
/// the verdict is `Agrees`, where they do not `Contradicts`, and where they
/// did not answer `Impossible` - not being able to ask is not a wrong answer.
///
/// Two other candidates were examined and decide nothing, because every byte
/// they can hold means something:
///
/// - **`0x77`, which says what the three shared registers are.** Two bits per
///   register, and all four patterns are meaningful - nothing, a voltage, a
///   temperature, a temperature.
/// - **The output mode registers.** Only the top bit carries meaning; the
///   rest is a duty.
///
/// The supporting check of the rails still runs and is still reported: it says
/// something to a reader of the hardware report even though it decides nothing
/// (ADR-0043).
pub fn self_check(registers: &dyn RegisterAccess, sensors: &Sensors) -> SelfCheck {
    let identity = identity_note(registers);
    let Some(passed) = identity.1 else {
        return SelfCheck {
            verdict: Verdict::Impossible,
            notes: vec![identity.0, rails_note(&sensors.voltages)],
        };
    };
    SelfCheck {
        verdict: if passed {
            Verdict::Agrees
        } else {
            Verdict::Contradicts
        },
        notes: vec![identity.0, rails_note(&sensors.voltages)],
    }
}

/// The chip names its maker, and the template refuses it otherwise.
///
/// # This corrects something this file used to assert
///
/// It said there was no decisive register in this family, that two
/// candidates had been examined and neither was an enumeration. That was
/// wrong, and the register was not a candidate anyone had examined - it is
/// the one the whole chip is gated on: `IT87XX.cs:55-70` reads it
/// (`VENDOR_ID_REGISTER = 0x58`, `:633`) and accepts only
/// `ITE_VENDOR_IDS = { 0x90, 0x7F }` (`:630`). Beside it, bit 7 of the
/// configuration register (`0x00`) is clear on a chip that is there.
///
/// One byte with one right answer, in a register the dump range already
/// covers (`hwm.rs`, the ITE rows reach `0xAF`). That is what the Nuvoton
/// family has in its vendor word, and this family was written off as not
/// having.
///
/// **What it means for ADR-0043:** the seventeen ITE maps can reach
/// `SelfChecked` without anybody owning the hardware, which is exactly what
/// this check was for and what the ADR once recorded as out of reach for this
/// family; the correction is this comment and the code beside it.
///
/// The second half of the tuple is `None` where the registers did not
/// answer - not being able to ask is not the same as a wrong answer.
fn identity_note(registers: &dyn RegisterAccess) -> (CheckNote, Option<bool>) {
    let (Some(vendor), Some(config)) = (
        registers.byte(VENDOR_ID_REGISTER),
        registers.byte(CONFIG_REGISTER),
    ) else {
        return (
            CheckNote::failed(
                "identity",
                "the identity registers did not answer, so nothing was checked",
            ),
            None,
        );
    };

    // Both values LibreHardwareMonitor accepts: a chip answering the second
    // is still a chip that named a maker rather than a bus.
    let named = matches!(vendor, 0x90 | 0x7F);
    // Bit 7 of the configuration register is clear on a chip that is there.
    let configured = config & 0x80 == 0;
    let saw = format!("vendor 0x{vendor:02X} (expected 0x90 or 0x7F), config 0x{config:02X}");
    (
        if named && configured {
            CheckNote::passed("identity", saw)
        } else {
            CheckNote::failed("identity", saw)
        },
        Some(named && configured),
    )
}

/// How many voltages sit within what a chip pin carries.
///
/// Supporting only. At the pin, before any divider the board puts in front -
/// so this catches a map that reads something else entirely as a voltage, not
/// a board with unusual dividers.
fn rails_note(voltages: &[Voltage]) -> CheckNote {
    /// The widest a reading at the pin can plausibly be.
    const PLAUSIBLE: std::ops::RangeInclusive<f32> = 0.0..=3.0;

    let outside = voltages
        .iter()
        .filter(|voltage| !PLAUSIBLE.contains(&voltage.volts))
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

/// Reads every sensor of a supported chip.
///
/// Returns `None` for a chip whose layout is not in the table - a map that
/// nearly fits produces readings that look right and are not.
pub fn read(chip_id: u16, registers: &dyn RegisterAccess) -> Option<Sensors> {
    let layout = LAYOUTS.iter().find(|layout| layout.id == chip_id)?;
    let shared = shared_inputs(registers, layout);
    Some(Sensors {
        voltages: read_voltages(registers, layout, shared),
        temperatures: read_temperatures(registers, layout, shared),
        fans: read_fans(registers, layout),
        controls: read_controls(registers, layout),
    })
}

/// Human readable designation of a chip this module covers.
pub fn name(chip_id: u16) -> Option<&'static str> {
    LAYOUTS
        .iter()
        .find(|layout| layout.id == chip_id)
        .map(|layout| layout.name)
}

/// Reads the voltage registers: the chip's fixed ones, and those of the
/// shared registers the chip says are voltages.
///
/// LHM `IT87XX.cs:451-462`: a register reading zero counts as absent rather
/// than as zero volts.
fn read_voltages(
    registers: &dyn RegisterAccess,
    layout: &Layout,
    shared: [SharedInput; 3],
) -> Vec<Voltage> {
    let voltage = |index: usize| {
        let count = registers.byte(*VOLTAGE_REGISTERS.get(index)?)?;
        (count != 0).then(|| Voltage {
            index,
            volts: layout.volts_per_count * f32::from(count),
            // The ITE chips' names for their inputs are not ported yet.
            name: None,
        })
    };
    voltage_indices(layout, shared)
        .filter_map(voltage)
        .collect()
}

/// Which voltages a chip reads: its fixed ones, then those of the shared
/// registers it says are voltages.
fn voltage_indices(layout: &Layout, shared: [SharedInput; 3]) -> impl Iterator<Item = usize> {
    let fixed = 0..layout.voltages.min(VOLTAGE_REGISTERS.len());
    let chosen = shared
        .into_iter()
        .enumerate()
        .filter(|(_, input)| *input == SharedInput::Voltage)
        .map(|(position, _)| SHARED_VOLTAGE_FIRST + position);
    fixed.chain(chosen)
}

/// Reads the temperature registers: the chip's fixed ones, and those of the
/// shared registers the chip says are temperatures.
///
/// LHM `IT87XX.cs:464-475`.
fn read_temperatures(
    registers: &dyn RegisterAccess,
    layout: &Layout,
    shared: [SharedInput; 3],
) -> Vec<Temperature> {
    temperature_indices(layout, shared)
        .map(|(index, name)| Temperature {
            index,
            name,
            origin: Origin::Input,
            celsius: registers
                .byte(temperature_register(index))
                .and_then(celsius),
        })
        .collect()
}

/// Which temperatures a chip reads: its fixed ones, then those of the shared
/// registers it says are temperatures - each with its name, and only those
/// there is a name for.
fn temperature_indices(
    layout: &Layout,
    shared: [SharedInput; 3],
) -> impl Iterator<Item = (usize, &'static str)> {
    let fixed = 0..layout.temperatures.min(TEMPERATURE_NAMES.len());
    let chosen = shared
        .into_iter()
        .enumerate()
        .filter(|(_, input)| *input == SharedInput::Temperature)
        .map(|(position, _)| SHARED_TEMPERATURE_FIRST + position);
    fixed
        .chain(chosen)
        .filter_map(|index| Some((index, *TEMPERATURE_NAMES.get(index)?)))
}

/// Where a temperature is read from.
fn temperature_register(index: usize) -> u16 {
    TEMPERATURE_BASE + u16::try_from(index).unwrap_or(0)
}

/// A temperature register's byte as degrees, if it is one.
///
/// LHM `IT87XX.cs:470`: anything outside `0 < value < 127` is no reading.
fn celsius(raw: u8) -> Option<f32> {
    #[expect(
        clippy::cast_possible_wrap,
        reason = "the chip encodes temperatures as a signed byte"
    )]
    let value = f32::from(raw as i8);
    (value > 0.0 && value <= TEMPERATURE_CEILING).then_some(value)
}

/// Reads the 16 bit fan counters.
///
/// LHM `IT87XX.cs:478-497`.
fn read_fans(registers: &dyn RegisterAccess, layout: &Layout) -> Vec<Fan> {
    (0..layout.fans.min(FAN_COUNT_LOW.len() + 1))
        .map(|index| {
            // Counters four to six can be switched off entirely, and a switched
            // off counter reads as noise (LHM `IT87XX.cs:249-265`). Bits 4 to
            // 6 of 0x13 enable the first three; LHM does not ask them, and
            // neither does this - until a dump shows what a switched off one
            // of them reads.
            let switched_off = fan_enable(layout, index).is_some_and(|(register, bit)| {
                registers
                    .byte(register)
                    .is_some_and(|bits| bits & (1 << bit) == 0)
            });
            if switched_off {
                return Fan::speed_only(index, None);
            }
            let (low, high) = fan_counter(layout, index);

            let rpm = (|| {
                let low = registers.byte(low)?;
                let high = registers.byte(high)?;
                let count = u32::from(low) | (u32::from(high) << 8);
                if count >= FAN_COUNT_STOPPED {
                    return Some(0);
                }
                if count <= FAN_COUNT_MINIMUM {
                    return None;
                }
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    clippy::cast_precision_loss,
                    reason = "the counter is 16 bits and the quotient at most 10714, both exact in f32"
                )]
                Some((FAN_COUNT_NUMERATOR / (count * 2) as f32) as u32)
            })();

            Fan::speed_only(index, rpm)
        })
        .collect()
}

/// Reads what each fan output is driving, and under whose control.
///
/// LHM `IT87XX.cs:450-478`. The mode bit decides everything: while the board
/// regulates, the chip does not expose the duty at all.
fn read_controls(registers: &dyn RegisterAccess, layout: &Layout) -> Vec<Control> {
    // Each output's mode register beside its duty register, as many as the
    // layout has outputs.
    layout
        .pwm
        .iter()
        .zip(PWM_DUTY_REGISTERS)
        .take(layout.outputs)
        .enumerate()
        .map(|(index, (&mode, duty))| {
            let mode_register = registers.byte(mode);
            let board_controlled =
                mode_register.is_some_and(|value| value & PWM_BOARD_CONTROLLED != 0);

            let duty_percent = if board_controlled {
                // Not a missing read: the chip genuinely does not report it in
                // this state. Guessing would be worse than saying nothing.
                None
            } else if layout.extended_duty {
                registers
                    .byte(duty)
                    .map(|value| f32::from(value) * 100.0 / 255.0)
            } else {
                // Without the separate duty register the value lives in the
                // lower seven bits of the mode register, on a coarser scale.
                mode_register.map(|value| f32::from(value & 0x7F) * 100.0 / 127.0)
            };

            Control {
                index,
                duty_percent,
                mode: decode_mode(mode_register),
                // These chips have a DC/PWM bit too, but it lives in registers
                // this module does not read yet. Claiming PWM would be a guess,
                // so the field stays false and says nothing either way.
                dc_output: false,
            }
        })
        .collect()
}

/// The register and bit that say whether a fan counter runs - for the three
/// that can be switched off.
fn fan_enable(layout: &Layout, index: usize) -> Option<(u16, u8)> {
    match index {
        3 => Some((FAN_ENABLE_REGISTER, 4)),
        4 => Some((FAN_ENABLE_REGISTER, 5)),
        5 => Some((
            layout.sixth_fan.enable_register,
            layout.sixth_fan.enable_bit,
        )),
        _ => None,
    }
}

/// Low and high byte of a fan counter.
fn fan_counter(layout: &Layout, index: usize) -> (u16, u16) {
    match (FAN_COUNT_LOW.get(index), FAN_COUNT_HIGH.get(index)) {
        (Some(&low), Some(&high)) => (low, high),
        _ => (layout.sixth_fan.low, layout.sixth_fan.high),
    }
}

/// Where every reading of a supported chip comes from, and the settings that
/// decide what is read, for the hardware report.
///
/// Built from the same choices as [`read`] - which registers, which bits - and
/// from its readings, so the map and the values above it in the report
/// cannot disagree. A person with the board in front of them can hold every
/// line against the BIOS: that is what confirms a map ported
/// from the tables (ADR-0014).
pub fn register_map(chip_id: u16, registers: &dyn RegisterAccess) -> Option<Vec<MapLine>> {
    let layout = LAYOUTS.iter().find(|layout| layout.id == chip_id)?;
    let sensors = read(chip_id, registers)?;
    let shared = shared_inputs(registers, layout);
    let byte = |address| RegisterByte {
        address,
        value: registers.byte(address),
    };
    let line = |what: String, registers: Vec<RegisterByte>, meaning: String| MapLine {
        what,
        registers,
        meaning,
    };
    let mut lines = setting_lines(layout, registers, shared);

    // Then every reading, where it comes from.
    for index in voltage_indices(layout, shared) {
        let Some(&register) = VOLTAGE_REGISTERS.get(index) else {
            continue;
        };
        let reading = sensors
            .voltages
            .iter()
            .find(|voltage| voltage.index == index);
        lines.push(line(
            format!("V{index}"),
            vec![byte(register)],
            match (registers.byte(register), reading) {
                (None, _) => "no answer".to_owned(),
                (Some(_), Some(voltage)) => format!(
                    "{:.3} V{}",
                    voltage.volts,
                    by_0x77(layout, index >= SHARED_VOLTAGE_FIRST)
                ),
                (Some(_), None) => "zero - reported as absent".to_owned(),
            },
        ));
    }
    for (index, name) in temperature_indices(layout, shared) {
        let register = temperature_register(index);
        lines.push(line(
            format!("T{index} {name}"),
            vec![byte(register)],
            match registers.byte(register) {
                None => "no answer".to_owned(),
                Some(raw) => celsius(raw).map_or_else(
                    || "outside 1 to 126 C - no reading".to_owned(),
                    |value| {
                        format!(
                            "{value:.0} C{}",
                            by_0x77(layout, index >= SHARED_TEMPERATURE_FIRST)
                        )
                    },
                ),
            },
        ));
    }
    for fan in &sensors.fans {
        let (low, high) = fan_counter(layout, fan.index);
        let switched_off = fan_enable(layout, fan.index).is_some_and(|(register, bit)| {
            registers
                .byte(register)
                .is_some_and(|bits| bits & (1 << bit) == 0)
        });
        lines.push(line(
            format!("F{}", fan.index),
            vec![byte(low), byte(high)],
            match fan.rpm {
                _ if switched_off => "switched off - not read".to_owned(),
                _ if registers.byte(low).is_none() || registers.byte(high).is_none() => {
                    "no answer".to_owned()
                }
                Some(0) => "no pulses".to_owned(),
                Some(rpm) => format!("{rpm} rpm"),
                None => "no plausible count".to_owned(),
            },
        ));
    }
    Some(lines)
}

/// The lines of a register map for what decides what is read: the
/// shared-input register, the main control register and the fan enable bits.
fn setting_lines(
    layout: &Layout,
    registers: &dyn RegisterAccess,
    shared: [SharedInput; 3],
) -> Vec<MapLine> {
    let byte = |address| RegisterByte {
        address,
        value: registers.byte(address),
    };
    let line = |what: String, registers: Vec<RegisterByte>, meaning: String| MapLine {
        what,
        registers,
        meaning,
    };
    let mut lines = Vec::new();

    // First what decides what is read.
    lines.push(line(
        "shared".to_owned(),
        vec![byte(SHARED_INPUT_SELECT)],
        shared_meaning(layout, registers.byte(SHARED_INPUT_SELECT), shared),
    ));
    let main = registers.byte(FAN_MAIN_CONTROL);
    lines.push(line(
        "main ctrl".to_owned(),
        vec![byte(FAN_MAIN_CONTROL)],
        main.map_or_else(
            || "no answer".to_owned(),
            |bits| {
                format!(
                    "PWM operation of outputs 0-2: {}; bits 4-6: {} (fan enable, not asked here)",
                    bit_list(bits, 0),
                    bit_list(bits, 4)
                )
            },
        ),
    ));
    for index in 0..layout.fans.min(FAN_COUNT_LOW.len() + 1) {
        if let Some((register, bit)) = fan_enable(layout, index) {
            lines.push(line(
                format!("F{index} enable"),
                vec![byte(register)],
                registers.byte(register).map_or_else(
                    || "no answer".to_owned(),
                    |bits| {
                        let on = if bits & (1 << bit) != 0 { "on" } else { "off" };
                        format!("bit {bit}: {on}")
                    },
                ),
            ));
        }
    }

    lines
}

/// What the shared-input register says, in words.
fn shared_meaning(layout: &Layout, select: Option<u8>, shared: [SharedInput; 3]) -> String {
    if !layout.configurable {
        return "not asked for this chip - no source gives it a meaning here; 0x2C-0x2E read per the table".to_owned();
    }
    if select.is_none() {
        return "no answer - none of 0x2C-0x2E is reported".to_owned();
    }
    let words: Vec<String> = shared
        .into_iter()
        .enumerate()
        .map(|(position, input)| {
            let register = TEMPERATURE_BASE + 3 + u16::try_from(position).unwrap_or(0);
            let what = match input {
                SharedInput::Temperature => format!("T{}", SHARED_TEMPERATURE_FIRST + position),
                SharedInput::Voltage => format!("V{}", SHARED_VOLTAGE_FIRST + position),
                SharedInput::Unused => "unused".to_owned(),
            };
            format!("0x{register:02X} {what}")
        })
        .collect();
    words.join(", ")
}

/// Marks a reading that is there because the shared-input register says so.
fn by_0x77(layout: &Layout, shared: bool) -> &'static str {
    if layout.configurable && shared {
        " (by 0x77)"
    } else {
        ""
    }
}

/// Three bits of a register from `first` on, as `on`/`off` words.
fn bit_list(bits: u8, first: u8) -> String {
    (first..first + 3)
        .map(|bit| if bits & (1 << bit) != 0 { "on" } else { "off" })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Decodes a mode register: the top bit says whether the board regulates.
fn decode_mode(register: Option<u8>) -> ControlMode {
    match register {
        Some(value) if value & PWM_BOARD_CONTROLLED != 0 => ControlMode::Automatic,
        Some(_) => ControlMode::Manual,
        None => ControlMode::Unknown(0),
    }
}

/// How one output of a supported chip is taken over and given back
/// (ADR-0173): the registers `read_outputs` shows, written as the template
/// writes them.
///
/// - **Saved:** the mode register, the duty register where the chip has one,
///   and the main control register for the first three outputs (LHM
///   `IT87XX.cs:576-590`, `SaveDefaultFanPwmControl`).
/// - **Taken over:** this output's bit of the main control register set first,
///   then bit 7 of its mode register cleared - the board's regulation off, the
///   rest of the register kept - then the duty. LHM `IT87XX.cs:319-334`. On a
///   chip without the duty registers the duty goes into
///   the low seven bits of the mode register, at half the scale
///   (`IT87XX.cs:336`, `value >> 1`).
/// - **Reported:** where it is written; these chips have no separate register.
/// - **Not done:** LHM switches off a second controller on some Gigabyte boards
///   before it writes (`_gigabyteController`). That is a write to another
///   device; where such a controller takes the output back, the check on the
///   first takeover finds a fan that does not follow (ADR-0173).
pub(crate) fn output_map(
    chip_id: u16,
    index: usize,
) -> Option<crate::motherboard::takeover::OutputMap> {
    use crate::motherboard::takeover::{Bits, Field, ITE_STATE_KIND, OutputMap};

    let layout = LAYOUTS.iter().find(|layout| layout.id == chip_id)?;
    if index >= layout.outputs.min(layout.pwm.len()) {
        return None;
    }
    let (Some(&mode), Some(&duty_register)) =
        (layout.pwm.get(index), PWM_DUTY_REGISTERS.get(index))
    else {
        return None;
    };
    let enable = (index < OUTPUTS_WITH_ENABLE).then(|| {
        let bit = 1u8 << index;
        Bits {
            register: FAN_MAIN_CONTROL,
            mask: bit,
            value: bit,
        }
    });
    let duty = if layout.extended_duty {
        Field::byte(duty_register)
    } else {
        Field {
            register: mode,
            mask: 0x7F,
            shift: 1,
        }
    };
    let mut saved = vec![mode];
    if layout.extended_duty {
        saved.push(duty_register);
    }
    saved.extend(enable.map(|bits| bits.register));
    Some(OutputMap {
        kind: ITE_STATE_KIND,
        saved,
        mode,
        mode_bits: Bits {
            register: mode,
            mask: PWM_BOARD_CONTROLLED,
            value: 0,
        },
        mode_own: 0xFF,
        before: enable.into_iter().collect(),
        after: Vec::new(),
        envelope: None,
        duty,
        reported: duty,
    })
}

/// Reads the raw bytes of every fan output of a supported chip.
///
/// The registers taking an output over touches: the
/// mode register, the duty register where the chip has one, and for the first
/// three outputs the main control register (`FAN_MAIN_CONTROL`). LHM saves
/// exactly these (`IT87XX.cs:576-590`). There is no separate report register:
/// in manual mode the duty reads back from where it is written. Reads only.
///
/// `None` for a chip whose layout is not in the table.
pub fn read_outputs(chip_id: u16, registers: &dyn RegisterAccess) -> Option<Vec<OutputRegisters>> {
    let layout = LAYOUTS.iter().find(|layout| layout.id == chip_id)?;
    let byte = |address| RegisterByte {
        address,
        value: registers.byte(address),
    };
    Some(
        layout
            .pwm
            .iter()
            .zip(PWM_DUTY_REGISTERS)
            .take(layout.outputs)
            .enumerate()
            .map(|(index, (&mode, duty))| {
                let mode = byte(mode);
                let mut shown = vec![(Role::Mode, mode)];
                if layout.extended_duty {
                    shown.push((Role::Setpoint, byte(duty)));
                }
                if index < OUTPUTS_WITH_ENABLE {
                    shown.push((Role::Enable, byte(FAN_MAIN_CONTROL)));
                }
                OutputRegisters {
                    index,
                    decoded: decode_mode(mode.value),
                    registers: shown,
                }
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Registers set by hand, which prove the decoding and not the addresses
    /// - or, in the one test that reads `IT8688E`, a real chip's.
    struct FakeRegisters(HashMap<u16, u8>);

    impl RegisterAccess for FakeRegisters {
        fn byte(&self, address: u16) -> Option<u8> {
            self.0.get(&address).copied()
        }
    }

    fn registers(pairs: &[(u16, u8)]) -> FakeRegisters {
        FakeRegisters(pairs.iter().copied().collect())
    }

    /// The registers of an IT8688E, recorded on a Gigabyte B550I AORUS PRO AX
    /// on 2026-10-21, with what this crate made of them there.
    const IT8688E: &str = include_str!(
        "../../../../docs/03-hardware/register-dumps/it8688e-b550i-aorus-pro-ax-2026-10-21.txt"
    );

    /// The rows of a report's register block, in the shared hex layout.
    fn recorded(report: &str) -> FakeRegisters {
        let mut bytes = HashMap::new();
        for line in report.lines() {
            let Some((address, rest)) = line
                .strip_prefix(' ')
                .and_then(|line| line.split_once("  "))
            else {
                continue;
            };
            let values: Vec<u8> = rest
                .split_whitespace()
                .filter_map(|byte| u8::from_str_radix(byte, 16).ok())
                .collect();
            let (4, 16, Ok(address)) = (
                address.len(),
                values.len(),
                u16::from_str_radix(address, 16),
            ) else {
                continue;
            };
            for (offset, value) in (0u16..).zip(values) {
                bytes.insert(address + offset, value);
            }
        }
        FakeRegisters(bytes)
    }

    /// The registers of a real IT8688E read as the report recorded on the
    /// same machine read them.
    ///
    /// What this holds: the map against the registers of a chip that exists,
    /// so that a change to an address or a scale shows. What it does not: a
    /// second source - the readings in the file are this crate's own. That
    /// they are a machine's is all the file says for them: ten voltages a
    /// pin carries, six temperatures of a running board, two fans turning.
    #[test]
    fn the_it8688e_reads_what_its_recorded_registers_hold() {
        let chip = recorded(IT8688E);
        assert_eq!(chip.0.len(), 0xB0, "eleven rows of sixteen");
        let sensors = read(0x8688, &chip).expect("chip");

        let volts = [
            0.324, 2.004, 2.028, 1.980, 1.104, 0.912, 1.380, 1.644, 1.488, 1.536,
        ];
        assert_eq!(sensors.voltages.len(), volts.len());
        for (voltage, expected) in sensors.voltages.iter().zip(volts) {
            assert!(
                (voltage.volts - expected).abs() < 0.0006,
                "V{}: {} against {expected}",
                voltage.index,
                voltage.volts
            );
        }

        let celsius: Vec<Option<f32>> = sensors
            .temperatures
            .iter()
            .map(|temperature| temperature.celsius)
            .collect();
        assert_eq!(
            celsius,
            [44.0, 41.0, 44.0, 20.0, 38.0, 43.0].map(Some).to_vec()
        );

        // Two fans turning, an empty header, and three counters the chip has
        // switched off.
        let speeds: Vec<Option<u32>> = sensors.fans.iter().map(|fan| fan.rpm).collect();
        assert_eq!(
            speeds,
            [Some(875), Some(972), Some(0), None, None, None].to_vec()
        );

        // Every output with the board, which shows no duty then.
        assert_eq!(sensors.controls.len(), 5);
        for control in &sensors.controls {
            assert!(control.mode.is_board_automatic(), "P{}", control.index);
            assert_eq!(control.duty_percent, None, "P{}", control.index);
        }

        // And the chip names its maker: vendor 0x90, configuration 0x19.
        assert_eq!(self_check(&chip, &sensors).verdict, Verdict::Agrees);
    }

    /// A chip drives its own number of outputs, not one per fan header.
    #[test]
    fn each_chip_has_its_own_number_of_outputs() {
        let outputs = |id| read(id, &registers(&[])).map(|sensors| sensors.controls.len());
        // Five fan headers, three outputs: LHM's default.
        assert_eq!(outputs(0x8728), Some(3), "IT8728F");
        assert_eq!(outputs(0x8771), Some(3), "IT8771E");
        assert_eq!(outputs(0x8772), Some(3), "IT8772E");
        assert_eq!(outputs(0x8733), Some(3), "IT8792E");
        assert_eq!(outputs(0x8628), Some(6), "IT8628E");
        assert_eq!(outputs(0x8689), Some(6), "IT8689E");
        // LHM's count.
        assert_eq!(outputs(0x8613), Some(4), "IT8613E");
        // LHM's five.
        assert_eq!(outputs(0x8620), Some(5), "IT8620E");
    }

    /// The IT8665E keeps outputs four to six in other registers than its
    /// siblings; read from the usual ones they would be somebody else's bytes.
    #[test]
    fn the_it8665e_keeps_its_later_outputs_elsewhere() {
        let regs = registers(&[(0x1E, 0x80), (0x7F, 0x00)]);

        let alternate = read(0x8665, &regs).expect("IT8665E");
        assert_eq!(alternate.controls[3].mode, ControlMode::Automatic);
        let usual = read(0x8628, &regs).expect("IT8628E");
        assert_eq!(usual.controls[3].mode, ControlMode::Manual);

        let outputs = read_outputs(0x8665, &regs).expect("IT8665E");
        assert_eq!(
            outputs[3].register(Role::Mode).map(|mode| mode.address),
            Some(0x1E)
        );
        assert_eq!(
            outputs[5].register(Role::Mode).map(|mode| mode.address),
            Some(0x92)
        );
    }

    /// What a takeover would have to save: mode, duty, and on the first three
    /// outputs the shared enable register - and no report register, which
    /// these chips do not have.
    #[test]
    fn the_output_registers_are_what_a_takeover_would_save() {
        let regs = registers(&[(0x15, 0x80), (0x63, 0x7F), (0x13, 0x77), (0x7F, 0x00)]);
        let outputs = read_outputs(0x8688, &regs).expect("IT8688E");
        let byte = |address, value| RegisterByte { address, value };

        assert_eq!(outputs.len(), 5);
        assert_eq!(outputs[0].decoded, ControlMode::Automatic);
        assert_eq!(
            outputs[0].registers,
            vec![
                (Role::Mode, byte(0x15, Some(0x80))),
                (Role::Setpoint, byte(0x63, Some(0x7F))),
                (Role::Enable, byte(0x13, Some(0x77))),
            ]
        );
        assert_eq!(
            outputs[0].to_string(),
            "board automatic: mode 0x0015=0x80 setpoint 0x0063=0x7F enable 0x0013=0x77"
        );
        assert_eq!(outputs[3].decoded, ControlMode::Manual);
        assert_eq!(outputs[3].register(Role::Enable), None);
        assert_eq!(outputs[3].register(Role::Reported), None);
        // A register that did not answer is shown as such, not as zero.
        assert_eq!(outputs[4].decoded, ControlMode::Unknown(0));
        assert_eq!(outputs[4].register(Role::Mode), Some(byte(0xA7, None)));
    }

    #[test]
    fn a_chip_outside_the_table_has_no_output_map() {
        assert!(read_outputs(0xC803, &registers(&[])).is_none());
    }

    /// A chip has as many fan headers as its layout gives it (`LAYOUTS`).
    #[test]
    fn each_chip_has_its_own_number_of_fan_headers() {
        let fans = |id| read(id, &registers(&[])).map(|sensors| sensors.fans.len());
        assert_eq!(fans(0x8686), Some(6), "IT8686E");
        assert_eq!(fans(0x8688), Some(6), "IT8688E");
        assert_eq!(fans(0x8771), Some(3), "IT8771E");
        assert_eq!(fans(0x8772), Some(3), "IT8772E");
        assert_eq!(fans(0x8620), Some(5), "IT8620E");
        assert_eq!(fans(0x8728), Some(5), "IT8728F");
        assert_eq!(fans(0x8628), Some(6), "IT8628E");
    }

    /// 1350000 / (2 * 675) = 1000 rpm, in the two bytes of a counter.
    const THOUSAND_RPM: [u8; 2] = [0xA3, 0x02];

    /// The sixth counter of most chips, enabled by bit 2 of 0x0C.
    #[test]
    fn the_sixth_fan_is_read_where_the_chip_keeps_it() {
        let usual = registers(&[
            (0x0C, 1 << 2),
            (0x4C, THOUSAND_RPM[0]),
            (0x4D, THOUSAND_RPM[1]),
        ]);
        assert_eq!(
            read(0x8628, &usual).expect("IT8628E").fans[5].rpm,
            Some(1000)
        );

        // The IT8625E counts in 0x93/0x94 and ignores 0x4C/0x4D.
        let alternate = registers(&[
            (0x0C, 1 << 2),
            (0x93, THOUSAND_RPM[0]),
            (0x94, THOUSAND_RPM[1]),
        ]);
        assert_eq!(
            read(0x8625, &alternate).expect("IT8625E").fans[5].rpm,
            Some(1000)
        );
        assert_eq!(read(0x8625, &usual).expect("IT8625E").fans[5].rpm, None);
    }

    /// The IT8665E counts where the IT8625E does, and says whether it runs in
    /// bit 3 of 0x0B - not in bit 2 of 0x0C, which means nothing for it.
    #[test]
    fn the_it8665e_enables_its_sixth_fan_elsewhere() {
        let counting = |enable: &[(u16, u8)]| {
            let mut pairs = vec![(0x93, THOUSAND_RPM[0]), (0x94, THOUSAND_RPM[1])];
            pairs.extend_from_slice(enable);
            read(0x8665, &registers(&pairs)).expect("IT8665E").fans[5].rpm
        };

        assert_eq!(counting(&[(0x0B, 1 << 3), (0x0C, 0x00)]), Some(1000));
        assert_eq!(counting(&[(0x0B, 0x00), (0x0C, 1 << 2)]), None);
    }

    /// The voltage and temperature counts `LAYOUTS` sets apart from LHM's.
    #[test]
    fn each_chip_has_its_own_voltages_and_temperatures() {
        let counts = |id| {
            let layout = LAYOUTS
                .iter()
                .find(|layout| layout.id == id)
                .expect("in the table");
            (layout.voltages, layout.temperatures)
        };
        // Fixed inputs only: the configuration register adds the rest.
        assert_eq!(counts(0x8628), (9, 3), "IT8628E");
        assert_eq!(counts(0x8665), (9, 6), "IT8665E");
        assert_eq!(counts(0x8688), (10, 6), "IT8688E");
        assert_eq!(counts(0x8686), (10, 6), "IT8686E");
        assert_eq!(counts(0x8689), (10, 3), "IT8689E");
        assert_eq!(counts(0x8620), (9, 3), "IT8620E");
    }

    /// No chip reads one register as a voltage and as a temperature: `0x2C`
    /// to `0x2F` can be either, and a count that takes both takes one of them
    /// wrongly.
    #[test]
    fn no_register_is_read_as_both_a_voltage_and_a_temperature() {
        for layout in LAYOUTS {
            let voltages = &VOLTAGE_REGISTERS[..layout.voltages];
            for index in 0..layout.temperatures {
                let register = TEMPERATURE_BASE + u16::try_from(index).unwrap_or(0);
                assert!(
                    !voltages.contains(&register),
                    "{}: 0x{register:02X} is both",
                    layout.name
                );
            }
        }
    }

    /// Six temperatures on the IT8686E, the sixth from 0x2E - and 0x2F stays
    /// a voltage.
    #[test]
    fn the_it8686e_reads_six_temperatures() {
        let regs = registers(&[(0x2E, 45), (0x2F, 100)]);
        let sensors = read(0x8686, &regs).expect("IT8686E");

        assert_eq!(sensors.temperatures.len(), 6);
        assert_eq!(sensors.temperatures[5].celsius, Some(45.0));
        assert!(sensors.voltages.iter().any(|voltage| voltage.index == 9));
    }

    /// 0x77 says: 0x2C a temperature, 0x2D a voltage, 0x2E nothing - and
    /// each is read as exactly that.
    #[test]
    fn the_configuration_register_decides_what_the_shared_registers_are() {
        let regs = registers(&[(0x77, 0b00_01_10), (0x2C, 40), (0x2D, 100), (0x2E, 50)]);
        let sensors = read(0x8628, &regs).expect("IT8628E");

        let temperatures: Vec<usize> = sensors.temperatures.iter().map(|t| t.index).collect();
        assert_eq!(temperatures, vec![0, 1, 2, 3]);
        assert_eq!(sensors.temperatures[3].celsius, Some(40.0));
        assert_eq!(sensors.temperatures[3].name, "TMPIN3");

        let shared: Vec<usize> = sensors
            .voltages
            .iter()
            .map(|voltage| voltage.index)
            .filter(|&index| index >= SHARED_VOLTAGE_FIRST)
            .collect();
        assert_eq!(shared, vec![11]);
        let eleven = sensors
            .voltages
            .iter()
            .find(|voltage| voltage.index == 11)
            .expect("voltage eleven");
        assert!((eleven.volts - 1.2).abs() < 0.0005);
    }

    /// The IT8620E: three temperatures in LHM, six when the chip says so.
    #[test]
    fn a_chip_that_says_it_has_six_temperatures_gets_six() {
        let regs = registers(&[(0x77, 0b11_10_11)]);
        assert_eq!(read(0x8620, &regs).expect("IT8620E").temperatures.len(), 6);
    }

    /// Without an answer from 0x77 the shared registers are nothing: not
    /// knowing what a register is is no reason to report it as something.
    #[test]
    fn an_unanswered_configuration_register_claims_nothing() {
        let sensors = read(0x8689, &registers(&[(0x2C, 40)])).expect("IT8689E");
        assert_eq!(sensors.temperatures.len(), 3);
        assert!(
            sensors
                .voltages
                .iter()
                .all(|voltage| voltage.index < SHARED_VOLTAGE_FIRST)
        );
    }

    /// A chip 0x77 is not known for does not have it asked:
    /// whatever the register holds, it reads as before.
    #[test]
    fn other_chips_ignore_the_configuration_register() {
        let regs = registers(&[(0x77, 0b01_01_01), (0x2C, 40)]);
        let sensors = read(0x8688, &regs).expect("IT8688E");
        assert_eq!(sensors.temperatures.len(), 6);
        assert_eq!(sensors.temperatures[3].celsius, Some(40.0));
        assert!(
            sensors
                .voltages
                .iter()
                .all(|voltage| voltage.index < SHARED_VOLTAGE_FIRST)
        );
    }

    /// The map says what every reading is and where it comes from - and on a
    /// chip that lets the board choose, which of them the choice produced.
    #[test]
    fn the_register_map_names_every_reading_and_its_register() {
        let regs = registers(&[
            (0x77, 0b00_01_10),
            (0x13, 0b0111_0011),
            (0x0C, 1 << 4),
            (0x20, 100),
            (0x29, 42),
            (0x2C, 40),
            (0x2D, 100),
        ]);
        let map = register_map(0x8628, &regs).expect("IT8628E");
        let text: Vec<String> = map.iter().map(ToString::to_string).collect();
        let find = |what: &str| {
            map.iter()
                .find(|line| line.what == what)
                .map(ToString::to_string)
                .unwrap_or_default()
        };

        assert!(
            find("shared").contains("0x2C T3, 0x2D V11, 0x2E unused"),
            "{text:#?}"
        );
        assert!(
            find("main ctrl").contains("outputs 0-2: on on off"),
            "{text:#?}"
        );
        assert!(find("F3 enable").contains("bit 4: on"), "{text:#?}");
        assert!(find("F4 enable").contains("bit 5: off"), "{text:#?}");
        assert!(
            find("V0").contains("0x0020=0x64") && find("V0").contains("1.200 V"),
            "{text:#?}"
        );
        assert!(find("V11").contains("(by 0x77)"), "{text:#?}");
        assert!(find("T0 TMPIN0").contains("42 C"), "{text:#?}");
        assert!(find("T3 TMPIN3").contains("40 C (by 0x77)"), "{text:#?}");
        assert!(find("F4").contains("switched off"), "{text:#?}");
        assert!(find("F0").contains("no answer"), "{text:#?}");
        // What the chip does not read is not in the map.
        assert!(
            find("T4 TMPIN4").is_empty() && find("V10").is_empty(),
            "{text:#?}"
        );
    }

    /// On a chip 0x77 is not asked for, the map says so rather than decoding
    /// it anyway.
    #[test]
    fn the_register_map_does_not_decode_0x77_where_no_source_does() {
        let map = register_map(0x8688, &registers(&[(0x77, 0x15)])).expect("IT8688E");
        let shared = map
            .iter()
            .find(|line| line.what == "shared")
            .expect("a line");
        assert!(
            shared.meaning.starts_with("not asked for this chip"),
            "{shared}"
        );
        assert!(map.iter().any(|line| line.what == "T5 TMPIN5"));
    }

    #[test]
    fn a_chip_outside_the_table_has_no_register_map() {
        assert!(register_map(0xC803, &registers(&[])).is_none());
    }

    #[test]
    fn only_chips_in_the_table_are_accepted() {
        assert!(supports(0x8688), "IT8688E");
        assert!(supports(0x8628), "IT8628E");
        // A Nuvoton id must never be served from this table.
        assert!(!supports(0xC803), "NCT6791D");
    }

    #[test]
    fn voltages_use_the_gain_of_their_chip() {
        // The IT8688E counts 12 mV per step, the IT8792E 11 mV. Using one gain
        // for the family would be wrong by ten per cent.
        let regs = registers(&[(0x20, 100)]);
        let with_12mv = read(0x8688, &regs).expect("IT8688E");
        let with_11mv = read(0x8733, &regs).expect("IT8792E");

        assert!((with_12mv.voltages[0].volts - 1.2).abs() < 0.0005);
        assert!((with_11mv.voltages[0].volts - 1.1).abs() < 0.0005);
    }

    #[test]
    fn a_voltage_register_reading_zero_is_absent_rather_than_zero_volts() {
        let sensors = read(0x8688, &registers(&[(0x20, 0), (0x21, 100)])).expect("chip");
        assert!(!sensors.voltages.iter().any(|v| v.index == 0));
        assert!(sensors.voltages.iter().any(|v| v.index == 1));
    }

    #[test]
    fn temperatures_are_plain_signed_bytes() {
        let sensors =
            read(0x8688, &registers(&[(0x29, 42), (0x2A, 0), (0x2B, 0xFF)])).expect("chip");
        assert_eq!(sensors.temperatures[0].celsius, Some(42.0));
        // Zero and 0xFF (as -1) are both outside the plausible range.
        assert_eq!(sensors.temperatures[1].celsius, None);
        assert_eq!(sensors.temperatures[2].celsius, None);
        assert_eq!(sensors.temperatures[0].name, "TMPIN0");
    }

    #[test]
    fn a_fan_counter_becomes_a_speed() {
        // 1350000 / (675 * 2) = 1000 rpm.
        let count = 675u32;
        let sensors = read(
            0x8688,
            &registers(&[
                (0x0C, 0xFF),
                (0x0D, u8::try_from(count & 0xFF).expect("low")),
                (0x18, u8::try_from(count >> 8).expect("high")),
            ]),
        )
        .expect("chip");
        assert_eq!(sensors.fans[0].rpm, Some(1000));
    }

    #[test]
    fn a_counter_at_full_scale_means_no_pulses() {
        let sensors = read(
            0x8688,
            &registers(&[(0x0C, 0xFF), (0x0D, 0xFF), (0x18, 0xFF)]),
        )
        .expect("chip");
        assert_eq!(sensors.fans[0].rpm, Some(0));
    }

    #[test]
    fn a_switched_off_counter_reports_nothing_rather_than_noise() {
        // Bit 4 of the enable register covers the fourth counter. With it
        // clear, whatever the counter holds is meaningless.
        let sensors = read(
            0x8688,
            &registers(&[(0x0C, 0x00), (0x80, 0x10), (0x81, 0x00)]),
        )
        .expect("chip");
        assert_eq!(sensors.fans[3].rpm, None);
    }

    #[test]
    fn a_board_controlled_output_reports_no_duty_at_all() {
        // The decisive property of this family: while the firmware regulates,
        // the chip does not expose the duty. Reporting the register contents
        // anyway would put a number on the screen that means nothing.
        let sensors = read(0x8688, &registers(&[(0x15, 0x80), (0x63, 200)])).expect("chip");
        assert_eq!(sensors.controls[0].mode, ControlMode::Automatic);
        assert_eq!(sensors.controls[0].duty_percent, None);
        assert!(sensors.controls[0].mode.is_board_automatic());
    }

    #[test]
    fn a_manual_output_reports_its_duty_from_the_duty_register() {
        let sensors = read(0x8688, &registers(&[(0x15, 0x00), (0x63, 255)])).expect("chip");
        assert_eq!(sensors.controls[0].mode, ControlMode::Manual);
        assert_eq!(sensors.controls[0].duty_percent, Some(100.0));
    }

    #[test]
    fn every_layout_stays_inside_the_register_tables() {
        // A count larger than the table would silently truncate; better to
        // know now than to lose a header on a chip no reference dump covers.
        for layout in LAYOUTS {
            assert!(
                layout.voltages <= VOLTAGE_REGISTERS.len(),
                "{}: voltages",
                layout.name
            );
            assert!(
                layout.temperatures <= TEMPERATURE_NAMES.len(),
                "{}: temperatures",
                layout.name
            );
            assert!(
                layout.fans <= FAN_COUNT_LOW.len() + 1,
                "{}: fans",
                layout.name
            );
            // A chip that lets the board choose counts only its fixed
            // inputs, so the shared registers are free for the choice.
            assert!(
                !layout.configurable
                    || (layout.voltages <= SHARED_VOLTAGE_FIRST
                        && layout.temperatures <= SHARED_TEMPERATURE_FIRST),
                "{}: fixed inputs reach into the shared registers",
                layout.name
            );
            assert!(
                layout.outputs <= layout.pwm.len() && layout.outputs <= PWM_DUTY_REGISTERS.len(),
                "{}: outputs",
                layout.name
            );
        }
    }

    #[test]
    fn the_table_is_free_of_duplicate_ids() {
        for (index, layout) in LAYOUTS.iter().enumerate() {
            assert!(
                !LAYOUTS[index + 1..]
                    .iter()
                    .any(|other| other.id == layout.id),
                "duplicate 0x{:04X}",
                layout.id
            );
        }
    }
}
