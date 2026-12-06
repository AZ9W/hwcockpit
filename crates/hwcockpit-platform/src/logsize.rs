// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A day's log file that stops taking detail when it gets big (ADR-0030).
//!
//! The service and the interface each write one file a day and keep the last
//! seven (ADR-0017). Rotation by date alone has no upper bound: at the
//! `debug` level the service writes a line per cycle, which on a machine with
//! sixty sensors is a few hundred megabytes a day. Somebody who turns it up
//! to chase a fault and forgets it would fill a disk with it.
//!
//! So a day's file takes [`DAY_LIMIT`] of detail. After that only what
//! matters goes in - warnings, errors and the audit of every write request -
//! and one line says so. The next day starts afresh.
//!
//! Those lines have a limit of their own, [`DAY_CLOSE`] (ADR-0202): a warning
//! anybody may cause, sent a hundred times a second, would otherwise fill the
//! disk at any level. Past it nothing more goes in that day, and the line that
//! says so is the day's last.
//!
//! Counting lives here because both programs need the same rule and the same
//! tests. The service hangs its writer on `tracing` itself, next to the
//! rest of its logging; the window and the command line share theirs
//! (`userlog`).

use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// What a day's file takes before only the important lines go in.
///
/// Fifty mebibytes is hours of the loudest level and far more than a fault
/// needs, and seven days of it still fit in a diagnosis package.
pub const DAY_LIMIT: u64 = 50 * 1024 * 1024;

/// What a day's file takes at all, warnings, errors and the audit included
/// (ADR-0202): twice [`DAY_LIMIT`].
///
/// Above the limit for detail, so that a day full of detail still has as
/// much again for what matters; seven days of it are 700 MiB.
pub const DAY_CLOSE: u64 = 2 * DAY_LIMIT;

/// The line written where the limit is reached, so the gap is not a mystery.
///
/// Not in the format of the lines around it on purpose: it comes from the
/// writer rather than from a log statement, and looking different is honest
/// about that.
pub const NOTICE: &str =
    "-- this day's log file reached its limit: only warnings, errors and the audit from here --\n";

/// The line written where [`DAY_CLOSE`] is reached: the day's last.
pub const CLOSED: &str =
    "-- this day's log file reached its second limit: nothing more is written today --\n";

/// How much of a day's file is used up.
#[derive(Debug)]
pub struct Cap {
    limit: u64,
    close: u64,
    state: Mutex<State>,
}

/// The day being counted, and how far it has got.
#[derive(Debug, Default)]
struct State {
    /// Days since the epoch, which is how the file's name changes too.
    day: u64,
    written: u64,
    /// Whether the line about the limit has been written for this day.
    announced: bool,
    /// Whether the line about the second limit has: nothing more goes in.
    closed: bool,
}

impl Default for Cap {
    fn default() -> Self {
        Self::new()
    }
}

impl Cap {
    /// A cap at [`DAY_LIMIT`] and [`DAY_CLOSE`].
    pub fn new() -> Self {
        Self::with_limits(DAY_LIMIT, DAY_CLOSE)
    }

    /// A cap at limits of its own, which is what tests use.
    pub fn with_limits(limit: u64, close: u64) -> Self {
        Self {
            limit,
            close,
            state: Mutex::new(State::default()),
        }
    }

    /// Notes bytes that went into the file.
    ///
    /// Returns the line to put behind them on the write that crossed a limit,
    /// each once a day: [`NOTICE`] for the first, [`CLOSED`] for the second.
    /// Nothing on every other write. A write that crosses both says only
    /// [`CLOSED`]: it is the day's last line either way.
    pub fn wrote(&self, bytes: u64, at: SystemTime) -> Option<&'static str> {
        let mut state = self.locked(day_of(at));
        state.written = state.written.saturating_add(bytes);
        if !state.closed && state.written >= self.close {
            state.closed = true;
            state.announced = true;
            return Some(CLOSED);
        }
        if state.announced || state.written < self.limit {
            return None;
        }
        state.announced = true;
        Some(NOTICE)
    }

    /// Whether the file takes only the important lines now.
    pub fn full(&self, at: SystemTime) -> bool {
        self.locked(day_of(at)).written >= self.limit
    }

    /// Whether the file takes nothing more today (ADR-0202).
    pub fn closed(&self, at: SystemTime) -> bool {
        self.locked(day_of(at)).closed
    }

    /// The state, counting from nothing when the day has changed.
    ///
    /// A poisoned lock is taken anyway: what is behind it is a counter, and
    /// refusing to log because of a panic elsewhere would lose exactly the
    /// lines that explain the panic.
    fn locked(&self, today: u64) -> std::sync::MutexGuard<'_, State> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.day != today {
            *state = State {
                day: today,
                ..State::default()
            };
        }
        state
    }
}

/// Days since the epoch - the same step the file's name takes.
fn day_of(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() / (24 * 60 * 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn at(day: u64, hour: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(day * 24 * 60 * 60 + hour * 60 * 60)
    }

    #[test]
    fn a_file_under_the_limit_takes_everything() {
        let cap = Cap::with_limits(1000, 3000);

        assert_eq!(cap.wrote(400, at(1, 0)), None);
        assert_eq!(cap.wrote(400, at(1, 1)), None);

        assert!(!cap.full(at(1, 2)));
        assert!(!cap.closed(at(1, 2)));
    }

    #[test]
    fn the_write_that_fills_it_says_so_once() {
        let cap = Cap::with_limits(1000, 3000);
        cap.wrote(900, at(1, 0));

        assert_eq!(
            cap.wrote(200, at(1, 1)),
            Some(NOTICE),
            "the one that crossed it"
        );
        assert!(cap.full(at(1, 1)));
        assert_eq!(cap.wrote(200, at(1, 2)), None, "not again the same day");
        assert!(!cap.closed(at(1, 2)), "the important lines still go in");
    }

    /// ADR-0202: the important lines have a limit too, and the line that
    /// says it was reached is the day's last.
    #[test]
    fn the_second_limit_closes_the_day() {
        let cap = Cap::with_limits(1000, 3000);
        cap.wrote(1100, at(1, 0));

        assert_eq!(cap.wrote(2000, at(1, 1)), Some(CLOSED));
        assert!(cap.closed(at(1, 1)));
        assert_eq!(cap.wrote(500, at(1, 2)), None, "said once");

        assert!(!cap.closed(at(2, 0)), "the next day starts afresh");
    }

    #[test]
    fn a_write_past_both_limits_says_only_the_second() {
        let cap = Cap::with_limits(1000, 3000);

        assert_eq!(cap.wrote(5000, at(1, 0)), Some(CLOSED));
        assert_eq!(cap.wrote(10, at(1, 0)), None);
    }

    #[test]
    fn the_next_day_starts_afresh() {
        let cap = Cap::with_limits(1000, 3000);
        cap.wrote(2000, at(1, 23));
        assert!(cap.full(at(1, 23)));

        assert!(!cap.full(at(2, 0)), "a new file, a new count");
        assert_eq!(cap.wrote(100, at(2, 0)), None);
        assert_eq!(
            cap.wrote(2000, at(2, 1)),
            Some(NOTICE),
            "and it says so again"
        );
    }

    #[test]
    fn a_clock_before_the_epoch_counts_as_the_first_day() {
        // Nothing sensible to do with it, and nothing that should panic.
        let cap = Cap::with_limits(1000, 3000);
        assert!(!cap.full(UNIX_EPOCH - Duration::from_secs(60)));
    }
}
