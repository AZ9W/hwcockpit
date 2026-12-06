// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The named locks taken around a request and its answer (ADR-0182).
//!
//! A device that is asked answers whoever asked last. Where a maker's own
//! software asks the same device, a question of HardwareCockpit's between its
//! question and its read would hand it HardwareCockpit's answer, and the other way
//! round. The template takes a system wide mutex around each such exchange:
//! `Global\RazerReadWriteGuardMutex`, the name the Razer software uses, and
//! `Global\Access_USB_Sensors` for the MSI coolers
//! (LibreHardwareMonitor 0.9.6, `Hardware/Mutexes.cs`, lines 24-25).
//!
//! # Opened, never created
//!
//! Unlike the bus lock (`crate::motherboard::bus_lock`, ADR-0101), these are
//! only opened. A lock somebody else's software creates is theirs to create:
//! made here first, with a descriptor of HardwareCockpit's, it could shut that
//! software out of its own lock. Where nobody has made it, nobody is asking
//! the device, and the exchange needs no lock - [`take`] then answers
//! `Ok(None)` and the caller goes ahead. It is looked for again at every
//! exchange, so software started later is found.

use std::time::Duration;

use crate::HwError;

/// The lock the Razer software takes around its requests
/// (LibreHardwareMonitor 0.9.6, `Hardware/Mutexes.cs`, line 24).
pub(crate) const RAZER: &str = r"Global\RazerReadWriteGuardMutex";

/// The lock taken around the requests to the USB sensors of MSI's coolers
/// (LibreHardwareMonitor 0.9.6, `Hardware/Mutexes.cs`, line 25;
/// `Hardware/Controller/MSI/MsiCoreLiquidController.cs`, lines 406-436).
pub(crate) const USB_SENSORS: &str = r"Global\Access_USB_Sensors";

#[cfg(windows)]
mod imp {
    use super::{Duration, HwError};
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_FILE_NOT_FOUND, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows::Win32::System::Threading::{
        OpenMutexW, ReleaseMutex, SYNCHRONIZATION_ACCESS_RIGHTS, WaitForSingleObject,
    };
    use windows::core::PCWSTR;

    /// `SYNCHRONIZE` and `MUTEX_MODIFY_STATE`: waiting and releasing, which
    /// is all that taking turns needs.
    const USE_ONLY: SYNCHRONIZATION_ACCESS_RIGHTS = SYNCHRONIZATION_ACCESS_RIGHTS(0x0010_0001);

    /// A held lock. Released and closed when dropped.
    #[derive(Debug)]
    pub(crate) struct Guard {
        handle: HANDLE,
    }

    /// Takes the lock `name` if somebody made it, waiting at most `timeout`.
    ///
    /// `Ok(None)` where no such lock exists: nobody else asks the device.
    pub(crate) fn take(name: &'static str, timeout: Duration) -> Result<Option<Guard>, HwError> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: the name is null terminated and outlives the call; nothing
        // is created, an existing object is opened with the two rights that
        // waiting and releasing need.
        let handle = match unsafe { OpenMutexW(USE_ONLY, false, PCWSTR(wide.as_ptr())) } {
            Ok(handle) => handle,
            Err(error) if error.code() == ERROR_FILE_NOT_FOUND.to_hresult() => return Ok(None),
            Err(_) => return Err(HwError::BusRefused { mutex: name }),
        };
        wait_on(name, handle, timeout).map(Some)
    }

    /// Waits at most `timeout` on `handle`, opened for the lock `name`: the
    /// guard where the wait is won; otherwise the handle closed and why.
    ///
    /// Apart from [`take`] so that a test can hand it a handle the wait
    /// fails on.
    pub(super) fn wait_on(
        name: &'static str,
        handle: HANDLE,
        timeout: Duration,
    ) -> Result<Guard, HwError> {
        let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: `handle` was opened by the caller, is handed over to this
        // function, and is closed only by it or by the guard's drop.
        let wait = unsafe { WaitForSingleObject(handle, millis) };
        if wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED {
            return Ok(Guard { handle });
        }
        // A timeout is somebody else holding the lock. Anything else -
        // `WAIT_FAILED` - is this call going wrong, and said with what Windows
        // says of it, as the bus lock says it. Read before
        // `CloseHandle`, which may set the thread's last error anew.
        let failure = (wait != WAIT_TIMEOUT).then(windows::core::Error::from_thread);
        // SAFETY: as above; the handle is not used after this.
        let _ = unsafe { CloseHandle(handle) };
        Err(match failure {
            None => HwError::BusBusy {
                mutex: name,
                waited_ms: timeout.as_millis(),
            },
            Some(error) => HwError::Access(format!("waiting for {name} failed: {error}")),
        })
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            // SAFETY: this guard owns the wait it won and releases it once.
            // Errors cannot be handled in drop.
            let _ = unsafe { ReleaseMutex(self.handle) };
            // SAFETY: the handle was opened by `take` and is closed once,
            // here, after its release.
            let _ = unsafe { CloseHandle(self.handle) };
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{Duration, HwError};

    /// Placeholder so the crate builds for tooling on other systems.
    #[derive(Debug)]
    pub(crate) struct Guard;

    /// No named locks outside Windows: nobody else to take turns with.
    pub(crate) fn take(_name: &'static str, _timeout: Duration) -> Result<Option<Guard>, HwError> {
        Ok(None)
    }
}

pub(crate) use imp::take;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_nobody_made_is_not_made_here() {
        // A name no software uses: opening it finds nothing, and nothing is
        // created - the next look finds nothing either.
        let name = r"Global\HardwareCockpit-test-lock-nobody-makes";
        assert!(matches!(take(name, Duration::from_millis(10)), Ok(None)));
        assert!(matches!(take(name, Duration::from_millis(10)), Ok(None)));
    }

    /// A wait that fails is said with what Windows says of it, not as a
    /// failure without a reason. A handle
    /// opened without `SYNCHRONIZE` cannot be waited on: the wait answers
    /// `WAIT_FAILED`, and the thread's last error says access was denied.
    #[test]
    #[cfg(windows)]
    fn a_failed_wait_is_said_with_the_reason_windows_gives() {
        use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED};
        use windows::Win32::System::Threading::{
            CreateMutexW, OpenMutexW, SYNCHRONIZATION_ACCESS_RIGHTS,
        };
        use windows::core::PCWSTR;

        let name: &'static str = Box::leak(
            format!(r"Local\HardwareCockpit-test-guard-{}", std::process::id()).into_boxed_str(),
        );
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: the name is null terminated and outlives the call; no
        // security attributes means the default.
        let made = unsafe { CreateMutexW(None, false, PCWSTR(wide.as_ptr())) }.expect("made");
        // `MUTEX_MODIFY_STATE` alone: releasing, not waiting.
        // SAFETY: as above; the object exists, made just now.
        let opened = unsafe {
            OpenMutexW(
                SYNCHRONIZATION_ACCESS_RIGHTS(0x0001),
                false,
                PCWSTR(wide.as_ptr()),
            )
        }
        .expect("opened");

        let answer = imp::wait_on(name, opened, Duration::from_millis(10));
        // SAFETY: made above, closed once, here; `opened` was closed by the
        // failed wait.
        let _ = unsafe { CloseHandle(made) };

        let reason = windows::core::Error::from_hresult(ERROR_ACCESS_DENIED.to_hresult());
        match answer {
            Err(HwError::Access(said)) => {
                assert_eq!(said, format!("waiting for {name} failed: {reason}"));
            }
            other => panic!("a failed wait, not {other:?}"),
        }
    }
}
