// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Memory sensors (F-035, ADR-0032).
//!
//! # What the system says about itself
//!
//! Two documented calls, no driver, no privilege and no vendor library, so
//! this works in the read-only mode of F-046 as well:
//!
//! - **`GlobalMemoryStatusEx`** for the physical memory (total, available)
//!   and for the commit - what Windows has promised altogether, memory and
//!   page file together.
//! - **The performance counters** for the standby list ([`standby`],
//!   ADR-0158).
//!
//! Used is what is not available: Windows has no counter for "used", and
//! the difference is what the Task Manager shows as in use.
//!
//! # Standby, and what was called the cache
//!
//! Until 2026-10-16 this read `PERFORMANCE_INFORMATION.SystemCache` as "the
//! system cache", and the window took programs to be used minus it. Microsoft
//! defines that field as "the size of the standby list plus the system
//! working set" - and the standby list is part of what is available, so it
//! was never in "used". The programs came out short by the standby list on
//! every machine, and at nought on the test machine a quarter of an hour
//! after its start (9,934,663,680 bytes of "cache" against 4,916,768,768
//! used; ADR-0158). This head said then that standby was missing on purpose;
//! it was most of that field.
//!
//! Now the standby list itself, from the counters, so that in use, standby
//! and free add up to the total. Where the counters cannot be read the field
//! is taken as it was - capped at what is available, which is where its
//! standby part belongs - and [`Usage::standby_counted`] says which it was.
//!
//! # What the modules are
//!
//! Their place, size, kind and speed, from the firmware's SMBIOS table
//! ([`firmware`], ADR-0154): not a reading, read once.
//!
//! # Module temperatures
//!
//! From the sensors on the modules over the SMBus ([`spd`], ADR-0180): read
//! only, through the official PawnIO modules `SmbusI801` and `SmbusPIIX4`,
//! and only where the firmware's table names DDR3, DDR4 or DDR5 - soldered
//! memory has nothing on the bus. Built and tested against constructed
//! registers; no machine at hand has shown a module temperature yet.
//!
//! # The memory controller's registers
//!
//! Through `IntelMCHBAR` ([`mchbar`], ADR-0187): its timings, channels and
//! counters, for the detailed hardware report with its tick `--registers`
//! and the probes alone - not a reading of the service.

pub mod firmware;
pub mod jedec;
mod jep106;
pub mod mchbar;
pub mod spd;
pub mod standby;

use crate::HwError;

/// What the system says about its memory, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    /// Physical memory in the machine.
    pub physical_total: u64,
    /// Of that, what is not available - what is called "used".
    pub physical_used: u64,
    /// What Windows may promise altogether: memory plus page file.
    pub commit_total: u64,
    /// Of that, what it has promised.
    pub commit_used: u64,
    /// The standby list: pages Windows keeps with their old contents and
    /// hands out at once - part of what is available, not of what is used
    /// (ADR-0158).
    pub standby: u64,
    /// Whether [`standby`](Self::standby) came from the performance
    /// counters, or is the approximation from `GetPerformanceInfo` the
    /// module's head describes.
    pub standby_counted: bool,
}

impl Usage {
    /// Used as a share of the whole, in percent - or `None` without a whole
    /// to share, which would be a machine without memory.
    pub fn physical_load(&self) -> Option<f64> {
        share(self.physical_used, self.physical_total)
    }

    /// The same for the commit: how much of what may be promised is.
    pub fn commit_load(&self) -> Option<f64> {
        share(self.commit_used, self.commit_total)
    }
}

/// A part of a whole, in percent.
fn share(part: u64, whole: u64) -> Option<f64> {
    if whole == 0 {
        return None;
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "a double holds every byte count a machine can have to the exact integer"
    )]
    Some(part as f64 / whole as f64 * 100.0)
}

/// Reads what the system says about its memory, the standby list through
/// `counters` where there are any (ADR-0158).
///
/// # Errors
///
/// [`HwError::Access`] when `GlobalMemoryStatusEx` or `GetPerformanceInfo`
/// fails. Standby counters that cannot be read are no error: the system cache
/// stands in for them.
#[cfg(windows)]
pub fn read(counters: Option<&mut standby::Counters>) -> Result<Usage, HwError> {
    use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut status = MEMORYSTATUSEX {
        dwLength: u32::try_from(size_of::<MEMORYSTATUSEX>()).unwrap_or(0),
        ..MEMORYSTATUSEX::default()
    };
    // SAFETY: `status` is a valid MEMORYSTATUSEX whose `dwLength` says how
    // long it is, which is what the call expects.
    unsafe { GlobalMemoryStatusEx(&raw mut status) }
        .map_err(|error| HwError::Access(format!("GlobalMemoryStatusEx: {error}")))?;

    let mut performance = PERFORMANCE_INFORMATION {
        cb: u32::try_from(size_of::<PERFORMANCE_INFORMATION>()).unwrap_or(0),
        ..PERFORMANCE_INFORMATION::default()
    };
    // SAFETY: `performance` is a valid PERFORMANCE_INFORMATION and the
    // length passed is its own.
    unsafe { GetPerformanceInfo(&raw mut performance, performance.cb) }
        .map_err(|error| HwError::Access(format!("GetPerformanceInfo: {error}")))?;

    let page = performance.PageSize as u64;
    let counted = counters.and_then(standby::Counters::standby);
    let approximated = (performance.SystemCache as u64).saturating_mul(page);
    Ok(Usage {
        physical_total: status.ullTotalPhys,
        physical_used: status.ullTotalPhys.saturating_sub(status.ullAvailPhys),
        commit_total: status.ullTotalPageFile,
        commit_used: status
            .ullTotalPageFile
            .saturating_sub(status.ullAvailPageFile),
        // Never more than what is available: the standby list is part of it.
        standby: counted.unwrap_or(approximated).min(status.ullAvailPhys),
        standby_counted: counted.is_some(),
    })
}

/// Memory sensors - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn read(_counters: Option<&mut standby::Counters>) -> Result<Usage, HwError> {
    Err(HwError::Unsupported(
        "memory is a Windows matter".to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_of_nothing_is_nothing_rather_than_a_division() {
        assert_eq!(share(0, 0), None);
        assert_eq!(share(5, 0), None);
    }

    #[test]
    fn a_share_is_a_percentage() {
        assert_eq!(share(0, 8), Some(0.0));
        assert_eq!(share(2, 8), Some(25.0));
        assert_eq!(share(8, 8), Some(100.0));
    }

    /// The standby list from the counters (ADR-0158): counted, and inside
    /// what is available - which is where it belongs and what `used` is not.
    #[test]
    #[cfg(windows)]
    fn the_standby_list_is_counted_and_part_of_what_is_available() {
        let mut counters = standby::Counters::open().expect("pdh.dll and its memory counters");
        let usage = read(Some(&mut counters)).expect("Windows answers about its own memory");
        assert!(usage.standby_counted, "{usage:?}");
        assert!(
            usage.standby <= usage.physical_total - usage.physical_used,
            "{usage:?}"
        );

        // Without the counters the approximation is said as one.
        let guessed = read(None).expect("Windows answers about its own memory");
        assert!(!guessed.standby_counted);
        assert!(guessed.standby <= guessed.physical_total - guessed.physical_used);
    }

    #[test]
    #[cfg(windows)]
    fn the_machine_says_something_plausible_about_its_memory() {
        // Reads the running machine: no driver, no rights, nothing written.
        let usage = read(None).expect("Windows answers about its own memory");

        assert!(usage.physical_total > 0, "{usage:?}");
        assert!(usage.physical_used <= usage.physical_total, "{usage:?}");
        assert!(
            usage.commit_total >= usage.physical_total,
            "the commit covers memory and page file: {usage:?}"
        );
        assert!(usage.commit_used <= usage.commit_total, "{usage:?}");
        let load = usage.physical_load().expect("a machine with memory");
        assert!((0.0..=100.0).contains(&load), "{load}");
    }
}
