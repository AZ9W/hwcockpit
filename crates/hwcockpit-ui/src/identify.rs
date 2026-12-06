// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The identification the window is looking at (F-003, ADR-0016): which
//! speed sensor follows when one output is driven.
//!
//! One instance for the window, fed by the service's word rather than by
//! the button that may or may not have started it: there is at most one run
//! on the machine, whoever started it. The model keeps the service's last
//! word of it (`Model::identify`), and [`Identifications::follow`] takes in
//! every new one; the start and the cancel
//! go through the bridge's desk (`requests.rs`) and come back to
//! [`Identifications::answered`].
//!
//! Nothing is stored by an identification. What it found is said where the
//! run is shown; it becomes a pairing only when somebody measures the fan.
//! The answers are kept for a choice of tachometer ([`Identifications::answered`]),
//! which the setup offers them in; an end is queued
//! ([`Identifications::take_ended`]) and the frame hands it to the setup
//! (`setup.rs`, `follow`).

use hwcockpit_ipc::methods::{self, Nothing};
use std::collections::BTreeMap;

use hwcockpit_ipc::{
    CalibrationProgress, CalibrationState, Follower, IdentifyProgress, IdentifyState,
};

use crate::bridge::Failure;
use crate::requests::{Answer, Reply, Requests};
use crate::words::Words;

/// Where an identification stands, as far as this window can tell
/// (`IdentificationState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    Starting,
    Running,
    Done,
    Aborted,
    Lost,
    Refused,
}

/// One identification, from the press or the first word to its end
/// (`Identification`).
#[derive(Debug, Clone)]
pub(crate) struct Identification {
    pub(crate) control: String,
    /// Started from this window.
    pub(crate) mine: bool,
    pub(crate) state: State,
    /// The duty the output is held at in the latest cycle.
    pub(crate) duty: Option<f64>,
    /// Once done: every speed sensor that followed, the clearest first.
    pub(crate) followers: Vec<Follower>,
    pub(crate) problem: Option<String>,
    pub(crate) refusal: Option<Failure>,
}

impl Identification {
    fn under_way(&self) -> bool {
        matches!(self.state, State::Starting | State::Running)
    }

    /// A run this window hears about without having started it.
    fn overheard(control: &str) -> Self {
        Self {
            control: control.to_owned(),
            mine: false,
            state: State::Running,
            duty: None,
            followers: Vec::new(),
            problem: None,
            refusal: None,
        }
    }
}

/// What a run has to say, in the window's words (`describe`); `name` says
/// which sensor an identifier is.
pub(crate) fn describe(
    run: &Identification,
    name: &dyn Fn(&str) -> String,
    words: &dyn Words,
) -> String {
    match run.state {
        State::Starting | State::Running => words.identifying_at(run.duty),
        State::Done => match run.followers.as_slice() {
            [] => words.identified_none().to_owned(),
            [one] => words.identified_one(
                &name(&one.sensor),
                f64::from(one.rpm_high),
                f64::from(one.rpm_low),
            ),
            several => words.identified_several(
                &several
                    .iter()
                    .map(|follower| name(&follower.sensor))
                    .collect::<Vec<_>>(),
            ),
        },
        State::Refused => run.refusal.as_ref().map_or_else(
            || words.identify_problem(None),
            |failure| words.identify_refusal(&failure.code.to_string(), failure.data.as_ref()),
        ),
        // The window losing the service is said as what it is.
        State::Lost => words.identify_problem(Some("disconnected")),
        State::Aborted => words.identify_problem(run.problem.as_deref()),
    }
}

/// The clearest sensor a run found, if it came to that answer
/// (`clearest`): the service orders the followers, the first is the least
/// in doubt.
pub(crate) fn clearest(run: Option<&Identification>) -> Option<&Follower> {
    run.filter(|run| run.state == State::Done)
        .and_then(|run| run.followers.first())
}

/// The window's identifications (`Identifications`).
#[derive(Debug, Default)]
pub(crate) struct Identifications {
    /// The run in view: under way, or over and not replaced.
    pub(crate) run: Option<Identification>,
    /// How the latest identification of each output ended, whoever started
    /// it, until the fan is measured.
    pub(crate) last: BTreeMap<String, Identification>,
    /// The latest identification of each output that came to an answer -
    /// done, whatever it found -, until the fan is measured (`answered`):
    /// what a choice of tachometer is offered from.
    pub(crate) answered: BTreeMap<String, Identification>,
    /// The runs that ended and nobody has heard of yet.
    ended: Vec<Identification>,
    /// Why the last attempt to cancel did not get through.
    pub(crate) cancel_failure: Option<Failure>,
    /// The service's last word taken in, so that each is taken once.
    seen: Option<IdentifyProgress>,
    /// The calibration's last word taken in.
    measured: Option<CalibrationProgress>,
    /// A start not answered yet; a cancel waits for it.
    pending: bool,
    /// A cancel asked while the start was not answered yet.
    cancel_after: bool,
}

impl Identifications {
    /// Whether any identification is under way on this machine, as far as
    /// is known (`busy`).
    pub(crate) fn busy(&self) -> bool {
        self.run.as_ref().is_some_and(Identification::under_way)
    }

    /// Whether an identification of some other output stands in the way
    /// (`busy_elsewhere`).
    pub(crate) fn busy_elsewhere(&self, control: &str) -> bool {
        self.busy() && self.run.as_ref().is_some_and(|run| run.control != control)
    }

    /// Takes in what the model has heard since the last frame: the
    /// service's word of a run, a calibration that ended, and a connection
    /// that went.
    pub(crate) fn follow(
        &mut self,
        progress: Option<&IdentifyProgress>,
        calibration: Option<&CalibrationProgress>,
        connected: bool,
    ) {
        if let Some(progress) = progress
            && self.seen.as_ref() != Some(progress)
        {
            self.seen = Some(progress.clone());
            self.progress(progress);
        }
        if let Some(calibration) = calibration
            && self.measured.as_ref() != Some(calibration)
        {
            self.measured = Some(calibration.clone());
            // A fan measured with success is paired; what an identification
            // of it said is settled.
            if calibration.state == CalibrationState::Done {
                self.last.remove(&calibration.control);
                self.answered.remove(&calibration.control);
            }
        }
        if !connected && let Some(run) = self.run.clone().filter(Identification::under_way) {
            self.end(Identification {
                state: State::Lost,
                ..run
            });
        }
    }

    /// Asks the service which speed sensor one output drives (`begin`); not
    /// while the bench is held. Shown as starting before the answer.
    pub(crate) fn begin(&mut self, control: &str, bench_busy: bool, requests: &mut Requests) {
        if bench_busy || self.busy() {
            return;
        }
        self.cancel_failure = None;
        self.run = Some(Identification {
            state: State::Starting,
            mine: true,
            ..Identification::overheard(control)
        });
        self.pending = true;
        requests.ask::<methods::IdentifyStartRun>(
            &hwcockpit_ipc::IdentifyStart {
                control: control.to_owned(),
            },
            Reply::IdentifyStarted,
        );
    }

    /// Stops the identification under way, whoever started it (`cancel`):
    /// after an unanswered start has been answered.
    pub(crate) fn cancel(&mut self, requests: &mut Requests) {
        self.cancel_failure = None;
        if self.pending {
            self.cancel_after = true;
            return;
        }
        if self.busy() {
            requests.ask::<methods::IdentifyCancel>(&Nothing {}, Reply::IdentifyCancelled);
        }
    }

    /// The service's answer to a start or a cancel.
    pub(crate) fn answered(&mut self, reply: Reply, answer: &Answer, requests: &mut Requests) {
        match reply {
            Reply::IdentifyStarted => {
                self.pending = false;
                if let Err(failure) = answer
                    && let Some(run) = self.run.clone().filter(|run| run.mine)
                {
                    if run.state == State::Starting {
                        self.end(Identification {
                            state: State::Refused,
                            refusal: Some(failure.clone()),
                            ..run
                        });
                    } else if run.state == State::Running {
                        // The run under way is somebody else's.
                        self.run = Some(Identification { mine: false, ..run });
                    }
                }
                if std::mem::take(&mut self.cancel_after) && self.busy() {
                    requests.ask::<methods::IdentifyCancel>(&Nothing {}, Reply::IdentifyCancelled);
                }
            }
            Reply::IdentifyCancelled => match answer {
                Ok(_) => {
                    // A request the service's loop had not picked up yet is
                    // dropped without a word.
                    if let Some(run) = self.run.clone().filter(|run| run.state == State::Starting) {
                        self.end(Identification {
                            state: State::Aborted,
                            problem: Some("cancelled".to_owned()),
                            ..run
                        });
                    }
                }
                Err(failure) => self.cancel_failure = Some(failure.clone()),
            },
            _ => {}
        }
    }

    fn progress(&mut self, progress: &IdentifyProgress) {
        let current = self.run.clone();
        // A final word that names no output is about the run under way.
        if progress.control.is_empty() {
            if let Some(current) = current.filter(Identification::under_way)
                && progress.state != IdentifyState::Running
            {
                self.ended(current, progress);
            }
            return;
        }
        // This window's own request is on its way: news of another fan is
        // the end of a run that is over, or one about to be refused.
        if current
            .as_ref()
            .is_some_and(|run| run.state == State::Starting && run.control != progress.control)
        {
            return;
        }
        let run = current
            .filter(|run| run.control == progress.control && run.under_way())
            .unwrap_or_else(|| Identification::overheard(&progress.control));
        if progress.state == IdentifyState::Running {
            self.run = Some(Identification {
                state: State::Running,
                duty: progress.duty.map(f64::from).or(run.duty),
                ..run
            });
        } else {
            self.ended(run, progress);
        }
    }

    fn ended(&mut self, run: Identification, progress: &IdentifyProgress) {
        let ended = if progress.state == IdentifyState::Done {
            Identification {
                state: State::Done,
                followers: progress.followers.clone().unwrap_or_default(),
                ..run
            }
        } else {
            Identification {
                state: State::Aborted,
                problem: progress.problem.clone(),
                ..run
            }
        };
        self.end(ended);
    }

    /// Writes an end down - in view, per output, as an answer if it is one -
    /// and queues it for whoever listens.
    fn end(&mut self, ended: Identification) {
        self.last.insert(ended.control.clone(), ended.clone());
        if ended.state == State::Done {
            self.answered.insert(ended.control.clone(), ended.clone());
        }
        self.ended.push(ended.clone());
        self.run = Some(ended);
    }

    /// The ends heard since the last time this was asked.
    pub(crate) fn take_ended(&mut self) -> Vec<Identification> {
        std::mem::take(&mut self.ended)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::FailureCode;
    use crate::words::Speech;
    use crate::words::locale::Locale;
    use serde_json::json;

    fn progress(value: serde_json::Value) -> IdentifyProgress {
        serde_json::from_value(value).expect("progress")
    }

    #[test]
    fn a_run_started_here_is_followed_to_its_answer() {
        let mut runs = Identifications::default();
        let mut requests = Requests::default();
        runs.begin("lpc/nct6779d/control/0", false, &mut requests);
        assert!(runs.busy());
        assert_eq!(requests.take()[0].method, "identify.start");
        runs.answered(Reply::IdentifyStarted, &Ok(json!({})), &mut requests);
        runs.follow(
            Some(&progress(
                json!({ "control": "lpc/nct6779d/control/0", "state": "running", "duty": 100.0 }),
            )),
            None,
            true,
        );
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let name = |id: &str| id.to_owned();
        let run = runs.run.clone().expect("a run");
        assert_eq!(describe(&run, &name, &*speech), "Erkennt – läuft auf 100 %");
        runs.follow(
            Some(&progress(json!({
                "control": "lpc/nct6779d/control/0", "state": "done",
                "followers": [{ "sensor": "lpc/nct6779d/fan/0", "rpm_high": 1600.0, "rpm_low": 1100.0 }]
            }))),
            None,
            true,
        );
        assert!(!runs.busy());
        let done = &runs.last["lpc/nct6779d/control/0"];
        assert_eq!(
            describe(done, &name, &*speech),
            "Erkannt: lpc/nct6779d/fan/0 (1600 → 1100 rpm). Ist jetzt ausgewählt."
        );
        // A calibration of the fan that succeeds settles it.
        let measured: CalibrationProgress =
            serde_json::from_value(json!({ "control": "lpc/nct6779d/control/0", "state": "done" }))
                .expect("progress");
        runs.follow(None, Some(&measured), true);
        assert!(runs.last.is_empty());
    }

    #[test]
    fn a_refused_start_lost_connection_and_a_cancel_are_ends() {
        let mut runs = Identifications::default();
        let mut requests = Requests::default();
        runs.begin("x", false, &mut requests);
        runs.answered(
            Reply::IdentifyStarted,
            &Err(Failure::of(FailureCode::Busy)),
            &mut requests,
        );
        assert_eq!(runs.run.as_ref().map(|run| run.state), Some(State::Refused));
        // Another fan's run, overheard; the connection goes.
        runs.follow(
            Some(&progress(json!({ "control": "y", "state": "running" }))),
            None,
            true,
        );
        assert!(runs.busy_elsewhere("x") && !runs.busy_elsewhere("y"));
        runs.follow(None, None, false);
        assert_eq!(runs.run.as_ref().map(|run| run.state), Some(State::Lost));
        // A cancel waits for its start.
        let _ = requests.take();
        runs.begin("x", false, &mut requests);
        runs.cancel(&mut requests);
        assert_eq!(requests.take().len(), 1);
        runs.answered(Reply::IdentifyStarted, &Ok(json!({})), &mut requests);
        assert_eq!(requests.take()[0].method, "identify.cancel");
        runs.answered(
            Reply::IdentifyCancelled,
            &Ok(json!({ "cancelled": true })),
            &mut requests,
        );
        assert_eq!(runs.run.as_ref().map(|run| run.state), Some(State::Aborted));
        assert!(runs.bench_free_of_cancel_failure());
    }

    impl Identifications {
        fn bench_free_of_cancel_failure(&self) -> bool {
            self.cancel_failure.is_none()
        }
    }
}

#[cfg(test)]
mod cases {
    //! What an identification leaves behind, and what a run has to say. The
    //! calibration that settles the question comes as the model hands it on
    //! (`follow`), whichever window started it.

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;
    use serde_json::json;

    fn progress(value: serde_json::Value) -> IdentifyProgress {
        serde_json::from_value(value).expect("progress")
    }

    /// One cycle of a run, as the service sends it (`cycle`).
    fn cycle(control: &str, duty: f64) -> IdentifyProgress {
        progress(json!({ "control": control, "state": "running", "duty": duty }))
    }

    /// The answer of a run that found one sensor (`found`).
    fn found(control: &str, sensor: &str) -> IdentifyProgress {
        progress(json!({
            "control": control, "state": "done",
            "followers": [{ "sensor": sensor, "rpm_low": 400, "rpm_high": 1200 }]
        }))
    }

    fn sends(runs: &mut Identifications, word: &IdentifyProgress) {
        runs.follow(Some(word), None, true);
    }

    /// How a calibration ended, as the model hands it on.
    fn measured(runs: &mut Identifications, word: serde_json::Value) {
        let calibration: CalibrationProgress = serde_json::from_value(word).expect("progress");
        runs.follow(None, Some(&calibration), true);
    }

    /// A run of `pwm/0` started here and under way at 100 %.
    fn under_way() -> Identifications {
        let mut runs = Identifications::default();
        let mut requests = Requests::default();
        runs.begin("pwm/0", false, &mut requests);
        runs.answered(Reply::IdentifyStarted, &Ok(json!({})), &mut requests);
        sends(&mut runs, &cycle("pwm/0", 100.0));
        runs
    }

    /// A run of `pwm/0` started here and answered with `fan/2`.
    fn answered() -> Identifications {
        let mut runs = Identifications::default();
        let mut requests = Requests::default();
        runs.begin("pwm/0", false, &mut requests);
        runs.answered(Reply::IdentifyStarted, &Ok(json!({})), &mut requests);
        sends(&mut runs, &found("pwm/0", "fan/2"));
        runs
    }

    fn sensor(follower: Option<&Follower>) -> Option<&str> {
        follower.map(|follower| follower.sensor.as_str())
    }

    /// "a run that came to an answer": "is what a choice of tachometer is
    /// offered from".
    #[test]
    fn is_what_a_choice_of_tachometer_is_offered_from() {
        let mut runs = under_way();
        sends(&mut runs, &found("pwm/0", "fan/2"));
        assert_eq!(
            runs.answered.get("pwm/0").map(|run| run.state),
            Some(State::Done)
        );
        assert_eq!(sensor(clearest(runs.answered.get("pwm/0"))), Some("fan/2"));
    }

    /// "keeps the clearest sensor first, as the service ordered them".
    #[test]
    fn keeps_the_clearest_sensor_first_as_the_service_ordered_them() {
        let mut runs = under_way();
        sends(
            &mut runs,
            &progress(json!({
                "control": "pwm/0", "state": "done", "followers": [
                    { "sensor": "fan/2", "rpm_low": 400, "rpm_high": 1200 },
                    { "sensor": "fan/3", "rpm_low": 900, "rpm_high": 1000 }
                ]
            })),
        );
        assert_eq!(sensor(clearest(runs.run.as_ref())), Some("fan/2"));
    }

    /// "is an answer even when it found nothing".
    #[test]
    fn is_an_answer_even_when_it_found_nothing() {
        let mut runs = under_way();
        sends(
            &mut runs,
            &progress(json!({ "control": "pwm/0", "state": "done", "followers": [] })),
        );
        assert!(runs.answered.contains_key("pwm/0"));
        assert_eq!(sensor(clearest(runs.run.as_ref())), None);
    }

    /// "a run that came to nothing": "is remembered but is no answer: it
    /// %s" - stopped halfway, or its reading lost.
    #[test]
    fn is_remembered_but_is_no_answer() {
        for problem in ["cancelled", "no_reading"] {
            let mut runs = under_way();
            sends(
                &mut runs,
                &progress(json!({ "control": "pwm/0", "state": "aborted", "problem": problem })),
            );
            assert_eq!(
                runs.last.get("pwm/0").map(|run| run.state),
                Some(State::Aborted),
                "{problem}"
            );
            assert!(!runs.answered.contains_key("pwm/0"), "{problem}");
        }
    }

    /// A start does not take back an answer given before it: a run that has
    /// ended stands in no start's way.
    #[test]
    fn does_not_take_back_an_answer_given_before_it() {
        let mut runs = answered();
        let mut requests = Requests::default();
        runs.begin("pwm/0", false, &mut requests);
        runs.answered(Reply::IdentifyStarted, &Ok(json!({})), &mut requests);
        sends(
            &mut runs,
            &progress(json!({ "control": "pwm/0", "state": "aborted", "problem": "cancelled" })),
        );
        assert_eq!(sensor(clearest(runs.answered.get("pwm/0"))), Some("fan/2"));
    }

    /// "a measurement that succeeded": "settles nothing when it was broken
    /// off".
    #[test]
    fn settles_nothing_when_it_was_broken_off() {
        let mut runs = answered();
        measured(
            &mut runs,
            json!({ "control": "pwm/0", "state": "aborted", "problem": "no_tacho" }),
        );
        assert!(runs.answered.contains_key("pwm/0"));
    }

    /// "leaves another fan's answer where it is".
    #[test]
    fn leaves_another_fan_s_answer_where_it_is() {
        let mut runs = answered();
        measured(
            &mut runs,
            json!({ "control": "pwm/1", "state": "done", "result": {
                "start": 30, "stop": 20, "rpm_min": 500, "rpm_max": 1500,
                "table": [[20, 500], [60, 1000], [100, 1500]]
            } }),
        );
        assert!(runs.answered.contains_key("pwm/0"));
    }

    /// "a run somebody else started": "is followed, and its answer counts
    /// like any other".
    #[test]
    fn is_followed_and_its_answer_counts_like_any_other() {
        let mut runs = Identifications::default();
        sends(&mut runs, &cycle("pwm/5", 100.0));
        assert_eq!(runs.run.as_ref().map(|run| run.mine), Some(false));
        sends(&mut runs, &found("pwm/5", "fan/5"));
        assert_eq!(sensor(clearest(runs.answered.get("pwm/5"))), Some("fan/5"));
    }

    /// A run of `pwm/0` that ended so, as the file builds one.
    fn ended(
        state: State,
        followers: &[(&str, f32, f32)],
        problem: Option<&str>,
    ) -> Identification {
        Identification {
            control: "pwm/0".to_owned(),
            mine: true,
            state,
            duty: None,
            followers: followers
                .iter()
                .map(|(sensor, rpm_low, rpm_high)| {
                    serde_json::from_value(json!({
                        "sensor": sensor, "rpm_low": rpm_low, "rpm_high": rpm_high
                    }))
                    .expect("a follower")
                })
                .collect(),
            problem: problem.map(str::to_owned),
            refusal: None,
        }
    }

    fn german() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// The sensors' names as the file gives them.
    fn name(sensor: &str) -> String {
        format!("Sensor {sensor}")
    }

    /// "what a run has to say": "names all of them when more than one
    /// followed".
    #[test]
    fn names_all_of_them_when_more_than_one_followed() {
        let run = ended(
            State::Done,
            &[("fan/2", 400.0, 1200.0), ("fan/3", 900.0, 1000.0)],
            None,
        );
        let said = describe(&run, &name, &*german());
        assert!(said.contains("Sensor fan/2"), "{said}");
        assert!(said.contains("Sensor fan/3"), "{said}");
    }

    /// "says plainly that nothing followed".
    #[test]
    fn says_plainly_that_nothing_followed() {
        let speech = german();
        assert_eq!(
            describe(&ended(State::Done, &[], None), &name, &*speech),
            speech.identified_none()
        );
    }

    /// "says the connection went, not what the service calls lost".
    #[test]
    fn says_the_connection_went_not_what_the_service_calls_lost() {
        let speech = german();
        assert_ne!(
            describe(&ended(State::Lost, &[], None), &name, &*speech),
            describe(&ended(State::Aborted, &[], Some("lost")), &name, &*speech)
        );
    }
}
