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

//! Watches the ISA bus mutex without touching it.
//!
//! ```text
//! cargo run -p hwcockpit-hw --example watch-bus-lock -- [seconds] [mutex name]
//! ```
//!
//! Needs no elevation and no PawnIO: a named mutex is an ordinary kernel
//! object, and this only asks whether it can be opened.
//!
//! # What it does to the machine
//!
//! Nothing. It never calls `CreateMutexW` and never waits on the object, so
//! it neither creates the mutex nor takes ownership of it. **Both of those
//! would destroy the measurement**: whoever creates the object decides its
//! security descriptor, so a probe that created it would be answering its own
//! question, and a probe that took ownership would make every other process
//! that reads the bus wait for it.
//!
//! # Why this exists
//!
//! On the test machine `watch-board` failed one read in thirty with
//! `Global\Access_ISABUS.HTP.Method unavailable: Access is denied
//! (0x80070005)`. That message comes from the `CreateMutexW` branch of
//! `motherboard::bus_lock`, not from the wait - and `CreateMutexW` asks for
//! `MUTEX_ALL_ACCESS` when the named object already exists. So the suspicion
//! is: somebody else had created it, with a security descriptor that does not
//! grant HardwareCockpit that much.
//!
//! The suspicion is a deduction. This turns it into a measurement, by asking
//! three questions many times a second and only ever opening, never creating:
//!
//! 1. Can it be opened with `MUTEX_ALL_ACCESS`? That is what `CreateMutexW`
//!    would need.
//! 2. Can it be opened with `SYNCHRONIZE | MUTEX_MODIFY_STATE`? That is all
//!    taking and releasing a lock really needs, and it is what the proposed
//!    fallback would ask for.
//! 3. Can it be opened with `READ_CONTROL`, which would allow reading its
//!    security descriptor at all?
//!
//! The pair of answers to 1 and 2 is the whole result. "Denied, then granted"
//! means a foreign security descriptor and a fallback that would work.
//!
//! # Where the comparison comes from
//!
//! The template creates this mutex **once** and keeps it in a static field
//! for the lifetime of the process, with a security descriptor that grants
//! `FullControl` to `WorldSid`, and falls back to `OpenExisting` when
//! creation is refused (`LibreHardwareMonitorLib/Hardware/Mutexes.cs`, the
//! `_isaBusMutex` field and its `Open`). HardwareCockpit does none of the three:
//! it creates the handle per acquisition and closes it again
//! (`motherboard::bus_lock`, `acquire_named` and the `Drop` beside it).

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::process::ExitCode;
use std::time::{Duration, Instant};

/// The mutex every process that reads the ISA bus shares.
///
/// Spelled out here rather than imported: `bus_lock` keeps it private, and a
/// probe that took the name from the code it is probing could not tell a
/// wrong name from a missing object.
const ISA_BUS_MUTEX: &str = r"Global\Access_ISABUS.HTP.Method";

/// Everything `CreateMutexW` implicitly asks for when the object exists.
const MUTEX_ALL_ACCESS: u32 = 0x001F_0001;
/// The right to release a mutex.
const MUTEX_MODIFY_STATE: u32 = 0x0000_0001;
/// The right to wait on it.
const SYNCHRONIZE: u32 = 0x0010_0000;
/// The right to read its security descriptor.
const READ_CONTROL: u32 = 0x0002_0000;

/// How often the three questions are asked.
///
/// Fast, because the thing being looked for is short lived: on the test
/// machine the object comes and goes with every read of another process,
/// and a probe sampling once a second would mostly see the gaps.
const EVERY: Duration = Duration::from_millis(20);

/// What one sample found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Nobody holds a handle: the object does not exist right now.
    Absent,
    /// It exists and grants this probe everything - most likely HardwareCockpit itself
    /// or a permissive creator made it.
    Ours,
    /// It exists, refuses `MUTEX_ALL_ACCESS`, and allows waiting. This is the
    /// case the whole probe is about: `CreateMutexW` would fail here and the
    /// fallback would work.
    ForeignButUsable,
    /// It exists and refuses even waiting. Then no fallback helps and the bus
    /// cannot be shared with whoever made it.
    ForeignAndClosed,
    /// Something answered that was neither absence nor a refusal. Kept apart
    /// from the three above because reading it as a hostile creator would be
    /// a guess, and the message is printed instead.
    Unexpected,
}

impl State {
    /// What to print for it, in the same words the summary uses.
    fn name(self) -> &'static str {
        match self {
            Self::Absent => "absent        (nobody holds a handle)",
            Self::Ours => "all access    (may be created and opened)",
            Self::ForeignButUsable => "foreign DACL  (ALL_ACCESS denied, waiting allowed)",
            Self::ForeignAndClosed => "foreign DACL  (even waiting denied)",
            Self::Unexpected => "unexpected    (see the message below)",
        }
    }
}

#[cfg(windows)]
mod probe {
    use super::{MUTEX_ALL_ACCESS, MUTEX_MODIFY_STATE, READ_CONTROL, SYNCHRONIZE, State};
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, HANDLE,
    };
    use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_ACCESS_RIGHTS};
    use windows::core::PCWSTR;

    /// What one open attempt answered.
    pub(super) enum Attempt {
        /// The handle was given; it is closed again immediately.
        Opened,
        /// The object is not there at the moment.
        Absent,
        /// The object is there and this much access was refused.
        Denied,
        /// Something else went wrong, kept verbatim.
        Failed(String),
    }

    /// Opens the named mutex with exactly `rights` and closes it again.
    ///
    /// Never `CreateMutexW`: see the head of this file for why that would
    /// answer its own question.
    pub(super) fn open(name: &[u16], rights: u32) -> Attempt {
        // The access mask is a plain bit field; the crate wraps it in a
        // newtype, and the constants at the head of this file are the values
        // the Windows headers give them.
        let rights = SYNCHRONIZATION_ACCESS_RIGHTS(rights);
        // SAFETY: the name buffer is null terminated and outlives the call;
        // the handle, where one is returned, is closed on the next line and
        // nowhere else.
        let result = unsafe { OpenMutexW(rights, false, PCWSTR(name.as_ptr())) };
        match result {
            Ok(handle) => {
                close(handle);
                Attempt::Opened
            }
            Err(error) if error.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Attempt::Absent,
            Err(error) if error.code() == ERROR_ACCESS_DENIED.to_hresult() => Attempt::Denied,
            Err(error) => Attempt::Failed(error.to_string()),
        }
    }

    /// Closes a handle this probe opened.
    fn close(handle: HANDLE) {
        // SAFETY: the handle came from `OpenMutexW` above, is owned here, and is
        // closed exactly once.
        let _ = unsafe { CloseHandle(handle) };
    }

    /// Asks the three questions once.
    ///
    /// Returns the state; whether the security descriptor could be read at
    /// all, which says how tightly a foreign creator shut the object; and any
    /// error that was neither "not there" nor "denied".
    ///
    /// That third value is not decoration. An unexpected error folded into
    /// "foreign and closed" would read in the summary as a hostile creator,
    /// and it might be something else entirely; a probe that cannot tell those
    /// apart is worse than none.
    pub(super) fn sample(name: &[u16]) -> Sample {
        let full = open(name, MUTEX_ALL_ACCESS);
        let minimal = open(name, SYNCHRONIZE | MUTEX_MODIFY_STATE);
        let readable = matches!(open(name, READ_CONTROL), Attempt::Opened);

        let unexpected = match (&full, &minimal) {
            (Attempt::Failed(error), _) | (_, Attempt::Failed(error)) => Some(error.clone()),
            _ => None,
        };

        let state = match (&full, &minimal) {
            (Attempt::Failed(_), _) | (_, Attempt::Failed(_)) => State::Unexpected,
            (Attempt::Absent, _) | (_, Attempt::Absent) => State::Absent,
            (Attempt::Opened, _) => State::Ours,
            (Attempt::Denied, Attempt::Opened) => State::ForeignButUsable,
            (Attempt::Denied, _) => State::ForeignAndClosed,
        };
        Sample {
            state,
            readable,
            unexpected,
        }
    }

    /// What one round of the three questions found.
    pub(super) struct Sample {
        /// How the object stood.
        pub(super) state: State,
        /// Whether its security descriptor could be opened for reading.
        pub(super) readable: bool,
        /// An error that was neither absence nor a refusal, kept verbatim.
        pub(super) unexpected: Option<String>,
    }
}

#[cfg(not(windows))]
mod probe {
    use super::State;

    /// Placeholder so the crate builds for tooling on other systems.
    pub(super) fn sample(_name: &[u16]) -> Sample {
        Sample {
            state: State::Absent,
            readable: false,
            unexpected: None,
        }
    }

    /// What one round of the three questions found.
    pub(super) struct Sample {
        /// How the object stood.
        pub(super) state: State,
        /// Whether its security descriptor could be opened for reading.
        pub(super) readable: bool,
        /// An error that was neither absence nor a refusal, kept verbatim.
        pub(super) unexpected: Option<String>,
    }
}

fn main() -> ExitCode {
    let seconds: u64 = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(60);

    // A second argument names the object, and that is not a convenience: a
    // probe that can only watch one name can never be shown to work. Pointed
    // at a `Local\` mutex that a test creates on purpose, it has to report
    // "there" - and until it has done that once, a report of "absent" says
    // nothing about the machine and might say everything about the probe.
    // It also serves `Global\Access_PCI`, which this project takes the same
    // way (`motherboard::bus_lock`, `PCI_BUS_MUTEX`).
    let watched = std::env::args().nth(2).unwrap_or_else(|| {
        // The default is the one the question is about.
        ISA_BUS_MUTEX.to_owned()
    });

    if !cfg!(windows) {
        eprintln!("this probe only means anything on Windows");
        return ExitCode::FAILURE;
    }

    let name: Vec<u16> = OsStr::new(&watched)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    println!("Watching {watched} for {seconds} s");
    println!("Opening only - never creating, never waiting.");
    println!();

    let began = Instant::now();
    let until = began + Duration::from_secs(seconds);

    let mut counts = [0_u32; 5];
    let mut unreadable_security = 0_u32;
    let mut samples = 0_u32;
    let mut last: Option<State> = None;
    let mut first_unexpected: Option<String> = None;

    while Instant::now() < until {
        let found = probe::sample(&name);
        let state = found.state;
        samples += 1;
        counts[index_of(state)] += 1;
        if state != State::Absent && !found.readable {
            unreadable_security += 1;
        }
        if let Some(error) = found.unexpected
            && first_unexpected.is_none()
        {
            first_unexpected = Some(error);
        }

        // Only the changes, not three thousand identical lines.
        if last != Some(state) {
            println!("{:>7.2}s  {}", began.elapsed().as_secs_f32(), state.name());
            last = Some(state);
        }

        std::thread::sleep(EVERY);
    }

    report(
        &counts,
        samples,
        unreadable_security,
        first_unexpected.as_deref(),
    );

    ExitCode::SUCCESS
}

/// Where a state's counter sits. Written out rather than derived, so that
/// adding a state fails to compile instead of silently counting wrong.
fn index_of(state: State) -> usize {
    match state {
        State::Absent => 0,
        State::Ours => 1,
        State::ForeignButUsable => 2,
        State::ForeignAndClosed => 3,
        State::Unexpected => 4,
    }
}

/// Prints what the run found, and what follows from it.
///
/// Apart from `main` so that the loop stays readable beside it: one of the two
/// collects, the other concludes, and the conclusions are the part a reader
/// of the output will argue with.
fn report(
    counts: &[u32; 5],
    samples: u32,
    unreadable_security: u32,
    first_unexpected: Option<&str>,
) {
    println!();
    println!("Summary over {samples} samples");
    println!("-------------------------------");
    for state in [
        State::Absent,
        State::Ours,
        State::ForeignButUsable,
        State::ForeignAndClosed,
        State::Unexpected,
    ] {
        let hits = counts[index_of(state)];
        let share = f64::from(hits) * 100.0 / f64::from(samples.max(1));
        println!("  {:>6}  {:>5.1} %  {}", hits, share, state.name());
    }
    if unreadable_security > 0 {
        println!();
        println!(
            "  {unreadable_security} samples where the object existed and even its \
             security descriptor could not be read."
        );
    }

    if let Some(error) = &first_unexpected {
        println!();
        println!("  The first unexpected answer was: {error}");
    }

    println!();
    let foreign =
        counts[index_of(State::ForeignButUsable)] + counts[index_of(State::ForeignAndClosed)];
    if foreign > 0 {
        println!(
            "FOREIGN CREATOR SEEN. Something else on this machine created the \
             mutex with a security descriptor that refuses this probe MUTEX_ALL_ACCESS."
        );
        println!(
            "That is exactly what `CreateMutexW` asks for on an existing object, \
             so this is the cause of the failed reads."
        );
        if counts[index_of(State::ForeignButUsable)] > 0 {
            println!(
                "Waiting was allowed, so opening with SYNCHRONIZE | \
                 MUTEX_MODIFY_STATE instead would have worked."
            );
        }
    } else if counts[index_of(State::Absent)] == 0 && counts[index_of(State::Ours)] > 0 {
        // The healthy state since ADR-0101, and it needs saying out loud,
        // because the branch below reads as "inconclusive, try again" and was
        // printed under exactly this result on 2026-10-06 - when the result
        // was the opposite of inconclusive.
        println!(
            "HELD THROUGHOUT. The object was there in every single sample and \
             granted everything."
        );
        println!(
            "That is what a process keeping its handle looks like (ADR-0101): \
             nothing can slip into a gap and create it with a descriptor of \
             its own, because there is no gap."
        );
    } else if counts[index_of(State::Ours)] > 0 {
        println!(
            "NO FOREIGN CREATOR SEEN while this ran, but the object came and \
             went, and granted everything while it was there."
        );
        println!(
            "Either nothing else touched the bus during the run, or the other \
             party was not holding a handle just then. Run it again while the \
             other process is reading."
        );
    } else {
        println!(
            "THE OBJECT WAS NEVER THERE. Nothing on this machine held the ISA bus \
             mutex while this ran - not even briefly."
        );
    }
}
