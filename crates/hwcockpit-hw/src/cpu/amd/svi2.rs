// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
//
// Source:  LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>)
//          LibreHardwareMonitorLib/Hardware/Cpu/Amd17Cpu.cs
//            - lines 182-194: the telemetry word at SMN 0x0005A008, read
//              under the bus lock (line 186), which says which planes
//              report (bit 0 the core, bit 1 the SoC)
//            - lines 196-236: which of 0x0005A00C, 0x0005A010 and 0x0005A014
//              is the core's plane and which the SoC's, by model
//            - lines 370-396: the voltage in bits 23:16 of a plane's word,
//              1.55 V less 6.25 mV a step; the core's where bit 0 of the
//              telemetry word is clear, the SoC's where bit 1 is, or always
//              on the models 11h, 21h, 31h and 71h; neither on 44h and 61h
//            - constant line 815: F17H_M01H_SVI, 0x0005A000
//
//! The core and SoC voltage the voltage regulator reports to the processor
//! (SVI2 telemetry), read from the system management network (ADR-0183).
//!
//! A reading of the package, not of a core: one word for the core plane,
//! one for the SoC plane, and one that says which of the two report at all.
//! What is behind the planes is the board's regulator; the processor passes
//! on what the regulator tells it.
//!
//! No AMD document at hand describes these addresses or their scale; the
//! template is the source, and its table is per model ([`planes`]).
//!
//! # Where this parts company with LibreHardwareMonitor
//!
//! - **Keyed on family and model.** The template switches on the model
//!   alone, so family 19h model 44h - Rembrandt - falls into the case it
//!   means for family 1Ah model 44h, Granite Ridge. Here every case names
//!   its family, and a family and model it does not name get no regulator
//!   voltage at all (ADR-0183) - the Zen 2 and Zen 3 notebook parts among
//!   them, which the template reads in the order it means for Zen and
//!   Zen+.
//! - **Zen and Zen+ by name.** The template's default case says "Zen and
//!   Zen+" and takes every model it does not list. Here it is the family
//!   17h models of those two generations: 01h, 08h, 11h, 18h and 20h - by
//!   the code names `RyzenSMU.p` of PawnIO.Modules 0.2.11 gives them
//!   (`get_code_name`, lines 101-120: Summit Ridge, Pinnacle Ridge, Raven
//!   Ridge, Picasso, Dali).
//! - **A telemetry word that could not be read is no telemetry.** The
//!   template leaves it at nought where it could not take the bus lock,
//!   which reads as "both planes report" and gives 1.55 V from two words of
//!   nought. Here an unread word, and the all-ones answer of a read nothing
//!   answered, give no voltage.

use crate::cpu::{Registers, Regulator, RegulatorWords};

/// Where the regulator's words are on the management network.
const SVI: u32 = 0x0005_A000;

/// Which planes report: bit 0 clear for the core's, bit 1 clear for the
/// SoC's.
pub(in crate::cpu) const TELEMETRY: u32 = SVI + 0x8;

/// What a PCI read returns when nothing answered.
const NOTHING: u32 = 0xFFFF_FFFF;

/// Volts of the step nought.
const VOLTS_AT_NOUGHT: f32 = 1.55;

/// Volts a step takes off.
const VOLTS_PER_STEP: f32 = 0.006_25;

/// Where a model's two planes are, and whether its SoC plane is read
/// whatever the telemetry word says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::cpu) struct Planes {
    /// The word of the core plane.
    pub(in crate::cpu) core: u32,
    /// The word of the SoC plane.
    pub(in crate::cpu) soc: u32,
    /// Whether the SoC's voltage is taken without bit 1 of the telemetry
    /// word saying so (`Amd17Cpu.cs`, line 389).
    soc_always: bool,
}

/// The planes of a family and model the template names; `None` for every
/// other - no regulator voltage is read there (ADR-0183).
pub(in crate::cpu) fn planes(family: u32, model: u32) -> Option<Planes> {
    let (core, soc) = match (family, model) {
        // Threadripper 3000 and EPYC Rome (Castle Peak, Rome).
        (0x17, 0x31) => (SVI + 0x14, SVI + 0x10),
        // Ryzen 3000 (Matisse) and Ryzen 5000 (Vermeer): Zen 2 and Zen 3.
        (0x17, 0x71) | (0x19, 0x21) => (SVI + 0x10, SVI + 0xC),
        // Zen and Zen+.
        (0x17, 0x01 | 0x08 | 0x11 | 0x18 | 0x20) => (SVI + 0xC, SVI + 0x10),
        // Zen 4 and Zen 5 among them: "Readout not working" (line 375).
        _ => return None,
    };
    Some(Planes {
        core,
        soc,
        soc_always: matches!((family, model), (0x17, 0x11 | 0x31 | 0x71) | (0x19, 0x21)),
    })
}

/// Reads the three words through `registers` - each under the bus lock the
/// module's SMN read takes (`AmdSmn::read_smn` in `amd.rs`) - and makes the
/// two voltages of them; the words beside them, for the diagnostic report.
/// Where the telemetry word cannot be read, neither plane is asked.
pub(in crate::cpu) fn read(registers: &dyn Registers, planes: Planes) -> RegulatorWords {
    let unread = RegulatorWords {
        telemetry: (TELEMETRY, None),
        core: (planes.core, None),
        soc: (planes.soc, None),
        decoded: Regulator::default(),
    };
    let Ok(telemetry) = registers.read_smn(TELEMETRY) else {
        return unread;
    };
    let core = registers.read_smn(planes.core).ok();
    let soc = registers.read_smn(planes.soc).ok();
    RegulatorWords {
        telemetry: (TELEMETRY, Some(telemetry)),
        core: (planes.core, core),
        soc: (planes.soc, soc),
        decoded: decode(planes, telemetry, core, soc),
    }
}

/// The two voltages from the three words, as read.
pub(in crate::cpu) fn decode(
    planes: Planes,
    telemetry: u32,
    core: Option<u32>,
    soc: Option<u32>,
) -> Regulator {
    if telemetry == NOTHING {
        return Regulator::default();
    }
    let core_reports = telemetry & 0x1 == 0;
    let soc_reports = planes.soc_always || telemetry & 0x2 == 0;
    Regulator {
        core_volts: core.filter(|_| core_reports).and_then(volts),
        soc_volts: soc.filter(|_| soc_reports).and_then(volts),
    }
}

/// A plane's voltage: bits 23:16 of its word, 1.55 V less 6.25 mV a step.
/// `None` for the all-ones answer and for a step at or past 1.55 V, which
/// is no voltage a running plane is at.
fn volts(word: u32) -> Option<f32> {
    if word == NOTHING {
        return None;
    }
    let steps = u8::try_from((word >> 16) & 0xFF).ok()?;
    let volts = VOLTS_AT_NOUGHT - VOLTS_PER_STEP * f32::from(steps);
    (volts > 0.0).then_some(volts)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plane's word with `steps` in bits 23:16 and a current in the low
    /// byte, which is not read.
    fn word(steps: u32) -> u32 {
        (steps << 16) | 0x2A
    }

    fn close(left: Option<f32>, right: f32) -> bool {
        left.is_some_and(|left| (left - right).abs() < 1e-5)
    }

    /// The table, family and model together: Matisse, the processor of the
    /// Ryzen machine, reads its core at `0x5A010` and its SoC at `0x5A00C`.
    #[test]
    fn each_named_model_has_its_planes_and_no_other_has_any() {
        let matisse = planes(0x17, 0x71).expect("Matisse");
        assert_eq!((matisse.core, matisse.soc), (0x0005_A010, 0x0005_A00C));
        assert_eq!(planes(0x19, 0x21), Some(matisse), "Vermeer as Matisse");
        let castle_peak = planes(0x17, 0x31).expect("Castle Peak");
        assert_eq!(
            (castle_peak.core, castle_peak.soc),
            (0x0005_A014, 0x0005_A010)
        );
        for model in [0x01, 0x08, 0x11, 0x18, 0x20] {
            let zen = planes(0x17, model).expect("Zen or Zen+");
            assert_eq!(
                (zen.core, zen.soc),
                (0x0005_A00C, 0x0005_A010),
                "{model:#x}"
            );
        }
        for (family, model, what) in [
            (0x19, 0x61, "Raphael"),
            (0x1A, 0x44, "Granite Ridge"),
            (
                0x19,
                0x44,
                "Rembrandt, which the template takes for Granite Ridge",
            ),
            (0x17, 0x60, "Renoir"),
            (0x19, 0x50, "Cezanne"),
            (0x18, 0x01, "family 18h"),
            (0x17, 0x21, "model 21h of the wrong family"),
        ] {
            assert_eq!(planes(family, model), None, "{what}");
        }
    }

    /// 1.55 V less 6.25 mV a step, from bits 23:16 alone.
    #[test]
    fn a_planes_voltage_is_its_steps_below_one_point_five_five() {
        let matisse = planes(0x17, 0x71).expect("Matisse");
        // 0x48 = 72 steps: 1.1 V; 0x70 = 112 steps: 0.85 V.
        let read = decode(matisse, 0, Some(word(0x48)), Some(word(0x70)));
        assert!(close(read.core_volts, 1.1), "{read:?}");
        assert!(close(read.soc_volts, 0.85), "{read:?}");
        // Bit 24 is not part of the step.
        let high = decode(matisse, 0, Some(word(0x48) | (1 << 24)), None);
        assert!(close(high.core_volts, 1.1), "{high:?}");
        // 248 steps and more are nought volts or less: no reading.
        let off = decode(matisse, 0, Some(word(0xF8)), Some(word(0xFF)));
        assert_eq!(off, Regulator::default());
    }

    /// The telemetry word says which planes report; on Matisse the SoC's
    /// is read whatever it says, as the template reads it.
    #[test]
    fn the_telemetry_word_says_which_planes_report() {
        let matisse = planes(0x17, 0x71).expect("Matisse");
        let both = decode(matisse, 0b11, Some(word(0x48)), Some(word(0x70)));
        assert_eq!(both.core_volts, None, "bit 0 set: no core telemetry");
        assert!(close(both.soc_volts, 0.85), "the SoC regardless: {both:?}");

        let summit = planes(0x17, 0x01).expect("Summit Ridge");
        let soc_off = decode(summit, 0b10, Some(word(0x48)), Some(word(0x70)));
        assert!(close(soc_off.core_volts, 1.1), "{soc_off:?}");
        assert_eq!(
            soc_off.soc_volts, None,
            "bit 1 set, and not a model read always"
        );
    }

    /// An answer nobody gave is no voltage - neither the telemetry word's
    /// nor a plane's - and a plane that could not be read costs its own
    /// voltage alone.
    #[test]
    fn nothing_answered_is_no_voltage() {
        let matisse = planes(0x17, 0x71).expect("Matisse");
        assert_eq!(
            decode(matisse, NOTHING, Some(word(0x48)), Some(word(0x70))),
            Regulator::default()
        );
        let one = decode(matisse, 0, Some(NOTHING), Some(word(0x70)));
        assert_eq!(one.core_volts, None);
        assert!(close(one.soc_volts, 0.85));
        let unread = decode(matisse, 0, None, Some(word(0x70)));
        assert_eq!(unread.core_volts, None);
    }
}
