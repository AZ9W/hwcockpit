// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>)
//          LibreHardwareMonitorLib/Hardware/Motherboard/Lpc/EC/EmbeddedController.cs
//            - lines 20-341: the board table, its ASUS rows (the rows from
//              line 342 on are another maker's notebooks, left out)
//            - lines 419-557: the families' maps
//            - line 569: the sources sorted by register, and so by bank
//            - lines 598-623: a board found by its model alone
//            - lines 625-650: the conversion by size and kind, the blank
//          LibreHardwareMonitorLib/Hardware/Motherboard/Lpc/EC/EmbeddedControllerSource.cs
//            - line 8: one byte, big endian, factor 1 and no blank unless
//              a source says otherwise
//          LibreHardwareMonitorLib/Hardware/Motherboard/Lpc/EC/WindowsEmbeddedControllerIO.cs
//            - lines 43-69 and 91-96: the bank register 0xFF, read, switched
//              and put back
//            - lines 194-233: a byte read and a byte written through the
//              two ports
//            - lines 245-269: the ports, the commands and the status bits
//          LibreHardwareMonitorLib/Hardware/ISensor.cs
//            - line 25: a flow in litres per hour
//          LibreHardwareMonitorLib/PawnIo/LpcACPIEC.cs
//            - lines 7-21: the module's two functions and their arguments
//
//! The sensors of the ASUS boards' embedded controller (ADR-0181).
//!
//! Many ASUS desktop boards measure more than their Super I/O chip does -
//! the chipset's and the VRM's temperatures, the T-sensor header, water in
//! and out of a loop, its flow, a few headers' speeds - and keep it in the
//! board's embedded controller (EC), the small controller the firmware owns.
//! The EC has no identifier to ask, so a board is read only where the
//! template's table lists it by the name its firmware gives it ([`listed`]);
//! on any other board this module touches nothing.
//!
//! # The interface (ACPI specification, chapter 12)
//!
//! Two ports: `0x66`, the command register when written and the status
//! register (`EC_SC`) when read, and `0x62`, the data register (`EC_DATA`).
//! Status bit 0 is `OBF`, a byte waiting for the host in the output buffer;
//! bit 1 is `IBF`, a byte the EC has not taken yet from the input buffer.
//!
//! - **A byte is read** with `RD_EC` (`0x80`): once `IBF` is clear the
//!   command is written to `0x66`; once it is clear again the address goes
//!   to `0x62`; once `OBF` is set the byte is read from `0x62`.
//! - **The bank register is written** with `WR_EC` (`0x81`): command,
//!   address `0xFF`, then the bank, each once `IBF` is clear.
//!
//! # Reading only, by construction (ADR-0087)
//!
//! The PawnIO module `LpcACPIEC` lets a caller read and write a byte at
//! either port and nothing else (`LpcACPIEC.p`, lines 22-61, release
//! 0.2.11); what goes through them is decided here:
//!
//! - `Command` has two cases, `RD_EC` and `WR_EC`. No burst, no query,
//!   nothing else can be sent.
//! - `WR_EC` is sent from one place, `Channel::select_bank`, always with
//!   the address `0xFF`: the bank register, a select register that counts as
//!   reading under ADR-0087. Every cycle reads it first and puts back the
//!   bank it found, and writes it only where a register lies in another
//!   bank.
//! - The tests run every cycle against a constructed EC and fail on any
//!   other command, on a `WR_EC` to another address, on a byte written while
//!   the EC has not taken the last one, and on a read of the data port
//!   without `OBF`.
//!
//! # Where this parts company with the template (ADR-0181)
//!
//! - **The handshake is never skipped.** The template reads the data port
//!   without `OBF` after twenty failed waits (`WaitRead`, lines 141-177 of
//!   `WindowsEmbeddedControllerIO.cs`). Here a wait that runs out ends the
//!   cycle: its readings are missing ([`Ec::read`]), and after
//!   [`FAILED_CYCLES_BEFORE_STOP`] such cycles in a row the EC is not read
//!   again in this run ([`Stop::NoAnswer`]).
//! - **Nobody else's byte is taken.** A transaction starts only with `OBF`
//!   clear: a byte waiting in the output buffer is the answer to somebody
//!   else's command - the firmware's - and reading it would take it from
//!   them. The template does not look.
//! - **Nothing is retried within a cycle.** The template tries each byte
//!   five times; here one failed byte is one missing cycle, which keeps the
//!   traffic on a channel the firmware shares as small as it can be.
//! - **The bank is written only where it has to change,** and put back only
//!   where it was changed; the template writes bank 0 at the start of every
//!   cycle and puts the old one back at its end, whatever they were. A bank
//!   that cannot be put back stops the reading at once
//!   ([`Stop::BankNotRestored`]).
//! - **A failed cycle is not the last value** (ADR-0117): the template
//!   leaves the last values standing (`Update`, lines 625-631).
//! - **The flow** is offered in litres per hour where the template's factor
//!   and unit agree - a count divided by 42 is litres per minute, times 60 is
//!   the litres per hour its kind stands for - and as the raw count on the
//!   Intel 700 family, whose factor of 1/42 gives litres per minute under the
//!   same unit (line 546).
//! - **The doubled VRM row of the PRIME X470-PRO** (lines 62-63) is one
//!   sensor.
//! - **The maker must be ASUS as well.** The template matches the model's
//!   name alone (line 600); every board of these rows is ASUS's, and
//!   another maker's board of the same name would get an ASUS map.

use std::time::Duration;

use crate::HwError;
use crate::modules::{self, ModuleSource};
use crate::motherboard::board::{maker_of, model_of};
use crate::motherboard::bus_lock::BusLock;
use crate::pawnio::{Executor, Library};

// --- The table -------------------------------------------------------------

/// A generation of boards, each with its own map of the EC
/// (`EmbeddedController.cs`, lines 419-557).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Family {
    /// AMD 400 series (X470).
    Amd400,
    /// AMD 500 series (X570, B550).
    Amd500,
    /// AMD 600 series (X670E).
    Amd600,
    /// AMD 800 series (X870, B850).
    Amd800,
    /// Intel 100 series (Z170).
    Intel100,
    /// Intel 300 series (Z390).
    Intel300,
    /// The Intel Z370 boards, apart from the 300 series.
    Intel370,
    /// Intel 400 series (Z490).
    Intel400,
    /// Intel 600 series (Z690).
    Intel600,
    /// Intel 700 series (Z790).
    Intel700,
    /// Intel 800 series (Z890); its addresses come from the board maker's
    /// software, not from a board (line 550).
    Intel800,
}

impl Family {
    /// A language-neutral code, for the log and the report.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Amd400 => "amd400",
            Self::Amd500 => "amd500",
            Self::Amd600 => "amd600",
            Self::Amd800 => "amd800",
            Self::Intel100 => "intel100",
            Self::Intel300 => "intel300",
            Self::Intel370 => "intel370",
            Self::Intel400 => "intel400",
            Self::Intel600 => "intel600",
            Self::Intel700 => "intel700",
            Self::Intel800 => "intel800",
        }
    }
}

/// What a sensor of the EC measures, and so its unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Degrees Celsius.
    Temperature,
    /// Revolutions per minute.
    Speed,
    /// Volts.
    Voltage,
    /// Amperes.
    Current,
    /// Litres per hour.
    Flow,
    /// A count without a unit: the flow sensor's pulses where the template's
    /// factor and unit disagree.
    Count,
}

/// A sensor named in the template's rows (`ECSensor`, lines 712-768).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Named {
    TempChipset,
    TempCpu,
    TempCpuPackage,
    TempMb,
    TempTSensor,
    TempTSensorAlt,
    TempTSensor2,
    TempVrm,
    VoltageCpu,
    FanCpuOpt,
    FanVrmHs,
    FanChipset,
    FanWaterPump,
    FanWaterFlow,
    CurrCpu,
    TempWaterIn,
    TempWaterOut,
    TempWaterBlockIn,
}

/// How a sensor's bytes become its value.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Format {
    /// One byte, two's complement, degrees Celsius; the blank value -40 is
    /// "nothing connected" where the source has it.
    Celsius { blank: bool },
    /// One byte without a sign (a current, in amperes).
    Byte,
    /// Two bytes, most significant first, two's complement, times a factor.
    Word { factor: f64 },
}

/// One sensor of a family's map.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Source {
    /// The end of its identifier: kind, then what - `temp/vrm`.
    key: &'static str,
    /// Its name, as the template gives it.
    name: &'static str,
    kind: Kind,
    /// Bank in the high byte, address in the low byte.
    register: u16,
    format: Format,
}

impl Source {
    /// How many registers it takes.
    fn size(&self) -> u16 {
        match self.format {
            Format::Celsius { .. } | Format::Byte => 1,
            Format::Word { .. } => 2,
        }
    }

    /// The value its bytes stand for; `None` for the blank value.
    fn value(&self, bytes: &[u8]) -> Option<f64> {
        match (self.format, bytes) {
            (Format::Celsius { blank }, [byte, ..]) => {
                let celsius = i8::from_ne_bytes([*byte]);
                (!(blank && celsius == BLANK)).then_some(f64::from(celsius))
            }
            (Format::Byte, [byte, ..]) => Some(f64::from(*byte)),
            (Format::Word { factor }, [high, low, ..]) => {
                Some(f64::from(i16::from_be_bytes([*high, *low])) * factor)
            }
            _ => None,
        }
    }
}

/// The "nothing connected" value of the T-sensor and water inputs (line
/// 427 and on).
const BLANK: i8 = -40;

/// A flow sensor's pulses to litres per hour: a count divided by 42 is
/// litres per minute (lines 432, 451, 515, 529).
const PULSES_TO_LITRES_PER_HOUR: f64 = 60.0 / 42.0;

/// The voltage's millivolts (line 428).
const MILLIVOLTS: f64 = 1e-3;

const fn temperature(key: &'static str, name: &'static str, register: u16) -> Source {
    Source {
        key,
        name,
        kind: Kind::Temperature,
        register,
        format: Format::Celsius { blank: false },
    }
}

/// A temperature input with a header of its own, blank where nothing is
/// connected.
const fn input(key: &'static str, name: &'static str, register: u16) -> Source {
    Source {
        key,
        name,
        kind: Kind::Temperature,
        register,
        format: Format::Celsius { blank: true },
    }
}

const fn fan(key: &'static str, name: &'static str, register: u16) -> Source {
    Source {
        key,
        name,
        kind: Kind::Speed,
        register,
        format: Format::Word { factor: 1.0 },
    }
}

const CPU_CORE_AT_A2: Source = Source {
    key: "volt/cpu-core",
    name: "CPU Core",
    kind: Kind::Voltage,
    register: 0x00a2,
    format: Format::Word { factor: MILLIVOLTS },
};

const CPU_CURRENT_AT_F4: Source = Source {
    key: "current/cpu",
    name: "CPU",
    kind: Kind::Current,
    register: 0x00f4,
    format: Format::Byte,
};

const fn flow(register: u16) -> Source {
    Source {
        key: "flow/water",
        name: "Water Flow",
        kind: Kind::Flow,
        register,
        format: Format::Word {
            factor: PULSES_TO_LITRES_PER_HOUR,
        },
    }
}

/// Where a family keeps a sensor; `None` where its map has none
/// (`EmbeddedController.cs`, lines 419-557).
#[expect(
    clippy::match_same_arms,
    reason = "the template's eleven maps, an arm per entry, kept apart by family to be \
              compared with it line by line"
)]
fn source(family: Family, sensor: Named) -> Option<Source> {
    use Family as F;
    use Named as N;
    let chipset = temperature("temp/chipset", "Chipset", 0x003a);
    let cpu = temperature("temp/cpu", "CPU", 0x003b);
    let motherboard = temperature("temp/motherboard", "Motherboard", 0x003c);
    let t_sensor = input("temp/t-sensor", "T Sensor", 0x003d);
    let vrm = temperature("temp/vrm", "VRM", 0x003e);
    let water_in = input("temp/water-in", "Water In", 0x0100);
    let water_out = input("temp/water-out", "Water Out", 0x0101);
    let cpu_optional = |register| fan("fan/cpu-optional", "CPU Optional Fan", register);
    let vrm_heat_sink = fan("fan/vrm-heat-sink", "VRM Heat Sink Fan", 0x00b2);
    let water_pump = |register| fan("fan/water-pump", "Water Pump", register);
    Some(match (family, sensor) {
        // Lines 421-436; "no chipset fans in this generation".
        (F::Amd400, N::TempChipset) => chipset,
        (F::Amd400, N::TempCpu) => cpu,
        (F::Amd400, N::TempMb) => motherboard,
        (F::Amd400, N::TempTSensor) => t_sensor,
        (F::Amd400, N::TempVrm) => vrm,
        (F::Amd400, N::VoltageCpu) => CPU_CORE_AT_A2,
        (F::Amd400, N::FanCpuOpt) => cpu_optional(0x00bc),
        (F::Amd400, N::FanVrmHs) => vrm_heat_sink,
        (F::Amd400, N::FanWaterFlow) => flow(0x00b4),
        (F::Amd400, N::CurrCpu) => CPU_CURRENT_AT_F4,
        (F::Amd400, N::TempWaterIn) => input("temp/water-in", "Water In", 0x010d),
        (F::Amd400, N::TempWaterOut) => input("temp/water-out", "Water Out", 0x010b),
        // Lines 438-456.
        (F::Amd500, N::TempChipset) => chipset,
        (F::Amd500, N::TempCpu) => cpu,
        (F::Amd500, N::TempMb) => motherboard,
        (F::Amd500, N::TempTSensor) => t_sensor,
        (F::Amd500, N::TempVrm) => vrm,
        (F::Amd500, N::VoltageCpu) => CPU_CORE_AT_A2,
        (F::Amd500, N::FanCpuOpt) => cpu_optional(0x00b0),
        (F::Amd500, N::FanVrmHs) => vrm_heat_sink,
        (F::Amd500, N::FanChipset) => fan("fan/chipset", "Chipset Fan", 0x00b4),
        (F::Amd500, N::FanWaterFlow) => flow(0x00bc),
        (F::Amd500, N::CurrCpu) => CPU_CURRENT_AT_F4,
        (F::Amd500, N::TempWaterIn) => water_in,
        (F::Amd500, N::TempWaterOut) => water_out,
        // Lines 457-464.
        (F::Amd600, N::FanCpuOpt) => cpu_optional(0x00b0),
        (F::Amd600, N::TempWaterIn) => water_in,
        (F::Amd600, N::TempWaterOut) => water_out,
        // Lines 465-476. Both T-sensor addresses are the same header: no
        // row names both.
        (F::Amd800, N::TempCpu) => temperature("temp/cpu", "CPU", 0x0030),
        (F::Amd800, N::TempCpuPackage) => temperature("temp/cpu-package", "CPU Package", 0x0031),
        (F::Amd800, N::TempMb) => temperature("temp/motherboard", "Motherboard", 0x0032),
        (F::Amd800, N::TempVrm) => temperature("temp/vrm", "VRM", 0x0033),
        (F::Amd800, N::TempTSensor) => input("temp/t-sensor", "T Sensor", 0x0036),
        (F::Amd800, N::TempTSensorAlt) => input("temp/t-sensor", "T Sensor", 0x0035),
        (F::Amd800, N::FanCpuOpt) => cpu_optional(0x00b0),
        // Lines 477-487.
        (F::Intel100, N::TempChipset) => chipset,
        (F::Intel100, N::TempVrm) => vrm,
        (F::Intel100, N::TempTSensor) => t_sensor,
        (F::Intel100, N::FanWaterPump) => water_pump(0x00bc),
        (F::Intel100, N::CurrCpu) => CPU_CURRENT_AT_F4,
        (F::Intel100, N::VoltageCpu) => CPU_CORE_AT_A2,
        // Lines 488-498.
        (F::Intel300, N::TempVrm) => vrm,
        (F::Intel300, N::TempChipset) => chipset,
        (F::Intel300, N::TempTSensor) => t_sensor,
        (F::Intel300, N::TempWaterIn) => water_in,
        (F::Intel300, N::TempWaterOut) => water_out,
        (F::Intel300, N::FanCpuOpt) => cpu_optional(0x00b0),
        // Lines 499-507.
        (F::Intel370, N::TempChipset) => chipset,
        (F::Intel370, N::TempTSensor) => t_sensor,
        (F::Intel370, N::FanCpuOpt) => cpu_optional(0x00bc),
        (F::Intel370, N::FanWaterPump) => water_pump(0x00be),
        // Lines 508-520.
        (F::Intel400, N::TempChipset) => chipset,
        (F::Intel400, N::TempTSensor) => t_sensor,
        (F::Intel400, N::TempVrm) => vrm,
        (F::Intel400, N::FanCpuOpt) => cpu_optional(0x00b0),
        (F::Intel400, N::FanWaterFlow) => flow(0x00be),
        (F::Intel400, N::CurrCpu) => CPU_CURRENT_AT_F4,
        (F::Intel400, N::TempWaterIn) => water_in,
        (F::Intel400, N::TempWaterOut) => water_out,
        // Lines 521-531.
        (F::Intel600, N::TempTSensor) => t_sensor,
        (F::Intel600, N::TempVrm) => vrm,
        (F::Intel600, N::TempWaterIn) => water_in,
        (F::Intel600, N::TempWaterOut) => water_out,
        (F::Intel600, N::TempWaterBlockIn) => {
            input("temp/water-block-in", "Water Block In", 0x0102)
        }
        (F::Intel600, N::FanWaterFlow) => flow(0x00be),
        // Lines 532-548. The flow's factor of 1/42 is litres per minute,
        // its kind litres per hour: offered as the count until a record
        // shows which holds (ADR-0181).
        (F::Intel700, N::TempVrm) => temperature("temp/vrm", "VRM", 0x0033),
        (F::Intel700, N::FanCpuOpt) => cpu_optional(0x00b0),
        (F::Intel700, N::TempTSensor) => input("temp/t-sensor", "T Sensor", 0x0109),
        (F::Intel700, N::TempTSensor2) => input("temp/t-sensor-2", "T Sensor 2", 0x0105),
        (F::Intel700, N::TempWaterIn) => water_in,
        (F::Intel700, N::TempWaterOut) => water_out,
        (F::Intel700, N::FanWaterFlow) => Source {
            key: "count/water-flow",
            name: "Water Flow (count)",
            kind: Kind::Count,
            register: 0x00bc,
            format: Format::Word { factor: 1.0 },
        },
        // Lines 549-556.
        (F::Intel800, N::TempVrm) => temperature("temp/vrm", "VRM", 0x0033),
        (F::Intel800, N::TempTSensor) => input("temp/t-sensor", "T Sensor", 0x010c),
        _ => return None,
    })
}

/// One row of the table: the models it is for, their family, and what of
/// the family's map they have.
struct Row {
    /// The template's model keys, as `super::board::model_of` gives them.
    models: &'static [&'static str],
    family: Family,
    sensors: &'static [Named],
}

const fn row(models: &'static [&'static str], family: Family, sensors: &'static [Named]) -> Row {
    Row {
        models,
        family,
        sensors,
    }
}

/// The ASUS rows of the template's table, in its order (lines 21-341).
static ROWS: &[Row] = {
    use Family as F;
    use Named as N;
    &[
        row(
            &["ROG_STRIX_B850_E_GAMING_WIFI"],
            F::Amd800,
            &[N::TempCpuPackage, N::TempVrm, N::TempTSensorAlt],
        ),
        row(
            &["ROG_CROSSHAIR_X870E_DARK_HERO"],
            F::Amd800,
            &[N::TempTSensor],
        ),
        row(
            &["ROG_CROSSHAIR_X870E_HERO_BTF"],
            F::Amd800,
            &[
                N::TempCpu,
                N::TempCpuPackage,
                N::TempMb,
                N::TempVrm,
                N::TempTSensor,
                N::FanCpuOpt,
            ],
        ),
        row(
            &["ROG_CROSSHAIR_X870E_HERO"],
            F::Amd800,
            &[
                N::TempCpu,
                N::TempCpuPackage,
                N::TempMb,
                N::TempVrm,
                N::TempTSensor,
                N::FanCpuOpt,
            ],
        ),
        row(
            &["TUF_GAMING_X870_PLUS_WIFI"],
            F::Amd800,
            &[N::TempVrm, N::FanCpuOpt],
        ),
        row(
            &["ROG_STRIX_X870E_E_GAMING_WIFI"],
            F::Amd800,
            &[
                N::TempCpu,
                N::TempCpuPackage,
                N::TempMb,
                N::TempVrm,
                N::FanCpuOpt,
            ],
        ),
        // The template names the VRM twice (lines 62-63): one register,
        // one sensor (ADR-0181).
        row(
            &["PRIME_X470_PRO"],
            F::Amd400,
            &[
                N::TempChipset,
                N::TempCpu,
                N::TempMb,
                N::TempVrm,
                N::FanCpuOpt,
                N::CurrCpu,
                N::VoltageCpu,
            ],
        ),
        row(
            &["PRIME_X570_PRO"],
            F::Amd500,
            &[
                N::TempChipset,
                N::TempCpu,
                N::TempMb,
                N::TempVrm,
                N::TempTSensor,
                N::FanChipset,
            ],
        ),
        row(
            &["PROART_X570_CREATOR_WIFI"],
            F::Amd500,
            &[
                N::TempChipset,
                N::TempCpu,
                N::TempMb,
                N::TempVrm,
                N::TempTSensor,
                N::FanCpuOpt,
                N::CurrCpu,
                N::VoltageCpu,
            ],
        ),
        row(
            &["PRO_WS_X570_ACE"],
            F::Amd500,
            &[
                N::TempChipset,
                N::TempCpu,
                N::TempMb,
                N::TempVrm,
                N::FanChipset,
                N::CurrCpu,
                N::VoltageCpu,
            ],
        ),
        row(
            &[
                "ROG_CROSSHAIR_VIII_HERO",
                "ROG_CROSSHAIR_VIII_HERO_WIFI",
                "ROG_CROSSHAIR_VIII_FORMULA",
            ],
            F::Amd500,
            &[
                N::TempChipset,
                N::TempCpu,
                N::TempMb,
                N::TempTSensor,
                N::TempVrm,
                N::TempWaterIn,
                N::TempWaterOut,
                N::FanCpuOpt,
                N::FanChipset,
                N::FanWaterFlow,
                N::CurrCpu,
                N::VoltageCpu,
            ],
        ),
        row(
            &["ROG_CROSSHAIR_X670E_EXTREME"],
            F::Amd600,
            &[N::TempWaterIn, N::TempWaterOut, N::FanCpuOpt],
        ),
        row(
            &["ROG_CROSSHAIR_X670E_HERO"],
            F::Amd600,
            &[N::TempWaterIn, N::TempWaterOut, N::FanCpuOpt],
        ),
        row(
            &["ROG_CROSSHAIR_X670E_GENE"],
            F::Amd600,
            &[N::TempWaterIn, N::TempWaterOut, N::FanCpuOpt],
        ),
        row(
            &["ROG_STRIX_X670E_E_GAMING_WIFI"],
            F::Amd600,
            &[N::TempWaterIn, N::TempWaterOut, N::FanCpuOpt],
        ),
        row(
            &["ROG_STRIX_X670E_F_GAMING_WIFI"],
            F::Amd600,
            &[N::TempWaterIn, N::TempWaterOut, N::FanCpuOpt],
        ),
        row(
            &["ROG_CROSSHAIR_VIII_DARK_HERO"],
            F::Amd500,
            &[
                N::TempChipset,
                N::TempCpu,
                N::TempMb,
                N::TempTSensor,
                N::TempVrm,
                N::TempWaterIn,
                N::TempWaterOut,
                N::FanCpuOpt,
                N::FanWaterFlow,
                N::CurrCpu,
                N::VoltageCpu,
            ],
        ),
        row(
            &["ROG_CROSSHAIR_VIII_IMPACT"],
            F::Amd500,
            &[
                N::TempChipset,
                N::TempCpu,
                N::TempMb,
                N::TempTSensor,
                N::TempVrm,
                N::FanChipset,
                N::CurrCpu,
                N::VoltageCpu,
            ],
        ),
        row(
            &["ROG_STRIX_B550_E_GAMING"],
            F::Amd500,
            &[
                N::TempChipset,
                N::TempCpu,
                N::TempMb,
                N::TempTSensor,
                N::TempVrm,
                N::FanCpuOpt,
            ],
        ),
        row(
            &["ROG_STRIX_B550_I_GAMING"],
            F::Amd500,
            &[
                N::TempChipset,
                N::TempCpu,
                N::TempMb,
                N::TempTSensor,
                N::TempVrm,
                N::FanVrmHs,
                N::CurrCpu,
                N::VoltageCpu,
            ],
        ),
        row(
            &["ROG_STRIX_X570_E_GAMING"],
            F::Amd500,
            &[
                N::TempChipset,
                N::TempCpu,
                N::TempMb,
                N::TempTSensor,
                N::TempVrm,
                N::FanChipset,
                N::CurrCpu,
                N::VoltageCpu,
            ],
        ),
        row(
            &["ROG_STRIX_X570_E_GAMING_WIFI_II"],
            F::Amd500,
            &[
                N::TempChipset,
                N::TempCpu,
                N::TempMb,
                N::TempTSensor,
                N::TempVrm,
            ],
        ),
        row(
            &["ROG_STRIX_X570_F_GAMING"],
            F::Amd500,
            &[
                N::TempChipset,
                N::TempCpu,
                N::TempMb,
                N::TempTSensor,
                N::FanChipset,
            ],
        ),
        row(
            &["ROG_STRIX_X570_I_GAMING"],
            F::Amd500,
            &[
                N::TempTSensor,
                N::FanVrmHs,
                N::FanChipset,
                N::CurrCpu,
                N::VoltageCpu,
                N::TempChipset,
                N::TempVrm,
            ],
        ),
        row(
            &["ROG_STRIX_Z370_G_GAMING"],
            F::Intel370,
            &[
                N::TempChipset,
                N::TempTSensor,
                N::FanCpuOpt,
                N::FanWaterPump,
            ],
        ),
        row(
            &["ROG_STRIX_Z390_E_GAMING"],
            F::Intel300,
            &[N::TempVrm, N::TempChipset, N::TempTSensor, N::FanCpuOpt],
        ),
        row(
            &["ROG_STRIX_Z390_F_GAMING"],
            F::Intel300,
            &[N::TempVrm, N::TempChipset, N::TempTSensor, N::FanCpuOpt],
        ),
        row(
            &["ROG_STRIX_Z390_I_GAMING"],
            F::Intel300,
            &[N::TempVrm, N::TempChipset, N::TempTSensor],
        ),
        row(
            &["ROG_MAXIMUS_XI_FORMULA"],
            F::Intel300,
            &[
                N::TempVrm,
                N::TempChipset,
                N::TempWaterIn,
                N::TempWaterOut,
                N::TempTSensor,
                N::FanCpuOpt,
            ],
        ),
        row(
            &["ROG_MAXIMUS_XII_Z490_FORMULA"],
            F::Intel400,
            &[
                N::TempTSensor,
                N::TempVrm,
                N::TempWaterIn,
                N::TempWaterOut,
                N::FanWaterFlow,
            ],
        ),
        row(
            &["ROG_STRIX_Z690_A_GAMING_WIFI_D4"],
            F::Intel600,
            &[N::TempTSensor, N::TempVrm],
        ),
        row(
            &["ROG_STRIX_Z690_G_GAMING_WIFI"],
            F::Intel600,
            &[N::TempTSensor, N::TempVrm],
        ),
        row(
            &["ROG_MAXIMUS_Z690_HERO"],
            F::Intel600,
            &[
                N::TempTSensor,
                N::TempWaterIn,
                N::TempWaterOut,
                N::FanWaterFlow,
            ],
        ),
        row(
            &["ROG_MAXIMUS_Z690_FORMULA"],
            F::Intel600,
            &[
                N::TempTSensor,
                N::TempVrm,
                N::TempWaterIn,
                N::TempWaterOut,
                N::TempWaterBlockIn,
                N::FanWaterFlow,
            ],
        ),
        row(
            &["ROG_MAXIMUS_Z690_EXTREME_GLACIAL"],
            F::Intel600,
            &[
                N::TempVrm,
                N::TempWaterIn,
                N::TempWaterOut,
                N::TempWaterBlockIn,
                N::FanWaterFlow,
            ],
        ),
        row(
            &["ROG_MAXIMUS_Z790_HERO"],
            F::Intel700,
            &[
                N::TempVrm,
                N::TempTSensor,
                N::TempWaterIn,
                N::TempWaterOut,
                N::FanWaterFlow,
                N::FanCpuOpt,
            ],
        ),
        row(
            &["ROG_MAXIMUS_Z790_DARK_HERO"],
            F::Intel700,
            &[
                N::TempVrm,
                N::FanCpuOpt,
                N::TempTSensor,
                N::TempWaterIn,
                N::TempWaterOut,
                N::FanWaterFlow,
            ],
        ),
        row(
            &["Z170_A"],
            F::Intel100,
            &[
                N::TempTSensor,
                N::TempChipset,
                N::FanWaterPump,
                N::CurrCpu,
                N::VoltageCpu,
            ],
        ),
        row(
            &["Z170_PRO_GAMING"],
            F::Intel100,
            &[N::TempChipset, N::TempVrm, N::TempTSensor],
        ),
        row(
            &["PRIME_Z690_A"],
            F::Intel600,
            &[N::TempTSensor, N::TempVrm],
        ),
        row(
            &["ROG_STRIX_Z790_I_GAMING_WIFI"],
            F::Intel700,
            &[N::TempTSensor, N::TempTSensor2],
        ),
        row(
            &["ROG_STRIX_Z790_E_GAMING_WIFI"],
            F::Intel700,
            &[N::TempWaterIn],
        ),
        row(
            &["ROG_STRIX_Z790_E_GAMING_WIFI_II"],
            F::Intel700,
            &[N::TempTSensor, N::TempVrm, N::FanCpuOpt],
        ),
        row(
            &["ROG_STRIX_Z890_E_GAMING_WIFI"],
            F::Intel800,
            &[N::TempTSensor, N::TempVrm],
        ),
        row(
            &["ROG_MAXIMUS_Z790_FORMULA"],
            F::Intel700,
            &[N::TempWaterIn, N::TempWaterOut],
        ),
        row(
            &["ROG_MAXIMUS_XII_HERO_WIFI"],
            F::Intel400,
            &[
                N::TempTSensor,
                N::TempChipset,
                N::TempVrm,
                N::TempWaterIn,
                N::TempWaterOut,
                N::CurrCpu,
                N::FanCpuOpt,
                N::FanWaterFlow,
            ],
        ),
        row(
            &["ROG_STRIX_X870_I_GAMING_WIFI"],
            F::Amd800,
            &[N::TempCpu, N::TempCpuPackage, N::TempMb, N::TempVrm],
        ),
    ]
};

/// The maker every row is for.
const MAKER: &str = "ASUS";

/// A sensor of a listed board, as the service offers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sensor {
    /// The end of its identifier, by what it measures: `temp/vrm`,
    /// `fan/cpu-optional`, `flow/water`. Not an index, so a row that gains
    /// a sensor renumbers nothing (ADR-0181).
    pub key: &'static str,
    /// Its name, as the template gives it.
    pub name: &'static str,
    /// What it measures.
    pub kind: Kind,
}

/// A board the table lists: its model, its family and its sensors.
#[derive(Debug, Clone, PartialEq)]
pub struct Board {
    model: &'static str,
    family: Family,
    /// Sorted by register, and so by bank (line 569).
    sources: Vec<Source>,
}

impl Board {
    /// The template's key of the model: `ROG_CROSSHAIR_VIII_HERO`.
    #[must_use]
    pub fn model(&self) -> &'static str {
        self.model
    }

    /// Its family.
    #[must_use]
    pub fn family(&self) -> Family {
        self.family
    }

    /// Its sensors, in the order [`Ec::read`] gives their values.
    #[must_use]
    pub fn sensors(&self) -> Vec<Sensor> {
        self.sources
            .iter()
            .map(|source| Sensor {
                key: source.key,
                name: source.name,
                kind: source.kind,
            })
            .collect()
    }

    /// Every register a cycle reads, in order: bank 0 before bank 1.
    fn registers(&self) -> Vec<u16> {
        self.sources
            .iter()
            .flat_map(|source| (0..source.size()).map(move |offset| source.register + offset))
            .collect()
    }

    /// The values a cycle's bytes stand for, in [`Self::sensors`]' order.
    fn values(&self, bytes: &[u8]) -> Vec<Option<f64>> {
        let mut at = 0;
        self.sources
            .iter()
            .map(|source| {
                let size = usize::from(source.size());
                let value = bytes
                    .get(at..at + size)
                    .and_then(|bytes| source.value(bytes));
                at += size;
                value
            })
            .collect()
    }
}

/// The board the firmware names, where the table lists it - matched as the
/// template matches it, the whole name without regard to case
/// (`Identification.cs`, `GetModel`) - and its maker is ASUS. `None`
/// everywhere else: nothing of this module is to touch such a board.
///
/// `maker` and `product` are the firmware's baseboard strings (SMBIOS type
/// 2). Touches no hardware.
#[must_use]
pub fn listed(maker: Option<&str>, product: Option<&str>) -> Option<Board> {
    if maker.and_then(maker_of) != Some(MAKER) {
        return None;
    }
    let model = product.and_then(model_of)?;
    let row = ROWS.iter().find(|row| row.models.contains(&model))?;
    let mut sources: Vec<Source> = Vec::new();
    for named in row.sensors {
        if let Some(source) = source(row.family, *named)
            && !sources.iter().any(|kept| kept.key == source.key)
        {
            sources.push(source);
        }
    }
    sources.sort_by_key(|source| source.register);
    Some(Board {
        model,
        family: row.family,
        sources,
    })
}

/// Every model the table lists, for the documentation and the tests.
pub fn listed_models() -> impl Iterator<Item = &'static str> {
    ROWS.iter().flat_map(|row| row.models.iter().copied())
}

// --- The channel -------------------------------------------------------------

/// The data register, `EC_DATA`.
const DATA_PORT: u8 = 0x62;
/// The command register when written, the status register `EC_SC` when
/// read.
const COMMAND_PORT: u8 = 0x66;
/// `OBF`: a byte waits for the host in the output buffer.
const OUTPUT_FULL: u8 = 0x01;
/// `IBF`: the EC has not yet taken the last byte written.
const INPUT_FULL: u8 = 0x02;
/// The register that selects the bank.
const BANK_REGISTER: u8 = 0xFF;

/// How often the status is asked at once before each further ask waits a
/// pause.
const SPINS: u32 = 16;
/// How many asks after a pause each before a wait has run out: about 50 ms
/// where a pause is a millisecond, more where Windows' timer is coarse - the
/// template's patience (`WindowsEmbeddedControllerIO.cs`, lines 26 and
/// 163-173: fifty asks a millisecond apart). Nothing has been measured on a
/// listed board, so no tighter bound than the template's.
const PAUSES: u32 = 50;

/// Failed cycles in a row after which the EC is not read again in this run
/// (ADR-0181). A lock another program holds is not one.
pub const FAILED_CYCLES_BEFORE_STOP: u32 = 5;

/// How often a bank is written back before the reading stops.
const PUT_BACK_ATTEMPTS: u32 = 3;

/// The only two commands this module sends (ACPI specification, chapter 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    /// `RD_EC`.
    Read = 0x80,
    /// `WR_EC`, only ever for the bank register.
    Write = 0x81,
}

/// What a wait was for, when it ran out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// A byte stayed in the output buffer that this cycle did not ask for -
    /// somebody else's answer, not taken.
    Pending,
    /// The EC did not take a byte written to it.
    Input,
    /// The EC did not answer a read.
    Output,
}

impl Stage {
    /// A language-neutral code, for the log.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Input => "input",
            Self::Output => "output",
        }
    }
}

/// Why a transaction did not complete.
#[derive(Debug)]
pub enum Fault {
    /// A wait ran out.
    NoAnswer(Stage),
    /// The module's call failed.
    Port(HwError),
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoAnswer(stage) => write!(f, "the EC did not answer ({})", stage.code()),
            Self::Port(error) => write!(f, "{error}"),
        }
    }
}

impl From<HwError> for Fault {
    fn from(error: HwError) -> Self {
        Self::Port(error)
    }
}

/// The two ports, the lock, and a pause: what a cycle needs of the machine.
///
/// Private to this module, and taking a [`Command`] rather than a byte for
/// the command register, so that nothing outside can send anything through
/// it.
trait Ports: Send {
    /// Takes the EC's lock; `None` for a constructed EC that has none.
    fn acquire(&mut self, timeout: Duration) -> Result<Option<BusLock>, HwError>;
    /// Reads the status register.
    fn status(&mut self) -> Result<u8, HwError>;
    /// Reads the data register.
    fn read_data(&mut self) -> Result<u8, HwError>;
    /// Writes a command.
    fn command(&mut self, command: Command) -> Result<(), HwError>;
    /// Writes a byte to the data register.
    fn write_data(&mut self, byte: u8) -> Result<(), HwError>;
    /// Waits a little between two asks of the status.
    fn pause(&mut self);
}

/// The transactions, over [`Ports`].
struct Channel<'a> {
    ports: &'a mut dyn Ports,
}

impl Channel<'_> {
    /// Asks the status until `ready` holds, [`SPINS`] times at once and then
    /// [`PAUSES`] times a pause apart.
    fn wait(&mut self, ready: fn(u8) -> bool, stage: Stage) -> Result<(), Fault> {
        for ask in 0..SPINS + PAUSES {
            if ask >= SPINS {
                self.ports.pause();
            }
            if ready(self.ports.status()?) {
                return Ok(());
            }
        }
        Err(Fault::NoAnswer(stage))
    }

    /// Waits until nobody's byte is in the output buffer and the EC has
    /// taken the last byte written: the start of every transaction.
    fn wait_for_turn(&mut self) -> Result<(), Fault> {
        self.wait(|status| status & OUTPUT_FULL == 0, Stage::Pending)?;
        self.wait_input_taken()
    }

    fn wait_input_taken(&mut self) -> Result<(), Fault> {
        self.wait(|status| status & INPUT_FULL == 0, Stage::Input)
    }

    /// `RD_EC`: one byte of the bank selected.
    fn read(&mut self, address: u8) -> Result<u8, Fault> {
        self.wait_for_turn()?;
        self.ports.command(Command::Read)?;
        self.wait_input_taken()?;
        self.ports.write_data(address)?;
        self.wait(|status| status & OUTPUT_FULL != 0, Stage::Output)?;
        Ok(self.ports.read_data()?)
    }

    /// `WR_EC` to the bank register, the one write there is.
    fn select_bank(&mut self, bank: u8) -> Result<(), Fault> {
        self.wait_for_turn()?;
        self.ports.command(Command::Write)?;
        self.wait_input_taken()?;
        self.ports.write_data(BANK_REGISTER)?;
        self.wait_input_taken()?;
        self.ports.write_data(bank)?;
        self.wait_input_taken()
    }
}

/// Why a cycle gave no values.
#[derive(Debug)]
enum CycleFault {
    /// A transaction did not complete; the bank, where it was changed, is
    /// back.
    Failed(Fault),
    /// The bank found could not be put back.
    BankLeft { bank: u8, fault: Fault },
}

/// What a cycle read: one byte per register, and the bank it found.
struct Cycle {
    bytes: Vec<u8>,
    found_bank: u8,
}

/// Reads `registers` - sorted, so bank 0 before bank 1 - and puts the bank
/// back. The lock is the caller's.
fn cycle(ports: &mut dyn Ports, registers: &[u16]) -> Result<Cycle, CycleFault> {
    let mut channel = Channel { ports };
    let found_bank = channel.read(BANK_REGISTER).map_err(CycleFault::Failed)?;
    // The bank selected now; `None` once a switch failed half way and nobody
    // can say.
    let mut bank = Some(found_bank);
    let mut bytes = Vec::with_capacity(registers.len());
    let mut failure = None;
    for register in registers {
        let [wanted, address] = register.to_be_bytes();
        if bank != Some(wanted) {
            if let Err(fault) = channel.select_bank(wanted) {
                bank = None;
                failure = Some(fault);
                break;
            }
            bank = Some(wanted);
        }
        match channel.read(address) {
            Ok(byte) => bytes.push(byte),
            Err(fault) => {
                failure = Some(fault);
                break;
            }
        }
    }
    if bank != Some(found_bank) {
        let mut put_back = channel.select_bank(found_bank);
        for _ in 1..PUT_BACK_ATTEMPTS {
            if put_back.is_ok() {
                break;
            }
            put_back = channel.select_bank(found_bank);
        }
        if let Err(fault) = put_back {
            return Err(CycleFault::BankLeft {
                bank: found_bank,
                fault,
            });
        }
    }
    match failure {
        Some(fault) => Err(CycleFault::Failed(fault)),
        None => Ok(Cycle { bytes, found_bank }),
    }
}

// --- The reader --------------------------------------------------------------

/// Why the EC is not read any more in this run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// [`FAILED_CYCLES_BEFORE_STOP`] cycles in a row did not complete.
    NoAnswer,
    /// The bank found could not be put back: the EC is left on another bank,
    /// and nothing more is sent to it.
    BankNotRestored {
        /// The bank that should have been put back.
        bank: u8,
    },
}

impl Stop {
    /// A language-neutral code, for `system.info` and the log.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::NoAnswer => "no_answer",
            Self::BankNotRestored { .. } => "bank_not_restored",
        }
    }
}

/// Why a cycle gave no values.
#[derive(Debug, thiserror::Error)]
pub enum EcError {
    /// The lock could not be taken: nothing was sent to the EC.
    #[error(transparent)]
    Lock(HwError),
    /// A transaction did not complete; counted towards a stop.
    #[error("{0}")]
    Failed(Fault),
    /// The EC is not read any more in this run; nothing was sent.
    #[error("the embedded controller is not read any more ({})", .0.code())]
    Stopped(Stop),
}

/// What one cycle gave.
#[derive(Debug, Clone, PartialEq)]
pub struct Values {
    /// One per sensor, in [`Board::sensors`]' order; `None` where a sensor
    /// reads its blank value.
    pub values: Vec<Option<f64>>,
    /// The bank the cycle found selected: other than 0 is a sign that
    /// somebody else - the firmware - was using the EC
    /// (`WindowsEmbeddedControllerIO.cs`, line 52).
    pub found_bank: u8,
}

/// The PawnIO module `LpcACPIEC`, loaded.
struct Module {
    executor: Executor<'static>,
}

impl Module {
    fn read_port(&mut self, port: u8) -> Result<u8, HwError> {
        let mut out = [0u64; 1];
        let written = self
            .executor
            .execute("ioctl_pio_read", &[u64::from(port)], &mut out)?;
        if written < 1 {
            return Err(HwError::Access(
                "ioctl_pio_read gave nothing back".to_owned(),
            ));
        }
        Ok(out[0].to_le_bytes()[0])
    }

    fn write_port(&mut self, port: u8, byte: u8) -> Result<(), HwError> {
        self.executor.execute(
            "ioctl_pio_write",
            &[u64::from(port), u64::from(byte)],
            &mut [],
        )?;
        Ok(())
    }
}

impl Ports for Module {
    fn acquire(&mut self, timeout: Duration) -> Result<Option<BusLock>, HwError> {
        BusLock::acquire_ec(timeout).map(Some)
    }

    fn status(&mut self) -> Result<u8, HwError> {
        self.read_port(COMMAND_PORT)
    }

    fn read_data(&mut self) -> Result<u8, HwError> {
        self.read_port(DATA_PORT)
    }

    fn command(&mut self, command: Command) -> Result<(), HwError> {
        self.write_port(COMMAND_PORT, command as u8)
    }

    fn write_data(&mut self, byte: u8) -> Result<(), HwError> {
        self.write_port(DATA_PORT, byte)
    }

    fn pause(&mut self) {
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// A listed board's EC with its module loaded (ADR-0181).
pub struct Ec {
    ports: Box<dyn Ports>,
    board: Board,
    registers: Vec<u16>,
    failed_in_a_row: u32,
    stopped: Option<Stop>,
    module_source: Option<ModuleSource>,
}

impl std::fmt::Debug for Ec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ec")
            .field("board", &self.board.model)
            .field("failed_in_a_row", &self.failed_in_a_row)
            .field("stopped", &self.stopped)
            .finish_non_exhaustive()
    }
}

impl Ec {
    /// Loads the module for a listed board. Sends nothing to the EC: the
    /// module's `main` does nothing (`LpcACPIEC.p`, lines 65-67).
    ///
    /// # Errors
    ///
    /// [`HwError::Hresult`] when no executor can be opened or the module will
    /// not load; what [`modules::Module::resolve`] reports when the blob
    /// cannot be had.
    pub fn open(library: &'static Library, board: Board) -> Result<Self, HwError> {
        let mut executor = library.open_executor()?;
        let (blob, module_source) = modules::LPC_ACPI_EC.resolve()?;
        executor.load_module(&blob)?;
        Ok(Self::over(
            Box::new(Module { executor }),
            board,
            Some(module_source),
        ))
    }

    fn over(ports: Box<dyn Ports>, board: Board, module_source: Option<ModuleSource>) -> Self {
        let registers = board.registers();
        Self {
            ports,
            board,
            registers,
            failed_in_a_row: 0,
            stopped: None,
            module_source,
        }
    }

    /// The board it reads.
    #[must_use]
    pub fn board(&self) -> &Board {
        &self.board
    }

    /// Where the module's blob came from.
    #[must_use]
    pub fn module_source(&self) -> Option<&ModuleSource> {
        self.module_source.as_ref()
    }

    /// Why the EC is not read any more, where it is not.
    #[must_use]
    pub fn stopped(&self) -> Option<Stop> {
        self.stopped
    }

    /// One cycle: the lock for at most `timeout`, every register of the
    /// board's sensors, the bank put back.
    ///
    /// A cycle that does not complete gives no values at all - its readings
    /// are missing, never the last ones (ADR-0117) - and
    /// [`FAILED_CYCLES_BEFORE_STOP`] of them in a row stop the reading for
    /// the run, as does a bank that cannot be put back. A lock another
    /// program holds sends nothing and counts towards nothing.
    ///
    /// # Errors
    ///
    /// [`EcError::Stopped`] once the reading has stopped for the run,
    /// [`EcError::Lock`] with what [`BusLock::acquire_ec`] gives up with, and
    /// [`EcError::Failed`] when a transaction does not complete or the bank
    /// cannot be put back.
    pub fn read(&mut self, timeout: Duration) -> Result<Values, EcError> {
        let registers = std::mem::take(&mut self.registers);
        let outcome = self.run(&registers, timeout);
        self.registers = registers;
        let cycle = outcome?;
        Ok(Values {
            values: self.board.values(&cycle.bytes),
            found_bank: cycle.found_bank,
        })
    }

    /// Every register of banks 0 and 1 but the bank register itself, for
    /// the diagnostic report (ADR-0181): the first record of such a board.
    /// Under the same rules as [`Self::read`].
    ///
    /// # Errors
    ///
    /// As [`Self::read`].
    pub fn dump(&mut self, timeout: Duration) -> Result<Vec<u8>, EcError> {
        let registers: Vec<u16> = (0x000..0x0FF).chain(0x100..0x1FF).collect();
        self.run(&registers, timeout).map(|cycle| cycle.bytes)
    }

    fn run(&mut self, registers: &[u16], timeout: Duration) -> Result<Cycle, EcError> {
        if let Some(stop) = self.stopped {
            return Err(EcError::Stopped(stop));
        }
        let _lock = self.ports.acquire(timeout).map_err(EcError::Lock)?;
        match cycle(self.ports.as_mut(), registers) {
            Ok(cycle) => {
                self.failed_in_a_row = 0;
                Ok(cycle)
            }
            Err(CycleFault::Failed(fault)) => {
                self.failed_in_a_row += 1;
                if self.failed_in_a_row >= FAILED_CYCLES_BEFORE_STOP {
                    self.stopped = Some(Stop::NoAnswer);
                }
                Err(EcError::Failed(fault))
            }
            Err(CycleFault::BankLeft { bank, fault }) => {
                self.stopped = Some(Stop::BankNotRestored { bank });
                Err(EcError::Failed(fault))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- The table -----------------------------------------------------------

    fn asus(product: &str) -> Option<Board> {
        listed(Some("ASUSTeK COMPUTER INC."), Some(product))
    }

    /// The ADR's count: 47 ASUS rows for 49 models, and none of the other
    /// maker's notebook rows.
    #[test]
    fn the_table_has_the_template_s_asus_rows() {
        assert_eq!(ROWS.len(), 47);
        assert_eq!(listed_models().count(), 49);
        let mut models: Vec<&str> = listed_models().collect();
        models.sort_unstable();
        models.dedup();
        assert_eq!(models.len(), 49, "no model in two rows (lines 605-606)");
        assert!(listed_models().all(|model| !model.starts_with("FRA")));
    }

    /// Every model is a key the board identification knows, so each row can
    /// be reached by a firmware's name - and the name it is reached by is the
    /// template's.
    #[test]
    fn every_model_is_one_the_identification_knows() {
        for model in listed_models() {
            let known = super::super::boards::MODELS
                .iter()
                .any(|(_, key)| *key == model);
            assert!(known, "{model} is not a model the firmware's name gives");
        }
    }

    /// Every sensor a row names is in its family's map: the template would
    /// throw at the start otherwise.
    #[test]
    fn every_row_s_sensors_are_in_its_family_s_map() {
        for row in ROWS {
            for named in row.sensors {
                assert!(
                    source(row.family, *named).is_some(),
                    "{:?} has no {named:?}",
                    row.family
                );
            }
        }
    }

    /// Every model is found by the firmware's name for it, as the service
    /// finds it; and on every board one identifier per sensor, registers
    /// ascending and apart, and only the two banks there are.
    #[test]
    fn every_board_is_found_by_its_name_and_its_registers_are_sorted() {
        for model in listed_models() {
            let name = super::super::boards::MODELS
                .iter()
                .find_map(|(text, key)| match text {
                    crate::motherboard::board::Text::Equals(name) if *key == model => Some(*name),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{model} has no name of its own"));
            let board = asus(name).unwrap_or_else(|| panic!("{name} is not listed"));
            assert_eq!(board.model(), model, "{name}");
            let registers = board.registers();
            assert!(
                registers.windows(2).all(|pair| pair[0] < pair[1]),
                "{model}: {registers:x?}"
            );
            assert!(registers.iter().all(|register| register >> 8 <= 1));
            let mut keys: Vec<&str> = board.sensors().iter().map(|sensor| sensor.key).collect();
            let all = keys.len();
            keys.sort_unstable();
            keys.dedup();
            assert_eq!(keys.len(), all, "{model}");
        }
    }

    /// The doubled VRM row of the PRIME X470-PRO is one sensor (ADR-0181).
    #[test]
    fn the_prime_x470_pro_has_one_vrm() {
        let board = asus("PRIME X470-PRO").expect("listed");
        let vrm: Vec<_> = board
            .sensors()
            .into_iter()
            .filter(|sensor| sensor.key == "temp/vrm")
            .collect();
        assert_eq!(vrm.len(), 1);
        assert_eq!(board.sensors().len(), 7);
        assert_eq!(board.family(), Family::Amd400);
    }

    /// The firmware's name, without regard to case, and the maker ASUS.
    #[test]
    fn a_board_is_found_by_its_name_and_its_maker() {
        let board = asus("rog crosshair viii hero (wi-fi)").expect("listed");
        assert_eq!(board.model(), "ROG_CROSSHAIR_VIII_HERO_WIFI");
        assert_eq!(board.family(), Family::Amd500);
        assert_eq!(board.sensors().len(), 12);

        assert!(listed(Some("ASUSTeK Computer Inc."), Some("ROG MAXIMUS Z790 HERO")).is_some());
        // Another maker's board of the same name gets no ASUS map.
        assert!(listed(Some("Micro-Star International"), Some("Z170-A")).is_none());
        assert!(listed(None, Some("Z170-A")).is_none());
        // The test machine's and the second desktop's boards are older than
        // the oldest family.
        assert!(asus("P8Z77-I DELUXE").is_none());
        assert!(asus("H87M-PRO").is_none());
        assert!(listed(Some("ASUSTeK COMPUTER INC."), None).is_none());
    }

    /// The flow: litres per hour where factor and unit agree, the count on
    /// the Intel 700 family (ADR-0181).
    #[test]
    fn the_flow_is_litres_per_hour_or_the_count() {
        let amd = asus("ROG CROSSHAIR VIII DARK HERO").expect("listed");
        let flow = amd
            .sensors()
            .into_iter()
            .find(|sensor| sensor.key == "flow/water")
            .expect("a flow");
        assert_eq!(flow.kind, Kind::Flow);

        let intel = asus("ROG MAXIMUS Z790 HERO").expect("listed");
        let sensors = intel.sensors();
        assert!(sensors.iter().all(|sensor| sensor.kind != Kind::Flow));
        let count = sensors
            .iter()
            .find(|sensor| sensor.key == "count/water-flow")
            .expect("the count");
        assert_eq!(count.kind, Kind::Count);
    }

    /// The conversions by size and kind (lines 636-648).
    #[test]
    fn each_kind_is_converted_as_the_template_converts_it() {
        let close = |a: Option<f64>, b: f64| a.is_some_and(|a| (a - b).abs() < 1e-9);
        // A temperature is a signed byte.
        let vrm = source(Family::Amd500, Named::TempVrm).expect("mapped");
        assert!(close(vrm.value(&[0x2d]), 45.0));
        assert!(close(vrm.value(&[0xfb]), -5.0));
        // -40 is a reading where the source has no blank ...
        assert!(close(vrm.value(&[0xd8]), -40.0));
        // ... and nothing connected where it has.
        let t_sensor = source(Family::Amd500, Named::TempTSensor).expect("mapped");
        assert_eq!(t_sensor.value(&[0xd8]), None);
        assert!(close(t_sensor.value(&[0x1e]), 30.0));
        // A speed is two bytes, most significant first.
        let fan = source(Family::Amd500, Named::FanCpuOpt).expect("mapped");
        assert!(close(fan.value(&[0x04, 0xb0]), 1200.0));
        // The voltage is millivolts.
        let core = source(Family::Amd500, Named::VoltageCpu).expect("mapped");
        assert!(close(core.value(&[0x04, 0xd8]), 1.24));
        // The current is a byte without a sign.
        let current = source(Family::Amd500, Named::CurrCpu).expect("mapped");
        assert!(close(current.value(&[0xc8]), 200.0));
        // The flow: 42 pulses are a litre a minute, sixty an hour.
        let flow = source(Family::Amd500, Named::FanWaterFlow).expect("mapped");
        assert!(close(flow.value(&[0x00, 42]), 60.0));
        let count = source(Family::Intel700, Named::FanWaterFlow).expect("mapped");
        assert!(close(count.value(&[0x01, 0x00]), 256.0));
    }

    // --- The constructed EC --------------------------------------------------

    /// What went over the ports, in order.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Event {
        Command(u8),
        Data(u8),
        Read(u8),
    }

    /// Where a byte written goes next.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Expect {
        Command,
        ReadAddress,
        WriteAddress,
        WriteValue(u8),
    }

    /// An EC as chapter 12 describes it, with two banks and a few ways to
    /// misbehave; it notes every rule of the handshake a caller breaks.
    struct Constructed {
        banks: [[u8; 256]; 2],
        bank: u8,
        expect: Expect,
        /// Asks of the status for which `IBF` still shows after a write.
        busy_for: u32,
        busy: u32,
        /// A byte in the output buffer.
        output: Option<u8>,
        /// Whether the EC answers a read at all.
        answers: bool,
        /// Whether it takes a byte written at all - from the `n`th write on.
        takes_from: Option<usize>,
        /// The lock is held by another program.
        lock_busy: bool,
        log: Vec<Event>,
        broken: Vec<String>,
        pauses: u32,
        writes: usize,
        acquired: u32,
    }

    impl Constructed {
        fn new() -> Self {
            let mut banks = [[0u8; 256]; 2];
            for (registers, mark) in banks.iter_mut().zip([0x00, 0x80]) {
                for (address, byte) in registers.iter_mut().enumerate() {
                    *byte = u8::try_from(address).unwrap_or(0) ^ mark;
                }
            }
            Self {
                banks,
                bank: 0,
                expect: Expect::Command,
                busy_for: 2,
                busy: 0,
                output: None,
                answers: true,
                takes_from: None,
                lock_busy: false,
                log: Vec::new(),
                broken: Vec::new(),
                pauses: 0,
                writes: 0,
                acquired: 0,
            }
        }

        fn set(&mut self, register: u16, byte: u8) {
            let [bank, address] = register.to_be_bytes();
            self.banks[usize::from(bank)][usize::from(address)] = byte;
        }

        fn wrote(&mut self) {
            self.writes += 1;
            if self.busy > 0 {
                self.broken
                    .push(format!("written with IBF set: {:?}", self.log.last()));
            }
            self.busy = if self.takes_from.is_some_and(|from| self.writes >= from) {
                u32::MAX
            } else {
                self.busy_for
            };
        }

        fn register(&self, address: u8) -> u8 {
            if address == BANK_REGISTER {
                self.bank
            } else {
                self.banks[usize::from(self.bank % 2)][usize::from(address)]
            }
        }

        fn commands(&self) -> Vec<u8> {
            self.log
                .iter()
                .filter_map(|event| match event {
                    Event::Command(byte) => Some(*byte),
                    _ => None,
                })
                .collect()
        }

        /// The bank values written, in order.
        fn banks_written(&self) -> Vec<u8> {
            let mut written = Vec::new();
            for (at, event) in self.log.iter().enumerate() {
                if *event == Event::Command(Command::Write as u8)
                    && let Some(Event::Data(value)) = self.log.get(at + 2)
                {
                    written.push(*value);
                }
            }
            written
        }
    }

    impl Ports for Constructed {
        fn acquire(&mut self, _timeout: Duration) -> Result<Option<BusLock>, HwError> {
            self.acquired += 1;
            if self.lock_busy {
                return Err(HwError::BusBusy {
                    mutex: r"Global\Access_EC",
                    waited_ms: 200,
                });
            }
            Ok(None)
        }

        fn status(&mut self) -> Result<u8, HwError> {
            let mut status = 0;
            if self.busy > 0 {
                status |= INPUT_FULL;
                if self.busy != u32::MAX {
                    self.busy -= 1;
                }
            }
            if self.output.is_some() {
                status |= OUTPUT_FULL;
            }
            Ok(status)
        }

        fn read_data(&mut self) -> Result<u8, HwError> {
            let Some(byte) = self.output.take() else {
                self.broken.push("data port read without OBF".to_owned());
                return Ok(0xEE);
            };
            self.log.push(Event::Read(byte));
            Ok(byte)
        }

        fn command(&mut self, command: Command) -> Result<(), HwError> {
            self.log.push(Event::Command(command as u8));
            self.wrote();
            self.expect = match command {
                Command::Read => Expect::ReadAddress,
                Command::Write => Expect::WriteAddress,
            };
            Ok(())
        }

        fn write_data(&mut self, byte: u8) -> Result<(), HwError> {
            self.log.push(Event::Data(byte));
            self.wrote();
            match self.expect {
                Expect::ReadAddress => {
                    if self.answers {
                        self.output = Some(self.register(byte));
                    }
                    self.expect = Expect::Command;
                }
                Expect::WriteAddress => {
                    if byte != BANK_REGISTER {
                        self.broken.push(format!("WR_EC to {byte:#04x}"));
                    }
                    self.expect = Expect::WriteValue(byte);
                }
                Expect::WriteValue(BANK_REGISTER) => {
                    self.bank = byte;
                    self.expect = Expect::Command;
                }
                Expect::WriteValue(_) | Expect::Command => {
                    self.broken
                        .push(format!("data {byte:#04x} without a command"));
                }
            }
            Ok(())
        }

        fn pause(&mut self) {
            self.pauses += 1;
        }
    }

    /// A shared view of a constructed EC, so a test can look at it while the
    /// reader owns it.
    #[derive(Clone)]
    struct Shared(std::sync::Arc<std::sync::Mutex<Constructed>>);

    impl Shared {
        fn new(ec: Constructed) -> Self {
            Self(std::sync::Arc::new(std::sync::Mutex::new(ec)))
        }

        fn with<T>(&self, look: impl FnOnce(&mut Constructed) -> T) -> T {
            look(&mut self.0.lock().expect("not poisoned"))
        }
    }

    impl Ports for Shared {
        fn acquire(&mut self, timeout: Duration) -> Result<Option<BusLock>, HwError> {
            self.with(|ec| ec.acquire(timeout))
        }
        fn status(&mut self) -> Result<u8, HwError> {
            self.with(Constructed::status)
        }
        fn read_data(&mut self) -> Result<u8, HwError> {
            self.with(Constructed::read_data)
        }
        fn command(&mut self, command: Command) -> Result<(), HwError> {
            self.with(|ec| ec.command(command))
        }
        fn write_data(&mut self, byte: u8) -> Result<(), HwError> {
            self.with(|ec| ec.write_data(byte))
        }
        fn pause(&mut self) {
            self.with(Constructed::pause);
        }
    }

    const WAIT: Duration = Duration::from_millis(200);

    /// A Crosshair VIII Hero over a constructed EC: twelve sensors in both
    /// banks.
    fn hero(ec: Constructed) -> (Ec, Shared) {
        let shared = Shared::new(ec);
        let board = asus("ROG CROSSHAIR VIII HERO").expect("listed");
        (Ec::over(Box::new(shared.clone()), board, None), shared)
    }

    /// The register map of a Hero with water in its loop.
    fn plumbed() -> Constructed {
        let mut ec = Constructed::new();
        ec.set(0x003a, 52); // chipset
        ec.set(0x003b, 41); // CPU
        ec.set(0x003c, 33); // board
        ec.set(0x003d, 0xd8); // T-sensor: nothing connected
        ec.set(0x003e, 47); // VRM
        ec.set(0x00a2, 0x04);
        ec.set(0x00a3, 0xd8); // 1.240 V
        ec.set(0x00b0, 0x03);
        ec.set(0x00b1, 0x84); // 900 rpm
        ec.set(0x00b4, 0x00);
        ec.set(0x00b5, 0x00); // no chipset fan
        ec.set(0x00bc, 0x00);
        ec.set(0x00bd, 84); // 120 l/h
        ec.set(0x00f4, 30); // 30 A
        ec.set(0x0100, 29); // water in
        ec.set(0x0101, 34); // water out
        ec
    }

    /// The handshake and the conversions, end to end: every value where it
    /// belongs, the bank switched to 1 for the water and put back to 0.
    #[test]
    fn a_cycle_reads_every_sensor_and_puts_the_bank_back() {
        let (mut ec, shared) = hero(plumbed());
        let read = ec.read(WAIT).expect("a cycle");
        let named: Vec<(&str, Option<f64>)> = ec
            .board()
            .sensors()
            .iter()
            .map(|sensor| sensor.key)
            .zip(read.values.iter().copied())
            .collect();
        let at = |key: &str| {
            named
                .iter()
                .find(|(k, _)| *k == key)
                .and_then(|(_, value)| *value)
        };
        assert_eq!(at("temp/chipset"), Some(52.0));
        assert_eq!(at("temp/t-sensor"), None, "blank: nothing connected");
        assert_eq!(at("temp/vrm"), Some(47.0));
        assert!((at("volt/cpu-core").expect("a voltage") - 1.24).abs() < 1e-9);
        assert_eq!(at("fan/cpu-optional"), Some(900.0));
        assert_eq!(at("fan/chipset"), Some(0.0));
        assert!((at("flow/water").expect("a flow") - 120.0).abs() < 1e-9);
        assert_eq!(at("current/cpu"), Some(30.0));
        assert_eq!(at("temp/water-in"), Some(29.0));
        assert_eq!(at("temp/water-out"), Some(34.0));
        assert_eq!(read.found_bank, 0);

        shared.with(|ec| {
            assert!(ec.broken.is_empty(), "{:?}", ec.broken);
            assert_eq!(ec.bank, 0, "put back");
            assert_eq!(ec.banks_written(), [1, 0]);
            assert_eq!(ec.acquired, 1);
        });
    }

    /// Only `RD_EC` and `WR_EC` are ever sent, every `WR_EC` to the bank
    /// register; and a bank found other than 0 is the one put back.
    #[test]
    fn nothing_but_reads_and_the_bank_is_ever_sent() {
        let mut constructed = plumbed();
        constructed.bank = 1;
        let (mut ec, shared) = hero(constructed);
        let read = ec.read(WAIT).expect("a cycle");
        assert_eq!(read.found_bank, 1);
        ec.read(WAIT).expect("a second cycle");
        shared.with(|ec| {
            assert!(ec.broken.is_empty(), "{:?}", ec.broken);
            assert!(
                ec.commands()
                    .iter()
                    .all(|command| *command == 0x80 || *command == 0x81),
                "{:x?}",
                ec.commands()
            );
            // Bank 1 found: 0 for the first registers, 1 for the water, 1
            // left as it was - each cycle.
            assert_eq!(ec.banks_written(), [0, 1, 0, 1]);
            assert_eq!(ec.bank, 1, "the bank found is the bank left");
        });
    }

    /// A board whose registers all lie in bank 0 writes nothing at all.
    #[test]
    fn a_board_in_bank_0_writes_nothing() {
        let shared = Shared::new(Constructed::new());
        let board = asus("ROG STRIX Z390-E GAMING").expect("listed");
        let mut ec = Ec::over(Box::new(shared.clone()), board, None);
        ec.read(WAIT).expect("a cycle");
        shared.with(|ec| {
            assert!(ec.broken.is_empty(), "{:?}", ec.broken);
            assert!(ec.commands().iter().all(|command| *command == 0x80));
        });
    }

    /// An EC that never answers: the readings are missing, the data port is
    /// never read blind, the bank is put back, and after
    /// [`FAILED_CYCLES_BEFORE_STOP`] cycles nothing more is sent.
    #[test]
    fn an_ec_that_does_not_answer_is_left_alone() {
        let mut constructed = plumbed();
        constructed.answers = false;
        let (mut ec, shared) = hero(constructed);
        for cycle in 1..=FAILED_CYCLES_BEFORE_STOP {
            match ec.read(WAIT) {
                Err(EcError::Failed(Fault::NoAnswer(Stage::Output))) => {}
                other => panic!("cycle {cycle}: {other:?}"),
            }
        }
        assert_eq!(ec.stopped(), Some(Stop::NoAnswer));
        let sent = shared.with(|ec| ec.log.len());
        assert!(matches!(
            ec.read(WAIT),
            Err(EcError::Stopped(Stop::NoAnswer))
        ));
        shared.with(|ec| {
            assert!(ec.broken.is_empty(), "{:?}", ec.broken);
            assert_eq!(ec.log.len(), sent, "nothing sent once stopped");
            assert!(ec.log.iter().all(|event| !matches!(event, Event::Read(_))));
            assert_eq!(ec.bank, 0);
            assert!(ec.pauses > 0, "the waits ran their course");
        });
    }

    /// A cycle that fails in bank 1 puts the bank back, and the reader gives
    /// no values - not the last ones.
    #[test]
    fn a_failure_in_bank_1_still_puts_the_bank_back() {
        let board = asus("ROG CROSSHAIR VIII HERO").expect("listed");
        let mut silent_in_1 = SilentIn1(plumbed());
        match cycle(&mut silent_in_1, &board.registers()) {
            Err(CycleFault::Failed(Fault::NoAnswer(Stage::Output))) => {}
            Err(other) => panic!("{other:?}"),
            Ok(_) => panic!("bank 1 does not answer"),
        }
        assert!(
            silent_in_1.0.broken.is_empty(),
            "{:?}",
            silent_in_1.0.broken
        );
        assert_eq!(silent_in_1.0.bank, 0, "put back");
        assert_eq!(silent_in_1.0.banks_written(), [1, 0]);

        let mut ec = Ec::over(Box::new(SilentIn1(plumbed())), board, None);
        assert!(matches!(ec.read(WAIT), Err(EcError::Failed(_))));
    }

    /// A constructed EC that does not answer reads in bank 1.
    struct SilentIn1(Constructed);

    impl Ports for SilentIn1 {
        fn acquire(&mut self, timeout: Duration) -> Result<Option<BusLock>, HwError> {
            self.0.acquire(timeout)
        }
        fn status(&mut self) -> Result<u8, HwError> {
            self.0.status()
        }
        fn read_data(&mut self) -> Result<u8, HwError> {
            self.0.read_data()
        }
        fn command(&mut self, command: Command) -> Result<(), HwError> {
            self.0.answers = self.0.bank == 0;
            self.0.command(command)
        }
        fn write_data(&mut self, byte: u8) -> Result<(), HwError> {
            self.0.write_data(byte)
        }
        fn pause(&mut self) {
            self.0.pause();
        }
    }

    /// A bank that cannot be put back stops the reading at once, and
    /// nothing more is sent.
    #[test]
    fn a_bank_that_cannot_be_put_back_stops_the_reading() {
        let mut constructed = plumbed();
        // The EC takes every byte up to the put back, and none from it on:
        // two writes per read - the bank register and the Hero's fourteen
        // registers in bank 0 -, three for the switch, two per read of its
        // two in bank 1.
        let before_put_back = (1 + 14) * 2 + 3 + 2 * 2;
        constructed.takes_from = Some(before_put_back + 1);
        let (mut ec, shared) = hero(constructed);
        match ec.read(WAIT) {
            Err(EcError::Failed(Fault::NoAnswer(_))) => {}
            other => panic!("{other:?}"),
        }
        assert_eq!(ec.stopped(), Some(Stop::BankNotRestored { bank: 0 }));
        let sent = shared.with(|ec| ec.log.len());
        assert!(matches!(ec.read(WAIT), Err(EcError::Stopped(_))));
        shared.with(|ec| assert_eq!(ec.log.len(), sent));
    }

    /// Another program holding the lock: nothing is sent, and it does not
    /// count towards a stop.
    #[test]
    fn a_held_lock_sends_nothing() {
        let mut constructed = plumbed();
        constructed.lock_busy = true;
        let (mut ec, shared) = hero(constructed);
        for _ in 0..FAILED_CYCLES_BEFORE_STOP + 2 {
            assert!(matches!(
                ec.read(WAIT),
                Err(EcError::Lock(HwError::BusBusy { .. }))
            ));
        }
        assert_eq!(ec.stopped(), None);
        shared.with(|ec| assert_eq!(ec.log, [] as [Event; 0]));
    }

    /// A byte waiting in the output buffer is somebody else's answer: it is
    /// not taken, and nothing is sent while it waits.
    #[test]
    fn somebody_else_s_byte_is_not_taken() {
        let mut constructed = plumbed();
        constructed.output = Some(0x5a);
        let (mut ec, shared) = hero(constructed);
        match ec.read(WAIT) {
            Err(EcError::Failed(Fault::NoAnswer(Stage::Pending))) => {}
            other => panic!("{other:?}"),
        }
        shared.with(|ec| {
            assert!(ec.log.is_empty(), "{:?}", ec.log);
            assert_eq!(ec.output, Some(0x5a), "still there for its owner");
        });
    }

    /// A slow EC is waited for, and a cycle that completes after failed ones
    /// starts the count again.
    #[test]
    fn a_slow_ec_is_waited_for() {
        let mut constructed = plumbed();
        constructed.busy_for = SPINS + 5;
        let (mut ec, shared) = hero(constructed);
        let read = ec.read(WAIT).expect("a slow cycle");
        assert_eq!(read.values.len(), 12);
        shared.with(|ec| {
            assert!(ec.broken.is_empty(), "{:?}", ec.broken);
            assert!(ec.pauses > 0);
        });

        shared.with(|ec| ec.answers = false);
        for _ in 1..FAILED_CYCLES_BEFORE_STOP {
            assert!(ec.read(WAIT).is_err());
        }
        shared.with(|ec| ec.answers = true);
        ec.read(WAIT).expect("answers again");
        shared.with(|ec| ec.answers = false);
        assert!(ec.read(WAIT).is_err());
        assert_eq!(ec.stopped(), None, "the count started again");
    }

    /// The report's record: both banks but the bank register, and the bank
    /// put back.
    #[test]
    fn a_dump_reads_both_banks_and_puts_the_bank_back() {
        let (mut ec, shared) = hero(plumbed());
        let dump = ec.dump(WAIT).expect("a dump");
        assert_eq!(dump.len(), 2 * 255);
        assert_eq!(dump[0x3e], 47);
        assert_eq!(dump[255], 29, "water in, bank 1");
        shared.with(|ec| {
            assert!(ec.broken.is_empty(), "{:?}", ec.broken);
            assert_eq!(ec.banks_written(), [1, 0]);
        });
    }
}
