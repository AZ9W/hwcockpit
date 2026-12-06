// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Running as a Windows service, and stopping cleanly.
//!
//! The service control manager starts the process, waits for it to say it is
//! running, and later tells it to stop. The part that matters to HardwareCockpit is
//! the stop: every control has to go back to its firmware and the state file
//! has to go away (`docs/02-architecture/security-model.md`, 2.2).
//!
//! # Preshutdown, not shutdown
//!
//! At shutdown a service gets a few seconds. `SERVICE_CONTROL_PRESHUTDOWN`
//! comes earlier and gives far more - the system waits for the service to
//! stop, up to a timeout of three minutes by default - which is why the safety
//! model names it.
//!
//! The two are alternatives rather than a pair: Microsoft's documentation of
//! the control handler states that a service registered for preshutdown does
//! not receive the shutdown notification, because by then it has already
//! stopped. So this accepts stop and preshutdown, and nothing else.
//!
//! The default timeout is not changed. Handing a handful of registers back
//! takes milliseconds, and a service that asked the system to wait longer for
//! that would be taking something it does not need.
//!
//! # One process, one service
//!
//! `SERVICE_WIN32_OWN_PROCESS`, so the callbacks Windows gives no context
//! pointer to can use a module-level slot instead of being made general.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

#[cfg(windows)]
use crate::waitable::Event;

/// How long the service asks the system to wait while it stops, in
/// milliseconds.
///
/// Handing the controls back is a few register writes. The figure is a
/// promise, not a plan: a service that overstates it makes shutdown look
/// hung, and one that understates it gets stopped mid-write.
const STOP_WAIT_HINT_MS: u32 = 5_000;

/// Asked to stop - and a way to wait that ends the moment it is.
///
/// Handed to the service body, which is expected to look at it between passes
/// rather than to be interrupted. Nothing here forces anything to end: a stop
/// that tore the control loop out mid-write is exactly what this project is
/// built to avoid.
#[derive(Clone, Debug)]
pub struct Stopping {
    inner: Arc<(Mutex<bool>, Condvar)>,
    /// An event that is set when a stop is asked for, where one could be made.
    ///
    /// For the one caller that has to wait on a stop **and** on a Windows
    /// timer at the same time: `WaitForMultipleObjects` takes handles, and a
    /// condition variable is not one. The control loop's pacing needs exactly
    /// that (`pace.rs`, ADR-0060).
    ///
    /// Both are set in [`Stopping::ask`], under the same lock, so they cannot
    /// disagree. `None` where the event could not be created, and then the
    /// pacing falls back to waiting on the condition variable - which is what
    /// every build before ADR-0060 did.
    #[cfg(windows)]
    event: Option<Arc<Event>>,
}

impl Default for Stopping {
    fn default() -> Self {
        Self::new()
    }
}

impl Stopping {
    /// Nobody has asked yet.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Arc::new((Mutex::new(false), Condvar::new())),
            #[cfg(windows)]
            event: Event::create().ok().map(Arc::new),
        }
    }

    /// The handle that becomes signalled when a stop is asked for.
    ///
    /// `None` where no event could be made; see the field.
    ///
    /// Inside this crate only (ADR-0012); outside it, [`Self::event`].
    #[cfg(windows)]
    #[must_use]
    pub(crate) fn handle(&self) -> Option<windows::Win32::Foundation::HANDLE> {
        self.event.as_ref().map(|event| event.handle())
    }

    /// The same event, for a caller that waits through a safe interface.
    ///
    /// What a connection thread passes to
    /// [`crate::pipe::PipeConnection::wait_for_bytes`] so that a stop ends its
    /// sleep. `None` for the same reason as above.
    #[cfg(windows)]
    #[must_use]
    pub fn event(&self) -> Option<&Event> {
        self.event.as_deref()
    }

    /// Asks the body to finish.
    ///
    /// Called from the service control handler, from a console Ctrl+C, and
    /// from tests. Asking twice is asking once.
    pub fn ask(&self) {
        let (lock, condvar) = &*self.inner;
        let mut asked = lock.lock().unwrap_or_else(PoisonError::into_inner);
        *asked = true;
        #[cfg(windows)]
        if let Some(event) = &self.event {
            // Under the lock, so that nobody can see the flag set and the
            // event unset. A manual-reset event stays signalled, which is
            // right: a stop is never taken back.
            event.set();
        }
        // All of them: whoever is waiting has something to finish.
        condvar.notify_all();
    }

    /// Whether anyone has asked.
    pub fn asked(&self) -> bool {
        let (lock, _) = &*self.inner;
        *lock.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits up to `timeout`, returning early when asked to stop.
    ///
    /// The control loop's pacing: it does a pass and then waits out the rest
    /// of its cycle here. A stop during that wait is answered at once instead
    /// of a second later, which is the difference between a service that stops
    /// and one that seems to hang.
    ///
    /// Returns whether it was asked to stop.
    pub fn wait(&self, timeout: Duration) -> bool {
        let (lock, condvar) = &*self.inner;
        let asked = lock.lock().unwrap_or_else(PoisonError::into_inner);
        let (asked, _) = condvar
            .wait_timeout_while(asked, timeout, |asked| !*asked)
            .unwrap_or_else(PoisonError::into_inner);
        *asked
    }
}

/// Why running under the service control manager did not work.
#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    /// The process was not started by the service control manager.
    ///
    /// Its own case rather than an error string: it is what happens every time
    /// someone runs the executable by hand, and the answer is a hint, not a
    /// stack trace.
    #[error("not started by the service control manager")]
    NotAService,
    /// A Windows call failed.
    #[error("system call {call} failed: {source}")]
    Call {
        /// The call that failed.
        call: &'static str,
        /// What the operating system said.
        #[source]
        source: std::io::Error,
    },
    /// Two services in one process, or one started twice.
    #[error("a service is already running in this process")]
    AlreadyRunning,
}

/// What the service runs, once Windows has started it, and the code it ends
/// with: nought for a clean stop, anything else for one on an error.
type Body = Box<dyn FnOnce(&Stopping) -> u32 + Send>;

/// The body of the service, waiting to be run by the dispatcher.
///
/// Windows calls the service entry point with no context of its own, so what
/// to run is left here for it to pick up. Taken out on the way in, which is
/// also what stops a second dispatcher from running it twice.
static BODY: Mutex<Option<Body>> = Mutex::new(None);

/// The name the service was registered under, as wide characters.
static NAME: Mutex<Vec<u16>> = Mutex::new(Vec::new());

/// What the control handler needs, once the service is under way.
static CONTROL: Mutex<Option<Control>> = Mutex::new(None);

/// The handle and the flag the control handler works with.
#[derive(Debug)]
struct Control {
    /// `SERVICE_STATUS_HANDLE` as a plain number, because the handle type is
    /// a raw pointer and this crosses a thread boundary. It is only ever
    /// passed back to Windows.
    handle: Arc<AtomicUsize>,
    stopping: Stopping,
}

/// Runs `body` under the service control manager, and returns when it stops.
///
/// `body` returns the service's exit code: nought for a clean stop, anything
/// else for a stop on an error. Windows is told the second as a
/// service-specific error with that code, and only then do the recovery
/// actions apply to a service that stopped rather than crashed.
///
/// The error to expect is [`ServiceError::NotAService`]: that is what running
/// the executable from a console looks like.
///
/// # Errors
///
/// [`ServiceError::NotAService`] when the dispatcher cannot reach the service
/// control manager, [`ServiceError::AlreadyRunning`] when a body is already
/// waiting to be run in this process, and [`ServiceError::Call`] when
/// `StartServiceCtrlDispatcher` fails for any other reason.
#[cfg(windows)]
pub fn run<Work>(name: &str, body: Work) -> Result<(), ServiceError>
where
    Work: FnOnce(&Stopping) -> u32 + Send + 'static,
{
    use windows::Win32::Foundation::ERROR_FAILED_SERVICE_CONTROLLER_CONNECT;
    use windows::Win32::System::Services::{SERVICE_TABLE_ENTRYW, StartServiceCtrlDispatcherW};
    use windows::core::PWSTR;

    let mut wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    {
        let mut slot = BODY.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.is_some() {
            return Err(ServiceError::AlreadyRunning);
        }
        *slot = Some(Box::new(body));
        NAME.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone_from(&wide);
    }

    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: PWSTR(wide.as_mut_ptr()),
            lpServiceProc: Some(service_main),
        },
        // The list is terminated by an entry of zeroes.
        SERVICE_TABLE_ENTRYW::default(),
    ];

    // SAFETY: `table` is a valid, null-terminated service table that outlives
    // the call - the dispatcher blocks until every service in it has stopped -
    // and `wide` outlives `table` for the same reason.
    let result = unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) };

    // Whatever happened, nothing is waiting to be run any more.
    let _ = BODY.lock().unwrap_or_else(PoisonError::into_inner).take();

    result.map_err(|error| {
        // The HRESULT carries the Win32 code in its low word.
        if error.code().0.cast_unsigned() & 0xFFFF == ERROR_FAILED_SERVICE_CONTROLLER_CONNECT.0 {
            ServiceError::NotAService
        } else {
            ServiceError::Call {
                call: "StartServiceCtrlDispatcher",
                source: std::io::Error::from(error),
            }
        }
    })
}

/// Service mode - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn run<Work>(name: &str, body: Work) -> Result<(), ServiceError>
where
    Work: FnOnce(&Stopping) -> u32 + Send + 'static,
{
    let _ = (name, body);
    Err(ServiceError::NotAService)
}

/// What Windows calls once the service has been started.
///
/// Reports the states the service control manager expects, runs the body, and
/// reports that it has stopped.
#[cfg(windows)]
unsafe extern "system" fn service_main(_argc: u32, _argv: *mut windows::core::PWSTR) {
    use windows::Win32::System::Services::{
        RegisterServiceCtrlHandlerExW, SERVICE_ACCEPT_PRESHUTDOWN, SERVICE_ACCEPT_STOP,
        SERVICE_RUNNING, SERVICE_START_PENDING,
    };
    use windows::core::PCWSTR;

    let Some(body) = BODY.lock().unwrap_or_else(PoisonError::into_inner).take() else {
        // Nothing to run. Reporting a status is impossible without a handle,
        // so the only honest thing left is to return and let the service
        // control manager time out.
        return;
    };

    let name = NAME.lock().unwrap_or_else(PoisonError::into_inner).clone();
    // SAFETY: `name` is a null-terminated wide string that lives to the end of
    // this function, and the handler is a plain function pointer with no
    // context of its own.
    // Without a handle nothing can be reported and nothing can be controlled.
    // Running the body anyway would produce a service that cannot be stopped.
    let Ok(handle) =
        (unsafe { RegisterServiceCtrlHandlerExW(PCWSTR(name.as_ptr()), Some(on_control), None) })
    else {
        return;
    };

    let stopping = Stopping::new();
    let slot = Arc::new(AtomicUsize::new(handle.0 as usize));
    *CONTROL.lock().unwrap_or_else(PoisonError::into_inner) = Some(Control {
        handle: Arc::clone(&slot),
        stopping: stopping.clone(),
    });

    // Reported before anything else, so that a start which takes a while does
    // not look like one that failed.
    report(
        handle.0 as usize,
        SERVICE_START_PENDING.0,
        0,
        STOP_WAIT_HINT_MS,
    );
    report(
        handle.0 as usize,
        SERVICE_RUNNING.0,
        SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_PRESHUTDOWN,
        0,
    );

    // No `catch_unwind` here: a panic that unwound out of the body would
    // abort at this function's edge (ADR-0052). The body catches its own
    // and returns a code for it, because only it knows what to hand back
    // (ADR-0233, `panic::stop_on_a_panic` in hwcockpitd).
    let code = body(&stopping);

    // The handler has already reported STOP_PENDING; this is the end of it -
    // with the code, so that a stop on an error reads as one.
    report_stopped(handle.0 as usize, code);
    let _ = CONTROL
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
}

/// What Windows calls to control the service.
///
/// Must return quickly. Everything here is a flag and one status report; the
/// work of stopping belongs to the body, which is holding the hardware.
#[cfg(windows)]
unsafe extern "system" fn on_control(
    control: u32,
    _event_type: u32,
    _event_data: *mut core::ffi::c_void,
    _context: *mut core::ffi::c_void,
) -> u32 {
    use windows::Win32::Foundation::{ERROR_CALL_NOT_IMPLEMENTED, NO_ERROR};
    use windows::Win32::System::Services::{
        SERVICE_CONTROL_INTERROGATE, SERVICE_CONTROL_PRESHUTDOWN, SERVICE_CONTROL_STOP,
        SERVICE_STOP_PENDING,
    };

    match control {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_PRESHUTDOWN => {
            let held = CONTROL.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(entry) = held.as_ref() {
                // Said before asking, so the system knows to wait rather than
                // to assume the service has gone.
                report(
                    entry.handle.load(Ordering::Acquire),
                    SERVICE_STOP_PENDING.0,
                    0,
                    STOP_WAIT_HINT_MS,
                );
                // Which of the two it was: afterwards, the log is the only
                // way to tell whether the hand-back at shutdown came through
                // preshutdown or through a stop somebody asked for.
                tracing::info!(
                    reason = if control == SERVICE_CONTROL_PRESHUTDOWN {
                        "shutdown"
                    } else {
                        "stop"
                    },
                    "asked to stop"
                );
                entry.stopping.ask();
            }
            NO_ERROR.0
        }
        // The service control manager already knows the state; saying so again
        // is all this asks for.
        SERVICE_CONTROL_INTERROGATE => NO_ERROR.0,
        _ => ERROR_CALL_NOT_IMPLEMENTED.0,
    }
}

/// Tells the service control manager the service has stopped, and how.
///
/// A `code` of nought is a clean stop. Anything else is reported as
/// `ERROR_SERVICE_SPECIFIC_ERROR` with the code beside it: the recovery
/// actions apply to a service that stops with an exit code other than nought
/// only then, and only because the registration asks for it
/// (`SERVICE_FAILURE_ACTIONS_FLAG`, `registration.rs`). This always reported
/// nought, so a start that failed on a driver that was not ready yet was
/// never tried again.
#[cfg(windows)]
fn report_stopped(handle: usize, code: u32) {
    use windows::Win32::System::Services::SERVICE_STOPPED;

    send_status(handle, SERVICE_STOPPED.0, 0, 0, exit_codes(code));
}

/// The two exit codes of `SERVICE_STATUS` for a body's code: both nought for
/// a clean stop, `ERROR_SERVICE_SPECIFIC_ERROR` and the code otherwise.
#[cfg(windows)]
fn exit_codes(code: u32) -> (u32, u32) {
    use windows::Win32::Foundation::ERROR_SERVICE_SPECIFIC_ERROR;

    if code == 0 {
        (0, 0)
    } else {
        (ERROR_SERVICE_SPECIFIC_ERROR.0, code)
    }
}

/// Tells the service control manager where the service stands.
#[cfg(windows)]
fn report(handle: usize, state: u32, accepts: u32, wait_hint_ms: u32) {
    send_status(handle, state, accepts, wait_hint_ms, (0, 0));
}

/// The progress counter of a pending start or stop.
///
/// `SERVICE_STATUS` asks for it: a service increments `dwCheckPoint` with
/// every report while an operation is pending, so that the service control
/// manager can tell a slow stop from a hung one, and sets it to nought once
/// the state is settled. It was always nought.
#[cfg(windows)]
static CHECKPOINT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The status to report, with the checkpoint `progress` says is next.
#[cfg(windows)]
fn status_of(
    state: u32,
    accepts: u32,
    wait_hint_ms: u32,
    (win32, specific): (u32, u32),
    progress: &std::sync::atomic::AtomicU32,
) -> windows::Win32::System::Services::SERVICE_STATUS {
    use windows::Win32::System::Services::{
        ENUM_SERVICE_TYPE, SERVICE_CONTINUE_PENDING, SERVICE_PAUSE_PENDING, SERVICE_START_PENDING,
        SERVICE_STATUS, SERVICE_STATUS_CURRENT_STATE, SERVICE_STOP_PENDING,
        SERVICE_WIN32_OWN_PROCESS,
    };

    let pending = [
        SERVICE_START_PENDING.0,
        SERVICE_STOP_PENDING.0,
        SERVICE_PAUSE_PENDING.0,
        SERVICE_CONTINUE_PENDING.0,
    ]
    .contains(&state);
    let checkpoint = if pending {
        progress.fetch_add(1, Ordering::AcqRel).saturating_add(1)
    } else {
        progress.store(0, Ordering::Release);
        0
    };
    SERVICE_STATUS {
        dwServiceType: ENUM_SERVICE_TYPE(SERVICE_WIN32_OWN_PROCESS.0),
        dwCurrentState: SERVICE_STATUS_CURRENT_STATE(state),
        dwControlsAccepted: accepts,
        dwWin32ExitCode: win32,
        dwServiceSpecificExitCode: specific,
        dwCheckPoint: checkpoint,
        dwWaitHint: wait_hint_ms,
    }
}

/// The status call itself, with the two exit codes.
#[cfg(windows)]
fn send_status(handle: usize, state: u32, accepts: u32, wait_hint_ms: u32, exits: (u32, u32)) {
    use windows::Win32::System::Services::{SERVICE_STATUS_HANDLE, SetServiceStatus};

    if handle == 0 {
        return;
    }
    let status = status_of(state, accepts, wait_hint_ms, exits, &CHECKPOINT);

    // SAFETY: the handle came from a successful registration, and `status` is
    // a valid structure that outlives the call.
    let sent = unsafe {
        SetServiceStatus(
            SERVICE_STATUS_HANDLE(handle as *mut core::ffi::c_void),
            &raw const status,
        )
    };
    // Said, not acted on: nothing here can report it any other way, and the
    // service goes on either way. But a stop the system never heard of looks
    // like a hang from outside, and the log is where that gets explained.
    if let Err(problem) = sent {
        tracing::warn!(state, problem = %problem, "the service status could not be reported");
    }
}

/// Asks `stopping` when the console window is closed or Ctrl+C is pressed.
///
/// For `--console`, so that a run in a terminal ends the same way a service
/// does: controls back, state file gone. Without it, Ctrl+C kills the process
/// and leaves the fans where they were - recoverable from the state file at the
/// next start, but recoverable is not the same as correct.
///
/// Closing the window only ends it cleanly if the caller says when it is done,
/// through [`console_finished`]: until then the handler holds the process open.
///
/// # Errors
///
/// [`ServiceError::Call`] when `SetConsoleCtrlHandler` does not take the
/// handler.
#[cfg(windows)]
pub fn on_console_stop(stopping: &Stopping) -> Result<(), ServiceError> {
    use windows::Win32::System::Console::SetConsoleCtrlHandler;

    *CONSOLE_STOPPING
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(stopping.clone());

    // SAFETY: the handler is a plain function pointer and stays valid for the
    // life of the process.
    unsafe { SetConsoleCtrlHandler(Some(on_console_event), true) }.map_err(|error| {
        ServiceError::Call {
            call: "SetConsoleCtrlHandler",
            source: std::io::Error::from(error),
        }
    })
}

/// Console handler - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn on_console_stop(stopping: &Stopping) -> Result<(), ServiceError> {
    let _ = stopping;
    Ok(())
}

/// Who to ask when the console says stop.
static CONSOLE_STOPPING: Mutex<Option<Stopping>> = Mutex::new(None);

/// Set once the console run has handed everything back.
static CONSOLE_FINISHED: Finished = Finished::new();

/// How long the console handler holds the process open for the hand-back
/// when the window closes, the user logs off or the machine shuts down.
///
/// Below the five seconds Windows gives a closing console before it ends the
/// process anyway (`HandlerRoutine`, Timeouts: `SPI_GETHUNGAPPTIMEOUT`,
/// 5000 ms), so that this handler and not the system decides when the wait is
/// over. The hand-back itself is budgeted at three seconds
/// (`hwcockpitd`, `machine.rs`, `STOP_BUDGET`), and the loop sees the stop
/// within one wait.
const CONSOLE_GRACE: Duration = Duration::from_millis(4500);

/// Tells the console handler that the run has handed everything back, so a
/// closing window may now end the process.
///
/// Called once the body has returned, whatever it returned with: a run that
/// ended on an error has nothing more to hand back either.
pub fn console_finished() {
    CONSOLE_FINISHED.set();
}

/// A flag one thread sets and another waits for.
struct Finished {
    done: Mutex<bool>,
    signal: Condvar,
}

impl Finished {
    const fn new() -> Self {
        Self {
            done: Mutex::new(false),
            signal: Condvar::new(),
        }
    }

    fn set(&self) {
        *self.done.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.signal.notify_all();
    }

    /// Waits until it is set or `grace` has passed. `true` if it was set.
    fn wait(&self, grace: Duration) -> bool {
        let done = self.done.lock().unwrap_or_else(PoisonError::into_inner);
        let (done, _) = self
            .signal
            .wait_timeout_while(done, grace, |done| !*done)
            .unwrap_or_else(PoisonError::into_inner);
        *done
    }
}

/// What Windows calls for Ctrl+C and for the console window closing.
#[cfg(windows)]
unsafe extern "system" fn on_console_event(event: u32) -> windows::core::BOOL {
    let stopping = CONSOLE_STOPPING
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    console_event(event, stopping.as_ref(), &CONSOLE_FINISHED, CONSOLE_GRACE).into()
}

/// Answers one console event: asks for the stop, and for the events after
/// which Windows ends the process, stays until the hand-back is done.
///
/// Every event means the same thing here - finish. They differ in what
/// happens once this returns. After Ctrl+C the process runs on, and the loop
/// stops in its own time. After closing the window, logging off or shutting
/// down, Windows ends the process the moment a handler returns `TRUE`
/// (`HandlerRoutine`, Remarks), and returning at once - as this did - ended it
/// before the loop reached its hand-back, with the fans still taken over.
#[cfg(windows)]
fn console_event(
    event: u32,
    stopping: Option<&Stopping>,
    finished: &Finished,
    grace: Duration,
) -> bool {
    use windows::Win32::System::Console::{
        CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT,
    };

    let Some(stopping) = stopping else {
        return false;
    };
    stopping.ask();
    if matches!(
        event,
        CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT | CTRL_SHUTDOWN_EVENT
    ) {
        // Whether it came or the grace ran out, the answer is the same: there
        // is nothing better to do than let Windows end it. The state file
        // covers a hand-back that did not finish in time.
        let _ = finished.wait(grace);
    }
    true
}

#[cfg(test)]
mod tests {
    /// A pending state counts up, a settled one says nought and starts the
    /// count again.
    #[test]
    #[cfg(windows)]
    fn a_pending_state_reports_its_progress() {
        use std::sync::atomic::AtomicU32;
        use windows::Win32::System::Services::{
            SERVICE_RUNNING, SERVICE_START_PENDING, SERVICE_STOP_PENDING, SERVICE_STOPPED,
        };

        let progress = AtomicU32::new(0);
        let at = |state: u32| status_of(state, 0, 5_000, (0, 0), &progress).dwCheckPoint;
        assert_eq!(at(SERVICE_START_PENDING.0), 1);
        assert_eq!(at(SERVICE_RUNNING.0), 0);
        assert_eq!(at(SERVICE_STOP_PENDING.0), 1, "counted afresh");
        assert_eq!(at(SERVICE_STOP_PENDING.0), 2, "a second report is progress");
        assert_eq!(at(SERVICE_STOPPED.0), 0);
    }

    use super::*;
    use std::time::Instant;

    #[test]
    fn nobody_has_asked_to_begin_with() {
        assert!(!Stopping::new().asked());
    }

    #[test]
    fn asking_is_seen() {
        let stopping = Stopping::new();
        stopping.ask();
        assert!(stopping.asked());
    }

    /// Closing the window waits for the hand-back, and returns the moment it
    /// is done - not before, which is what ended the process with the fans
    /// still taken over.
    #[cfg(windows)]
    #[test]
    fn closing_the_console_waits_for_the_hand_back() {
        use windows::Win32::System::Console::CTRL_CLOSE_EVENT;

        let stopping = Stopping::new();
        let finished = Arc::new(Finished::new());
        let body = Arc::clone(&finished);
        let asked = stopping.clone();
        std::thread::spawn(move || {
            // The body: it sees the stop, hands back, says so.
            asked.wait(Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(150));
            body.set();
        });

        let started = Instant::now();
        assert!(console_event(
            CTRL_CLOSE_EVENT,
            Some(&stopping),
            &finished,
            Duration::from_secs(5)
        ));
        let waited = started.elapsed();
        assert!(stopping.asked());
        assert!(
            waited >= Duration::from_millis(150),
            "returned after {waited:?}"
        );
        assert!(waited < Duration::from_secs(4), "returned after {waited:?}");
    }

    /// A body that never says it is done does not hold the process past the
    /// grace - and Ctrl+C, after which the process runs on, holds nothing.
    #[cfg(windows)]
    #[test]
    fn the_console_handler_waits_no_longer_than_its_grace() {
        use windows::Win32::System::Console::{CTRL_C_EVENT, CTRL_SHUTDOWN_EVENT};

        let stopping = Stopping::new();
        let never = Finished::new();

        let started = Instant::now();
        assert!(console_event(
            CTRL_SHUTDOWN_EVENT,
            Some(&stopping),
            &never,
            Duration::from_millis(50)
        ));
        assert!(started.elapsed() >= Duration::from_millis(50));

        let started = Instant::now();
        assert!(console_event(
            CTRL_C_EVENT,
            Some(&stopping),
            &never,
            Duration::from_secs(5)
        ));
        assert!(started.elapsed() < Duration::from_secs(1));

        assert!(!console_event(CTRL_C_EVENT, None, &never, Duration::ZERO));
    }

    /// A clean stop says nought; a stop on an error says so in the way the
    /// recovery actions read it.
    #[cfg(windows)]
    #[test]
    fn a_stop_on_an_error_is_reported_as_one() {
        assert_eq!(exit_codes(0), (0, 0));
        // ERROR_SERVICE_SPECIFIC_ERROR, with the service's own code beside it.
        assert_eq!(exit_codes(9), (1066, 9));
        // A panic in the body (ADR-0233): the code the loop ends with after
        // one, reported as the service's own error.
        assert_eq!(exit_codes(3), (1066, 3));
    }

    #[test]
    fn asking_twice_is_asking_once() {
        // The control handler can be called again, and a console can send more
        // than one event.
        let stopping = Stopping::new();
        stopping.ask();
        stopping.ask();
        assert!(stopping.asked());
    }

    #[test]
    fn a_wait_ends_the_moment_it_is_asked() {
        // The difference between a service that stops and one that looks hung:
        // the control loop spends almost all its time in this wait.
        let stopping = Stopping::new();
        let from_elsewhere = stopping.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            from_elsewhere.ask();
        });

        let started = Instant::now();
        let asked = stopping.wait(Duration::from_secs(30));
        let waited = started.elapsed();

        assert!(asked, "the wait should report why it ended");
        assert!(waited < Duration::from_secs(1), "waited {waited:?}");
    }

    #[test]
    fn a_wait_that_was_not_asked_runs_out() {
        let stopping = Stopping::new();
        let started = Instant::now();
        let asked = stopping.wait(Duration::from_millis(20));
        assert!(!asked);
        assert!(started.elapsed() >= Duration::from_millis(20));
    }

    #[test]
    fn a_wait_after_the_asking_does_not_wait() {
        // The order the control loop hits on its last pass: asked while it was
        // working, then reaching the wait.
        let stopping = Stopping::new();
        stopping.ask();

        let started = Instant::now();
        assert!(stopping.wait(Duration::from_secs(30)));
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}
