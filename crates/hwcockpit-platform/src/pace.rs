// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Keeping the control loop's time, and asking to be scheduled for it.
//!
//! The loop used to pace itself by waiting out the rest of its cycle on a
//! condition variable, which is a sleep by another name. Windows rounds a
//! sleep up to the scheduler's tick - 15.6 ms - and a thread that asked for
//! 1 ms gets 15.4 on average. Measured on the test machine on 2026-09-29:
//!
//! ```text
//! wanted  1.0 ms   ordinary         15.4 ms mean, 16.1 worst
//!                  high resolution   1.55 ms mean, 1.81 worst
//! wanted 15.6 ms   ordinary         23.3 ms mean, 31.2 worst
//!                  high resolution  15.96 ms mean, 16.2 worst
//! ```
//!
//! Against NF-003's budget of 100 ms of jitter for a whole cycle, the ordinary
//! timer spends up to 16 % of it on the wait alone; the high-resolution one
//! stays under 1 % (`docs/02-architecture/components.md`, section 5).
//!
//! # A period, not a sleep
//!
//! The timer is periodic. A loop that re-armed a one-shot after each pass
//! would add the length of the pass to every period and drift; a periodic
//! timer ticks on its own schedule whatever the pass took. What it cannot do
//! is make a pass shorter - if a pass outlasts its period the timer is already
//! signalled, and the next wait returns at once.
//!
//! # Why a stop needs a handle
//!
//! Waiting on a timer and on "somebody asked for a stop" at the same time is
//! `WaitForMultipleObjects`, which takes handles. A condition variable is not
//! one. So [`Stopping`] carries an event beside its condvar, set by the same
//! `ask` under the same lock (`service.rs`).
//!
//! Where either the timer or that event cannot be made, this falls back on
//! the condition variable - the pacing every build before ADR-0060 had. Worse,
//! and not wrong.

use std::time::Duration;

use crate::service::Stopping;

/// How the control loop is being paced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timing {
    /// A periodic waitable timer that asked for high resolution and got it.
    HighResolution,
    /// A periodic waitable timer without it - Windows before 1803, or a
    /// system that refused the flag. Ticks on the scheduler's 15.6 ms.
    Ordinary,
    /// No timer at all: the wait is the condition variable, as before
    /// ADR-0060.
    Waiting,
}

impl Timing {
    /// The code a log line carries for it.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::HighResolution => "high_resolution",
            Self::Ordinary => "ordinary",
            Self::Waiting => "waiting",
        }
    }
}

/// The clock the control loop keeps time by.
#[derive(Debug)]
pub struct Pace {
    period: Duration,
    #[cfg(windows)]
    timer: Option<Timer>,
    timing: Timing,
}

impl Pace {
    /// A pace of that period, as good as this machine allows.
    ///
    /// Never fails: a machine that will not give a timer is paced the way it
    /// was before, and [`Pace::timing`] says which it is so that a log line
    /// and a support request can tell the two apart.
    #[must_use]
    pub fn every(period: Duration) -> Self {
        #[cfg(windows)]
        {
            match Timer::every(period) {
                Some((timer, timing)) => Self {
                    period,
                    timer: Some(timer),
                    timing,
                },
                None => Self {
                    period,
                    timer: None,
                    timing: Timing::Waiting,
                },
            }
        }
        #[cfg(not(windows))]
        {
            Self {
                period,
                timing: Timing::Waiting,
            }
        }
    }

    /// How this pace keeps time.
    #[must_use]
    pub fn timing(&self) -> Timing {
        self.timing
    }

    /// Waits for the next tick, or for a stop - whichever comes first.
    ///
    /// Returns whether it was the stop.
    pub fn tick(&self, stopping: &Stopping) -> bool {
        #[cfg(windows)]
        if let Some(timer) = &self.timer
            && let Some(stop) = stopping.handle()
        {
            match timer.wait_with(stop) {
                Woken::Tick => return false,
                Woken::Stop => return true,
                // A wait that failed returns at once, and treating it as a
                // tick made a loop that ran as fast as the processor would let
                // it whenever the handle went bad. The pass waits its
                // period the way it did before ADR-0060 instead.
                Woken::Failed => {}
            }
        }
        stopping.wait(self.period)
    }
}

/// Raises this thread's priority for the work of regulating.
///
/// The control loop (ADR-0060) - and, by a decision of its own, the one
/// thread that reads what the emergency rule watches
/// ([`rule_source_thread_comes_first`], ADR-0141) - and nothing else. One
/// step above normal and no further: a fan controller that outranked the
/// rest of the desktop would be a fan controller people notice for the wrong
/// reason, and the thing being protected is a deadline of a hundred
/// milliseconds, not a microsecond.
///
/// Returns whether it was granted. A refusal is worth a line and nothing
/// more - the loop runs either way.
#[must_use]
pub fn regulating_thread_comes_first() -> bool {
    a_step_above_normal()
}

/// Raises this thread's priority for reading the emergency rule's source
/// (ADR-0141).
///
/// The same step the control loop has, and for what was measured on
/// 2026-10-12: under a load that occupied every processor, the loop strayed
/// from its second by 66 ms at the most, while every thread that reads at
/// the ordinary priority had passes of seconds - the one that reads the
/// rule's source among them, for three calls bound to no core. A function of
/// its own beside the loop's, so that who is raised is two names in this
/// file and not a flag somebody passes.
///
/// Returns whether it was granted; the thread reads either way.
#[must_use]
pub fn rule_source_thread_comes_first() -> bool {
    a_step_above_normal()
}

/// `THREAD_PRIORITY_ABOVE_NORMAL` for the calling thread.
#[cfg(windows)]
fn a_step_above_normal() -> bool {
    use windows::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
    };

    // SAFETY: returns the pseudo handle for this thread, which needs no
    // closing; it takes nothing.
    let thread = unsafe { GetCurrentThread() };
    // SAFETY: `SetThreadPriority` only reads the handle, and nothing is
    // borrowed across the call.
    unsafe { SetThreadPriority(thread, THREAD_PRIORITY_ABOVE_NORMAL) }.is_ok()
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
fn a_step_above_normal() -> bool {
    false
}

/// What ended a wait on the timer and the stop.
#[cfg(windows)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Woken {
    /// The timer ticked.
    Tick,
    /// Somebody asked to stop.
    Stop,
    /// The wait itself failed and returned at once.
    Failed,
}

/// What `WaitForMultipleObjects` said, over the timer (index 0) and the stop
/// (index 1).
///
/// Only the two signals count. Anything else - `WAIT_FAILED`, an abandoned
/// or timed-out wait this call never asks for - is a failure, not a tick, and
/// not a stop either: a stop that is invented ends the service.
#[cfg(windows)]
fn woken_by(code: u32) -> Woken {
    match code {
        0 => Woken::Tick,
        1 => Woken::Stop,
        _ => Woken::Failed,
    }
}

/// A periodic Windows waitable timer.
#[cfg(windows)]
#[derive(Debug)]
struct Timer(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Timer {
    /// A timer ticking every `period`, high resolution where it is offered.
    ///
    /// The flag is not supported before Windows 10 1803, and a system that
    /// does not know it refuses the call rather than ignoring the flag. So
    /// this asks twice: once for what it wants, once for what there is. Which
    /// one answered is the difference between a jitter under one percent of
    /// NF-003's budget and one of sixteen.
    fn every(period: Duration) -> Option<(Self, Timing)> {
        use windows::Win32::System::Threading::{
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, SetWaitableTimer,
            TIMER_ALL_ACCESS,
        };
        use windows::core::PCWSTR;

        let (handle, timing) = {
            // SAFETY: no security attributes and no name; the handle is closed
            // in `Drop`. Both calls are the documented shape.
            let precise = unsafe {
                CreateWaitableTimerExW(
                    None,
                    PCWSTR::null(),
                    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                    TIMER_ALL_ACCESS.0,
                )
            };
            if let Ok(handle) = precise {
                (handle, Timing::HighResolution)
            } else {
                // SAFETY: as above, without the flag this system refused.
                let plain =
                    unsafe { CreateWaitableTimerExW(None, PCWSTR::null(), 0, TIMER_ALL_ACCESS.0) };
                (plain.ok()?, Timing::Ordinary)
            }
        };

        // Negative hundreds of nanoseconds is "relative to now"; the period is
        // milliseconds. A first tick one period from now, and one every period
        // after that.
        let hundred_nanos = i64::try_from(period.as_nanos() / 100).unwrap_or(i64::MAX);
        let due = -hundred_nanos;
        // At least one: a period of nought is a timer that ticks once and
        // never again, and a pace shorter than a millisecond would have made
        // every tick after the first wait for ever.
        let every = i32::try_from(period.as_millis()).unwrap_or(i32::MAX).max(1);

        // SAFETY: `due` is a valid pointer to a live `i64` for the length of
        // the call; no completion routine and no resume.
        let armed = unsafe { SetWaitableTimer(handle, &raw const due, every, None, None, false) };
        if armed.is_err() {
            // SAFETY: the handle was just made here and is closed once.
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(handle) };
            return None;
        }
        Some((Self(handle), timing))
    }

    /// Waits for the next tick or for `stop`, and says which it was.
    fn wait_with(&self, stop: windows::Win32::Foundation::HANDLE) -> Woken {
        use windows::Win32::Foundation::WAIT_OBJECT_0;
        use windows::Win32::System::Threading::{INFINITE, WaitForMultipleObjects};

        let handles = [self.0, stop];
        // SAFETY: both handles are valid for the length of the call - the
        // timer for the life of this value, the event for the life of the
        // `Stopping` the caller holds. `false` is "wake on either".
        let woken = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
        woken_by(woken.0.wrapping_sub(WAIT_OBJECT_0.0))
    }
}

#[cfg(windows)]
impl Drop for Timer {
    fn drop(&mut self) {
        use windows::Win32::Foundation::CloseHandle;

        // SAFETY: made in `every`, closed exactly once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

// SAFETY: a waitable timer handle may be waited on from any thread, and this
// value is not mutated after creation.
#[cfg(windows)]
unsafe impl Send for Timer {}
// SAFETY: as above - waiting on a handle from several threads is what the
// system call is for, and nothing here mutates it.
#[cfg(windows)]
unsafe impl Sync for Timer {}

#[cfg(test)]
mod tests {
    use super::{Pace, Timing, regulating_thread_comes_first, rule_source_thread_comes_first};
    #[cfg(windows)]
    use super::{Woken, woken_by};
    use crate::service::Stopping;
    use std::time::{Duration, Instant};

    /// The measurement ADR-0060 asked for, as far as a test can hold it.
    ///
    /// It cannot prove the jitter figures - those were measured by hand and
    /// written down - but it can keep a later build from losing the timer
    /// without anybody noticing.
    #[test]
    #[cfg(windows)]
    fn the_machine_gives_a_high_resolution_timer() {
        let pace = Pace::every(Duration::from_millis(10));
        assert_eq!(
            pace.timing(),
            Timing::HighResolution,
            "ADR-0060 rests on this being available"
        );
    }

    #[test]
    fn a_tick_waits_about_its_period() {
        let pace = Pace::every(Duration::from_millis(50));
        let stopping = Stopping::new();

        let began = Instant::now();
        assert!(!pace.tick(&stopping), "nobody asked to stop");
        let waited = began.elapsed();

        assert!(
            waited >= Duration::from_millis(40),
            "it should have waited, waited {waited:?}"
        );
        assert!(
            waited < Duration::from_millis(500),
            "and not much longer, waited {waited:?}"
        );
    }

    #[test]
    fn a_stop_ends_the_wait_at_once() {
        // The whole reason the stop needs a handle: a loop that only looked at
        // the flag between ticks would take a full cycle to notice, and a
        // service that seems to hang is what that looks like from outside.
        let pace = Pace::every(Duration::from_secs(30));
        let stopping = Stopping::new();

        let asker = stopping.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            asker.ask();
        });

        let began = Instant::now();
        assert!(pace.tick(&stopping), "the stop is what woke it");
        assert!(
            began.elapsed() < Duration::from_secs(5),
            "waited {:?}",
            began.elapsed()
        );
    }

    #[test]
    fn a_stop_asked_for_first_is_seen_straight_away() {
        let pace = Pace::every(Duration::from_secs(30));
        let stopping = Stopping::new();
        stopping.ask();

        let began = Instant::now();
        assert!(pace.tick(&stopping));
        assert!(began.elapsed() < Duration::from_secs(1));
    }

    /// A failed wait is neither a tick nor a stop.
    #[test]
    #[cfg(windows)]
    fn only_the_two_signals_count() {
        assert_eq!(woken_by(0), Woken::Tick);
        assert_eq!(woken_by(1), Woken::Stop);
        // WAIT_FAILED, measured from WAIT_OBJECT_0 as `wait_with` does.
        assert_eq!(woken_by(0xFFFF_FFFF), Woken::Failed);
        // WAIT_ABANDONED_0 and WAIT_TIMEOUT, which an infinite wait on a
        // timer and an event should never see.
        assert_eq!(woken_by(0x80), Woken::Failed);
        assert_eq!(woken_by(0x102), Woken::Failed);
    }

    /// A pace shorter than a millisecond still ticks more than once.
    ///
    /// It used to arm the timer with a period of nought, which is a timer
    /// that ticks once: the second tick waited for ever. Run on a thread of
    /// its own, so that the failure is a failed test and not a hung run.
    #[test]
    fn a_pace_under_a_millisecond_keeps_ticking() {
        let (told, heard) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let pace = Pace::every(Duration::from_micros(500));
            let stopping = Stopping::new();
            for _ in 0..3 {
                let _ = pace.tick(&stopping);
            }
            let _ = told.send(());
        });
        assert!(
            heard.recv_timeout(Duration::from_secs(5)).is_ok(),
            "three ticks of half a millisecond took more than five seconds"
        );
    }

    #[test]
    #[cfg(windows)]
    fn the_regulating_thread_may_go_first() {
        assert!(
            regulating_thread_comes_first(),
            "an ordinary process may raise its own thread one step"
        );
    }

    /// ADR-0141: the thread that reads the emergency rule's source asks for
    /// the same step, and what it gets is that step and no other. Asked of
    /// the system afterwards, on a thread of its own so that no other test's
    /// thread is left raised.
    #[test]
    #[cfg(windows)]
    fn the_rule_source_thread_gets_the_loops_step_and_no_more() {
        use windows::Win32::System::Threading::{
            GetCurrentThread, GetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
            THREAD_PRIORITY_NORMAL,
        };

        let (before, granted, after) = std::thread::spawn(|| {
            let priority = || {
                // SAFETY: returns the pseudo handle for this thread, which
                // needs no closing; it takes nothing.
                let thread = unsafe { GetCurrentThread() };
                // SAFETY: the call only reads the handle.
                unsafe { GetThreadPriority(thread) }
            };
            let before = priority();
            let granted = rule_source_thread_comes_first();
            (before, granted, priority())
        })
        .join()
        .expect("the thread");

        assert_eq!(before, THREAD_PRIORITY_NORMAL.0);
        assert!(granted);
        assert_eq!(after, THREAD_PRIORITY_ABOVE_NORMAL.0);
    }
}
