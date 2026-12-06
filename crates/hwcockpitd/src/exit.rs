// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the exit code of this process means.
//!
//! In one place because they are an interface, not an implementation detail:
//! the Windows service control manager keys its recovery actions on them, and
//! an installer that removes the service decides from them whether it may
//! (`docs/02-architecture/security-model.md`, 2.2).
//!
//! Numbers above the two conventional ones, so that a code of this process is
//! never confused with a generic failure (1) or a misuse of the command line
//! (2).

/// Everything went as intended.
pub(crate) const OK: i32 = 0;

/// It failed, for a reason already said - the conventional code, now left to
/// a `--restore-only` that could not even get far enough to try: its state
/// file is unreachable, or the backends could not be put together.
///
/// `--install` and `--uninstall` say more than this; see below.
pub(crate) const FAILED: i32 = 1;

/// The command line was not understood: the conventional code for a misuse,
/// for `--diagnose --measure`, whose arguments the window and the command
/// line build (`measure.rs`). The usage is said before it.
pub(crate) const USAGE: i32 = 2;

/// The control loop stalled inside a hardware call, or the service panicked.
///
/// The watchdog could not reach the hardware to hand anything back, so the
/// process ends for the service control manager to start it again
/// (`crate::watchdog`). A panic ends with the same code, after the hand-back:
/// in the loop or on another thread through `process::exit` (ADR-0052), in the
/// service's body outside the loop as the code of its reported stop
/// (`panic::stop_on_a_panic`, ADR-0233).
pub(crate) const STUCK: i32 = 3;

/// A `--restore-only` run could not put everything back.
///
/// The controls it names are still driven by whatever the service left them
/// at. An installer that sees this must not remove the service: doing so would
/// leave the fans in manual mode with nothing able to undo it.
pub(crate) const RESTORE_INCOMPLETE: i32 = 4;

// The codes below tell apart the ways `--install` and `--uninstall` can end
// (ADR-0040). The installer runs them without a console, so the German
// sentence they print reaches nobody: the number is all it has to build a
// message from, and each one below asks for a different remedy. A cause that
// would lead to the same sentence does not get its own code.

/// It was not started with administrator rights.
///
/// Remedy: start it again elevated. Nothing was changed.
pub(crate) const NOT_ELEVATED: i32 = 5;

/// The programs could not be put where they belong.
///
/// The folder for programs was not found, this program's own folder could not
/// be determined, or the copy failed - a virus scanner holding a file, a full
/// disk, a folder somebody made read-only. Nothing was registered.
pub(crate) const NO_PLACE: i32 = 6;

/// Windows' service control manager refused or did not answer.
///
/// Stopping, registering or removing did not go through. What was already
/// copied stays where it is; the registration is unchanged.
pub(crate) const SERVICE_REFUSED: i32 = 7;

/// Everything is in place and registered, but the service did not run.
///
/// The install itself is done - an installer may finish and must not undo it.
/// Why it stopped is in its log under `%ProgramData%\HardwareCockpit\logs`; the
/// usual reason is a machine whose hardware it could not open, not a broken
/// installation. A service that stopped because another run of it holds
/// the hardware ends `--install` with [`ALREADY_RUNNING`] instead.
pub(crate) const NOT_RUNNING: i32 = 8;

/// The service stopped on an error: it started, and could not carry on - the
/// configuration store would not open, the hardware could not be put
/// together.
///
/// Reported to the service control manager with the stop, so that its
/// recovery actions start it again; a driver that was not ready at boot is
/// the case this is for. What went wrong is in the log and, as
/// `service_failed`, in the event log.
pub(crate) const SERVICE_FAILED: i32 = 9;

/// A `--restore-only` or `--uninstall` run found a saved state it could not
/// believe or read, in a data directory that is not the service's own
/// (ADR-0221, ADR-0222).
///
/// Nothing was handed back, so the service stays registered, as with
/// [`RESTORE_INCOMPLETE`]. What is in the way is the folder another account
/// holds: once nothing holds it open - after a restart - the next run moves
/// it aside, and the uninstallation can be repeated.
pub(crate) const DATA_DIRECTORY_UNSAFE: i32 = 10;

/// `--uninstall` removed the service, everything handed back, but the data
/// directory was not the service's own (ADR-0222).
///
/// A success, with one thing the installer must not do: delete that folder.
/// Another account may have put a junction into it, and the deletion would
/// follow it with administrator rights.
pub(crate) const REMOVED_DATA_UNSAFE: i32 = 11;

/// `--diagnose --measure` wrote no report: its new file did not lie where it
/// was asked for - a junction in place of a folder of the path, as another
/// account can put into its own temporary folder - and was deleted again
/// before anything was written.
///
/// The window and the command line, which start the run elevated, say a
/// sentence of their own for it, so the number is theirs as well
/// (`hwcockpit_ipc::report_exit`).
pub(crate) const REPORT_MISPLACED: i32 = hwcockpit_ipc::report_exit::MISPLACED;

/// Another run of the service holds the hardware, and this one ended
/// without touching anything (ADR-0248): a service, `--console` or
/// `--rehearse` that found the lock held, or a `--restore-only` or
/// `--uninstall` that waited for it in vain.
///
/// Nothing was read and nothing written - not the data directory, not the
/// configuration, not a fan. The run that holds the lock regulates and hands
/// back as it would alone; what helps is to stop it first. Said as
/// `already_running` in the Windows event log, whatever its setting says.
/// For the service, reported to the service control manager with the stop,
/// whose recovery actions then apply as to any stop on an error.
///
/// `--uninstall` takes the lock once it has stopped the service, and ends
/// with this before anything is handed back or deregistered, the service
/// left as it was; the installer stops on it with a sentence of its own,
/// `serviceHeld` (decided on 2026-11-15). Before that, the data directory
/// was prepared and the log opened, as for every run of the installer.
/// `--install` takes no lock, and ends with this where the service it
/// registered and started ended with it: installed, as with
/// [`NOT_RUNNING`], and kept by the installer, which says what to end
/// (`serviceHeldInstalled`; decided on 2026-11-15).
///
/// The command line says a sentence of its own for it, so the number is its
/// as well (`hwcockpit_ipc::service_exit`).
pub(crate) const ALREADY_RUNNING: i32 = hwcockpit_ipc::service_exit::ALREADY_RUNNING;

/// `--install` registered nothing: an account other than SYSTEM, the
/// administrators and TrustedInstaller may change the program folder, the
/// folder above it, or the service's program (ADR-0040).
///
/// Whoever may change them may put another program in the service's place,
/// and it would start as LocalSystem. Nothing was registered; what was
/// already copied stays where it is. Remedy: the rights of the folder put
/// right by an administrator - as `%ProgramFiles%` hands them down - and the
/// installation run again.
pub(crate) const PROGRAM_FOLDER_UNSAFE: i32 = 14;

#[cfg(test)]
mod tests {
    use super::*;

    /// Every code stands for one thing.
    ///
    /// The installer builds its message from the number alone (ADR-0040).
    /// Two meanings behind one number would be a message that is sometimes
    /// wrong, and nothing in a compile would notice - the constants are
    /// written by hand, and a copied line keeps its value.
    #[test]
    fn no_two_codes_mean_the_same_thing() {
        let codes = [
            ("OK", OK),
            ("FAILED", FAILED),
            ("STUCK", STUCK),
            ("RESTORE_INCOMPLETE", RESTORE_INCOMPLETE),
            ("NOT_ELEVATED", NOT_ELEVATED),
            ("NO_PLACE", NO_PLACE),
            ("SERVICE_REFUSED", SERVICE_REFUSED),
            ("NOT_RUNNING", NOT_RUNNING),
            ("SERVICE_FAILED", SERVICE_FAILED),
            ("DATA_DIRECTORY_UNSAFE", DATA_DIRECTORY_UNSAFE),
            ("REMOVED_DATA_UNSAFE", REMOVED_DATA_UNSAFE),
            ("REPORT_MISPLACED", REPORT_MISPLACED),
            ("ALREADY_RUNNING", ALREADY_RUNNING),
            ("PROGRAM_FOLDER_UNSAFE", PROGRAM_FOLDER_UNSAFE),
        ];
        for (index, (name, code)) in codes.iter().enumerate() {
            for (other, value) in &codes[index + 1..] {
                assert_ne!(code, value, "{name} and {other} are both {code}");
            }
        }
    }

    /// The setup package knows every way `--install` and `--uninstall` end,
    /// by the number it has here, and has a branch of its own for each.
    ///
    /// NSIS cannot read this file, so `crates/hwcockpit-ui/windows/installer.nsi`
    /// repeats the numbers under these names (`EXIT_NOT_RUNNING` …) and
    /// branches on them, each branch with its own sentence (ADR-0040).
    /// Repeated by hand, they can drift: a code renumbered here, the old
    /// number there, and the installer says the wrong sentence - or rolls
    /// back an installation that only needed a look at the log - with nothing
    /// in a compile to notice. `FAILED` and every code not listed fall to the
    /// script's last branch, which names the number.
    #[test]
    fn the_installer_knows_every_code_of_install() {
        let script = include_str!("../../hwcockpit-ui/windows/installer.nsi");
        // What `install` and `uninstall` in install.rs end with, but the
        // general failure.
        let codes = [
            ("OK", OK),
            ("RESTORE_INCOMPLETE", RESTORE_INCOMPLETE),
            ("NOT_ELEVATED", NOT_ELEVATED),
            ("NO_PLACE", NO_PLACE),
            ("SERVICE_REFUSED", SERVICE_REFUSED),
            ("NOT_RUNNING", NOT_RUNNING),
            ("DATA_DIRECTORY_UNSAFE", DATA_DIRECTORY_UNSAFE),
            ("REMOVED_DATA_UNSAFE", REMOVED_DATA_UNSAFE),
            // `--uninstall` beside another run of the service (ADR-0248,
            // decided on 2026-11-15).
            ("ALREADY_RUNNING", ALREADY_RUNNING),
            // `--install` beside a program folder others may change
            // (ADR-0040).
            ("PROGRAM_FOLDER_UNSAFE", PROGRAM_FOLDER_UNSAFE),
        ];
        for (name, code) in codes {
            let defined = format!("!define EXIT_{name} {code}");
            assert!(
                script.lines().any(|line| line.trim() == defined),
                "installer.nsi does not say `{defined}`"
            );
            let branch = format!("$0 == ${{EXIT_{name}}}");
            assert!(
                script.contains(&branch),
                "installer.nsi has no branch `{branch}`"
            );
        }
    }

    /// Only success is zero.
    ///
    /// An installer asks "did it work" before it asks "what went wrong", and
    /// that first question is a comparison against zero.
    #[test]
    fn nothing_but_ok_reads_as_success() {
        for code in [
            FAILED,
            STUCK,
            RESTORE_INCOMPLETE,
            NOT_ELEVATED,
            NO_PLACE,
            SERVICE_REFUSED,
            NOT_RUNNING,
            SERVICE_FAILED,
            DATA_DIRECTORY_UNSAFE,
            // Removed, but with a folder the installer must leave alone: not
            // the plain success an installer may read from zero.
            REMOVED_DATA_UNSAFE,
            REPORT_MISPLACED,
            ALREADY_RUNNING,
            PROGRAM_FOLDER_UNSAFE,
        ] {
            assert_ne!(code, OK, "a failure that reads as success");
        }
    }
}
