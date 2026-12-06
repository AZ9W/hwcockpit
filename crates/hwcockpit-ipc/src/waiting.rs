// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How long to wait before looking again.
//!
//! Both ends of the pipe wait by looking: a connection thread in the service
//! asks whether a request has arrived, a client asks whether a notification
//! has. Neither can block on the handle without overlapped I/O, so between
//! looks they sleep.
//!
//! A fixed interval has to be short, because it is also how long a request
//! waits before anybody notices it - and short means a machine that is doing
//! nothing wakes up constantly. The client looked every 5 ms for a frame that
//! arrives once a second: two hundred wakeups to catch one message. In a
//! program whose whole purpose is to show what a machine is doing while idle,
//! that is measured by the thing it is measuring.
//!
//! So the interval grows while nothing happens and drops back the moment
//! something does. A request arriving after a quiet stretch waits at most
//! [`Backoff::LONGEST`]; everything after it is answered at the short
//! interval, because the first answer resets the wait.
//!
//! What this is not: a replacement for overlapped reads with an event, which
//! would end the polling rather
//! than pace it. That is a change to the transport, this is a change to one
//! number - and it takes most of the wakeups out in the meantime.
//!
//! And how long to wait before asking again for one of the few methods the
//! service takes no more than twice a second from a connection ([`Pace`],
//! [`PACED`]): the service counts with it, and a client keeps to it.

use std::time::{Duration, Instant};

/// A wait that lengthens while nothing arrives.
#[derive(Debug, Clone)]
pub struct Backoff {
    next: Duration,
}

impl Backoff {
    /// The first wait after something happened.
    ///
    /// Short enough to be invisible: a command that gets its answer in five
    /// milliseconds is seen within one of them.
    pub const FIRST: Duration = Duration::from_millis(1);

    /// The longest wait between two looks.
    ///
    /// Also the worst case for noticing a request out of a quiet stretch, and
    /// the reason it is not larger. Fifty milliseconds is below what a person
    /// reads as a delay on a click, and the round trip that follows costs more
    /// than this does.
    pub const LONGEST: Duration = Duration::from_millis(50);

    /// A wait that starts short.
    #[must_use]
    pub fn new() -> Self {
        Self { next: Self::FIRST }
    }

    /// How long the next look would wait.
    #[must_use]
    pub fn interval(&self) -> Duration {
        self.next
    }

    /// Nothing was there; wait longer next time.
    pub fn lengthen(&mut self) {
        self.next = (self.next * 2).min(Self::LONGEST);
    }

    /// Something happened; the next look comes quickly.
    pub fn reset(&mut self) {
        self.next = Self::FIRST;
    }

    /// Sleeps for the current interval and lengthens it.
    pub fn wait(&mut self) {
        std::thread::sleep(self.next);
        self.lengthen();
    }
}

impl Default for Backoff {
    fn default() -> Self {
        Self::new()
    }
}

/// The methods the service takes from one connection no more than
/// [`Pace::AT_MOST`] times within [`Pace::WITHIN`] (decided on 2026-11-14): one
/// more is refused with `too_often`, and the connection stays
/// (`docs/02-architecture/ipc.md`, "Limits of a connection").
///
/// Each is a lot of work for one question: an hour of up to 32 sensors, or a
/// report that reads registers and drives afresh. A client that asks for
/// more than one request may name keeps to the pace with a [`Pace`] of its
/// own.
pub const PACED: [&str; 2] = ["sensors.history", "diagnostics.report"];

/// When one connection last asked one of the [`PACED`] methods: how the
/// service counts, and how a client keeps to it.
///
/// No more than [`Self::AT_MOST`] within any [`Self::WITHIN`]. The service
/// notes the moment it takes a request; a client notes the moment the answer
/// came, which is later, and so never asks before the service would take it.
///
/// ```
/// use std::time::{Duration, Instant};
/// use hwcockpit_ipc::Pace;
///
/// let start = Instant::now();
/// let mut pace = Pace::new();
/// pace.asked(start);
/// pace.asked(start + Duration::from_millis(300));
/// assert_eq!(pace.wait(start + Duration::from_millis(400)), Duration::from_millis(600));
/// assert_eq!(pace.wait(start + Pace::WITHIN), Duration::ZERO);
/// ```
#[derive(Debug, Clone, Default)]
pub struct Pace {
    /// The last [`Self::AT_MOST`] moments, the older first.
    asked: [Option<Instant>; 2],
}

impl Pace {
    /// How many requests may come within [`Self::WITHIN`].
    pub const AT_MOST: usize = 2;

    /// The span they are counted over.
    pub const WITHIN: Duration = Duration::from_secs(1);

    /// Nothing asked yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How long from `now` until the method may be asked again: nothing
    /// where it may be asked now.
    #[must_use]
    pub fn wait(&self, now: Instant) -> Duration {
        match self.asked {
            [Some(older), Some(_)] => older
                .checked_add(Self::WITHIN)
                .map_or(Duration::ZERO, |free| free.saturating_duration_since(now)),
            _ => Duration::ZERO,
        }
    }

    /// The method was asked at `at`: taken, for the service; answered, for
    /// a client.
    pub fn asked(&mut self, at: Instant) {
        self.asked = [self.asked[1], Some(at)];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two within a second and no third; the third once the first is a
    /// second old (decided on 2026-11-14).
    #[test]
    fn a_paced_method_may_be_asked_twice_within_a_second_and_no_more() {
        let start = Instant::now();
        let mut pace = Pace::new();
        assert_eq!(pace.wait(start), Duration::ZERO);
        pace.asked(start);
        assert_eq!(pace.wait(start), Duration::ZERO, "the second");
        pace.asked(start + Duration::from_millis(100));
        assert_eq!(
            pace.wait(start + Duration::from_millis(200)),
            Duration::from_millis(800),
            "the third waits for the first to be a second old"
        );
        assert_eq!(pace.wait(start + Pace::WITHIN), Duration::ZERO);
        pace.asked(start + Pace::WITHIN);
        assert_eq!(
            pace.wait(start + Pace::WITHIN),
            Duration::from_millis(100),
            "and the fourth for the second"
        );
    }

    /// Asserted without sleeping: what is interesting is the sequence, and a
    /// test that waited it out would take a second to say so.
    #[test]
    fn the_wait_doubles_until_it_reaches_its_longest() {
        let mut backoff = Backoff::new();
        let mut seen = vec![backoff.interval()];
        for _ in 0..10 {
            backoff.lengthen();
            seen.push(backoff.interval());
        }

        assert_eq!(seen[0], Duration::from_millis(1));
        assert_eq!(seen[1], Duration::from_millis(2));
        assert_eq!(seen[2], Duration::from_millis(4));
        assert_eq!(
            *seen.last().expect("some waits"),
            Backoff::LONGEST,
            "it settles rather than growing without end"
        );
        assert!(
            seen.windows(2).all(|pair| pair[0] <= pair[1]),
            "it never gets shorter on its own: {seen:?}"
        );
    }

    /// The half that keeps it from costing latency.
    #[test]
    fn anything_arriving_puts_the_wait_back_to_the_short_one() {
        let mut backoff = Backoff::new();
        for _ in 0..20 {
            backoff.lengthen();
        }
        assert_eq!(backoff.interval(), Backoff::LONGEST);

        backoff.reset();

        assert_eq!(
            backoff.interval(),
            Backoff::FIRST,
            "a busy stretch is answered at the short interval"
        );
    }

    /// What a quarter of a second costs in wakeups, which is the point of the
    /// change: a client waiting for a frame used to look fifty times in that
    /// window and now looks ten.
    #[test]
    fn a_quiet_quarter_second_is_ten_looks_rather_than_fifty() {
        let mut backoff = Backoff::new();
        let mut waited = Duration::ZERO;
        let mut looks = 0;
        while waited < Duration::from_millis(250) {
            waited += backoff.interval();
            backoff.lengthen();
            looks += 1;
        }

        assert_eq!(looks, 10, "waited {waited:?} in {looks} looks");
    }
}
