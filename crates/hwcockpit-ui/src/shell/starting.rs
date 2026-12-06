// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Starting the service from the window: where a press of "Dienst starten"
//! stands, and what came of it.
//!
//! One press is one run of the command line, elevated, and one prompt of
//! Windows; the button rests while it runs. The run itself is the event
//! loop's (`app.rs`, through `service::Control`), on a thread of its own:
//! the press asks for it here ([`Starting::press`]), the loop takes the wish
//! ([`Starting::take_wanted`]) and hands back the answer
//! ([`Starting::answered`]).
//!
//! **The connection, not the answer, ends the wait.** The command line
//! answers once Windows reports the service as running, and the window
//! learns of the connection by the bridge's own retry - up to two seconds
//! later (`RETRY_AFTER` in `bridge.rs`). Handing the button back in that gap
//! would offer a second start of a service that has just started; so it
//! waits, until the connection is back or until [`SETTLE`] has gone by
//! without one - then it says so ([`Outcome::Silent`]).
//!
//! **What came of it is said for the outage it happened in**, and not once
//! the window is connected again or in a later outage ([`Starting::said`]).
//!
//! **Two buttons share it**: the connection panel's and the service's page's
//! (ADR-0129), and one press of either is one run - both wait together. What
//! came of it is said only where the person pressed ([`Place`]): the panel
//! stands right over the page while the service is gone, and the same
//! sentence twice would be read out twice.

use std::time::{Duration, Instant};

use crate::bridge::FailureCode;

/// How long the button goes on waiting after the service was started:
/// three of the bridge's tries of two seconds (`SETTLE_MS`).
pub(crate) const SETTLE: Duration = Duration::from_secs(6);

/// How often the connection is looked at during that wait (`LOOK_MS`).
pub(crate) const LOOK: Duration = Duration::from_millis(250);

/// Where a press stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Phase {
    /// Nothing under way.
    #[default]
    Idle,
    /// The command running: most of that time Windows asking, then the
    /// service starting, up to thirty seconds.
    Asking,
    /// The service reported as running, the window not connected yet.
    Connecting,
}

/// Where a button that starts the service stands (`Place`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// The connection panel over every page.
    Panel,
    /// The band of the service's page.
    Page,
}

/// What came of a press, where it did not end with the service back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Refused, with the errand's code: `declined`, `elevated_failed`, …
    Refused(FailureCode),
    /// The command line reported the service as running, and the window had
    /// no connection [`SETTLE`] later.
    Silent,
}

/// Where a press of the button stands, and what came of the last one.
#[derive(Debug, Clone, Default)]
pub(crate) struct Starting {
    phase: Phase,
    /// Since when the button has been waiting for the connection.
    connecting_since: Option<Instant>,
    /// The outage the press under way was made in, by its `lost_at`, and
    /// where it was made.
    outage: Option<u64>,
    from: Option<Place>,
    /// What came of the last press, the outage it was made in and where.
    outcome: Option<(Outcome, Option<u64>, Place)>,
    /// A press waits for the event loop to run it.
    wanted: bool,
    /// Counts the presses that have run their course, whatever came of
    /// them, for whoever has to look again once one has - the service's
    /// page asks Windows for its facts then (`settled`).
    settled: u64,
}

impl Starting {
    /// Where a press stands.
    pub(crate) fn phase(&self) -> Phase {
        self.phase
    }

    /// Whether a press is being carried out.
    pub(crate) fn busy(&self) -> bool {
        self.phase != Phase::Idle
    }

    /// How many presses have run their course.
    pub(crate) fn settled(&self) -> u64 {
        self.settled
    }

    /// The button at `from` was pressed in the outage that began at
    /// `lost_at`. One at a time, across both places: a second press while
    /// Windows is asking would put a second prompt behind the first. Says
    /// whether this one counts.
    pub(crate) fn press(&mut self, lost_at: Option<u64>, from: Place) -> bool {
        if self.busy() {
            return false;
        }
        self.phase = Phase::Asking;
        self.outage = lost_at;
        self.from = Some(from);
        self.outcome = None;
        self.wanted = true;
        true
    }

    /// Whether a press waits to be run; asked once, by the event loop.
    pub(crate) fn take_wanted(&mut self) -> bool {
        std::mem::take(&mut self.wanted)
    }

    /// What the command answered; `connected` is whether the window is
    /// connected by then.
    pub(crate) fn answered(
        &mut self,
        answer: Result<(), FailureCode>,
        connected: bool,
        now: Instant,
    ) {
        if self.phase != Phase::Asking {
            return;
        }
        match answer {
            Err(code) => self.end(Some(Outcome::Refused(code))),
            // Connected before the command line had finished: nothing to
            // wait for, and nothing to say.
            Ok(()) if connected => self.end(None),
            Ok(()) => {
                self.phase = Phase::Connecting;
                self.connecting_since = Some(now);
            }
        }
    }

    /// Looks at the connection during the wait: back, and the wait is over;
    /// not back after [`SETTLE`], and it says so.
    pub(crate) fn follow(&mut self, connected: bool, now: Instant) {
        if self.phase != Phase::Connecting {
            return;
        }
        if connected {
            self.end(None);
        } else if self
            .connecting_since
            .is_some_and(|since| now.saturating_duration_since(since) >= SETTLE)
        {
            self.end(Some(Outcome::Silent));
        }
    }

    /// Whether the connection is to be looked at again in [`LOOK`].
    pub(crate) fn waiting(&self) -> bool {
        self.phase == Phase::Connecting
    }

    /// What came of the last press, for the place it was made at and for as
    /// long as it is true: nothing for the other place, once the window is
    /// connected, or in a later outage.
    pub(crate) fn said(&self, connected: bool, lost_at: Option<u64>, at: Place) -> Option<Outcome> {
        let (outcome, outage, from) = self.outcome?;
        (!connected && outage == lost_at && from == at).then_some(outcome)
    }

    fn end(&mut self, outcome: Option<Outcome>) {
        let from = self.from.unwrap_or(Place::Panel);
        self.outcome = outcome.map(|outcome| (outcome, self.outage, from));
        self.phase = Phase::Idle;
        self.connecting_since = None;
        self.settled += 1;
    }

    /// The state after a press that ended so - for the pictures, which draw
    /// what a click came to without running one.
    #[cfg(test)]
    #[cfg(feature = "mock")]
    pub(crate) fn ended(outcome: Outcome, lost_at: Option<u64>, from: Place) -> Self {
        Self {
            outcome: Some((outcome, lost_at, from)),
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOST: Option<u64> = Some(1_791_788_764_000);

    #[test]
    fn a_refusal_is_said_for_the_outage_it_came_in() {
        let mut starting = Starting::default();
        assert!(starting.press(LOST, Place::Panel));
        assert_eq!(starting.phase(), Phase::Asking);
        assert!(starting.take_wanted());
        assert!(!starting.take_wanted());
        // A second press while Windows asks is no second prompt.
        assert!(!starting.press(LOST, Place::Panel));
        starting.answered(Err(FailureCode::Declined), false, Instant::now());
        assert_eq!(starting.phase(), Phase::Idle);
        assert_eq!(
            starting.said(false, LOST, Place::Panel),
            Some(Outcome::Refused(FailureCode::Declined))
        );
        // Not once connected, and not in the next outage.
        assert_eq!(starting.said(true, None, Place::Panel), None);
        assert_eq!(starting.said(false, Some(1), Place::Panel), None);
        // Only where it was pressed: the panel stands over the page.
        assert_eq!(starting.said(false, LOST, Place::Page), None);
        assert_eq!(starting.settled(), 1);
        // A new press takes the old sentence away - from the other place too.
        assert!(starting.press(LOST, Place::Page));
        assert_eq!(starting.said(false, LOST, Place::Panel), None);
        starting.answered(Err(FailureCode::ElevatedFailed), false, Instant::now());
        assert_eq!(
            starting.said(false, LOST, Place::Page),
            Some(Outcome::Refused(FailureCode::ElevatedFailed))
        );
        assert_eq!(starting.said(false, LOST, Place::Panel), None);
        assert_eq!(starting.settled(), 2);
    }

    #[test]
    fn a_start_waits_for_the_connection_and_then_says_nothing() {
        let mut starting = Starting::default();
        let now = Instant::now();
        starting.press(LOST, Place::Panel);
        starting.answered(Ok(()), false, now);
        assert_eq!(starting.phase(), Phase::Connecting);
        assert!(starting.waiting());
        starting.follow(false, now + Duration::from_secs(1));
        assert_eq!(starting.phase(), Phase::Connecting);
        starting.follow(true, now + Duration::from_secs(2));
        assert_eq!(starting.phase(), Phase::Idle);
        assert_eq!(starting.said(false, LOST, Place::Panel), None);
    }

    #[test]
    fn a_service_that_never_answers_is_said_after_the_wait() {
        let mut starting = Starting::default();
        let now = Instant::now();
        starting.press(LOST, Place::Panel);
        starting.answered(Ok(()), false, now);
        starting.follow(false, now + Duration::from_millis(5999));
        assert_eq!(starting.phase(), Phase::Connecting);
        starting.follow(false, now + SETTLE);
        assert_eq!(starting.phase(), Phase::Idle);
        assert_eq!(
            starting.said(false, LOST, Place::Panel),
            Some(Outcome::Silent)
        );
    }

    /// "Hands on the refusal's code %s, for each
    /// place to word": the codes the command line answers with beside the
    /// two above, each said where the press was made; a code this build
    /// does not know arrives as `unknown`, the command line's answer being
    /// read into the codes the window knows (`FailureCode`).
    #[test]
    fn the_command_line_s_code_is_handed_on_for_the_place_to_word() {
        for code in [
            FailureCode::Timeout,
            FailureCode::CliMissing,
            FailureCode::InternalError,
            FailureCode::Unknown,
        ] {
            for place in [Place::Panel, Place::Page] {
                let mut starting = Starting::default();
                starting.press(LOST, place);
                starting.answered(Err(code), false, Instant::now());
                assert_eq!(starting.phase(), Phase::Idle, "{code}");
                assert_eq!(
                    starting.said(false, LOST, place),
                    Some(Outcome::Refused(code)),
                    "{code}"
                );
            }
        }
    }

    #[test]
    fn connected_before_the_answer_nothing_is_waited_for() {
        let mut starting = Starting::default();
        starting.press(LOST, Place::Panel);
        starting.answered(Ok(()), true, Instant::now());
        assert_eq!(starting.phase(), Phase::Idle);
        assert_eq!(starting.said(false, LOST, Place::Panel), None);
    }
}
