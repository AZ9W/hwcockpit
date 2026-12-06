// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A calibration asked for over the protocol and carried out by the loop.
//!
//! The protocol thread never touches the hardware (`ipc.rs`), and a
//! calibration is nothing but touching hardware: forty duties in a row, each
//! held until the fan has settled. So the two meet here. A session puts a
//! request on this desk, the control loop picks it up at the top of its next
//! cycle and runs the procedure of `hwcockpit_engine::calibration`, and every
//! connection reads the progress back off the same desk.
//!
//! # Two jobs, one at a time
//!
//! The same desk carries the identification of ADR-0016 - holding a fan at
//! two duties to see which speed sensor follows (`hwcockpit_engine::identify`).
//! It drives a fan just as a calibration does, so the two share one bench:
//! the lease, the stop, the hand-back afterwards, and the rule that only one
//! of them runs at a time.
//!
//! A calibration runs a fan down to a standstill and back up again. Two at
//! once would be two fans doing that together in one machine, and the second
//! request is answered with `busy` rather than queued: somebody who asked for
//! it is still there to ask again, and a queue would run a ramp for a person
//! who has long since closed the window.
//!
//! # The lease
//!
//! A calibration belongs to the session that asked for it (`ipc.md`, section
//! 7). It ends when that session says so, when the connection drops, or when
//! the session has said nothing for [`LEASE`] - whichever comes first. A fan
//! left ramping by a window that crashed would be exactly the kind of state
//! this project keeps refusing to leave behind.
//!
//! # Afterwards
//!
//! However it ends, the loop lets go of the control in the same cycle. If the
//! plan drives it, its curve takes it over at once; if nothing does, it goes
//! back to the board (F-006, AGENTS.md rule 1). A calibration that finished
//! stores what it measured with the control, through the same check, backup
//! and atomic write as any `config.put` - and that change is what re-plans the
//! loop, so a curve in rpm that was waiting for a calibration starts on the
//! next cycle.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hwcockpit_engine::Readings;
use hwcockpit_engine::calibration::{Abort, Calibration, Profile, Settings as Procedure, Step};
use hwcockpit_engine::identify::{self, Identification};
use hwcockpit_engine::model::{ControlId, Duty, SensorId, SensorValue, Step as Elapsed};
use hwcockpit_engine::proof::{self, Proof};
use hwcockpit_ipc::{
    CalibrationProgress, CalibrationState, IdentifyProgress, IdentifyState, ProofProgress,
    ProofState,
};
use tracing::{debug, info, warn};

use crate::machine::Shared;
use crate::proving::{self, Ending, Notes, Witness};
use crate::settings::Settings;

/// How long a lease lasts without a word from its session (`ipc.md`, 7).
pub(crate) const LEASE: Duration = Duration::from_secs(10);

/// One calibration, from the request until the loop lets go of it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Run {
    /// The control being measured.
    pub(crate) control: ControlId,
    /// The speed sensor that says what the fan is doing.
    pub(crate) tachometer: SensorId,
    /// How it is measured: the steps, how long each is held, how long the
    /// whole may take. The default for a request; a test holds each step
    /// for milliseconds rather than seconds, as an identification's
    /// [`Probe::settings`] does.
    pub(crate) procedure: Procedure,
    /// The session holding the lease.
    pub(crate) session: u64,
    /// The account behind it, for the configuration change at the end.
    pub(crate) by: String,
}

/// One identification (ADR-0016), from the request until the loop lets go of
/// it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Probe {
    /// The control whose fan is to be found.
    pub(crate) control: ControlId,
    /// Every speed sensor to watch.
    pub(crate) sensors: Vec<SensorId>,
    /// The two duties and how long each is held.
    pub(crate) settings: identify::Settings,
    /// The session holding the lease.
    pub(crate) session: u64,
}

/// One proof run (ADR-0173), from the request until the loop lets go of
/// it.
#[derive(Debug, Clone)]
pub(crate) struct Trial {
    /// The output the chip is proved with.
    pub(crate) control: ControlId,
    /// The speed sensor its fan is measured by.
    pub(crate) tachometer: SensorId,
    /// Where it is driven to (`proof::target`, `proof::away_from`).
    pub(crate) duty: Duty,
    /// Where it stood when the run was asked for, where that is known: a
    /// graphics card's cooler (ADR-0188), whose duty is measured against it:
    /// the speed has to rise where the duty is above it. `None` for a chip's
    /// output and a USB device's, measured as `proof::target` drives them.
    pub(crate) standing: Option<f32>,
    /// How long each part lasts and what counts; shorter in a test.
    pub(crate) settings: proof::Settings,
    /// The session holding the lease.
    pub(crate) session: u64,
    /// What the run knows of the machine, for its record and its lift.
    pub(crate) witness: Witness,
}

impl PartialEq for Trial {
    /// The same output, sensor, duty and session: what a test compares. The
    /// witness carries a shared registry, which is not a value.
    fn eq(&self, other: &Self) -> bool {
        self.control == other.control
            && self.tachometer == other.tachometer
            && self.duty == other.duty
            && self.session == other.session
    }
}

/// What a session asked the bench to do.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Job {
    /// Measure a fan (F-004).
    Calibrate(Run),
    /// Find the speed sensor a fan is on (F-003, ADR-0016).
    Identify(Probe),
    /// Prove the chip on this machine (ADR-0173).
    Prove(Box<Trial>),
}

impl Job {
    /// The control it drives.
    pub(crate) fn control(&self) -> &ControlId {
        match self {
            Self::Calibrate(run) => &run.control,
            Self::Identify(probe) => &probe.control,
            Self::Prove(trial) => &trial.control,
        }
    }

    /// The session holding its lease.
    fn session(&self) -> u64 {
        match self {
            Self::Calibrate(run) => run.session,
            Self::Identify(probe) => probe.session,
            Self::Prove(trial) => trial.session,
        }
    }

    /// Which kind it is.
    fn kind(&self) -> Kind {
        match self {
            Self::Calibrate(_) => Kind::Calibration,
            Self::Identify(_) => Kind::Identification,
            Self::Prove(_) => Kind::Proof,
        }
    }
}

/// The two kinds of job - what `calibration.cancel` and `identify.cancel`
/// each may stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A calibration.
    Calibration,
    /// An identification.
    Identification,
    /// A proof run.
    Proof,
}

/// News of the job on the bench, as it goes out over the protocol.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum News {
    /// `calibration.progress`.
    Calibration(CalibrationProgress),
    /// `identify.progress`.
    Identification(IdentifyProgress),
    /// `proof.progress`.
    Proof(ProofProgress),
}

impl From<CalibrationProgress> for News {
    fn from(progress: CalibrationProgress) -> Self {
        Self::Calibration(progress)
    }
}

impl From<IdentifyProgress> for News {
    fn from(progress: IdentifyProgress) -> Self {
        Self::Identification(progress)
    }
}

impl From<ProofProgress> for News {
    fn from(progress: ProofProgress) -> Self {
        Self::Proof(progress)
    }
}

impl News {
    /// The aborted news of a job of this kind.
    fn aborted(kind: Kind, control: &ControlId, problem: &str) -> Self {
        match kind {
            Kind::Calibration => Self::Calibration(CalibrationProgress {
                control: control.as_str().to_owned(),
                state: CalibrationState::Aborted,
                problem: Some(problem.to_owned()),
                ..CalibrationProgress::default()
            }),
            Kind::Identification => Self::Identification(IdentifyProgress {
                control: control.as_str().to_owned(),
                state: IdentifyState::Aborted,
                problem: Some(problem.to_owned()),
                ..IdentifyProgress::default()
            }),
            Kind::Proof => Self::Proof(ProofProgress {
                control: control.as_str().to_owned(),
                state: ProofState::Aborted,
                problem: Some(problem.to_owned()),
                ..ProofProgress::default()
            }),
        }
    }
}

/// Why a calibration was stopped from outside.
///
/// Language-neutral codes, because they travel in `calibration.progress`
/// and the window translates them (NF-012).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stop {
    /// Somebody sent `calibration.cancel`.
    Cancelled,
    /// The session said nothing for longer than [`LEASE`].
    LeaseExpired,
    /// The connection of the session dropped.
    Disconnected,
}

impl Stop {
    /// The code that goes out over the protocol.
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::LeaseExpired => "lease_expired",
            Self::Disconnected => "disconnected",
        }
    }
}

/// What the loop should do about the bench, this cycle.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Next {
    /// Nothing is asked for.
    Idle,
    /// Start this one.
    Start(Job),
    /// Carry on with the one that is running.
    Continue,
    /// Stop the one that is running, for this reason.
    Stop(Stop),
}

/// Whether a request was taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Claim {
    /// It will start at the top of the next cycle.
    Taken,
    /// Another job is under way, on that control.
    Busy(ControlId),
}

#[derive(Debug, Default)]
struct Board {
    /// The job asked for or running, if there is one.
    run: Option<Held>,
    /// Bumped with every piece of news, so a connection can tell there is some.
    seq: u64,
    /// The most recent news, as it goes out over the protocol.
    news: Option<News>,
    /// Every piece of news in the order it was given, for a test that has
    /// to see each one. A connection is told the latest when it asks; in a
    /// test whose loop turns every millisecond, a part that lasts one cycle
    /// is gone before a watcher that was not scheduled in time asks.
    #[cfg(test)]
    told: Vec<News>,
}

impl Board {
    /// The loop has news: the latest from now on, under a new number.
    fn tell(&mut self, news: News) {
        self.seq = self.seq.wrapping_add(1);
        #[cfg(test)]
        self.told.push(news.clone());
        self.news = Some(news);
    }
}

#[derive(Debug)]
struct Held {
    job: Job,
    /// When the lease runs out unless the session says something.
    lease_until: Instant,
    /// Whether the loop has picked it up.
    started: bool,
    /// Why it should stop, once somebody has said so.
    stop: Option<Stop>,
}

/// The desk the protocol and the loop share.
#[derive(Debug, Clone, Default)]
pub(crate) struct Desk(Arc<Mutex<Board>>);

impl Desk {
    /// Nothing asked for yet.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// A session asks for a calibration.
    pub(crate) fn request(&self, run: Run, now: Instant) -> Claim {
        self.request_job(Job::Calibrate(run), now)
    }

    /// A session asks for a job - refused while another one, of either kind,
    /// holds the bench.
    pub(crate) fn request_job(&self, job: Job, now: Instant) -> Claim {
        let mut board = self.lock();
        if let Some(held) = &board.run {
            return Claim::Busy(held.job.control().clone());
        }
        board.run = Some(Held {
            job,
            lease_until: now + LEASE,
            started: false,
            stop: None,
        });
        Claim::Taken
    }

    /// A session said something, so whatever it holds lives on.
    ///
    /// Any request counts, not only `session.ping`: a window that is busy
    /// asking for things is plainly still there.
    pub(crate) fn renew(&self, session: u64, now: Instant) {
        let mut board = self.lock();
        if let Some(held) = board.run.as_mut()
            && held.job.session() == session
        {
            held.lease_until = now + LEASE;
        }
    }

    /// Asks the running job of this kind to stop. True if there was one.
    ///
    /// Any session with the right to operate may do this, not only the one
    /// that started it. A second window that sees a fan ramping and wants it
    /// to stop is a reason to stop it; ownership is not a reason to refuse.
    /// The kind has to match: `calibration.cancel` does not stop an
    /// identification somebody else is watching, nor the other way round.
    pub(crate) fn cancel(&self, kind: Kind) -> bool {
        let mut board = self.lock();
        match board.run.as_mut() {
            Some(held) if held.job.kind() == kind => {
                held.stop.get_or_insert(Stop::Cancelled);
                true
            }
            _ => false,
        }
    }

    /// A session is gone, and with it its lease.
    pub(crate) fn disconnected(&self, session: u64) {
        let mut board = self.lock();
        if let Some(held) = board.run.as_mut()
            && held.job.session() == session
        {
            held.stop.get_or_insert(Stop::Disconnected);
        }
    }

    /// The loop asks what to do this cycle.
    ///
    /// A request that is stopped before the loop ever picked it up is simply
    /// dropped: nothing was written, so there is nothing to undo.
    pub(crate) fn next(&self, now: Instant) -> Next {
        let mut board = self.lock();
        let Some(held) = board.run.as_mut() else {
            return Next::Idle;
        };
        if held.stop.is_none() && now > held.lease_until {
            held.stop = Some(Stop::LeaseExpired);
        }
        match (held.started, held.stop) {
            (false, Some(_)) => {
                board.run = None;
                Next::Idle
            }
            (false, None) => {
                held.started = true;
                Next::Start(held.job.clone())
            }
            (true, Some(reason)) => Next::Stop(reason),
            (true, None) => Next::Continue,
        }
    }

    /// The loop reports how it is going.
    pub(crate) fn report(&self, news: impl Into<News>) {
        self.lock().tell(news.into());
    }

    /// The loop is done with the job, however it ended.
    pub(crate) fn finish(&self, news: impl Into<News>) {
        let mut board = self.lock();
        board.run = None;
        board.tell(news.into());
    }

    /// Frees a job the loop has no record of: nothing was written for it
    /// there, so all that is left is to say it ended.
    fn lost(&self) {
        let mut board = self.lock();
        if let Some(held) = board.run.take() {
            board.tell(News::aborted(held.job.kind(), held.job.control(), "lost"));
        }
    }

    /// The latest news, if the connection has not passed this one on already.
    ///
    /// The number decides before the news is cloned, and under the same lock.
    /// A connection asks fifty times a second and there is a calibration to
    /// report on perhaps once a week, so the copy was nearly always made for
    /// nothing.
    ///
    /// `None` means "nothing new", which is also what an unchanged number
    /// with news already sent means - the two are the same answer to the
    /// caller, and the caller does not have to know which it was.
    pub(crate) fn news_after(&self, told: u64) -> Option<(u64, Option<News>)> {
        let board = self.lock();
        if board.seq == told {
            return None;
        }
        Some((board.seq, board.news.clone()))
    }

    /// Which number the news stands at, without copying it.
    ///
    /// What a session starts from: a window that opens is told what happens
    /// from now on, not how a calibration ended an hour ago.
    pub(crate) fn seq(&self) -> u64 {
        self.lock().seq
    }

    /// The latest news and its number, for a connection to pass on.
    #[cfg(test)]
    pub(crate) fn news(&self) -> (u64, Option<News>) {
        let board = self.lock();
        (board.seq, board.news.clone())
    }

    /// Every piece of news given so far, in order.
    #[cfg(test)]
    pub(crate) fn told(&self) -> Vec<News> {
        self.lock().told.clone()
    }

    /// Whether a job is asked for or running.
    #[cfg(test)]
    pub(crate) fn busy(&self) -> bool {
        self.lock().run.is_some()
    }

    fn lock(&self) -> MutexGuard<'_, Board> {
        // A plain value behind the lock, nothing halfway through changing:
        // a panic elsewhere is no reason to stop answering (rule 5).
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The loop's side of the desk: the job it is carrying out.
#[derive(Debug)]
pub(crate) struct Bench {
    desk: Desk,
    measuring: Option<Measuring>,
}

#[derive(Debug)]
struct Measuring {
    job: Job,
    work: Work,
}

/// The procedure a job runs.
#[derive(Debug)]
enum Work {
    Calibration(Calibration),
    Identification(Identification),
    Proof(Box<Proving>),
}

/// A proof run in progress, and what it has noted for its record.
#[derive(Debug)]
struct Proving {
    proof: Proof,
    notes: Notes,
}

/// What the emergency rule, and what answers like it, says to the bench this
/// cycle.
///
/// The bench's output is left out of what the regulator decides - two
/// writers to one fan would measure neither - and so out of the hand-back
/// of ADR-0223 as well: once the rule has had no source for its grace
/// time every other output is with its firmware, and a calibration on its
/// way down to a standstill went on, with nothing left to stop it in the
/// heat. It ends then as at the rule taking hold, with a code of its own.
/// The same while a pump or the processor's
/// fan stands although it is driven, and every other output runs at full
/// for it (ADR-0255): a fan held low on the bench is the one output not
/// carrying the heat away (decided on 2026-11-20).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Guard {
    /// None of the three below: the rule is armed and read, or there is
    /// none (ADR-0020), and nothing stands that should turn.
    Standing,
    /// The rule is in force ([`Abort::Emergency`] and its kin in the
    /// identification and the proof).
    Emergency,
    /// A pump or the processor's fan stands although it is driven, and the
    /// regulator runs every other output at full for it
    /// (`Regulator::stall_full`, ADR-0255): the job ends with [`STALL_FULL`].
    StallFull,
    /// The rule has had no source for its grace time, and every output it
    /// stands behind is handed back (`Regulator::yielded`, ADR-0223):
    /// the job ends with [`SOURCE_LOST`].
    SourceLost,
}

impl Guard {
    /// The guard of a cycle in which the rule was in force or not, every
    /// output ran at full for a standing pump or processor fan or not, and
    /// the regulator had handed every output back for want of a source or
    /// not.
    ///
    /// In the order the regulator decides them (`Regulator::tick`): the rule
    /// in force first - it is the stronger reason, and the regulator still
    /// says it yielded for the grace time it takes to take the outputs over
    /// again -, then the standing pump, whose full speed goes over the
    /// hand-back for want of a source as the rule's does.
    pub(crate) fn of(emergency: bool, stall_full: bool, yielded: bool) -> Self {
        if emergency {
            Self::Emergency
        } else if stall_full {
            Self::StallFull
        } else if yielded {
            Self::SourceLost
        } else {
            Self::Standing
        }
    }
}

/// The code a job ends with when the emergency rule has had no source for
/// its grace time ([`Guard::SourceLost`]).
pub(crate) const SOURCE_LOST: &str = "source_lost";

/// The code a job ends with while a pump or the processor's fan stands
/// although it is driven, and every other output runs at full for it
/// ([`Guard::StallFull`], ADR-0255) - the frame's reason for that full speed.
pub(crate) const STALL_FULL: &str = "stall_full";

/// What calibrating did this cycle.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Turn {
    /// Nothing is being calibrated.
    Idle,
    /// This duty went to this control, for this reason as the frame names
    /// it: `calibration` or `proof`. The regulator leaves it alone for the
    /// cycle: two writers to one fan would measure neither.
    Applied(ControlId, Duty, &'static str),
    /// The control is on the bench and nothing is written to it this cycle:
    /// a proof run watching the board regulate it (ADR-0173).
    Held(ControlId),
    /// The calibration let go of this control. Whoever drives it now takes
    /// over - its curve, or the board if nothing does.
    Released(ControlId),
    /// A proof run passed and let go of this control: as [`Turn::Released`],
    /// and the chip is proven on this machine - which the backend says only
    /// when it lists its outputs again (ADR-0173).
    Proven(ControlId),
}

impl Turn {
    /// The control and the duty written to it this cycle, with the reason,
    /// if one was.
    pub(crate) fn applied(&self) -> Option<(ControlId, Duty, &'static str)> {
        match self {
            Self::Applied(control, duty, reason) => Some((control.clone(), *duty, reason)),
            Self::Idle | Self::Held(_) | Self::Released(_) | Self::Proven(_) => None,
        }
    }
}

impl Bench {
    /// A bench working off this desk.
    pub(crate) fn new(desk: Desk) -> Self {
        Self {
            desk,
            measuring: None,
        }
    }

    /// The control being measured, which nothing else may write meanwhile.
    pub(crate) fn control(&self) -> Option<&ControlId> {
        self.measuring
            .as_ref()
            .map(|measuring| measuring.job.control())
    }

    /// One cycle of the bench.
    ///
    /// `guard` is the regulator's verdict from this cycle: a calibration
    /// runs a fan slowly, and a machine at its limit is the one place that
    /// must not happen (`security-model.md`). An identification holds one
    /// at a lower duty, and stops for the same reason - as every job does
    /// while a pump or the processor's fan stands and every other output
    /// runs at full for it, and once the rule has had no source for its
    /// grace time ([`Guard`]).
    ///
    /// `elapsed` is how long the pass before stood for, which is how long the
    /// last duty was held.
    pub(crate) fn step(
        &mut self,
        machine: &Shared,
        settings: &Settings,
        readings: &Readings,
        (guard, elapsed): (Guard, Elapsed),
        now: Instant,
    ) -> Turn {
        match self.desk.next(now) {
            Next::Idle => return Turn::Idle,
            Next::Start(job) => self.begin(job),
            Next::Continue => {}
            Next::Stop(reason) => {
                info!(
                    control = self.control().map_or("", ControlId::as_str),
                    reason = reason.code(),
                    "stopped from outside"
                );
                return self.end(reason.code());
            }
        }

        let Some(measuring) = self.measuring.as_ref() else {
            // The desk has one running and this side has none. Nothing was
            // written for it here, so all there is to do is to free the desk
            // rather than leave it busy for ever.
            self.desk.lost();
            return Turn::Idle;
        };
        if guard == Guard::SourceLost {
            warn!(
                control = measuring.job.control().as_str(),
                kind = ?measuring.job.kind(),
                "stopped - the emergency rule has had no source for its grace time"
            );
            return self.end(SOURCE_LOST);
        }
        // Before a job's own step, as for a lost source: its procedure knows
        // the emergency and nothing of a standing pump (ADR-0255). The output
        // goes to the regulator in this cycle, which runs it at full with
        // every other.
        if guard == Guard::StallFull {
            warn!(
                control = measuring.job.control().as_str(),
                kind = ?measuring.job.kind(),
                "stopped - a pump or the processor's fan stands, and every output runs at full"
            );
            return self.end(STALL_FULL);
        }
        let emergency = guard == Guard::Emergency;
        match &measuring.work {
            Work::Calibration(_) => {
                self.calibrate(machine, settings, readings, (emergency, elapsed))
            }
            Work::Identification(_) => self.identify(machine, readings, (emergency, elapsed)),
            Work::Proof(_) => self.prove(machine, readings, (emergency, elapsed)),
        }
    }

    /// Takes up a job the desk handed over.
    fn begin(&mut self, job: Job) {
        let work = match &job {
            Job::Calibrate(run) => {
                info!(
                    control = run.control.as_str(),
                    measured_by = run.tachometer.as_str(),
                    session = run.session,
                    "calibration starting"
                );
                Work::Calibration(Calibration::start(
                    run.control.clone(),
                    run.tachometer.clone(),
                    run.procedure.clone(),
                ))
            }
            Job::Identify(probe) => {
                info!(
                    control = probe.control.as_str(),
                    watching = probe.sensors.len(),
                    high = probe.settings.high.percent(),
                    low = probe.settings.low.percent(),
                    "identification starting"
                );
                Work::Identification(Identification::start(
                    probe.control.clone(),
                    probe.sensors.clone(),
                    probe.settings.clone(),
                ))
            }
            Job::Prove(trial) => {
                info!(
                    control = trial.control.as_str(),
                    measured_by = trial.tachometer.as_str(),
                    duty = trial.duty.percent(),
                    chip = trial.witness.model.as_str(),
                    "proof run starting"
                );
                // The one writer an NVIDIA card's cooler takes before its
                // model is proven (ADR-0177, ADR-0188): it is let go of when
                // the run ends, however it ends (`proof_ended`).
                trial.witness.proven.bench(Some(trial.control.as_str()));
                Work::Proof(Box::new(Proving {
                    proof: Proof::start_from(
                        trial.tachometer.clone(),
                        trial.duty,
                        trial.standing,
                        trial.settings.clone(),
                    ),
                    notes: Notes::default(),
                }))
            }
        };
        self.measuring = Some(Measuring { job, work });
    }

    /// One cycle of calibrating.
    fn calibrate(
        &mut self,
        machine: &Shared,
        settings: &Settings,
        readings: &Readings,
        (emergency, elapsed): (bool, Elapsed),
    ) -> Turn {
        let Some(Measuring {
            job: Job::Calibrate(run),
            work: Work::Calibration(procedure),
        }) = self.measuring.as_mut()
        else {
            return Turn::Idle;
        };
        let control = run.control.clone();
        let rpm = speed(readings, &run.tachometer);
        match procedure.tick(readings, emergency, elapsed) {
            Step::Apply(duty) => {
                // The pair a calibration is made of: the duty it asks for now,
                // and the speed the fan showed for the one before.
                debug!(
                    control = control.as_str(),
                    duty = duty.percent(),
                    rpm,
                    "calibration step"
                );
                if let Err(error) = machine.lock().write(&control, duty) {
                    warn!(
                        control = control.as_str(),
                        problem = %error,
                        "calibration stopped - the control cannot be written"
                    );
                    return self.end("write_failed");
                }
                self.desk.report(CalibrationProgress {
                    control: control.as_str().to_owned(),
                    state: CalibrationState::Running,
                    duty: Some(duty.percent()),
                    rpm,
                    ..CalibrationProgress::default()
                });
                Turn::Applied(control, duty, "calibration")
            }
            Step::Done(profile) => self.store(settings, &profile),
            Step::Abort(reason) => {
                warn!(control = control.as_str(), problem = %reason, "calibration stopped");
                self.end(abort_code(&reason))
            }
        }
    }

    /// One cycle of identifying (ADR-0016).
    ///
    /// Nothing is stored at the end: which sensor a fan is on becomes a
    /// pairing only when somebody confirms it.
    fn identify(
        &mut self,
        machine: &Shared,
        readings: &Readings,
        (emergency, elapsed): (bool, Elapsed),
    ) -> Turn {
        let Some(Measuring {
            work: Work::Identification(procedure),
            ..
        }) = self.measuring.as_mut()
        else {
            return Turn::Idle;
        };
        let control = procedure.control().clone();
        match procedure.tick(readings, emergency, elapsed) {
            identify::Step::Apply(duty) => {
                debug!(
                    control = control.as_str(),
                    duty = duty.percent(),
                    "identification step"
                );
                if let Err(error) = machine.lock().write(&control, duty) {
                    warn!(
                        control = control.as_str(),
                        problem = %error,
                        "identification stopped - the control cannot be written"
                    );
                    return self.end("write_failed");
                }
                self.desk.report(IdentifyProgress {
                    control: control.as_str().to_owned(),
                    state: IdentifyState::Running,
                    duty: Some(duty.percent()),
                    ..IdentifyProgress::default()
                });
                Turn::Applied(control, duty, "calibration")
            }
            identify::Step::Done(followers) => {
                info!(
                    control = control.as_str(),
                    followers = followers.len(),
                    first = followers
                        .first()
                        .map_or("", |follower| follower.sensor.as_str()),
                    "identification finished"
                );
                self.measuring = None;
                self.desk.finish(IdentifyProgress {
                    control: control.as_str().to_owned(),
                    state: IdentifyState::Done,
                    followers: Some(followers.iter().map(follower).collect()),
                    ..IdentifyProgress::default()
                });
                Turn::Released(control)
            }
            identify::Step::Abort(reason) => {
                warn!(control = control.as_str(), problem = %reason, "identification stopped");
                self.end(match reason {
                    identify::Abort::Emergency => "emergency",
                })
            }
        }
    }

    /// One cycle of a proof run (ADR-0173).
    ///
    /// Watched while the board has the output, driven, handed back here - the
    /// one job that hands back in the middle, because whether the bytes came
    /// home is what it proves - and watched again. Whatever way it ends, the
    /// record is written and the output is let go of; a run that passed
    /// proves the chip on this machine.
    fn prove(
        &mut self,
        machine: &Shared,
        readings: &Readings,
        (emergency, elapsed): (bool, Elapsed),
    ) -> Turn {
        let Some(Measuring {
            job: Job::Prove(trial),
            work: Work::Proof(proving),
        }) = self.measuring.as_mut()
        else {
            return Turn::Idle;
        };
        let control = trial.control.clone();
        let rpm = speed(readings, &trial.tachometer);
        match proving.proof.tick(readings, emergency, elapsed) {
            proof::Step::Watch => {
                let part = if proving.notes.saved.is_some() {
                    "returning"
                } else {
                    "before"
                };
                self.desk.report(ProofProgress {
                    control: control.as_str().to_owned(),
                    state: ProofState::Running,
                    part: Some(part.to_owned()),
                    rpm,
                    ..ProofProgress::default()
                });
                Turn::Held(control)
            }
            proof::Step::Apply(duty) => {
                let written = machine.lock().write(&control, duty);
                if let Err(crate::restore::DriveError::Backend(
                    hwcockpit_engine::backend::BackendError::Busy(waiting),
                )) = &written
                {
                    // Not yet, rather than not at all: a graphics card's
                    // cooler is saved as its writer last read it, and the
                    // writer may not have read it yet (ADR-0188). Written at
                    // the next cycle; the driven speed is measured only once
                    // the duty has settled, and a duty that never arrives is
                    // a speed that did not follow.
                    debug!(
                        control = control.as_str(),
                        waiting = waiting.as_str(),
                        "proof run waits to take the output over"
                    );
                    return Turn::Held(control);
                }
                if let Err(error) = written {
                    warn!(
                        control = control.as_str(),
                        problem = %error,
                        "proof run stopped - the output cannot be written"
                    );
                    return self.proof_ended(&Ending::Stopped("write_failed".to_owned()));
                }
                if proving.notes.saved.is_none() {
                    proving.notes.saved = machine.lock().saved_state(&control);
                }
                self.desk.report(ProofProgress {
                    control: control.as_str().to_owned(),
                    state: ProofState::Running,
                    part: Some("driven".to_owned()),
                    duty: Some(duty.percent()),
                    rpm,
                    ..ProofProgress::default()
                });
                Turn::Applied(control, duty, "proof")
            }
            proof::Step::HandBack => {
                // Not said while the backend has not had its answer yet - a
                // graphics card's writer confirms a round or two later
                // (ADR-0176) -: the run asks again next cycle, and gives up
                // after `proof::Settings::return_within`.
                if let Some(found) = Self::hand_back_and_check(machine, &control, proving) {
                    proving.proof.handed_back(found);
                }
                self.desk.report(ProofProgress {
                    control: control.as_str().to_owned(),
                    state: ProofState::Running,
                    part: Some("handing_back".to_owned()),
                    rpm,
                    ..ProofProgress::default()
                });
                Turn::Held(control)
            }
            proof::Step::Done(outcome) => self.proof_ended(&Ending::Passed(outcome)),
            proof::Step::Abort(reason) => {
                warn!(control = control.as_str(), problem = %reason, "proof run failed");
                self.proof_ended(&Ending::Failed(reason))
            }
        }
    }

    /// Hands the output back and asks whether every byte the hand-back puts
    /// back is in its register again. A check that cannot be made counts as
    /// one that failed, and the record says why.
    ///
    /// `None` while the backend says the hand-back is under way and not
    /// confirmed yet (`BackendError::Pending`): a graphics card's cooler is
    /// handed back by its writer, and confirmed once the card reports what
    /// it was found with (ADR-0176, ADR-0188). Asked again - the hand-back
    /// asked again changes nothing - until it answers, or the proof gives up.
    /// The same where the hand-back itself answers that it is not confirmed
    /// yet: a USB device's writer that has not confirmed inside its wait
    /// goes on with it (ADR-0236), and asking again asks for the same.
    fn hand_back_and_check(
        machine: &Shared,
        control: &ControlId,
        proving: &mut Proving,
    ) -> Option<bool> {
        let Some(saved) = proving.notes.saved.clone() else {
            proving.notes.unchecked = Some("no saved state to compare with".to_owned());
            return Some(false);
        };
        let mut machine = machine.lock();
        match machine.restore(control) {
            Ok(()) => {}
            Err(crate::restore::DriveError::Backend(
                hwcockpit_engine::backend::BackendError::Pending(waiting),
            )) => {
                proving.notes.unchecked = Some(waiting);
                return None;
            }
            Err(error) => {
                proving.notes.unchecked = Some(format!("the hand-back failed: {error}"));
                return Some(false);
            }
        }
        match machine.as_found(control, &saved) {
            Ok(found) => {
                proving.notes.unchecked = None;
                info!(
                    control = control.as_str(),
                    as_found = found,
                    "proof run handed back"
                );
                Some(found)
            }
            Err(hwcockpit_engine::backend::BackendError::Pending(waiting)) => {
                // Kept for the record, should the run give up waiting.
                proving.notes.unchecked = Some(waiting);
                None
            }
            Err(error) => {
                proving.notes.unchecked = Some(error.to_string());
                Some(false)
            }
        }
    }

    /// Ends a proof run: writes its record, proves the chip where it passed,
    /// and lets go of the output.
    fn proof_ended(&mut self, ending: &Ending) -> Turn {
        let Some(Measuring {
            job: Job::Prove(trial),
            work: Work::Proof(proving),
        }) = self.measuring.take()
        else {
            return Turn::Idle;
        };
        trial.witness.proven.bench(None);
        let now = std::time::SystemTime::now();
        let record = proving::record(
            &trial.witness,
            (&trial.control, &trial.tachometer, trial.duty),
            &proving.notes,
            ending,
            now,
        );
        let record_file = proving::keep(&record, &trial.witness, now);
        let mut news = ProofProgress {
            control: trial.control.as_str().to_owned(),
            record: Some(record),
            record_file,
            ..ProofProgress::default()
        };
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a fan speed fits a float of either width"
        )]
        match ending {
            Ending::Passed(outcome) => {
                news.state = ProofState::Done;
                news.duty = Some(outcome.duty.percent());
                news.before_rpm = Some(outcome.before_rpm as f32);
                news.wobble_rpm = Some(outcome.wobble_rpm as f32);
                news.driven_rpm = Some(outcome.driven_rpm as f32);
                news.after_rpm = Some(outcome.after_rpm as f32);
                if !proving::lift(&trial.witness, &trial.control, now) {
                    news.state = ProofState::Aborted;
                    news.problem = Some("not_stored".to_owned());
                }
            }
            Ending::Failed(abort) => {
                news.state = ProofState::Aborted;
                news.problem = Some(proof_code(abort).to_owned());
                if let proof::Abort::DidNotMove { before, driven } = abort {
                    news.before_rpm = Some(*before as f32);
                    news.driven_rpm = Some(*driven as f32);
                }
            }
            Ending::Stopped(code) => {
                news.state = ProofState::Aborted;
                news.problem = Some(code.clone());
            }
        }
        let proven = news.state == ProofState::Done;
        self.desk.finish(news);
        if proven {
            Turn::Proven(trial.control)
        } else {
            Turn::Released(trial.control)
        }
    }

    /// Ends a calibration whose control somebody else has already handed
    /// back: the service's own stop, or a suspend.
    ///
    /// Nothing is written here. What this adds is the news, so a window
    /// waiting for the result is told there will not be one.
    pub(crate) fn abandon(&mut self, problem: &str) {
        if let Some(control) = self.control() {
            info!(
                control = control.as_str(),
                reason = problem,
                "abandoned - the control has been handed back already"
            );
            self.end(problem);
        }
    }

    /// Stores what was measured with the control, then lets go of it.
    ///
    /// The pairing goes with it (F-003): the sensor the fan was measured by
    /// followed it from full speed down to a standstill and back, which is
    /// more than anybody's choice or any candidate can show. So a successful
    /// measurement pairs the control with that sensor, in the same change as
    /// its curve - a pairing made earlier with another sensor included, since
    /// the curve stored now belongs to this one.
    ///
    /// The start and stop it measured go into the control's parameters in the
    /// same change (ADR-0113), replacing whatever stood there: the
    /// engine applies the parameters and never the calibration (`parameters`
    /// in `hwcockpit-engine/src/plan.rs`), and a measurement that changed
    /// nothing the engine applies would be half used. A value written by hand
    /// gives way too - this is a new measurement of the same fan.
    ///
    /// A result that cannot be stored is reported as a calibration that did
    /// not finish. Announcing numbers that are not in the configuration would
    /// leave a window showing a calibration the service does not have.
    ///
    /// **This one write stays on the control loop,** and that is a decision
    /// rather than an oversight. The loop's writes are to go to
    /// a writing thread, and the places do (`write_down_places`);
    /// this one cannot follow them, because the sentence above is what it
    /// would cost - the answer to the client is built from whether the store
    /// succeeded, so handing the store away means announcing the calibration
    /// before it is stored, or holding the announcement until a thread says
    /// so. What it costs to keep it here is one delayed pass at the end of a
    /// procedure that has just spent a minute driving a fan through a ramp.
    fn store(&mut self, settings: &Settings, profile: &Profile) -> Turn {
        let Some(Measuring {
            job:
                Job::Calibrate(Run {
                    control,
                    tachometer,
                    by,
                    ..
                }),
            ..
        }) = self.measuring.take()
        else {
            return Turn::Idle;
        };
        let result = stored(profile);

        let key = control.as_str().to_owned();
        let kept = result.clone();
        let paired = tachometer.as_str().to_owned();
        let mut before = None;
        let stored = settings
            .writable()
            .map_err(crate::settings::PutError::from)
            .and_then(|writable| {
                writable.amend(&by, |config| {
                    let entry = config.controls.entry(key).or_default();
                    // Both or neither: the check of the file keeps
                    // `stop <= start`, which the measurement holds already.
                    entry.params.start = Some(kept.start);
                    entry.params.stop = Some(kept.stop);
                    entry.calibration = Some(kept);
                    before = entry.paired_sensor.replace(paired);
                })
            });
        match stored {
            Ok(revision) => {
                if before.as_deref() != Some(tachometer.as_str()) {
                    info!(
                        control = control.as_str(),
                        sensor = tachometer.as_str(),
                        before = before.as_deref().unwrap_or("none"),
                        "paired with the sensor it was measured by"
                    );
                }
                info!(
                    control = control.as_str(),
                    start = result.start,
                    stop = result.stop,
                    rpm_min = result.rpm_min,
                    rpm_max = result.rpm_max,
                    points = result.table.len(),
                    revision,
                    "calibration finished and stored"
                );
                self.desk.finish(CalibrationProgress {
                    control: control.as_str().to_owned(),
                    state: CalibrationState::Done,
                    result: Some(result),
                    ..CalibrationProgress::default()
                });
            }
            Err(problem) => {
                warn!(
                    control = control.as_str(),
                    problem = %problem,
                    "calibration finished, but what it measured cannot be stored"
                );
                self.desk.finish(CalibrationProgress {
                    control: control.as_str().to_owned(),
                    state: CalibrationState::Aborted,
                    problem: Some("not_stored".to_owned()),
                    ..CalibrationProgress::default()
                });
            }
        }
        Turn::Released(control)
    }

    /// Ends the job without a result and lets go of the control.
    fn end(&mut self, problem: &str) -> Turn {
        if matches!(
            self.measuring.as_ref(),
            Some(Measuring {
                work: Work::Proof(_),
                ..
            })
        ) {
            return self.proof_ended(&Ending::Stopped(problem.to_owned()));
        }
        let Some(measuring) = self.measuring.take() else {
            return Turn::Idle;
        };
        let control = measuring.job.control().clone();
        self.desk
            .finish(News::aborted(measuring.job.kind(), &control, problem));
        Turn::Released(control)
    }
}

/// A follower as it goes out over the protocol.
fn follower(follower: &identify::Follower) -> hwcockpit_ipc::Follower {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a fan speed fits a float of either width"
    )]
    hwcockpit_ipc::Follower {
        sensor: follower.sensor.as_str().to_owned(),
        rpm_high: follower.high_rpm as f32,
        rpm_low: follower.low_rpm as f32,
    }
}

/// The speed a tachometer read this cycle, if it read one.
fn speed(readings: &Readings, tachometer: &SensorId) -> Option<f32> {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a fan speed fits a float of either width"
    )]
    readings
        .get(tachometer)
        .and_then(SensorValue::as_valid)
        .map(|rpm| rpm as f32)
}

/// Why a proof run failed, as a language-neutral code (NF-012).
fn proof_code(reason: &proof::Abort) -> &'static str {
    match reason {
        proof::Abort::Emergency => "emergency",
        proof::Abort::NoSpeed => "no_speed_reading",
        proof::Abort::DidNotMove { .. } => "did_not_move",
        proof::Abort::NotAsFound => "not_as_found",
        proof::Abort::DidNotReturn { .. } => "did_not_return",
    }
}

/// Why the procedure gave up, as a language-neutral code (NF-012).
fn abort_code(reason: &Abort) -> &'static str {
    match reason {
        Abort::NoSpeedReading => "no_speed_reading",
        Abort::NeverTurned => "never_turned",
        Abort::Emergency => "emergency",
        Abort::OutOfBudget { .. } => "out_of_budget",
        Abort::DoesNotFollow { .. } => "does_not_follow",
    }
}

/// What was measured, in the shape the configuration stores (F-004).
///
/// The procedure reports what it saw. The configuration asks for more than
/// that: duties that rise from point to point and speeds that never fall as
/// they do, because that is what turning a speed into a duty walks along
/// (`hwcockpit_config::check`). A real tachometer is noisy enough to read a
/// few revolutions less at the next step up, so this is where the two meet:
///
/// - duties are rounded to a tenth, and a point whose duty does not rise
///   after rounding is dropped;
/// - each speed is lifted to the fastest one below it - a dip is a reading,
///   not a fan that slows down when it is given more;
/// - the speeds at either end are kept consistent with the table.
pub(crate) fn stored(profile: &Profile) -> hwcockpit_config::Calibration {
    let mut table: Vec<(f32, u32)> = Vec::with_capacity(profile.points.len());
    let mut fastest = 0;
    for &(duty, rpm) in &profile.points {
        let duty = tenth(duty);
        if table.last().is_some_and(|&(below, _)| duty <= below) {
            continue;
        }
        fastest = fastest.max(rpm);
        table.push((duty, fastest));
    }

    let rpm_max = profile.max_rpm.max(fastest);
    let start = tenth(profile.start_percent);
    hwcockpit_config::Calibration {
        start,
        stop: tenth(profile.stop_percent).min(start),
        rpm_min: profile.min_rpm.min(rpm_max),
        rpm_max,
        table,
    }
}

/// A duty rounded to a tenth of a per cent, which is finer than any fan can
/// tell apart and short enough to read in the file.
fn tenth(percent: f32) -> f32 {
    (percent * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The news of a job that ended from outside names its control, says
    /// aborted and why - for each kind (found by `cargo mutants` on
    /// 2026-10-25: the window was told nothing of which output, or why).
    #[test]
    fn an_aborted_job_s_news_names_its_control_and_why() {
        let control = ControlId::new("mock/board/control/1").expect("id");
        let News::Calibration(calibration) =
            News::aborted(Kind::Calibration, &control, "lease_expired")
        else {
            panic!("calibration news");
        };
        assert_eq!(calibration.control, control.as_str());
        assert_eq!(calibration.state, CalibrationState::Aborted);
        assert_eq!(calibration.problem.as_deref(), Some("lease_expired"));

        let News::Identification(identification) =
            News::aborted(Kind::Identification, &control, "disconnected")
        else {
            panic!("identification news");
        };
        assert_eq!(identification.control, control.as_str());
        assert_eq!(identification.state, IdentifyState::Aborted);
        assert_eq!(identification.problem.as_deref(), Some("disconnected"));

        let News::Proof(proof) = News::aborted(Kind::Proof, &control, "cancelled") else {
            panic!("proof news");
        };
        assert_eq!(proof.control, control.as_str());
        assert_eq!(proof.state, ProofState::Aborted);
        assert_eq!(proof.problem.as_deref(), Some("cancelled"));
    }

    /// The rule in force is the guard, whatever the hand-back says;
    /// without it a hand-back for want of a source is, and only then.
    #[test]
    fn the_rule_in_force_outweighs_a_lost_source() {
        assert_eq!(Guard::of(true, false, true), Guard::Emergency);
        assert_eq!(Guard::of(true, false, false), Guard::Emergency);
        assert_eq!(Guard::of(false, false, true), Guard::SourceLost);
        assert_eq!(Guard::of(false, false, false), Guard::Standing);
        assert_eq!(SOURCE_LOST, "source_lost");
    }

    /// Decided on 2026-11-20: every output at full for a standing pump or
    /// processor fan guards the bench too (ADR-0255) - after the rule in
    /// force and before a lost source, as the regulator ranks them - and
    /// says the frame's reason for it.
    #[test]
    fn a_standing_pump_guards_the_bench_after_the_rule_and_before_a_lost_source() {
        assert_eq!(Guard::of(false, true, false), Guard::StallFull);
        assert_eq!(Guard::of(false, true, true), Guard::StallFull);
        assert_eq!(Guard::of(true, true, false), Guard::Emergency);
        assert_eq!(Guard::of(true, true, true), Guard::Emergency);
        assert_eq!(
            STALL_FULL,
            hwcockpit_engine::regulation::Reason::StallFull.code()
        );
    }

    /// Why a calibration gave up, as the codes the window and the command
    /// line translate (NF-012).
    #[test]
    fn a_calibration_s_reason_to_give_up_is_its_code() {
        assert_eq!(abort_code(&Abort::NoSpeedReading), "no_speed_reading");
        assert_eq!(abort_code(&Abort::NeverTurned), "never_turned");
        assert_eq!(abort_code(&Abort::Emergency), "emergency");
        assert_eq!(
            abort_code(&Abort::OutOfBudget { budget_s: 600 }),
            "out_of_budget"
        );
        assert_eq!(
            abort_code(&Abort::DoesNotFollow {
                slowest: 900,
                fastest: 920
            }),
            "does_not_follow"
        );
    }

    /// Only a turn that wrote names what it wrote; the others name nothing.
    #[test]
    fn a_turn_names_the_duty_it_wrote_and_only_that_one() {
        let control = ControlId::new("mock/board/control/1").expect("id");
        let duty = Duty::new(40.0);
        assert_eq!(
            Turn::Applied(control.clone(), duty, "calibration").applied(),
            Some((control.clone(), duty, "calibration"))
        );
        assert_eq!(Turn::Idle.applied(), None);
        assert_eq!(Turn::Held(control.clone()).applied(), None);
        assert_eq!(Turn::Released(control).applied(), None);
    }

    /// The number a session starts from is the news's number now, so that a
    /// window that opens is told what happens from then on.
    #[test]
    fn the_number_a_session_starts_from_is_the_news_s_now() {
        let now = Instant::now();
        let desk = Desk::new();
        assert_eq!(desk.seq(), desk.news().0);
        desk.request_job(Job::Identify(a_probe(1)), now);
        assert!(matches!(desk.next(now), Next::Start(_)));
        desk.lost();

        assert!(desk.seq() > 0);
        assert_eq!(desk.seq(), desk.news().0);
    }

    fn a_probe(session: u64) -> Probe {
        Probe {
            control: ControlId::new("mock/board/control/1").expect("id"),
            sensors: vec![SensorId::new("mock/board/fan/1").expect("id")],
            settings: identify::Settings::default(),
            session,
        }
    }

    /// Calibration and identification drive the same kind of thing, a fan,
    /// so the bench takes one of them at a time - either way round.
    #[test]
    fn a_calibration_and_an_identification_exclude_each_other() {
        let now = Instant::now();
        let desk = Desk::new();
        assert_eq!(desk.request(a_run(1), now), Claim::Taken);
        assert!(matches!(
            desk.request_job(Job::Identify(a_probe(2)), now),
            Claim::Busy(_)
        ));

        let desk = Desk::new();
        assert_eq!(
            desk.request_job(Job::Identify(a_probe(1)), now),
            Claim::Taken
        );
        assert!(matches!(desk.request(a_run(2), now), Claim::Busy(_)));
    }

    /// Each cancel stops its own kind only: a window cancelling its
    /// calibration must not end somebody else's identification.
    #[test]
    fn a_cancel_stops_only_its_own_kind() {
        let now = Instant::now();
        let desk = Desk::new();
        assert_eq!(
            desk.request_job(Job::Identify(a_probe(1)), now),
            Claim::Taken
        );
        assert!(matches!(desk.next(now), Next::Start(Job::Identify(_))));

        assert!(!desk.cancel(Kind::Calibration));
        assert_eq!(desk.next(now), Next::Continue);
        assert!(desk.cancel(Kind::Identification));
        assert_eq!(desk.next(now), Next::Stop(Stop::Cancelled));
    }

    /// A job the loop lost track of is freed with news of its own kind.
    #[test]
    fn a_lost_job_is_freed_with_news_of_its_kind() {
        let now = Instant::now();
        let desk = Desk::new();
        desk.request_job(Job::Identify(a_probe(1)), now);
        assert!(matches!(desk.next(now), Next::Start(_)));

        desk.lost();

        assert!(!desk.busy());
        assert!(matches!(
            desk.news().1,
            Some(News::Identification(IdentifyProgress {
                state: IdentifyState::Aborted,
                ..
            }))
        ));
    }

    fn a_run(session: u64) -> Run {
        Run {
            control: ControlId::new("mock/board/control/1").expect("id"),
            tachometer: SensorId::new("mock/board/fan/1").expect("id"),
            procedure: Procedure::default(),
            session,
            by: "PC\\Bediener".to_owned(),
        }
    }

    #[test]
    fn a_request_is_started_once_and_then_carried_on() {
        let desk = Desk::new();
        let now = Instant::now();
        assert_eq!(desk.request(a_run(1), now), Claim::Taken);
        assert_eq!(desk.next(now), Next::Start(Job::Calibrate(a_run(1))));
        assert_eq!(desk.next(now), Next::Continue);
    }

    /// One fan ramping at a time. The second one is told, not queued.
    #[test]
    fn a_second_request_is_busy_rather_than_queued() {
        let desk = Desk::new();
        let now = Instant::now();
        desk.request(a_run(1), now);
        assert!(matches!(desk.request(a_run(2), now), Claim::Busy(_)));
    }

    /// A window that crashed says nothing ever again. Ten seconds later the
    /// fan is not its business any more.
    #[test]
    fn a_lease_that_is_not_renewed_runs_out() {
        let desk = Desk::new();
        let now = Instant::now();
        desk.request(a_run(1), now);
        desk.next(now);

        let later = now + LEASE + Duration::from_millis(1);
        assert_eq!(desk.next(later), Next::Stop(Stop::LeaseExpired));
    }

    #[test]
    fn a_session_that_keeps_talking_keeps_its_lease() {
        let desk = Desk::new();
        let now = Instant::now();
        desk.request(a_run(1), now);
        desk.next(now);

        let later = now + LEASE.saturating_sub(Duration::from_secs(1));
        desk.renew(1, later);
        assert_eq!(desk.next(later + Duration::from_secs(5)), Next::Continue);

        // Somebody else talking does not keep it alive.
        desk.renew(2, later + Duration::from_secs(9));
        assert_eq!(
            desk.next(later + LEASE + Duration::from_secs(1)),
            Next::Stop(Stop::LeaseExpired)
        );
    }

    #[test]
    fn a_dropped_connection_ends_its_calibration() {
        let desk = Desk::new();
        let now = Instant::now();
        desk.request(a_run(1), now);
        desk.next(now);

        desk.disconnected(2);
        assert_eq!(desk.next(now), Next::Continue, "another session left");
        desk.disconnected(1);
        assert_eq!(desk.next(now), Next::Stop(Stop::Disconnected));
    }

    /// Stopped before it ever began: nothing was written, so there is nothing
    /// to hand back and nothing to report.
    #[test]
    fn a_request_cancelled_before_it_started_is_simply_dropped() {
        let desk = Desk::new();
        let now = Instant::now();
        desk.request(a_run(1), now);
        assert!(desk.cancel(Kind::Calibration));
        assert_eq!(desk.next(now), Next::Idle);
        assert!(!desk.busy());
    }

    #[test]
    fn finishing_frees_the_desk_for_the_next_one() {
        let desk = Desk::new();
        let now = Instant::now();
        desk.request(a_run(1), now);
        desk.next(now);
        desk.finish(CalibrationProgress::default());
        assert_eq!(desk.request(a_run(2), now), Claim::Taken);
    }

    fn profile(points: Vec<(f32, u32)>) -> Profile {
        Profile {
            start_percent: 35.0,
            stop_percent: 15.0,
            min_rpm: 600,
            max_rpm: 1800,
            points,
        }
    }

    /// A tachometer reads a few revolutions less at the next step up now and
    /// then. The configuration refuses a table whose speeds fall, so the dip
    /// is lifted rather than the whole result thrown away.
    #[test]
    fn a_dip_in_the_speeds_is_lifted_to_the_one_below() {
        let result = stored(&profile(vec![
            (20.0, 600),
            (25.0, 690),
            (30.0, 684),
            (35.0, 825),
        ]));
        assert_eq!(
            result.table,
            vec![(20.0, 600), (25.0, 690), (30.0, 690), (35.0, 825)]
        );
        assert_eq!(
            hwcockpit_config::check(&with(result)),
            [] as [hwcockpit_config::Issue; 0]
        );
    }

    /// Duties that are the same after rounding would not rise from point to
    /// point, which interpolation needs.
    #[test]
    fn duties_are_rounded_and_never_repeat() {
        let result = stored(&profile(vec![(20.04, 600), (20.01, 610), (25.0, 690)]));
        assert_eq!(result.table, vec![(20.0, 600), (25.0, 690)]);
    }

    /// The ends of the table and the two speeds beside it must agree, or the
    /// configuration would refuse the lot.
    #[test]
    fn the_speeds_at_either_end_agree_with_the_table() {
        let mut odd = profile(vec![(20.0, 600), (100.0, 1850)]);
        odd.max_rpm = 1790;
        odd.min_rpm = 1900;
        odd.stop_percent = 40.0;
        let result = stored(&odd);
        assert_eq!(result.rpm_max, 1850);
        assert!(result.rpm_min <= result.rpm_max);
        assert!(result.stop <= result.start);
        assert_eq!(
            hwcockpit_config::check(&with(result)),
            [] as [hwcockpit_config::Issue; 0]
        );
    }

    /// A configuration with this calibration on the simulated fan.
    fn with(calibration: hwcockpit_config::Calibration) -> hwcockpit_config::Config {
        let mut config = hwcockpit_config::Config::default();
        config
            .controls
            .entry("mock/board/control/1".to_owned())
            .or_default()
            .calibration = Some(calibration);
        config
    }
}
