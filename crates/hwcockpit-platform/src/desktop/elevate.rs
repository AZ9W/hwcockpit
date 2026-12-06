// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Starting a program elevated, through UAC (ADR-0006).
//!
//! The interface never runs elevated on HardwareCockpit's own offer (ADR-0263).
//! What only an elevated client may do - the `manage` level - it hands to
//! the command line, started the way "Als Administrator ausführen" starts
//! it: the changes that take a floor away from an output (ADR-0225;
//! ADR-0251) through `floor` (`change_floor` in
//! `crates/hwcockpit-ui/src/control.rs`), and everything else of that level
//! through its own command. Windows asks, the person agrees or declines, and
//! the process that was given the rights ends as soon as it has made the one
//! change it was started for.
//!
//! Such a process has no console anybody reads, so its exit code is all that
//! comes back.

use std::path::Path;
use std::time::Duration;

use crate::PlatformError;

/// How an elevated run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Elevated {
    /// The program ran and ended with this code.
    Finished(u32),
    /// The person declined the UAC prompt; nothing ran.
    Declined,
    /// The program did not end within the time given. It is left to finish
    /// on its own; nothing more is heard from it.
    StillRunning,
}

/// Runs a program elevated and waits for it to end.
///
/// The program's window, if it gets one, is hidden: a console that flashes
/// up and vanishes tells the person nothing the caller will not tell them
/// better.
///
/// # Errors
///
/// [`PlatformError::Call`] when `ShellExecuteExW` fails for any reason but a
/// declined prompt, starts no process, or the wait or the exit code fails. A
/// declined prompt is [`Elevated::Declined`] and a program still running at
/// the end of `patience` is [`Elevated::StillRunning`], neither an error.
#[cfg(windows)]
pub fn run_elevated(
    program: &Path,
    arguments: &[&str],
    patience: Duration,
) -> Result<Elevated, PlatformError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_CANCELLED, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows::Win32::UI::Shell::{
        SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    use windows::core::PCWSTR;

    /// COM on this thread, for as long as the call needs it.
    ///
    /// `ShellExecuteEx` may hand the work to a shell extension, which is a COM
    /// object, and Microsoft's documentation of the call asks for COM to be
    /// initialised first - apartment-threaded, without OLE1 DDE. The window
    /// calls this from a thread of its own (`crates/hwcockpit-ui/src/control.rs`),
    /// which nobody initialised.
    /// Undone only where it was done here: a thread that already had COM in
    /// another model answers `RPC_E_CHANGED_MODE`, is left as it was, and
    /// the call goes ahead with what that thread has.
    struct Com(bool);

    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: balances the successful `CoInitializeEx` below, on
                // the same thread, after everything that needed it.
                unsafe { CoUninitialize() };
            }
        }
    }

    /// The process, closed when dropped.
    struct Process(HANDLE);

    impl Drop for Process {
        fn drop(&mut self) {
            // SAFETY: the handle came from ShellExecuteExW with
            // SEE_MASK_NOCLOSEPROCESS, which leaves closing it to the caller,
            // and it is not used after this point.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    // SAFETY: no reserved pointer; the flags are the documented pair.
    let initialised =
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    let _com = Com(initialised.is_ok());

    let verb = wide("runas");
    let file: Vec<u16> = program
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let parameters = wide(&command_line(arguments));
    let mut execute = SHELLEXECUTEINFOW {
        cbSize: crate::length_of::<SHELLEXECUTEINFOW>(),
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };

    // SAFETY: `execute` is a SHELLEXECUTEINFOW of the size its `cbSize`
    // says, and every string it points to is a null-terminated wide string
    // that lives until the call has returned. The call blocks while the UAC
    // prompt is up, which is why callers run this off their UI thread.
    if let Err(error) = unsafe { ShellExecuteExW(&raw mut execute) } {
        if error.code() == ERROR_CANCELLED.to_hresult() {
            return Ok(Elevated::Declined);
        }
        return Err(PlatformError::Call {
            call: "ShellExecuteExW",
            source: std::io::Error::from(error),
        });
    }
    if execute.hProcess.is_invalid() {
        // Asked for with SEE_MASK_NOCLOSEPROCESS, so this means the program
        // was handed to something other than a new process. Nothing to wait
        // for, and nothing to report but that.
        return Err(PlatformError::Call {
            call: "ShellExecuteExW",
            source: std::io::Error::other("no process was started"),
        });
    }
    let process = Process(execute.hProcess);

    let milliseconds = u32::try_from(patience.as_millis()).unwrap_or(u32::MAX - 1);
    // SAFETY: `process.0` is a valid process handle, open until `process` is
    // dropped at the end of this function.
    let waited = unsafe { WaitForSingleObject(process.0, milliseconds) };
    if waited == WAIT_TIMEOUT {
        // It runs on with nobody waiting.
        return Ok(Elevated::StillRunning);
    }
    if waited != WAIT_OBJECT_0 {
        return Err(PlatformError::Call {
            call: "WaitForSingleObject",
            source: std::io::Error::last_os_error(),
        });
    }

    let mut code = 0u32;
    // SAFETY: `process.0` is a valid process handle that has just been
    // signalled, and `code` is a writable u32.
    unsafe { GetExitCodeProcess(process.0, &raw mut code) }.map_err(|error| {
        PlatformError::Call {
            call: "GetExitCodeProcess",
            source: std::io::Error::from(error),
        }
    })?;
    Ok(Elevated::Finished(code))
}

/// Running elevated - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn run_elevated(
    program: &Path,
    arguments: &[&str],
    patience: Duration,
) -> Result<Elevated, PlatformError> {
    let _ = (program, arguments, patience);
    Err(PlatformError::Call {
        call: "run_elevated",
        source: std::io::Error::from(std::io::ErrorKind::Unsupported),
    })
}

/// Joins arguments into one command line, each of them arriving as itself.
///
/// The rules the C runtime splits a command line by: an argument with a
/// space, a tab or a quote in it - or none at all - goes in quotes; a quote
/// inside is escaped with a backslash, and so are the backslashes right
/// before a quote, the closing one included.
fn command_line(arguments: &[&str]) -> String {
    let mut line = String::new();
    for argument in arguments {
        if !line.is_empty() {
            line.push(' ');
        }
        if !argument.is_empty() && !argument.contains([' ', '\t', '"']) {
            line.push_str(argument);
            continue;
        }
        line.push('"');
        let mut backslashes = 0;
        for character in argument.chars() {
            match character {
                '\\' => backslashes += 1,
                '"' => {
                    line.push_str(&"\\".repeat(backslashes * 2 + 1));
                    backslashes = 0;
                }
                _ => {
                    line.push_str(&"\\".repeat(backslashes));
                    backslashes = 0;
                }
            }
            if character != '\\' {
                line.push(character);
            }
        }
        line.push_str(&"\\".repeat(backslashes * 2));
        line.push('"');
    }
    line
}

/// A null-terminated wide string.
#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_arguments_stay_as_they_are() {
        assert_eq!(command_line(&["log-level", "debug"]), "log-level debug");
    }

    /// What a split by the C runtime turns back into the same arguments.
    #[test]
    fn spaces_quotes_and_backslashes_survive_the_split() {
        assert_eq!(command_line(&["a b"]), "\"a b\"");
        assert_eq!(command_line(&[""]), "\"\"");
        assert_eq!(command_line(&["say \"hi\""]), "\"say \\\"hi\\\"\"");
        assert_eq!(command_line(&["C:\\a b\\"]), "\"C:\\a b\\\\\"");
        assert_eq!(command_line(&["a\\\\b c"]), "\"a\\\\b c\"");
    }
}
