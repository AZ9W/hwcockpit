// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Colours on the console, where it can show them.
//!
//! The log's console lines carry colour codes (ANSI escape sequences). Windows
//! Terminal shows them as colours by itself; the classic console window shows
//! them only once a program has asked it to, with the mode
//! `ENABLE_VIRTUAL_TERMINAL_PROCESSING`, and prints them as they are
//! otherwise - "←[2m2026-10-17T00:00:00Z←[0m" on the test machine, in a
//! command prompt run as administrator (observed on
//! 2026-10-17). So the console is asked for the mode first, and the colours
//! are written only where it took it.

#[cfg(windows)]
use windows::Win32::System::Console::{
    CONSOLE_MODE, ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode, GetStdHandle,
    STD_ERROR_HANDLE, STD_HANDLE, STD_OUTPUT_HANDLE, SetConsoleMode,
};

/// Asks the console behind standard output and standard error to read colour
/// codes, and says whether both do now - which is when colours may be
/// written. False where either is no console: a pipe or a file would keep
/// the codes as text, so nothing is gained by them there.
#[cfg(windows)]
#[must_use]
pub fn colours() -> bool {
    takes_colours(STD_OUTPUT_HANDLE) && takes_colours(STD_ERROR_HANDLE)
}

/// No console of Windows' kind to ask (ADR-0002).
#[cfg(not(windows))]
#[must_use]
pub fn colours() -> bool {
    false
}

/// Whether one standard handle is a console that reads colour codes, asking
/// it to where it does not yet.
#[cfg(windows)]
fn takes_colours(which: STD_HANDLE) -> bool {
    // SAFETY: GetStdHandle takes one of the three standard handle numbers and
    // returns a handle the process owns or an error; nothing is closed here.
    let Ok(handle) = (unsafe { GetStdHandle(which) }) else {
        return false;
    };
    if handle.is_invalid() {
        return false;
    }
    let mut mode = CONSOLE_MODE(0);
    // SAFETY: the handle is the process's own standard handle and `mode` is a
    // CONSOLE_MODE the call writes into; it fails for anything not a console.
    if unsafe { GetConsoleMode(handle, &raw mut mode) }.is_err() {
        return false;
    }
    if mode.contains(ENABLE_VIRTUAL_TERMINAL_PROCESSING) {
        return true;
    }
    // SAFETY: as above; the mode written is the one read with one flag added.
    unsafe { SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) }.is_ok()
}
