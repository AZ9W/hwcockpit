// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Chiplet temperatures of AMD Zen processors (ADR-0045, ADR-0046).
//!
//! A CCD is a chiplet of up to eight cores. AMD reports a temperature per
//! chiplet and none per core, which is why these are not called cores
//! anywhere (ADR-0045): two "cores" standing for sixteen would be a
//! claim about hardware.
//!
//! # What LibreHardwareMonitor has, and how far this reaches
//!
//! `LibreHardwareMonitorLib/Hardware/Cpu/Amd17Cpu.cs` has three model groups
//! (lines 196-227), a loop and a conversion (lines 311-336) and two constants
//! (lines 817-818). This module reaches further: nine model groups against
//! three, up to sixteen chiplets against eight, and Zen and Zen+, which LHM
//! lets fall into a branch that never enables the reading (ADR-0046). Where
//! both name an address they agree - LHM's `0x00059954` is the base plus
//! `0x154`, its `0x00059b08` the base plus `0x308`.
//!
//! The model table is not confirmed from chip datasheets, so the level stays
//! `FromTables` (ADR-0043) until a register dump of real hardware exists.
//!
//! # Where this parts company with LibreHardwareMonitor
//!
//! **Bit 11 is a statement, not part of the number.** LHM masks twelve bits
//! and takes 305 off; this module masks eleven, takes 49 off, and reads bit
//! 11 as the valid bit. The two agree exactly while the bit is set, because
//! 2048 eighths are 256 degrees and 305 less 49 is 256. They part where it is
//! clear: LHM is then 256 kelvin low, and catches that with a plausibility
//! filter rather than by asking the bit.
//!
//! A case such a filter cannot see: a PCI read nobody answered returns all
//! ones, and all ones **passes** a check of bit 11. Hence the first thing this
//! module rejects.

/// The base every chiplet register is an offset from.
const BASE: u32 = 0x0005_9800;

/// Bit 11: whether the rest of the word means anything at all.
const VALID: u32 = 1 << 11;

/// Bits 10:0: the temperature, in eighths of a degree.
const EIGHTHS: u32 = 0x7FF;

/// What the eighths are counted from.
const FLOOR_CELSIUS: f32 = 49.0;

/// What a PCI read returns when nothing answered.
///
/// Its own constant here rather than the one in the parent module: this is
/// the value that would otherwise pass the check below, and a reader of this
/// file should not have to go looking for it.
const NOTHING_ANSWERED: u32 = 0xFFFF_FFFF;

/// Where a processor's chiplet registers begin, and how many there can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Layout {
    /// Added to [`BASE`] to reach the first chiplet.
    pub(crate) offset: u32,
    /// How many chiplets this model can have - an upper bound and never a
    /// count. How many there are is settled by asking (ADR-0046).
    pub(crate) limit: u8,
}

/// The chiplet layout of a family and model, where one is known.
///
/// A family or model that is not in this table reads no chiplets at all rather than guessing at a
/// neighbour's offset: the offsets do not follow a pattern that could be
/// continued, and a wrong one lands on some other register of the system
/// management network.
pub(crate) fn layout(family: u32, model: u32) -> Option<Layout> {
    let of = |offset: u32, limit: u8| Some(Layout { offset, limit });
    match family {
        0x17 | 0x18 => match model {
            // Zen, Zen+, and their APUs. LibreHardwareMonitor does not read
            // these at all.
            0x1 | 0x8 | 0x11 | 0x18 => of(0x154, 4),
            0x31 | 0x47 | 0x60 | 0x68 | 0x71 => of(0x154, 8),
            0xA0..=0xAF => of(0x300, 8),
            _ => None,
        },
        0x19 => match model {
            0x0 | 0x1 | 0x8 | 0x21 | 0x50..=0x5F => of(0x154, 8),
            0x40..=0x4F => of(0x300, 8),
            0x60..=0x7F => of(0x308, 8),
            0x10..=0x1F | 0xA0..=0xAF => of(0x300, 12),
            _ => None,
        },
        0x1A => match model {
            0x00..=0x1F => of(0x1F0, 16),
            0x40..=0x4F => of(0x308, 8),
            _ => None,
        },
        _ => None,
    }
}

/// The address of one chiplet's temperature.
pub(crate) fn address(layout: Layout, index: u8) -> u32 {
    BASE + layout.offset + u32::from(index) * 4
}

/// One chiplet's temperature, or `None` where the word says there is none.
///
/// Three ways to be nothing, and they are different facts: nobody answered,
/// the chiplet says its value is not valid, or - at the caller - the address
/// was never read. A chiplet that answers nothing is not a cool chiplet.
pub(crate) fn celsius(raw: u32) -> Option<f32> {
    if raw == NOTHING_ANSWERED || raw & VALID == 0 {
        return None;
    }
    // Eleven bits always fit, so the conversion cannot lose anything.
    let eighths = u16::try_from(raw & EIGHTHS).unwrap_or(0);
    Some(f32::from(eighths) * 0.125 - FLOOR_CELSIUS)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A word the way a chiplet sends one: valid, and so many eighths.
    fn word(eighths: u32) -> u32 {
        VALID | (eighths & EIGHTHS)
    }

    /// What LibreHardwareMonitor computes from the same word
    /// (`Amd17Cpu.cs`, lines 322-323).
    fn as_lhm_reads_it(raw: u32) -> f32 {
        f32::from(u16::try_from(raw & 0xFFF).unwrap_or(0)) * 0.125 - 305.0
    }

    #[test]
    fn every_group_of_the_table_has_its_layout() {
        // One from each group, so a line that moved is caught.
        for (family, model, offset, limit) in [
            (0x17, 0x1, 0x154, 4),   // Zen
            (0x17, 0x18, 0x154, 4),  // Zen+ APU
            (0x17, 0x71, 0x154, 8),  // Zen 2
            (0x17, 0xA5, 0x300, 8),  // the 0xa0..0xaf range
            (0x18, 0x1, 0x154, 4),   // family 18h follows 17h
            (0x19, 0x21, 0x154, 8),  // Zen 3 desktop
            (0x19, 0x44, 0x300, 8),  // Yellow Carp
            (0x19, 0x61, 0x308, 8),  // Zen 4 desktop
            (0x19, 0x11, 0x300, 12), // twelve chiplets
            (0x1A, 0x02, 0x1F0, 16), // Zen 5 Turin, sixteen
            (0x1A, 0x44, 0x308, 8),  // Zen 5 desktop
        ] {
            assert_eq!(
                layout(family, model),
                Some(Layout { offset, limit }),
                "family {family:#x} model {model:#x}"
            );
        }
    }

    /// A model the table does not name reads nothing.
    ///
    /// Not a neighbour's offset: the offsets jump about, so the nearest
    /// entry is a guess, and a guess here lands on some other register of
    /// the management network and calls what it finds a temperature.
    #[test]
    fn a_model_outside_the_table_has_no_layout() {
        assert_eq!(layout(0x17, 0x90), None);
        assert_eq!(layout(0x19, 0x30), None);
        assert_eq!(layout(0x1A, 0x80), None);
        assert_eq!(layout(0x15, 0x60), None, "not a Zen family at all");
    }

    #[test]
    fn the_chiplets_of_one_processor_lie_four_bytes_apart() {
        let zen4 = Layout {
            offset: 0x308,
            limit: 8,
        };
        assert_eq!(address(zen4, 0), 0x0005_9B08, "what LHM calls CCD1");
        assert_eq!(address(zen4, 1), 0x0005_9B0C);

        let zen2 = Layout {
            offset: 0x154,
            limit: 8,
        };
        assert_eq!(address(zen2, 0), 0x0005_9954, "the other LHM constant");
    }

    #[test]
    fn a_word_becomes_the_degrees_it_stands_for() {
        // 49 degrees above the floor: the floor itself plus 392 eighths.
        assert_eq!(celsius(word(392)), Some(0.0));
        assert_eq!(celsius(word(392 + 8 * 45)), Some(45.0));
    }

    /// Nothing answered, and all ones would have passed the valid bit.
    ///
    /// It is checked first for that reason: every bit of it is set, the
    /// valid bit among them.
    #[test]
    fn a_read_nobody_answered_is_not_a_temperature() {
        // The trap itself, held at compile time because it is a fact about
        // two constants and not about a run: all ones carries the valid bit.
        const _: () = assert!(NOTHING_ANSWERED & VALID != 0);

        assert_eq!(celsius(NOTHING_ANSWERED), None);
    }

    /// The one place LibreHardwareMonitor gives a different number.
    ///
    /// With the valid bit set they agree to the last decimal, because 2048
    /// eighths are 256 degrees and 305 less 49 is 256 - LibreHardwareMonitor
    /// carries the bit inside the value and takes it off again in the
    /// offset. With the bit clear it has nothing to take off and reads 256
    /// kelvin low, which its plausibility filter then throws away. Here the
    /// bit is asked instead, so there is no number to throw away.
    #[test]
    fn a_chiplet_that_says_its_word_is_not_valid_is_not_read() {
        let valid = word(392 + 8 * 45);
        let stale = valid & !VALID;

        assert_eq!(celsius(valid), Some(45.0));
        assert!(
            (as_lhm_reads_it(valid) - 45.0).abs() < 0.001,
            "LHM agrees while the bit is set"
        );

        assert_eq!(celsius(stale), None, "the bit is a statement, not a digit");
        assert!(
            (as_lhm_reads_it(stale) - (45.0 - 256.0)).abs() < 0.001,
            "and this is what carrying it inside the value costs"
        );
    }

    /// The lowest a chiplet can say, and that it is said as a number.
    #[test]
    fn the_floor_is_below_nought_and_is_reported() {
        assert_eq!(celsius(word(0)), Some(-FLOOR_CELSIUS));
    }
}
