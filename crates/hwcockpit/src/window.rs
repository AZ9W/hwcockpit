// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `hwcockpit window show|hide` - the interface's window (F-043, ADR-0027).
//!
//! Not through the service: the window belongs to the person logged on. The
//! interface listens for two named events of its logon session
//! (`hwcockpit_platform::instance`), and this sets one of them. `hide` closes
//! the window to the tray, as closing it by hand does (C1); `show` opens it,
//! or starts the interface when it is not running.

use std::path::PathBuf;

use hwcockpit_platform::instance::{self, Signal};

use crate::words::speech;
use crate::{FAILED, OK};

/// The interface's program, next to this one (`overview.md`, installation).
const INTERFACE: &str = "hwcockpit-ui.exe";

/// What was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Open the window, or bring it to the front.
    Show,
    /// Close it to the tray.
    Hide,
}

/// Reads `window show|hide`.
pub(crate) fn parse(arguments: &[String]) -> Result<Asked, String> {
    match arguments {
        [verb] => match verb.as_str() {
            "show" => Ok(Asked::Show),
            "hide" => Ok(Asked::Hide),
            other => Err(speech().unknown_subcommand(other, &["show", "hide"])),
        },
        [] => Err(speech().what_of_window().to_owned()),
        [_, extra, ..] => Err(speech().extra_argument(extra)),
    }
}

/// Signals the interface, or starts it. Returns the exit code.
pub(crate) fn run(asked: Asked) -> i32 {
    let signal = match asked {
        Asked::Show => Signal::Show,
        Asked::Hide => Signal::Hide,
    };
    let words = speech();
    match instance::signal(instance::INTERFACE, signal) {
        Ok(true) => {
            match asked {
                Asked::Show => say!("{}", words.window_opening()),
                Asked::Hide => say!("{}", words.window_hidden()),
            }
            OK
        }
        // What was asked for holds already: no window is open.
        Ok(false) if asked == Asked::Hide => {
            say!("{}", words.interface_not_running());
            OK
        }
        Ok(false) => start(),
        Err(problem) => {
            eprintln!("{}", words.interface_unreachable(&problem));
            FAILED
        }
    }
}

/// Starts the interface, which opens its window.
///
/// Not from an elevated console: the interface would run elevated with it,
/// which it never does (ADR-0006).
fn start() -> i32 {
    let words = speech();
    if hwcockpit_platform::is_elevated().unwrap_or(false) {
        eprintln!("{}", words.interface_not_running());
        eprintln!("{}", words.interface_not_elevated());
        return FAILED;
    }
    let Some(program) = beside_this_one() else {
        eprintln!("{}", words.interface_missing());
        return FAILED;
    };
    match std::process::Command::new(&program).spawn() {
        Ok(_) => {
            say!("{}", words.interface_starting());
            OK
        }
        Err(error) => {
            eprintln!("{}", words.not_started(&program, &error));
            FAILED
        }
    }
}

/// The interface's program in this program's folder, if it is there.
fn beside_this_one() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?.parent()?.join(INTERFACE);
    program.is_file().then_some(program)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(words: &[&str]) -> Vec<String> {
        words.iter().map(|&word| word.to_owned()).collect()
    }

    #[test]
    fn the_verbs_are_read() {
        assert_eq!(parse(&arguments(&["show"])), Ok(Asked::Show));
        assert_eq!(parse(&arguments(&["hide"])), Ok(Asked::Hide));
    }

    #[test]
    fn anything_else_is_refused() {
        assert!(parse(&[]).is_err());
        assert!(parse(&arguments(&["minimize"])).is_err());
        assert!(parse(&arguments(&["show", "now"])).is_err());
    }
}
