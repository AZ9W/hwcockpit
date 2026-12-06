// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The last thing the service does before it falls over.
//!
//! Rule 5 says there are no panics in the service path, and that is the rule
//! this file exists for anyway. A panic here is a bug, and a bug is not a
//! reason to leave a fan pinned at 20 % on a machine that is heating up.
//!
//! # `try_lock`, and never wait
//!
//! The hook runs on the thread that panicked, in the middle of whatever went
//! wrong (`docs/02-architecture/security-model.md`, 2.2). It takes one
//! attempt at the hardware lock and gives up immediately. Waiting would be
//! worse than doing nothing: a hook that blocks turns a panic in one thread
//! into a process that never finishes dying, and the thing it would be waiting
//! for is quite possibly the cause.
//!
//! # The case this cannot fix, and who does
//!
//! The likeliest panic is one inside the control loop, which holds the lock
//! while it works. `try_lock` then fails, on the panicking thread's own lock,
//! and there is nothing this hook can do.
//!
//! It is not the only line though, and the other two are why this one may give
//! up so readily:
//!
//! 1. Unwinding drops the guard, which frees the lock - poisoned, but free.
//!    The control loop catches its own panic, hands everything back through the
//!    poison and ends with code 3 (ADR-0052, `main.rs`). The watchdog stands
//!    behind that for the case where the loop never gets that far.
//! 2. If the process ends before that, `state\restore.json` still names every
//!    control, and the next start puts them back before it does anything else.
//!
//! This hook is the fast path, not the only one.
//!
//! # A panic outside the loop
//!
//! What the service does outside the loop - the start, and the clean stop
//! after it - runs in the body the service control manager calls, and a
//! panic there used to unwind into that frame and abort the process.
//! [`stop_on_a_panic`] catches it around the body: the hand-back through the
//! armed machine as after the loop's own panic, and a stop with code 3 that
//! the service control manager records as the service's own (ADR-0233). The
//! console run has no such frame; a panic there runs out of `main`.
//!
//! **Layer 1 is a property of the build.** It needs unwinding, and the release
//! profile carried `panic = "abort"` until 2026-09-28 - so for that time these
//! lines described a net that the shipped program did not have, and were the
//! reason this hook was allowed to give up so readily. `hwcockpitd` now refuses
//! to build without unwinding; the bolt is at the top of `main.rs`.

use crate::eventlog::{Event, report};
use std::cell::Cell;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError, TryLockError};

use tracing::error;

use crate::machine::Shared;

/// Whether any thread of this service has panicked (ADR-0052).
///
/// A panic in the IPC server, the watchdog or a calibration unwinds its own
/// thread and leaves the rest of the service running - regulating on, one
/// thread quietly gone, and nobody the wiser. The control loop reads this at
/// the top of every pass and ends the process rather than carry on half
/// staffed.
///
/// Set by the hook, which runs on whichever thread panicked, so it covers the
/// control loop's own panic as well. That one unwinds into `catch_unwind`
/// first (D3) and never gets as far as reading this.
static FAULTED: AtomicBool = AtomicBool::new(false);

/// What a panic on a thread ends, as far as the hook is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Contained {
    /// Nothing is contained: the service ends (ADR-0052).
    No,
    /// The request being answered, and its connection (ADR-0085).
    Request,
    /// The source this thread reads, which only reads (ADR-0201).
    Source,
}

thread_local! {
    /// What a panic on this thread ends: a request inside [`contained`]
    /// work, a source on a thread marked by [`as_a_source`], or else the
    /// service.
    static CONTAINED: Cell<Contained> = const { Cell::new(Contained::No) };
}

/// Marks the thread it is called on as one that reads a source and nothing
/// else, for the rest of its life (ADR-0201).
///
/// The sampler catches the panic of such a thread and switches its source
/// off (`Sampling::start_contained`); this tells the hook that it is not the
/// end of the service - no "faulted", no hand-back. Handed to the sampler,
/// which calls it first on every thread it starts.
pub(crate) fn as_a_source() {
    CONTAINED.with(|contained| contained.set(Contained::Source));
}

/// Runs `work`, and turns a panic in it into `None` rather than the end of the
/// service (ADR-0085).
///
/// For a conversation with one client. Its thread holds no hardware and
/// touches no fan, and a panic any reader can provoke with a request should
/// not end the regulation of everybody else: rule 5 says there are none, and
/// a request that finds one anyway closes its own connection and is said in
/// the log. The hook sees the mark and leaves the rest of the service as it
/// is - no "faulted", no hand-back.
///
/// What a panic poisoned stays poisoned. Every lock in the service is read
/// through `PoisonError::into_inner` with a reason, and the configuration's is
/// not written again once poisoned (ADR-0062) - so a request that panics while
/// holding it turns saving off until the service restarts. ADR-0085 takes that
/// over ending the process.
pub(crate) fn contained<T>(work: impl FnOnce() -> T) -> Option<T> {
    let before = CONTAINED.with(|contained| contained.replace(Contained::Request));
    let result = std::panic::catch_unwind(AssertUnwindSafe(work));
    CONTAINED.with(|contained| contained.set(before));
    result.ok()
}

/// Whether the service has lost a thread to a panic.
///
/// Not covered by a test of its own, and that is a property of the thing
/// rather than an omission: the flag is process-wide and one-way, and this
/// module's own tests install the hook and panic on purpose, which sets it. A
/// test asserting that it starts out false passes or fails by the order the
/// test runner happens to choose - green by luck is worse than red.
pub(crate) fn faulted() -> bool {
    FAULTED.load(Ordering::Relaxed)
}

/// Gives up on the service from a thread that cannot go on - without a panic
/// (AGENTS.md, rule 5).
///
/// The way out a panic takes, for a failure that is not one: the control loop
/// sees [`faulted`] at its next pass, hands every control back and ends the
/// process with `exit::STUCK`, and the service control manager starts it
/// afresh. The caller runs nothing further on its thread.
///
/// Today for one failure: a thread that could not stop impersonating a client
/// still runs as that client, and Microsoft's answer is to end the process
/// (`RevertToSelf`, Remarks).
pub(crate) fn give_up() {
    FAULTED.store(true, Ordering::Relaxed);
}

/// Keeps a test that panics on purpose away from a test that runs the loop.
///
/// [`FAULTED`] is process-wide and one-way, and the control loop reads it at
/// the top of every pass. A test that installs the hook and panics therefore
/// stops every loop running beside it in the same binary - and which tests
/// run beside each other is the runner's choice, so the failure appears in one
/// run out of four and looks like something else entirely: a calibration that
/// came back `Aborted` with `problem: "stopping"`, because the loop broke at
/// its first pass and `bench.abandon` said so.
///
/// It had been noticed once before and half fixed: the panicking test clears
/// the flag afterwards, and serialised itself against itself. What was left
/// was the stretch between the panic and that line, which is exactly where a
/// loop on another thread reads it.
///
/// So both sides take this, and then they never overlap. The loop's side also
/// clears the flag, because the other side can only clear it after its panic
/// has already been seen.
///
/// A reader-writer lock and not a plain one, which the first attempt got
/// wrong: loops have to be able to run beside each other. Two of these tests
/// count cycles against the wall clock, and one made to wait its turn behind
/// another counted two where it wanted twenty. Many loops at once, one panic
/// alone.
#[cfg(test)]
static ONE_PANIC_AT_A_TIME: std::sync::RwLock<()> = std::sync::RwLock::new(());

/// For the test that panics on purpose: nothing else may be running a loop.
#[cfg(test)]
pub(crate) fn alone() -> std::sync::RwLockWriteGuard<'static, ()> {
    ONE_PANIC_AT_A_TIME
        .write()
        .unwrap_or_else(PoisonError::into_inner)
}

/// For a loop: as many of these as the runner likes, but not while the one
/// above holds it.
#[cfg(test)]
pub(crate) fn beside_other_loops() -> std::sync::RwLockReadGuard<'static, ()> {
    ONE_PANIC_AT_A_TIME
        .read()
        .unwrap_or_else(PoisonError::into_inner)
}

/// Forgets a panic a test set on purpose. Only ever called holding
/// [`alone`].
#[cfg(test)]
pub(crate) fn no_panic_is_remembered() {
    FAULTED.store(false, Ordering::Relaxed);
}

/// What the hook managed to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The hardware was reachable and every control went back to it.
    HandedBack,
    /// The lock was held. The watchdog and the state file take it from here.
    Unreachable,
}

/// The machine the hook hands back through, once there is one ([`arm`]).
///
/// Apart from the hook because the two are ready at different times: the
/// report is wanted from the first line after the log is open, and the
/// machine exists only once the hardware has been opened - settings loaded,
/// devices found, a bus perhaps waited for. A hook installed only then left
/// every panic of the start unsaid. Read with
/// `try_lock` and never waited for, for the reason the module comment gives.
static ARMED: Mutex<Option<Shared>> = Mutex::new(None);

/// Hands the hook the machine it hands back through.
///
/// Before this, a panic is reported and marks the service faulted, and
/// nothing is handed back - there is nothing yet to hand back through, and
/// nothing has been taken over: the first takeover is the control loop's.
pub(crate) fn arm(machine: Shared) {
    *ARMED.lock().unwrap_or_else(PoisonError::into_inner) = Some(machine);
}

/// Takes the machine back from the hook, for a test that panics before the
/// service would have armed it.
#[cfg(test)]
fn disarm() {
    *ARMED.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

/// Runs the body of the service and turns a panic that unwinds out of it into
/// a stop with code 3 (ADR-0233).
///
/// The loop catches its own panic (ADR-0052); this catches the rest of
/// `serve` - loading the settings, opening the devices, starting the hardware,
/// and after the loop the clean stop. Without it such a panic ran into the
/// frame of `service_main`, an `extern "system"` function, and the process
/// aborted without reporting its stop.
///
/// On a panic it hands back through the armed machine, the way the loop
/// does: the unwinding has dropped whatever guard the body held, so the lock
/// is free again, poisoned or not, and `Shared::panicked` waits for it and
/// keeps `state\restore.json`. Before [`arm`] it hands back nothing - this
/// run has taken nothing over, and there is no machine to hand back through.
/// The hook has said the panic by then; this says only how the body ended.
///
/// `AssertUnwindSafe`, justified as around the loop: after a panic nothing
/// of the body's state is used but the hand-back.
pub(crate) fn stop_on_a_panic(body: impl FnOnce() -> u32) -> u32 {
    if let Ok(code) = std::panic::catch_unwind(AssertUnwindSafe(body)) {
        return code;
    }
    if let Some(machine) = ARMED.lock().unwrap_or_else(PoisonError::into_inner).clone() {
        machine.panicked();
    }
    error!("the service stopped after a panic");
    crate::exit::STUCK.unsigned_abs()
}

/// The machine [`arm`] gave, if it can be had at once.
fn armed() -> Option<Shared> {
    match ARMED.try_lock() {
        Ok(armed) => armed.clone(),
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner().clone(),
        Err(TryLockError::WouldBlock) => None,
    }
}

/// Installs the hook, keeping whatever was there before it.
///
/// Called once, right after the log is opened (`main`), so that a panic at any
/// point of the start is said in the log and the event log (ADR-0052); it hands
/// back from the moment [`arm`] has given it the machine.
///
/// Not covered by a test of its own beyond the ones that panic on purpose:
/// what it does is chain two closures, and the part worth checking is
/// [`on_panic`], which the tests call directly.
pub(crate) fn install() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // A panic inside contained work ends that work and nothing else
        // (ADR-0085): no fan was in its hands, and the rest of the service is
        // as it was. Said, and passed on to the standard hook for a console.
        let at = || {
            info.location()
                .map_or_else(|| "an unknown place".to_owned(), ToString::to_string)
        };
        match CONTAINED.with(Cell::get) {
            Contained::Request => {
                report!(
                    Event::RequestPanicked,
                    at = %at(),
                    backtrace = %std::backtrace::Backtrace::force_capture(),
                    "a request panicked - its connection is closed, the service runs on"
                );
                previous(info);
                return;
            }
            // A source that only reads: switched off by its sampler, and
            // nothing else (ADR-0201). Named by its thread, which the sampler
            // calls after the source.
            Contained::Source => {
                report!(
                    Event::SourcePanicked,
                    thread = std::thread::current().name().unwrap_or("a sampler"),
                    at = %at(),
                    backtrace = %std::backtrace::Backtrace::force_capture(),
                    "a source panicked - it is switched off, the service runs on"
                );
                previous(info);
                return;
            }
            Contained::No => {}
        }

        // Marked before anything else, so that a control loop on another thread
        // learns of this even if the two halves below were to take a moment
        // (ADR-0052).
        FAULTED.store(true, Ordering::Relaxed);

        // Hardware first, message second. The report is worth more to a person
        // and less to the machine, and the ordering costs nothing because the
        // hardware half cannot block. Before the machine exists there is no
        // hardware half (`arm`).
        if let Some(machine) = armed() {
            on_panic(&machine);
        }

        // The report, and it used to go nowhere (ADR-0052). The hook handed
        // straight on to the previous one, which is the standard hook, which
        // writes to stderr - and a Windows service has no stderr that anybody
        // reads. So a panic in the field left the log saying that controls were
        // handed back and never saying what happened.
        //
        // Assembled here rather than in a function of its own so that the type
        // of `info` does not have to be named, and so that nothing in this path
        // can panic a second time: two downcasts that cannot fail, a location
        // that may be absent, and a backtrace.
        let what = info
            .payload()
            .downcast_ref::<&str>()
            .map(|text| (*text).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "a panic that carried no message".to_owned());
        let at = info
            .location()
            .map_or_else(|| "an unknown place".to_owned(), ToString::to_string);
        report!(
            Event::PanicReport,
            at = %at,
            backtrace = %std::backtrace::Backtrace::force_capture(),
            "the service panicked: {what}"
        );

        // Kept, because it is what makes a panic visible when the service runs
        // as a console process - the way it is run while it is being built.
        previous(info);
    }));
}

/// Hands every control back, if the hardware can be reached at all.
///
/// Split out from the hook so it can be called without panicking.
pub(crate) fn on_panic(machine: &Shared) -> Outcome {
    // Before the lock: the watchdog asks while this holds it.
    let _excuse = machine.excuse_for(crate::machine::PANIC_BUDGET);
    let Some(mut hardware) = machine.try_lock_now() else {
        error!(
            "panic while the hardware was in use - the controls stay taken over for now; \
             the watchdog or the next start will put them back"
        );
        return Outcome::Unreachable;
    };

    hardware.panicked();
    report!(
        Event::Panicked,
        "panic - every control handed back to its hardware"
    );
    Outcome::HandedBack
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::{Machine, Shared};
    use crate::restore::{Driver, Loaded, Store};
    use crate::testing::{Scratch, SharedMock};
    use hwcockpit_engine::Backends;
    use hwcockpit_engine::Readings;
    use hwcockpit_engine::backend::mock::MockBackend;
    use hwcockpit_engine::model::{Duty, SensorValue};

    /// A machine with the simulator in it.
    fn simulated(scratch: &Scratch) -> Shared {
        let mut backends = Backends::new();
        backends
            .add(Box::new(SharedMock::new()))
            .expect("the simulator is the only backend here");
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        let (driver, _) = Driver::start(store, &mut backends);

        let mut machine = Machine::new(backends, driver);
        machine.enumerate();
        Shared::new(machine)
    }

    /// What the simulated fan is doing.
    fn rpm(machine: &Shared) -> f64 {
        let mut readings = Readings::new();
        machine.lock().read(&mut readings);
        readings
            .get(&MockBackend::tachometer_id())
            .and_then(SensorValue::as_valid)
            .unwrap_or(0.0)
    }

    #[test]
    fn a_panic_hands_the_controls_back() {
        let scratch = Scratch::new();
        let machine = simulated(&scratch);

        machine
            .lock()
            .write(&MockBackend::control_id(), Duty::new(50.0))
            .expect("write");
        assert!((rpm(&machine) - 1050.0).abs() < 1.0, "{}", rpm(&machine));

        assert_eq!(on_panic(&machine), Outcome::HandedBack);
        assert!((rpm(&machine) - 1800.0).abs() < 1.0, "{}", rpm(&machine));
    }

    #[test]
    fn a_panic_keeps_the_record() {
        // The same reasoning as a suspend and a stall: this is not a clean
        // stop. Removing the file would claim that everything is definitely
        // back, and a panic path is the last place able to claim anything.
        let scratch = Scratch::new();
        let machine = simulated(&scratch);

        machine
            .lock()
            .write(&MockBackend::control_id(), Duty::new(50.0))
            .expect("write");
        on_panic(&machine);

        let store = Store::at(scratch.store_path(), 1_700_000_000);
        assert!(
            matches!(store.load().expect("load"), Loaded::Saved(states) if states.len() == 1),
            "the file should still name the control"
        );
    }

    /// The second half of the likeliest panic (ADR-0052).
    ///
    /// `a_held_lock_is_given_up_on_at_once` below proves the first half: the
    /// hook, running on the thread that panicked, cannot take a lock that
    /// thread is holding, and does not wait for it. What nothing proved is what
    /// happens next - that the unwinding drops the guard, that the lock is then
    /// free although poisoned, and that the hand-back therefore works after
    /// all. That is the whole of what catching the panic around the loop buys,
    /// and with `panic = "abort"` none of it existed.
    ///
    /// The exit with code 3 is not here: a test cannot survive
    /// `std::process::exit`. What is testable is the promise it is made of -
    /// controls back, record kept.
    ///
    /// Alone, although it installs no hook of its own: its panic reaches
    /// whichever hook is installed at that moment. While
    /// `a_contained_panic_leaves_the_service_running` has the service's hook
    /// in place, that is the service's - and a panic outside contained work
    /// marks the service faulted and hands that test's fan back. Measured on
    /// 2026-10-18: 31 failures of that test in 300 runs of this module with
    /// eight threads, none once this one waited its turn.
    #[test]
    fn a_panic_with_the_lock_held_hands_back_once_the_guard_has_fallen() {
        let _alone = alone();
        let scratch = Scratch::new();
        let machine = simulated(&scratch);
        machine
            .lock()
            .write(&MockBackend::control_id(), Duty::new(50.0))
            .expect("write");
        assert!((rpm(&machine) - 1050.0).abs() < 1.0, "{}", rpm(&machine));

        // A pass of the control loop, holding the lock the way it does, going
        // wrong the way it must not.
        let fell = std::panic::catch_unwind(AssertUnwindSafe(|| {
            let _holding = machine.lock();
            panic!("in the middle of a pass");
        }));
        assert!(fell.is_err(), "caught rather than swallowed");

        // What the caller of the loop does with that.
        machine.panicked();

        assert!(
            (rpm(&machine) - 1800.0).abs() < 1.0,
            "the fan went back to the hardware: {}",
            rpm(&machine)
        );
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        assert!(
            matches!(store.load().expect("load"), Loaded::Saved(states) if states.len() == 1),
            "and the record is kept, because nothing here may claim it is all definitely back"
        );
    }

    /// Giving up takes the way a panic takes: the flag the control loop reads
    /// at every pass. Alone, like the panicking tests, because the flag is
    /// process-wide and would stop every loop running beside it.
    #[test]
    fn giving_up_marks_the_service_as_a_panic_does() {
        let _alone = alone();
        no_panic_is_remembered();

        give_up();
        let seen = faulted();
        no_panic_is_remembered();

        assert!(seen);
    }

    #[test]
    fn a_held_lock_is_given_up_on_at_once() {
        // The likeliest panic of all: one inside the control loop, which holds
        // the lock while it works. Waiting for it would hang the dying thread
        // on something that is quite possibly the cause.
        let scratch = Scratch::new();
        let machine = simulated(&scratch);

        let held = machine.lock();
        let started = std::time::Instant::now();
        let outcome = on_panic(&machine);
        let waited = started.elapsed();
        drop(held);

        assert_eq!(outcome, Outcome::Unreachable);
        assert!(
            waited < std::time::Duration::from_millis(50),
            "waited {waited:?}"
        );
    }

    #[test]
    fn the_installed_hook_fires_on_a_real_panic() {
        // Proves the wiring rather than the decision: that `set_hook` really
        // reaches `on_panic`, and that whatever hook was there before still
        // runs afterwards.
        // Not only against another run of this test: while the hook is
        // installed and the flag is set, no control loop in this binary may
        // be running (`alone`).
        let _serialised = alone();

        let scratch = Scratch::new();
        let machine = simulated(&scratch);
        machine
            .lock()
            .write(&MockBackend::control_id(), Duty::new(50.0))
            .expect("write");

        // A silent predecessor, so a deliberate panic does not print a report
        // that looks like a failing test.
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        install();
        arm(machine.clone());

        let panicked = std::panic::catch_unwind(|| panic!("on purpose"));
        std::panic::set_hook(before);

        // The flag the hook sets is process-wide and one-way (D4), and the
        // control loop reads it at the top of every pass. Left standing, a loop
        // test running after this one would hand back and stop on a fault that
        // belongs here - which is exactly what happened the first time, when
        // the loop still ended the process and took the whole test binary with
        // it.
        no_panic_is_remembered();

        assert!(panicked.is_err(), "the panic was not caught");
        assert!(
            (rpm(&machine) - 1800.0).abs() < 1.0,
            "the hook should have handed the control back, fan at {}",
            rpm(&machine)
        );
    }

    /// The hook is installed before the machine exists (`main`), and a panic in
    /// that stretch is still one the service does not carry on from: it marks
    /// the service faulted (ADR-0052) and reaches the predecessor, without a
    /// machine to hand back through. The fan here is driven by a machine the
    /// hook was never given, and stays so.
    #[test]
    fn a_panic_before_the_machine_is_armed_marks_the_service_faulted() {
        let _serialised = alone();
        no_panic_is_remembered();

        let scratch = Scratch::new();
        let machine = simulated(&scratch);
        machine
            .lock()
            .write(&MockBackend::control_id(), Duty::new(50.0))
            .expect("write");

        let reached = std::sync::Arc::new(AtomicBool::new(false));
        let before = std::panic::take_hook();
        let seen_by_predecessor = reached.clone();
        std::panic::set_hook(Box::new(move |_| {
            seen_by_predecessor.store(true, Ordering::Relaxed);
        }));
        install();
        disarm();

        let panicked = std::panic::catch_unwind(|| panic!("while starting"));
        let seen = faulted();
        std::panic::set_hook(before);
        no_panic_is_remembered();

        assert!(panicked.is_err());
        assert!(seen, "the service is marked faulted");
        assert!(
            reached.load(Ordering::Relaxed),
            "the predecessor still runs"
        );
        assert!(
            (rpm(&machine) - 1050.0).abs() < 1.0,
            "nothing was handed back through a machine the hook did not have, fan at {}",
            rpm(&machine)
        );
    }

    /// ADR-0233: a body that ends of its own accord ends with its own code.
    #[test]
    fn a_body_that_returns_keeps_its_code() {
        assert_eq!(stop_on_a_panic(|| 0), 0);
        assert_eq!(stop_on_a_panic(|| 9), 9);
    }

    /// ADR-0233: a panic in the body before the machine is armed - while the
    /// settings load, say - is a stop with code 3, and nothing is handed
    /// back: this run has taken nothing over. The fan here is driven by a
    /// machine the guard was never given, and stays so.
    #[test]
    fn a_panic_in_the_body_before_arm_stops_with_code_3_and_hands_nothing_back() {
        let _alone = alone();
        no_panic_is_remembered();
        let scratch = Scratch::new();
        let machine = simulated(&scratch);
        machine
            .lock()
            .write(&MockBackend::control_id(), Duty::new(50.0))
            .expect("write");

        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        disarm();
        let code = stop_on_a_panic(|| panic!("while the settings load"));
        std::panic::set_hook(before);
        no_panic_is_remembered();

        assert_eq!(code, 3);
        assert_eq!(code, crate::exit::STUCK.unsigned_abs());
        assert!(
            (rpm(&machine) - 1050.0).abs() < 1.0,
            "nothing was handed back, fan at {}",
            rpm(&machine)
        );
    }

    /// ADR-0233: a panic in the body once the machine is armed - in the
    /// clean stop, holding the lock - hands back through the lock the
    /// unwinding has freed, keeps the saved state and is a stop with code 3.
    ///
    /// The hook in place is a silent one, not the service's, so the hand-back
    /// seen here is the guard's and not the hook's - which could not have
    /// taken the lock anyway, held as it was by the panicking thread.
    #[test]
    fn a_panic_in_the_body_after_arm_hands_back_keeps_the_state_and_stops_with_code_3() {
        let _alone = alone();
        no_panic_is_remembered();
        let scratch = Scratch::new();
        let machine = simulated(&scratch);
        machine
            .lock()
            .write(&MockBackend::control_id(), Duty::new(50.0))
            .expect("write");

        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        arm(machine.clone());
        let code = stop_on_a_panic(|| {
            let _holding = machine.lock();
            panic!("in the clean stop");
        });
        disarm();
        std::panic::set_hook(before);
        no_panic_is_remembered();

        assert_eq!(code, 3);
        assert!(
            (rpm(&machine) - 1800.0).abs() < 1.0,
            "the fan went back to the hardware: {}",
            rpm(&machine)
        );
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        assert!(
            matches!(store.load().expect("load"), Loaded::Saved(states) if states.len() == 1),
            "the record is kept, as after the loop's own panic"
        );
    }

    /// A panic in contained work - a request - ends that work and nothing else:
    /// the service is not marked faulted, and the fan the loop drives stays
    /// where it is (ADR-0085). Before, the hook handed every control back and
    /// the loop ended the process.
    #[test]
    fn a_contained_panic_leaves_the_service_running() {
        let _serialised = alone();
        no_panic_is_remembered();

        let scratch = Scratch::new();
        let machine = simulated(&scratch);
        machine
            .lock()
            .write(&MockBackend::control_id(), Duty::new(50.0))
            .expect("write");

        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        install();
        arm(machine.clone());

        let answered = contained(|| -> u32 { panic!("a request that panics") });
        let still = contained(|| 7);
        let seen = faulted();
        std::panic::set_hook(before);
        no_panic_is_remembered();

        assert_eq!(answered, None);
        assert_eq!(still, Some(7), "the mark is gone after the work");
        assert!(!seen, "a contained panic must not mark the service faulted");
        assert!(
            (rpm(&machine) - 1050.0).abs() < 1.0,
            "the driven fan stays driven, at {}",
            rpm(&machine)
        );
    }

    /// ADR-0201: a panic on a thread marked as a source's leaves the service
    /// as it is - the sampler switches the source off - while the same panic
    /// on an unmarked thread still marks it faulted.
    #[test]
    fn a_source_s_panic_leaves_the_service_running() {
        let _serialised = alone();
        no_panic_is_remembered();

        let scratch = Scratch::new();
        let machine = simulated(&scratch);
        machine
            .lock()
            .write(&MockBackend::control_id(), Duty::new(50.0))
            .expect("write");

        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        install();
        arm(machine.clone());

        let ended = std::thread::spawn(|| {
            as_a_source();
            std::panic::catch_unwind(|| panic!("a reader that panics")).is_err()
        })
        .join()
        .expect("the thread caught its own panic");
        let seen = faulted();
        std::panic::set_hook(before);
        no_panic_is_remembered();

        assert!(ended);
        assert!(!seen, "a source's panic must not mark the service faulted");
        assert!(
            (rpm(&machine) - 1050.0).abs() < 1.0,
            "the driven fan stays driven, at {}",
            rpm(&machine)
        );
    }
}
