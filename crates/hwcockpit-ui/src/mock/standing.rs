// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Whether the made-up service answers, and when: the outage of
//! `--mock-scenario=offline`, the slow starts of `--mock-boot=`, and the
//! made-up Windows behind "Dienst starten" (`--mock-start=`).
//!
//! The bridge is the real one and the made-up service stands behind it, so
//! the service goes the way a real one does: its connection breaks and the
//! pipe will not open, and the bridge reports `unreachable` as it would.
//! What follows from that is the bridge's - the retry every two seconds
//! (`RETRY_AFTER` in `bridge.rs`), the hour fetched in batches.
//!
//! # The timings
//!
//! - **The outage** comes [`OFFLINE_AFTER_MS`] after the made-up service was
//!   opened, once; a service started after it stays.
//! - **A start** takes [`START_MS`] and then does what `--mock-start=` says;
//!   where that is nothing, the service answers again [`RETURNS_AFTER_MS`]
//!   later and the bridge finds it at its next try. `missing` is refused at
//!   once, as the window looks for the command line before it asks Windows.
//! - **A slow start** (`slow`, `stuck`) has no session at the window's first
//!   question: the bridge's first connection takes `SESSION_AFTER_MS`, as a
//!   pipe that is slow to open. The hour comes `hour_after_ms` after the
//!   session, in the bridge's own batches: the first is answered at once,
//!   so that frames come from the session on, and the rest are held so
//!   that the last is answered when the hour is due - as a record the
//!   service is slow to hand over. The bridge waits for each batch
//!   (`Fetching::step`), and passes the frames on between them.
//! - **`down`** answers nothing until it is started.
//!
//! # The made-up Windows
//!
//! "Dienst beenden" takes [`STOP_MS`] and does what `--mock-stop=` says:
//! refused, or the service stopped by Windows' account - and where it was
//! what answered the window, gone for the window as well, before the command
//! answers, as the pipe of a service that ends breaks before Windows reports
//! it. What it held in memory goes with it: everything handed to the BIOS
//! comes back regulated. "Dienst neu starten" is the stop and then the start,
//! each with its timing and its switch.
//!
//! What Windows says of the installed service (`--mock-service=`): installed
//! unless `missing`, running unless `console`, `--mock-stop=stays` or `down`
//! say otherwise - and not once the service is gone, as a service that ends
//! is one Windows calls stopped -, set to start automatically, as `manual` or
//! `disabled` say otherwise, as `LocalSystem`, from
//! `C:\Program Files\HardwareCockpit\hwcockpit-service.exe`, written fifteen days
//! before the start, with a process that a start renews. `unknown` refuses
//! the question with `service_unknown`. A start of a service Windows will not
//! start - not installed, or disabled - fails with `elevated_failed`; a
//! change of the start type takes [`START_TYPE_MS`], as do the level of the
//! log and the application log, which are stored in the made-up service's
//! configuration, and a change of an output's floor through the command line
//! run elevated (ADR-0263), refused first as `--mock-floor=` says. So does a
//! new consent or a first proof run through the command line run elevated
//! (ADR-0262), refused first as `--mock-first=` says; the run is then begun
//! as by another session and followed to its end, as the command line
//! follows it, within [`PROOF_WITHIN_MS`].

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use hwcockpit_config::LogLevel;
use serde_json::{Value, json};

use super::address::{Address, Boot, CliWord, Scenario, ServiceWord, StartWord, StopWord};
use super::service::MadeUp;
use crate::bridge::FailureCode;
use crate::control::Control;
use crate::service::{ProgramBuild, ServiceFacts, ServiceRunning, ServiceStartType};

/// After how long the `offline` scenario loses its service, in ms.
pub(crate) const OFFLINE_AFTER_MS: u64 = 4000;

/// How long "Dienst starten" takes before it answers, in ms.
const START_MS: u64 = 1200;

/// How long "Dienst beenden" takes before it answers, in ms.
const STOP_MS: u64 = 1200;

/// How long after that answer the made-up service answers again, in ms.
const RETURNS_AFTER_MS: u64 = 800;

/// How long a change of the start type, the level of the log or the
/// application log takes, in ms.
const START_TYPE_MS: u64 = 800;

/// How long the driver's setup takes before the service is restarted, in
/// milliseconds: Windows asking and the package installing, cut to what can
/// be watched. The real window waits up to a hundred and thirty seconds for
/// the setup and the restart together (`DRIVER_WITHIN` in `control.rs`).
const INSTALL_MS: u64 = 1500;

/// How long the made-up command line follows a proof run it was run
/// elevated for before it is taken for still running, in milliseconds: the
/// real window's patience (`PROOF_WITHIN` in `control.rs`, ADR-0262).
const PROOF_WITHIN_MS: u64 = 120_000;

/// How often the made-up command line looks at the run it follows, in
/// milliseconds.
const PROOF_LOOK_MS: u64 = 200;

/// The account and the file the made-up service is registered with.
const SERVICE_ACCOUNT: &str = "LocalSystem";
const SERVICE_PROGRAM: &str = r"C:\Program Files\HardwareCockpit\hwcockpit-service.exe";

/// The process the made-up service runs as when the mock starts, and how
/// far a start moves it on.
const FIRST_PID: u32 = 4812;
const NEXT_PID: u32 = 1284;

/// How long before the mock's start the program's file was written, in
/// seconds: fifteen days, so "Installiert am" is a day that is not today.
const INSTALLED_BEFORE: u64 = 15 * 24 * 3600;

/// The build the made-up window says it is: the made-up service names the
/// same commit unless `--mock-service=older`.
const BUILD: (&str, &str, &str) = ("0.1.0", "abc1234", "2026-10-11");

/// Whether the made-up service answers, from moment to moment.
#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the pipe's state and the made-up Windows', each its own fact"
)]
pub(crate) struct Standing {
    address: Address,
    /// Whether it answers now.
    answering: bool,
    /// When the outage comes, until it has.
    outage_at: Option<u64>,
    /// When it answers again after a start.
    back_at: Option<u64>,
    /// When it came back, until the service has been told it started anew.
    restarted: Option<u64>,
    /// Counts the times it went away: a connection from before is broken.
    generation: u64,
    /// When the window first asked, for a slow start.
    first_asked: Option<u64>,
    /// The hour of a slow start: how many sensors were asked for, how many
    /// the first batch held, and whether it is whole.
    hour_asked: usize,
    hour_first: Option<usize>,
    hour_done: bool,
    /// The made-up Windows: whether a service is installed, whether it runs
    /// by Windows' account, its process and its start type.
    installed: bool,
    runs: bool,
    pid: u32,
    start_type: ServiceStartType,
    /// When the made-up machine was opened, in seconds since 1970, and in
    /// milliseconds: what the made-up window's memory wanders by.
    opened_s: u64,
    opened_ms: u64,
    /// Whether the made-up registry holds the entry that starts HardwareCockpit at
    /// logon: on, as on a first start.
    autostart: bool,
    /// Whether a detailed report is being waited for: a second is refused
    /// with `busy`.
    detailing: bool,
    /// The paths the made-up Windows answered an export with - the only ones
    /// it shows in their folder.
    exports: Vec<String>,
    /// The paths it was asked to show and took, in their order: nothing is
    /// opened, the asking is kept.
    pub(crate) revealed: Vec<String>,
}

impl Standing {
    /// The made-up service opened at `opened_at`, as the address says.
    pub(crate) fn new(address: Address, opened_at: u64) -> Self {
        Self {
            address,
            answering: address.boot != Boot::Down,
            outage_at: (address.scenario == Scenario::Offline)
                .then(|| opened_at.saturating_add(OFFLINE_AFTER_MS)),
            back_at: None,
            restarted: None,
            generation: 0,
            first_asked: None,
            hour_asked: 0,
            hour_first: None,
            hour_done: address.boot.hour_after_ms().is_none(),
            installed: address.service != ServiceWord::Missing,
            // What answers the window is not the installed service where the
            // address says so - and under `--mock-stop=stays`, a stop Windows
            // calls done while the window stays connected.
            runs: address.service != ServiceWord::Missing
                && address.service != ServiceWord::Console
                && address.stop != StopWord::Stays
                && address.boot != Boot::Down,
            pid: FIRST_PID,
            start_type: match address.service {
                ServiceWord::Manual => ServiceStartType::Manual,
                ServiceWord::Disabled => ServiceStartType::Disabled,
                _ => ServiceStartType::Automatic,
            },
            opened_s: opened_at / 1000,
            opened_ms: opened_at,
            autostart: true,
            detailing: false,
            exports: Vec::new(),
            revealed: Vec::new(),
        }
    }

    /// What Windows says about the installed service at `now`.
    pub(crate) fn facts(&mut self, now: u64) -> Result<Option<ServiceFacts>, FailureCode> {
        if self.address.service == ServiceWord::Unknown {
            return Err(FailureCode::ServiceUnknown);
        }
        // An outage due by now has ended the service for Windows as well.
        let _ = self.answering(now);
        if !self.installed {
            return Ok(None);
        }
        Ok(Some(ServiceFacts {
            running: if self.runs {
                ServiceRunning::Running
            } else {
                ServiceRunning::Stopped
            },
            start_type: self.start_type,
            account: SERVICE_ACCOUNT.to_owned(),
            program: SERVICE_PROGRAM.to_owned(),
            process: self.runs.then_some(self.pid),
            written: Some(self.opened_s.saturating_sub(INSTALLED_BEFORE)),
        }))
    }

    /// Whether Windows would start the service at all: not one that is not
    /// installed, and not one that is disabled.
    fn startable(&self) -> bool {
        self.installed && self.start_type != ServiceStartType::Disabled
    }

    /// Whether it answers at `now`, with the outage and a return due by
    /// then taken in, in the order they came.
    pub(crate) fn answering(&mut self, now: u64) -> bool {
        let outage = self.outage_at.filter(|at| *at <= now);
        let back = self.back_at.filter(|at| *at <= now);
        let mut events: Vec<(u64, bool)> = outage
            .map(|at| (at, false))
            .into_iter()
            .chain(back.map(|at| (at, true)))
            .collect();
        events.sort_unstable();
        for (at, up) in events {
            if up {
                self.back_at = None;
                if !self.answering {
                    self.answering = true;
                    self.restarted = Some(at);
                }
            } else {
                self.outage_at = None;
                if self.answering {
                    self.answering = false;
                    self.generation += 1;
                    // A service that is gone is one Windows calls stopped
                    // as well.
                    self.runs = false;
                }
            }
        }
        self.answering
    }

    /// Whether the start takes its time (`slow`, `stuck`): its session
    /// brings a frame at once.
    pub(crate) fn slow(&self) -> bool {
        self.address.boot.hour_after_ms().is_some()
    }

    /// Which time the service has been away, for a connection to remember.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// When it came back after a start, once: the service counts its
    /// running time from then.
    pub(crate) fn take_restarted(&mut self) -> Option<u64> {
        self.restarted.take()
    }

    /// How long the window's connection has to wait for its session, at
    /// `now`: from its first question on, for a slow start.
    pub(crate) fn session_wait(&mut self, now: u64) -> u64 {
        if !matches!(self.address.boot, Boot::Slow | Boot::Stuck) {
            return 0;
        }
        let first = *self.first_asked.get_or_insert(now);
        first
            .saturating_add(super::address::SESSION_AFTER_MS)
            .saturating_sub(now)
    }

    /// When the answer to a batch of the hour of `count` sensors, out of
    /// `total` the layout has, is to be handed over; `now` where it is not
    /// held.
    pub(crate) fn hour_release(&mut self, now: u64, count: usize, total: usize) -> u64 {
        let Some(after) = self.address.boot.hour_after_ms() else {
            return now;
        };
        if self.hour_done {
            return now;
        }
        let Some(first) = self.first_asked else {
            return now;
        };
        let session = first.saturating_add(super::address::SESSION_AFTER_MS);
        self.hour_asked += count;
        let Some(first_batch) = self.hour_first else {
            // The first at once, so that the frames are not held behind it.
            self.hour_first = Some(count);
            if self.hour_asked >= total {
                self.hour_done = true;
                return session.saturating_add(after).max(now);
            }
            return now;
        };
        let rest = total.saturating_sub(first_batch).max(1);
        let asked = self.hour_asked.saturating_sub(first_batch).min(rest);
        if asked >= rest {
            self.hour_done = true;
        }
        let share = u64::try_from(asked)
            .unwrap_or(u64::MAX)
            .saturating_mul(after)
            / u64::try_from(rest).unwrap_or(1);
        session.saturating_add(share).max(now)
    }

    /// A stop once nothing in the address refuses it, at `now`:
    /// the service stopped by Windows' account, one on its way back not
    /// coming any more - and where it was what answered the window, gone for
    /// the window as well. Says whether it was.
    fn take_down(&mut self, now: u64) -> bool {
        let ran = self.runs;
        self.runs = false;
        self.back_at = None;
        // What answers "in a console" is not the installed service, and a
        // stop of that one takes nothing away.
        if !self.answering(now) || !ran {
            return false;
        }
        self.answering = false;
        self.generation += 1;
        true
    }

    /// "Dienst starten" has been answered at `now` with Windows reporting
    /// the service as running: it answers the window [`RETURNS_AFTER_MS`]
    /// later, unless it never does (`silent`).
    fn started(&mut self, now: u64) {
        let answers = self.address.start != StartWord::Silent;
        self.brought_up(now, answers);
    }

    /// A start once nothing in the address refuses it: the
    /// service runs by Windows' account at once, with a new process, and
    /// answers the window [`RETURNS_AFTER_MS`] later where it `answers`.
    /// Shared by the start and by the second half of an installation of the
    /// driver, which `--mock-start=` does not reach.
    fn brought_up(&mut self, now: u64, answers: bool) {
        if !self.runs {
            self.runs = true;
            self.pid += NEXT_PID;
        }
        if !self.answering(now) && answers {
            self.back_at = Some(now.saturating_add(RETURNS_AFTER_MS));
        }
    }
}

/// Whether a connection reaches the made-up service at `now`: refused with
/// `unreachable` while it is gone, as a pipe that will not open; and once it
/// came back after a start, told so before anything else, so that it counts
/// its running time from then. What a connection is opened on
/// (`MockConnector::connect`), and what the tests ask for whether the window
/// is connected.
pub(crate) fn reach(
    standing: &mut Standing,
    service: &Mutex<MadeUp>,
    now: u64,
) -> Result<(), FailureCode> {
    if !standing.answering(now) {
        return Err(FailureCode::Unreachable);
    }
    if let Some(at) = standing.take_restarted() {
        service
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .restarted(at);
    }
    Ok(())
}

/// The made-up Windows behind "Dienst starten": it takes its moment and does
/// what `--mock-start=` says.
#[derive(Debug, Clone)]
pub(crate) struct MadeUpControl {
    pub(crate) standing: Arc<Mutex<Standing>>,
    /// The made-up service, whose configuration the level of the log and
    /// the application log are stored in.
    pub(crate) service: Arc<Mutex<MadeUp>>,
    pub(crate) clock: crate::model::Clock,
}

impl MadeUpControl {
    /// What a stop comes to once Windows has been asked: refused as the word
    /// says, or the service taken down - and with it what it held in memory,
    /// every output handed to the BIOS among it.
    fn stop_now(&self, word: StopWord) -> Result<(), FailureCode> {
        if let Some(code) = word.refusal() {
            return Err(code);
        }
        let now = self.clock.now_ms();
        let gone = self
            .standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take_down(now);
        if gone {
            self.service
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .release(false);
        }
        Ok(())
    }

    /// What `--mock-first=` says of a new consent or a first proof run
    /// through the command line run elevated, after the moment Windows'
    /// prompt takes (ADR-0262): refused with its code, or nothing.
    fn first_prompt(&self) -> Result<(), FailureCode> {
        let word = self
            .standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .address
            .first;
        std::thread::sleep(Duration::from_millis(START_TYPE_MS));
        word.refusal().map_or(Ok(()), Err)
    }

    /// The first half of `prove <control>` run elevated (ADR-0262): the
    /// prompt as `--mock-first=` says, then the run asked of the made-up
    /// service with the command line's right to manage - begun, or refused
    /// as the service refuses it, which the command line ends with its
    /// code 1, `elevated_failed`, the reason on its console.
    fn begin_proof(&self, control: &str, tachometer: Option<&str>) -> Result<(), FailureCode> {
        self.first_prompt()?;
        let mut service = self.service.lock().unwrap_or_else(PoisonError::into_inner);
        let now = self.clock.now_ms();
        service
            .prove(control, tachometer, now, true)
            .map(|_| ())
            .map_err(|refused| {
                tracing::warn!(
                    ?refused,
                    control,
                    "the made-up service refused the command line's proof run"
                );
                FailureCode::ElevatedFailed
            })
    }

    /// Stores one setting of `general` as the elevated command line does,
    /// after the moment Windows' prompt takes.
    fn store_general(&self, key: &str, value: Value) {
        std::thread::sleep(Duration::from_millis(START_TYPE_MS));
        let now = self.clock.now_ms();
        self.service
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .set_general(key, value, now);
    }
}

impl Control for MadeUpControl {
    fn start(&self) -> Result<(), FailureCode> {
        let word = self
            .standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .address
            .start;
        // Found before Windows is asked anything (`elevated` in
        // `control.rs`).
        if word == StartWord::Missing {
            return Err(FailureCode::CliMissing);
        }
        std::thread::sleep(Duration::from_millis(START_MS));
        if let Some(code) = word.refusal() {
            return Err(code);
        }
        let now = self.clock.now_ms();
        let mut standing = self.standing.lock().unwrap_or_else(PoisonError::into_inner);
        // A service Windows will not start fails the way the window reports
        // every such failure.
        if !standing.startable() {
            return Err(FailureCode::ElevatedFailed);
        }
        standing.started(now);
        Ok(())
    }

    /// "Dienst beenden": refused at once where the command line is missing,
    /// else after [`STOP_MS`] as `--mock-stop=` says or with the service
    /// gone.
    fn stop(&self) -> Result<(), FailureCode> {
        let word = self
            .standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .address
            .stop;
        if word == StopWord::Missing {
            return Err(FailureCode::CliMissing);
        }
        std::thread::sleep(Duration::from_millis(STOP_MS));
        self.stop_now(word)
    }

    /// "Dienst neu starten": the stop and then the start, each with its
    /// timing and its switch; a stop that did not work ends it there, and a
    /// service Windows will not start goes and does not come back.
    fn restart(&self) -> Result<(), FailureCode> {
        let (stop, start) = {
            let standing = self.standing.lock().unwrap_or_else(PoisonError::into_inner);
            (standing.address.stop, standing.address.start)
        };
        if stop == StopWord::Missing || start == StartWord::Missing {
            return Err(FailureCode::CliMissing);
        }
        std::thread::sleep(Duration::from_millis(STOP_MS));
        self.stop_now(stop)?;
        std::thread::sleep(Duration::from_millis(START_MS));
        if let Some(code) = start.refusal() {
            return Err(code);
        }
        let now = self.clock.now_ms();
        let mut standing = self.standing.lock().unwrap_or_else(PoisonError::into_inner);
        if !standing.startable() {
            return Err(FailureCode::ElevatedFailed);
        }
        standing.started(now);
        Ok(())
    }

    /// "Treiber installieren": the setup's moment, then what
    /// `--mock-install=` says - refused, nothing changed, the driver as it
    /// stood; or the driver in use from then on and the service restarted
    /// with the timings of "Dienst neu starten", the window losing it on the
    /// way and getting it back. `--mock-stop=` and `--mock-start=` do not
    /// reach it; a service Windows will not start fails the second half as a
    /// restart fails it, with the driver installed.
    fn install_driver(&self) -> Result<(), FailureCode> {
        let word = self
            .standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .address
            .install;
        std::thread::sleep(Duration::from_millis(INSTALL_MS));
        if let Some(code) = word.refusal() {
            return Err(code);
        }
        self.service
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .driver_installed();
        std::thread::sleep(Duration::from_millis(STOP_MS));
        self.stop_now(StopWord::Ok)?;
        std::thread::sleep(Duration::from_millis(START_MS));
        let now = self.clock.now_ms();
        let mut standing = self.standing.lock().unwrap_or_else(PoisonError::into_inner);
        if !standing.startable() {
            return Err(FailureCode::ElevatedFailed);
        }
        standing.brought_up(now, true);
        Ok(())
    }

    /// `floor <control> <change>` run elevated (ADR-0263): after the
    /// prompt's moment, refused as `--mock-floor=` says - nothing stored -,
    /// else the one field stored in the made-up service's configuration as
    /// the command line stores it, its revision moved on and every
    /// connection told (`MadeUp::change_floor`).
    fn change_floor(
        &self,
        control: &str,
        change: hwcockpit_config::FloorChange,
    ) -> Result<(), FailureCode> {
        let word = self
            .standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .address
            .floor;
        std::thread::sleep(Duration::from_millis(START_TYPE_MS));
        if let Some(code) = word.refusal() {
            return Err(code);
        }
        let now = self.clock.now_ms();
        self.service
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .change_floor(control, change, now)
    }

    /// `consent <chip> [<output>]` run elevated (ADR-0262): after the
    /// prompt's moment, refused as `--mock-first=` says - nothing given -,
    /// else the consent given with the command line's right to manage
    /// (`MadeUp::consent`, or `MadeUp::consent_output` for one output,
    /// ADR-0252): the outputs listed anew, `system.info` saying `given` for
    /// a chip. A chip or an output that asks nothing is refused as the
    /// command line ends then, code 1.
    fn consent(&self, chip: &str, control: Option<&str>) -> Result<(), FailureCode> {
        self.first_prompt()?;
        let mut service = self.service.lock().unwrap_or_else(PoisonError::into_inner);
        match control {
            Some(control) => service.consent_output(chip, control, true),
            None => service.consent(chip, true),
        }
        .map(|_| ())
        .map_err(|refused| {
            tracing::warn!(
                ?refused,
                chip,
                "the made-up service refused the command line's consent"
            );
            FailureCode::ElevatedFailed
        })
    }

    /// `prove <control>` run elevated (ADR-0262): begun as
    /// [`MadeUpControl::begin_proof`] says, then followed to its end as the
    /// command line follows it - the run moved on as a connection moves it,
    /// its words told to every connection, the window's among them -, `Ok`
    /// where it passed and `elevated_failed` where it did not; `timeout`
    /// where it outlasts [`PROOF_WITHIN_MS`].
    fn prove(&self, control: &str, tachometer: Option<&str>) -> Result<(), FailureCode> {
        self.begin_proof(control, tachometer)?;
        let mut waited = 0;
        while waited < PROOF_WITHIN_MS {
            std::thread::sleep(Duration::from_millis(PROOF_LOOK_MS));
            waited += PROOF_LOOK_MS;
            let mut service = self.service.lock().unwrap_or_else(PoisonError::into_inner);
            service.advance(self.clock.now_ms());
            if let Some(passed) = service.proof_outcome() {
                return if passed {
                    Ok(())
                } else {
                    Err(FailureCode::ElevatedFailed)
                };
            }
        }
        Err(FailureCode::Timeout)
    }

    fn facts(&self) -> Result<Option<ServiceFacts>, FailureCode> {
        let now = self.clock.now_ms();
        self.standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .facts(now)
    }

    fn set_start_type(&self, start_type: ServiceStartType) -> Result<(), FailureCode> {
        // The fourth start type is one the window only ever reads.
        if start_type == ServiceStartType::Other {
            return Err(FailureCode::InvalidParams);
        }
        std::thread::sleep(Duration::from_millis(START_TYPE_MS));
        let mut standing = self.standing.lock().unwrap_or_else(PoisonError::into_inner);
        // A service that is not installed has no start type to set.
        if !standing.installed {
            return Err(FailureCode::ElevatedFailed);
        }
        standing.start_type = start_type;
        Ok(())
    }

    fn set_log_level(&self, level: LogLevel) -> Result<(), FailureCode> {
        self.store_general("log_level", json!(level.directive()));
        Ok(())
    }

    fn set_event_log(&self, on: bool) -> Result<(), FailureCode> {
        self.store_general("event_log", json!(on));
        Ok(())
    }

    fn window_build(&self) -> ProgramBuild {
        window_build()
    }

    fn autostart(&self) -> crate::control::Autostart {
        if self
            .standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .autostart
        {
            crate::control::Autostart::On
        } else {
            crate::control::Autostart::Off
        }
    }

    fn set_autostart(&self, on: bool) -> Result<(), FailureCode> {
        self.standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .autostart = on;
        Ok(())
    }

    fn account_sid(&self, name: &str) -> Option<String> {
        super::accounts::sid_of(name)
    }

    fn account_names(&self, sids: &[String]) -> Vec<Option<String>> {
        sids.iter()
            .map(|sid| super::accounts::name_of(sid))
            .collect()
    }

    /// The made-up detailed report (`detailed.rs`): refused with `busy` while
    /// one is waited for, with `missing` at once under
    /// `--mock-detailed=missing`, and otherwise answered after `DETAILED_MS` -
    /// with the report, or with the refusal the word names. It needs no
    /// service and no right.
    fn detailed(&self, load: bool, firmware: bool, registers: bool) -> crate::requests::Answer {
        use super::address::DetailedWord;
        use super::detailed::{DETAILED_MS, refusal, report};
        use crate::bridge::Failure;

        let word = {
            let mut standing = self.standing.lock().unwrap_or_else(PoisonError::into_inner);
            if standing.detailing {
                return Err(Failure::of(FailureCode::Busy));
            }
            if standing.address.detailed == DetailedWord::Missing {
                return Err(Failure::of(FailureCode::Missing));
            }
            standing.detailing = true;
            standing.address.detailed
        };
        std::thread::sleep(Duration::from_millis(DETAILED_MS));
        self.standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .detailing = false;
        refusal(word).map_or_else(|| Ok(report(load, firmware, registers)), Err)
    }

    fn cli_build(&self) -> Option<ProgramBuild> {
        let word = self
            .standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .address
            .cli;
        cli_build(word)
    }

    fn memory_held(&self) -> crate::memory::Held {
        let opened = self
            .standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .opened_ms;
        memory_held(opened, self.clock.now_ms())
    }

    /// The file "picked": after [`OPENED_MS`],
    /// `hwcockpit-config.json` holding what the made-up service stores - a
    /// configuration the mock wrote itself, its document and its reading
    /// the same.
    fn open_config(&self) -> crate::requests::Answer {
        std::thread::sleep(Duration::from_millis(OPENED_MS));
        let stored = self
            .service
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .config()["config"]
            .clone();
        Ok(opened(&stored))
    }

    /// The export: after [`EXPORTED_MS`], the one place the made-up Windows
    /// says it wrote to, remembered for showing in its folder. Nothing is
    /// written.
    fn export_config(&self) -> crate::requests::Answer {
        std::thread::sleep(Duration::from_millis(EXPORTED_MS));
        let mut standing = self.standing.lock().unwrap_or_else(PoisonError::into_inner);
        if !standing.exports.iter().any(|known| known == EXPORTED_TO) {
            standing.exports.push(EXPORTED_TO.to_owned());
        }
        Ok(json!(EXPORTED_TO))
    }

    /// The folder of an export: nothing opens - the made-up Windows has no
    /// Explorer - and the asking is kept; a path it did not answer an export
    /// with is refused, as the real one refuses it, so the receipt's failure can
    /// be looked at as well.
    fn reveal(&self, path: &str) -> crate::requests::Answer {
        let mut standing = self.standing.lock().unwrap_or_else(PoisonError::into_inner);
        if !standing.exports.iter().any(|known| known == path) {
            return Err(crate::bridge::Failure::of(FailureCode::NotExported));
        }
        standing.revealed.push(path.to_owned());
        tracing::info!("the made-up Windows was asked to show an export in its folder");
        Ok(Value::Null)
    }

    /// A text "saved": after [`SAVED_MS`], the place in the demo's documents
    /// the made-up Windows says it went to - a report under its own name with
    /// `.txt`, a record and the bundle under the name held to letters,
    /// digits and dashes. Nothing is written.
    fn save_text(
        &self,
        what: crate::control::Saving,
        _text: &str,
        name: &str,
    ) -> crate::requests::Answer {
        std::thread::sleep(Duration::from_millis(SAVED_MS));
        Ok(json!(saved_to(what, name)))
    }

    /// The bundle: after [`BUNDLED_MS`], built from what the made-up service
    /// answers at this moment and the lines of its log (`bundle.rs` of the
    /// mock).
    fn bundle(&self) -> crate::requests::Answer {
        std::thread::sleep(Duration::from_millis(BUNDLED_MS));
        let now = self.clock.now_ms();
        let connected = self
            .standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .answering(now);
        let service = self.service.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(super::bundle::made_up(&service, connected, now))
    }
}

/// How long the made-up save dialog and the bundle take.
const SAVED_MS: u64 = 300;
const BUNDLED_MS: u64 = 900;

/// Where the made-up Windows says a text went.
pub(crate) fn saved_to(what: crate::control::Saving, name: &str) -> String {
    let file = match what {
        crate::control::Saving::Report => format!("{name}.txt"),
        crate::control::Saving::Record | crate::control::Saving::Bundle => {
            crate::files::record_name(name)
        }
    };
    format!(r"C:\Users\demo\Documents\{file}")
}

/// How long the made-up open and save dialogs take.
const OPENED_MS: u64 = 200;
const EXPORTED_MS: u64 = 300;

/// Where the made-up Windows says it exported to.
pub(crate) const EXPORTED_TO: &str = r"C:\Users\demo\Documents\hwcockpit-config.json";

/// The made-up file as the window is handed it: its name, and the stored
/// document both as it was read and as it reads.
pub(crate) fn opened(stored: &Value) -> Value {
    json!({ "file": "hwcockpit-config.json", "document": stored, "config": stored })
}

/// The build the made-up window says it is.
pub(crate) fn window_build() -> ProgramBuild {
    ProgramBuild {
        version: BUILD.0.to_owned(),
        commit: BUILD.1.to_owned(),
        committed: BUILD.2.to_owned(),
    }
}

/// The build the made-up command line beside the window names
/// (`--mock-cli=`): the window's own, none, or the window's version with the
/// older service's commit and day.
pub(crate) fn cli_build(word: CliWord) -> Option<ProgramBuild> {
    match word {
        CliWord::Ok => Some(window_build()),
        CliWord::Missing => None,
        CliWord::Older => Some(ProgramBuild {
            version: BUILD.0.to_owned(),
            commit: super::machine::OLDER_BUILD.0.to_owned(),
            committed: super::machine::OLDER_BUILD.1.to_owned(),
        }),
    }
}

/// What the made-up window's process holds at `now`, the mock opened at
/// `opened`: a figure, always.
pub(crate) fn memory_held(opened: u64, now: u64) -> crate::memory::Held {
    #[expect(clippy::cast_precision_loss, reason = "milliseconds of a session")]
    let since = now.saturating_sub(opened) as f64 / 1000.0;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a few megabytes in whole pages"
    )]
    let bytes = super::service::window_held_at(since) as u64;
    crate::memory::Held {
        bytes: Some(bytes),
        missing: None,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;
    use crate::mock::address::{DriverWord, InstallWord};

    const OPENED: u64 = 1_791_788_760_000;

    fn standing(scenario: Scenario, start: StartWord, boot: Boot) -> Standing {
        Standing::new(
            Address {
                scenario,
                start,
                boot,
                ..Address::default()
            },
            OPENED,
        )
    }

    #[test]
    fn the_offline_service_goes_after_four_seconds_and_comes_back_when_started() {
        let mut standing = standing(Scenario::Offline, StartWord::Ok, Boot::Quick);
        assert!(standing.answering(OPENED + 3999));
        assert_eq!(standing.generation(), 0);
        assert!(!standing.answering(OPENED + 4000));
        assert_eq!(standing.generation(), 1);
        // Started at 7 s: it answers 800 ms after the answer.
        standing.started(OPENED + 7000);
        assert!(!standing.answering(OPENED + 7799));
        assert!(standing.answering(OPENED + 7800));
        assert_eq!(standing.take_restarted(), Some(OPENED + 7800));
        assert_eq!(standing.take_restarted(), None);
        // The outage does not come a second time.
        assert!(standing.answering(OPENED + 60_000));
    }

    #[test]
    fn a_silent_start_never_answers() {
        let mut standing = standing(Scenario::Offline, StartWord::Silent, Boot::Quick);
        assert!(!standing.answering(OPENED + 5000));
        standing.started(OPENED + 7000);
        assert!(!standing.answering(OPENED + 60_000));
    }

    #[test]
    fn a_service_that_is_down_answers_once_started() {
        let mut standing = standing(Scenario::Normal, StartWord::Ok, Boot::Down);
        assert!(!standing.answering(OPENED));
        standing.started(OPENED + 1200);
        assert!(standing.answering(OPENED + 2000));
    }

    #[test]
    fn a_normal_service_answers_at_once_and_holds_nothing() {
        let mut standing = standing(Scenario::Normal, StartWord::Ok, Boot::Quick);
        assert!(standing.answering(OPENED + 3_600_000));
        assert_eq!(standing.session_wait(OPENED), 0);
        assert_eq!(standing.hour_release(OPENED + 10, 32, 95), OPENED + 10);
    }

    #[test]
    fn a_stuck_start_hands_the_hour_over_when_it_is_due() {
        let mut standing = standing(Scenario::Normal, StartWord::Ok, Boot::Stuck);
        assert_eq!(standing.session_wait(OPENED + 100), 300);
        assert_eq!(standing.session_wait(OPENED + 250), 150);
        let session = OPENED + 400;
        // The first batch at once; the last when the hour is due, five
        // seconds after the session; the one between in proportion.
        assert_eq!(standing.hour_release(session + 10, 32, 95), session + 10);
        assert_eq!(
            standing.hour_release(session + 20, 32, 95),
            session + 32 * 5000 / 63
        );
        assert_eq!(standing.hour_release(session + 30, 31, 95), session + 5000);
        // Asked again later, it is there.
        assert_eq!(
            standing.hour_release(session + 9000, 32, 95),
            session + 9000
        );
    }

    /// The made-up Windows switched by `--mock-service=` and the rest.
    fn windows(service: ServiceWord, stop: StopWord, scenario: Scenario) -> Standing {
        Standing::new(
            Address {
                scenario,
                stop,
                service,
                ..Address::default()
            },
            OPENED,
        )
    }

    /// What the made-up Windows says.
    #[test]
    fn it_describes_an_installed_service_that_runs() {
        let mut standing = windows(ServiceWord::Ok, StopWord::Ok, Scenario::Normal);
        let facts = standing.facts(OPENED).expect("asked").expect("installed");
        assert_eq!(facts.running, ServiceRunning::Running);
        assert_eq!(facts.start_type, ServiceStartType::Automatic);
        assert_eq!(facts.account, "LocalSystem");
        assert_eq!(
            facts.program,
            r"C:\Program Files\HardwareCockpit\hwcockpit-service.exe"
        );
        assert_eq!(facts.process, Some(4812));
        assert_eq!(facts.written, Some(OPENED / 1000 - 15 * 24 * 3600));
    }

    #[test]
    fn a_service_the_offline_scenario_lost_is_stopped_and_a_start_brings_another_process() {
        let mut standing = windows(ServiceWord::Ok, StopWord::Ok, Scenario::Offline);
        let facts = standing
            .facts(OPENED + 5000)
            .expect("asked")
            .expect("installed");
        assert_eq!(facts.running, ServiceRunning::Stopped);
        assert_eq!(facts.process, None);
        standing.started(OPENED + 7000);
        let facts = standing
            .facts(OPENED + 7000)
            .expect("asked")
            .expect("installed");
        assert_eq!(facts.running, ServiceRunning::Running);
        assert_eq!(facts.process, Some(4812 + 1284));
    }

    #[test]
    fn a_silent_start_runs_by_windows_account_and_never_answers() {
        let mut standing = Standing::new(
            Address {
                scenario: Scenario::Offline,
                start: StartWord::Silent,
                ..Address::default()
            },
            OPENED,
        );
        assert!(!standing.answering(OPENED + 5000));
        standing.started(OPENED + 7000);
        let facts = standing
            .facts(OPENED + 60_000)
            .expect("asked")
            .expect("installed");
        assert_eq!(facts.running, ServiceRunning::Running);
        assert!(!standing.answering(OPENED + 60_000));
    }

    #[test]
    fn the_words_of_the_service_say_what_windows_says() {
        // `--mock-stop=stays` and `console`: stopped from the start, answering.
        for (service, stop) in [
            (ServiceWord::Ok, StopWord::Stays),
            (ServiceWord::Console, StopWord::Ok),
        ] {
            let mut standing = windows(service, stop, Scenario::Normal);
            let facts = standing.facts(OPENED).expect("asked").expect("installed");
            assert_eq!(facts.running, ServiceRunning::Stopped, "{service:?}");
            assert_eq!(facts.process, None);
            assert!(standing.answering(OPENED));
        }
        // `missing`: none installed, and connected all the same.
        let mut standing = windows(ServiceWord::Missing, StopWord::Ok, Scenario::Normal);
        assert_eq!(standing.facts(OPENED), Ok(None));
        assert!(standing.answering(OPENED));
        // `unknown`: the question itself fails.
        let mut standing = windows(ServiceWord::Unknown, StopWord::Ok, Scenario::Normal);
        assert_eq!(standing.facts(OPENED), Err(FailureCode::ServiceUnknown));
        // `manual` and `disabled`: the start type.
        for (service, start_type) in [
            (ServiceWord::Manual, ServiceStartType::Manual),
            (ServiceWord::Disabled, ServiceStartType::Disabled),
        ] {
            let mut standing = windows(service, StopWord::Ok, Scenario::Normal);
            let facts = standing.facts(OPENED).expect("asked").expect("installed");
            assert_eq!(facts.start_type, start_type);
            assert_eq!(facts.running, ServiceRunning::Running);
        }
    }

    /// The made-up Windows behind a connector, as the window asks it.
    fn control_of(address: Address) -> Arc<dyn Control> {
        let words = crate::words::Speech::default();
        super::super::MockConnector::opened_at(OPENED, address, &*words)
            .expect("the made-up service")
            .control()
    }

    #[test]
    fn the_start_type_is_set_kept_and_refused_as_windows_refuses_it() {
        let control = control_of(Address::default());
        assert_eq!(control.set_start_type(ServiceStartType::Manual), Ok(()));
        let facts = control.facts().expect("asked").expect("installed");
        assert_eq!(facts.start_type, ServiceStartType::Manual);
        // The one the window only ever reads.
        assert_eq!(
            control.set_start_type(ServiceStartType::Other),
            Err(FailureCode::InvalidParams)
        );
        // No service, no start type to set.
        let control = control_of(Address {
            service: ServiceWord::Missing,
            ..Address::default()
        });
        assert_eq!(
            control.set_start_type(ServiceStartType::Manual),
            Err(FailureCode::ElevatedFailed)
        );
        // The window's build, and the made-up service's.
        assert_eq!(control.window_build().commit, "abc1234");
    }

    #[test]
    fn a_disabled_or_missing_service_is_not_started() {
        for service in [ServiceWord::Disabled, ServiceWord::Missing] {
            let control = control_of(Address {
                service,
                boot: Boot::Down,
                ..Address::default()
            });
            assert_eq!(
                control.start(),
                Err(FailureCode::ElevatedFailed),
                "{service:?}"
            );
        }
    }

    #[test]
    fn the_level_of_the_log_and_the_application_log_are_stored() {
        let words = crate::words::Speech::default();
        let connector = super::super::MockConnector::opened_at(OPENED, Address::default(), &*words)
            .expect("the made-up service");
        let control = connector.control();
        let before = connector
            .service
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .revision();
        assert_eq!(control.set_log_level(LogLevel::Info), Ok(()));
        assert_eq!(control.set_event_log(true), Ok(()));
        let service = connector
            .service
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        assert_eq!(service.revision(), before + 2);
        assert_eq!(service.config()["config"]["general"]["log_level"], "info");
        assert_eq!(service.config()["config"]["general"]["event_log"], true);
    }

    /// ADR-0263: a change of an output's floor through the command line run
    /// elevated is stored in the made-up service's configuration, its
    /// revision moved on; under `--mock-floor=` refused with that word's
    /// code, nothing stored.
    #[test]
    fn a_floor_s_change_is_stored_unless_the_prompt_is_declined() {
        use crate::mock::address::FloorWord;
        use crate::mock::machine::output_id;
        use hwcockpit_config::FloorChange;

        let words = crate::words::Speech::default();
        for (word, refused) in [
            (FloorWord::Declined, FailureCode::Declined),
            (FloorWord::Failed, FailureCode::ElevatedFailed),
            (FloorWord::Conflict, FailureCode::Conflict),
        ] {
            let address = Address {
                floor: word,
                ..Address::default()
            };
            let connector = super::super::MockConnector::opened_at(OPENED, address, &*words)
                .expect("the made-up service");
            let control = connector.control();
            let before = connector
                .service
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .revision();
            assert_eq!(
                control.change_floor(&output_id(0), FloorChange::MayStand),
                Err(refused),
                "{word:?}"
            );
            let service = connector
                .service
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            assert_eq!(service.revision(), before, "{word:?}");
        }

        let connector = super::super::MockConnector::opened_at(OPENED, Address::default(), &*words)
            .expect("the made-up service");
        let control = connector.control();
        let before = connector
            .service
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .revision();
        assert_eq!(
            control.change_floor(&output_id(0), FloorChange::MayStand),
            Ok(())
        );
        let service = connector
            .service
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        assert_eq!(service.revision(), before + 1);
        assert_eq!(
            service.config()["config"]["controls"][output_id(0)]["zero_rpm_allowed"],
            true
        );
    }

    /// ADR-0262: a new consent through the command line run elevated is
    /// given with the command line's right to manage, the session's own
    /// notwithstanding - the outputs listed anew -; under `--mock-first=`
    /// refused with that word's code, nothing given.
    #[test]
    fn a_consent_through_the_command_line_is_given_unless_the_prompt_is_declined() {
        use crate::mock::address::{FirstWord, WritingWord};

        let words = crate::words::Speech::default();
        let chip = crate::mock::machine::LPC;
        let ec = |first: FirstWord| Address {
            writing: WritingWord::Ec,
            first,
            ..Address::default()
        };
        for (word, refused) in [
            (FirstWord::Declined, FailureCode::Declined),
            (FirstWord::Failed, FailureCode::ElevatedFailed),
        ] {
            let connector = super::super::MockConnector::opened_at(OPENED, ec(word), &*words)
                .expect("the made-up service");
            assert_eq!(
                connector.control().consent(chip, None),
                Err(refused),
                "{word:?}"
            );
            let mut service = connector
                .service
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            // Still waiting: the session, which may only operate, is refused.
            assert!(service.consent(chip, false).is_err(), "{word:?}");
        }

        let connector = super::super::MockConnector::opened_at(OPENED, ec(FirstWord::Ok), &*words)
            .expect("the made-up service");
        assert_eq!(connector.control().consent(chip, None), Ok(()));
        let mut service = connector
            .service
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // Given before, it stays given: asked again without the right, it is
        // answered as given.
        assert!(service.consent(chip, false).is_ok());
    }

    /// ADR-0252: a consent to the pump of the unproven chip through the command
    /// line run elevated is given with its right to manage, the pump taken off
    /// the status's list; the session's own is refused for the right, and an
    /// output that waits for nothing is refused.
    #[test]
    fn a_consent_to_one_output_through_the_command_line_takes_the_right_to_manage() {
        use crate::mock::address::WritingWord;

        let words = crate::words::Speech::default();
        let chip = crate::mock::machine::LPC;
        let pump = format!("{chip}/control/3");
        let address = Address {
            writing: WritingWord::Unproven,
            ..Address::default()
        };
        let connector = super::super::MockConnector::opened_at(OPENED, address, &*words)
            .expect("the made-up service");
        {
            let mut service = connector
                .service
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            assert!(
                service.consent_output(chip, &pump, false).is_err(),
                "manage"
            );
            assert!(
                service
                    .consent_output(chip, &format!("{chip}/control/0"), true)
                    .is_err(),
                "waits for nothing"
            );
            assert_eq!(service.status(OPENED)["uncheckable"], json!([pump]));
        }
        assert_eq!(connector.control().consent(chip, Some(&pump)), Ok(()));
        let mut service = connector
            .service
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        assert_eq!(service.status(OPENED).get("uncheckable"), None);
        assert!(service.consent_output(chip, &pump, false).is_ok(), "given");
    }

    /// ADR-0262: a first proof run through the command line run elevated is
    /// begun with the command line's right to manage, where the session's
    /// own request is refused for it; under `--mock-first=` refused with
    /// that word's code, nothing begun.
    #[test]
    fn a_first_proof_through_the_command_line_is_begun_unless_the_prompt_is_declined() {
        use crate::mock::address::{FirstWord, WritingWord};

        let words = crate::words::Speech::default();
        // The output the pictures prove (`BENCH_OUTPUT` in `pictures.rs`).
        let output = crate::pages::setup_wizard::MEASURED_FIRST;
        let unproven = |first: FirstWord| Address {
            writing: WritingWord::Unproven,
            first,
            ..Address::default()
        };
        let connector =
            super::super::MockConnector::opened_at(OPENED, unproven(FirstWord::Declined), &*words)
                .expect("the made-up service");
        assert_eq!(
            connector.control().prove(output, None),
            Err(FailureCode::Declined)
        );
        {
            let mut service = connector
                .service
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            assert_ne!(service.proof_outcome(), None, "nothing begun");
            let refused = service
                .prove(output, None, OPENED + 1000, false)
                .expect_err("the session may only operate");
            assert_eq!(refused.data.expect("data")["required"], "manage");
        }

        let connector =
            super::super::MockConnector::opened_at(OPENED, unproven(FirstWord::Ok), &*words)
                .expect("the made-up service");
        let control = MadeUpControl {
            standing: Arc::clone(&connector.standing),
            service: Arc::clone(&connector.service),
            clock: connector.clock(),
        };
        let begun = control.begin_proof(output, None);
        let service = connector
            .service
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        assert_eq!(begun, Ok(()), "{:?}", service.progress_since(0));
        assert_eq!(service.proof_outcome(), None, "under way");
    }

    /// The made-up detailed report: answered after a few seconds; a second
    /// run refused with `busy` while the first is waited for; refused at once
    /// with `missing` under `--mock-detailed=missing`; and run without a
    /// service, which it needs no more than a right.
    #[test]
    fn the_detailed_report_waits_refuses_a_second_and_needs_no_service() {
        use crate::mock::address::DetailedWord;
        let control = |address: Address| MadeUpControl {
            standing: Arc::new(Mutex::new(Standing::new(address, OPENED))),
            service: Arc::new(Mutex::new(
                MadeUp::keeping(OPENED, &*crate::words::Speech::default(), address)
                    .expect("the made-up service"),
            )),
            // Past the moment the `offline` scenario loses its service.
            clock: crate::model::Clock::of(|| OPENED + 5000),
        };
        let offline = control(Address {
            scenario: Scenario::Offline,
            ..Address::default()
        });
        assert!(
            !offline
                .standing
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .answering(OPENED + 5000)
        );
        let first = {
            let offline = offline.clone();
            std::thread::spawn(move || {
                let began = std::time::Instant::now();
                (offline.detailed(true, false, false), began.elapsed())
            })
        };
        // Once the first is waited for, a second is refused at once.
        while !offline
            .standing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .detailing
        {
            std::thread::yield_now();
        }
        assert_eq!(
            offline
                .detailed(false, false, false)
                .map_err(|failure| failure.code),
            Err(FailureCode::Busy)
        );
        let (answer, took) = first.join().expect("the first run");
        let report = answer.expect("a report, without a service");
        assert_eq!(report["load"], true, "{report}");
        assert!(
            report["text"]
                .as_str()
                .is_some_and(|text| text.contains("with load"))
        );
        assert!(took >= Duration::from_millis(super::super::detailed::DETAILED_MS));
        let missing = control(Address {
            detailed: DetailedWord::Missing,
            ..Address::default()
        });
        assert_eq!(
            missing
                .detailed(false, false, false)
                .map_err(|failure| failure.code),
            Err(FailureCode::Missing)
        );
    }

    /// The made-up Windows and service on a clock the test moves, opened,
    /// running or without its service. A command still takes its moment in
    /// real time ([`START_MS`], [`STOP_MS`], [`INSTALL_MS`]); what follows
    /// it, the service back [`RETURNS_AFTER_MS`] later or a minute in which
    /// nothing more happens, is the clock moved by hand.
    struct Made {
        control: MadeUpControl,
        now: Arc<AtomicU64>,
    }

    impl Made {
        /// Opened as `address` says, the clock `after` milliseconds on.
        fn opened(address: Address, after: u64) -> Self {
            let now = Arc::new(AtomicU64::new(OPENED + after));
            let read = Arc::clone(&now);
            Self {
                control: MadeUpControl {
                    standing: Arc::new(Mutex::new(Standing::new(address, OPENED))),
                    service: Arc::new(Mutex::new(
                        MadeUp::keeping(OPENED, &*crate::words::Speech::default(), address)
                            .expect("the made-up service"),
                    )),
                    clock: crate::model::Clock::of(move || read.load(Ordering::SeqCst)),
                },
                now,
            }
        }

        /// Moves the clock on.
        fn later(&self, ms: u64) {
            self.now.fetch_add(ms, Ordering::SeqCst);
        }

        fn now(&self) -> u64 {
            self.now.load(Ordering::SeqCst)
        }

        /// Whether a connection reaches the service now, as one is opened
        /// (`reach`): `connection.connected`, and the service's own commands
        /// answered.
        fn reached(&self) -> Result<(), FailureCode> {
            let mut standing = self
                .control
                .standing
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            reach(&mut standing, &self.control.service, self.now())
        }

        fn connected(&self) -> bool {
            self.reached().is_ok()
        }

        /// Which time the service has been away.
        fn generation(&self) -> u64 {
            self.control
                .standing
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .generation()
        }

        /// What the made-up Windows says of the installed service.
        fn facts(&self) -> ServiceFacts {
            self.control.facts().expect("asked").expect("installed")
        }

        /// The status a connection is answered with now; none where nothing
        /// reaches the service.
        fn status(&self) -> Option<Value> {
            self.reached().ok()?;
            Some(
                self.control
                    .service
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .status(self.now()),
            )
        }

        /// What the service describes itself with now.
        fn info(&self) -> Value {
            self.control
                .service
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .info(self.now())
        }
    }

    /// An address with the made-up Windows' three switches.
    fn switched(scenario: Scenario, start: StartWord, stop: StopWord) -> Address {
        Address {
            scenario,
            start,
            stop,
            ..Address::default()
        }
    }

    /// A running service, two seconds in.
    fn running(start: StartWord, stop: StopWord) -> Made {
        Made::opened(switched(Scenario::Normal, start, stop), 2000)
    }

    /// The `offline` scenario past the moment it lost its service.
    fn without_its_service(start: StartWord) -> Made {
        Made::opened(switched(Scenario::Offline, start, StopWord::Ok), 5000)
    }

    /// Runs `command` in a thread of its own, as the window's errand does:
    /// what it answered, and how long it took.
    fn timed<T: Send + 'static>(
        command: impl FnOnce() -> T + Send + 'static,
    ) -> std::thread::JoinHandle<(T, Duration)> {
        std::thread::spawn(move || {
            let began = std::time::Instant::now();
            let answer = command();
            (answer, began.elapsed())
        })
    }

    /// "takes a moment, and the service is gone when it answers": connected
    /// while Windows asks, gone the way the `offline` scenario loses it - no
    /// status, the service's own commands refused.
    #[test]
    fn a_stop_takes_a_moment_and_the_service_is_gone_when_it_answers() {
        let made = running(StartWord::Ok, StopWord::Ok);
        let control = made.control.clone();
        let stopping = timed(move || control.stop());
        assert!(made.connected());
        assert!(!stopping.is_finished());
        let (answer, took) = stopping.join().expect("the stop");
        assert_eq!(answer, Ok(()));
        assert!(took >= Duration::from_millis(STOP_MS), "{took:?}");
        assert_eq!(made.reached(), Err(FailureCode::Unreachable));
        assert_eq!(made.status(), None);
    }

    /// "stays gone until somebody starts it, and comes back
    /// then": not by itself within a minute; "Dienst starten" brings it
    /// back in a scenario that never lost it; and it can be stopped again.
    #[test]
    fn a_stopped_service_stays_gone_until_it_is_started() {
        let made = running(StartWord::Ok, StopWord::Ok);
        assert_eq!(made.control.stop(), Ok(()));
        assert!(!made.connected());
        made.later(60_000);
        assert!(!made.connected());
        assert_eq!(made.control.start(), Ok(()));
        made.later(RETURNS_AFTER_MS);
        assert_eq!(made.reached(), Ok(()));
        assert_eq!(made.control.stop(), Ok(()));
        assert!(!made.connected());
    }

    /// "brings a service back that regulates, whatever was handed to the BIOS
    /// before": the handover holds for one run of the service (ADR-0037).
    #[test]
    fn a_service_stopped_and_started_regulates_again() {
        let made = running(StartWord::Ok, StopWord::Ok);
        made.control
            .service
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .release(true);
        assert_eq!(made.status().expect("a status")["holding"], "released");
        assert_eq!(made.control.stop(), Ok(()));
        assert_eq!(made.control.start(), Ok(()));
        made.later(RETURNS_AFTER_MS);
        let status = made.status().expect("a status");
        assert_eq!(status.get("holding"), None);
        assert_eq!(status["regulating"], true);
    }

    /// "refuses with what `--mock-stop=` names, and leaves the service running",
    /// and "refuses a missing command line at once": `missing` before Windows
    /// is asked, the others once the moment has passed.
    #[test]
    fn each_refused_stop_leaves_the_service_running() {
        let stops: Vec<_> = [
            (StopWord::Declined, FailureCode::Declined),
            (StopWord::Failed, FailureCode::ElevatedFailed),
            (StopWord::Timeout, FailureCode::Timeout),
            (StopWord::Missing, FailureCode::CliMissing),
        ]
        .into_iter()
        .map(|(word, code)| {
            let made = running(StartWord::Ok, word);
            let control = made.control.clone();
            (word, code, made, timed(move || control.stop()))
        })
        .collect();
        for (word, code, made, stopping) in stops {
            let (answer, took) = stopping.join().expect("the stop");
            assert_eq!(answer, Err(code), "{word:?}");
            if word == StopWord::Missing {
                assert!(took < Duration::from_millis(STOP_MS), "{took:?}");
            } else {
                assert!(took >= Duration::from_millis(STOP_MS), "{word:?} {took:?}");
            }
            made.later(60_000);
            assert!(made.connected(), "{word:?}");
            assert_eq!(made.facts().running, ServiceRunning::Running, "{word:?}");
        }
    }

    /// A stop answers and takes nothing away under `--mock-stop=stays`,
    /// calls a service that is not running stopped and changes nothing, and
    /// is not reached by `--mock-start=`: a stop works where the start is
    /// made to fail.
    #[test]
    fn a_stop_that_takes_nothing_away_answers_all_the_same() {
        let stays = running(StartWord::Ok, StopWord::Stays);
        assert_eq!(stays.control.stop(), Ok(()));
        stays.later(60_000);
        assert!(stays.connected());

        let gone = without_its_service(StartWord::Ok);
        assert!(!gone.connected());
        let before = gone.generation();
        assert_eq!(gone.control.stop(), Ok(()));
        assert!(!gone.connected());
        assert_eq!(gone.generation(), before);

        let declined = running(StartWord::Declined, StopWord::Ok);
        assert_eq!(declined.control.stop(), Ok(()));
        assert!(!declined.connected());
    }

    /// "refuses with what `--mock-start=` names, and leaves the service gone":
    /// `missing` at once, the others once the moment has passed, and a minute
    /// later nothing has come back.
    #[test]
    fn each_refused_start_leaves_the_service_gone() {
        let starts: Vec<_> = [
            (StartWord::Declined, FailureCode::Declined),
            (StartWord::Failed, FailureCode::ElevatedFailed),
            (StartWord::Timeout, FailureCode::Timeout),
            (StartWord::Missing, FailureCode::CliMissing),
            // Another run of the service holds the hardware (ADR-0248; the
            // word decided on 2026-11-15).
            (StartWord::Held, FailureCode::ServiceHeld),
        ]
        .into_iter()
        .map(|(word, code)| {
            let made = without_its_service(word);
            let control = made.control.clone();
            (word, code, made, timed(move || control.start()))
        })
        .collect();
        for (word, code, made, starting) in starts {
            let (answer, took) = starting.join().expect("the start");
            assert_eq!(answer, Err(code), "{word:?}");
            if word == StartWord::Missing {
                assert!(took < Duration::from_millis(START_MS), "{took:?}");
            } else {
                assert!(took >= Duration::from_millis(START_MS), "{word:?} {took:?}");
            }
            made.later(60_000);
            assert!(!made.connected(), "{word:?}");
        }
    }

    /// "calls a service that is running started, and changes nothing" - what
    /// the command line answers for one.
    #[test]
    fn a_start_of_a_running_service_changes_nothing() {
        let made = Made::opened(Address::default(), 0);
        let pid = made.facts().process;
        assert_eq!(made.control.start(), Ok(()));
        made.later(START_MS + RETURNS_AFTER_MS);
        assert!(made.connected());
        assert_eq!(made.generation(), 0);
        assert_eq!(made.facts().process, pid);
    }

    /// What Windows says answers with no service behind the window as well,
    /// and follows the stop and the start: stopped has no process, started
    /// has another - running by Windows' account at once, the
    /// window connected a moment on.
    #[test]
    fn what_windows_says_follows_the_stop_and_the_start() {
        let made = running(StartWord::Ok, StopWord::Ok);
        let first = made.facts().process;
        assert_eq!(made.control.stop(), Ok(()));
        assert!(!made.connected());
        let stopped = made.facts();
        assert_eq!(stopped.running, ServiceRunning::Stopped);
        assert_eq!(stopped.process, None);
        assert_eq!(made.control.start(), Ok(()));
        assert_eq!(made.facts().running, ServiceRunning::Running);
        assert!(!made.connected());
        made.later(RETURNS_AFTER_MS);
        assert!(made.connected());
        let second = made.facts().process;
        assert!(second.is_some());
        assert_ne!(second, first);
    }

    /// Waits until the service has gone for the window, as a restart's
    /// first half takes it.
    fn until_gone(made: &Made) {
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while made.generation() == 0 {
            assert!(
                std::time::Instant::now() < deadline,
                "the service never went"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// "is the stop and then the start, with the timings of both": in between
    /// the service is gone and Windows calls it stopped; answered once
    /// Windows calls it running, and the window connects after - to another
    /// process.
    #[test]
    fn a_restart_is_the_stop_and_then_the_start() {
        let made = running(StartWord::Ok, StopWord::Ok);
        let before = made.facts().process;
        let control = made.control.clone();
        let restarting = timed(move || control.restart());
        assert!(made.connected());
        until_gone(&made);
        assert!(!made.connected());
        assert_eq!(made.facts().running, ServiceRunning::Stopped);
        assert!(!restarting.is_finished());
        let (answer, took) = restarting.join().expect("the restart");
        assert_eq!(answer, Ok(()));
        assert!(
            took >= Duration::from_millis(STOP_MS + START_MS),
            "{took:?}"
        );
        assert_eq!(made.facts().running, ServiceRunning::Running);
        assert!(!made.connected());
        made.later(RETURNS_AFTER_MS);
        assert!(made.connected());
        assert_ne!(made.facts().process, before);
    }

    /// "brings back a service that regulates and counts its running time
    /// afresh".
    #[test]
    fn a_restart_brings_back_a_service_that_regulates_afresh() {
        let made = running(StartWord::Ok, StopWord::Ok);
        made.control
            .service
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .release(true);
        let before = made.status().expect("a status")["uptime_s"]
            .as_i64()
            .expect("seconds");
        assert!(before > 3600, "{before}");
        assert_eq!(made.control.restart(), Ok(()));
        made.later(RETURNS_AFTER_MS + 2000);
        let status = made.status().expect("a status");
        assert_eq!(status["regulating"], true);
        assert_eq!(status.get("holding"), None);
        assert!(
            status["uptime_s"]
                .as_i64()
                .is_some_and(|uptime| uptime < 10),
            "{status}"
        );
    }

    /// A restart ends at a stop that did not work, with the service still
    /// there; leaves the service stopped where the start half fails; stops a
    /// disabled service and cannot bring it back; and refuses a missing
    /// command line at once, before anything is asked.
    #[test]
    fn a_restart_that_fails_leaves_the_service_as_its_failure_says() {
        let declined = running(StartWord::Ok, StopWord::Declined);
        let failed = running(StartWord::Failed, StopWord::Ok);
        let disabled = Made::opened(
            Address {
                service: ServiceWord::Disabled,
                ..Address::default()
            },
            2000,
        );
        let restarts: Vec<_> = [&declined, &failed, &disabled]
            .into_iter()
            .map(|made| {
                let control = made.control.clone();
                timed(move || control.restart())
            })
            .collect();
        let answers: Vec<_> = restarts
            .into_iter()
            .map(|restart| restart.join().expect("the restart").0)
            .collect();
        assert_eq!(
            answers,
            [
                Err(FailureCode::Declined),
                Err(FailureCode::ElevatedFailed),
                Err(FailureCode::ElevatedFailed),
            ]
        );
        assert!(declined.connected());
        assert_eq!(declined.facts().running, ServiceRunning::Running);
        failed.later(60_000);
        assert!(!failed.connected());
        assert_eq!(failed.facts().running, ServiceRunning::Stopped);
        let facts = disabled.facts();
        assert_eq!(facts.running, ServiceRunning::Stopped);
        assert_eq!(facts.start_type, ServiceStartType::Disabled);

        let missing = running(StartWord::Missing, StopWord::Ok);
        let (answer, took) = timed({
            let control = missing.control.clone();
            move || control.restart()
        })
        .join()
        .expect("the restart");
        assert_eq!(answer, Err(FailureCode::CliMissing));
        assert!(took < Duration::from_millis(STOP_MS), "{took:?}");
        assert!(missing.connected());
    }

    /// A service that runs and does not answer is restarted: the window's
    /// own errand, answered with no service behind the window.
    #[test]
    fn a_service_that_runs_and_does_not_answer_is_restarted() {
        let made = running(StartWord::Silent, StopWord::Ok);
        assert_eq!(made.control.stop(), Ok(()));
        assert_eq!(made.control.start(), Ok(()));
        made.later(5000);
        assert_eq!(made.facts().running, ServiceRunning::Running);
        assert!(!made.connected());
        assert_eq!(made.control.restart(), Ok(()));
        assert_eq!(made.facts().running, ServiceRunning::Running);
    }

    /// The two questions about accounts are answered also without a
    /// service: they are asked of Windows.
    #[test]
    fn the_accounts_are_looked_up_without_a_service() {
        let made = without_its_service(StartWord::Ok);
        assert!(!made.connected());
        assert_eq!(
            made.control.account_sid(r"BUILTIN\Users").as_deref(),
            Some("S-1-5-32-545")
        );
        assert_eq!(made.control.account_sid("nobody"), None);
        assert_eq!(
            made.control.account_names(&[
                "S-1-5-32-545".to_owned(),
                "S-1-5-21-1000-2000-3000-1077".to_owned(),
                "S-1-5-21-1000-2000-3000-1001".to_owned(),
            ]),
            [
                Some(r"VORDEFINIERT\Benutzer".to_owned()),
                None,
                Some(r"PC\Bediener".to_owned()),
            ]
        );
    }

    /// "what the made-up command line answers": the window's own build where
    /// nothing else is asked, none for `missing`, and for `older` the
    /// window's version with an older commit and its day.
    #[test]
    fn the_command_line_names_the_window_s_build_none_or_an_older_one() {
        use crate::builds::{Compared, Named, compare};
        fn named(build: &ProgramBuild) -> Named<'_> {
            Named {
                commit: &build.commit,
                committed: &build.committed,
            }
        }
        let mine = window_build();
        let same = cli_build(CliWord::Ok).expect("a build");
        assert_eq!(same, mine);
        assert_eq!(
            compare(Some(named(&same)), Some(named(&mine))),
            Compared::Same
        );
        assert_eq!(cli_build(CliWord::Missing), None);
        let older = cli_build(CliWord::Older).expect("a build");
        assert_eq!(older.version, mine.version);
        assert_eq!(
            compare(Some(named(&older)), Some(named(&mine))),
            Compared::Older
        );
    }

    /// The command line's build is answered with no service behind the
    /// window, and combines with `--mock-service=older`: a window newer than
    /// both, which are one build.
    #[test]
    fn the_command_line_is_answered_without_a_service_and_beside_an_older_one() {
        use crate::builds::{Compared, Named, compare};
        let made = Made::opened(
            Address {
                scenario: Scenario::Offline,
                cli: CliWord::Older,
                ..Address::default()
            },
            5000,
        );
        assert!(!made.connected());
        assert_eq!(
            made.control
                .cli_build()
                .map(|build| build.commit)
                .as_deref(),
            Some("3a1c9e2")
        );
        assert_eq!(made.control.window_build().commit, "abc1234");

        let both = Made::opened(
            Address {
                cli: CliWord::Older,
                service: ServiceWord::Older,
                ..Address::default()
            },
            2000,
        );
        let info = both.info();
        let service = Named {
            commit: info["build"]["commit"].as_str().expect("a commit"),
            committed: info["build"]["committed"].as_str().expect("a day"),
        };
        let mine = both.control.window_build();
        assert_eq!(
            compare(
                Some(service),
                Some(Named {
                    commit: &mine.commit,
                    committed: &mine.committed,
                })
            ),
            Compared::Older
        );
        let line = both.control.cli_build().expect("a build");
        assert_eq!(line.commit, service.commit);
        assert_eq!(line.committed, service.committed);
    }

    /// The window's memory follows the clock - another figure five seconds
    /// on - and is answered with no service behind the window as well, the
    /// service's figure gone with the service, as there is no status.
    #[test]
    fn the_window_s_memory_follows_the_clock_without_a_service() {
        let made = Made::opened(Address::default(), 0);
        let first = made.control.memory_held();
        made.later(5000);
        let second = made.control.memory_held();
        assert!(first.bytes.is_some());
        assert_ne!(second.bytes, first.bytes);

        let gone = Made::opened(
            Address {
                scenario: Scenario::Offline,
                ..Address::default()
            },
            6000,
        );
        assert!(!gone.connected());
        assert!(
            gone.control
                .memory_held()
                .bytes
                .is_some_and(|bytes| bytes > 0)
        );
        assert_eq!(gone.status(), None);
    }

    /// The made-up service under `--mock-driver=` and `--mock-install=`, two
    /// seconds in, and what it warns of now.
    fn with_driver(driver: DriverWord, install: InstallWord, stop: StopWord) -> Made {
        Made::opened(
            Address {
                stop,
                driver,
                install,
                ..Address::default()
            },
            2000,
        )
    }

    fn warnings(made: &Made) -> Value {
        made.info()["warnings"].clone()
    }

    /// A missing driver is installed the same way, and `--mock-stop=` does
    /// not reach it: the restart after the setup goes through.
    #[test]
    fn a_missing_driver_is_installed_and_a_refused_stop_does_not_reach_it() {
        let missing = with_driver(DriverWord::Missing, InstallWord::Ok, StopWord::Ok);
        let declined = with_driver(DriverWord::Outdated, InstallWord::Ok, StopWord::Declined);
        let installs: Vec<_> = [&missing, &declined]
            .into_iter()
            .map(|made| {
                let control = made.control.clone();
                timed(move || control.install_driver())
            })
            .collect();
        for (made, install) in [&missing, &declined].into_iter().zip(installs) {
            let (answer, took) = install.join().expect("the installation");
            assert_eq!(answer, Ok(()));
            assert!(
                took >= Duration::from_millis(INSTALL_MS + STOP_MS + START_MS),
                "{took:?}"
            );
            assert!(!made.connected());
            made.later(RETURNS_AFTER_MS);
            assert!(made.connected());
            assert_eq!(made.info()["driver"]["usable"], true);
            assert_eq!(warnings(made), json!([]));
        }
    }

    /// "refuses with what `--mock-install=` names, and changes nothing": the
    /// window keeps its connection, the driver its warning.
    #[test]
    fn a_refused_installation_changes_nothing() {
        let refusals: Vec<_> = [
            (InstallWord::Declined, FailureCode::Declined),
            (InstallWord::Failed, FailureCode::ElevatedFailed),
            // A setup refused for its checksum (the word decided on
            // 2026-11-15).
            (InstallWord::Altered, FailureCode::SetupAltered),
        ]
        .into_iter()
        .map(|(word, code)| {
            let made = with_driver(DriverWord::Outdated, word, StopWord::Ok);
            let control = made.control.clone();
            (code, made, timed(move || control.install_driver()))
        })
        .collect();
        for (code, made, install) in refusals {
            let (answer, took) = install.join().expect("the installation");
            assert_eq!(answer, Err(code));
            assert!(took >= Duration::from_millis(INSTALL_MS), "{took:?}");
            made.later(60_000);
            assert!(made.connected());
            assert_eq!(warnings(&made), json!(["driver_outdated"]));
        }
    }
}
