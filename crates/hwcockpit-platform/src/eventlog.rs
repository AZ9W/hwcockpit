// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Windows application log (ADR-0030, ADR-0031).
//!
//! Where an administrator and their tools look first, and where the service
//! puts the few things they have to know: it could not start, the emergency
//! rule took hold or let go, a control could not be handed back, a recovery
//! run rescued one, the configuration is unreadable, the loop stalled, a
//! panic. Everything else stays in the service's own file.
//!
//! # A source, registered once
//!
//! Windows finds the text of an event through the source registered under
//! `HKLM\SYSTEM\CurrentControlSet\Services\EventLog\Application\<name>`,
//! whose `EventMessageFile` names a program with a message table in it
//! (`hwcockpitd`'s `build.rs`). [`register_source`] writes that key, which
//! takes administrator rights and therefore happens at installation;
//! [`unregister_source`] removes it again.
//!
//! Every message in that table is `%1`, so the words are the service's and
//! the identifier is only what an administrator filters by.
//!
//! # Off unless somebody asks for it
//!
//! Writing there is a setting, off by default (ADR-0031). This module knows
//! nothing of that: it opens a source and reports what it is given. Whether
//! anything is given is the caller's business.

use std::path::Path;

use crate::PlatformError;

/// Where the sources of the application log are registered.
///
/// Public because the uninstaller removes the service's source itself where
/// the service's program is missing (ADR-0237), and a test holds its script to
/// this key (`the_uninstaller_removes_what_it_deregisters` in
/// `crates/hwcockpit-ui/src/installer_script.rs`).
pub const SOURCES: &str = r"SYSTEM\CurrentControlSet\Services\EventLog\Application";

/// What kind of entry an event is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Something happened that somebody may want to know.
    Information,
    /// Something went wrong and was survived.
    Warning,
    /// Something went wrong.
    Error,
}

/// An open source in the application log.
#[derive(Debug)]
pub struct Source {
    handle: isize,
}

// SAFETY: the handle is an opaque kernel value this type owns; `ReportEvent`
// may be called from any thread.
unsafe impl Send for Source {}
// SAFETY: nothing here is mutated through a shared reference.
unsafe impl Sync for Source {}

/// Opens the source `name` for writing.
///
/// Works whether or not the source is registered: Windows then writes to the
/// application log anyway, and the event viewer puts an error in front of
/// every entry because it finds no text. That is why installation registers
/// it (see [`register_source`]).
///
/// # Errors
///
/// [`PlatformError::Call`] when `RegisterEventSource` returns no handle.
#[cfg(windows)]
pub fn open(name: &str) -> Result<Source, PlatformError> {
    use windows::Win32::System::EventLog::RegisterEventSourceW;
    use windows::core::PCWSTR;

    let source = wide(name);
    // SAFETY: no server name means this machine, and the source name is a
    // null-terminated wide string that outlives the call.
    let handle = unsafe { RegisterEventSourceW(PCWSTR::null(), PCWSTR(source.as_ptr())) }.map_err(
        |error| PlatformError::Call {
            call: "RegisterEventSource",
            source: std::io::Error::from(error),
        },
    )?;
    Ok(Source {
        handle: handle.0 as isize,
    })
}

/// The application log - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn open(name: &str) -> Result<Source, PlatformError> {
    let _ = name;
    Ok(Source { handle: 0 })
}

#[cfg(windows)]
impl Source {
    /// Writes one entry: `id` decides which message of the table is used,
    /// `text` is what it inserts.
    ///
    /// # Errors
    ///
    /// [`PlatformError::Call`] when `ReportEvent` does not write the entry.
    pub fn report(&self, kind: Kind, id: u32, text: &str) -> Result<(), PlatformError> {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::EventLog::{
            EVENTLOG_ERROR_TYPE, EVENTLOG_INFORMATION_TYPE, EVENTLOG_WARNING_TYPE, ReportEventW,
        };
        use windows::core::PCWSTR;

        let kind = match kind {
            Kind::Information => EVENTLOG_INFORMATION_TYPE,
            Kind::Warning => EVENTLOG_WARNING_TYPE,
            Kind::Error => EVENTLOG_ERROR_TYPE,
        };
        let line = wide(text);
        let strings = [PCWSTR(line.as_ptr())];
        // SAFETY: the handle came from RegisterEventSource; the one string
        // is null-terminated and lives until the call returns. No category,
        // no user and no raw data.
        unsafe {
            ReportEventW(
                HANDLE(self.handle as *mut core::ffi::c_void),
                kind,
                0,
                id,
                None,
                0,
                Some(&strings),
                None,
            )
        }
        .map_err(|error| PlatformError::Call {
            call: "ReportEvent",
            source: std::io::Error::from(error),
        })
    }
}

/// The application log - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
impl Source {
    /// Reporting is a Windows matter.
    pub fn report(&self, kind: Kind, id: u32, text: &str) -> Result<(), PlatformError> {
        let _ = (kind, id, text);
        Ok(())
    }
}

#[cfg(windows)]
impl Drop for Source {
    fn drop(&mut self) {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::EventLog::DeregisterEventSource;

        if self.handle != 0 {
            // SAFETY: the handle is this value's own and is closed once.
            let _ = unsafe { DeregisterEventSource(HANDLE(self.handle as *mut core::ffi::c_void)) };
        }
    }
}

/// Registers the source `name`, with `program` as the file the text comes
/// from. Needs administrator rights.
///
/// Writing it again is how it is kept up to date: the program moves when it
/// is installed somewhere else.
///
/// # Errors
///
/// [`PlatformError::Call`] when the source's key under `HKEY_LOCAL_MACHINE`
/// cannot be created - without administrator rights, typically - or either of
/// its two values cannot be written.
#[cfg(windows)]
pub fn register_source(name: &str, program: &Path) -> Result<(), PlatformError> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
        RegCloseKey, RegCreateKeyExW, RegSetValueExW,
    };
    use windows::core::PCWSTR;

    /// Information, warning and error - the kinds this source writes.
    const TYPES_SUPPORTED: u32 = 7;

    let path = wide(&format!(r"{SOURCES}\{name}"));
    let mut key = HKEY::default();
    // SAFETY: the path is a null-terminated wide string and `key` is a valid
    // place for the handle.
    unsafe {
        RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(path.as_ptr()),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &raw mut key,
            None,
        )
    }
    .ok()
    .map_err(|error| failed("RegCreateKeyEx", error))?;

    let file = wide(&program.display().to_string());
    let message_file = wide("EventMessageFile");
    // SAFETY: the bytes of `file`, which lives to the end of this function:
    // two per wide character, the terminator included.
    let bytes = unsafe { std::slice::from_raw_parts(file.as_ptr().cast::<u8>(), file.len() * 2) };
    // SAFETY: the slice covers the whole string including its terminator,
    // which is what REG_SZ expects.
    let written = unsafe {
        RegSetValueExW(
            key,
            PCWSTR(message_file.as_ptr()),
            None,
            REG_SZ,
            Some(bytes),
        )
    };
    let types = wide("TypesSupported");
    let supported = TYPES_SUPPORTED.to_le_bytes();
    // SAFETY: the slice is the four bytes a REG_DWORD holds.
    let also = unsafe {
        RegSetValueExW(
            key,
            PCWSTR(types.as_ptr()),
            None,
            REG_DWORD,
            Some(&supported),
        )
    };

    // SAFETY: the handle came from RegCreateKeyEx and is not used afterwards.
    let _ = unsafe { RegCloseKey(key) };
    written
        .ok()
        .and(also.ok())
        .map_err(|error| failed("RegSetValueEx", error))
}

/// Registering - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn register_source(name: &str, program: &Path) -> Result<(), PlatformError> {
    let _ = (name, program, SOURCES);
    Ok(())
}

/// Removes the source `name`. Succeeds when there was none.
///
/// # Errors
///
/// [`PlatformError::Call`] when the source's key exists and cannot be deleted.
#[cfg(windows)]
pub fn unregister_source(name: &str) -> Result<(), PlatformError> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RegDeleteKeyW};
    use windows::core::PCWSTR;

    let path = wide(&format!(r"{SOURCES}\{name}"));
    // SAFETY: the path is a null-terminated wide string. The key holds two
    // values and no subkeys, which is what RegDeleteKey removes.
    let removed = unsafe { RegDeleteKeyW(HKEY_LOCAL_MACHINE, PCWSTR(path.as_ptr())) };
    if removed == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    removed.ok().map_err(|error| failed("RegDeleteKey", error))
}

/// Removing - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn unregister_source(name: &str) -> Result<(), PlatformError> {
    let _ = name;
    Ok(())
}

/// A failed call, for the error type.
#[cfg(windows)]
fn failed(call: &'static str, error: windows::core::Error) -> PlatformError {
    PlatformError::Call {
        call,
        source: std::io::Error::from(error),
    }
}

/// A null-terminated wide string.
#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
#[cfg(windows)]
mod tests {
    use super::*;

    #[test]
    fn a_source_can_be_opened_without_being_registered() {
        // Which is what a service does before an installer has run, and what
        // must not fail: the entries then have no text, and that is all.
        let source = open("hwcockpit-test-unregistered").expect("a source");
        drop(source);
    }

    #[test]
    fn removing_a_source_that_is_not_there_is_no_failure() {
        let name = format!("hwcockpit-test-missing-{}", std::process::id());
        // Without administrator rights this is refused rather than missing;
        // both are outcomes this must not panic on.
        let outcome = unregister_source(&name);
        assert!(
            outcome.is_ok() || !crate::is_elevated().unwrap_or(false),
            "{outcome:?}"
        );
    }
}
