// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a hardware monitoring chip reports, independent of which chip it is.
//!
//! Nuvoton and ITE arrive at these numbers through completely different
//! registers ([`crate::motherboard::nct`], [`crate::motherboard::ite`]), but a temperature is a
//! temperature. Keeping the result shape in one place is what lets the service
//! treat both the same way without knowing about either.
//!
//! Nothing here interprets a board: voltages are the values at the chip's pins,
//! and a fan header that reports nothing is reported as reporting nothing.

use crate::motherboard::hwm::RegisterAccess;

/// Whether any implemented register map covers this chip.
///
/// Says nothing about whether the map has been confirmed on hardware - that is
/// what [`crate::motherboard::superio::Verification`] is for (ADR-0014).
pub fn supports(chip_id: u16) -> bool {
    crate::motherboard::nct::has_map(chip_id)
        || crate::motherboard::ite::supports(chip_id)
        || crate::motherboard::winbond::supports(chip_id)
        || crate::motherboard::fintek::supports(chip_id)
        || crate::motherboard::nuvoton_ec::supports(chip_id)
}

/// What a chip's own registers say about the map they are read with
/// (ADR-0043).
///
/// The point is to need nobody: no dump, no second source, no owner of rare
/// hardware. The chip is asked to contradict the map, and mostly it cannot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfCheck {
    /// What the decisive check found.
    pub verdict: Verdict,
    /// One line per check, for the log and the hardware report - including
    /// the ones that only support, which never decide (ADR-0043).
    pub notes: Vec<CheckNote>,
}

/// The outcome of the one check that decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The chip agrees with the map.
    Agrees,
    /// The chip contradicts it, which means the map has slipped.
    Contradicts,
    /// This family offers nothing that could contradict the map.
    ///
    /// Not a pass. A check that cannot fail proves nothing, and saying so
    /// is the difference between an unchecked chip and a checked one.
    Impossible,
}

/// What one check looked at and what it found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckNote {
    /// A language-neutral code the interface translates, such as
    /// `fan-sources`.
    pub key: &'static str,
    /// Whether this one was satisfied.
    pub passed: bool,
    /// What it saw, in the crate's own words - for the report, not for the
    /// interface.
    pub detail: String,
}

impl CheckNote {
    /// A note that passed.
    pub(crate) fn passed(key: &'static str, detail: impl Into<String>) -> Self {
        Self {
            key,
            passed: true,
            detail: detail.into(),
        }
    }

    /// A note that did not.
    pub(crate) fn failed(key: &'static str, detail: impl Into<String>) -> Self {
        Self {
            key,
            passed: false,
            detail: detail.into(),
        }
    }
}

/// Asks the chip whether it agrees with the map it was read with.
///
/// Runs on what was just read rather than on fresh register reads: every
/// cross reference this needs is already in [`Sensors`], and a second pass
/// over the hardware would only add a way for the two to disagree.
///
/// `Impossible` where no map covers the chip, and where the family has
/// nothing decisive to offer.
pub fn self_check(chip_id: u16, registers: &dyn RegisterAccess, sensors: &Sensors) -> SelfCheck {
    if crate::motherboard::nct::has_map(chip_id) {
        return crate::motherboard::nct::self_check_of(chip_id, registers, sensors);
    }
    if crate::motherboard::ite::supports(chip_id) {
        return crate::motherboard::ite::self_check(registers, sensors);
    }
    if crate::motherboard::winbond::supports(chip_id) {
        return crate::motherboard::winbond::self_check(registers, sensors);
    }
    if crate::motherboard::fintek::supports(chip_id) {
        return crate::motherboard::fintek::self_check(registers, sensors);
    }
    if crate::motherboard::nuvoton_ec::supports(chip_id) {
        return crate::motherboard::nuvoton_ec::self_check(registers, sensors);
    }
    SelfCheck {
        verdict: Verdict::Impossible,
        notes: Vec::new(),
    }
}

/// Reads every sensor of a chip, whichever family it belongs to.
///
/// Returns `None` when no map covers the chip. The two families share nothing
/// but this result type: Nuvoton needs a source resolution that ITE does not
/// have, and ITE hides a duty that Nuvoton exposes.
pub fn read(chip_id: u16, registers: &dyn RegisterAccess) -> Option<Sensors> {
    if crate::motherboard::nct::has_map(chip_id) {
        return Some(crate::motherboard::nct::read(chip_id, registers));
    }
    if crate::motherboard::winbond::supports(chip_id) {
        return crate::motherboard::winbond::read(chip_id, registers);
    }
    if crate::motherboard::fintek::supports(chip_id) {
        return crate::motherboard::fintek::read(chip_id, registers);
    }
    if crate::motherboard::nuvoton_ec::supports(chip_id) {
        return crate::motherboard::nuvoton_ec::read(chip_id, registers);
    }
    crate::motherboard::ite::read(chip_id, registers)
}

/// The raw bytes of every fan output of a chip, whichever family it belongs
/// to.
///
/// Returns `None` when no map covers the chip. For the log and the hardware
/// report, not for a decision - [`Control`] is what the service reads its
/// outputs by.
pub fn read_outputs(chip_id: u16, registers: &dyn RegisterAccess) -> Option<Vec<OutputRegisters>> {
    if crate::motherboard::nct::has_map(chip_id) {
        return Some(crate::motherboard::nct::read_outputs(chip_id, registers));
    }
    if crate::motherboard::winbond::supports(chip_id) {
        return crate::motherboard::winbond::read_outputs(chip_id, registers);
    }
    if crate::motherboard::fintek::supports(chip_id) {
        return crate::motherboard::fintek::read_outputs(chip_id, registers);
    }
    if crate::motherboard::nuvoton_ec::supports(chip_id) {
        return crate::motherboard::nuvoton_ec::read_outputs(chip_id, registers);
    }
    crate::motherboard::ite::read_outputs(chip_id, registers)
}

/// Where every reading of a chip comes from, and the settings that decide
/// what is read - for the hardware report.
///
/// `None` for a chip without a sensor map. For a family confirmed on hardware
/// it says where each value came from; for one ported from the tables it is
/// what a report has to confirm (ADR-0014).
pub fn register_map(chip_id: u16, registers: &dyn RegisterAccess) -> Option<Vec<MapLine>> {
    if crate::motherboard::nct::has_map(chip_id) {
        return Some(crate::motherboard::nct::register_map(chip_id, registers));
    }
    if crate::motherboard::winbond::supports(chip_id) {
        return crate::motherboard::winbond::register_map(chip_id, registers);
    }
    if crate::motherboard::fintek::supports(chip_id) {
        return crate::motherboard::fintek::register_map(chip_id, registers);
    }
    if crate::motherboard::nuvoton_ec::supports(chip_id) {
        return crate::motherboard::nuvoton_ec::register_map(chip_id, registers);
    }
    crate::motherboard::ite::register_map(chip_id, registers)
}

/// One line of a register map: a reading or a setting, the registers it comes
/// from with what they held, and what the chip's map makes of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapLine {
    /// What it is, in the report's own shorthand: `V3`, `T4 TMPIN4`, `F5`,
    /// or the name of a setting.
    pub what: String,
    /// The registers it is read from.
    pub registers: Vec<RegisterByte>,
    /// What the map makes of them.
    pub meaning: String,
}

impl std::fmt::Display for MapLine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let registers: Vec<String> = self.registers.iter().map(ToString::to_string).collect();
        // Wide enough for three registers, the most any line has (a Nuvoton
        // fan channel: value, half degree, selection).
        write!(
            f,
            "{:<12} {:<35} {}",
            self.what,
            registers.join(" "),
            self.meaning
        )
    }
}

/// One register and what it held when it was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegisterByte {
    /// Where it is, in the hardware monitor block.
    pub address: u16,
    /// What it held; `None` when the read failed.
    pub value: Option<u8>,
}

impl std::fmt::Display for RegisterByte {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.value {
            Some(value) => write!(f, "0x{:04X}=0x{value:02X}", self.address),
            None => write!(f, "0x{:04X}=--", self.address),
        }
    }
}

/// What one register of a fan output is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Who regulates the output: the board, or whoever writes the duty.
    Mode,
    /// Where a duty is written.
    Setpoint,
    /// Where the output reports the duty it drives - on chips where that is a
    /// register of its own (Nuvoton), and not the one it is written to.
    Reported,
    /// The selection between DC and PWM output.
    DcSelect,
    /// The bit that switches an output between on/off and PWM operation (ITE).
    Enable,
}

impl Role {
    /// Short name for a log line.
    pub fn name(self) -> &'static str {
        match self {
            Self::Mode => "mode",
            Self::Setpoint => "setpoint",
            Self::Reported => "reported",
            Self::DcSelect => "dc",
            Self::Enable => "enable",
        }
    }
}

/// One fan output as raw bytes: the registers taking it over would save and
/// write back (ADR-0014), and - where it has one - the register it reports its
/// duty in.
///
/// Raw because the write path works on bytes, not on their meaning: what a
/// takeover would save is exactly what is shown here. Which registers those
/// are differs by family, hence a list with a role for each rather than fixed
/// fields. The decoded mode rides along so that a person reading a log does
/// not have to decode the mode bits by hand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputRegisters {
    /// Position in the chip's own numbering, starting at zero.
    pub index: usize,
    /// What the mode register says, decoded.
    pub decoded: ControlMode,
    /// Every register of the output with what it is for, in the order a
    /// takeover would save them and then the report.
    pub registers: Vec<(Role, RegisterByte)>,
}

impl OutputRegisters {
    /// The register with a given role, if the output has one.
    pub fn register(&self, role: Role) -> Option<RegisterByte> {
        self.registers
            .iter()
            .find(|(candidate, _)| *candidate == role)
            .map(|(_, register)| *register)
    }
}

impl std::fmt::Display for OutputRegisters {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:", self.decoded.name())?;
        for (role, register) in &self.registers {
            write!(f, " {} {register}", role.name())?;
        }
        Ok(())
    }
}

/// A voltage as the chip measures it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Voltage {
    /// Position in the chip's own numbering, starting at zero.
    pub index: usize,
    /// Volts as the chip measures them: at the pin, with the chip's own
    /// scale applied where it has one - the Nuvoton chips divide their own
    /// supply inputs by two inside (ADR-0159) - and before any
    /// divider the mainboard puts in front.
    pub volts: f32,
    /// What the chip's documentation calls the input, where this crate
    /// knows it: `CPUVC`, `AVSB`, `VBAT`. Not the rail the board connects
    /// to it, which only a per board table could say.
    pub name: Option<&'static str>,
}

/// Where a temperature reading comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// An input the chip names itself. The label needs no inference.
    Input,
    /// The temperature a fan channel is regulating on.
    ///
    /// Carries the fan's number and the source that fan is set to follow. The
    /// source is what the fan *follows*, not a label for this value.
    FanChannel {
        /// Fan number, starting at zero.
        fan: usize,
        /// Source the fan follows, when the chip names a known one.
        follows: Option<&'static str>,
    },
}

/// A temperature reading, together with what it is a reading of.
#[derive(Debug, Clone, PartialEq)]
pub struct Temperature {
    /// Position in this crate's own numbering, starting at zero.
    pub index: usize,
    /// Name of the input, or of the fan channel this belongs to.
    pub name: &'static str,
    /// Where the reading comes from.
    pub origin: Origin,
    /// Degrees Celsius, or `None` when nothing plausible was there.
    pub celsius: Option<f32>,
}

/// A fan speed reading.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fan {
    /// Position in the chip's own numbering, starting at zero.
    pub index: usize,
    /// Revolutions per minute.
    ///
    /// `Some(0)` means no pulses arrived, which covers both a stopped fan and
    /// an empty header - the chip cannot tell those apart and neither can HardwareCockpit.
    /// `None` means the counter was outside the range that yields a plausible
    /// speed, or the header is switched off.
    pub rpm: Option<u32>,
    /// Voltage this channel is supplying, where the device measures it.
    ///
    /// A property of the channel, not of a board rail - which is why it lives
    /// here rather than among the voltages. Super I/O chips do not measure it;
    /// external controllers usually do.
    pub supply_volts: Option<f32>,
    /// Current this channel is drawing, where the device measures it.
    pub current_amps: Option<f32>,
    /// Power this channel is delivering, where the device measures it.
    pub power_watts: Option<f32>,
}

impl Fan {
    /// A reading with nothing but a speed, which is all a Super I/O chip has.
    pub fn speed_only(index: usize, rpm: Option<u32>) -> Self {
        Self {
            index,
            rpm,
            supply_volts: None,
            current_amps: None,
            power_watts: None,
        }
    }
}

/// What a fan output is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlMode {
    /// Not driven. The header runs at whatever it does without control, which
    /// on almost every board means full speed.
    Off,
    /// A fixed duty, set by whoever last wrote it.
    Manual,
    /// Board automatic, without saying which scheme.
    ///
    /// The ITE chips report only that the firmware is regulating, not how -
    /// and while it does, the duty cannot be read back at all.
    Automatic,
    /// Board automatic, regulating on a temperature.
    ThermalCruise,
    /// Board automatic, regulating on a target speed.
    SpeedCruise,
    /// Board automatic, Smart Fan III.
    SmartFan3,
    /// Board automatic, Smart Fan IV.
    SmartFan4,
    /// A mode value the register map does not describe.
    Unknown(u8),
}

impl ControlMode {
    /// Whether the board is regulating this output on its own.
    ///
    /// The distinction that matters before any write: taking over an output
    /// under board control means displacing the firmware, and giving it back
    /// means restoring exactly this mode (ADR-0014).
    pub fn is_board_automatic(self) -> bool {
        matches!(
            self,
            Self::Automatic
                | Self::ThermalCruise
                | Self::SpeedCruise
                | Self::SmartFan3
                | Self::SmartFan4
        )
    }

    /// Short name for reports.
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Manual => "manual",
            Self::Automatic => "board automatic",
            Self::ThermalCruise => "thermal cruise",
            Self::SpeedCruise => "speed cruise",
            Self::SmartFan3 => "Smart Fan III",
            Self::SmartFan4 => "Smart Fan IV",
            Self::Unknown(_) => "unknown",
        }
    }
}

/// A fan output, as the chip is currently driving it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Control {
    /// Position in the chip's own numbering, starting at zero.
    pub index: usize,
    /// Duty the output is driving, in percent.
    ///
    /// `None` while the board regulates an ITE output: those chips do not let
    /// the duty be read at all in that state. Reporting a stale or guessed
    /// number there would be worse than reporting none.
    pub duty_percent: Option<f32>,
    /// What the chip is doing with this output.
    pub mode: ControlMode,
    /// Whether the output is a DC voltage rather than a PWM signal.
    pub dc_output: bool,
}

/// Everything one pass over a chip's registers yields.
#[derive(Debug, Clone, PartialEq)]
pub struct Sensors {
    /// Pin voltages, in the chip's numbering.
    pub voltages: Vec<Voltage>,
    /// Temperature readings, in this crate's numbering.
    pub temperatures: Vec<Temperature>,
    /// Fan speeds, in the chip's numbering.
    pub fans: Vec<Fan>,
    /// Fan outputs and what the chip is doing with them.
    pub controls: Vec<Control>,
}
