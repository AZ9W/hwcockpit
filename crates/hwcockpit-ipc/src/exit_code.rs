// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How the command line ends, as a number (F-043).
//!
//! The contract between the command line and whoever starts it: a script, and
//! the interface, which runs it elevated for what only `manage` may do and has
//! nothing but this number to go by (ADR-0006). Both sides read the constants
//! from here, so a code cannot mean one thing to the command line and another
//! to the interface. `hwcockpit help` lists them for people.

/// Everything went as asked.
pub const OK: i32 = 0;

/// The command failed.
pub const FAILED: i32 = 1;

/// The command line was not understood.
pub const MISUSE: i32 = 2;

/// The service could not be reached.
///
/// Its own code because it is the one a script has to tell apart: nothing is
/// wrong with the command, the service is simply not running.
pub const UNREACHABLE: i32 = 3;

/// The command did what was asked, and Windows has to be restarted before it
/// takes effect: `driver install` after a setup that replaced a running
/// driver (ADR-0013). Its own code because the interface says something else
/// for it than for a failure.
pub const REBOOT: i32 = 4;

/// `driver install` did not start the driver's setup beside it: its SHA-256 is
/// not the one this build carries (AGENTS.md, rule 4, decided on 2026-11-14).
/// Its own code because the interface says something else for it than for a
/// failure: another try finds the same file, and installing HardwareCockpit
/// again lays the right one down.
pub const SETUP_ALTERED: i32 = 5;

/// `service start` - and `service restart` and `driver install`, which start
/// it too - found the service ended again at once because another run of the
/// service holds the hardware, such as one started with `--console`: the
/// service's own code [`crate::service_exit::ALREADY_RUNNING`] (ADR-0248).
/// Its own code because the interface says something else for it than for a
/// failure: what helps is to end that run, and the run that ended wrote no
/// log to look in (decided on 2026-11-15).
pub const SERVICE_HELD: i32 = 6;

/// `floor` was refused by the service for a right the session lacks: the change
/// takes `manage`, which only an elevated session has (ADR-0263, ADR-0225). Its
/// own code, as the next three are, because the interface runs `floor` elevated
/// and words each outcome apart (ADR-0263): here, that even an elevated run was
/// not let make the change. `consent` and `prove` end with it as well where the
/// service refused a new consent or the first proof run of what it proves for
/// want of `manage` (ADR-0262), which the interface runs elevated the same way.
pub const UNAUTHORIZED: i32 = 7;

/// `floor` read the configuration and somebody else stored another before its
/// change went in: nothing was stored, and the change, read again, can be tried
/// again (ADR-0263).
pub const CONFLICT: i32 = 8;

/// `floor` named an output the service does not have (ADR-0263).
pub const UNKNOWN_OUTPUT: i32 = 9;

/// `floor` asked for a value the service's check refuses - a stop threshold
/// above the start, a pump allowed to stand still -, or one that brings a
/// warning nobody here can accept (ADR-0146). Nothing was stored. A value
/// the command line could not read at all is [`MISUSE`].
pub const INVALID: i32 = 10;

#[cfg(test)]
mod tests {
    /// The codes are a contract (ADR-0006): each means one thing, and none
    /// is taken twice.
    #[test]
    fn every_code_is_its_own() {
        let codes = [
            super::OK,
            super::FAILED,
            super::MISUSE,
            super::UNREACHABLE,
            super::REBOOT,
            super::SETUP_ALTERED,
            super::SERVICE_HELD,
            super::UNAUTHORIZED,
            super::CONFLICT,
            super::UNKNOWN_OUTPUT,
            super::INVALID,
        ];
        assert_eq!(codes, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
    }
}
