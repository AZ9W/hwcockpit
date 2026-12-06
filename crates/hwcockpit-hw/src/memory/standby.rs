// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The memory's standby list, from the performance counters (ADR-0158).
//!
//! Windows keeps pages whose contents it may still want on the standby list,
//! and hands them out the moment a program asks: they count as available, not
//! as used (`PERFORMANCE_INFORMATION.PhysicalAvailable`, "the sum of the size
//! of the standby, free, and zero lists"). The documented source of the list
//! is the "Memory" object of the performance counters - `Standby Cache
//! Reserve Bytes`, `Standby Cache Normal Priority Bytes` and `Standby Cache
//! Core Bytes`, which add up to it - read through the Performance Data Helper.
//!
//! # Measured before it was built
//!
//! With `examples/probe-memory.rs` on 2026-10-16: on a notebook as
//! the user and on the test machine as LocalSystem, every call answered, and
//! the three counters plus `Free & Zero Page List Bytes` came to what
//! `GlobalMemoryStatusEx` calls available, to the byte (notebook 3,257,671,680
//! and 943,796,224 make 4,201,467,904; test machine 9,553,682,432 and
//! 2,644,623,360 make 12,198,305,792). A collection took 38 to 167 µs.
//!
//! # By their English names, loaded, not linked
//!
//! `PdhAddEnglishCounterW`, so that a German Windows - whose counters are
//! "Standbycache-Reservebytes" and so on - answers the same paths. `pdh.dll`
//! is loaded from System32 when the reader is made and every function looked
//! up, as `wlanapi.dll` is in `hwcockpit_platform::wireless` (hard rule 8): without it
//! the reader is not made, and the caller falls back.
//!
//! Nothing to port: the template reads `GlobalMemoryStatusEx` alone and has
//! no standby list (`LibreHardwareMonitorLib/Hardware/Memory/MemoryWindows.cs`).

#[cfg(windows)]
pub use loaded::Counters;

/// Where there is no Windows there are no performance counters.
#[cfg(not(windows))]
#[derive(Debug)]
pub struct Counters;

#[cfg(not(windows))]
impl Counters {
    /// Never opens.
    #[must_use]
    pub fn open() -> Option<Self> {
        None
    }

    /// Nothing to read.
    pub fn standby(&mut self) -> Option<u64> {
        None
    }
}

#[cfg(windows)]
mod loaded {
    use windows::Win32::Foundation::{FreeLibrary, HMODULE};
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    use windows::Win32::System::Performance::{
        PDH_FMT, PDH_FMT_COUNTERVALUE, PDH_FMT_LARGE, PDH_HCOUNTER, PDH_HQUERY,
    };
    use windows::core::{HSTRING, PCSTR, PCWSTR, w};

    type FnOpen = unsafe extern "system" fn(PCWSTR, usize, *mut PDH_HQUERY) -> u32;
    type FnAdd = unsafe extern "system" fn(PDH_HQUERY, PCWSTR, usize, *mut PDH_HCOUNTER) -> u32;
    type FnCollect = unsafe extern "system" fn(PDH_HQUERY) -> u32;
    type FnValue = unsafe extern "system" fn(
        PDH_HCOUNTER,
        PDH_FMT,
        *mut u32,
        *mut PDH_FMT_COUNTERVALUE,
    ) -> u32;
    type FnClose = unsafe extern "system" fn(PDH_HQUERY) -> u32;

    /// The three counters that add up to the standby list.
    const STANDBY: [&str; 3] = [
        "\\Memory\\Standby Cache Reserve Bytes",
        "\\Memory\\Standby Cache Normal Priority Bytes",
        "\\Memory\\Standby Cache Core Bytes",
    ];

    /// `pdh.dll`, freed when dropped - after the query, since a field is
    /// dropped after the structure holding it.
    struct Module(HMODULE);

    impl Drop for Module {
        fn drop(&mut self) {
            // SAFETY: the module came from LoadLibraryExW and is freed once.
            let _ = unsafe { FreeLibrary(self.0) };
        }
    }

    /// An open query of the three standby counters.
    pub struct Counters {
        query: PDH_HQUERY,
        handles: [PDH_HCOUNTER; 3],
        collect: FnCollect,
        value: FnValue,
        close: FnClose,
        /// Held only to be freed, and last.
        _module: Module,
    }

    // SAFETY: the query and counter handles are plain values PDH hands out
    // for the life of the query, not bound to the thread that opened them,
    // and the function pointers point into a module that stays loaded while
    // this lives. Moving the value hands all of it over at once. It is not
    // `Sync`, so no two threads call into it together (this used to
    // argue from "one thread at a time", which is the case for `Sync`).
    unsafe impl Send for Counters {}

    impl std::fmt::Debug for Counters {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter
                .debug_struct("standby::Counters")
                .finish_non_exhaustive()
        }
    }

    impl Drop for Counters {
        fn drop(&mut self) {
            // SAFETY: the query was opened by `PdhOpenQueryW` and is closed
            // once, here, before the module is freed.
            let _ = unsafe { (self.close)(self.query) };
        }
    }

    /// Looks a function up in the module, or gives up on the whole.
    macro_rules! resolve {
        ($module:expr, $name:literal, $ty:ty) => {{
            // SAFETY: `$module` is loaded; the name is a null terminated
            // literal.
            let address = unsafe { GetProcAddress($module, PCSTR(concat!($name, "\0").as_ptr())) };
            // SAFETY: `pdh.dll` exports this function with the signature
            // `pdh.h` declares, which `$ty` copies from the `windows` crate's
            // own binding; the transmute only changes the pointer's type.
            unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(address?) }
        }};
    }

    impl Counters {
        /// The query, or nothing where `pdh.dll` or one of the counters is
        /// not there.
        #[must_use]
        pub fn open() -> Option<Self> {
            // SAFETY: the name is a null terminated literal. From System32
            // only, so that a planted DLL beside the service is never loaded
            // (threat T7 in the security model).
            let module = Module(
                unsafe { LoadLibraryExW(w!("pdh.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
                    .ok()?,
            );
            let open = resolve!(module.0, "PdhOpenQueryW", FnOpen);
            let add = resolve!(module.0, "PdhAddEnglishCounterW", FnAdd);
            let collect = resolve!(module.0, "PdhCollectQueryData", FnCollect);
            let value = resolve!(module.0, "PdhGetFormattedCounterValue", FnValue);
            let close = resolve!(module.0, "PdhCloseQuery", FnClose);

            let mut query = PDH_HQUERY::default();
            // SAFETY: a null data source asks the live counters; `query` is a
            // valid place for the handle.
            if unsafe { open(PCWSTR::null(), 0, &raw mut query) } != 0 {
                return None;
            }
            let mut opened = Self {
                query,
                handles: [PDH_HCOUNTER::default(); 3],
                collect,
                value,
                close,
                _module: module,
            };
            for (slot, path) in opened.handles.iter_mut().zip(STANDBY) {
                let wide = HSTRING::from(path);
                // SAFETY: the query is open, the path a null terminated wide
                // string that lives across the call, `slot` a valid place.
                if unsafe { add(opened.query, PCWSTR(wide.as_ptr()), 0, slot) } != 0 {
                    // Dropped here: the query is closed and the module freed.
                    return None;
                }
            }
            Some(opened)
        }

        /// The standby list in bytes, this moment - or nothing where the
        /// collection or a counter failed.
        pub fn standby(&mut self) -> Option<u64> {
            // SAFETY: the query is open.
            if unsafe { (self.collect)(self.query) } != 0 {
                return None;
            }
            let mut sum: u64 = 0;
            for counter in self.handles {
                let mut value = PDH_FMT_COUNTERVALUE::default();
                // SAFETY: the counter belongs to the query; `value` is a valid
                // place; the type is not asked for.
                let read = unsafe {
                    (self.value)(counter, PDH_FMT_LARGE, std::ptr::null_mut(), &raw mut value)
                };
                if read != 0 || value.CStatus != 0 {
                    return None;
                }
                // SAFETY: asked as PDH_FMT_LARGE, so the large member is the
                // one written.
                let bytes = unsafe { value.Anonymous.largeValue };
                sum = sum.checked_add(u64::try_from(bytes).ok()?)?;
            }
            Some(sum)
        }
    }
}
