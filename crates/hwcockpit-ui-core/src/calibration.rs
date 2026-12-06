// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The calibration the window is looking at (F-004, F-055).
//!
//! There is at most one calibration on the whole machine, and it announces
//! itself to every window whoever started it. So there is one instance here
//! too (`State::calibrations`), fed by the service's word rather than by the
//! button that may or may not have started it: the model keeps the last word
//! (`Model::calibration`), and [`Calibrations::follow`] takes each new one.
//! The start, the cancel and the answer
//! about a pump go through the bridge's desk (`requests.rs`) and come back
//! to [`Calibrations::answered`]; the answer about a pump, without the right
//! to manage, through the command line run elevated (`Errand::Floor`,
//! ADR-0263).
//!
//! An end is queued, not announced: it is written down
//! ([`Calibrations::take_ended`]), and the frame hands it to the setup,
//! which is the one that waits for it (`setup.rs`, `follow`).
//!
//! The dialog at an output is the window's (`dialogs/calibration.rs`); which
//! output it is open for is kept here ([`Calibrations::open`]), so that the
//! outputs' page, the palette and the run itself all lead to the same one.

use hwcockpit_ipc::methods::{self, Nothing};
use std::collections::BTreeMap;

use hwcockpit_config::{Calibration, Config};
use hwcockpit_ipc::{
    CalibrationProgress, CalibrationStart, CalibrationState, ConfigPut, ConfigResult,
};

use crate::bridge::{Failure, FailureCode};
use crate::requests::{Answer, Errand, Reply, Requests};

/// Which way the duty is moving: down to a standstill, then up from it
/// (`Pass`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Pass {
    #[default]
    Down,
    Up,
}

/// One settled answer of the fan: the speed a duty ended up at
/// (`Measured`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measured {
    pub duty: f64,
    pub rpm: f64,
    pub pass: Pass,
}

/// Where a run stands, as far as this window can tell (`RunState`).
/// `Starting` and `Refused` exist only here; `Lost` is the window losing
/// sight of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Starting,
    Running,
    Done,
    Aborted,
    Lost,
    Refused,
}

/// One calibration, from the press or the first word to its end (`Run`).
#[derive(Debug, Clone)]
pub struct Run {
    pub control: String,
    /// The speed sensor it measures with: kept as the store keeps it;
    /// neither the setup nor the dialog says it.
    pub tachometer: Option<String>,
    /// Started from this window.
    pub mine: bool,
    pub state: RunState,
    /// The duty applied in the latest cycle.
    pub duty: Option<f64>,
    /// The speed read in the latest cycle - the answer to the duty before.
    pub rpm: Option<f64>,
    pub pass: Pass,
    pub points: Vec<Measured>,
    pub result: Option<Calibration>,
    pub problem: Option<String>,
    pub refusal: Option<Failure>,
}

impl Run {
    /// Whether it is still under way.
    pub fn under_way(&self) -> bool {
        matches!(self.state, RunState::Starting | RunState::Running)
    }

    /// A run this window hears about without having started it
    /// (`overheard`).
    fn overheard(control: &str) -> Self {
        Self {
            control: control.to_owned(),
            tachometer: None,
            mine: false,
            state: RunState::Running,
            duty: None,
            rpm: None,
            pass: Pass::Down,
            points: Vec::new(),
            result: None,
            problem: None,
            refusal: None,
        }
    }
}

/// How far two duties have to be apart to count as a step (`MOVED`).
const MOVED: f64 = 0.05;

/// Whether a refusal is the service saying that nobody has ruled out a pump
/// on this output (`pump_not_ruled_out`, ADR-0066): the one refusal a window
/// can answer rather than only report.
pub fn pump_not_ruled_out(failure: Option<&Failure>) -> bool {
    failure.is_some_and(|failure| {
        failure.code == FailureCode::Unsupported
            && failure
                .data
                .as_ref()
                .and_then(|data| data.get("reason"))
                .and_then(serde_json::Value::as_str)
                == Some("pump_not_ruled_out")
    })
}

/// The answer about a pump on its way: read, then stored, once more on a
/// conflict.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RuleOut {
    number: u64,
    control: String,
    again: bool,
}

/// The window's calibrations (`Calibrations`).
#[derive(Debug, Default)]
pub struct Calibrations {
    /// The run in view: under way, or over and not replaced.
    pub run: Option<Run>,
    /// The control whose dialog is open (`open`).
    pub open: Option<String>,
    /// Why the last attempt to cancel did not get through.
    pub cancel_failure: Option<Failure>,
    /// The control whose answer about a pump is being stored.
    pub ruling_out: Option<String>,
    /// Why that answer was not stored, per control.
    pub rule_out_failures: BTreeMap<String, Failure>,
    /// Results taken in at a run's end before the configuration says them,
    /// until the next configuration is read (`stored` written over).
    fresh: BTreeMap<String, Calibration>,
    /// The number of configurations the model had read when `fresh` was
    /// last cleared.
    config_seen: u64,
    /// The service's last word taken in, so that each is taken once.
    seen: Option<CalibrationProgress>,
    /// A start not answered yet; a cancel waits for it.
    pending: bool,
    /// A cancel asked while the start was not answered yet.
    cancel_after: bool,
    /// The answer about a pump on its way, and the number the next gets.
    rule_out: Option<RuleOut>,
    written: u64,
    /// The runs that ended and nobody has heard of yet.
    ended: Vec<Run>,
    /// The controls whose answer about a pump was stored, for whoever
    /// measures them next.
    ruled_out: Vec<String>,
    /// The tachometer to measure with once the answer about a pump is
    /// stored, where the dialog asked (`rule_out_and_measure`).
    then_measure: Option<String>,
    /// The speed sensor picked by hand in a control's dialog, by control,
    /// with what it was picked over - the identification's find or the
    /// preset, as the dialog writes it (`dialogs/calibration.rs`). Held
    /// here rather than in egui's memory, and through a window closed to
    /// the tray (ADR-0226): a window opened from the
    /// tray is drawn in a new egui context.
    picks: BTreeMap<String, (String, String)>,
}

impl Calibrations {
    /// What a window opened anew from the tray starts with: nothing of the
    /// last one's runs and questions (`shell::State::reopen`), but the
    /// speed sensors picked by hand (ADR-0226).
    #[must_use]
    pub fn reopened(&mut self) -> Self {
        Self {
            picks: std::mem::take(&mut self.picks),
            ..Self::default()
        }
    }

    /// The speed sensor picked by hand in `control`'s dialog, while what it
    /// was picked over is still `basis`; nothing once that has changed.
    pub fn picked(&self, control: &str, basis: &str) -> Option<&str> {
        self.picks
            .get(control)
            .filter(|(over, _)| over == basis)
            .map(|(_, sensor)| sensor.as_str())
    }

    /// Keeps `sensor`, picked by hand in `control`'s dialog over `basis`.
    pub fn pick(&mut self, control: &str, basis: String, sensor: String) {
        self.picks.insert(control.to_owned(), (basis, sensor));
    }

    /// Whether any calibration is under way on this machine, as far as is
    /// known (`busy`).
    pub fn busy(&self) -> bool {
        self.run.as_ref().is_some_and(Run::under_way)
    }

    /// Whether a calibration of some other control stands in the way
    /// (`busy_elsewhere`).
    pub fn busy_elsewhere(&self, control: &str) -> bool {
        self.busy() && self.run.as_ref().is_some_and(|run| run.control != control)
    }

    /// The tachometer a control is paired with, as stored (`paired`).
    pub fn paired<'a>(control: &str, config: Option<&'a Config>) -> Option<&'a str> {
        config
            .and_then(|config| config.controls.get(control))
            .and_then(|entry| entry.paired_sensor.as_deref())
    }

    /// Opens the dialog of one control (`show`): an ended run of another fan
    /// has nothing to say in it, and a failed answer about a pump belongs to
    /// the try it came from.
    pub fn show(&mut self, control: &str) {
        if self
            .run
            .as_ref()
            .is_some_and(|run| !run.under_way() && run.control != control)
        {
            self.run = None;
        }
        self.cancel_failure = None;
        self.rule_out_failures.remove(control);
        self.open = Some(control.to_owned());
    }

    /// Closes the dialog (`close`): a run under way carries on without it,
    /// one that has ended has been seen, and goes.
    pub fn close(&mut self) {
        self.open = None;
        self.cancel_failure = None;
        self.dismiss();
    }

    /// Lets go of a run that has ended, so the form is offered again
    /// (`dismiss`).
    pub fn dismiss(&mut self) {
        if self.run.as_ref().is_some_and(|run| !run.under_way()) {
            self.run = None;
        }
    }

    /// What a control was measured to do: what a run here just measured,
    /// else what the configuration stores (`stored`).
    pub fn stored<'a>(
        &'a self,
        control: &str,
        config: Option<&'a Config>,
    ) -> Option<&'a Calibration> {
        self.fresh.get(control).or_else(|| {
            config
                .and_then(|config| config.controls.get(control))
                .and_then(|entry| entry.calibration.as_ref())
        })
    }

    /// The ends heard since the last time this was asked.
    pub fn take_ended(&mut self) -> Vec<Run> {
        std::mem::take(&mut self.ended)
    }

    /// The controls whose answer about a pump was stored since the last time
    /// this was asked.
    pub fn take_ruled_out(&mut self) -> Vec<String> {
        std::mem::take(&mut self.ruled_out)
    }

    /// Takes in what the model has heard since the last frame: the service's
    /// word of a run, a connection that went, and a configuration read anew.
    pub fn follow(
        &mut self,
        progress: Option<&CalibrationProgress>,
        connected: bool,
        config_changes: u64,
    ) {
        if config_changes != self.config_seen {
            self.config_seen = config_changes;
            self.fresh.clear();
        }
        if let Some(progress) = progress
            && self.seen.as_ref() != Some(progress)
        {
            self.seen = Some(progress.clone());
            self.progress(progress);
        }
        if !connected && let Some(run) = self.run.clone().filter(Run::under_way) {
            self.announce(Run {
                state: RunState::Lost,
                ..run
            });
        }
    }

    /// Asks the service to measure one control against one tachometer
    /// (`begin`): shown as starting before the answer.
    pub fn begin(&mut self, control: &str, tachometer: &str, requests: &mut Requests) {
        if self.busy() {
            return;
        }
        self.cancel_failure = None;
        self.run = Some(Run {
            tachometer: Some(tachometer.to_owned()),
            mine: true,
            state: RunState::Starting,
            ..Run::overheard(control)
        });
        self.pending = true;
        requests.ask::<methods::CalibrationStartRun>(
            &CalibrationStart {
                control: control.to_owned(),
                tachometer: Some(tachometer.to_owned()),
            },
            Reply::CalibrationStarted,
        );
    }

    /// Stops the calibration under way, whoever started it (`cancel`):
    /// after an unanswered start has been answered.
    pub fn cancel(&mut self, requests: &mut Requests) {
        self.cancel_failure = None;
        if self.pending {
            self.cancel_after = true;
            return;
        }
        if self.busy() {
            requests.ask::<methods::CalibrationCancel>(&Nothing {}, Reply::CalibrationCancelled);
        }
    }

    /// Stores, for one control, that no pump hangs on it (`rule_out_pump`,
    /// ADR-0066). Saying so takes the right to manage (ADR-0225). A
    /// session that has it (`manage`) stores it itself: the configuration
    /// read, the control's own entry with one field over it, stored on that
    /// revision, once more on a conflict. One that has not hands it to the
    /// command line run elevated - `floor <control> no-pump`, one prompt -,
    /// which does the same against the revision it reads (ADR-0263). One at a time.
    pub fn rule_out_pump(&mut self, control: &str, manage: bool, requests: &mut Requests) {
        if self.ruling_out.is_some() {
            return;
        }
        self.ruling_out = Some(control.to_owned());
        self.rule_out_failures.remove(control);
        self.written += 1;
        self.rule_out = Some(RuleOut {
            number: self.written,
            control: control.to_owned(),
            again: false,
        });
        if manage {
            requests.ask::<methods::ConfigGet>(&Nothing {}, Reply::RuleOutRead(self.written));
        } else {
            requests.run(
                Errand::Floor {
                    control: control.to_owned(),
                    change: hwcockpit_config::FloorChange::NoPump,
                },
                Reply::RuleOutElevated(self.written),
            );
        }
    }

    /// Stores that no pump hangs on a control, then measures it with
    /// `tachometer` - and only then (`rule_out_and_measure`): a measurement
    /// started on an answer the service never took would be refused again
    /// with the same sentence.
    pub fn rule_out_and_measure(
        &mut self,
        control: &str,
        tachometer: &str,
        manage: bool,
        requests: &mut Requests,
    ) {
        if self.ruling_out.is_some() {
            return;
        }
        self.rule_out_pump(control, manage, requests);
        self.then_measure = Some(tachometer.to_owned());
    }

    /// Whether this answer is one of the store's.
    pub fn asks(reply: Reply) -> bool {
        matches!(
            reply,
            Reply::CalibrationStarted
                | Reply::CalibrationCancelled
                | Reply::RuleOutRead(_)
                | Reply::RuleOutStored(_)
                | Reply::RuleOutElevated(_)
        )
    }

    /// The service's answer to a start, a cancel or the answer about a pump.
    pub fn answered(&mut self, reply: Reply, answer: &Answer, requests: &mut Requests) {
        match reply {
            Reply::CalibrationStarted => {
                self.pending = false;
                if let Err(failure) = answer
                    && let Some(run) = self.run.clone().filter(|run| run.mine)
                {
                    if run.state == RunState::Starting {
                        self.announce(Run {
                            state: RunState::Refused,
                            refusal: Some(failure.clone()),
                            ..run
                        });
                    } else if run.state == RunState::Running {
                        // The words already under way belong to a calibration
                        // somebody else started first.
                        self.run = Some(Run { mine: false, ..run });
                    }
                }
                if std::mem::take(&mut self.cancel_after) && self.busy() {
                    requests.ask::<methods::CalibrationCancel>(
                        &Nothing {},
                        Reply::CalibrationCancelled,
                    );
                }
            }
            Reply::CalibrationCancelled => match answer {
                Ok(_) => {
                    // A request the service's loop had not picked up yet is
                    // dropped without a word: the end is written down here.
                    if let Some(run) = self
                        .run
                        .clone()
                        .filter(|run| run.state == RunState::Starting)
                    {
                        self.announce(Run {
                            state: RunState::Aborted,
                            problem: Some("cancelled".to_owned()),
                            ..run
                        });
                    }
                }
                Err(failure) => self.cancel_failure = Some(failure.clone()),
            },
            Reply::RuleOutRead(number) => self.read(number, answer, requests),
            Reply::RuleOutStored(number) => self.stored_answer(number, answer, requests),
            Reply::RuleOutElevated(number) => self.elevated_answer(number, answer, requests),
            _ => {}
        }
    }

    /// The configuration read for the answer: the entry with the field over
    /// it, stored on the revision read.
    fn read(&mut self, number: u64, answer: &Answer, requests: &mut Requests) {
        let Some(rule_out) = self
            .rule_out
            .clone()
            .filter(|rule_out| rule_out.number == number)
        else {
            return;
        };
        let current = match answer {
            Ok(value) => serde_json::from_value::<ConfigResult>(value.clone())
                .map_err(|error| Failure::logged(FailureCode::ProtocolError, &error)),
            Err(failure) => Err(failure.clone()),
        };
        let current = match current {
            Ok(current) => current,
            Err(failure) => return self.not_stored(&failure),
        };
        let mut next = current.config;
        next.controls
            .entry(rule_out.control.clone())
            .or_default()
            .pump_ruled_out = Some(true);
        requests.ask::<methods::ConfigPutStored>(
            &ConfigPut {
                base_revision: current.revision,
                config: next,
                accept_warnings: false,
            },
            Reply::RuleOutStored(number),
        );
    }

    /// The answer stored, or refused; once more on a conflict.
    fn stored_answer(&mut self, number: u64, answer: &Answer, requests: &mut Requests) {
        let Some(rule_out) = self
            .rule_out
            .clone()
            .filter(|rule_out| rule_out.number == number)
        else {
            return;
        };
        match answer {
            Err(failure) if failure.code == FailureCode::Conflict && !rule_out.again => {
                self.rule_out = Some(RuleOut {
                    again: true,
                    ..rule_out
                });
                requests.ask::<methods::ConfigGet>(&Nothing {}, Reply::RuleOutRead(number));
            }
            Err(failure) => self.not_stored(&failure.clone()),
            Ok(_) => {
                self.rule_out = None;
                self.ruling_out = None;
                // Answered, then measured - and only then.
                if let Some(tachometer) = self.then_measure.take() {
                    self.begin(&rule_out.control, &tachometer, requests);
                } else {
                    self.ruled_out.push(rule_out.control);
                }
            }
        }
    }

    /// What came of the answer given by the command line run elevated: the
    /// same as an answer stored here - measured on where the dialog asked -,
    /// or why not, which a conflict included is said rather than tried again:
    /// a second try would be a second prompt nobody asked for (ADR-0263).
    fn elevated_answer(&mut self, number: u64, answer: &Answer, requests: &mut Requests) {
        let Some(rule_out) = self
            .rule_out
            .clone()
            .filter(|rule_out| rule_out.number == number)
        else {
            return;
        };
        if let Err(failure) = answer {
            self.not_stored(&failure.clone());
            return;
        }
        self.rule_out = None;
        self.ruling_out = None;
        if let Some(tachometer) = self.then_measure.take() {
            self.begin(&rule_out.control, &tachometer, requests);
        } else {
            self.ruled_out.push(rule_out.control);
        }
    }

    /// Why the answer was not stored, under its control.
    fn not_stored(&mut self, failure: &Failure) {
        self.then_measure = None;
        if let Some(rule_out) = self.rule_out.take() {
            self.rule_out_failures
                .insert(rule_out.control, failure.clone());
        }
        self.ruling_out = None;
    }

    fn progress(&mut self, progress: &CalibrationProgress) {
        let current = self.run.clone();
        // A final word that names no control is about the run under way.
        if progress.control.is_empty() {
            if let Some(current) = current.filter(Run::under_way)
                && progress.state != CalibrationState::Running
            {
                self.ended(current, progress);
            }
            return;
        }
        // This window's own request is on its way: news of another fan is
        // the end of a run that is over, or one that got there first.
        if current
            .as_ref()
            .is_some_and(|run| run.state == RunState::Starting && run.control != progress.control)
        {
            return;
        }
        // A word for a run that has ended is the beginning of the next one.
        let run = current
            .filter(|run| run.control == progress.control && run.under_way())
            .unwrap_or_else(|| Run::overheard(&progress.control));
        if progress.state == CalibrationState::Running {
            self.stepped(run, progress);
        } else {
            self.ended(run, progress);
        }
    }

    /// One cycle of a run under way: the speed that arrives with a move of
    /// the duty is what the old duty settled at.
    fn stepped(&mut self, run: Run, progress: &CalibrationProgress) {
        let duty = progress.duty.map(f64::from);
        let rpm = progress.rpm.map(f64::from);
        let mut pass = run.pass;
        let mut points = run.points.clone();
        if let (Some(before), Some(now), Some(rpm)) = (run.duty, duty, rpm)
            && (before - now).abs() > MOVED
        {
            points.push(Measured {
                duty: before,
                rpm,
                pass,
            });
        }
        // The first step upwards is the turn at the standstill.
        if let (Some(before), Some(now)) = (run.duty, duty)
            && now - before > MOVED
        {
            pass = Pass::Up;
        }
        self.run = Some(Run {
            state: RunState::Running,
            duty,
            rpm,
            pass,
            points,
            ..run
        });
    }

    /// The end of a run; the points stay.
    fn ended(&mut self, run: Run, progress: &CalibrationProgress) {
        if progress.state == CalibrationState::Done {
            if let Some(result) = &progress.result {
                self.fresh.insert(run.control.clone(), result.clone());
            }
            self.announce(Run {
                state: RunState::Done,
                result: progress.result.clone(),
                ..run
            });
        } else {
            self.announce(Run {
                state: RunState::Aborted,
                problem: progress.problem.clone(),
                ..run
            });
        }
    }

    /// Writes an end down and queues it for whoever listens.
    fn announce(&mut self, ended: Run) {
        self.run = Some(ended.clone());
        self.ended.push(ended);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn progress(value: serde_json::Value) -> CalibrationProgress {
        serde_json::from_value(value).expect("progress")
    }

    fn started() -> (Calibrations, Requests) {
        let mut runs = Calibrations::default();
        let mut requests = Requests::default();
        runs.begin("pwm/0", "fan/0", &mut requests);
        (runs, requests)
    }

    #[test]
    fn a_run_is_shown_before_the_request_has_left_and_asks_for_this_fan() {
        let (runs, mut requests) = started();
        assert_eq!(
            runs.run.as_ref().map(|run| run.state),
            Some(RunState::Starting)
        );
        let asked = requests.take();
        assert_eq!(asked[0].method, "calibration.start");
        assert_eq!(
            asked[0].params,
            json!({ "control": "pwm/0", "tachometer": "fan/0" })
        );
        // Nothing more while one is under way.
        let mut runs = runs;
        runs.begin("pwm/1", "fan/1", &mut requests);
        assert_eq!(requests.take(), Vec::new());
    }

    #[test]
    fn a_refused_start_is_an_end_with_the_reason() {
        let (mut runs, mut requests) = started();
        runs.answered(
            Reply::CalibrationStarted,
            &Err(Failure::of(FailureCode::Busy)),
            &mut requests,
        );
        let ended = runs.take_ended();
        assert_eq!(ended.len(), 1);
        assert_eq!(ended[0].state, RunState::Refused);
        assert_eq!(
            ended[0].refusal.as_ref().map(|failure| failure.code),
            Some(FailureCode::Busy)
        );
    }

    #[test]
    fn a_duty_is_paired_with_the_speed_after_it_and_the_turn_stays() {
        let (mut runs, mut requests) = started();
        runs.answered(Reply::CalibrationStarted, &Ok(json!({})), &mut requests);
        for (duty, rpm) in [
            (100.0, 900.0),
            (90.0, 1700.0),
            (90.0, 1600.0),
            (20.0, 0.0),
            (25.0, 0.0),
            (30.0, 500.0),
        ] {
            runs.follow(
                Some(&progress(
                    json!({ "control": "pwm/0", "state": "running", "duty": duty, "rpm": rpm }),
                )),
                true,
                0,
            );
        }
        let run = runs.run.clone().expect("a run");
        assert_eq!(
            run.points
                .iter()
                .map(|point| (point.duty, point.rpm, point.pass))
                .collect::<Vec<_>>(),
            [
                (100.0, 1700.0, Pass::Down),
                (90.0, 0.0, Pass::Down),
                (20.0, 0.0, Pass::Down),
                (25.0, 500.0, Pass::Up),
            ]
        );
        assert_eq!(run.pass, Pass::Up);
        runs.follow(
            Some(&progress(json!({
                "control": "pwm/0", "state": "done",
                "result": { "start": 30, "stop": 20, "rpm_min": 480, "rpm_max": 1700, "table": [[20, 480], [100, 1700]] }
            }))),
            true,
            0,
        );
        assert!(!runs.busy());
        assert_eq!(
            runs.stored("pwm/0", None).map(|kept| kept.rpm_max),
            Some(1700)
        );
        assert_eq!(runs.take_ended()[0].state, RunState::Done);
        // The next configuration read replaces what was taken in.
        runs.follow(None, true, 1);
        assert!(runs.stored("pwm/0", None).is_none());
    }

    #[test]
    fn a_lost_connection_and_a_cancel_of_a_start_are_ends() {
        let (mut runs, mut requests) = started();
        runs.cancel(&mut requests);
        assert_eq!(
            requests.take().len(),
            1,
            "the start alone: the cancel waits"
        );
        runs.answered(Reply::CalibrationStarted, &Ok(json!({})), &mut requests);
        assert_eq!(requests.take()[0].method, "calibration.cancel");
        runs.answered(
            Reply::CalibrationCancelled,
            &Ok(json!({ "cancelled": true })),
            &mut requests,
        );
        assert_eq!(
            runs.run.as_ref().map(|run| run.problem.clone()),
            Some(Some("cancelled".to_owned()))
        );

        let (mut runs, mut requests) = started();
        runs.answered(Reply::CalibrationStarted, &Ok(json!({})), &mut requests);
        runs.follow(None, false, 0);
        assert_eq!(runs.take_ended()[0].state, RunState::Lost);
    }

    #[test]
    fn the_answer_about_a_pump_is_stored_on_the_revision_read_once_more_on_a_conflict() {
        let mut runs = Calibrations::default();
        let mut requests = Requests::default();
        runs.rule_out_pump("pwm/0", true, &mut requests);
        assert_eq!(runs.ruling_out.as_deref(), Some("pwm/0"));
        let read = json!({ "revision": 4, "config": serde_json::to_value(Config::default()).expect("a document") });
        let asked = requests.take();
        let Reply::RuleOutRead(number) = asked[0].reply else {
            panic!("not a read");
        };
        runs.answered(Reply::RuleOutRead(number), &Ok(read.clone()), &mut requests);
        let put = requests.take();
        assert_eq!(put[0].params["base_revision"], 4);
        assert_eq!(
            put[0].params["config"]["controls"]["pwm/0"]["pump_ruled_out"],
            true
        );
        runs.answered(
            Reply::RuleOutStored(number),
            &Err(Failure::of(FailureCode::Conflict)),
            &mut requests,
        );
        assert_eq!(requests.take()[0].method, "config.get");
        runs.answered(Reply::RuleOutRead(number), &Ok(read), &mut requests);
        let _ = requests.take();
        runs.answered(
            Reply::RuleOutStored(number),
            &Err(Failure::of(FailureCode::Conflict)),
            &mut requests,
        );
        assert_eq!(requests.take(), Vec::new());
        assert_eq!(runs.rule_out_failures["pwm/0"].code, FailureCode::Conflict);
        assert!(runs.ruling_out.is_none());
        assert_eq!(runs.take_ruled_out(), Vec::<String>::new());
    }

    /// "does not accept on the second try after a conflict either": a store
    /// of the pump's answer that collided is applied once more to what
    /// somebody else stored, and that put goes without accepting warnings, as
    /// the first did.
    #[test]
    fn the_second_try_after_a_conflict_accepts_no_warnings_either() {
        let mut runs = Calibrations::default();
        let mut requests = Requests::default();
        runs.rule_out_pump("pwm/0", true, &mut requests);
        let document = |revision: u64| json!({ "revision": revision, "config": serde_json::to_value(Config::default()).expect("a document") });
        let Reply::RuleOutRead(number) = requests.take()[0].reply else {
            panic!("not a read");
        };
        runs.answered(Reply::RuleOutRead(number), &Ok(document(3)), &mut requests);
        let first = requests.take();
        runs.answered(
            Reply::RuleOutStored(number),
            &Err(Failure::of(FailureCode::Conflict)),
            &mut requests,
        );
        let _ = requests.take();
        runs.answered(Reply::RuleOutRead(number), &Ok(document(8)), &mut requests);
        let second = requests.take();
        let sent: Vec<(u64, Option<&serde_json::Value>)> = first
            .iter()
            .chain(&second)
            .map(|put| {
                (
                    put.params["base_revision"].as_u64().unwrap_or_default(),
                    put.params.get("accept_warnings"),
                )
            })
            .collect();
        assert_eq!(sent, [(3, None), (8, None)]);
    }

    /// "the dialog".
    #[test]
    fn the_dialog_drops_an_ended_run_of_another_fan_and_keeps_one_under_way() {
        let (mut runs, mut requests) = started();
        runs.answered(Reply::CalibrationStarted, &Ok(json!({})), &mut requests);
        runs.follow(
            Some(&progress(json!({
                "control": "pwm/0", "state": "done",
                "result": { "start": 30, "stop": 20, "rpm_min": 480, "rpm_max": 1700, "table": [] }
            }))),
            true,
            0,
        );
        runs.show("pwm/1");
        assert!(runs.run.is_none());
        assert_eq!(runs.open.as_deref(), Some("pwm/1"));

        let mut runs = Calibrations::default();
        runs.follow(
            Some(&progress(
                json!({ "control": "pwm/2", "state": "running", "duty": 100, "rpm": 1500 }),
            )),
            true,
            0,
        );
        runs.show("pwm/0");
        assert_eq!(
            runs.run.as_ref().map(|run| run.control.as_str()),
            Some("pwm/2")
        );
        assert!(runs.busy_elsewhere("pwm/0"));
        assert!(!runs.busy_elsewhere("pwm/2"));
    }

    #[test]
    fn closing_leaves_a_run_under_way_and_lets_go_of_one_that_ended() {
        let (mut runs, mut requests) = started();
        runs.answered(Reply::CalibrationStarted, &Ok(json!({})), &mut requests);
        runs.follow(
            Some(&progress(
                json!({ "control": "pwm/0", "state": "running", "duty": 100, "rpm": 1500 }),
            )),
            true,
            0,
        );
        runs.show("pwm/0");
        runs.close();
        assert!(runs.open.is_none());
        assert_eq!(
            runs.run.as_ref().map(|run| run.state),
            Some(RunState::Running)
        );
        runs.follow(
            Some(&progress(json!({ "control": "pwm/0", "state": "aborted" }))),
            true,
            0,
        );
        runs.close();
        assert!(runs.run.is_none());
    }

    #[test]
    fn a_failed_answer_belongs_to_the_try_it_came_from() {
        let mut runs = Calibrations::default();
        runs.rule_out_failures
            .insert("pwm/0".to_owned(), Failure::of(FailureCode::Unauthorized));
        runs.show("pwm/0");
        assert!(runs.rule_out_failures.is_empty());
        let mut config = Config::default();
        config.controls.insert(
            "pwm/0".to_owned(),
            serde_json::from_value(json!({ "paired_sensor": "fan/3" })).expect("an entry"),
        );
        assert_eq!(Calibrations::paired("pwm/0", Some(&config)), Some("fan/3"));
        assert_eq!(Calibrations::paired("pwm/1", Some(&config)), None);
    }

    /// The dialog's answer about a pump stored, then the measurement with the
    /// sensor chosen - and nothing measured on an answer that was not stored.
    #[test]
    fn the_dialog_measures_only_once_the_answer_about_a_pump_is_stored() {
        let read = json!({ "revision": 4, "config": serde_json::to_value(Config::default()).expect("a document") });
        let mut runs = Calibrations::default();
        let mut requests = Requests::default();
        runs.rule_out_and_measure("pwm/0", "fan/0", true, &mut requests);
        let Reply::RuleOutRead(number) = requests.take()[0].reply else {
            panic!("not a read");
        };
        runs.answered(Reply::RuleOutRead(number), &Ok(read.clone()), &mut requests);
        let _ = requests.take();
        runs.answered(
            Reply::RuleOutStored(number),
            &Ok(json!({ "revision": 5 })),
            &mut requests,
        );
        let asked = requests.take();
        assert_eq!(asked[0].method, "calibration.start");
        assert_eq!(
            asked[0].params,
            json!({ "control": "pwm/0", "tachometer": "fan/0" })
        );
        assert_eq!(
            runs.take_ruled_out(),
            Vec::<String>::new(),
            "the setup hears nothing of it"
        );

        let mut runs = Calibrations::default();
        runs.rule_out_and_measure("pwm/0", "fan/0", true, &mut requests);
        let Reply::RuleOutRead(number) = requests.take()[0].reply else {
            panic!("not a read");
        };
        runs.answered(
            Reply::RuleOutRead(number),
            &Err(Failure::of(FailureCode::Unauthorized)),
            &mut requests,
        );
        assert_eq!(requests.take(), Vec::new());
        assert_eq!(
            runs.rule_out_failures["pwm/0"].code,
            FailureCode::Unauthorized
        );
    }

    /// ADR-0263: without the right to manage, the answer about
    /// a pump is the command line's `floor <output> no-pump` run elevated -
    /// no configuration read nor stored here -, and the measurement the
    /// dialog asked for follows once it is given; a declined prompt is kept
    /// under the control, nothing measured, nothing tried again.
    #[test]
    fn without_manage_the_answer_about_a_pump_is_the_command_line_s() {
        let mut runs = Calibrations::default();
        let mut requests = Requests::default();
        runs.rule_out_and_measure("pwm/0", "fan/0", false, &mut requests);
        assert_eq!(requests.take(), Vec::new(), "nothing asked of the service");
        let errands = requests.take_errands();
        let [(errand, reply)] = errands.as_slice() else {
            panic!("one errand: {errands:?}");
        };
        assert_eq!(
            *errand,
            Errand::Floor {
                control: "pwm/0".to_owned(),
                change: hwcockpit_config::FloorChange::NoPump,
            }
        );
        assert_eq!(runs.ruling_out.as_deref(), Some("pwm/0"));
        runs.answered(*reply, &Ok(serde_json::Value::Null), &mut requests);
        let asked = requests.take();
        assert_eq!(asked[0].method, "calibration.start");
        assert_eq!(
            asked[0].params,
            json!({ "control": "pwm/0", "tachometer": "fan/0" })
        );
        assert!(runs.ruling_out.is_none());

        let mut runs = Calibrations::default();
        runs.rule_out_pump("pwm/1", false, &mut requests);
        let [(_, reply)] = requests.take_errands()[..] else {
            panic!("one errand");
        };
        runs.answered(
            reply,
            &Err(Failure::of(FailureCode::Declined)),
            &mut requests,
        );
        assert_eq!(requests.take(), Vec::new());
        assert_eq!(requests.take_errands(), Vec::new());
        assert_eq!(runs.rule_out_failures["pwm/1"].code, FailureCode::Declined);
        assert!(runs.ruling_out.is_none());
        assert_eq!(runs.take_ruled_out(), Vec::<String>::new());

        // Given, without a measurement asked for: the setup hears of it.
        runs.rule_out_pump("pwm/1", false, &mut requests);
        let [(_, reply)] = requests.take_errands()[..] else {
            panic!("one errand");
        };
        runs.answered(reply, &Ok(serde_json::Value::Null), &mut requests);
        assert!(runs.rule_out_failures.is_empty());
        assert_eq!(runs.take_ruled_out(), ["pwm/1"]);
    }

    #[test]
    fn the_pump_question_is_the_one_the_service_names() {
        let asked = Failure {
            data: Some(json!({ "reason": "pump_not_ruled_out" })),
            ..Failure::of(FailureCode::Unsupported)
        };
        assert!(pump_not_ruled_out(Some(&asked)));
        assert!(!pump_not_ruled_out(Some(&Failure::of(
            FailureCode::Unsupported
        ))));
        assert!(!pump_not_ruled_out(None));
    }
}

#[cfg(test)]
mod cases {
    //! More of the calibration's course. A start answered after cycles
    //! arrived is the answer handed in after the cycles were followed.

    use super::*;
    use serde_json::json;

    fn progress(value: serde_json::Value) -> CalibrationProgress {
        serde_json::from_value(value).expect("progress")
    }

    /// One cycle of a run, as the service sends it (`cycle`).
    fn cycle(control: &str, duty: f64, rpm: f64) -> CalibrationProgress {
        progress(json!({ "control": control, "state": "running", "duty": duty, "rpm": rpm }))
    }

    /// A start for `pwm/0` measured by `fan/0`, not answered yet.
    fn begun() -> (Calibrations, Requests) {
        let mut runs = Calibrations::default();
        let mut requests = Requests::default();
        runs.begin("pwm/0", "fan/0", &mut requests);
        (runs, requests)
    }

    /// The same, answered.
    fn started() -> (Calibrations, Requests) {
        let (mut runs, mut requests) = begun();
        runs.answered(Reply::CalibrationStarted, &Ok(json!({})), &mut requests);
        let _ = requests.take();
        (runs, requests)
    }

    /// Sends a run of cycles, oldest first.
    fn send(runs: &mut Calibrations, control: &str, cycles: &[(f64, f64)]) {
        for (duty, rpm) in cycles {
            runs.follow(Some(&cycle(control, *duty, *rpm)), true, 0);
        }
    }

    fn state(runs: &Calibrations) -> Option<RunState> {
        runs.run.as_ref().map(|run| run.state)
    }

    fn calibration() -> serde_json::Value {
        json!({ "start": 30, "stop": 20, "rpm_min": 500, "rpm_max": 1500,
                "table": [[20, 500], [60, 1000], [100, 1500]] })
    }

    /// "starting a measurement": "hands the run over when somebody else got
    /// there first" - cycles for this fan already arrive, and the start is
    /// refused as busy.
    #[test]
    fn hands_the_run_over_when_somebody_else_got_there_first() {
        let (mut runs, mut requests) = begun();
        send(&mut runs, "pwm/0", &[(100.0, 1500.0)]);
        runs.answered(
            Reply::CalibrationStarted,
            &Err(Failure::of(FailureCode::Busy)),
            &mut requests,
        );
        assert_eq!(state(&runs), Some(RunState::Running));
        assert_eq!(runs.run.as_ref().map(|run| run.mine), Some(false));
    }

    /// "following the cycles": "counts a duty that did not move as no step
    /// at all".
    #[test]
    fn counts_a_duty_that_did_not_move_as_no_step_at_all() {
        let (mut runs, _) = started();
        send(
            &mut runs,
            "pwm/0",
            &[(60.0, 1200.0), (60.01, 1190.0), (60.02, 1185.0)],
        );
        let run = runs.run.clone().expect("a run");
        assert_eq!(run.points, Vec::new());
        assert!(run.duty.is_some_and(|duty| (duty - 60.02).abs() < 1e-4));
    }

    /// The run of "the end of a run": two cycles, one point.
    fn under_way() -> Calibrations {
        let (mut runs, _) = started();
        send(&mut runs, "pwm/0", &[(100.0, 1500.0), (60.0, 1480.0)]);
        runs
    }

    /// "the end of a run": "keeps the points of a run that was broken
    /// off".
    #[test]
    fn keeps_the_points_of_a_run_that_was_broken_off() {
        let mut runs = under_way();
        runs.follow(
            Some(&progress(
                json!({ "control": "pwm/0", "state": "aborted", "problem": "no_tacho" }),
            )),
            true,
            0,
        );
        let run = runs.run.clone().expect("a run");
        assert_eq!(run.state, RunState::Aborted);
        assert_eq!(run.problem.as_deref(), Some("no_tacho"));
        assert_eq!(run.points.len(), 1);
    }

    /// "ends the run under way when the service names no control".
    #[test]
    fn ends_the_run_under_way_when_the_service_names_no_control() {
        let mut runs = under_way();
        runs.follow(
            Some(&progress(
                json!({ "control": "", "state": "aborted", "problem": "lost" }),
            )),
            true,
            0,
        );
        assert_eq!(state(&runs), Some(RunState::Aborted));
        assert_eq!(
            runs.run.as_ref().map(|run| run.control.as_str()),
            Some("pwm/0")
        );
    }

    /// "losing sight of a run": "leaves a run that had already ended
    /// alone".
    #[test]
    fn leaves_a_run_that_had_already_ended_alone() {
        let (mut runs, _) = started();
        runs.follow(
            Some(&progress(
                json!({ "control": "pwm/0", "state": "done", "result": calibration() }),
            )),
            true,
            0,
        );
        runs.follow(None, false, 0);
        assert_eq!(state(&runs), Some(RunState::Done));
    }

    /// "is nothing to report when the connection comes back".
    #[test]
    fn is_nothing_to_report_when_the_connection_comes_back() {
        let mut runs = Calibrations::default();
        runs.follow(None, true, 0);
        assert!(runs.run.is_none());
    }

    /// "a run somebody else started": "is followed all the same, and marked
    /// as not this window's".
    #[test]
    fn is_followed_all_the_same_and_marked_as_not_this_window_s() {
        let mut runs = Calibrations::default();
        send(&mut runs, "pwm/2", &[(100.0, 1500.0), (60.0, 1480.0)]);
        let run = runs.run.clone().expect("a run");
        assert_eq!(run.control, "pwm/2");
        assert!(!run.mine);
        assert_eq!(run.points.len(), 1);
    }

    /// "is not mistaken for this window's while its own request is on its
    /// way".
    #[test]
    fn is_not_mistaken_for_this_window_s_while_its_own_request_is_on_its_way() {
        let (mut runs, mut requests) = begun();
        send(&mut runs, "pwm/9", &[(50.0, 900.0)]);
        assert_eq!(
            runs.run.as_ref().map(|run| run.control.as_str()),
            Some("pwm/0")
        );
        assert_eq!(state(&runs), Some(RunState::Starting));
        runs.answered(Reply::CalibrationStarted, &Ok(json!({})), &mut requests);
    }

    fn cancels(requests: &mut Requests) -> usize {
        requests
            .take()
            .iter()
            .filter(|request| request.method == "calibration.cancel")
            .count()
    }

    /// "cancelling": "stops nothing when the start was turned down in the
    /// meantime".
    #[test]
    fn stops_nothing_when_the_start_was_turned_down_in_the_meantime() {
        let (mut runs, mut requests) = begun();
        runs.cancel(&mut requests);
        runs.answered(
            Reply::CalibrationStarted,
            &Err(Failure::of(FailureCode::Unsupported)),
            &mut requests,
        );
        assert_eq!(cancels(&mut requests), 0);
    }

    /// "says why it could not cancel".
    #[test]
    fn says_why_it_could_not_cancel() {
        let (mut runs, mut requests) = started();
        send(&mut runs, "pwm/0", &[(100.0, 1500.0)]);
        runs.cancel(&mut requests);
        let asked = requests.take();
        assert_eq!(asked.len(), 1);
        runs.answered(
            asked[0].reply,
            &Err(Failure::of(FailureCode::Unauthorized)),
            &mut requests,
        );
        assert_eq!(
            runs.cancel_failure.as_ref().map(|failure| failure.code),
            Some(FailureCode::Unauthorized)
        );
        assert_eq!(state(&runs), Some(RunState::Running));
    }

    /// "ruling out a pump": "stores nothing while an answer is already on
    /// its way" - the second press asks nothing, the first goes through.
    #[test]
    fn stores_nothing_while_an_answer_is_already_on_its_way() {
        let mut runs = Calibrations::default();
        let mut requests = Requests::default();
        runs.rule_out_pump("pwm/0", true, &mut requests);
        runs.rule_out_pump("pwm/0", true, &mut requests);
        let read = requests.take();
        assert_eq!(read.len(), 1);
        let stored = json!({ "revision": 4, "config": serde_json::to_value(Config::default()).expect("a document") });
        runs.answered(read[0].reply, &Ok(stored), &mut requests);
        let put = requests.take();
        assert_eq!(
            put.iter()
                .filter(|request| request.method == "config.put")
                .count(),
            1
        );
        runs.answered(put[0].reply, &Ok(json!({ "revision": 5 })), &mut requests);
        assert_eq!(runs.take_ruled_out(), ["pwm/0"]);
        assert_eq!(requests.take(), Vec::new());
    }

    /// "whether a refusal is the pump question": "is not: %s" - the two
    /// rows the test above leaves out, another code with the same reason
    /// and the same code for another reason.
    #[test]
    fn is_not_another_code_with_the_same_reason_nor_the_same_code_for_another_reason() {
        let busy = Failure {
            data: Some(json!({ "reason": "pump_not_ruled_out" })),
            ..Failure::of(FailureCode::Busy)
        };
        assert!(!pump_not_ruled_out(Some(&busy)));
        let other = Failure {
            data: Some(json!({ "reason": "no_tacho" })),
            ..Failure::of(FailureCode::Unsupported)
        };
        assert!(!pump_not_ruled_out(Some(&other)));
    }
}
