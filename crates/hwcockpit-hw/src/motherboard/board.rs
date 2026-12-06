// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor, commit 2236d44b1182882a21c51419dc33dfdd97d47d43
//          LibreHardwareMonitorLib/Hardware/Motherboard/Identification.cs
//            - GetManufacturer, GetModel: a firmware string compared without
//              regard to case, the first that fits wins
//          LibreHardwareMonitorLib/Hardware/Motherboard/SuperIOHardware.cs
//            - line 159: "Voltage = value + (value - Vf) * Ri / Rf."
//          LibreHardwareMonitorLib/Hardware/Motherboard/Voltage.cs
//            - the defaults: Ri 0, Rf 1, Vf 0, not hidden
//
//! What a board puts on its Super I/O chip's inputs (ADR-0159).
//!
//! The chip measures at its pins and names them after itself: `CPUVC`, `VIN1`,
//! `SYSTIN`, fan 1. Which rail hangs on a pin, through which divider, and
//! which pins carry nothing at all is the board's - the template keeps it per
//! chip, maker and model, and `boards.rs` is that table as data, generated
//! from the template's code (`scripts/generate-board-table.mjs`).
//!
//! This module finds the row for a machine - its maker and model from the
//! firmware's baseboard strings (SMBIOS type 2), its chip by identifier - and
//! answers per input: a name, a divider, whether the board leaves it
//! unconnected.
//!
//! The indices are the template's. For voltages, fans and outputs they are the
//! chip's own numbering, which this crate shares; for temperatures they are
//! the template's list of sources per chip, which a family maps to its own
//! inputs (`super::nct::temperature_source`).

use super::boards::{BOARDS, MAKERS, MODELS, NUVOTON_SOURCES};
use crate::sensors::{Origin, Sensors, Temperature, Voltage};

/// How a firmware string is compared, as `Identification.cs` compares it:
/// without regard to case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Text {
    /// The whole string.
    Equals(&'static str),
    /// Its beginning.
    StartsWith(&'static str),
    /// Anywhere in it.
    Contains(&'static str),
}

impl Text {
    /// Whether the firmware's string fits.
    fn fits(self, found: &str) -> bool {
        let found = found.to_lowercase();
        match self {
            Self::Equals(text) => found == text.to_lowercase(),
            Self::StartsWith(text) => found.starts_with(&text.to_lowercase()),
            Self::Contains(text) => found.contains(&text.to_lowercase()),
        }
    }
}

/// Which of the chip's counts an entry depends on.
///
/// The template names some inputs in a loop to the chip's count ("Fan #1" to
/// as many fans as the chip has); such an entry stands only where the chip,
/// as this crate reads it, has that many.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Within {
    /// Always.
    Always,
    /// Only below the chip's number of voltage inputs.
    Voltages,
    /// Only below its number of temperatures.
    Temperatures,
    /// Only below its number of fans.
    Fans,
    /// Only below its number of fan outputs.
    Controls,
}

/// A voltage input on a board.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Rail {
    /// The chip's input.
    pub index: u8,
    /// What the board connects to it, as the template names it.
    pub name: &'static str,
    /// The divider: input resistance, kΩ.
    pub ri: f32,
    /// The divider: reference resistance, kΩ.
    pub rf: f32,
    /// The divider: reference voltage, V.
    pub vf: f32,
    /// Whether the template leaves the input out as not connected.
    pub hidden: bool,
    /// What it depends on.
    pub within: Within,
}

/// A temperature, fan or output on a board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Named {
    /// The template's index.
    pub index: u8,
    /// Its name on the board, as the template gives it.
    pub name: &'static str,
    /// What it depends on.
    pub within: Within,
}

/// One row of the table.
#[derive(Debug)]
pub(crate) struct Board {
    /// The chips it is for, by identifier; the comment above names them.
    pub chips: &'static [u16],
    /// For a board's second Super I/O chip.
    pub second: bool,
    /// For this maker only; `None` for any maker without a row of its own.
    pub maker: Option<&'static str>,
    /// For these models only; `None` for any model of the maker without one.
    pub models: Option<&'static [&'static str]>,
    /// The voltages.
    pub voltages: &'static [Rail],
    /// The temperatures, by the template's index.
    pub temperatures: &'static [Named],
    /// The fans.
    pub fans: &'static [Named],
    /// The fan outputs.
    pub controls: &'static [Named],
}

/// Whether a chip that answers as an NCT6687D is the NCT6687D-R of some MSI
/// boards, by the board's names as its firmware gives them (`LpcIO.cs`, lines
/// 409-423). Its map is the template's own and not covered here, so it is not
/// written (ADR-0173).
pub fn is_nct6687d_r(layout: u16, maker: Option<&str>, product: Option<&str>) -> bool {
    template_chip(layout, maker.and_then(maker_of), product, None) == 0xFFFF
}

/// The maker the template knows a board by, from the firmware's string.
pub(crate) fn maker_of(firmware: &str) -> Option<&'static str> {
    let firmware = firmware.trim();
    MAKERS
        .iter()
        .find(|(text, _)| text.fits(firmware))
        .map(|(_, maker)| *maker)
}

/// The model the template knows a board by, from the firmware's string.
pub(crate) fn model_of(firmware: &str) -> Option<&'static str> {
    let firmware = firmware.trim();
    MODELS
        .iter()
        .find(|(text, _)| text.fits(firmware))
        .map(|(_, model)| *model)
}

/// The row for a chip on a board: the most specific there is.
///
/// The model's row before the maker's, the maker's before the chip's own,
/// as the template's switches go. A board's second chip takes the first
/// chip's rows where it has none of its own - the generator leaves out every
/// row the two share.
pub(crate) fn row_for(
    chip: u16,
    second: bool,
    maker: Option<&str>,
    model: Option<&str>,
) -> Option<&'static Board> {
    let of = |second: bool| {
        let rows = || {
            BOARDS
                .iter()
                .filter(move |row| row.second == second && row.chips.contains(&chip))
        };
        let by_model = maker.zip(model).and_then(|(maker, model)| {
            rows().find(|row| {
                row.maker == Some(maker) && row.models.is_some_and(|models| models.contains(&model))
            })
        });
        by_model
            .or_else(|| {
                maker.and_then(|maker| {
                    rows().find(|row| row.maker == Some(maker) && row.models.is_none())
                })
            })
            .or_else(|| rows().find(|row| row.maker.is_none() && row.models.is_none()))
    };
    if second {
        of(true).or_else(|| of(false))
    } else {
        of(false)
    }
}

/// How many of each the chip has, as this crate reads it - for the entries
/// that depend on a count.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    /// Voltage inputs.
    pub voltages: usize,
    /// Temperatures, in the template's numbering.
    pub temperatures: usize,
    /// Fans.
    pub fans: usize,
    /// Fan outputs.
    pub controls: usize,
}

impl Counts {
    /// Whether an entry at this index stands on this chip.
    fn admits(self, within: Within, index: u8) -> bool {
        let index = usize::from(index);
        match within {
            Within::Always => true,
            Within::Voltages => index < self.voltages,
            Within::Temperatures => index < self.temperatures,
            Within::Fans => index < self.fans,
            Within::Controls => index < self.controls,
        }
    }
}

impl Board {
    /// The voltage input at this index, where the row names it; the first
    /// entry wins where the template names one twice.
    pub(crate) fn voltage(&self, index: usize, counts: Counts) -> Option<&'static Rail> {
        self.voltages
            .iter()
            .find(|rail| usize::from(rail.index) == index && counts.admits(rail.within, rail.index))
    }

    /// The temperature at the template's index.
    pub(crate) fn temperature(&self, index: usize, counts: Counts) -> Option<&'static str> {
        named(self.temperatures, index, counts)
    }

    /// The fan at this index.
    pub(crate) fn fan(&self, index: usize, counts: Counts) -> Option<&'static str> {
        named(self.fans, index, counts)
    }

    /// The fan output at this index.
    pub(crate) fn control(&self, index: usize, counts: Counts) -> Option<&'static str> {
        named(self.controls, index, counts)
    }
}

fn named(list: &'static [Named], index: usize, counts: Counts) -> Option<&'static str> {
    list.iter()
        .find(|entry| usize::from(entry.index) == index && counts.admits(entry.within, entry.index))
        .map(|entry| entry.name)
}

impl Rail {
    /// Whether the row puts a divider in front of the input.
    pub(crate) fn divides(&self) -> bool {
        self.ri != 0.0 || self.vf != 0.0
    }

    /// The rail's voltage from what the template reads at the pin.
    ///
    /// `pin` is the template's own reading: the register's count times the
    /// chip's step, before any factor of the chip's own - a family that
    /// applies one converts first (`super::nct`).
    pub(crate) fn volts(&self, pin: f32) -> f32 {
        pin + (pin - self.vf) * self.ri / self.rf
    }
}

/// How a family's readings meet the template's indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    /// The banked Nuvoton chips: voltages with the chip's own factor on its
    /// supply inputs, temperatures by source.
    Nuvoton,
    /// The Nuvoton chips behind an EC window: the template's indices are its
    /// own, its voltages carry three dividers of its boards in its chip code,
    /// and this crate doubles four supplies the template does not
    /// (`super::nuvoton_ec`).
    Ec,
    /// Every other family this crate reads: the template's indices are its
    /// own, and its voltages are the template's pin voltages.
    Plain,
}

/// A chip's inputs on the board it sits on: the template's row, applied.
#[derive(Debug, Clone, Copy)]
pub struct Wiring {
    row: &'static Board,
    chip: u16,
    family: Family,
    counts: Counts,
    maker: Option<&'static str>,
    model: Option<&'static str>,
}

/// A voltage input as the board has it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RailReading {
    /// What the board connects to the input, as the template names it;
    /// `None` where the template only numbers it (`meaningful`).
    pub name: Option<&'static str>,
    /// The rail's voltage: the pin's, through the board's divider.
    pub volts: f32,
    /// Whether the template leaves the input out as not connected.
    pub unconnected: bool,
    /// Whether the volts differ from the pin's by a divider of the table's.
    pub divided: bool,
}

impl Wiring {
    /// The row for a chip on the board the firmware names, where the table
    /// has one - and it has one for every chip it knows, the chip's own row
    /// standing for any board without a row of its own.
    ///
    /// `maker` and `product` are the firmware's baseboard strings (SMBIOS
    /// type 2); a chip on the second slot is a board's second chip. `sensors`
    /// is a reading of the chip, for the counts some entries depend on.
    #[must_use]
    pub fn of(
        chip: &crate::ChipInfo,
        maker: Option<&str>,
        product: Option<&str>,
        sensors: &Sensors,
    ) -> Option<Self> {
        Self::for_layout(chip.layout_id, chip.slot == 1, maker, product, sensors)
    }

    /// The same, for a chip known by its layout identifier - a register
    /// dump's, in the diagnostic report. `second` for a board's second chip.
    #[must_use]
    pub fn for_layout(
        layout: u16,
        second: bool,
        maker: Option<&str>,
        product: Option<&str>,
        sensors: &Sensors,
    ) -> Option<Self> {
        let family = if super::nct::has_map(layout) {
            Family::Nuvoton
        } else if super::nuvoton_ec::supports(layout) {
            Family::Ec
        } else {
            Family::Plain
        };
        let known_maker = maker.and_then(maker_of);
        let model = product.and_then(model_of);
        let chip = template_chip(layout, known_maker, product, model);
        let maker = known_maker;
        let row = row_for(chip, second, maker, model)?;
        let temperatures = match family {
            Family::Nuvoton => sources_of(chip).map_or(0, <[_]>::len),
            Family::Ec | Family::Plain => sensors
                .temperatures
                .iter()
                .filter(|reading| reading.origin == Origin::Input)
                .map(|reading| reading.index + 1)
                .max()
                .unwrap_or(0),
        };
        let counts = Counts {
            voltages: sensors
                .voltages
                .iter()
                .map(|voltage| voltage.index + 1)
                .max()
                .unwrap_or(0),
            temperatures,
            fans: sensors.fans.len(),
            controls: sensors.controls.len(),
        };
        Some(Self {
            row,
            chip,
            family,
            counts,
            maker,
            model,
        })
    }

    /// Which row it is, for the log and the diagnostic report: the maker and
    /// the model where the row is a model's, "any model" or "any board" where
    /// it stands for more.
    #[must_use]
    pub fn row(&self) -> String {
        let maker = self.row.maker.unwrap_or("any board");
        match (self.row.maker, self.row.models, self.model) {
            (Some(_), Some(_), Some(model)) => format!("{maker} {model}"),
            (Some(_), _, _) => format!("{maker}, any model"),
            _ => maker.to_owned(),
        }
    }

    /// The maker and model the firmware's strings were recognised as.
    #[must_use]
    pub fn recognised(&self) -> (Option<&'static str>, Option<&'static str>) {
        (self.maker, self.model)
    }

    /// A voltage input as the board has it, where the row names it.
    ///
    /// The divider is the template's, applied to the template's pin voltage:
    /// a family that applies a factor of its own takes it out first, so that
    /// a row of 34/34 on a Nuvoton supply input - the template's way of
    /// doubling what the chip halves inside - comes to what this crate
    /// already reads. A row without a divider leaves the reading as this
    /// crate makes it: the template would show such a supply input at half.
    #[must_use]
    pub fn voltage(&self, reading: &Voltage) -> Option<RailReading> {
        let rail = self.row.voltage(reading.index, self.counts)?;
        if self.family == Family::Ec {
            return Some(ec_rail(rail, reading));
        }
        let factor = match self.family {
            Family::Nuvoton => super::nct::voltage_factor(reading.index),
            Family::Ec | Family::Plain => 1.0,
        };
        let (volts, divided) = if rail.divides() {
            let volts = rail.volts(reading.volts / factor);
            let total = (1.0 + rail.ri / rail.rf) / factor;
            (volts, (total - 1.0).abs() > 1e-6 || rail.vf != 0.0)
        } else {
            (reading.volts, false)
        };
        Some(RailReading {
            name: meaningful(rail.name),
            volts,
            unconnected: rail.hidden,
            divided,
        })
    }

    /// What the board calls a temperature input, where the row names it.
    ///
    /// Only an input the chip names itself: what a fan channel regulates on
    /// changes with its source and is no input of the board.
    #[must_use]
    pub fn temperature(&self, reading: &Temperature) -> Option<&'static str> {
        if reading.origin != Origin::Input {
            return None;
        }
        let index = match self.family {
            Family::Nuvoton => sources_of(self.chip)?
                .iter()
                .position(|source| *source == Some(reading.name))?,
            Family::Ec | Family::Plain => reading.index,
        };
        self.row
            .temperature(index, self.counts)
            .and_then(meaningful)
    }

    /// What the board calls a fan input.
    #[must_use]
    pub fn fan(&self, index: usize) -> Option<&'static str> {
        self.row.fan(index, self.counts).and_then(meaningful)
    }

    /// What the board calls a fan output.
    #[must_use]
    pub fn control(&self, index: usize) -> Option<&'static str> {
        self.row.control(index, self.counts).and_then(meaningful)
    }
}

/// A voltage of a chip behind an EC window, as the board has it.
///
/// The template's three board dividers come first (`super::nuvoton_ec`), the
/// row's divider, where it has one, on top, as in the template. The four
/// supplies this crate doubles and the template does not stay doubled: the
/// template would show them at half, and no row of its makes up for that.
/// Marked divided wherever the result is not the pin's.
fn ec_rail(rail: &Rail, reading: &Voltage) -> RailReading {
    let template = reading.volts * super::nuvoton_ec::template_divider(reading.index);
    let volts = if rail.divides() {
        rail.volts(template)
    } else {
        template
    };
    RailReading {
        name: meaningful(rail.name),
        volts,
        unconnected: rail.hidden,
        divided: (volts - reading.volts).abs() > 1e-6 * reading.volts.abs().max(1.0),
    }
}

/// A name of the template's, unless it only numbers the input.
///
/// Where the template knows nothing of a board it numbers the inputs:
/// "Voltage #2", "Temperature #1", "Fan #3", "Fan Control #1". Such a name
/// says less than the chip's own for the pin (`VIN1`, `CPUTIN`), so it does
/// not take its place. A name that says where - "Chassis Fan #1",
/// "System Fan #2" - is the board's and stands.
fn meaningful(name: &'static str) -> Option<&'static str> {
    let generic = [
        "Voltage #",
        "Temperature #",
        "Fan #",
        "Fan Control #",
        "Control #",
    ]
    .iter()
    .any(|prefix| {
        name.strip_prefix(prefix)
            .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()))
    });
    (!generic).then_some(name)
}

/// The identifier the template's table knows a chip by.
///
/// Mostly the layout identifier this crate recognises it by. Where the two
/// part, the template's detection decides (`LpcIO.cs`, lines 374-450, and
/// `Chip.cs`): it keeps one identifier for chips this crate tells apart by
/// revision, and it tells apart by the board three chips that answer with
/// the identifier of another - the NCT6687D on an MSI board of the 800
/// series, and two chips on three boards it names.
fn template_chip(
    layout: u16,
    maker: Option<&str>,
    product: Option<&str>,
    model: Option<&str>,
) -> u16 {
    let product = product.map(str::to_lowercase).unwrap_or_default();
    match layout {
        // `Chip.cs`: F71811 is the F71869A's identifier.
        0x1118 => 0x1007,
        // W83627HF and W83627EHF by their device byte alone.
        0x5217 | 0x523A | 0x5241 => 0x5200,
        0x8850 | 0x8860 => 0x8800,
        // NCT6102D, NCT6104D and NCT6106D as one, at its revision 0x52.
        0xC450 => 0xC452,
        0xD441 => 0xD440,
        // `LpcIO.cs`, lines 409-423: on these boards the chip is the
        // NCT6687D-R, which the template keeps under a placeholder.
        0xD592
            if maker == Some("MSI")
                && ["b840", "b850", "b860", "x870", "z890"]
                    .iter()
                    .any(|series| product.contains(series)) =>
        {
            0xFFFF
        }
        // Lines 381-391 and 432-443: the NCT5585D and the NCT6796D-S answer
        // as an NCT6796D-R and an NCT6799D on the boards named there.
        0xD42A if model == Some("X870E_NOVA_WIFI") => 0xFFF0,
        0xD802 if matches!(model, Some("X870E_NOVA_WIFI" | "B650M_HDV_M_2")) => 0xFFF1,
        other => other,
    }
}

/// The template's list of temperature sources for a Nuvoton chip.
fn sources_of(chip: u16) -> Option<&'static [Option<&'static str>]> {
    NUVOTON_SOURCES
        .iter()
        .find(|(chips, _)| chips.contains(&chip))
        .map(|(_, sources)| *sources)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sensors::{Control, ControlMode, Fan};

    /// CV-N2: `Rail::volts` divides by `rf`. No rail of the table may hold a
    /// reference resistance a reading would turn into infinite volts - a table
    /// generated afresh from the template would otherwise pass every other test
    /// with one.
    #[test]
    fn no_rail_divides_by_nought() {
        for (row, board) in BOARDS.iter().enumerate() {
            for rail in board.voltages {
                assert!(
                    rail.rf.is_finite() && rail.rf > 0.0,
                    "row {row}, {}: rf = {}",
                    rail.name,
                    rail.rf
                );
                assert!(
                    rail.ri.is_finite() && rail.vf.is_finite(),
                    "row {row}, {}",
                    rail.name
                );
            }
        }
    }

    #[test]
    fn a_firmware_string_is_compared_without_regard_to_case() {
        assert!(Text::Equals("P8Z77-V").fits("p8z77-v"));
        assert!(!Text::Equals("P8Z77-V").fits("P8Z77-V PRO"));
        assert!(Text::StartsWith("ASUSTeK").fits("ASUSTeK COMPUTER INC."));
        assert!(Text::Contains("abit.com.tw").fits("http://www.ABIT.com.tw/"));
    }

    fn volt(index: usize, volts: f32) -> Voltage {
        Voltage {
            index,
            volts,
            name: None,
        }
    }

    fn input(index: usize, name: &'static str) -> Temperature {
        Temperature {
            index,
            name,
            origin: Origin::Input,
            celsius: Some(40.0),
        }
    }

    fn reading(voltages: usize, temperatures: Vec<Temperature>) -> Sensors {
        Sensors {
            voltages: (0..voltages).map(|index| volt(index, 1.0)).collect(),
            temperatures,
            fans: Vec::new(),
            controls: Vec::new(),
        }
    }

    const NCT6779D: u16 = 0xC560;
    const NCT6793D: u16 = 0xD121;
    const IT8686E: u16 = 0x8686;
    const NCT6798D: u16 = 0xD42B;

    /// The test machine: an ASUS board the template has no row for, so the
    /// row for any board with its chip stands - the chip's fixed inputs
    /// named, the rest left unconnected, and every value as this crate reads
    /// it.
    #[test]
    fn the_test_machine_s_board_takes_the_chip_s_row() {
        let sensors = reading(16, vec![input(0, "SYSTIN"), input(1, "CPUTIN")]);
        let wiring = Wiring::for_layout(
            NCT6779D,
            false,
            Some("ASUSTeK COMPUTER INC."),
            Some("P8Z77-I DELUXE"),
            &sensors,
        )
        .expect("a row");
        assert_eq!(wiring.recognised(), (Some("ASUS"), None));
        // The maker's row is the same as the chip's own, so the table keeps
        // the chip's alone.
        assert_eq!(wiring.row(), "any board");

        let vcore = wiring.voltage(&volt(0, 1.05)).expect("Vcore");
        assert_eq!(vcore.name, Some("Vcore"));
        assert!((vcore.volts - 1.05).abs() < 1e-6 && !vcore.divided);
        // AVCC through 34/34 is the chip's own halving, which this crate
        // already undoes: the same 3.3 V, and no divider of the board's.
        let avcc = wiring.voltage(&volt(2, 3.3)).expect("AVCC");
        assert_eq!(avcc.name, Some("AVCC"));
        assert!((avcc.volts - 3.3).abs() < 1e-5 && !avcc.divided);
        // A numbered input: unconnected, and its pin name stays.
        let vin1 = wiring.voltage(&volt(1, 0.4)).expect("VIN1");
        assert_eq!(vin1.name, None);
        assert!(vin1.unconnected);
        // The maker's row only numbers the temperatures.
        assert_eq!(wiring.temperature(&input(1, "CPUTIN")), None);
    }

    /// A board the template knows: its names by source, as the template's
    /// list for the chip has them.
    #[test]
    fn a_known_board_names_its_temperatures_by_source() {
        let sensors = reading(16, Vec::new());
        let wiring = Wiring::for_layout(
            NCT6779D,
            false,
            Some("ASUSTeK COMPUTER INC."),
            Some("P8Z77-V"),
            &sensors,
        )
        .expect("a row");
        assert_eq!(wiring.row(), "ASUS P8Z77_V");
        // The NCT6779D's list: PECI 0, CPUTIN, SYSTIN, … (`Nct677X.cs`).
        assert_eq!(wiring.temperature(&input(1, "CPUTIN")), Some("Auxiliary"));
        assert_eq!(wiring.temperature(&input(0, "SYSTIN")), Some("Motherboard"));
        // A fan channel is no input of the board.
        let channel = Temperature {
            origin: Origin::FanChannel {
                fan: 0,
                follows: Some("SYSTIN"),
            },
            ..input(7, "SYSTIN")
        };
        assert_eq!(wiring.temperature(&channel), None);
    }

    /// A divider of the board's: twelve volts read as one at the pin.
    #[test]
    fn a_board_s_divider_brings_the_rail_back() {
        let sensors = reading(16, Vec::new());
        let wiring = Wiring::for_layout(
            NCT6793D,
            false,
            Some("ASUSTeK COMPUTER INC."),
            Some("ROG MAXIMUS X APEX"),
            &sensors,
        )
        .expect("a row");
        let twelve = wiring.voltage(&volt(4, 1.0)).expect("+12V");
        assert_eq!(twelve.name, Some("+12V"));
        assert!((twelve.volts - 12.0).abs() < 1e-5);
        assert!(twelve.divided);
    }

    /// An ITE board: the template's indices are the chip's own, and so are
    /// its pin voltages.
    #[test]
    fn an_ite_board_uses_the_chip_s_own_indices() {
        let sensors = reading(13, vec![input(0, "TEMP1"), input(2, "TEMP3")]);
        let wiring = Wiring::for_layout(
            IT8686E,
            false,
            Some("Gigabyte Technology Co., Ltd."),
            Some("AX370-Gaming K7"),
            &sensors,
        )
        .expect("a row");
        let twelve = wiring.voltage(&volt(2, 2.0)).expect("+12V");
        assert_eq!(twelve.name, Some("+12V"));
        assert!((twelve.volts - 12.0).abs() < 1e-5);
        assert_eq!(wiring.temperature(&input(2, "TEMP3")), Some("CPU"));
        // "Fan #1": a number, not a name.
        assert_eq!(wiring.fan(0), None);
    }

    /// A board nobody names: the chip's own row.
    #[test]
    fn an_unknown_board_takes_the_chip_s_row() {
        let sensors = reading(16, Vec::new());
        let wiring = Wiring::for_layout(NCT6779D, false, None, None, &sensors).expect("a row");
        assert_eq!(wiring.recognised(), (None, None));
        assert_eq!(wiring.row(), "any board");
    }

    /// Where this crate and the template know a chip by different
    /// identifiers, the template's decides which row it is.
    #[test]
    fn a_chip_is_looked_up_by_the_template_s_identifier() {
        assert_eq!(template_chip(0x8860, None, None, None), 0x8800);
        assert_eq!(template_chip(0x5241, None, None, None), 0x5200);
        assert_eq!(template_chip(0xD441, None, None, None), 0xD440);
        assert_eq!(
            template_chip(0xD592, Some("MSI"), Some("MAG X870 TOMAHAWK WIFI"), None),
            0xFFFF
        );
        assert_eq!(
            template_chip(0xD592, Some("MSI"), Some("MAG B650 TOMAHAWK WIFI"), None),
            0xD592
        );
        assert_eq!(
            template_chip(0xD802, None, None, Some("B650M_HDV_M_2")),
            0xFFF1
        );
        assert_eq!(template_chip(0xC560, None, None, None), 0xC560);
        assert!(is_nct6687d_r(
            0xD592,
            Some("Micro-Star International Co., Ltd."),
            Some("MAG X870 TOMAHAWK WIFI (MS-7E51)")
        ));
        assert!(!is_nct6687d_r(
            0xD592,
            Some("Micro-Star International Co., Ltd."),
            Some("MAG B650 TOMAHAWK WIFI (MS-7D75)")
        ));
        // And a W83627EHF finds a row.
        let sensors = reading(10, Vec::new());
        assert!(Wiring::for_layout(0x8850, false, None, None, &sensors).is_some());
    }

    /// A chip behind an EC window: the template's dividers of its boards,
    /// kept in its chip code, give the rail; a supply the chip's reading
    /// doubles is one the template leaves halved, and its row has no divider
    /// for it.
    #[test]
    fn an_ec_chip_s_rails_carry_the_template_s_dividers() {
        let sensors = reading(0, Vec::new());
        let wiring = Wiring::for_layout(0xD592, false, None, None, &sensors).expect("a row");
        let twelve = wiring
            .voltage(&Voltage {
                index: 0,
                volts: 1.0,
                name: Some("VIN0"),
            })
            .expect("+12V");
        assert_eq!(twelve.name, Some("+12V"));
        assert!((twelve.volts - 12.0).abs() < 1e-5 && twelve.divided);
        let standby = wiring
            .voltage(&Voltage {
                index: 11,
                volts: 3.3,
                name: Some("VSB"),
            })
            .expect("VSB");
        // Doubled by the chip's reading already, and left so.
        assert!((standby.volts - 3.3).abs() < 1e-5 && !standby.divided);
    }

    /// A newer Nuvoton chip on a board the template knows: named as the
    /// group's chips are, its temperatures by source.
    #[test]
    fn a_newer_nuvoton_chip_takes_its_board_s_names() {
        let sensors = Sensors {
            voltages: (0..15).map(|index| volt(index, 1.0)).collect(),
            temperatures: vec![input(0, "SYSTIN"), input(1, "CPUTIN")],
            fans: (0..7)
                .map(|index| Fan::speed_only(index, Some(1000)))
                .collect(),
            controls: (0..7)
                .map(|index| Control {
                    index,
                    duty_percent: Some(50.0),
                    mode: ControlMode::SmartFan4,
                    dc_output: false,
                })
                .collect(),
        };
        let wiring = Wiring::for_layout(
            NCT6798D,
            false,
            Some("ASUSTeK COMPUTER INC."),
            Some("TUF GAMING X570-PLUS (WI-FI)"),
            &sensors,
        )
        .expect("a row");
        assert_eq!(wiring.row(), "ASUS TUF_GAMING_X570_PLUS_WIFI");
        // The template's list for the NCT6798D: PECI 0, CPUTIN, SYSTIN, …
        assert_eq!(wiring.temperature(&input(0, "SYSTIN")), Some("Motherboard"));
        assert_eq!(wiring.fan(1), Some("CPU Fan"));
        assert_eq!(wiring.fan(6), Some("CPU Optional Fan"));
        assert_eq!(wiring.control(6), Some("CPU Optional Fan"));
        let twelve = wiring.voltage(&volt(4, 1.0)).expect("+12V");
        assert_eq!(twelve.name, Some("+12V"));
        assert!((twelve.volts - 12.0).abs() < 1e-5 && twelve.divided);
        // A supply input the chip halves inside: read whole already, so the
        // row's 34/34 changes nothing.
        let avsb = wiring.voltage(&volt(2, 3.3)).expect("AVSB");
        assert!((avsb.volts - 3.3).abs() < 1e-5 && !avsb.divided);
    }

    /// The NCT5585D answers as an NCT6796D-R; on its board it takes the
    /// template's names for the NCT5585D.
    #[test]
    fn a_chip_told_apart_by_its_board_takes_that_board_s_names() {
        let sensors = reading(15, vec![input(1, "CPUTIN"), input(3, "AUXTIN1")]);
        let wiring = Wiring::for_layout(
            0xD42A,
            false,
            Some("ASRock"),
            Some("X870E Nova WiFi"),
            &sensors,
        )
        .expect("a row");
        assert_eq!(wiring.temperature(&input(1, "CPUTIN")), Some("MOS"));
        assert_eq!(wiring.temperature(&input(3, "AUXTIN1")), Some("CPU (PECI)"));
    }

    #[test]
    fn a_number_is_not_a_name() {
        assert_eq!(meaningful("Voltage #2"), None);
        assert_eq!(meaningful("Temperature #10"), None);
        assert_eq!(meaningful("Fan Control #1"), None);
        assert_eq!(meaningful("Chassis Fan #1"), Some("Chassis Fan #1"));
        assert_eq!(meaningful("Vcore"), Some("Vcore"));
    }

    #[test]
    fn the_divider_is_the_template_s_formula() {
        let rail = |ri: f32, rf: f32, vf: f32| Rail {
            index: 0,
            name: "",
            ri,
            rf,
            vf,
            hidden: false,
            within: Within::Always,
        };
        // 34/34 doubles; 11/1 is a twelve volt rail read as one.
        assert!((rail(34.0, 34.0, 0.0).volts(1.65) - 3.3).abs() < 1e-5);
        assert!((rail(11.0, 1.0, 0.0).volts(1.0) - 12.0).abs() < 1e-5);
        // No divider: the pin.
        assert!((rail(0.0, 1.0, 0.0).volts(1.2) - 1.2).abs() < 1e-6);
        assert!(!rail(0.0, 1.0, 0.0).divides());
        // A reference voltage for a negative rail.
        assert!(
            (rail(232.0, 56.0, 4.096).volts(2.0) - (2.0 + (2.0 - 4.096) * 232.0 / 56.0)).abs()
                < 1e-4
        );
    }
}
