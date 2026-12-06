// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command line tool whose whole job is printing what it saw"
)]

//! Reads the memory's standby list and cache through the performance
//! counters, beside what HardwareCockpit reads today, and prints both (ADR-0158:
//! "measure first").
//!
//! ```text
//! cargo run -p hwcockpit-hw --example probe-memory -- [file]
//! ```
//!
//! ADR-0158 found that `PERFORMANCE_INFORMATION.SystemCache`, which the
//! memory page calls the system cache, is "the size of the standby list plus
//! the system working set" - and the standby list is part of what is
//! available, not of what is used. The documented source of the standby list
//! is the "Memory" object of the performance counters, read through the
//! Performance Data Helper (`pdh.dll`). Whether the service may read them as
//! LocalSystem, and what one reading costs, is what this answers; run it as
//! the user and as LocalSystem, and compare. With a file name it writes what
//! it prints there as well.
//!
//! # What it does to the machine
//!
//! Nothing but asking: one PDH query of seven counters, collected six times a
//! second apart, and the two calls HardwareCockpit makes today. No driver, no
//! elevation needed, nothing written.
//!
//! # Where the comparison comes from
//!
//! The template reads the memory through .NET and `GlobalMemoryStatusEx`
//! (`LibreHardwareMonitorLib/Hardware/Memory/`), and has no standby list.
//! The counters are Microsoft's: `\Memory\Cache Bytes`, `\Memory\Standby
//! Cache Reserve Bytes`, `\Memory\Standby Cache Normal Priority Bytes`,
//! `\Memory\Standby Cache Core Bytes`, `\Memory\Free & Zero Page List
//! Bytes`, `\Memory\Modified Page List Bytes`, `\Memory\Available Bytes`, by
//! their English names through `PdhAddEnglishCounterW`, so that a German
//! Windows answers them as well.

use std::fmt::Write as _;

#[cfg(windows)]
fn main() {
    let report = probe();
    print!("{report}");
    if let Some(path) = std::env::args().nth(1)
        && let Err(error) = std::fs::write(&path, &report)
    {
        eprintln!("could not write {path}: {error}");
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Windows only.");
}

/// The counters, by their English path.
#[cfg(windows)]
const COUNTERS: [&str; 7] = [
    "\\Memory\\Cache Bytes",
    "\\Memory\\Standby Cache Reserve Bytes",
    "\\Memory\\Standby Cache Normal Priority Bytes",
    "\\Memory\\Standby Cache Core Bytes",
    "\\Memory\\Free & Zero Page List Bytes",
    "\\Memory\\Modified Page List Bytes",
    "\\Memory\\Available Bytes",
];

#[cfg(windows)]
fn probe() -> String {
    use std::time::{Duration, Instant};

    use windows::Win32::System::Performance::{
        PDH_FMT_COUNTERVALUE, PDH_FMT_LARGE, PDH_HCOUNTER, PDH_HQUERY, PdhAddEnglishCounterW,
        PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterValue, PdhOpenQueryW,
    };
    use windows::core::{HSTRING, PCWSTR};

    let mut out = String::new();
    let _ = writeln!(out, "probe-memory, ADR-0158");
    let _ = writeln!(
        out,
        "runs as LocalSystem: {}",
        std::env::var("USERNAME")
            .is_ok_and(|name| name.eq_ignore_ascii_case("SYSTEM") || name.ends_with('$'))
    );

    let mut query = PDH_HQUERY::default();
    // SAFETY: a null data source asks the live counters; `query` is a valid
    // place for the handle.
    let opened = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &raw mut query) };
    let _ = writeln!(out, "PdhOpenQueryW: 0x{opened:08X}");
    if opened != 0 {
        return out;
    }

    let mut counters: Vec<(&str, Option<PDH_HCOUNTER>)> = Vec::new();
    for path in COUNTERS {
        let mut counter = PDH_HCOUNTER::default();
        let wide = HSTRING::from(path);
        // SAFETY: the query is open, the path is a null terminated wide
        // string that lives across the call, `counter` a valid place.
        let added = unsafe { PdhAddEnglishCounterW(query, &wide, 0, &raw mut counter) };
        let _ = writeln!(out, "add {path}: 0x{added:08X}");
        counters.push((path, (added == 0).then_some(counter)));
    }

    for sample in 0..6 {
        if sample > 0 {
            std::thread::sleep(Duration::from_secs(1));
        }
        let started = Instant::now();
        // SAFETY: the query is open.
        let collected = unsafe { PdhCollectQueryData(query) };
        let took = started.elapsed();
        let _ = writeln!(
            out,
            "sample {sample}: collect 0x{collected:08X} in {} us",
            took.as_micros()
        );
        let mut standby: i64 = 0;
        for (path, counter) in &counters {
            let Some(counter) = counter else { continue };
            let mut value = PDH_FMT_COUNTERVALUE::default();
            // SAFETY: the counter belongs to the query; `value` is a valid
            // place; the type is not asked for.
            let read = unsafe {
                PdhGetFormattedCounterValue(*counter, PDH_FMT_LARGE, None, &raw mut value)
            };
            // SAFETY: asked as PDH_FMT_LARGE, so the large member is the one
            // written.
            let bytes = unsafe { value.Anonymous.largeValue };
            if path.contains("Standby") && read == 0 {
                standby += bytes;
            }
            let _ = writeln!(
                out,
                "  {path}: 0x{read:08X} status 0x{:08X} = {bytes}",
                value.CStatus
            );
        }
        let _ = writeln!(out, "  standby (the three summed): {standby}");
        today(&mut out);
    }

    // SAFETY: opened above and closed once.
    let closed = unsafe { PdhCloseQuery(query) };
    let _ = writeln!(out, "PdhCloseQuery: 0x{closed:08X}");
    out
}

/// What HardwareCockpit reads today: `GlobalMemoryStatusEx` and
/// `GetPerformanceInfo` (`hwcockpit_hw::memory::read`).
#[cfg(windows)]
fn today(out: &mut String) {
    use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut status = MEMORYSTATUSEX {
        dwLength: u32::try_from(size_of::<MEMORYSTATUSEX>()).unwrap_or(0),
        ..MEMORYSTATUSEX::default()
    };
    // SAFETY: a valid MEMORYSTATUSEX with its length set.
    let memory = unsafe { GlobalMemoryStatusEx(&raw mut status) }.is_ok();
    let mut performance = PERFORMANCE_INFORMATION {
        cb: u32::try_from(size_of::<PERFORMANCE_INFORMATION>()).unwrap_or(0),
        ..PERFORMANCE_INFORMATION::default()
    };
    // SAFETY: a valid PERFORMANCE_INFORMATION and its own length.
    let info = unsafe { GetPerformanceInfo(&raw mut performance, performance.cb) }.is_ok();
    let page = performance.PageSize as u64;
    let _ = writeln!(
        out,
        "  today: GlobalMemoryStatusEx {memory} total {} available {} used {}; GetPerformanceInfo {info} SystemCache {}",
        status.ullTotalPhys,
        status.ullAvailPhys,
        status.ullTotalPhys.saturating_sub(status.ullAvailPhys),
        (performance.SystemCache as u64).saturating_mul(page)
    );
}
