// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One window per session, however often the program is started.
//!
//! Autostart makes this necessary rather than merely tidy: the interface is
//! already running when someone clicks its icon, and without this they would
//! get a second window, a second tray icon and a second connection to the
//! service. What they wanted was the window they already have.
//!
//! # A mutex to claim it, an event to be fetched by
//!
//! The first instance claims a named mutex and waits on a named event. A
//! second one finds the mutex taken, sets the event so the first shows itself,
//! and ends - granting it the foreground first, which Windows would otherwise
//! keep from a process woken in the background (`let_it_come_forward`).
//! Both names are `Local\`, which is per logon session: two people
//! logged on to the same machine each get their own window, which is what
//! "one window per session" means.
//!
//! # Asked from outside
//!
//! The command line uses the same events (F-043, ADR-0027): `hwcockpit window
//! show` sets the one a second start sets, and `hwcockpit window hide` sets a
//! second one the instance closes its window on. Neither goes through the
//! service - the window belongs to the person, not to the machine. An event
//! exists only while a handle to it is open, so not finding it means no
//! instance is running in this session; see [`signal`].
//!
//! # A press in the notification centre
//!
//! Windows starts the program anew for a press on one of its notifications in the
//! notification centre (`crate::desktop::activator`, ADR-0245). Where
//! HardwareCockpit already runs, that process tells it where the press leads and
//! ends: two more events, one for the alarms ([`Signal::Alarms`]) and one for the
//! Events page ([`Signal::Events`]), which the instance alone creates and listens
//! to ([`Instance::when_asked_to_open`]), as it does the hide event.

use std::sync::Arc;

use crate::PlatformError;

/// The name the interface claims its slot under, and the command line
/// signals it by.
pub const INTERFACE: &str = "HardwareCockpit";

/// A claim on being the one instance.
#[derive(Debug)]
pub struct Instance {
    /// The mutex, held for as long as this lives.
    mutex: isize,
    /// The event a later instance sets to ask for attention.
    event: Arc<Beacon>,
    /// The event that asks for the window to be closed.
    hide: Arc<Beacon>,
    /// The event that asks for the window opened on the alarms.
    alarms: Arc<Beacon>,
    /// The event that asks for the window opened on the Events page.
    events: Arc<Beacon>,
}

/// The event another instance can be fetched by.
#[derive(Debug)]
pub struct Beacon {
    event: isize,
}

// SAFETY: the mutex handle is an opaque kernel value that is only ever passed
// back to Windows, and this type owns it exclusively. The handle is valid in
// every thread of the process; what is bound to a thread is the mutex's
// ownership, which `CreateMutexW` gave the thread that called `claim`. Dropped
// on another thread, `ReleaseMutex` fails (`ERROR_NOT_OWNER`, and the answer is
// ignored) and `CloseHandle` still closes the handle - with the last handle the
// name is gone, and the name is all the slot is judged by: `claim` asks whether
// it exists, never who owns it.
unsafe impl Send for Instance {}
// SAFETY: nothing here is mutated through a shared reference; the handles are
// read and handed to Windows, which is free to be called from any thread.
unsafe impl Sync for Instance {}
// SAFETY: the event handle is an opaque kernel value owned by this type alone.
unsafe impl Send for Beacon {}
// SAFETY: `SetEvent` and `WaitForSingleObject` may be called from any thread,
// and nothing in this type changes.
unsafe impl Sync for Beacon {}

/// What another program can ask of the running instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    /// Open the window, or bring it to the front - what a second start asks.
    Show,
    /// Close the window. The program stays, in the tray (ADR-0218).
    Hide,
    /// A notification about the alarms was pressed in the notification centre:
    /// open the window on them (ADR-0245).
    Alarms,
    /// A notification that leads to the Events page was pressed in the
    /// notification centre: open the window there (ADR-0106).
    Events,
}

impl Signal {
    /// The name of the event behind it, for the instance called `name`.
    fn event_name(self, name: &str) -> String {
        match self {
            Self::Show => format!(r"Local\{name}-show"),
            Self::Hide => format!(r"Local\{name}-hide"),
            Self::Alarms => format!(r"Local\{name}-alarms"),
            Self::Events => format!(r"Local\{name}-events"),
        }
    }
}

/// What claiming found.
#[derive(Debug)]
pub enum Claimed {
    /// Nobody else was there. This process is the instance.
    Ours(Instance),
    /// Somebody else already is. Ask them to show themselves and end.
    Running(Beacon),
}

/// Claims the single-instance slot for `name`.
///
/// # Errors
///
/// [`PlatformError::Call`] when the mutex or the show event cannot be created,
/// or, for the instance, the hide event or one of the two a press in the
/// notification centre sets - the mutex is then released, and the slot free
/// again.
#[cfg(windows)]
pub fn claim(name: &str) -> Result<Claimed, PlatformError> {
    use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::PCWSTR;

    let mutex_name = wide(&format!(r"Local\{name}-instance"));

    // SAFETY: the name is a null-terminated wide string; no security
    // attributes means the default, which is this session.
    let mutex =
        unsafe { CreateMutexW(None, true, PCWSTR(mutex_name.as_ptr())) }.map_err(|error| {
            PlatformError::Call {
                call: "CreateMutex",
                source: std::io::Error::from(error),
            }
        })?;

    // Asked before anything else can touch the thread's last error.
    // SAFETY: reading the last error takes no arguments.
    let taken = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;

    let event = match created(name, Signal::Show) {
        Ok(event) => event,
        Err(error) => {
            if !taken {
                // SAFETY: the mutex was claimed by this process just now and
                // is released once, here, so the name is free again.
                let _ = unsafe { windows::Win32::System::Threading::ReleaseMutex(mutex) };
            }
            // SAFETY: the handle is owned here, unused from here, and closed
            // once.
            let _ = unsafe { CloseHandle(mutex) };
            return Err(error);
        }
    };

    if taken {
        // Somebody else holds it. This process's handle to the mutex is of
        // no use.
        // SAFETY: the handle is owned here and unused from here.
        let _ = unsafe { CloseHandle(mutex) };
        return Ok(Claimed::Running(event));
    }

    // Only the instance listens for these, so only the instance creates
    // them - and their existence says that one is running.
    let listened = created(name, Signal::Hide).and_then(|hide| {
        Ok((
            hide,
            created(name, Signal::Alarms)?,
            created(name, Signal::Events)?,
        ))
    });
    match listened {
        Ok((hide, alarms, events)) => Ok(Claimed::Ours(Instance {
            mutex: mutex.0 as isize,
            event: Arc::new(event),
            hide: Arc::new(hide),
            alarms: Arc::new(alarms),
            events: Arc::new(events),
        })),
        Err(error) => {
            // The events made so far close themselves as they are dropped.
            // SAFETY: the mutex is this process's, released once, here, so
            // the name is free again.
            let _ = unsafe { windows::Win32::System::Threading::ReleaseMutex(mutex) };
            // SAFETY: the handle is owned here, unused from here, and closed
            // once.
            let _ = unsafe { CloseHandle(mutex) };
            Err(error)
        }
    }
}

/// The event behind `signal` for the instance called `name`, created - or
/// opened, where another process made it first.
///
/// Auto-resetting: whoever waits on it is woken once per request, and the
/// event is ready for the next one without anybody resetting it.
#[cfg(windows)]
fn created(name: &str, signal: Signal) -> Result<Beacon, PlatformError> {
    use windows::Win32::System::Threading::CreateEventW;
    use windows::core::PCWSTR;

    let event_name = wide(&signal.event_name(name));
    // SAFETY: the name is a null-terminated wide string that outlives the
    // call; no security attributes means the default, which is this session.
    unsafe { CreateEventW(None, false, false, PCWSTR(event_name.as_ptr())) }
        .map(|event| Beacon {
            event: event.0 as isize,
        })
        .map_err(|error| PlatformError::Call {
            call: "CreateEvent",
            source: std::io::Error::from(error),
        })
}

/// Single instance - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn claim(name: &str) -> Result<Claimed, PlatformError> {
    let _ = name;
    Ok(Claimed::Ours(Instance {
        mutex: 0,
        event: Arc::new(Beacon { event: 0 }),
        hide: Arc::new(Beacon { event: 0 }),
        alarms: Arc::new(Beacon { event: 0 }),
        events: Arc::new(Beacon { event: 0 }),
    }))
}

/// Sends `signal` to the instance called `name` in this logon session.
///
/// `Ok(false)` when none is running there. The event is opened, never
/// created: creating it would make one appear that nobody listens to.
///
/// # Errors
///
/// [`PlatformError::Call`] when the event is there and cannot be opened, or
/// cannot be set.
#[cfg(windows)]
pub fn signal(name: &str, signal: Signal) -> Result<bool, PlatformError> {
    use windows::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND};
    use windows::Win32::System::Threading::{EVENT_MODIFY_STATE, OpenEventW, SetEvent};
    use windows::core::PCWSTR;

    let event_name = wide(&signal.event_name(name));
    // SAFETY: the name is a null-terminated wide string that outlives the
    // call; setting the event is the only right asked for.
    let opened = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(event_name.as_ptr())) };
    let event = match opened {
        Ok(event) => event,
        Err(error) if error.code() == ERROR_FILE_NOT_FOUND.to_hresult() => return Ok(false),
        Err(error) => {
            return Err(PlatformError::Call {
                call: "OpenEvent",
                source: std::io::Error::from(error),
            });
        }
    };
    // Every signal but the close asks for the window in front.
    if signal != Signal::Hide {
        let_it_come_forward();
    }

    // SAFETY: the handle was just opened with the right to set it.
    let set = unsafe { SetEvent(event) };
    // SAFETY: the handle is owned here and is closed once, here.
    let _ = unsafe { CloseHandle(event) };
    set.map(|()| true).map_err(|error| PlatformError::Call {
        call: "SetEvent",
        source: std::io::Error::from(error),
    })
}

/// Signals - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn signal(name: &str, signal: Signal) -> Result<bool, PlatformError> {
    let _ = (name, signal);
    Ok(false)
}

#[cfg(windows)]
impl Instance {
    /// Calls `handler` whenever another instance asks for attention.
    ///
    /// On a thread of its own, which ends with the process. There is nothing
    /// to unsubscribe from: the only reason to stop listening is to stop being
    /// the instance, and that is what ending does.
    pub fn when_asked(&self, handler: impl Fn() + Send + 'static) {
        listen(
            vec![(Arc::clone(&self.event), Signal::Show)],
            "hwcockpit-instance",
            move |_| handler(),
        );
    }

    /// Calls `handler` whenever the window is asked to close
    /// ([`Signal::Hide`]).
    ///
    /// Like [`Self::when_asked`], on a thread of its own for the life of the
    /// process.
    pub fn when_asked_to_hide(&self, handler: impl Fn() + Send + 'static) {
        listen(
            vec![(Arc::clone(&self.hide), Signal::Hide)],
            "hwcockpit-instance-hide",
            move |_| handler(),
        );
    }

    /// Calls `handler` with [`Signal::Alarms`] or [`Signal::Events`] whenever a
    /// process Windows started for a press in the notification centre asks for
    /// the window opened there (ADR-0245).
    ///
    /// Like [`Self::when_asked`], on one thread of its own for both, for the
    /// life of the process.
    pub fn when_asked_to_open(&self, handler: impl Fn(Signal) + Send + 'static) {
        listen(
            vec![
                (Arc::clone(&self.alarms), Signal::Alarms),
                (Arc::clone(&self.events), Signal::Events),
            ],
            "hwcockpit-instance-open",
            handler,
        );
    }
}

/// Calls `handler` with the signal of each beacon of `beacons` as it is set,
/// on a thread called `thread`.
#[cfg(windows)]
fn listen(
    beacons: Vec<(Arc<Beacon>, Signal)>,
    thread: &str,
    handler: impl Fn(Signal) + Send + 'static,
) {
    use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{INFINITE, WaitForMultipleObjects};

    let started = std::thread::Builder::new()
        .name(thread.to_owned())
        .spawn(move || {
            let events: Vec<HANDLE> = beacons
                .iter()
                .map(|(beacon, _)| HANDLE(beacon.event as *mut core::ffi::c_void))
                .collect();
            loop {
                // SAFETY: the handles came from CreateEvent and are kept
                // alive by the `Arc`s this closure holds in `beacons`; at
                // most two, far below MAXIMUM_WAIT_OBJECTS.
                let woken = unsafe { WaitForMultipleObjects(&events, false, INFINITE) };
                let set = usize::try_from(woken.0.wrapping_sub(WAIT_OBJECT_0.0))
                    .ok()
                    .and_then(|index| beacons.get(index));
                let Some((_, signal)) = set else {
                    // An event has gone, which only happens on the way out.
                    // Nothing left to wait for.
                    return;
                };
                handler(*signal);
            }
        });

    if started.is_err() {
        // A second start will open nothing and the person will click again.
        // Worth knowing, not worth failing over.
        tracing_missing_thread();
    }
}

/// Single instance - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
impl Instance {
    /// Listening for other instances is a Windows matter.
    pub fn when_asked(&self, handler: impl Fn() + Send + 'static) {
        let _ = handler;
    }

    /// Listening for other programs is a Windows matter.
    pub fn when_asked_to_hide(&self, handler: impl Fn() + Send + 'static) {
        let _ = handler;
    }

    /// Listening for a press in the notification centre is a Windows matter.
    pub fn when_asked_to_open(&self, handler: impl Fn(Signal) + Send + 'static) {
        let _ = handler;
    }
}

#[cfg(windows)]
impl Beacon {
    /// Asks the running instance to show itself, and lets it come to the
    /// front (`let_it_come_forward`).
    ///
    /// # Errors
    ///
    /// [`PlatformError::Call`] when the event cannot be set.
    pub fn ask_to_show(&self) -> Result<(), PlatformError> {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Threading::SetEvent;

        let_it_come_forward();
        // SAFETY: the handle came from CreateEvent and belongs to this value.
        unsafe { SetEvent(HANDLE(self.event as *mut core::ffi::c_void)) }.map_err(|error| {
            PlatformError::Call {
                call: "SetEvent",
                source: std::io::Error::from(error),
            }
        })
    }
}

/// Single instance - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
impl Beacon {
    /// Asking is a Windows matter.
    pub fn ask_to_show(&self) -> Result<(), PlatformError> {
        Ok(())
    }
}

#[cfg(windows)]
impl Drop for Beacon {
    fn drop(&mut self) {
        use windows::Win32::Foundation::{CloseHandle, HANDLE};

        if self.event != 0 {
            // SAFETY: the handle is this value's own and is closed once.
            let _ = unsafe { CloseHandle(HANDLE(self.event as *mut core::ffi::c_void)) };
        }
    }
}

#[cfg(windows)]
impl Drop for Instance {
    fn drop(&mut self) {
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::System::Threading::ReleaseMutex;

        if self.mutex != 0 {
            let handle = HANDLE(self.mutex as *mut core::ffi::c_void);
            // SAFETY: the mutex was claimed by this process and is released
            // once, here.
            let _ = unsafe { ReleaseMutex(handle) };
            // SAFETY: the handle is owned here and closed once, here.
            let _ = unsafe { CloseHandle(handle) };
        }
    }
}

/// Lets whichever process asks next - the running instance, woken by the
/// event this process is about to set - bring its window to the front.
///
/// Windows hands the foreground only to a process that may take it, and the
/// instance, woken in the background, may not: its window would come up
/// behind the one in front and only flash its button in the task bar. The
/// process that was just started by the person - the second start, the
/// command line run from a terminal, a press in the notification centre - is
/// one that may, and `AllowSetForegroundWindow` passes that on
/// (Microsoft, `AllowSetForegroundWindow` and the remarks of
/// `SetForegroundWindow`). `ASFW_ANY` because the instance's process id is
/// not known here: the slot is a mutex and an event, not a process.
///
/// Refused where this process may not grant it itself - started by nobody
/// in front -, and then the instance is fetched as before, its button
/// flashing: the log says so at `debug`.
#[cfg(windows)]
fn let_it_come_forward() {
    use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

    // SAFETY: takes a process id by value - `ASFW_ANY`, every process - and
    // reads or writes no memory of this process; it only changes whether
    // Windows lets the next caller of `SetForegroundWindow` through.
    if let Err(error) = unsafe { AllowSetForegroundWindow(ASFW_ANY) } {
        tracing::debug!(%error, "the running instance could not be let to the front");
    }
}

/// Says that a listening thread could not be started.
///
/// Its own function so the message is in one place; the caller is a `Drop`-free
/// path where a `tracing` import would otherwise look out of place.
#[cfg(windows)]
fn tracing_missing_thread() {
    tracing::error!(
        "no thread to listen for a second start, the command line or a press in the notification centre - asking for the window will do nothing"
    );
}

/// A null-terminated wide string.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
#[cfg(windows)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    fn unique_name(what: &str) -> String {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        format!(
            "hwcockpit-test-{what}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        )
    }

    #[test]
    fn the_first_claim_wins_and_the_second_is_told_who_has_it() {
        let name = unique_name("claim");

        let first = claim(&name).expect("claim");
        assert!(
            matches!(first, Claimed::Ours(_)),
            "the first one is claimed by this process"
        );

        let second = claim(&name).expect("claim again");
        assert!(
            matches!(second, Claimed::Running(_)),
            "the second one must find it taken"
        );
    }

    #[test]
    fn letting_go_frees_the_name() {
        // A program that ended, restarted, and must not lock itself out.
        let name = unique_name("released");

        let first = claim(&name).expect("claim");
        drop(first);

        let again = claim(&name).expect("claim again");
        assert!(matches!(again, Claimed::Ours(_)), "the name should be free");
    }

    #[test]
    fn a_second_start_fetches_the_first() {
        // The whole point of it: the person clicked the icon and wants the
        // window they already have.
        let name = unique_name("fetch");
        let (sender, asked) = std::sync::mpsc::channel();

        let Claimed::Ours(instance) = claim(&name).expect("claim") else {
            panic!("the first claim should go to this process");
        };
        instance.when_asked(move || {
            let _ = sender.send(());
        });

        let Claimed::Running(beacon) = claim(&name).expect("claim again") else {
            panic!("the second claim should find it taken");
        };
        beacon.ask_to_show().expect("ask");

        asked
            .recv_timeout(Duration::from_secs(5))
            .expect("the running instance should have been told");
    }

    #[test]
    fn being_asked_twice_arrives_twice() {
        // The event resets itself, or the second click would do nothing.
        let name = unique_name("twice");
        let (sender, asked) = std::sync::mpsc::channel();

        let Claimed::Ours(instance) = claim(&name).expect("claim") else {
            panic!("claimed by this process");
        };
        instance.when_asked(move || {
            let _ = sender.send(());
        });

        let Claimed::Running(beacon) = claim(&name).expect("again") else {
            panic!("taken");
        };
        beacon.ask_to_show().expect("first");
        asked.recv_timeout(Duration::from_secs(5)).expect("first");

        beacon.ask_to_show().expect("second");
        asked.recv_timeout(Duration::from_secs(5)).expect("second");
    }

    #[test]
    fn a_signal_reaches_the_instance_by_name() {
        // `hwcockpit window show` and `hide`: no second instance, only the
        // name, and each signal to its own handler.
        let name = unique_name("signal");
        let (sender, asked) = std::sync::mpsc::channel();

        let Claimed::Ours(instance) = claim(&name).expect("claim") else {
            panic!("claimed by this process");
        };
        let shown = sender.clone();
        instance.when_asked(move || {
            let _ = shown.send(Signal::Show);
        });
        instance.when_asked_to_hide(move || {
            let _ = sender.send(Signal::Hide);
        });

        assert!(signal(&name, Signal::Hide).expect("hide"), "it is running");
        assert_eq!(
            asked.recv_timeout(Duration::from_secs(5)).expect("hide"),
            Signal::Hide
        );
        assert!(signal(&name, Signal::Show).expect("show"), "it is running");
        assert_eq!(
            asked.recv_timeout(Duration::from_secs(5)).expect("show"),
            Signal::Show
        );
    }

    #[test]
    fn a_signal_to_nobody_says_so() {
        // Nothing running: the command line has to tell, not wait.
        let name = unique_name("nobody");

        assert!(!signal(&name, Signal::Show).expect("show"));
        assert!(!signal(&name, Signal::Hide).expect("hide"));
        assert!(!signal(&name, Signal::Alarms).expect("alarms"));
        assert!(!signal(&name, Signal::Events).expect("events"));
    }

    #[test]
    fn a_press_in_the_notification_centre_reaches_the_instance_by_where_it_leads() {
        // The process Windows started for a press (ADR-0245) finds the slot
        // taken and tells the instance where the press leads, each on its own
        // event, each to the one handler, as often as it is pressed; the show
        // and hide handlers hear nothing of it.
        let name = unique_name("press");
        let (sender, asked) = std::sync::mpsc::channel();

        let Claimed::Ours(instance) = claim(&name).expect("claim") else {
            panic!("claimed by this process");
        };
        let shown = sender.clone();
        instance.when_asked(move || {
            let _ = shown.send(Signal::Show);
        });
        let hidden = sender.clone();
        instance.when_asked_to_hide(move || {
            let _ = hidden.send(Signal::Hide);
        });
        instance.when_asked_to_open(move |signal| {
            let _ = sender.send(signal);
        });

        let Claimed::Running(_started) = claim(&name).expect("again") else {
            panic!("taken");
        };
        for wanted in [Signal::Alarms, Signal::Events, Signal::Alarms] {
            assert!(signal(&name, wanted).expect("signal"), "it is running");
            assert_eq!(
                asked.recv_timeout(Duration::from_secs(5)).expect("told"),
                wanted
            );
        }
        assert!(
            asked.recv_timeout(Duration::from_millis(200)).is_err(),
            "nothing else was told"
        );
    }

    #[test]
    fn a_second_start_does_not_listen_for_a_press() {
        // Only the instance makes the two events, so a process that only
        // just started again is not told of a press in its place.
        let name = unique_name("press-second");
        let Claimed::Ours(first) = claim(&name).expect("claim") else {
            panic!("claimed by this process");
        };
        let Claimed::Running(second) = claim(&name).expect("again") else {
            panic!("taken");
        };
        drop(first);

        assert!(!signal(&name, Signal::Alarms).expect("alarms"));
        assert!(!signal(&name, Signal::Events).expect("events"));
        drop(second);
    }

    #[test]
    fn hiding_does_not_find_a_second_start() {
        // A second start holds the show event for a moment, never the hide
        // one - so a program that only just started again is not mistaken
        // for the instance.
        let name = unique_name("second");
        let Claimed::Ours(first) = claim(&name).expect("claim") else {
            panic!("claimed by this process");
        };
        let Claimed::Running(second) = claim(&name).expect("again") else {
            panic!("taken");
        };
        drop(first);

        assert!(!signal(&name, Signal::Hide).expect("hide"));
        drop(second);
    }
}
