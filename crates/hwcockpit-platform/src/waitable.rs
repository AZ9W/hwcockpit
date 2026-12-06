// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Things a thread can wait on, so that it does not have to look.
//!
//! A thread that wants to notice several things at once - a message arriving,
//! a stop being asked for, a new frame to pass on - has two ways to do it. It
//! can wake up regularly and check all of them, which is what this service did
//! once, and what costs a wakeup whether or not anything
//! happened. Or every one of those things can be a handle, and the thread can
//! hand the lot to `WaitForMultipleObjects` and sleep until one of them is
//! ready.
//!
//! The second way needs the things to *be* handles. A `Mutex` is not one and a
//! condition variable is not one; an [`Event`] is, and it is the piece that
//! turns "somebody set a flag" into something a sleeping thread hears. This
//! module holds it, and `until_any`, which does the waiting.
//!
//! The control loop has been pacing itself this way since ADR-0060: its timer
//! and the stop are both handles, and it waits on the pair rather than sleeping
//! and checking. This module is that idea taken out of `service.rs`, where it
//! was private to the stop, so the pipe and the sensor frames can use it too.

#[cfg(windows)]
use windows::Win32::Foundation::HANDLE;

#[cfg(windows)]
use crate::PlatformError;

/// An event a thread can wait on.
///
/// Manual reset: once signalled it stays signalled until [`Event::reset`], so
/// a waiter that was busy elsewhere still sees it. The alternative would lose
/// exactly the news that arrived while somebody was working.
#[cfg(windows)]
#[derive(Debug)]
pub struct Event(HANDLE);

#[cfg(windows)]
impl Event {
    /// Creates one, unsignalled.
    ///
    /// A refusal is not a failure of the service: it means whoever wanted to
    /// wait falls back on looking regularly, which is worse and not wrong.
    ///
    /// # Errors
    ///
    /// [`PlatformError::Call`] where the system refused, with the error it
    /// gave at that moment. It used to answer `None`, and a caller that wanted
    /// to say why asked the thread's last error afterwards - by which time
    /// another call may have put its own there.
    pub fn create() -> Result<Self, PlatformError> {
        use windows::Win32::System::Threading::CreateEventW;
        use windows::core::PCWSTR;

        // SAFETY: no security attributes, no name. Manual reset (`true`) and
        // unsignalled (`false`); the handle is closed in `Drop`.
        let handle = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map_err(refused)?;
        Ok(Self(handle))
    }

    /// The handle, for [`until_any`].
    ///
    /// Inside this crate only (ADR-0012): a caller outside it waits
    /// through the safe interface and never names a Windows type.
    #[must_use]
    pub(crate) fn handle(&self) -> HANDLE {
        self.0
    }

    /// Whether it is signalled right now - without waiting.
    #[must_use]
    pub fn is_set(&self) -> bool {
        until_any(&[self.0], std::time::Duration::ZERO) == Woke::Ready(0)
    }

    /// Signals it, and leaves it signalled.
    pub fn set(&self) {
        use windows::Win32::System::Threading::SetEvent;

        // SAFETY: the handle is valid for the life of this value. A refusal
        // here would mean a handle that is not an event, which cannot happen
        // to one this type made - and there is nothing useful to do about it
        // in a stop path either way.
        let _ = unsafe { SetEvent(self.0) };
    }

    /// Unsignals it, after whoever was waiting has dealt with the news.
    pub fn reset(&self) {
        use windows::Win32::System::Threading::ResetEvent;

        // SAFETY: as above.
        let _ = unsafe { ResetEvent(self.0) };
    }
}

/// The refusal [`Event::create`] answers with: the error the call came back
/// with, which the `windows` crate read from the thread as the call failed.
#[cfg(windows)]
fn refused(error: windows::core::Error) -> PlatformError {
    PlatformError::Call {
        call: "CreateEvent",
        source: std::io::Error::from(error),
    }
}

#[cfg(windows)]
impl Drop for Event {
    fn drop(&mut self) {
        use windows::Win32::Foundation::CloseHandle;

        // SAFETY: the handle was made by `create` and is closed exactly once,
        // when the last holder of this value goes.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

// SAFETY: a Windows event handle may be waited on and signalled from any
// thread - that is what it is for. The handle is never mutated after
// creation, and it is closed only when the last holder is dropped.
#[cfg(windows)]
unsafe impl Send for Event {}
// SAFETY: as above - signalling and waiting from several threads is the whole
// purpose of an event, and nothing here mutates the handle.
#[cfg(windows)]
unsafe impl Sync for Event {}

/// Which of the waited-for things happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Woke {
    /// The handle at this position in the list is ready.
    Ready(usize),
    /// Nothing was ready before the time was up.
    TimedOut,
    /// The wait itself failed, which means a handle was not waitable.
    ///
    /// Its own answer rather than an error, because the only thing a caller
    /// can sensibly do is carry on as though the time were up - and a caller
    /// that treated a failure as "ready" would spin.
    Failed,
}

/// Sleeps until one of `handles` is ready, or `within` has passed.
///
/// The position in [`Woke::Ready`] is the position in `handles`, and where
/// several are ready it is the lowest - so the order of the list is a
/// priority. Put the stop first.
///
/// # Panics
///
/// Never; a list longer than Windows accepts (64) comes back as
/// [`Woke::Failed`] rather than being truncated, because waiting on some of
/// the things a caller asked about is worse than waiting on none.
#[cfg(windows)]
#[must_use]
pub(crate) fn until_any(handles: &[HANDLE], within: std::time::Duration) -> Woke {
    use windows::Win32::Foundation::{WAIT_FAILED, WAIT_TIMEOUT};
    use windows::Win32::System::Threading::{INFINITE, WaitForMultipleObjects};

    if handles.is_empty() || handles.len() > 64 {
        return Woke::Failed;
    }

    let milliseconds = u32::try_from(within.as_millis()).unwrap_or(INFINITE);
    // SAFETY: the slice is non-empty, within the 64 the call accepts, and
    // lives for the length of the call. `false` asks for any one of them
    // rather than all.
    let woke = unsafe { WaitForMultipleObjects(handles, false, milliseconds) };

    if woke == WAIT_TIMEOUT {
        return Woke::TimedOut;
    }
    if woke == WAIT_FAILED {
        return Woke::Failed;
    }
    usize::try_from(woke.0).map_or(Woke::Failed, |at| {
        if at < handles.len() {
            Woke::Ready(at)
        } else {
            // An abandoned mutex, which nothing here waits on.
            Woke::Failed
        }
    })
}

#[cfg(test)]
#[cfg(windows)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn a_wait_ends_when_the_event_is_set() {
        let event = Event::create().expect("an event");
        let start = Instant::now();

        assert_eq!(
            until_any(&[event.handle()], Duration::from_millis(50)),
            Woke::TimedOut,
            "nothing has happened yet"
        );
        assert!(start.elapsed() >= Duration::from_millis(40), "it did wait");

        event.set();

        let start = Instant::now();
        assert_eq!(
            until_any(&[event.handle()], Duration::from_secs(5)),
            Woke::Ready(0)
        );
        assert!(
            start.elapsed() < Duration::from_millis(100),
            "a signalled event is not waited for"
        );
    }

    /// The property the whole change rests on: a thread sleeps, and something
    /// on another thread wakes it. No looking, no interval.
    #[test]
    fn a_thread_sleeps_until_another_one_wakes_it() {
        let event = std::sync::Arc::new(Event::create().expect("an event"));
        let waker = {
            let event = event.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(80));
                event.set();
            })
        };

        let start = Instant::now();
        let woke = until_any(&[event.handle()], Duration::from_secs(5));
        let waited = start.elapsed();

        assert_eq!(woke, Woke::Ready(0));
        assert!(
            (Duration::from_millis(50)..Duration::from_secs(2)).contains(&waited),
            "woke after {waited:?} - it should have slept until the other thread set it"
        );
        waker.join().expect("the waker");
    }

    /// The order of the list is a priority, which is why the stop goes first.
    #[test]
    fn the_first_ready_handle_is_the_one_reported() {
        let first = Event::create().expect("an event");
        let second = Event::create().expect("an event");
        first.set();
        second.set();

        assert_eq!(
            until_any(&[first.handle(), second.handle()], Duration::from_secs(1)),
            Woke::Ready(0)
        );
        assert_eq!(
            until_any(&[second.handle(), first.handle()], Duration::from_secs(1)),
            Woke::Ready(0),
            "the same two the other way round"
        );
    }

    #[test]
    fn resetting_makes_it_wait_again() {
        let event = Event::create().expect("an event");
        event.set();
        assert_eq!(
            until_any(&[event.handle()], Duration::from_millis(50)),
            Woke::Ready(0)
        );

        event.reset();

        assert_eq!(
            until_any(&[event.handle()], Duration::from_millis(50)),
            Woke::TimedOut,
            "a manual reset event stays signalled until somebody resets it"
        );
    }

    #[test]
    fn a_list_that_windows_would_refuse_is_not_waited_on_in_part() {
        assert_eq!(until_any(&[], Duration::from_millis(1)), Woke::Failed);
    }

    /// A refusal carries the error the call came back with, and not
    /// whatever the thread's last error says by the time somebody asks.
    #[test]
    fn a_refused_event_says_the_error_it_was_refused_with() {
        use windows::Win32::Foundation::ERROR_NOT_ENOUGH_MEMORY;

        let error = refused(windows::core::Error::from(
            ERROR_NOT_ENOUGH_MEMORY.to_hresult(),
        ));
        let PlatformError::Call { call, source } = error else {
            panic!("not a refused call: {error:?}");
        };
        assert_eq!(call, "CreateEvent");
        assert_eq!(
            source.raw_os_error(),
            Some(ERROR_NOT_ENOUGH_MEMORY.to_hresult().0)
        );
    }
}
