// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
//
// Source:  LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>)
//          LibreHardwareMonitorLib/Hardware/Cpu/Amd17Cpu.cs
//            - lines 669-720: one visit to a core, bound to its first
//              thread - the energy unit, the core's energy counter
//              0xC001029A, the hardware P-state status 0xC0010293 and the
//              two read-only counters 0xC00000E7 and 0xC00000E8 (lines
//              566-574: "P0 state counter", "C0 state counter")
//            - lines 699 and 774-777: the voltage the core asks for, bits
//              21:14 of the P-state status, 1.55 V less 6.25 mV a step
//            - lines 735-763: a core's operating frequency from a frequency
//              ID and a divisor, FID / DfsId x 200 MHz on families 17h and
//              19h (AMD's PPR 55570, "CoreCOF", as cited at line 753), FID
//              x 5 MHz on family 1Ah (PPR 57896, line 740)
//            - lines 433-449: P-state 0, 0xC0010064, read for the nominal
//              clock
//            - lines 779-809: a core's power, its energy counted over the
//              time between two visits in the unit of 0xC0010299
//            - lines 577-619: the effective clock, the second counter over
//              the wall time between two readings, none where a counter went
//              back
//
//! What one visit to an AMD core gives, and what is made of two (ADR-0183).
//!
//! The registers are read on the core they describe ([`super::super::cores`]),
//! all in one visit: the P-state status, the energy counter and the two
//! counters a clock is made of. What is made of them is here, apart from
//! the binding, so that it can be tested against register values.
//!
//! # Where this parts company with LibreHardwareMonitor
//!
//! - **The clock is AMD's effective frequency.** `0xC00000E7` counts at the
//!   P0 frequency and `0xC00000E8` at the frequency the core actually ran,
//!   both while the core is awake; so P0's clock times how far the second
//!   got against the first is the clock the core ran at - the same
//!   reckoning as Intel's (`clock_mhz`). The template takes the operating
//!   frequency of the P-state the core is in and scales it by the two
//!   counters only where they make it smaller (lines 728-772), against a bus
//!   clock it measures from the time stamp counter; that bus clock is not
//!   measured here, and P0 is reckoned with 100 MHz, as the template does
//!   without it (line 732).
//! - **The effective clock is measured, not offered.** The template's
//!   "effective" clock - the second counter against the wall time alone,
//!   sleep included - is made here as well (`effective_mhz` in `cpu.rs`),
//!   for the probe and the diagnostic report; the service offers no sensor
//!   for it. The window shows the clock while awake (`mhz`), on AMD as on
//!   Intel, one clock per core: from 2026-10-21 it showed the effective
//!   clock, and on 2026-10-22 it was decided to go back, since the effective
//!   clock reads a few megahertz at idle. Where the template
//!   bounds the count to 20 000 million, this bounds the result to four
//!   times P0, as the clock is bounded, and makes none over a stretch
//!   shorter or longer than a power is made over.
//! - **The voltage is called what it is**: what the core asks for, not what
//!   it gets (ADR-0183). A step at or past 1.55 V gives none.

use std::time::Instant;

use super::super::{Counted, clocks};
use crate::rapl;

/// Volts of the step nought.
const VOLTS_AT_NOUGHT: f32 = 1.55;

/// Volts a step takes off.
const VOLTS_PER_STEP: f32 = 0.006_25;

/// What one visit to a core read: each register by itself, `None` where it
/// was not asked or did not answer.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(in crate::cpu) struct Visit {
    /// `0xC0010293`, the hardware P-state status.
    pub(in crate::cpu) status: Option<u64>,
    /// `0xC001029A`, the core's energy counter - its low 32 bits - and when
    /// it was read.
    pub(in crate::cpu) energy: Option<(u32, Instant)>,
    /// `0xC00000E7` and `0xC00000E8`, read one after the other, and when
    /// they were read.
    pub(in crate::cpu) counters: Option<Counted>,
}

/// What a core's counters stood at the last time each was read.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(in crate::cpu) struct Kept {
    energy: Option<(u32, Instant)>,
    counters: Option<Counted>,
}

/// What one visit says against the one before.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(in crate::cpu) struct Made {
    /// The voltage the core asks for, in volts.
    pub(in crate::cpu) requested_volts: Option<f32>,
    /// The clock it ran at since the visit before, in megahertz.
    pub(in crate::cpu) mhz: Option<f32>,
    /// The power it drew since the visit before, in watts.
    pub(in crate::cpu) watts: Option<f32>,
    /// Its effective clock since the visit before, in megahertz: the second
    /// counter over the wall time, sleep included. For the probe and the
    /// report, not a sensor (decided on 2026-10-22).
    pub(in crate::cpu) effective_mhz: Option<f32>,
}

/// Makes the readings of `visit` against what was kept, and gives what to
/// keep for the next one.
///
/// `nominal` is P0's clock in megahertz and `unit` joules per count of the
/// energy counter; without either, that reading is not made. A counter that
/// went backwards, a stretch too short to measure or longer than a gap
/// (`rapl::watts`), and a first visit give none; a register that did not
/// answer this time keeps what it said last. The same holds for the
/// effective clock, with P0's clock for `nominal`; it is also none above
/// four times that (`clocks` in `cpu.rs`).
pub(in crate::cpu) fn make(
    kept: Kept,
    visit: Visit,
    nominal: Option<f32>,
    unit: Option<f64>,
) -> (Made, Kept) {
    let (mhz, effective_mhz) = match (nominal, kept.counters, visit.counters) {
        (Some(nominal), Some(before), Some(now)) => clocks(nominal, before, now),
        _ => (None, None),
    };

    // The energy kept moves on only where a power was made of it, or where
    // there was none to measure against: a visit sooner than the shortest
    // stretch leaves the earlier reading to measure the next one against.
    let (watts, energy) = match (unit, kept.energy, visit.energy) {
        (Some(unit), Some((before, then)), Some((now_counted, now))) => {
            let seconds = now.saturating_duration_since(then).as_secs_f64();
            if seconds < rapl::SHORTEST_SPAN_S {
                (None, kept.energy)
            } else {
                (
                    rapl::watts(before, now_counted, unit, seconds).and_then(narrow),
                    visit.energy,
                )
            }
        }
        (_, before, now) => (None, now.or(before)),
    };

    (
        Made {
            requested_volts: visit.status.and_then(requested_volts),
            mhz,
            watts,
            effective_mhz,
        },
        Kept {
            energy,
            counters: visit.counters.or(kept.counters),
        },
    )
}

/// The voltage a P-state status word asks for: bits 21:14, 1.55 V less
/// 6.25 mV a step. `None` for a step at or past 1.55 V.
pub(in crate::cpu) fn requested_volts(status: u64) -> Option<f32> {
    let steps = u8::try_from((status >> 14) & 0xFF).ok()?;
    let volts = VOLTS_AT_NOUGHT - VOLTS_PER_STEP * f32::from(steps);
    (volts > 0.0).then_some(volts)
}

/// The operating frequency a P-state word names, in megahertz: the
/// P-state status `0xC0010293` or a P-state definition such as P0,
/// `0xC0010064` - both carry the frequency ID and the divisor in the same
/// bits.
///
/// Families 17h and 19h: FID in bits 7:0, the divisor in bits 13:8, FID /
/// divisor x 200 MHz. Family 1Ah: FID in bits 11:0, FID x 5 MHz. `None` for
/// a FID or a divisor of nought, which name no frequency.
pub(in crate::cpu) fn operating_mhz(word: u64, family: u32) -> Option<f32> {
    if family == 0x1A {
        let fid = u16::try_from(word & 0xFFF).ok()?;
        return (fid != 0).then(|| f32::from(fid) * 5.0);
    }
    let fid = u8::try_from(word & 0xFF).ok()?;
    let divisor = u8::try_from((word >> 8) & 0x3F).ok()?;
    (fid != 0 && divisor != 0).then(|| f32::from(fid) / f32::from(divisor) * 200.0)
}

/// Watts as a reading carries them.
fn narrow(watts: f64) -> Option<f32> {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a core's power in watts, far inside an f32"
    )]
    let narrowed = watts as f32;
    narrowed.is_finite().then_some(narrowed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A P-state word: FID, divisor and VID where the families 17h and 19h
    /// keep them.
    fn pstate(fid: u64, divisor: u64, vid: u64) -> u64 {
        fid | (divisor << 8) | (vid << 14)
    }

    /// A Ryzen 5 3600's P0 as its definition would read: FID 0x90, divisor
    /// 8 - 144 / 8 x 200 = 3600 MHz.
    #[test]
    fn a_pstate_names_its_frequency_by_family() {
        assert_eq!(operating_mhz(pstate(0x90, 8, 0x50), 0x17), Some(3_600.0));
        assert_eq!(operating_mhz(pstate(0x88, 8, 0), 0x19), Some(3_400.0));
        // Family 1Ah: twelve bits of FID, 5 MHz each: 0x2D0 = 720, 3600 MHz.
        assert_eq!(operating_mhz(0x2D0, 0x1A), Some(3_600.0));
        assert_eq!(operating_mhz(pstate(0x90, 0, 0), 0x17), None, "no divisor");
        assert_eq!(operating_mhz(0, 0x17), None, "nothing named");
        assert_eq!(operating_mhz(0, 0x1A), None);
    }

    /// The voltage the core asks for: 1.55 V less 6.25 mV a step, from bits
    /// 21:14 alone.
    #[test]
    fn the_requested_voltage_is_its_steps_below_one_point_five_five() {
        // 0x48 = 72 steps: 1.1 V.
        let volts = requested_volts(pstate(0x90, 8, 0x48)).expect("a voltage");
        assert!((volts - 1.1).abs() < 1e-5, "{volts}");
        // Bit 22, the P-state number, is not part of the step.
        let with_state = requested_volts(pstate(0x90, 8, 0x48) | (1 << 22)).expect("a voltage");
        assert!((with_state - 1.1).abs() < 1e-5, "{with_state}");
        // 248 steps and more are nought volts or less: a core that is off.
        assert_eq!(requested_volts(pstate(0x90, 8, 0xF8)), None);
        assert_eq!(requested_volts(pstate(0, 0, 0xFF)), None);
    }

    /// The first visit makes no clock, no effective clock and no power -
    /// all are differences - and the second makes all three of the stretch
    /// between.
    #[test]
    fn the_second_visit_makes_a_clock_and_a_power() {
        let start = Instant::now();
        let first = Visit {
            status: Some(pstate(0x90, 8, 0x48)),
            energy: Some((1_000, start)),
            counters: Some(((3_600_000_000, 1_000_000_000), start)),
        };
        let (made, kept) = make(Kept::default(), first, Some(3_600.0), Some(1.0 / 65_536.0));
        assert_eq!(
            (made.mhz, made.watts, made.effective_mhz),
            (None, None, None)
        );
        assert!(made.requested_volts.is_some());

        // A second later: P0's counter moved 3.6 thousand million, the
        // core's 5.4 - 5400 MHz; 655 360 counts of 1/65536 J are 10 J, 10 W.
        // P0's counter moved a whole second's worth, so the core never
        // slept, and the effective clock is the clock: 5.4 thousand million
        // over one second.
        let then = start + Duration::from_secs(1);
        let second = Visit {
            status: Some(pstate(0x90, 8, 0x48)),
            energy: Some((656_360, then)),
            counters: Some(((7_200_000_000, 6_400_000_000), then)),
        };
        let (made, _) = make(kept, second, Some(3_600.0), Some(1.0 / 65_536.0));
        assert_eq!(made.mhz, Some(5_400.0));
        assert_eq!(made.effective_mhz, Some(5_400.0));
        let watts = made.watts.expect("a power");
        assert!((watts - 10.0).abs() < 1e-4, "{watts}");
    }

    /// An idle core: awake a tenth of the second and at P0 while awake. The
    /// clock is P0's 3600 MHz, the effective clock a tenth of it - the
    /// counters stand still while the core sleeps, the wall time does not.
    #[test]
    fn sleep_makes_the_effective_clock_lower_than_the_clock() {
        let start = Instant::now();
        let kept = Kept {
            energy: None,
            counters: Some(((1_000_000_000, 1_000_000_000), start)),
        };
        let visit = Visit {
            counters: Some((
                (1_360_000_000, 1_360_000_000),
                start + Duration::from_secs(1),
            )),
            ..Visit::default()
        };
        let (made, _) = make(kept, visit, Some(3_600.0), None);
        assert_eq!(made.mhz, Some(3_600.0));
        assert_eq!(made.effective_mhz, Some(360.0));
    }

    /// The effective clock of two visits `apart`, the second counter moved
    /// by `worked` and P0's by a second's worth.
    fn effective_after(worked: u64, apart: Duration) -> Option<f32> {
        let start = Instant::now();
        let kept = Kept {
            energy: None,
            counters: Some(((0, 1_000), start)),
        };
        let visit = Visit {
            counters: Some(((3_600_000_000, 1_000 + worked), start + apart)),
            ..Visit::default()
        };
        make(kept, visit, Some(3_600.0), None).0.effective_mhz
    }

    /// The effective clock's bounds: none over a stretch shorter than a
    /// power is made over or longer than a gap, and none above four times
    /// P0 - a counter reset in the meantime, not a clock.
    #[test]
    fn the_effective_clock_is_bounded_like_a_power_and_a_clock() {
        let second = Duration::from_secs(1);
        // Four times P0 is the most there is.
        assert_eq!(effective_after(14_400_000_000, second), Some(14_400.0));
        assert_eq!(effective_after(14_400_100_000, second), None);
        // A gap: past 30 s, nothing; at 30 s, still a clock.
        assert_eq!(
            effective_after(3_600_000_000, Duration::from_secs(31)),
            None
        );
        assert_eq!(
            effective_after(30 * 360_000_000, Duration::from_secs(30)),
            Some(360.0)
        );
        // Shorter than 10 ms, nothing; at 10 ms, a clock.
        assert_eq!(effective_after(1_000, Duration::from_millis(5)), None);
        assert_eq!(
            effective_after(36_000_000, Duration::from_millis(10)),
            Some(3_600.0)
        );
        // A core that slept the whole stretch ran nought cycles.
        assert_eq!(effective_after(0, second), Some(0.0));
    }

    /// No effective clock across a gap, and the visit after it measures
    /// against the one that ended the gap.
    #[test]
    fn a_gap_makes_no_effective_clock() {
        let start = Instant::now();
        let kept = Kept {
            energy: None,
            counters: Some(((1_000_000_000, 1_000_000_000), start)),
        };
        let after_the_gap = start + Duration::from_secs(67);
        let visit = Visit {
            counters: Some(((4_600_000_000, 4_600_000_000), after_the_gap)),
            ..Visit::default()
        };
        let (made, kept) = make(kept, visit, Some(3_600.0), None);
        assert_eq!(made.effective_mhz, None, "longer than 30 s");
        assert_eq!(
            made.mhz,
            Some(3_600.0),
            "the ratio holds across any stretch"
        );

        let visit = Visit {
            counters: Some((
                (8_200_000_000, 8_200_000_000),
                after_the_gap + Duration::from_secs(1),
            )),
            ..Visit::default()
        };
        let (made, _) = make(kept, visit, Some(3_600.0), None);
        assert_eq!(made.effective_mhz, Some(3_600.0));
    }

    /// The energy counter is 32 bits and runs over; the power is taken
    /// across it.
    #[test]
    fn a_power_is_taken_across_a_counter_that_ran_over() {
        let start = Instant::now();
        let kept = Kept {
            energy: Some((u32::MAX - 99, start)),
            counters: None,
        };
        let visit = Visit {
            energy: Some((100, start + Duration::from_secs(2))),
            ..Visit::default()
        };
        let (made, _) = make(kept, visit, None, Some(1.0));
        assert_eq!(made.watts, Some(100.0), "200 counts of a joule over 2 s");
        assert_eq!(made.mhz, None, "no nominal clock, no clock");
    }

    /// Counters that went backwards - a core that slept, a machine that
    /// resumed - give no clock and no effective clock, and the next visit
    /// measures against them.
    #[test]
    fn counters_that_went_backwards_give_no_clock() {
        let start = Instant::now();
        let kept = Kept {
            energy: None,
            counters: Some(((5_000, 5_000), start)),
        };
        let now = start + Duration::from_secs(1);
        let visit = Visit {
            counters: Some(((1_000, 1_000), now)),
            ..Visit::default()
        };
        let (made, kept) = make(kept, visit, Some(3_600.0), None);
        assert_eq!((made.mhz, made.effective_mhz), (None, None));
        assert_eq!(kept.counters, Some(((1_000, 1_000), now)));

        // P0's counter back alone is enough, as in the template.
        let kept = Kept {
            energy: None,
            counters: Some(((5_000, 1_000), start)),
        };
        let visit = Visit {
            counters: Some(((1_000, 2_000), now)),
            ..Visit::default()
        };
        let (made, _) = make(kept, visit, Some(3_600.0), None);
        assert_eq!((made.mhz, made.effective_mhz), (None, None));
    }

    /// A core that answered nothing - one that could not be stood on, or
    /// whose registers refused - says nothing, and what was kept of it
    /// stays for the visit after.
    #[test]
    fn a_core_that_answered_nothing_says_nothing_and_keeps_what_it_had() {
        let start = Instant::now();
        let kept = Kept {
            energy: Some((1_000, start)),
            counters: Some(((10, 10), start)),
        };
        let (made, after) = make(kept, Visit::default(), Some(3_600.0), Some(1.0));
        assert_eq!(made, Made::default());
        assert_eq!(after, kept);
    }

    /// A stretch shorter than 10 ms makes no power, and leaves the earlier
    /// reading to measure the next visit against.
    #[test]
    fn a_stretch_too_short_makes_no_power() {
        let start = Instant::now();
        let kept = Kept {
            energy: Some((1_000, start)),
            counters: None,
        };
        let soon = Visit {
            energy: Some((1_010, start + Duration::from_millis(5))),
            ..Visit::default()
        };
        let (made, after) = make(kept, soon, None, Some(1.0));
        assert_eq!(made.watts, None);
        assert_eq!(after.energy, kept.energy);
    }
}
