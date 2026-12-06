// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How busy each core has been (ADR-0049, F-050).
//!
//! Load is the one processor reading that is not in a register. No chip
//! counts how busy a core was - only the operating system knows, because it
//! is the one deciding when a core has something to do. So this needs no
//! driver and no rights, unlike everything else in this module.
//!
//! # The interface, and why this one
//!
//! `NtQuerySystemInformation` with `SystemProcessorPerformanceInformation`:
//! idle, kernel and user ticks per logical processor, and the load is
//! `1 - dIdle/dTotal`. It is what LibreHardwareMonitor uses
//! (`CpuLoad.cs:65`, `:97-98`, `:186`) and what every Windows tool uses.
//!
//! The class is documented as subject to change. The guard against that is
//! not hope: the call reports how many bytes it wrote, and a class that
//! changed shape would return a length that is not a whole number of these
//! structures. That is checked, and a mismatch reads as "no load" rather
//! than as numbers from a structure that means something else now.
//!
//! PDH counters were the documented alternative and were rejected in
//! ADR-0049: their names are localised, so the counter this needs is called
//! something else on a German Windows - in a program that ships in two
//! languages, that is a fault line for no gain.
//!
//! # Per core, not per thread
//!
//! Windows counts logical processors; this crate reports cores, because the
//! temperature and the clock are per core and a page with sixteen of two and
//! twenty-two of the third is a page where nothing lines up (ADR-0049). The
//! threads of a core are summed before the division, so a core with one of two
//! threads busy reads fifty percent.

use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS};

use super::cores::Core;

/// `SystemProcessorPerformanceInformation`. The number is the interface;
/// the name is not exported by the crate.
const PROCESSOR_PERFORMANCE: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(8);

/// As many logical processors as one group can hold, which is the most this
/// call reports in one answer.
const MAX_LOGICAL: usize = 64;

/// What the call writes per logical processor.
///
/// Declared here rather than taken from the crate, which does not export it.
/// The layout is Microsoft's and has not moved since Windows NT; the size
/// check at the call site is what would notice if it did.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct PerformanceInformation {
    idle_time: i64,
    kernel_time: i64,
    user_time: i64,
    dpc_time: i64,
    interrupt_time: i64,
    interrupt_count: u32,
    /// Named, because a padding field that is not named is a field the
    /// compiler may lay out differently than the caller expects.
    _padding: u32,
}

/// The ticks of one logical processor at one moment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Ticks {
    idle: u64,
    total: u64,
}

/// The load of each core, which needs two moments to exist.
#[derive(Debug, Default)]
pub(super) struct CoreLoad {
    /// What each logical processor stood at last time, by its number.
    last: Vec<Ticks>,
}

impl CoreLoad {
    /// The load of each core in percent, in the order `cores` lists them.
    ///
    /// `None` for a core on the first call and wherever the ticks went
    /// backwards - a load is a difference, and one reading of a counter is
    /// not one. Empty where the call itself said nothing.
    pub(super) fn read(&mut self, cores: &[Core]) -> Vec<Option<f32>> {
        let Some(now) = ticks() else {
            return Vec::new();
        };
        let before = std::mem::replace(&mut self.last, now.clone());

        cores
            .iter()
            .map(|core| {
                let mut idle = 0u64;
                let mut total = 0u64;
                for thread in core.threads() {
                    let (Some(now), Some(before)) = (now.get(thread), before.get(thread)) else {
                        return None;
                    };
                    idle += now.idle.checked_sub(before.idle)?;
                    total += now.total.checked_sub(before.total)?;
                }
                busy(idle, total)
            })
            .collect()
    }
}

/// Busy share in percent, from the idle and total ticks of one stretch.
///
/// `None` for a stretch with no ticks in it at all: that is a moment with no
/// time in it, not a core that did nothing.
fn busy(idle: u64, total: u64) -> Option<f32> {
    if total == 0 {
        return None;
    }
    // In whole per mille, like the clock and for the same reason: the tick
    // counts run past what an f32 holds exactly.
    let idle_share = u128::from(idle) * 1000 / u128::from(total);
    let busy_share = 1000u128.saturating_sub(idle_share);
    let per_mille = u16::try_from(busy_share).ok()?;
    Some(f32::from(per_mille) / 10.0)
}

/// The ticks of every logical processor, now.
fn ticks() -> Option<Vec<Ticks>> {
    let mut buffer = [PerformanceInformation::default(); MAX_LOGICAL];
    let mut written = 0u32;
    let bytes = u32::try_from(size_of_val(&buffer)).ok()?;

    // SAFETY: the buffer is `bytes` long and the call writes at most that
    // much; `written` is a single out parameter. The class is a read of
    // system counters and touches nothing of this process's.
    let status = unsafe {
        NtQuerySystemInformation(
            PROCESSOR_PERFORMANCE,
            buffer.as_mut_ptr().cast(),
            bytes,
            &raw mut written,
        )
    };
    if status.is_err() {
        return None;
    }

    // The guard the module header promises. A class that changed shape
    // returns a length that is not a whole number of these structures, and
    // then the bytes mean something other than what this file says.
    let size = size_of::<PerformanceInformation>();
    let written = usize::try_from(written).ok()?;
    if size == 0 || written % size != 0 || written == 0 {
        return None;
    }

    Some(
        buffer
            .iter()
            .take(written / size)
            .map(|entry| Ticks {
                idle: entry.idle_time.unsigned_abs(),
                // Kernel time includes idle time on Windows, so the two
                // together are the whole stretch. Subtracting idle here
                // would count it twice (`CpuLoad.cs:97-98`).
                total: entry.kernel_time.unsigned_abs() + entry.user_time.unsigned_abs(),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The structure is the size the call writes per processor.
    ///
    /// Five eight byte times, a count and its padding. If this ever fails,
    /// the layout moved and every number read through it means something
    /// else - which is exactly what the length check at the call site is
    /// there to notice at run time.
    #[test]
    fn the_structure_is_the_size_windows_writes() {
        assert_eq!(size_of::<PerformanceInformation>(), 48);
    }

    /// Busy is what was not idle.
    #[test]
    fn a_load_is_the_share_that_was_not_idle() {
        assert_eq!(busy(0, 1_000), Some(100.0), "nothing idle");
        assert_eq!(busy(1_000, 1_000), Some(0.0), "all idle");
        assert_eq!(busy(750, 1_000), Some(25.0));

        // Tick counts past what an f32 holds exactly. A machine up for a
        // month counts this far between two cycles of the loop.
        assert_eq!(busy(3_000_000_000, 4_000_000_000), Some(25.0));
    }

    /// A stretch with no time in it is not a core that did nothing.
    #[test]
    fn no_time_at_all_is_no_reading() {
        assert_eq!(busy(0, 0), None);
    }

    /// Idle above total cannot happen and must not become a negative load.
    ///
    /// It would mean the two counters were read from different moments. The
    /// answer is nought percent busy rather than a number below it.
    #[test]
    fn more_idle_than_total_does_not_go_below_nought() {
        assert_eq!(busy(2_000, 1_000), Some(0.0));
    }
}
