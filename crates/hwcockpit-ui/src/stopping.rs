// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stopping the service, on a person's say-so (decided on 2026-10-11).
//!
//! One for the window, kept by the frame's state (`State::stopping`): the
//! service's page and the command palette both start from here, and the
//! question asked before anything is stopped is drawn once, over whatever
//! page is on screen (`dialogs/service_stop.rs`).
//!
//! # Asked before, and answered in the dialog
//!
//! Stopping ends more than a button's worth - the service hands every output
//! back to the board on its way out (F-006), and the emergency rule, the
//! alarms and the readings go with it - so it is asked before it happens,
//! where "Alles ans BIOS", which one press undoes, asks nothing (ADR-0244). The question stays open while its answer is carried out: the
//! call behind "yes" is the elevated command line (`Control::stop`, an
//! errand on a thread of its own), Windows asks for an administrator, and
//! what comes of it - a declined prompt, a command line that is missing - is
//! said where the person answered.
//!
//! # What is said after it worked: nothing
//!
//! The window loses its connection when the service ends, and the connection
//! panel says so over every page. But the command line answers "stopped" for
//! a service that was not running as well, so the dialog closes once the
//! connection is gone, and says so if it is still there [`SETTLE`] later.
//!
//! # Three questions, one way of answering them (ADR-0129)
//!
//! - `stop` - as above.
//! - `restart` - a stop and a start in one elevated run (`Control::restart`);
//!   the answer comes once the service runs again, and the question waits
//!   for the window to connect, [`SETTLE`] at most.
//! - `disable` - the start type "disabled", the one setting this window's
//!   start button cannot bring the service back from. Nothing to wait for.
//!
//! Each frame the store looks at the connection while it waits
//! ([`Stopping::follow`]), at most four times a second ([`LOOK`]).

use std::time::{Duration, Instant};

use crate::bridge::FailureCode;
use crate::requests::{Answer, Errand, Reply, Requests};
use crate::service::ServiceStartType;
use crate::words::Words;

/// How long the window is given to notice that the service has gone, or has
/// come back (`SETTLE_MS`): the six seconds the connection panel gives a
/// started service to answer.
pub(crate) const SETTLE: Duration = crate::shell::starting::SETTLE;

/// How often the connection is looked at during that wait (`LOOK_MS`).
pub(crate) const LOOK: Duration = crate::shell::starting::LOOK;

/// What the window asks before it acts on the service.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Question {
    #[default]
    Stop,
    Restart,
    Disable,
}

/// Where the answer "yes" stands (`phase`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Phase {
    /// Nothing under way.
    #[default]
    Idle,
    /// The command running: most of that time Windows asking, then the
    /// service stopping or starting.
    Asking,
    /// Reported as stopped, the window still connected.
    Parting,
    /// Reported as running again after a restart, the window not connected
    /// yet.
    Returning,
}

/// What came of an answer, where it did not end with the dialog gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Refused by the command line, with its code: a declined prompt is
    /// said quietly, everything else with the mark.
    Refused(FailureCode),
    /// A stop reported and the window still connected [`SETTLE`] later.
    StillConnected,
    /// A restart reported and the window not connected [`SETTLE`] later.
    Silent,
}

impl Outcome {
    /// A declined prompt: somebody's answer and not a fault.
    pub(crate) fn quiet(&self) -> bool {
        *self == Self::Refused(FailureCode::Declined)
    }

    /// What the dialog says of it, for the question it answered.
    pub(crate) fn says(&self, question: Question, words: &dyn Words) -> String {
        match self {
            Self::Refused(code) => {
                let code = code.to_string();
                match question {
                    Question::Stop => words.service_stop_refusal(&code),
                    Question::Restart => words.service_restart_refusal(&code),
                    Question::Disable => words.start_type_refusal(&code),
                }
            }
            Self::StillConnected => words.service_stop_still_connected().to_owned(),
            Self::Silent => words.service_runs_silent().to_owned(),
        }
    }
}

/// The window's one store of the three questions.
#[derive(Debug, Clone, Default)]
pub(crate) struct Stopping {
    /// Whether a question is being asked.
    pub(crate) asking: bool,
    /// Which of the three; kept after it has closed.
    pub(crate) question: Question,
    pub(crate) phase: Phase,
    /// What came of the last answer, while the dialog still stands.
    pub(crate) outcome: Option<Outcome>,
    /// Counts the answers "yes" that have run their course, for the service's
    /// page to ask Windows again (`settled`).
    pub(crate) settled: u64,
    /// Counts the answers, so that one that comes back late changes nothing.
    run: u64,
    /// The answer came back well and is waited on: since when.
    waited: Option<Instant>,
    /// The command answered well, not yet looked at with the connection.
    told: bool,
    /// Whether the window is connected, as the frame last saw it.
    connected: bool,
}

impl Stopping {
    /// A question standing as a picture shows it, with what came of its
    /// answer where it has been answered (`pictures.rs`).
    #[cfg(test)]
    #[cfg(feature = "mock")]
    pub(crate) fn pictured(question: Question, outcome: Option<Outcome>) -> Self {
        Self {
            asking: true,
            question,
            outcome,
            ..Self::default()
        }
    }

    /// Whether an answer is being carried out; both buttons rest then.
    pub(crate) fn busy(&self) -> bool {
        self.phase != Phase::Idle || self.told
    }

    /// Asks one of the three questions. Nothing is sent. Refused where a
    /// question already stands, and for the stop where the window is not
    /// connected - the only time it offers to stop the service. No right is
    /// asked for: Windows asks for an administrator when it is answered.
    pub(crate) fn ask(&mut self, question: Question) {
        if self.asking || (question == Question::Stop && !self.connected) {
            return;
        }
        self.outcome = None;
        self.question = question;
        self.asking = true;
    }

    /// The answer no - the button, or Escape: nothing is sent. Not while an
    /// answer "yes" is being carried out.
    pub(crate) fn decline(&mut self) {
        if self.busy() {
            return;
        }
        self.asking = false;
        self.outcome = None;
    }

    /// The answer yes: the command line run elevated, as an errand. One at a
    /// time.
    pub(crate) fn confirm(&mut self, requests: &mut Requests) {
        if !self.asking || self.busy() {
            return;
        }
        self.run += 1;
        self.phase = Phase::Asking;
        self.outcome = None;
        let errand = match self.question {
            Question::Stop => Errand::Stop,
            Question::Restart => Errand::Restart,
            Question::Disable => Errand::StartType(ServiceStartType::Disabled),
        };
        requests.run(errand, Reply::Stopping(self.run));
    }

    /// Takes the command line's answer: a refusal is said, a success is
    /// looked at with the connection in the next frame.
    pub(crate) fn answered(&mut self, run: u64, answer: &Answer) {
        if run != self.run || self.phase != Phase::Asking {
            return;
        }
        match answer {
            Err(failure) => {
                self.outcome = Some(Outcome::Refused(failure.code));
                self.phase = Phase::Idle;
                self.settled += 1;
            }
            Ok(_) => self.told = true,
        }
    }

    /// Every frame: after a success, what is left to wait for - the
    /// connection to go after a stop, to come back after a restart - and
    /// what is said where it does not come. Says whether the connection is
    /// to be looked at again in [`LOOK`].
    pub(crate) fn follow(&mut self, connected: bool, now: Instant) -> bool {
        self.connected = connected;
        if self.told {
            self.told = false;
            match self.question {
                Question::Stop if connected => {
                    self.phase = Phase::Parting;
                    self.waited = Some(now);
                }
                Question::Restart if !connected => {
                    self.phase = Phase::Returning;
                    self.waited = Some(now);
                }
                _ => {
                    // Nothing to announce: the connection panel says a
                    // service that has gone, and the page says the rest.
                    self.phase = Phase::Idle;
                    self.settled += 1;
                    self.asking = false;
                    return false;
                }
            }
        }
        let wanted = match self.phase {
            Phase::Parting => false,
            Phase::Returning => true,
            Phase::Idle | Phase::Asking => return false,
        };
        let Some(since) = self.waited else {
            return false;
        };
        if connected == wanted {
            self.phase = Phase::Idle;
            self.waited = None;
            self.settled += 1;
            self.asking = false;
            return false;
        }
        if now.saturating_duration_since(since) >= SETTLE {
            self.outcome = Some(if wanted {
                Outcome::Silent
            } else {
                Outcome::StillConnected
            });
            self.phase = Phase::Idle;
            self.waited = None;
            self.settled += 1;
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    //! The store's half of the question before the service is stopped.

    use serde_json::Value;

    use super::*;
    use crate::bridge::Failure;
    use crate::words::Speech;

    fn errands(requests: &mut Requests) -> Vec<Errand> {
        requests
            .take_errands()
            .into_iter()
            .map(|(errand, _)| errand)
            .collect()
    }

    #[test]
    fn the_stop_is_asked_first_and_sends_nothing_and_not_without_a_connection() {
        let mut stopping = Stopping::default();
        let mut requests = Requests::default();
        stopping.connected = false;
        stopping.ask(Question::Stop);
        assert!(!stopping.asking);
        stopping.connected = true;
        stopping.ask(Question::Stop);
        assert!(stopping.asking);
        assert_eq!(errands(&mut requests), []);
        stopping.decline();
        assert!(!stopping.asking);
        // An answer nobody was asked for sends nothing.
        stopping.confirm(&mut requests);
        assert_eq!(errands(&mut requests), []);
        // The stop where none is named, as before there were three.
        assert_eq!(Question::default(), Question::Stop);
    }

    #[test]
    fn the_stop_is_sent_once_and_the_question_closes_once_the_service_is_gone() {
        let mut stopping = Stopping::default();
        let mut requests = Requests::default();
        stopping.connected = true;
        stopping.ask(Question::Stop);
        stopping.confirm(&mut requests);
        stopping.confirm(&mut requests);
        assert_eq!(errands(&mut requests), [Errand::Stop]);
        assert_eq!(stopping.phase, Phase::Asking);
        // Waiting, neither a no nor Escape loses it.
        stopping.decline();
        assert!(stopping.asking);
        let now = Instant::now();
        stopping.answered(1, &Ok(Value::Null));
        assert!(stopping.follow(true, now));
        assert_eq!(stopping.phase, Phase::Parting);
        assert!(stopping.asking);
        assert!(!stopping.follow(false, now + Duration::from_millis(500)));
        assert!(!stopping.asking);
        assert_eq!(stopping.outcome, None);
        assert_eq!(stopping.settled, 1);
    }

    /// "needs no right of the session: Windows asks for the administrator":
    /// the question is raised for a service the window is connected to,
    /// whatever the session may do - the store is told no rights at all.
    #[test]
    fn a_stop_needs_no_right_of_the_session() {
        let mut stopping = Stopping::default();
        let _ = stopping.follow(true, Instant::now());
        stopping.ask(Question::Stop);
        assert!(stopping.asking);
    }

    /// "still stops a service whose connection went while the question
    /// stood": it may still run and merely not answer.
    #[test]
    fn a_service_whose_connection_went_under_the_question_is_still_stopped() {
        let mut stopping = Stopping::default();
        let mut requests = Requests::default();
        let now = Instant::now();
        let _ = stopping.follow(true, now);
        stopping.ask(Question::Stop);
        let _ = stopping.follow(false, now);
        assert!(stopping.asking);
        stopping.confirm(&mut requests);
        assert_eq!(errands(&mut requests), [Errand::Stop]);
        stopping.answered(1, &Ok(Value::Null));
        assert!(!stopping.follow(false, now));
        assert!(!stopping.asking);
    }

    /// "says %s in the restart's own words and keeps the question": each
    /// refusal of a restart keeps the question open and the button free,
    /// quiet only for a declined prompt, and not in the stop's sentence. A
    /// code this build does not know arrives as `unknown` (`FailureCode`).
    #[test]
    fn a_refused_restart_is_said_in_its_own_words_and_keeps_the_question() {
        let speech = Speech::default();
        for code in [
            FailureCode::Declined,
            FailureCode::ElevatedFailed,
            FailureCode::Timeout,
            FailureCode::CliMissing,
            FailureCode::InternalError,
            FailureCode::Unknown,
        ] {
            let mut stopping = Stopping::default();
            let mut requests = Requests::default();
            stopping.ask(Question::Restart);
            stopping.confirm(&mut requests);
            stopping.answered(1, &Err(Failure::of(code)));
            assert!(stopping.asking, "{code}");
            assert!(!stopping.busy(), "{code}");
            let outcome = stopping.outcome.clone().expect("said");
            assert_eq!(outcome.quiet(), code == FailureCode::Declined, "{code}");
            let said = outcome.says(Question::Restart, &*speech);
            assert_eq!(said, speech.service_restart_refusal(&code.to_string()));
            assert_ne!(
                said,
                speech.service_stop_refusal(&code.to_string()),
                "{code}"
            );
        }
    }

    /// "says a declined prompt quietly and keeps the question" (the start
    /// type set to disabled).
    #[test]
    fn a_declined_prompt_to_disable_is_said_quietly_and_keeps_the_question() {
        let speech = Speech::default();
        let mut stopping = Stopping::default();
        let mut requests = Requests::default();
        stopping.ask(Question::Disable);
        stopping.confirm(&mut requests);
        stopping.answered(1, &Err(Failure::of(FailureCode::Declined)));
        assert!(stopping.asking);
        let outcome = stopping.outcome.clone().expect("said");
        assert!(outcome.quiet());
        assert_eq!(
            outcome.says(Question::Disable, &*speech),
            speech.start_type_refusal("declined")
        );
    }

    #[test]
    fn a_stop_after_the_connection_went_closes_at_once() {
        let mut stopping = Stopping::default();
        let mut requests = Requests::default();
        stopping.connected = true;
        stopping.ask(Question::Stop);
        stopping.confirm(&mut requests);
        stopping.answered(1, &Ok(Value::Null));
        assert!(!stopping.follow(false, Instant::now()));
        assert!(!stopping.asking);
    }

    #[test]
    fn a_declined_prompt_is_said_quietly_and_the_question_can_be_answered_again() {
        let speech = Speech::default();
        let mut stopping = Stopping::default();
        let mut requests = Requests::default();
        stopping.connected = true;
        stopping.ask(Question::Stop);
        stopping.confirm(&mut requests);
        stopping.answered(1, &Err(Failure::of(FailureCode::Declined)));
        let outcome = stopping.outcome.clone().expect("said");
        assert!(outcome.quiet());
        assert_eq!(
            outcome.says(Question::Stop, &*speech),
            speech.service_stop_refusal("declined")
        );
        assert!(stopping.asking && !stopping.busy());
        assert_eq!(stopping.settled, 1);
        stopping.confirm(&mut requests);
        assert_eq!(errands(&mut requests), [Errand::Stop, Errand::Stop]);
        // A failure goes with the answer no.
        stopping.answered(2, &Err(Failure::of(FailureCode::ElevatedFailed)));
        assert!(!stopping.outcome.as_ref().is_some_and(Outcome::quiet));
        stopping.decline();
        assert!(!stopping.asking);
        assert_eq!(stopping.outcome, None);
    }

    #[test]
    fn a_service_still_connected_six_seconds_after_its_stop_is_said() {
        let mut stopping = Stopping::default();
        let mut requests = Requests::default();
        stopping.connected = true;
        stopping.ask(Question::Stop);
        stopping.confirm(&mut requests);
        stopping.answered(1, &Ok(Value::Null));
        let now = Instant::now();
        assert!(stopping.follow(true, now));
        assert!(stopping.follow(true, now + Duration::from_secs(5)));
        assert!(!stopping.follow(true, now + SETTLE));
        assert_eq!(stopping.outcome, Some(Outcome::StillConnected));
        assert!(stopping.asking && !stopping.busy());
    }

    #[test]
    fn a_restart_is_asked_without_a_connection_and_waits_for_it_to_come_back() {
        let mut stopping = Stopping::default();
        let mut requests = Requests::default();
        stopping.connected = false;
        stopping.ask(Question::Restart);
        assert!(stopping.asking);
        assert_eq!(stopping.question, Question::Restart);
        stopping.confirm(&mut requests);
        assert_eq!(errands(&mut requests), [Errand::Restart]);
        stopping.answered(1, &Ok(Value::Null));
        let now = Instant::now();
        assert!(stopping.follow(false, now));
        assert_eq!(stopping.phase, Phase::Returning);
        assert!(!stopping.follow(true, now + Duration::from_secs(1)));
        assert!(!stopping.asking);
        // And says after six seconds that it runs and does not answer.
        stopping.connected = false;
        stopping.ask(Question::Restart);
        stopping.confirm(&mut requests);
        stopping.answered(2, &Ok(Value::Null));
        assert!(stopping.follow(false, now));
        assert!(!stopping.follow(false, now + SETTLE));
        assert_eq!(stopping.outcome, Some(Outcome::Silent));
    }

    #[test]
    fn disabling_sends_the_one_start_type_and_closes_with_nothing_to_wait_for() {
        let speech = Speech::default();
        let mut stopping = Stopping::default();
        let mut requests = Requests::default();
        stopping.connected = false;
        stopping.ask(Question::Disable);
        assert!(stopping.asking);
        stopping.confirm(&mut requests);
        assert_eq!(
            errands(&mut requests),
            [Errand::StartType(ServiceStartType::Disabled)]
        );
        stopping.answered(1, &Err(Failure::of(FailureCode::ElevatedFailed)));
        assert_eq!(
            stopping
                .outcome
                .as_ref()
                .map(|outcome| outcome.says(Question::Disable, &*speech)),
            Some(speech.start_type_refusal("elevated_failed"))
        );
        stopping.confirm(&mut requests);
        stopping.answered(2, &Ok(Value::Null));
        assert!(!stopping.follow(true, Instant::now()));
        assert!(!stopping.asking);
        assert_eq!(stopping.settled, 2);
    }

    #[test]
    fn one_question_at_a_time_and_a_late_answer_changes_nothing() {
        let mut stopping = Stopping::default();
        let mut requests = Requests::default();
        stopping.connected = true;
        stopping.ask(Question::Stop);
        stopping.connected = true;
        stopping.ask(Question::Disable);
        assert_eq!(stopping.question, Question::Stop);
        stopping.confirm(&mut requests);
        stopping.answered(7, &Err(Failure::of(FailureCode::Declined)));
        assert_eq!(stopping.outcome, None);
        assert_eq!(stopping.phase, Phase::Asking);
    }

    #[test]
    fn each_refusal_is_said_in_a_sentence_of_its_own() {
        let speech = Speech::default();
        for question in [Question::Stop, Question::Restart] {
            let said: Vec<String> = [
                FailureCode::Declined,
                FailureCode::Timeout,
                FailureCode::CliMissing,
                FailureCode::ElevatedFailed,
                FailureCode::InternalError,
            ]
            .into_iter()
            .map(|code| Outcome::Refused(code).says(question, &*speech))
            .collect();
            for (index, one) in said.iter().enumerate() {
                assert_ne!(one, "");
                assert!(!said[..index].contains(one), "{question:?}: {one}");
            }
        }
    }
}
