// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The IPC server: the named pipe, the sessions, and what they may ask.
//!
//! # It never touches the hardware lock
//!
//! Client threads read from a board the control loop writes to, not from the
//! machine. That is not an optimisation, it is the rule: a request must never
//! be able to delay a hand-back, and a client that asked for something slow
//! must never be able to hold up the loop or the suspend notification.
//!
//! The one method that changes something - `config.put` - writes a file and
//! replaces a value the control loop reads at the top of its next cycle. It
//! does not reach for the hardware lock either: the loop applies the new
//! configuration when it gets there, which is at most one cycle away.
//!
//! # What this build offers
//!
//! The session, the two system questions, the sensor list and its frames, the
//! configuration and changes to it. Everything else in the protocol answers
//! `method_not_found` with a message saying so - honest for a build that does
//! not have it, and distinguishable from a method that will never exist
//! (`docs/02-architecture/ipc.md`).

mod board;
mod handlers;

use handlers::alarms::acknowledged;
use handlers::calibration::bench;
use handlers::config::configuration;
pub(crate) use handlers::config::say_loaded;
use handlers::controls::regulation;
use handlers::report::{about, hello, lines_of, reported, status_of};
pub(crate) use handlers::sensors::Busiest;
use handlers::sensors::{layout_of, listed, past};
mod rights;
mod session;
mod transport;

pub(crate) use board::Board;
pub(crate) use rights::AUDIT;
use rights::{REGULATION, WRITING, guarded, permitted};
use session::Session;
pub(crate) use session::{Clients, Refused};
/// For the logging test that reads what a connection's lines carry.
#[cfg(test)]
pub(crate) use transport::connection_span;
pub(crate) use transport::start;

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

/// Now, in milliseconds since the Unix epoch.
pub(crate) fn now_ms() -> u64 {
    let since = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

use hwcockpit_engine::model::ControlId;
use hwcockpit_ipc::error_code as code;
use hwcockpit_ipc::{
    ChipInfo, ConfigChanged, DriverInfo, GraphicsInfo, Id, ProcessorInfo, RescanStarted, Response,
    Right, RpcError, SessionRights,
};
// A request read whole, as the tests build one (`Call::of`).
#[cfg(test)]
use hwcockpit_ipc::Request;

use crate::calibrating::{Desk, News};
use crate::history::Recorder;
use crate::logbuffer::Buffer;
use crate::logging::{Logging, Throttle};
use crate::network::Networks;
use crate::settings::Settings;
use crate::storage::Drives;
use serde_json::{Value, json};
use tracing::{debug, error, info, warn};

/// Facts about the service that do not change while it runs.
#[derive(Debug, Clone)]
pub(crate) struct Facts {
    /// Version of the service.
    pub(crate) service: String,
    /// State of the kernel driver.
    pub(crate) driver: DriverInfo,
    /// The chips that were found.
    pub(crate) chips: Vec<ChipInfo>,
    /// Language-neutral codes the interface should point out.
    pub(crate) warnings: Vec<String>,
    /// The processor whose temperature the emergency rule watches, when it
    /// can be read (ADR-0020).
    pub(crate) processor: Option<ProcessorInfo>,
    /// The emergency rule as this machine gives it; `None` when it has no
    /// source. What it runs with depends on the configuration as well, so
    /// its description is made when somebody asks
    /// (`crate::emergency::describe`, ADR-0142).
    pub(crate) emergency: Option<crate::emergency::Given>,
    /// The graphics that are read (ADR-0024).
    pub(crate) graphics: Vec<GraphicsInfo>,
    /// Their readings that declare how far they are to be trusted, as the
    /// graphics classes said when they were opened (`Found::trust`): the
    /// NVIDIA fans read through the newer coolers' interface.
    pub(crate) graphics_trust: Vec<hwcockpit_ipc::SourceTrust>,
    /// The NVIDIA coolers a proof run may prove by their card's model
    /// (ADR-0188): shared with the cards' readings, which keep each one's
    /// level up to date.
    pub(crate) cards: crate::nvidia::Models,
    /// The memory devices the firmware names, read once at start
    /// (ADR-0154).
    pub(crate) memory_modules: Vec<hwcockpit_ipc::MemoryModule>,
    /// The memory modules' temperatures as the scan at start found them
    /// (ADR-0180); `None` where the firmware names no DDR3, DDR4 or DDR5.
    pub(crate) module_temperatures: Option<hwcockpit_ipc::ModuleTemperatures>,
    /// What that scan did on the bus, call by call (ADR-0160): the
    /// diagnostic report shows it rather than scanning a second time; `None`
    /// before the start looked, and in a recovery run.
    pub(crate) module_scan: Option<crate::memory::BusScan>,
    /// The board the firmware names, read once at start (ADR-0159).
    pub(crate) board: Option<hwcockpit_ipc::BoardInfo>,
    /// The Windows the service runs on, read once at start (ADR-0210).
    pub(crate) windows: Option<hwcockpit_ipc::WindowsInfo>,
    /// The power plan and mode, followed while the service runs (ADR-0210).
    pub(crate) power_plan: crate::power_plan::Shared,
    /// The chips proven on this machine (ADR-0173): shared with the
    /// backend, so a run that has just passed lifts its marks at once.
    pub(crate) proven: crate::proven::Proven,
    /// Which device holds which place, and the board, as kept in
    /// `state\places.json` (ADR-0228): shared with the start and the thread
    /// that writes the places down, read for an import's check and an
    /// export.
    pub(crate) places: crate::places::KeptPlaces,
    /// The devices that cannot be told apart from another of the machine,
    /// by prefix, `gpu/nvidia/<n>` (ADR-0228): their outputs carry
    /// `writing: unassigned` and are not regulated.
    pub(crate) unassigned: Vec<String>,
    /// What programs asked to deliver, and what they delivered (ADR-0214):
    /// shared with the source that reads it.
    pub(crate) external: crate::external::Deliveries,
    /// The USB devices found last (ADR-0182): shared with their source,
    /// which lists them again when one comes or goes.
    pub(crate) usb: crate::usb::Found,
    /// The batteries as their source read them last (ADR-0186): shared with
    /// it, which says when what is static or what they do changed.
    pub(crate) batteries: crate::battery::Found,
    /// The board's embedded controller (ADR-0181): shared with its source,
    /// which says when the switch or a stop changed what it does.
    pub(crate) embedded_controller: crate::embedded::Status,
    /// An ASUS notebook's fans, read through its firmware (ADR-0185): shared
    /// with their source, which says when the switch or a stop changed what
    /// it does, and keeps the record of its calls for the report.
    pub(crate) notebook_fans: crate::notebook_fans::Status,
    /// The SMU's power table (ADR-0183): shared with the part that
    /// reads it, which says when the switch, a check or a stop changed what
    /// it does. `system.info` carries it in `processor.smu`.
    pub(crate) smu: crate::smu::Shared,
    /// Whether the watchdog and the suspend notification are running
    /// (ADR-0082).
    pub(crate) guarded: bool,
    /// Whether the data directory was made the service's own (ADR-0221).
    pub(crate) secured: bool,
    /// Whether the state file could be read at the start, so that this run
    /// may write at all (ADR-0223, C).
    pub(crate) readable: bool,
}

impl Facts {
    /// Every source that declares how far its readings are to be trusted
    /// (ADR-0047), worked out from what the facts already hold, so that
    /// there is one path to the statement and not two that could drift: a
    /// mainboard chip not confirmed against a dump, at its level; and on AMD
    /// the processor's temperatures, Tctl and the chiplets, read through a
    /// register path found by measuring and written into drivers rather
    /// than documented by the vendor (ADR-0046) - declared "from tables",
    /// since no dump of a processor stands for this hardware. Intel's
    /// are in the vendor's manual and declare nothing.
    pub(crate) fn sources(&self) -> Vec<hwcockpit_ipc::SourceTrust> {
        let chips = self
            .chips
            .iter()
            .filter(|chip| !chip.trusted())
            .map(|chip| hwcockpit_ipc::SourceTrust {
                prefix: format!("{}/", chip.prefix),
                trust: chip.trust.clone(),
            });
        // And the values of the SMU's table beside them (ADR-0183): their
        // words are the template's, checked against no record of this
        // hardware; the SoC's temperature is under `cpu/0/temp/` already.
        let processor = self
            .processor
            .as_ref()
            .filter(|processor| processor.vendor == "amd")
            .into_iter()
            .flat_map(|_| {
                [
                    "cpu/0/temp/",
                    "cpu/0/current/",
                    "cpu/0/clock/fabric",
                    "cpu/0/clock/uncore",
                    "cpu/0/clock/memory",
                ]
            })
            .map(|prefix| hwcockpit_ipc::SourceTrust {
                prefix: prefix.to_owned(),
                trust: "from-tables".to_owned(),
            });
        // And the processor's telemetry (ADR-0184): every reading of a pair
        // read on Intel's description alone, and every one no record has
        // shown right - on Meteor Lake its throughputs -, carry "from tables".
        let telemetry = self
            .processor
            .as_ref()
            .and_then(|processor| processor.telemetry.as_ref())
            .map(crate::telemetry::trust)
            .unwrap_or_default();
        // And every USB device read, at its level: "from tables" until its
        // own arithmetic says more (ADR-0182, ADR-0043). And the fans of an
        // ASUS notebook not listed, read behind the switch: "from tables",
        // their firmware's status query read on no table (ADR-0185). And an
        // NVIDIA card's fans read through the newer coolers' interface, on
        // the template's layout alone (2026-10-21).
        chips
            .chain(processor)
            .chain(telemetry)
            .chain(self.usb.sources())
            .chain(self.notebook_fans.sources())
            .chain(self.graphics_trust.iter().cloned())
            .collect()
    }

    /// Why nothing may be taken over, or `None` when it may: the data
    /// directory is not the service's own (ADR-0221), the state file could
    /// not be read (ADR-0223, C), a safeguard did not start (ADR-0082), or
    /// the emergency rule has no source (ADR-0020).
    ///
    /// With any of them nothing is taken over - not by the loop, and not by a
    /// calibration or an identification either (ADR-0020).
    pub(crate) fn unarmed(&self) -> Option<&'static str> {
        crate::control::or_unreadable(
            crate::control::unarmed(self.secured, self.guarded, self.emergency.is_some()),
            self.readable,
        )
    }

    /// Records that a safeguard did not start, for the interface to point
    /// out (ADR-0082).
    pub(crate) fn unguarded(&mut self) {
        self.guarded = false;
        self.warnings.push("unguarded".to_owned());
    }

    /// Records what is missing of what a takeover needs: the safeguards
    /// (ADR-0082) and a data directory of the service's own (ADR-0221).
    pub(crate) fn record_safeguards(&mut self, guarded: bool, secured: bool) {
        if !guarded {
            self.unguarded();
        }
        if !secured {
            self.unsecured();
        }
    }

    /// Records that the data directory could not be made the service's own,
    /// so this run only reads, for the interface to point out (ADR-0221).
    pub(crate) fn unsecured(&mut self) {
        self.secured = false;
        self.warnings.push("data_directory_unsafe".to_owned());
    }
}

/// Everything a client may reach.
///
/// One value rather than four parameters threaded through five functions -
/// and the list grows with every method the protocol gains. Cloning it is
/// cheap: every part of it is a handle to something shared.
#[derive(Debug, Clone)]
pub(crate) struct Service {
    /// What the control loop publishes.
    pub(crate) board: Board,
    /// What does not change while the service runs.
    pub(crate) facts: Facts,
    /// The hour of readings.
    pub(crate) history: Recorder,
    /// The configuration in force.
    pub(crate) settings: Settings,
    /// Calibrations asked for, and how they are going (F-004, F-055).
    pub(crate) calibrations: Desk,
    /// The log file, and the way to change how much goes into it.
    pub(crate) logging: Logging,
    /// Where `sensors.rescan` leaves its request for the loop (ADR-0027).
    pub(crate) rescan: Rescan,
    /// Whether everything is in the firmware's hands on request (ADR-0037).
    pub(crate) released: Release,
    /// Where `controls.reclaim` leaves its request for the loop (ADR-0065).
    pub(crate) reclaim: Reclaim,
    /// Who may build the diagnostic report right now (ADR-0068).
    pub(crate) reports: Reports,
    /// What the drives last said about themselves (F-034, ADR-0033).
    pub(crate) drives: Drives,
    /// And the network interfaces (F-036, ADR-0035).
    pub(crate) interfaces: Networks,
    /// The last reading of every process's processor time, for the share
    /// the next question about the busiest programs is answered with
    /// (ADR-0155).
    pub(crate) busiest: Busiest,
    /// The last lines the service said (ADR-0034).
    pub(crate) log: Buffer,
    /// What clients had refused, held to a line a minute (ADR-0202).
    pub(crate) refusals: Refusals,
}

/// Something a client may cause again and again, held to a line a minute per
/// account (ADR-0202): a request refused, per method, and a connection
/// refused or closed for how it behaved, per reason.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Refusal {
    /// A write request ended with an error: the audit's line.
    Request {
        /// The account that asked.
        user: String,
        /// What it asked for, one of [`WRITING`].
        method: String,
    },
    /// A connection refused or closed: a warning, which names no account
    /// (ADR-0203).
    Connection {
        /// The account it was.
        user: String,
        /// Why, a code: `too_many_clients`, `account_full`, `flooding`,
        /// `too_much`, `oversized`.
        why: &'static str,
    },
    /// A message to a client that could not be sent as it was: a warning,
    /// which names no account (ADR-0203). A client can cause it again and
    /// again by asking again.
    Unsent {
        /// The account the session is.
        user: String,
        /// Why, a code: `too_large`, `unwritable`.
        why: &'static str,
    },
}

/// The refusals of every connection together: one account over eight
/// connections is one account (ADR-0202).
#[derive(Debug, Clone, Default)]
pub(crate) struct Refusals(Arc<Mutex<Throttle<Refusal>>>);

impl Refusals {
    /// Notes a refusal. `Some` if its line is to be written, with how many
    /// of the same were held back in the minute before; `None` if it is held
    /// back itself.
    pub(crate) fn note(&self, refusal: Refusal, now: Instant) -> Option<u64> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .note(refusal, now)
    }

    /// Says how many were held back, for every refusal whose minute is over.
    ///
    /// Asked with every request and every connection, and on a timer of its
    /// own ([`Self::say_until_stopped`]), so a count is said soon after its
    /// minute is over whether or not a client still talks to the service.
    pub(crate) fn say_over(&self, now: Instant) {
        let over = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .over(now);
        for (refusal, held_back) in over {
            match refusal {
                Refusal::Request { user, method } => info!(
                    target: AUDIT,
                    user,
                    method,
                    held_back,
                    "write requests refused again in the last minute"
                ),
                Refusal::Connection { why, .. } => warn!(
                    why,
                    held_back, "connections refused again in the last minute"
                ),
                Refusal::Unsent { why, .. } => warn!(
                    why,
                    held_back, "messages that could not be sent again in the last minute"
                ),
            }
        }
    }

    /// Says the counts on a timer of its own, until `wait` says the service
    /// is stopping - and then every count still held back, minute over or
    /// not (ADR-0202).
    ///
    /// The requests and connections that ask [`Self::say_over`] are not
    /// enough on their own: after the last client is gone nobody asks, and
    /// a count stayed unsaid until somebody connected again, or for good.
    /// With a look every [`REFUSALS_LOOKED_AT`], a count is said at most
    /// that long after its minute is over.
    ///
    /// `wait` sleeps for the interval and answers whether a stop was asked;
    /// `now` is the clock. Both are parameters so that a test can step
    /// through a minute without spending one.
    pub(crate) fn say_until_stopped(
        &self,
        mut wait: impl FnMut(Duration) -> bool,
        mut now: impl FnMut() -> Instant,
    ) {
        while !wait(REFUSALS_LOOKED_AT) {
            self.say_over(now());
        }
        self.say_over(now() + crate::logging::THROTTLE_WINDOW);
    }
}

/// How often the refusals' counts are looked at without a client
/// (ADR-0202, [`Refusals::say_until_stopped`]).
pub(crate) const REFUSALS_LOOKED_AT: Duration = Duration::from_secs(10);

/// A request to enumerate the hardware again (`sensors.rescan`, ADR-0027).
///
/// Left here by the protocol and taken by the control loop at the top of its
/// next cycle - the protocol thread never touches the hardware. Asking twice
/// before the loop gets round to it is one rescan, not two.
#[derive(Debug, Clone, Default)]
pub(crate) struct Rescan(Arc<AtomicBool>);

impl Rescan {
    /// Asks for a rescan.
    pub(crate) fn ask(&self) {
        self.0.store(true, Ordering::Release);
    }

    /// Whether one was asked for since the last look, and forgets it.
    pub(crate) fn take(&self) -> bool {
        self.0.swap(false, Ordering::AcqRel)
    }
}

/// The right to build the diagnostic report, held by one request at a time.
///
/// The report detects both chip slots, reads a register block from each, and
/// asks every drive on the machine what it is (`diagnose::build`). Two of those
/// at once means two register blocks over one bus lock, and the drive part is
/// the very read ADR-0060 moved onto threads of its own because it can hang.
///
/// Serialised and nothing more (ADR-0068). The report is not read from the
/// snapshot, and deliberately: it reads registers and not sensor values, and
/// its whole purpose is to show what the hardware says rather than what this
/// service made of it (ADR-0043). A second asker is told `busy`, which is the
/// same answer a running calibration gives.
#[derive(Debug, Clone, Default)]
pub(crate) struct Reports(Arc<AtomicBool>);

/// The right to build one report, given back when it is dropped.
pub(crate) struct Building(Arc<AtomicBool>);

impl Reports {
    /// Claims the right, or `None` where somebody else holds it.
    pub(crate) fn claim(&self) -> Option<Building> {
        (!self.0.swap(true, Ordering::AcqRel)).then(|| Building(Arc::clone(&self.0)))
    }
}

impl Drop for Building {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Outputs somebody has asked to take back after a foreign write
/// (`controls.reclaim`, ADR-0065).
///
/// Shaped like [`Rescan`] and for the same reason: the protocol leaves the
/// request, the control loop carries it out at the top of its next pass, and
/// no protocol thread ever touches the hardware. Asking twice before the loop
/// gets round to it is one request.
#[derive(Debug, Clone, Default)]
pub(crate) struct Reclaim(Arc<Mutex<BTreeSet<ControlId>>>);

impl Reclaim {
    /// Asks for these outputs back.
    pub(crate) fn ask(&self, controls: impl IntoIterator<Item = ControlId>) {
        let mut wanted = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        wanted.extend(controls);
    }

    /// What was asked for since the last look, and forgets it.
    pub(crate) fn take(&self) -> Vec<ControlId> {
        let mut wanted = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *wanted).into_iter().collect()
    }
}

/// Whether everything has been handed to the firmware on request
/// (`controls.release_all` / `controls.resume`, ADR-0037).
///
/// A state rather than a request, which is what sets it apart from
/// [`Rescan`]: the protocol sets it and reads it back, the control loop
/// follows it at the top of every pass. The hardware is touched by the
/// loop, never here.
///
/// It holds for this run of the service. A restart regulates again - the
/// state file is about what was taken over, not about somebody's wish to
/// keep hands off.
#[derive(Debug, Clone, Default)]
pub(crate) struct Release(Arc<AtomicBool>);

impl Release {
    /// Asks for everything to go back to the firmware, or for regulation to
    /// resume. Returns whether this changed anything.
    pub(crate) fn set(&self, released: bool) -> bool {
        self.0.swap(released, Ordering::AcqRel) != released
    }

    /// Whether everything is meant to be in the firmware's hands.
    pub(crate) fn wanted(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// What a dispatched request leads to beyond its answer.
#[derive(Debug, PartialEq, Eq)]
enum After {
    /// Carry on.
    Continue,
    /// Answer and then close the connection.
    Close,
}

/// One request as the service answers it: the fields of its envelope, and
/// its parameters as they came ([`Params`]).
///
/// The service's own shape of a [`hwcockpit_ipc::Request`], which carries its
/// parameters read whole as a `Value` (decided on 2026-11-14). A request from
/// the pipe carries the message itself instead, and the handler of its method
/// reads the parameters from those bytes straight into the method's type
/// ([`params_of`]).
#[derive(Debug, Clone)]
pub(crate) struct Call<'a> {
    /// Must be `2.0`.
    pub(crate) jsonrpc: String,
    /// Absent for a notification from the client, which is not acted on.
    pub(crate) id: Option<Id>,
    /// The method being called.
    pub(crate) method: String,
    /// Its parameters, unread.
    pub(crate) params: Params<'a>,
}

#[cfg(test)]
impl<'a> Call<'a> {
    /// A request read whole already, as a test builds one.
    pub(crate) fn of(request: &'a Request) -> Self {
        Self {
            jsonrpc: request.jsonrpc.clone(),
            id: request.id.clone(),
            method: request.method.clone(),
            params: Params::Read(request.params.as_ref()),
        }
    }
}

/// The parameters of a request, as its method's handler finds them
/// ([`params_of`]).
#[derive(Debug, Clone, Copy)]
pub(crate) enum Params<'a> {
    /// Read already, or absent: a [`hwcockpit_ipc::Request`] read whole, as a
    /// test builds one, and a request refused before its parameters were
    /// read.
    Read(Option<&'a Value>),
    /// The whole message as it came over the pipe, checked by the transport
    /// as a `Value` would be checked and not kept as one: the
    /// parameters are read from these bytes into the method's type, and
    /// nowhere into a `Value` (decided on 2026-11-14).
    Message(&'a [u8]),
}

/// Answers one request read whole, as the tests build one ([`dispatched`]);
/// the pipe's requests come through [`answer`] as a [`Call`].
#[cfg(test)]
fn dispatch(service: &Service, session: &mut Session, request: &Request) -> (Response, After) {
    dispatched(service, session, &Call::of(request))
}

/// Answers one request.
///
/// Free of the pipe on purpose: everything the protocol decides happens here,
/// where a test can put a request in and look at what comes out. This part
/// decides whether the request is one to answer at all; [`route`] answers it.
///
/// Every request that would change something is written down with who asked,
/// what for and how it ended - refusals included, because an account trying
/// what it may not is exactly what an audit is for. Every other one is written
/// down at `debug`, with how long it took to answer.
fn dispatched(service: &Service, session: &mut Session, request: &Call<'_>) -> (Response, After) {
    let began = Instant::now();
    let (answer, after) = admitted(service, session, request);
    let now = Instant::now();
    service.refusals.say_over(now);
    if let Some((method, outcome)) = audit_entry(request, &answer) {
        if answer.error.is_none() {
            info!(
                target: AUDIT,
                user = session.user.as_str(),
                method,
                outcome,
                "write request"
            );
        } else if let Some(held_back) = service.refusals.note(
            Refusal::Request {
                user: session.user.clone(),
                method: method.to_owned(),
            },
            now,
        ) {
            // A refusal is the audit's as well, the first of a minute with
            // its time and the rest as a number (ADR-0202).
            info!(
                target: AUDIT,
                user = session.user.as_str(),
                method,
                outcome,
                held_back,
                "write request"
            );
        }
    } else if crate::logging::debug_wanted() {
        // It names the account, so it is the audit's (ADR-0084) - and asked
        // for only while the log is at `debug`, or the audit would fill with
        // every read of every window.
        debug!(
            target: AUDIT,
            user = session.user.as_str(),
            method = spoken(&request.method),
            outcome = outcome_of(&answer),
            took_us = began.elapsed().as_micros(),
            "request"
        );
    }
    (answer, after)
}

/// Answers one message from a client, if it is one to answer.
///
/// A message without an identifier is a notification, and a notification
/// from a client is not acted on: `Request::id` has said so since the
/// protocol was written, JSON-RPC forbids an answer to one, and nothing in
/// HardwareCockpit sends one. What it would have done until now is worse than
/// nothing - a `config.put` that ran and whose refusal or conflict nobody was
/// told about, because there was no identifier to answer.
fn answer(
    service: &Service,
    session: &mut Session,
    request: &Call<'_>,
) -> Option<(Response, After)> {
    if request.id.is_none() {
        debug!(
            method = spoken(&request.method),
            "a notification from a client is not acted on"
        );
        return None;
    }
    Some(dispatched(service, session, request))
}

/// Longest method name a request may carry. The longest in the protocol,
/// `config.restore_backup`, has 21 characters.
const MAX_METHOD: usize = 64;

/// Whether a method name has the shape every method of the protocol has:
/// short, lower case, words joined by dots and underscores.
///
/// Asked before anything else is done with the name. The frame allows four
/// mebibytes, and a name that size went whole into the `debug` line of every
/// request, from there into the buffer `log.tail` reads - a thousand of them is
/// gigabytes - and back out again in the answer `method_not_found` gives, which
/// was then too large to send. Anybody who may connect could do that, the right
/// to read is enough.
fn well_formed_method(method: &str) -> bool {
    !method.is_empty()
        && method.len() <= MAX_METHOD
        && method
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._".contains(&byte))
}

/// A method name as the log may repeat it: as it came, if it has the shape of
/// one, and otherwise not at all.
fn spoken(method: &str) -> &str {
    if well_formed_method(method) {
        method
    } else {
        "(malformed)"
    }
}

/// How a request ended, in one word: `ok`, or the code it was refused with.
fn outcome_of(answer: &Response) -> &str {
    answer
        .error
        .as_ref()
        .map_or("ok", |error| error.message.as_str())
}

/// What the audit says about a request: its method and how it ended - or
/// nothing, for a request that changes nothing.
fn audit_entry<'a>(request: &'a Call<'_>, answer: &'a Response) -> Option<(&'a str, &'a str)> {
    WRITING
        .contains(&request.method.as_str())
        .then(|| (request.method.as_str(), outcome_of(answer)))
}

/// Decides whether a request is one to answer at all; [`route`] answers it.
fn admitted(service: &Service, session: &mut Session, request: &Call<'_>) -> (Response, After) {
    // Anything a session says keeps its leases alive, not only `session.ping`
    // (`ipc.md`, section 7): a window busy asking for things is still there.
    service.calibrations.renew(session.id, Instant::now());
    if let Some(refused) = turned_away(session, request) {
        return refused;
    }
    // Let through: counted against its pace from now on.
    if let Some(pace) = paced(&request.method).and_then(|at| session.paced.get_mut(at)) {
        pace.asked(Instant::now());
    }
    let id = request.id.clone();
    route(service, session, request, id)
}

/// Where a method stands among the methods the service paces
/// ([`hwcockpit_ipc::PACED`]); `None` for every other.
fn paced(method: &str) -> Option<usize> {
    hwcockpit_ipc::PACED
        .iter()
        .position(|paced| *paced == method)
}

/// The refusal of a method the service paces, asked by a session that was let
/// ask it twice within the last second already (decided on 2026-11-14):
/// `too_often`, the method and how long until it may be asked again, and the
/// connection stays.
///
/// `sensors.history` and `diagnostics.report` are each a lot of work for one
/// request - an hour of up to 32 sensors, a report that reads registers and
/// drives afresh - and a reader could ask for them as often as the
/// connection's hundred requests a second allowed. The window's bridge and
/// the command line keep to the pace (`hwcockpit_ipc::Pace`); the window
/// puts every report on a connection of its own.
fn too_soon(session: &Session, request: &Call<'_>, now: Instant) -> Option<(Response, After)> {
    let wait = session.paced.get(paced(&request.method)?)?.wait(now);
    if wait.is_zero() {
        return None;
    }
    Some((
        Response::failed(
            request.id.clone(),
            RpcError::with_data(
                code::TOO_OFTEN,
                "too_often",
                json!({
                    "method": request.method,
                    // Up, so that a client waiting this long is let through.
                    "wait_ms": u64::try_from(wait.as_micros().div_ceil(1000)).unwrap_or(u64::MAX),
                }),
            ),
        ),
        After::Continue,
    ))
}

/// The refusal a request gets before its method's handler is asked, or
/// `None` where it goes on to [`route`].
///
/// **Nothing here reads the parameters**, and that is what it is for: the
/// transport asks it with the envelope alone, before the parameters are read at
/// all, and refuses what it refuses without them (`answered` in
/// `crates/hwcockpitd/src/ipc/transport.rs`). The answers are the ones the
/// handlers give: a method the table of the protocol does not name answers as
/// [`route`] answers it, and a missing right as every handler answers it,
/// before it looks at anything else
/// (`every_method_asks_for_the_right_its_type_names`). A method the service
/// paces, asked too soon, is refused here as well ([`too_soon`]).
fn turned_away(session: &Session, request: &Call<'_>) -> Option<(Response, After)> {
    let id = || request.id.clone();

    // A name no method of the protocol could have is not a client of it
    // either, and nothing further is done with it - not even repeating it.
    if request.jsonrpc != hwcockpit_ipc::JSONRPC || !well_formed_method(&request.method) {
        return Some((
            Response::failed(
                id(),
                RpcError::new(code::INVALID_REQUEST, "invalid_request"),
            ),
            After::Close,
        ));
    }

    // The first message must be the greeting. A connection that starts with
    // anything else is not a client of this protocol (`ipc.md`, section 3).
    if !session.greeted && request.method != "session.hello" {
        return Some((
            Response::failed(
                id(),
                RpcError::new(code::INVALID_REQUEST, "invalid_request"),
            ),
            After::Close,
        ));
    }

    // The method by the table of the protocol (ADR-0204): one it does not
    // name, and one the session lacks the right for.
    match hwcockpit_ipc::methods::ALL
        .iter()
        .find(|(name, _, _)| *name == request.method)
    {
        None => Some((not_offered(id(), &request.method), After::Continue)),
        Some((_, Some(right), _)) if !session.may(*right) => {
            Some((rights::unauthorized(id(), *right), After::Continue))
        }
        Some(_) => too_soon(session, request, Instant::now()),
    }
}

/// Answers a request of a greeted session, by its method.
fn route(
    service: &Service,
    session: &mut Session,
    request: &Call<'_>,
    id: Option<Id>,
) -> (Response, After) {
    let board = &service.board;
    let facts = &service.facts;
    let history = &service.history;
    // Read before the match, because `guarded` borrows the session.
    let audit = session.may(Right::Operate);
    match request.method.as_str() {
        "session.hello" => (hello(facts, session, id, request.params), After::Continue),
        "session.ping" => (
            guarded(session, Right::Read, id, || Ok(json!({}))),
            After::Continue,
        ),
        "system.info" => (
            guarded(session, Right::Read, id, || about(facts, service)),
            After::Continue,
        ),
        "system.status" => (
            guarded(session, Right::Read, id, || status_of(service)),
            After::Continue,
        ),
        "log.tail" => (
            permitted(session, Right::Read, id, |id| {
                lines_of(service, request.params, audit, id)
            }),
            After::Continue,
        ),
        // The hardware report as text, the same one `hwcockpitd --diagnose`
        // writes to a file (ADR-0043). Behind "operate" rather than "read":
        // it detects and reads a whole register block, holding the bus lock
        // while it does, and somebody who may only look should not be able
        // to make the control loop wait.
        "diagnostics.report" => (reported(service, session, id), After::Continue),
        "storage.list" | "network.list" | "memory.programs" | "processor.programs" => {
            (listed(service, session, request, id), After::Continue)
        }
        "sensors.list" => (
            guarded(session, Right::Read, id, || layout_of(service, board)),
            After::Continue,
        ),
        "sensors.subscribe" => {
            let answer = guarded(session, Right::Read, id, || to_value(&board.layout()));
            if answer.error.is_none() {
                session.subscribed = true;
                // From the current cycle on, not from the beginning of time.
                session.sent_seq = board.seq();
            }
            (answer, After::Continue)
        }
        "sensors.unsubscribe" => {
            let answer = guarded(session, Right::Read, id, || Ok(json!({})));
            if answer.error.is_none() {
                session.subscribed = false;
            }
            (answer, After::Continue)
        }
        "sensors.history" => (
            guarded(session, Right::Read, id, || {
                to_value(&past(history, request.params))
            }),
            After::Continue,
        ),
        "config.get"
        | "config.validate"
        | "config.import"
        | "config.put"
        | "config.reload"
        | "config.backups"
        | "config.restore_backup" => (
            configuration(service, session, request, id),
            After::Continue,
        ),
        // Operate, because it moves fans - if only for a moment.
        "sensors.rescan" => (
            guarded(session, Right::Operate, id, || {
                service.rescan.ask();
                to_value(&RescanStarted {
                    layout: service.board.layout_number(),
                })
            }),
            After::Continue,
        ),
        method if REGULATION.contains(&method) => {
            (regulation(service, session, request, id), After::Continue)
        }
        "calibration.start" | "calibration.cancel" | "identify.start" | "identify.cancel"
        | "proof.start" | "proof.cancel" => bench(service, session, request, id),
        // `operate` at least; a new consent takes `manage`, which
        // `consented` asks for (ADR-0262).
        "controls.consent" => (
            permitted(session, Right::Operate, id, |id| {
                handlers::controls::consented(service, session, request.params, id)
            }),
            After::Continue,
        ),
        "alarms.acknowledge" => (acknowledged(service, session, request, id), After::Continue),
        // A program's own sensors (ADR-0214): registering ties the session
        // to the program, so it takes the session as it is.
        "external.register" | "external.push" => (
            handlers::external::delivered(service, session, request, id),
            After::Continue,
        ),
        "api.consents.list" | "api.consents.decide" => (
            handlers::external::consents(service, session, request, id),
            After::Continue,
        ),
        other => (not_offered(request.id.clone(), other), After::Continue),
    }
}

/// A method of the protocol that this build does not have yet answers the
/// same way as one that does not exist. The message says which it is,
/// because the difference matters to whoever is reading the log.
fn not_offered(id: Option<Id>, method: &str) -> Response {
    Response::failed(
        id,
        RpcError::with_data(
            code::METHOD_NOT_FOUND,
            "method_not_found",
            json!({ "method": method }),
        ),
    )
}

/// The parameters of a request as `T`, or the refusal that says why not.
///
/// Read in place, not from a copy: the parameters of a `config.put` may be
/// four mebibytes, and every handler used to clone them before reading. And
/// the refusal says what serde found - a field missing or unknown, by name -
/// where `.ok()` used to keep nothing but that it failed. A missing set of
/// parameters is read as `null`, which a type of only optional fields takes
/// and any other refuses.
///
/// **From the message, into `T` and nothing else** (decided on 2026-11-14): a
/// request from the pipe is not read into a `Value` first. A reader could send
/// `config.validate` with four mebibytes, and as a `Value` an array of noughts
/// holds some sixteen times that, in a process that runs as LocalSystem - now
/// the parameters go from the bytes into the method's type ([`InMessage`]).
/// What a method takes as a free `Value` - the document of `config.import`,
/// which is migrated before it is read as a configuration - is still one, read
/// once instead of twice. The refusals are the ones they were: the same code,
/// and serde's own words without the place in the message, which reading from a
/// `Value` never had
/// (`the_parameters_are_read_from_the_message_as_they_were_from_a_value` in
/// `crates/hwcockpitd/src/ipc/transport.rs`). One thing reads differently: a
/// field named twice in the same object, which a `Value` took as its last and a
/// type refuses as `invalid_params` with "duplicate field".
fn params_of<T: serde::de::DeserializeOwned>(params: Params<'_>) -> Result<T, RpcError> {
    let refusal = |problem: &str| {
        RpcError::with_data(
            code::INVALID_PARAMS,
            "invalid_params",
            json!({ "problem": echoed(problem) }),
        )
    };
    match params {
        Params::Read(value) => {
            #[cfg(test)]
            tests::READ_FROM.with(|read| read.borrow_mut().push("value"));
            T::deserialize(value.unwrap_or(&Value::Null))
                .map_err(|problem| refusal(&problem.to_string()))
        }
        Params::Message(message) => {
            #[cfg(test)]
            tests::READ_FROM.with(|read| read.borrow_mut().push("message"));
            match serde_json::from_slice::<InMessage<T>>(message) {
                Ok(InMessage {
                    params: Some(params),
                    ..
                }) => Ok(params),
                // Absent, or `null`: read as `null`, as above.
                Ok(InMessage { params: None, .. }) => {
                    T::deserialize(&Value::Null).map_err(|problem| refusal(&problem.to_string()))
                }
                Err(problem) => Err(refusal(&unplaced(&problem))),
            }
        }
    }
}

/// A request's message read for its parameters alone, straight into `T`
/// ([`params_of`]): the other fields of the envelope passed over unkept.
///
/// The fields [`hwcockpit_ipc::Request`] reads, under its names and in its
/// order, so that a message written as an array is read as well. Read only
/// from a message the transport has read already as that type would,
/// so the fields passed over here cannot fail - only the parameters can.
#[derive(serde::Deserialize)]
#[serde(bound = "T: serde::de::DeserializeOwned")]
struct InMessage<T> {
    #[serde(rename = "jsonrpc")]
    _jsonrpc: serde::de::IgnoredAny,
    #[serde(default, rename = "id")]
    _id: serde::de::IgnoredAny,
    #[serde(rename = "method")]
    _method: serde::de::IgnoredAny,
    #[serde(default)]
    params: Option<T>,
}

/// What serde found, without the place in the message it found it at.
///
/// A refusal says it as reading from a `Value` said it - which has no place
/// to name - and so as it always did: "missing field `config`", not "missing
/// field `config` at line 1 column 94".
fn unplaced(problem: &serde_json::Error) -> String {
    let said = problem.to_string();
    let place = format!(" at line {} column {}", problem.line(), problem.column());
    said.strip_suffix(&place)
        .map_or_else(|| said.clone(), str::to_owned)
}

/// The longest text of a client's own an answer hands back to it.
///
/// Serde's message quotes what it was given, and a frame holds four
/// mebibytes: echoed whole, the answer grew past what a frame may carry and
/// the connection closed without a word.
const ECHO: usize = 256;

/// A text cut to [`ECHO`] characters, marked where it was cut.
pub(crate) fn echoed(text: &str) -> String {
    let mut cut: String = text.chars().take(ECHO).collect();
    if cut.len() < text.len() {
        cut.push('…');
    }
    cut
}

/// An answer that could not be written as JSON.
///
/// Said in the log where it happened, with the type; the client is told
/// `internal_error` ([`answered`]) and a notification is not sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Unwritable;

/// Serialises a result, or says plainly that it could not.
///
/// It used to answer `{}` instead, as a success - and `{}` reads as a
/// perfectly good answer to any type whose fields all have defaults, so a
/// failure here became an empty list on a client's screen.
fn to_value<T: serde::Serialize>(value: &T) -> Result<Value, Unwritable> {
    serde_json::to_value(value).map_err(|problem| {
        error!(
            problem = %problem,
            kind = std::any::type_name::<T>(),
            "an answer could not be written as JSON"
        );
        Unwritable
    })
}

/// The answer to a request, or `internal_error` where it could not be
/// written.
fn answered(id: Option<Id>, value: Result<Value, Unwritable>) -> Response {
    match value {
        Ok(value) => Response::ok(id, value),
        Err(Unwritable) => {
            Response::failed(id, RpcError::new(code::INTERNAL_ERROR, "internal_error"))
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::rights::rights_of;
    use super::session::{
        HELLO_WITHIN, IDLE_WITHIN, KEPT_FOR_MANAGING, MAX_CONNECTIONS, MAX_PER_ACCOUNT,
        OPEN_PLACES, overstayed,
    };
    use super::*;
    use hwcockpit_engine::Readings;
    use hwcockpit_engine::backend::{ControlDescriptor, Inventory, SensorDescriptor};
    use hwcockpit_engine::model::{ControlId, Duty, SensorId, SensorKind, SensorValue};
    use hwcockpit_engine::regulation::EmergencyState;
    use hwcockpit_ipc::{
        CalibrationCancelled, CalibrationStarted, ConfigImported, ConfigResult, ConfigStored,
        ConfigVerdict, HelloResult, HistoryResult, IdentifyCancelled, IdentifyStarted, Layout,
        LogEntries, PROTOCOL_VERSION, Pace, ProfileActivated, SystemInfo, SystemStatus,
    };
    use hwcockpit_platform::pipe::ClientIdentity;

    use crate::calibrating;
    use crate::testing::Scratch;

    thread_local! {
        /// Where [`params_of`] read parameters from on this thread, in
        /// order: `value` or `message` (decided on 2026-11-14).
        pub(super) static READ_FROM: std::cell::RefCell<Vec<&'static str>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }

    /// A refusal quotes what it refused no further than a line - a
    /// parameter of four mebibytes made an answer no frame could carry. Read
    /// from a `Value` or from the message alike.
    #[test]
    fn a_refusal_echoes_no_more_than_a_line_of_its_input() {
        #[derive(Debug, serde::Deserialize)]
        struct Asked {
            #[expect(dead_code, reason = "only refused here")]
            number: u32,
        }
        let long = "x".repeat(1_000_000);
        let params = json!({ "number": long });
        let message = serde_json::to_vec(&json!({
            "jsonrpc": "2.0", "id": 1, "method": "x", "params": params
        }))
        .expect("a message");
        for read in [Params::Read(Some(&params)), Params::Message(&message)] {
            let refused = params_of::<Asked>(read).expect_err("a string");
            let said = serde_json::to_string(&refused).expect("JSON");
            assert!(said.len() < 2 * ECHO + 200, "{} bytes", said.len());
        }

        assert_eq!(echoed("short"), "short");
        assert!(echoed(&"ä".repeat(ECHO + 1)).ends_with('…'));
    }

    /// The audit is not for every reader.
    #[test]
    fn a_reader_is_not_shown_who_else_changed_what() {
        use tracing::Level;

        let (service, _scratch) = service();
        service
            .log
            .remember(Level::INFO, AUDIT, "PC\\ada set a curve", None);
        service
            .log
            .remember(Level::INFO, "hwcockpitd", "a fan came back", None);

        let seen = |rights: Vec<Right>| {
            let mut session = session(rights);
            let (answer, _) = dispatch(
                &service,
                &mut session,
                &request("log.tail", json!({ "level": "info" })),
            );
            let result: LogEntries =
                serde_json::from_value(answer.result.expect("a result")).expect("entries");
            result
                .entries
                .into_iter()
                .map(|entry| entry.message)
                .collect::<Vec<_>>()
        };

        let reader = seen(vec![Right::Read]);
        assert!(
            reader.iter().any(|line| line.contains("a fan came back")),
            "an ordinary line is still shown: {reader:?}"
        );
        assert!(
            !reader.iter().any(|line| line.contains("ada")),
            "a standard user must not read who else was here: {reader:?}"
        );

        let operator = seen(vec![Right::Read, Right::Operate]);
        assert!(
            operator.iter().any(|line| line.contains("ada")),
            "somebody who may make an entry may read them: {operator:?}"
        );
    }

    fn sensor(id: &str, kind: SensorKind) -> SensorDescriptor {
        SensorDescriptor {
            wiring: None,
            id: SensorId::new(id).expect("identifier"),
            kind,
            name: "Sensor".to_owned(),
        }
    }

    /// A board with two sensors, one control and one cycle on it.
    fn board() -> Board {
        let board = Board::new();
        board.set_layout(Inventory {
            sensors: vec![
                sensor("mock/board/temp/1", SensorKind::Temperature),
                sensor("mock/board/fan/1", SensorKind::Speed),
            ],
            controls: vec![ControlDescriptor {
                id: ControlId::new("mock/board/control/1").expect("identifier"),
                name: "Case fan".to_owned(),
                min_duty: Duty::new(20.0),
                supports_zero: true,
                stopping_needs_release: false,
                automatic_of_its_own: false,
                no_firmware_automatic: false,
                calibrate_first: false,
                consent_first: false,
                prove_first: false,
                consented: false,
                writable: true,
                tachometer: None,
            }],
        });

        let mut readings = Readings::new();
        readings.set(
            SensorId::new("mock/board/temp/1").expect("identifier"),
            SensorValue::valid(47.5),
        );
        // The fan is deliberately left out: a sensor with no reading has to
        // arrive as null, not as a missing position in the frame.
        board.set_cycle(
            1_700_000_000_000,
            readings,
            vec![(Some(34.0), "curve".to_owned())],
            vec![None],
            true,
            (None, Vec::new()),
        );
        board
    }

    /// A recorder the dispatcher tests can hand over. Empty unless a test
    /// fills it, which is what most of them want.
    fn recorder() -> Recorder {
        Recorder::new(60, 1000)
    }

    /// Everything a dispatched request can reach.
    ///
    /// The board of [`board`], an empty hour, and a configuration in a
    /// directory of its own - which only a test that writes one ever touches.
    pub(super) fn service() -> (Service, Scratch) {
        let scratch = Scratch::new();
        let settings = Settings::new(
            crate::settings::Store::at(scratch.path()),
            hwcockpit_config::Config::default(),
        );
        (
            Service {
                reclaim: Reclaim::default(),
                reports: Reports::default(),
                board: board(),
                facts: facts(),
                history: recorder(),
                settings,
                calibrations: Desk::new(),
                logging: Logging::default(),
                rescan: Rescan::default(),
                released: Release::default(),
                drives: Drives::default(),
                interfaces: Networks::default(),
                busiest: Busiest::default(),
                log: Buffer::default(),
                refusals: Refusals::default(),
            },
            scratch,
        )
    }

    /// The same, for the many tests that never look at the directory.
    ///
    /// The scratch directory is dropped at the end of the statement, which
    /// removes it - fine for anything that does not write, and the tests that
    /// do write keep it alive themselves.
    pub(super) fn only_service() -> Service {
        service().0
    }

    /// Says that no pump hangs on this header, which calibration asks for
    /// first (ADR-0066).
    ///
    /// A test that calibrates has to answer it, exactly as a person does. That
    /// every calibration test grew this line is the change working: before the
    /// change, a header nobody had said anything about could be driven down to
    /// a standstill, and an AIO pump on it would have stopped.
    fn rule_out_pump(service: &Service, control: &str) {
        service
            .settings
            .writable()
            .expect("a fresh configuration is writable")
            .amend("test", |config| {
                config
                    .controls
                    .entry(control.to_owned())
                    .or_default()
                    .pump_ruled_out = Some(true);
            })
            .expect("stored");
    }

    pub(super) fn facts() -> Facts {
        Facts {
            service: "0.1.0".to_owned(),
            driver: DriverInfo {
                usable: true,
                version: Some("2.0.0".to_owned()),
                problem: None,
                installed: Some("2.2.0.0".to_owned()),
                minimum: Some("2.2.0.0".to_owned()),
            },
            chips: Vec::new(),
            warnings: Vec::new(),
            processor: None,
            emergency: Some(crate::emergency::for_simulator()),
            graphics: Vec::new(),
            graphics_trust: Vec::new(),
            cards: crate::nvidia::Models::default(),
            memory_modules: Vec::new(),
            module_temperatures: None,
            module_scan: None,
            board: None,
            windows: None,
            power_plan: crate::power_plan::Shared::default(),
            proven: crate::proven::Proven::default(),
            places: crate::places::KeptPlaces::default(),
            unassigned: Vec::new(),
            external: crate::external::Deliveries::default(),
            usb: crate::usb::Found::default(),
            batteries: crate::battery::Found::default(),
            embedded_controller: crate::embedded::Status::default(),
            notebook_fans: crate::notebook_fans::Status::default(),
            smu: crate::smu::Shared::default(),
            guarded: true,
            secured: true,
            readable: true,
        }
    }

    /// The prefix a chip is published under names that chip's own sensors.
    ///
    /// It was built two ways: the backend from the last word of the model,
    /// the facts from the whole of it. So a Nuvoton NCT6779D called its
    /// sensors `lpc/nct6779d/...` while announcing itself as
    /// `lpc/nuvoton-nct6779d`, and anything grouping readings by that prefix
    /// found an empty chip. Marking a reading by its chip (ADR-0043) would
    /// have marked nothing at all, silently.
    #[test]
    fn a_chips_prefix_names_its_own_sensors() {
        assert_eq!(
            format!("lpc/{}", crate::hardware::slug("Nuvoton NCT6779D")),
            "lpc/nct6779d"
        );
        assert_eq!(
            format!("lpc/{}", crate::hardware::slug("ITE IT8688E")),
            "lpc/it8688e"
        );
    }

    /// A `config.put` without an identifier changes nothing and is not
    /// answered.
    #[test]
    fn a_notification_from_a_client_is_not_acted_on() {
        let (service, _scratch) = service();
        let mut session = session(vec![Right::Read, Right::Operate, Right::Manage]);
        let before = service.settings.revision();
        let mut config = service.settings.current();
        config.general.history_minutes = config.general.history_minutes.saturating_add(1);

        let mut put = request(
            "config.put",
            json!({ "base_revision": before, "config": config }),
        );
        put.id = None;
        assert!(
            answer(&service, &mut session, &Call::of(&put)).is_none(),
            "no answer"
        );
        assert_eq!(service.settings.revision(), before, "and nothing stored");

        put.id = Some(Id::Number(7));
        let (stored, _) = answer(&service, &mut session, &Call::of(&put)).expect("an answer");
        assert!(stored.error.is_none(), "{:?}", stored.error);
        assert_ne!(
            service.settings.revision(),
            before,
            "the same request with an id is"
        );
    }

    /// An answer that cannot be written is `internal_error`, not an empty
    /// success.
    #[test]
    fn an_answer_that_cannot_be_written_is_an_internal_error() {
        // JSON has no map with a pair for a key.
        let unwritable: std::collections::HashMap<(u8, u8), u8> = [((1, 2), 3)].into();
        assert_eq!(to_value(&unwritable), Err(Unwritable));

        let response = answered(Some(Id::Number(4)), to_value(&unwritable));
        assert!(response.result.is_none(), "{response:?}");
        assert_eq!(response.error.expect("an error").message, "internal_error");
        assert_eq!(
            answered(Some(Id::Number(5)), to_value(&7)).result,
            Some(json!(7))
        );
    }

    pub(super) fn request(method: &str, params: Value) -> Request {
        Request {
            jsonrpc: hwcockpit_ipc::JSONRPC.to_owned(),
            id: Some(Id::Number(1)),
            method: method.to_owned(),
            params: Some(params),
        }
    }

    fn greeting() -> Request {
        request(
            "session.hello",
            json!({
                "protocol": PROTOCOL_VERSION,
                "client": { "kind": "cli", "name": "hwcockpit", "version": "0.1.0" }
            }),
        )
    }

    /// A session that has already greeted, with the rights given.
    pub(super) fn session(rights: Vec<Right>) -> Session {
        let mut session = Session::new("PC\\Bediener".to_owned(), rights, 0);
        session.greeted = true;
        session
    }

    /// Puts a saved copy into the store's backup folder, as a save would.
    pub(super) fn a_backup(scratch: &Scratch, taken: u64, curves: usize) {
        let folder = scratch.path().join("backups");
        std::fs::create_dir_all(&folder).expect("the backup folder");
        let mut config = hwcockpit_config::Config {
            revision: 7,
            ..hwcockpit_config::Config::default()
        };
        for index in 0..curves {
            config.curves.push(hwcockpit_config::CurveDef::Flat {
                id: format!("c{index}"),
                name: format!("C{index}"),
                profile: "standard".to_owned(),
                percent: 40.0,
                output: hwcockpit_config::Output::Percent,
            });
        }
        std::fs::write(
            folder.join(format!("config-{taken}.json")),
            hwcockpit_config::to_json(&config).expect("the defaults serialise"),
        )
        .expect("a backup");
    }

    #[test]
    fn a_saved_copy_takes_the_place_of_a_file_that_could_not_be_read() {
        // The way out of ADR-0062's state, and the four steps it replaces.
        let (service, scratch) = service();
        let path = scratch.path().join("config.json");
        let broken = br#"{ "curves": [ "the afternoon somebody spent on this" "#;
        std::fs::write(&path, broken).expect("a file");
        a_backup(&scratch, 1_700_000_200, 5);

        let mut session = session(vec![Right::Read, Right::Operate, Right::Manage]);
        let answer = dispatch(
            &service,
            &mut session,
            &request("config.restore_backup", json!({ "taken": 1_700_000_200 })),
        )
        .0;
        assert!(answer.error.is_none(), "{:?}", answer.error);

        let restored: hwcockpit_ipc::BackupRestored =
            serde_json::from_value(answer.result.expect("a result")).expect("the answer");
        assert_eq!(service.settings.current().curves.len(), 5);
        assert_eq!(restored.revision, service.settings.revision());

        // The file that was there is kept, not overwritten - it is the only
        // record of what went wrong.
        let kept = restored.set_aside.expect("the broken file is kept");
        assert!(kept.starts_with("config.json.broken-"), "{kept}");
        assert_eq!(
            std::fs::read(scratch.path().join(&kept)).expect("the kept file"),
            broken,
            "and kept byte for byte"
        );
    }

    /// A configuration written by a newer version is said as what it is, and
    /// the copy kept before that version moved the format on is the way back
    /// (ADR-0231): `system.status` says `too_new` with both formats and when
    /// the copy was kept, `config.backups` lists it with its format, and
    /// `config.restore_backup` with that format puts it back.
    #[test]
    fn a_file_of_a_newer_version_is_said_and_its_way_back_put_back() {
        let scratch = Scratch::new();
        let store = crate::settings::Store::at(scratch.path());
        let older = hwcockpit_config::Config {
            revision: 4,
            ..hwcockpit_config::Config::default()
        };
        std::fs::write(
            scratch.path().join("config.v1.json"),
            hwcockpit_config::to_json(&older).expect("serialises"),
        )
        .expect("the copy of format 1");
        let mut newer = serde_json::to_value(hwcockpit_config::Config::default()).expect("json");
        newer["schema_version"] = json!(hwcockpit_config::CURRENT_SCHEMA_VERSION + 1);
        std::fs::write(store.path(), newer.to_string()).expect("a newer file");
        let sealed = crate::settings::Sealed::of(&store.load().expect_err("newer"));
        let service = Service {
            settings: Settings::sealed_by(store, sealed),
            ..only_service()
        };
        let mut session = session(vec![Right::Read, Right::Operate, Right::Manage]);

        let status = dispatch(&service, &mut session, &request("system.status", json!({})))
            .0
            .result
            .expect("a status");
        assert_eq!(status["config_sealed"], json!("too_new"));
        let too_new = &status["config_too_new"];
        assert_eq!(
            too_new["found"],
            json!(hwcockpit_config::CURRENT_SCHEMA_VERSION + 1)
        );
        assert_eq!(
            too_new["known"],
            json!(hwcockpit_config::CURRENT_SCHEMA_VERSION)
        );
        assert_eq!(too_new["kept_format"], json!(1));
        let kept = too_new["kept"].as_u64().expect("when it was kept");

        let listed = dispatch(
            &service,
            &mut session,
            &request("config.backups", json!({})),
        )
        .0
        .result
        .expect("the copies");
        assert_eq!(
            listed["backups"][0],
            json!({ "taken": kept, "revision": 4, "curves": 0, "profiles": 1, "format": 1 })
        );

        // A change is refused with the code, as any change under a seal.
        let refused = dispatch(
            &service,
            &mut session,
            &request(
                "config.put",
                json!({ "base_revision": 0, "config": hwcockpit_config::Config::default() }),
            ),
        )
        .0
        .error
        .expect("refused under the seal");
        assert_eq!(
            refused.data.as_ref().map(|data| data["code"].clone()),
            Some(json!("too_new"))
        );

        let answer = dispatch(
            &service,
            &mut session,
            &request(
                "config.restore_backup",
                json!({ "taken": kept, "format": 1 }),
            ),
        )
        .0;
        assert!(answer.error.is_none(), "{:?}", answer.error);
        assert!(service.settings.sealed().is_none(), "the seal is spent");
        let restored: hwcockpit_ipc::BackupRestored =
            serde_json::from_value(answer.result.expect("a result")).expect("the answer");
        assert!(
            restored
                .set_aside
                .expect("the newer file is kept")
                .starts_with("config.json.broken-")
        );
    }

    #[test]
    fn a_damaged_copy_is_refused_and_the_file_stays_where_it_is() {
        // The control that matters: a way out must not swap one unreadable
        // file for another. Nothing is set aside, because nothing was written.
        let (service, scratch) = service();
        let path = scratch.path().join("config.json");
        std::fs::write(&path, b"{ not json").expect("a file");
        std::fs::create_dir_all(scratch.path().join("backups")).expect("the folder");
        std::fs::write(
            scratch
                .path()
                .join("backups")
                .join("config-1700000200.json"),
            b"{ also not json",
        )
        .expect("a damaged backup");

        let mut session = session(vec![Right::Read, Right::Operate, Right::Manage]);
        let answer = dispatch(
            &service,
            &mut session,
            &request("config.restore_backup", json!({ "taken": 1_700_000_200 })),
        )
        .0;
        assert!(answer.error.is_some(), "a damaged copy must be refused");
        assert_eq!(
            std::fs::read(&path).expect("the file is still there"),
            b"{ not json",
            "and the file that was there must not have moved"
        );
    }

    /// ADR-0260: in a run whose data directory is not the
    /// service's own, `config.backups` lists nothing - not even a copy as
    /// damaged - and `config.restore_backup` refuses the copy, as it refuses
    /// one that is a link, with the file that is there left as it was.
    #[test]
    fn copies_in_a_folder_not_the_service_s_are_neither_listed_nor_put_back() {
        let scratch = Scratch::new();
        a_backup(&scratch, 1_700_000_200, 3);
        let path = scratch.path().join("config.json");
        std::fs::write(&path, b"{ left unread").expect("a file");
        let service = Service {
            settings: Settings::new(
                crate::settings::Store::unbelieved(scratch.path()),
                hwcockpit_config::Config::default(),
            ),
            ..only_service()
        };
        let mut session = session(vec![Right::Read, Right::Operate, Right::Manage]);

        let listed = dispatch(
            &service,
            &mut session,
            &request("config.backups", json!({})),
        )
        .0
        .result
        .expect("the copies");
        assert_eq!(listed, json!({ "backups": [] }));

        let refused = dispatch(
            &service,
            &mut session,
            &request("config.restore_backup", json!({ "taken": 1_700_000_200 })),
        )
        .0
        .error
        .expect("refused");
        assert_eq!(refused.code, code::VALIDATION_FAILED);
        assert_eq!(
            refused
                .data
                .as_ref()
                .map(|data| data["issues"][0]["code"].clone()),
            Some(json!("file_unusable"))
        );
        assert_eq!(std::fs::read(&path).expect("still there"), b"{ left unread");
        assert_eq!(service.settings.current().curves.len(), 0);
    }

    #[test]
    fn listing_and_restoring_need_the_right_to_manage() {
        // The same right `config.reload` needs: putting a whole file in place
        // of the current one is the same intervention (ADR-0069).
        let (service, scratch) = service();
        a_backup(&scratch, 1_700_000_200, 1);
        let mut operator = session(vec![Right::Read, Right::Operate]);

        for method in ["config.backups", "config.restore_backup"] {
            let answer = dispatch(
                &service,
                &mut operator,
                &request(method, json!({ "taken": 1_700_000_200 })),
            )
            .0;
            assert_eq!(
                answer.error.map(|error| error.code),
                Some(code::UNAUTHORIZED),
                "{method}"
            );
        }
    }

    #[test]
    fn only_one_diagnostic_report_is_built_at_a_time() {
        // ADR-0068. The report detects both chip slots and asks every drive on
        // the machine what it is; two at once put two register blocks over one
        // bus lock. The claim is what a request takes, so this exercises it
        // without running a report on the test machine's hardware.
        let reports = Reports::default();
        let first = reports.claim().expect("nobody holds it");
        assert!(
            reports.claim().is_none(),
            "a second asker is told busy, not queued"
        );
        drop(first);
        assert!(
            reports.claim().is_some(),
            "and the right comes back when the report is done"
        );
    }

    /// Decided on 2026-11-14: a session may ask for the hour twice
    /// within a second; the third is `too_often`, naming the method and how
    /// long to wait, and the session goes on. The report is counted the same
    /// and on its own, and a method that is not paced is not counted at all.
    #[test]
    fn the_hour_and_the_report_are_asked_no_more_than_twice_a_second() {
        let (service, _scratch) = service();
        let mut session = session(vec![Right::Read, Right::Operate]);
        let history = request("sensors.history", json!({ "ids": ["a/temp/0"] }));
        for _ in 0..2 {
            let (answer, _) = dispatch(&service, &mut session, &history);
            assert!(answer.error.is_none(), "{:?}", answer.error);
        }
        let (refused, after) = dispatch(&service, &mut session, &history);
        assert_eq!(after, After::Continue, "the connection stays");
        let error = refused.error.expect("the third within a second");
        assert_eq!(
            (error.code, error.message.as_str()),
            (code::TOO_OFTEN, "too_often")
        );
        let data = error.data.expect("what and how long");
        assert_eq!(data["method"], "sensors.history");
        assert!(
            data["wait_ms"]
                .as_u64()
                .is_some_and(|wait| wait > 0 && wait <= 1000),
            "{data}"
        );
        assert!(
            too_soon(&session, &Call::of(&history), Instant::now() + Pace::WITHIN).is_none(),
            "a second after the first it may be asked again"
        );

        for _ in 0..5 {
            let (answer, _) = dispatch(&service, &mut session, &request("session.ping", json!({})));
            assert!(answer.error.is_none(), "not paced: {:?}", answer.error);
        }

        // Without building one on the machine the tests run on: somebody
        // else's report is under way, and each is answered `busy` - taken,
        // and counted.
        let _building = service.reports.claim().expect("nobody builds one");
        let report = request("diagnostics.report", json!({}));
        for _ in 0..2 {
            let (answer, _) = dispatch(&service, &mut session, &report);
            assert_eq!(
                answer.error.map(|error| error.message),
                Some("busy".to_owned())
            );
        }
        let (answer, _) = dispatch(&service, &mut session, &report);
        assert_eq!(
            answer.error.map(|error| error.message),
            Some("too_often".to_owned()),
            "counted on its own, beside the hour"
        );
    }

    #[test]
    fn one_account_cannot_take_every_place() {
        // Thirty-two idle connections from any
        // account left an administrator unable to switch a profile until the
        // service was restarted.
        let clients = Clients::default();
        let mut held = Vec::new();
        for _ in 0..MAX_PER_ACCOUNT {
            held.push(
                clients
                    .admit("PC\\Bediener", &[Right::Read])
                    .expect("within the quota"),
            );
        }
        assert_eq!(
            clients.admit("PC\\Bediener", &[Right::Read]).err(),
            Some(Refused::AccountFull),
            "the quota is what bounds one account"
        );
        assert!(
            clients.total() < MAX_CONNECTIONS,
            "and the service is nowhere near full: {} of {MAX_CONNECTIONS}",
            clients.total()
        );
        // The administrator still gets in.
        assert!(
            clients
                .admit("PC\\admin", &[Right::Read, Right::Operate])
                .is_ok()
        );
    }

    #[test]
    fn a_place_comes_back_when_its_client_goes() {
        let clients = Clients::default();
        {
            let _first = clients
                .admit("PC\\Bediener", &[Right::Read])
                .expect("a place");
            let _second = clients
                .admit("PC\\Bediener", &[Right::Read])
                .expect("a place");
            assert_eq!(clients.held_by("PC\\Bediener"), 2);
        }
        assert_eq!(
            clients.held_by("PC\\Bediener"),
            0,
            "dropping is what gives a place back, whichever way a thread ended"
        );
        assert_eq!(clients.total(), 0);
    }

    /// Full is full, across accounts: the open places taken by four accounts,
    /// the two kept ones by sessions that may manage (ADR-0264), and then
    /// nobody gets in, managing or not.
    #[test]
    fn the_service_fills_up_across_accounts_and_says_so() {
        let clients = Clients::default();
        let mut held = Vec::new();
        for at in 0..OPEN_PLACES {
            held.push(
                clients
                    .admit(&format!("PC\\user{}", at / MAX_PER_ACCOUNT), &[Right::Read])
                    .expect("a place"),
            );
        }
        let managing = [Right::Read, Right::Operate, Right::Manage];
        for _ in 0..KEPT_FOR_MANAGING {
            held.push(clients.admit("PC\\admin", &managing).expect("a kept place"));
        }
        assert_eq!(clients.total(), MAX_CONNECTIONS);
        for rights in [&[Right::Read][..], &managing] {
            assert_eq!(
                clients.admit("PC\\nobody", rights).err(),
                Some(Refused::Full),
                "full is full, and it is a different answer from a quota"
            );
        }
    }

    /// ADR-0264, from the token to the place: an account the
    /// configuration names as an operator - elevated, even - is no
    /// administrator and does not manage, so the two kept places are closed
    /// to it; an elevated administrator takes one.
    #[test]
    fn an_operator_named_in_the_configuration_takes_no_kept_place() {
        let operators = hwcockpit_config::Security {
            operators: vec!["S-1-5-21-1-2-3-1001".to_owned()],
        };
        let operator = ClientIdentity {
            user: "PC\\operator".to_owned(),
            administrator: false,
            elevated: true,
            sids: vec!["S-1-5-21-1-2-3-1001".to_owned()],
        };
        let admin = ClientIdentity {
            user: "PC\\admin".to_owned(),
            administrator: true,
            elevated: true,
            sids: vec!["S-1-5-21-1-2-3-500".to_owned()],
        };

        let clients = Clients::default();
        let _open: Vec<_> = (0..OPEN_PLACES)
            .map(|at| {
                clients
                    .admit(&format!("PC\\user{}", at / MAX_PER_ACCOUNT), &[Right::Read])
                    .expect("an open place")
            })
            .collect();
        let rights = rights_of(&operator, &operators);
        assert!(rights.contains(&Right::Operate), "{rights:?}");
        assert_eq!(
            clients.admit(&operator.user, &rights).err(),
            Some(Refused::Full)
        );
        let place = clients
            .admit(&admin.user, &rights_of(&admin, &operators))
            .expect("a kept place");
        assert!(place.kept());
    }

    #[test]
    fn a_connection_that_never_greets_is_closed() {
        // The place it holds is the point, not the rudeness: a client that
        // says nothing costs a place and a thread for as long as the service
        // runs (ADR-0061).
        let session = session(vec![Right::Read]);
        let mut silent = Session::new("PC\\Bediener".to_owned(), vec![Right::Read], 0);
        silent.greeted = false;

        let now = Instant::now();
        let long_ago = now
            .checked_sub(HELLO_WITHIN + Duration::from_secs(1))
            .expect("the process has not been running since the epoch");

        assert_eq!(overstayed(&silent, long_ago, now), Some("no_greeting"));
        assert_eq!(
            overstayed(&silent, now, now),
            None,
            "and it is given its five seconds first"
        );
        assert_eq!(
            overstayed(&session, long_ago, now),
            None,
            "a client that greeted is not measured by that clock any more"
        );
    }

    #[test]
    fn a_greeted_connection_that_goes_quiet_is_closed() {
        let session = session(vec![Right::Read]);
        let now = Instant::now();
        let long_ago = now
            .checked_sub(IDLE_WITHIN + Duration::from_secs(1))
            .expect("the process has not been running since the epoch");

        assert_eq!(overstayed(&session, long_ago, now), None, "it just spoke");
        assert_eq!(overstayed(&session, long_ago, long_ago), Some("idle"));
    }

    #[test]
    fn the_first_message_has_to_be_the_greeting() {
        // Anything else is not a client of this protocol, and the connection
        // ends rather than carrying on with an unknown counterpart.
        let mut fresh = Session::new("PC\\Bediener".to_owned(), vec![Right::Read], 0);
        let (answer, after) = dispatch(
            &only_service(),
            &mut fresh,
            &request("session.ping", json!({})),
        );

        assert_eq!(after, After::Close);
        assert_eq!(answer.error.expect("an error").code, code::INVALID_REQUEST);
    }

    #[test]
    fn the_greeting_answers_with_who_is_asking_and_what_they_may_do() {
        let mut fresh = Session::new(
            "PC\\Bediener".to_owned(),
            vec![Right::Read, Right::Operate],
            0,
        );
        let (answer, after) = dispatch(&only_service(), &mut fresh, &greeting());

        assert_eq!(after, After::Continue);
        let result: HelloResult =
            serde_json::from_value(answer.result.expect("a result")).expect("a hello result");
        assert_eq!(result.user, "PC\\Bediener");
        assert_eq!(result.rights, vec![Right::Read, Right::Operate]);
        assert!(fresh.greeted);
    }

    #[test]
    fn a_client_of_another_protocol_version_is_turned_away() {
        // Before 1.0 the version has to match exactly. Guessing what an older
        // client means by a field is how a fan ends up at the wrong duty.
        let mut fresh = Session::new("PC\\Bediener".to_owned(), vec![Right::Read], 0);
        let mut hello = greeting();
        hello.params = Some(json!({
            "protocol": PROTOCOL_VERSION + 1,
            "client": { "kind": "ui", "name": "hwcockpit-ui", "version": "0.2.0" }
        }));

        let (answer, _) = dispatch(&only_service(), &mut fresh, &hello);
        let error = answer.error.expect("an error");
        assert_eq!(error.code, code::PROTOCOL_MISMATCH);
        assert!(!fresh.greeted, "the session must not be open");
    }

    #[test]
    fn a_greeting_without_parameters_is_refused_rather_than_guessed_at() {
        let mut fresh = Session::new("PC\\Bediener".to_owned(), vec![Right::Read], 0);
        let mut hello = greeting();
        hello.params = None;

        let (answer, _) = dispatch(&only_service(), &mut fresh, &hello);
        assert_eq!(answer.error.expect("an error").code, code::INVALID_PARAMS);
    }

    #[test]
    fn a_method_this_build_does_not_have_says_which_one() {
        // Every method of the protocol that is not here yet answers this way.
        // The name in the data is what makes a log entry actionable.
        // `preview.set` today; when it arrives, this test names the next
        // one that has not. That it had to be changed is the point.
        let (answer, after) = dispatch(
            &only_service(),
            &mut session(vec![Right::Read]),
            &request("preview.set", json!({})),
        );

        assert_eq!(after, After::Continue, "one missing method is not fatal");
        let error = answer.error.expect("an error");
        assert_eq!(error.code, code::METHOD_NOT_FOUND);
        assert_eq!(error.data.expect("data")["method"], "preview.set");
    }

    /// A name no method could have is refused before anything repeats it:
    /// not into the log, not back in the answer. It used to go into
    /// both, four mebibytes at a time, from anybody allowed to read.
    #[test]
    fn a_method_name_of_no_shape_ends_the_conversation_unrepeated() {
        let service = only_service();
        for method in [
            "x".repeat(4096),
            "Sensors.List".to_owned(),
            "sensors list".to_owned(),
            String::new(),
        ] {
            let (answer, after) = dispatch(
                &service,
                &mut session(vec![Right::Read]),
                &request(&method, json!({})),
            );
            assert_eq!(after, After::Close, "{method:.20}");
            let error = answer.error.expect("an error");
            assert_eq!(error.code, code::INVALID_REQUEST);
            assert!(error.data.is_none(), "nothing of the name comes back");
        }
        assert_eq!(spoken(&"x".repeat(4096)), "(malformed)");
        assert_eq!(spoken("config.restore_backup"), "config.restore_backup");
    }

    /// Every method this service answers has the shape the check asks for,
    /// so the check can only ever turn away what is not one.
    #[test]
    fn every_method_of_the_protocol_is_well_formed() {
        for method in WRITING
            .iter()
            .chain(REGULATION.iter())
            .chain(["session.hello", "session.ping", "system.info", "log.tail"].iter())
        {
            assert!(well_formed_method(method), "{method}");
        }
    }

    #[test]
    fn a_missing_right_is_named_in_the_refusal() {
        // No method of this build needs more than `read`, so this exercises
        // the guard with a session that holds nothing at all - which is what a
        // client whose identity could not be established would get.
        let (answer, _) = dispatch(
            &only_service(),
            &mut session(Vec::new()),
            &request("system.status", json!({})),
        );

        let error = answer.error.expect("an error");
        assert_eq!(error.code, code::UNAUTHORIZED);
        assert_eq!(error.data.expect("data")["required"], "read");
    }

    #[test]
    fn the_sensor_list_is_also_the_order_of_every_frame() {
        let board = board();
        let (answer, _) = dispatch(
            &Service {
                board: board.clone(),
                ..only_service()
            },
            &mut session(vec![Right::Read]),
            &request("sensors.list", json!({})),
        );

        let layout: Layout =
            serde_json::from_value(answer.result.expect("a result")).expect("a layout");
        assert_eq!(layout.sensors.len(), 2);
        assert_eq!(layout.sensors[0].id, "mock/board/temp/1");
        assert_eq!(layout.sensors[0].kind, "temperature");
        assert_eq!(layout.controls[0].id, "mock/board/control/1");

        let (_, frame) = board.frame();
        assert_eq!(frame.layout, layout.layout, "frames name their layout");
        assert_eq!(frame.s.len(), layout.sensors.len());
    }

    #[test]
    fn the_history_comes_back_in_the_order_it_was_asked_for() {
        // A chart reads the answer against its own list of lines by position.
        // An identifier the service never saw still has to occupy its place.
        let history = recorder();
        let inventory = Inventory {
            sensors: vec![
                sensor("mock/board/temp/1", SensorKind::Temperature),
                sensor("mock/board/fan/1", SensorKind::Speed),
            ],
            controls: Vec::new(),
        };
        let mut readings = Readings::new();
        readings.set(
            SensorId::new("mock/board/temp/1").expect("identifier"),
            SensorValue::valid(47.5),
        );
        history.record(1_000, &inventory, &readings);
        history.record(2_000, &inventory, &readings);

        let (answer, _) = dispatch(
            &Service {
                history: history.clone(),
                ..only_service()
            },
            &mut session(vec![Right::Read]),
            &request(
                "sensors.history",
                json!({ "ids": ["nowhere/temp/9", "mock/board/temp/1"] }),
            ),
        );

        let result: HistoryResult =
            serde_json::from_value(answer.result.expect("a result")).expect("a history");
        assert_eq!(result.t, vec![1_000, 2_000]);
        assert_eq!(result.series[0].id, "nowhere/temp/9");
        assert!(result.series[0].values.is_empty(), "never recorded");
        assert_eq!(result.series[1].id, "mock/board/temp/1");
        assert_eq!(result.series[1].values, vec![47.5, 47.5]);
    }

    #[test]
    fn the_log_answers_the_newest_lines_at_or_above_the_level_asked_for() {
        let log = Buffer::default();
        // As the layer would put them in: a detail, a fact, an occasion.
        log.keep_from(hwcockpit_config::LogLevel::Debug);
        for (level, message) in [
            (tracing::Level::DEBUG, "a detail"),
            (tracing::Level::INFO, "a fact"),
            (tracing::Level::WARN, "the emergency rule took hold"),
        ] {
            log.remember(level, "hwcockpitd", message, Some("emergency_on"));
        }

        let (answer, _) = dispatch(
            &Service {
                log: log.clone(),
                ..only_service()
            },
            &mut session(vec![Right::Read]),
            &request("log.tail", json!({ "level": "warn" })),
        );

        let result: LogEntries =
            serde_json::from_value(answer.result.expect("a result")).expect("the lines");
        assert_eq!(result.entries.len(), 1, "{:?}", result.entries);
        assert_eq!(result.entries[0].message, "the emergency rule took hold");
        assert_eq!(result.entries[0].code.as_deref(), Some("emergency_on"));
    }

    #[test]
    fn a_log_request_without_parameters_answers_at_the_level_a_search_begins_at() {
        let log = Buffer::default();
        log.remember(tracing::Level::DEBUG, "hwcockpitd", "a detail", None);
        log.remember(tracing::Level::INFO, "hwcockpitd", "a fact", None);

        let (answer, after) = dispatch(
            &Service {
                log: log.clone(),
                ..only_service()
            },
            &mut session(vec![Right::Read]),
            &request("log.tail", json!({})),
        );

        assert!(matches!(after, After::Continue));
        let result: LogEntries =
            serde_json::from_value(answer.result.expect("a result")).expect("the lines");
        assert_eq!(result.entries.len(), 1, "info, not the detail below it");
        assert_eq!(result.entries[0].message, "a fact");
    }

    #[test]
    fn reading_the_log_takes_the_right_to_read() {
        let (answer, _) = dispatch(
            &only_service(),
            &mut session(Vec::new()),
            &request("log.tail", json!({})),
        );
        assert!(answer.result.is_none(), "{answer:?}");
    }

    /// A malformed identifier keeps its place in the answer, so the series
    /// after it stay under their own names.
    #[test]
    fn a_history_keeps_one_series_per_identifier_asked_for() {
        let (answer, _) = dispatch(
            &only_service(),
            &mut session(vec![Right::Read]),
            &request(
                "sensors.history",
                json!({ "ids": ["a/temp/0", "Not An Id", "b/temp/0"] }),
            ),
        );
        let result: HistoryResult =
            serde_json::from_value(answer.result.expect("a result")).expect("a history");
        let ids: Vec<&str> = result
            .series
            .iter()
            .map(|series| series.id.as_str())
            .collect();
        assert_eq!(ids, ["a/temp/0", "Not An Id", "b/temp/0"]);
    }

    /// A log level that is none of the five is refused, not read as `info`.
    #[test]
    fn a_log_level_nobody_knows_is_refused() {
        let (answer, _) = dispatch(
            &only_service(),
            &mut session(vec![Right::Read]),
            &request("log.tail", json!({ "level": "warning" })),
        );
        let error = answer.error.expect("refused");
        assert_eq!(error.code, code::INVALID_PARAMS);
        assert_eq!(error.data.expect("data")["level"], "warning");
    }

    /// A refusal of the parameters says what serde found.
    #[test]
    fn a_refused_parameter_says_why() {
        let (service, _scratch) = service();
        let mut operator = session(vec![Right::Read, Right::Operate]);
        let (answer, _) = dispatch(
            &service,
            &mut operator,
            &request(
                "config.put",
                json!({ "config": service.settings.current() }),
            ),
        );
        let error = answer.error.expect("refused");
        assert_eq!(error.code, code::INVALID_PARAMS);
        let problem = error.data.expect("data")["problem"].clone();
        assert!(
            problem
                .as_str()
                .is_some_and(|text| text.contains("base_revision")),
            "{problem}"
        );
    }

    #[test]
    fn a_history_request_without_parameters_draws_nothing_rather_than_failing() {
        // A chart that asked badly should draw nothing, not stop the session.
        let (answer, after) = dispatch(
            &only_service(),
            &mut session(vec![Right::Read]),
            &request("sensors.history", json!({})),
        );

        assert_eq!(after, After::Continue);
        let result: HistoryResult =
            serde_json::from_value(answer.result.expect("a result")).expect("a history");
        assert_eq!(result.t, [] as [u64; 0]);
        assert_eq!(result.series, [] as [hwcockpit_ipc::HistorySeries; 0]);
    }

    /// Before its readings the history answers a minute at a time, `null`
    /// where a minute had no valid reading (ADR-0056).
    #[test]
    fn a_history_carries_its_minutes_before_its_readings() {
        // A reading a minute, an hour of them kept, and one minute more.
        let history = Recorder::new(62, 60_000);
        let mut inventory = Inventory::default();
        inventory
            .sensors
            .push(sensor("a/temp/0", SensorKind::Temperature));
        for minute in 0..63u32 {
            let mut readings = Readings::new();
            if minute != 1 {
                readings.set(
                    SensorId::new("a/temp/0").expect("identifier"),
                    SensorValue::valid(f64::from(minute)),
                );
            }
            history.record(u64::from(minute) * 60_000, &inventory, &readings);
        }

        let answer = past(
            &history,
            Params::Read(Some(&json!({ "ids": ["a/temp/0"] }))),
        );
        assert_eq!(answer.t.len(), 60, "an hour of readings");
        assert_eq!(answer.minutes, vec![0, 60_000, 120_000]);
        let written = serde_json::to_value(&answer).expect("written");
        assert_eq!(written["series"][0]["coarse"][0], json!([0.0, 0.0, 0.0]));
        assert_eq!(
            written["series"][0]["coarse"][1],
            json!([null, null, null]),
            "a minute without a reading is a gap"
        );
    }

    #[test]
    fn a_frame_carries_the_moment_of_its_cycle() {
        // Not the moment it was sent. A client appending live frames to a
        // piece of history needs both on the same time base, and sending
        // happens whenever the connection gets round to it.
        let board = board();
        let (_, frame) = board.frame();
        assert_eq!(frame.t, 1_700_000_000_000);
    }

    /// The wasted half of a poll tick.
    ///
    /// A connection asks fifty times a second and the loop publishes once, so
    /// what matters is what an unchanged sequence number costs. It has to be
    /// nothing: no frame, no vector of readings, no string per control.
    #[test]
    fn a_frame_already_sent_is_not_built_again() {
        let board = board();
        let (seq, first) = board.frame();

        assert!(
            board.frame_after(seq).is_none(),
            "the client already has this one"
        );
        // And one behind gets it, so the check is the sequence number and not
        // a refusal to answer at all.
        let (again, second) = board.frame_after(seq - 1).expect("a frame is due");
        assert_eq!(again, seq);
        assert_eq!(on_the_wire(&second).s, first.s);
    }

    /// The frame on the wire is built once per cycle, whoever asks:
    /// a second connection gets the very bytes the first one did, and what
    /// they say is the notification a client expects.
    #[test]
    fn a_frame_is_encoded_once_for_every_connection() {
        let board = board();
        let (seq, frame) = board.frame();

        let (_, one) = board.frame_after(seq - 1).expect("a frame is due");
        let (_, other) = board.frame_after(0).expect("a frame is due");
        assert!(
            Arc::ptr_eq(&one, &other),
            "built again for the second connection"
        );
        assert_eq!(on_the_wire(&one).s, frame.s);
        assert_eq!(on_the_wire(&one).seq, seq);
    }

    /// The `Frame` inside a framed `sensors.frame` notification.
    fn on_the_wire(bytes: &[u8]) -> hwcockpit_ipc::Frame {
        let mut decoder = hwcockpit_ipc::Decoder::new();
        decoder.push(bytes);
        let payload = decoder.next_frame().expect("framed").expect("whole");
        let notification: hwcockpit_ipc::Notification =
            serde_json::from_slice(&payload).expect("a notification");
        assert_eq!(notification.method, "sensors.frame");
        serde_json::from_value(notification.params).expect("a frame")
    }

    /// The same for the news a calibration makes.
    #[test]
    fn news_already_passed_on_is_not_copied_again() {
        let desk = Desk::default();
        let seq = desk.seq();

        assert!(desk.news_after(seq).is_none(), "nothing has happened");
        assert!(
            desk.news_after(seq.wrapping_sub(1)).is_some(),
            "a session one behind is told where things stand"
        );
    }

    #[test]
    fn a_reading_that_is_not_valid_arrives_as_null() {
        // Not as a missing position, which would shift every value after it
        // into the wrong sensor.
        let (_, frame) = board().frame();
        assert_eq!(frame.s[0], Some(47.5));
        assert_eq!(frame.s[1], None, "the fan was never read");
    }

    #[test]
    fn subscribing_hands_out_the_layout_and_starts_the_frames() {
        let board = board();
        let mut session = session(vec![Right::Read]);

        let (answer, _) = dispatch(
            &Service {
                board: board.clone(),
                ..only_service()
            },
            &mut session,
            &request("sensors.subscribe", json!({})),
        );
        assert!(answer.error.is_none());
        assert!(session.subscribed);
        // From now, not from the beginning: a client that connects after an
        // hour does not want the hour.
        assert_eq!(session.sent_seq, board.seq());

        let (answer, _) = dispatch(
            &Service {
                board: board.clone(),
                ..only_service()
            },
            &mut session,
            &request("sensors.unsubscribe", json!({})),
        );
        assert!(answer.error.is_none());
        assert!(!session.subscribed);
    }

    #[test]
    fn the_layout_number_changes_when_the_hardware_does() {
        // What tells a client to ask again instead of reading values against
        // an order that no longer holds - after a wake, for instance.
        let board = board();
        let before = board.layout().layout;
        board.set_layout(Inventory::default());

        assert_ne!(board.layout().layout, before);
        assert_eq!(board.frame().1.layout, board.layout().layout);
    }

    #[test]
    fn an_administrator_may_operate_and_only_an_elevated_one_may_manage() {
        // The delegation ADR-0006 decided on: operating does not ask for a UAC
        // prompt, managing does.
        let nobody = hwcockpit_config::Security::default();
        let ordinary = ClientIdentity {
            user: "PC\\somebody".to_owned(),
            administrator: false,
            elevated: false,
            sids: Vec::new(),
        };
        assert_eq!(rights_of(&ordinary, &nobody), vec![Right::Read]);

        let admin = ClientIdentity {
            administrator: true,
            ..ordinary.clone()
        };
        assert_eq!(
            rights_of(&admin, &nobody),
            vec![Right::Read, Right::Operate]
        );

        let elevated = ClientIdentity {
            elevated: true,
            ..admin
        };
        assert_eq!(
            rights_of(&elevated, &nobody),
            vec![Right::Read, Right::Operate, Right::Manage]
        );
    }

    /// Managing asks for both, and never stands without operating.
    ///
    /// `manage` used to hang on elevation alone, which allowed a combination
    /// nobody chose: a caller who may set the threshold the emergency rule
    /// fires at, but not a fan's duty. What kept it from mattering is the
    /// pipe's own access list - a second lock doing this one's work.
    #[test]
    fn managing_is_never_granted_without_operating() {
        let nobody = hwcockpit_config::Security::default();
        let elevated_stranger = ClientIdentity {
            user: "PC\\somebody".to_owned(),
            administrator: false,
            elevated: true,
            sids: Vec::new(),
        };
        assert_eq!(
            rights_of(&elevated_stranger, &nobody),
            vec![Right::Read],
            "elevated is not enough - managing outranks operating"
        );

        // And the combination stays impossible whichever way it is built: no
        // identity yields `manage` without `operate`, and naming an account
        // as an operator gives it no more than `operate`.
        let named = hwcockpit_config::Security {
            operators: vec!["S-1-5-21-1-2-3-1001".to_owned()],
        };
        for security in [&nobody, &named] {
            for administrator in [false, true] {
                for elevated in [false, true] {
                    let rights = rights_of(
                        &ClientIdentity {
                            user: "PC\\somebody".to_owned(),
                            administrator,
                            elevated,
                            sids: vec!["S-1-5-21-1-2-3-1001".to_owned()],
                        },
                        security,
                    );
                    assert!(
                        !rights.contains(&Right::Manage) || rights.contains(&Right::Operate),
                        "administrator={administrator}, elevated={elevated}: {rights:?}"
                    );
                    assert_eq!(
                        rights.contains(&Right::Manage),
                        administrator && elevated,
                        "administrator={administrator}, elevated={elevated}: {rights:?}"
                    );
                }
            }
        }
    }

    /// ADR-0006: an account or one of its groups named as an operator may
    /// operate without being an administrator - by SID, never by name, and a
    /// group the token holds only for denying is not among its SIDs
    /// (`token.rs`, `groups_of`).
    #[test]
    fn an_account_or_a_group_named_as_an_operator_may_operate() {
        let operators = hwcockpit_config::Security {
            operators: vec![
                "S-1-5-21-1-2-3-1001".to_owned(),
                "S-1-5-21-1-2-3-1500".to_owned(),
            ],
        };
        let stranger = ClientIdentity {
            // An operator's SID where the name stands does not count.
            user: "S-1-5-21-1-2-3-1001".to_owned(),
            administrator: false,
            elevated: false,
            sids: vec!["S-1-5-21-1-2-3-1002".to_owned(), "S-1-5-32-545".to_owned()],
        };
        assert_eq!(rights_of(&stranger, &operators), vec![Right::Read]);

        let by_account = ClientIdentity {
            sids: vec!["s-1-5-21-1-2-3-1001".to_owned(), "S-1-5-32-545".to_owned()],
            ..stranger.clone()
        };
        assert_eq!(
            rights_of(&by_account, &operators),
            vec![Right::Read, Right::Operate]
        );

        let by_group = ClientIdentity {
            sids: vec![
                "S-1-5-21-1-2-3-1002".to_owned(),
                "S-1-5-32-545".to_owned(),
                "S-1-5-21-1-2-3-1500".to_owned(),
            ],
            ..stranger.clone()
        };
        assert_eq!(
            rights_of(&by_group, &operators),
            vec![Right::Read, Right::Operate]
        );

        // Elevated or not, an operator who is no administrator never manages.
        let elevated = ClientIdentity {
            elevated: true,
            ..by_group
        };
        assert_eq!(
            rights_of(&elevated, &operators),
            vec![Right::Read, Right::Operate]
        );
    }

    #[test]
    fn a_message_that_is_not_json_rpc_ends_the_connection() {
        let mut broken = request("session.ping", json!({}));
        broken.jsonrpc = "1.0".to_owned();

        let (answer, after) = dispatch(&only_service(), &mut session(vec![Right::Read]), &broken);
        assert_eq!(after, After::Close);
        assert_eq!(answer.error.expect("an error").code, code::INVALID_REQUEST);
    }

    #[test]
    fn what_a_client_calls_itself_decides_nothing() {
        // Deliberate: the kind in the greeting is for display and logging.
        // Only the token decides rights (`security-model.md`, 3.2).
        let mut as_api = Session::new("PC\\Bediener".to_owned(), vec![Right::Read], 0);
        let mut hello = greeting();
        hello.params = Some(json!({
            "protocol": PROTOCOL_VERSION,
            "client": { "kind": "api", "name": "somebody-else", "version": "9.9" }
        }));

        let (answer, _) = dispatch(&only_service(), &mut as_api, &hello);
        let result: HelloResult =
            serde_json::from_value(answer.result.expect("a result")).expect("a hello result");
        assert_eq!(result.rights, vec![Right::Read]);
    }

    /// What a window asks for when it opens an editor.
    #[test]
    fn the_configuration_comes_back_with_the_revision_to_send_back() {
        let (service, _scratch) = service();
        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("config.get", json!({})),
        );

        let result: ConfigResult =
            serde_json::from_value(answer.result.expect("a result")).expect("a configuration");
        assert_eq!(result.revision, 0);
        assert_eq!(result.revision, result.config.revision, "one number, twice");
    }

    #[test]
    fn a_configuration_is_stored_and_comes_back_changed() {
        let (service, _scratch) = service();
        let mut config = service.settings.current();
        config.curves.push(hwcockpit_config::CurveDef::Flat {
            id: "pump".to_owned(),
            name: "Pump".to_owned(),
            profile: "standard".to_owned(),
            percent: 60.0,
            output: hwcockpit_config::Output::Percent,
        });

        let mut editor = session(vec![Right::Read, Right::Operate]);
        let (answer, after) = dispatch(
            &service,
            &mut editor,
            &request(
                "config.put",
                json!({ "base_revision": 0, "config": config }),
            ),
        );

        assert_eq!(after, After::Continue);
        let stored: ConfigStored =
            serde_json::from_value(answer.result.expect("a result")).expect("a revision");
        assert_eq!(stored.revision, 1);
        assert_eq!(service.settings.current().curves.len(), 1);
        // Its own change is not news to this session, which is holding the
        // answer that says so.
        assert_eq!(editor.known_revision, 1);
    }

    /// A document as a file holds it, with a curve and a log level of its
    /// own.
    fn a_document(level: &str) -> Value {
        json!({
            "schema_version": 1,
            "revision": 41,
            "general": { "cycle_ms": 1000, "history_minutes": 60, "log_level": level },
            "curves": [
                { "id": "quiet", "name": "Leise", "type": "flat", "percent": 35 }
            ],
            "controls": {},
            "profiles": [ { "id": "standard", "name": "Standard", "assignments": {} } ],
            "active_profile": "standard"
        })
    }

    fn import(service: &Service, session: &mut Session, document: &Value) -> Response {
        dispatch(
            service,
            session,
            &request(
                "config.import",
                json!({ "base_revision": service.settings.revision(), "config": document }),
            ),
        )
        .0
    }

    /// The whole configuration is replaced by the document, and the revision
    /// the document carries counts for nothing (ADR-0023).
    #[test]
    fn an_import_replaces_the_configuration() {
        let (service, _scratch) = service();
        let mut elevated = session(vec![Right::Read, Right::Operate, Right::Manage]);

        let answer = import(&service, &mut elevated, &a_document("debug"));

        let imported: ConfigImported =
            serde_json::from_value(answer.result.expect("stored")).expect("an answer");
        assert_eq!(imported.revision, 1);
        assert_eq!(imported.kept, [] as [String; 0]);
        let now = service.settings.current();
        assert_eq!(now.revision, 1, "the next revision, not the document's 41");
        assert_eq!(now.curves.len(), 1);
        assert_eq!(
            now.general.log_level,
            Some(hwcockpit_config::LogLevel::Debug)
        );
        assert_eq!(elevated.known_revision, 1);
    }

    /// Without the right to manage, the level of the log stays as it is and
    /// the answer says so; the rest is imported (ADR-0023).
    #[test]
    fn without_manage_the_log_level_is_kept() {
        let (service, _scratch) = service();

        let answer = import(&service, &mut operator(), &a_document("debug"));

        let imported: ConfigImported =
            serde_json::from_value(answer.result.expect("stored")).expect("an answer");
        assert_eq!(imported.kept, vec!["general.log_level".to_owned()]);
        let now = service.settings.current();
        assert_eq!(now.curves.len(), 1, "the rest was imported");
        assert_eq!(now.general.log_level, None, "the level in force stays");

        // The same level as the one in force is nothing to keep.
        let answer = import(&service, &mut operator(), &a_document("warn"));
        let imported: ConfigImported =
            serde_json::from_value(answer.result.expect("stored")).expect("an answer");
        assert!(imported.kept.is_empty(), "{imported:?}");
    }

    #[test]
    fn a_document_from_a_newer_build_is_refused() {
        let (service, _scratch) = service();
        let mut document = a_document("warn");
        document["schema_version"] = json!(99);

        let answer = import(&service, &mut operator(), &document);

        let error = answer.error.expect("refused");
        assert_eq!(error.code, code::UNSUPPORTED);
        assert_eq!(error.message, "unsupported_version");
        assert_eq!(error.data.expect("data")["found"], 99);
        assert_eq!(service.settings.revision(), 0, "nothing was stored");
    }

    /// Not a configuration, and a configuration that is wrong: both come
    /// back as issues, and nothing is stored.
    #[test]
    fn a_document_that_is_no_configuration_is_refused() {
        let (service, _scratch) = service();
        let mut unknown = a_document("warn");
        unknown["colour"] = json!("blue");
        let mut invalid = a_document("warn");
        invalid["curves"][0]["percent"] = json!(250);

        for document in [unknown, invalid] {
            let answer = import(&service, &mut operator(), &document);
            let error = answer.error.expect("refused");
            assert_eq!(error.code, code::VALIDATION_FAILED, "{error:?}");
            assert_ne!(
                error.data.expect("data")["issues"]
                    .as_array()
                    .expect("a list")
                    .as_slice(),
                [] as [Value; 0]
            );
        }
        assert_eq!(service.settings.revision(), 0, "nothing was stored");
    }

    fn reload(service: &Service, session: &mut Session) -> Response {
        dispatch(service, session, &request("config.reload", json!({}))).0
    }

    fn manager() -> Session {
        session(vec![Right::Read, Right::Operate, Right::Manage])
    }

    /// A file an administrator edited is read again and stored like any
    /// change: the next revision, and the session knows it (ADR-0027).
    #[test]
    fn a_reload_puts_the_edited_file_in_force() {
        let (service, scratch) = service();
        std::fs::write(
            scratch.path().join("config.json"),
            a_document("debug").to_string(),
        )
        .expect("the file");
        let mut elevated = manager();

        let answer = reload(&service, &mut elevated);

        let stored: ConfigStored =
            serde_json::from_value(answer.result.expect("stored")).expect("an answer");
        assert_eq!(stored.revision, 1, "the next revision, not the file's 41");
        let now = service.settings.current();
        assert_eq!(now.curves.len(), 1);
        assert_eq!(
            now.general.log_level,
            Some(hwcockpit_config::LogLevel::Debug)
        );
        assert_eq!(elevated.known_revision, 1);
    }

    #[test]
    fn a_reload_takes_the_right_to_manage() {
        let (service, scratch) = service();
        std::fs::write(
            scratch.path().join("config.json"),
            a_document("warn").to_string(),
        )
        .expect("the file");

        let error = reload(&service, &mut operator()).error.expect("refused");

        assert_eq!(error.code, code::UNAUTHORIZED);
        assert_eq!(error.data.expect("data")["required"], "manage");
        assert_eq!(service.settings.revision(), 0, "nothing was read");
    }

    /// No file is not an empty configuration: the curves in force stay.
    #[test]
    fn a_reload_without_a_file_changes_nothing() {
        let (service, _scratch) = service();

        let error = reload(&service, &mut manager()).error.expect("refused");

        assert_eq!(error.code, code::NOT_FOUND);
        assert_eq!(service.settings.revision(), 0);
    }

    /// A file that is no configuration, a wrong one and one from a newer
    /// build are refused the way an import is, and nothing is stored.
    #[test]
    fn a_file_that_cannot_be_used_is_refused() {
        let mut invalid = a_document("warn");
        invalid["curves"][0]["percent"] = json!(250);
        let mut newer = a_document("warn");
        newer["schema_version"] = json!(99);

        for (text, expected) in [
            ("{ not json".to_owned(), code::VALIDATION_FAILED),
            (invalid.to_string(), code::VALIDATION_FAILED),
            (newer.to_string(), code::UNSUPPORTED),
        ] {
            let (service, scratch) = service();
            std::fs::write(scratch.path().join("config.json"), &text).expect("the file");

            let error = reload(&service, &mut manager()).error.expect("refused");

            assert_eq!(error.code, expected, "{text}: {error:?}");
            assert_eq!(service.settings.revision(), 0, "nothing was stored");
        }
    }

    /// The request is left for the loop, with the layout it will replace;
    /// the protocol thread touches no hardware (ADR-0027).
    #[test]
    fn a_rescan_is_left_for_the_loop() {
        let (service, _scratch) = service();

        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &request("sensors.rescan", json!({})),
        );

        let started: RescanStarted =
            serde_json::from_value(answer.result.expect("accepted")).expect("an answer");
        assert_eq!(started.layout, service.board.layout_number());
        assert!(service.rescan.take(), "the loop finds it");
        assert!(!service.rescan.take(), "once");
    }

    /// It moves fans, if only for a moment - reading is not enough.
    #[test]
    fn a_client_that_may_only_read_cannot_rescan() {
        let (service, _scratch) = service();

        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("sensors.rescan", json!({})),
        );

        assert_eq!(answer.error.expect("refused").code, code::UNAUTHORIZED);
        assert!(!service.rescan.take(), "nothing was asked");
    }

    #[test]
    fn a_client_that_may_only_read_cannot_import() {
        let (service, _scratch) = service();
        let answer = import(
            &service,
            &mut session(vec![Right::Read]),
            &a_document("warn"),
        );
        let error = answer.error.expect("refused");
        assert_eq!(error.code, code::UNAUTHORIZED);
        assert_eq!(service.settings.revision(), 0);
    }

    /// `config.validate` says what `config.put` would refuse, the machine's
    /// part included.
    #[test]
    fn validating_asks_the_machine_as_well() {
        let (service, _scratch) = service();
        let mut config = service.settings.current();
        config
            .sensors
            .custom
            .push(hwcockpit_config::CustomSensor::TimeAverage {
                id: "custom/fan-avg".to_owned(),
                name: "Lüfter gemittelt".to_owned(),
                sensor: "mock/board/fan/1".to_owned(),
                window_s: 10.0,
            });

        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("config.validate", json!({ "config": config })),
        );

        let verdict: ConfigVerdict =
            serde_json::from_value(answer.result.expect("a verdict")).expect("a verdict");
        assert!(!verdict.ok);
        assert_eq!(verdict.issues[0].path, "sensors.custom[0].sensor");
    }

    /// A custom sensor over the fan's speed is refused before it is stored:
    /// custom sensors are temperatures (ADR-0022).
    #[test]
    fn a_custom_sensor_over_a_speed_is_refused() {
        let (service, _scratch) = service();
        let mut config = service.settings.current();
        config
            .sensors
            .custom
            .push(hwcockpit_config::CustomSensor::TimeAverage {
                id: "custom/fan-avg".to_owned(),
                name: "Lüfter gemittelt".to_owned(),
                sensor: "mock/board/fan/1".to_owned(),
                window_s: 10.0,
            });

        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read, Right::Operate]),
            &request(
                "config.put",
                json!({ "base_revision": 0, "config": config }),
            ),
        );

        let error = answer.error.expect("refused");
        assert_eq!(error.code, code::VALIDATION_FAILED);
        assert_eq!(
            error.data.expect("data")["issues"][0]["path"],
            "sensors.custom[0].sensor"
        );
        assert_eq!(service.settings.revision(), 0, "nothing was stored");
    }

    /// Reading the configuration is one right; changing it is another
    /// (ADR-0006). A client that only watches must not be able to drive.
    #[test]
    fn a_client_that_may_only_read_cannot_change_anything() {
        let (service, _scratch) = service();
        let config = service.settings.current();
        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request(
                "config.put",
                json!({ "base_revision": 0, "config": config }),
            ),
        );

        let error = answer.error.expect("an error");
        assert_eq!(error.code, code::UNAUTHORIZED);
        assert_eq!(error.data.expect("data")["required"], "operate");
        assert_eq!(service.settings.revision(), 0, "nothing was stored");
    }

    /// The level of the service's log is the part of the configuration an
    /// administrator without elevation may not change (`security-model.md`,
    /// 3.2) - and a change that leaves it alone does not need more than
    /// `operate`, whatever else it touches.
    #[test]
    fn only_an_elevated_client_may_change_the_log_level() {
        let (service, _scratch) = service();
        let mut config = service.settings.current();
        config.general.log_level = Some(hwcockpit_config::LogLevel::Debug);
        let put = |base: u64, config: &hwcockpit_config::Config| {
            request(
                "config.put",
                json!({ "base_revision": base, "config": config }),
            )
        };

        let (refused, _) = dispatch(&service, &mut operator(), &put(0, &config));
        let error = refused.error.expect("an error");
        assert_eq!(error.code, code::UNAUTHORIZED);
        assert_eq!(error.data.expect("data")["required"], "manage");
        assert_eq!(service.settings.revision(), 0, "nothing was stored");

        let mut elevated = session(vec![Right::Read, Right::Operate, Right::Manage]);
        let (stored, _) = dispatch(&service, &mut elevated, &put(0, &config));
        assert!(stored.error.is_none(), "{stored:?}");
        assert_eq!(
            service.settings.current().general.log_level,
            Some(hwcockpit_config::LogLevel::Debug)
        );

        // The level stays as it is; the operator may change everything else.
        let mut unchanged = service.settings.current();
        unchanged.general.history_minutes = 30;
        let (answer, _) = dispatch(&service, &mut operator(), &put(1, &unchanged));
        assert!(answer.error.is_none(), "{answer:?}");
    }

    /// A change is judged against the configuration it quotes, and quoting
    /// one that is not in force is a conflict before it is anything else.
    ///
    /// The race this closes cannot be timed in a test: a session without
    /// `manage` quoting the next revision, judged against this one, and an
    /// administrator taking that next revision before the write. What can be
    /// shown is the rule that closes it - nothing is judged against a
    /// configuration the change does not quote. Before, this answered
    /// `unauthorized`, measured against revision 0.
    #[test]
    fn a_change_quoting_another_revision_is_a_conflict_first() {
        let (service, _scratch) = service();
        let mut config = service.settings.current();
        config.general.log_level = Some(hwcockpit_config::LogLevel::Debug);
        let ahead = request(
            "config.put",
            json!({ "base_revision": 1, "config": config }),
        );

        let (answer, _) = dispatch(&service, &mut operator(), &ahead);
        let error = answer.error.expect("an error");
        assert_eq!(error.code, code::CONFLICT, "{error:?}");
        assert_eq!(error.data.expect("data")["current_revision"], 0);
    }

    /// Switching the Windows application log on is the administrator's, like
    /// the level (ADR-0031): what lands in a system-wide log is not for a
    /// session without elevation to decide.
    #[test]
    fn only_an_elevated_client_may_switch_the_event_log_on() {
        let (service, _scratch) = service();
        let mut config = service.settings.current();
        config.general.event_log = true;
        let put = |base: u64, config: &hwcockpit_config::Config| {
            request(
                "config.put",
                json!({ "base_revision": base, "config": config }),
            )
        };

        let (refused, _) = dispatch(&service, &mut operator(), &put(0, &config));
        let error = refused.error.expect("an error");
        assert_eq!(error.code, code::UNAUTHORIZED);
        assert_eq!(error.data.expect("data")["required"], "manage");
        assert!(!service.settings.current().general.event_log, "not stored");

        let mut elevated = manager();
        let (stored, _) = dispatch(&service, &mut elevated, &put(0, &config));
        assert!(stored.error.is_none(), "{stored:?}");
        assert!(service.settings.current().general.event_log);
    }

    /// Reading the board's embedded controller is the administrator's
    /// (ADR-0181, ADR-0142): it changes what the service does to the
    /// hardware, at a risk to the firmware's own exchange with it. Switching
    /// it off again is the same change, and takes the same right.
    #[test]
    fn only_an_elevated_client_may_switch_the_embedded_controller() {
        let (service, _scratch) = service();
        let mut config = service.settings.current();
        config.general.embedded_controller = true;
        let put = |base: u64, config: &hwcockpit_config::Config| {
            request(
                "config.put",
                json!({ "base_revision": base, "config": config }),
            )
        };

        let (refused, _) = dispatch(&service, &mut operator(), &put(0, &config));
        let error = refused.error.expect("an error");
        assert_eq!(error.code, code::UNAUTHORIZED);
        assert_eq!(error.data.expect("data")["required"], "manage");
        assert!(!service.settings.current().general.embedded_controller);

        let (stored, _) = dispatch(&service, &mut manager(), &put(0, &config));
        assert!(stored.error.is_none(), "{stored:?}");
        assert!(service.settings.current().general.embedded_controller);

        let mut off = service.settings.current();
        off.general.embedded_controller = false;
        let (refused, _) = dispatch(&service, &mut operator(), &put(1, &off));
        assert_eq!(refused.error.expect("an error").code, code::UNAUTHORIZED);
        assert!(service.settings.current().general.embedded_controller);
    }

    /// Imported without the right to manage, the switch of the embedded
    /// controller stays as it is and the answer names it (ADR-0023;
    /// ADR-0181).
    #[test]
    fn without_manage_the_embedded_controller_is_kept() {
        let (service, _scratch) = service();
        let mut document = a_document("warn");
        document["general"]["embedded_controller"] = json!(true);
        let answer = import(&service, &mut operator(), &document);

        let imported: ConfigImported =
            serde_json::from_value(answer.result.expect("stored")).expect("an answer");
        assert!(
            imported
                .kept
                .contains(&"general.embedded_controller".to_owned()),
            "{:?}",
            imported.kept
        );
        assert!(!service.settings.current().general.embedded_controller);
    }

    /// Reading the SMU's power table is the administrator's (ADR-0183,
    /// ADR-0142): every reading sends the processor's management unit a
    /// command, through a mailbox other processes share. Switching it off
    /// again is the same change, and takes the same right.
    #[test]
    fn only_an_elevated_client_may_switch_the_smu_table() {
        let (service, _scratch) = service();
        let mut config = service.settings.current();
        config.general.smu_table = true;
        let put = |base: u64, config: &hwcockpit_config::Config| {
            request(
                "config.put",
                json!({ "base_revision": base, "config": config }),
            )
        };

        let (refused, _) = dispatch(&service, &mut operator(), &put(0, &config));
        let error = refused.error.expect("an error");
        assert_eq!(error.code, code::UNAUTHORIZED);
        assert_eq!(error.data.expect("data")["required"], "manage");
        assert!(!service.settings.current().general.smu_table);

        let (stored, _) = dispatch(&service, &mut manager(), &put(0, &config));
        assert!(stored.error.is_none(), "{stored:?}");
        assert!(service.settings.current().general.smu_table);

        let mut off = service.settings.current();
        off.general.smu_table = false;
        let (refused, _) = dispatch(&service, &mut operator(), &put(1, &off));
        assert_eq!(refused.error.expect("an error").code, code::UNAUTHORIZED);
        assert!(service.settings.current().general.smu_table);
    }

    /// Imported without the right to manage, the switch of the SMU's table
    /// stays as it is and the answer names it (ADR-0023; ADR-0183).
    #[test]
    fn without_manage_the_smu_table_is_kept() {
        let (service, _scratch) = service();
        let mut document = a_document("warn");
        document["general"]["smu_table"] = json!(true);
        let answer = import(&service, &mut operator(), &document);

        let imported: ConfigImported =
            serde_json::from_value(answer.result.expect("stored")).expect("an answer");
        assert!(
            imported.kept.contains(&"general.smu_table".to_owned()),
            "{:?}",
            imported.kept
        );
        assert!(!service.settings.current().general.smu_table);
    }

    /// Reading an unlisted notebook's fans through its firmware is the
    /// administrator's (ADR-0185, ADR-0142): it asks a status query nobody
    /// has read on that firmware. Switching it off again is the same change,
    /// and takes the same right.
    #[test]
    fn only_an_elevated_client_may_switch_the_asus_firmware_fans() {
        let (service, _scratch) = service();
        let mut config = service.settings.current();
        config.general.asus_firmware_fans = true;
        let put = |base: u64, config: &hwcockpit_config::Config| {
            request(
                "config.put",
                json!({ "base_revision": base, "config": config }),
            )
        };

        let (refused, _) = dispatch(&service, &mut operator(), &put(0, &config));
        let error = refused.error.expect("an error");
        assert_eq!(error.code, code::UNAUTHORIZED);
        assert_eq!(error.data.expect("data")["required"], "manage");
        assert!(!service.settings.current().general.asus_firmware_fans);

        let (stored, _) = dispatch(&service, &mut manager(), &put(0, &config));
        assert!(stored.error.is_none(), "{stored:?}");
        assert!(service.settings.current().general.asus_firmware_fans);

        let mut off = service.settings.current();
        off.general.asus_firmware_fans = false;
        let (refused, _) = dispatch(&service, &mut operator(), &put(1, &off));
        assert_eq!(refused.error.expect("an error").code, code::UNAUTHORIZED);
        assert!(service.settings.current().general.asus_firmware_fans);
    }

    /// Imported without the right to manage, the switch for the notebook's
    /// fans stays as it is and the answer names it (ADR-0023;
    /// ADR-0185).
    #[test]
    fn without_manage_the_asus_firmware_fans_are_kept() {
        let (service, _scratch) = service();
        let mut document = a_document("warn");
        document["general"]["asus_firmware_fans"] = json!(true);
        let answer = import(&service, &mut operator(), &document);

        let imported: ConfigImported =
            serde_json::from_value(answer.result.expect("stored")).expect("an answer");
        assert!(
            imported
                .kept
                .contains(&"general.asus_firmware_fans".to_owned()),
            "{:?}",
            imported.kept
        );
        assert!(!service.settings.current().general.asus_firmware_fans);
    }

    /// Off by default, and then absent from the file (ADR-0185).
    #[test]
    fn the_asus_firmware_fans_are_off_and_unwritten_by_default() {
        let config = hwcockpit_config::Config::default();
        assert!(!config.general.asus_firmware_fans);
        let written = serde_json::to_value(&config).expect("written");
        assert!(written["general"].get("asus_firmware_fans").is_none());
    }

    /// Imported without the right to manage, both settings stay as they are
    /// and the answer names them (ADR-0023; ADR-0031).
    #[test]
    fn without_manage_the_event_log_setting_is_kept() {
        let (service, _scratch) = service();
        let mut elevated = manager();
        let mut on = service.settings.current();
        on.general.event_log = true;
        dispatch(
            &service,
            &mut elevated,
            &request("config.put", json!({ "base_revision": 0, "config": on })),
        );

        let mut document = a_document("debug");
        document["general"]["event_log"] = json!(false);
        let answer = import(&service, &mut operator(), &document);

        let imported: ConfigImported =
            serde_json::from_value(answer.result.expect("stored")).expect("an answer");
        assert_eq!(
            imported.kept,
            vec![
                "general.log_level".to_owned(),
                "general.event_log".to_owned()
            ]
        );
        let now = service.settings.current();
        assert!(now.general.event_log, "the setting in force stays");
        assert_eq!(now.curves.len(), 1, "the rest was imported");
    }

    /// Writing down the default is not a change: a configuration that never
    /// named a level has the default one.
    #[test]
    fn naming_the_default_log_level_is_not_a_change() {
        let (service, _scratch) = service();
        let mut config = service.settings.current();
        config.general.log_level = Some(hwcockpit_config::LogLevel::default());

        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &request(
                "config.put",
                json!({ "base_revision": 0, "config": config }),
            ),
        );

        assert!(answer.error.is_none(), "{answer:?}");
    }

    /// What a settings page needs to describe the log: where it is, and
    /// whether the setting decides what goes into it.
    #[test]
    fn system_info_describes_the_log() {
        let (answer, _) = dispatch(
            &only_service(),
            &mut session(vec![Right::Read]),
            &request("system.info", json!({})),
        );

        let info: SystemInfo =
            serde_json::from_value(answer.result.expect("a result")).expect("system info");
        assert_eq!(info.logging, hwcockpit_ipc::LoggingInfo::default());
    }

    /// The memory devices read at start reach the window with the
    /// description, as they were read (ADR-0154).
    #[test]
    fn system_info_names_the_memory_devices_the_firmware_names() {
        let module = hwcockpit_ipc::MemoryModule {
            place: Some("Controller0-ChannelA".to_owned()),
            bytes: Some(2 << 30),
            form: Some("row_of_chips".to_owned()),
            kind: Some("LPDDR5".to_owned()),
            speed: Some(7467),
            ..hwcockpit_ipc::MemoryModule::default()
        };
        let mut service = only_service();
        service.facts.memory_modules = vec![module.clone()];
        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("system.info", json!({})),
        );

        let info: SystemInfo =
            serde_json::from_value(answer.result.expect("a result")).expect("system info");
        assert_eq!(info.memory_modules, vec![module]);
    }

    /// The modules' temperatures as the scan found them reach the window
    /// as they were found (ADR-0180): a sensor, and a reason beside it.
    #[test]
    fn system_info_names_the_modules_temperatures_and_their_reasons() {
        let temperatures = hwcockpit_ipc::ModuleTemperatures {
            controller: Some("i801".to_owned()),
            reason: None,
            modules: vec![
                hwcockpit_ipc::ModuleTemperature {
                    slot: 0,
                    device: Some("jc42".to_owned()),
                    sensor: Some("memory/dimm-0/temp/module".to_owned()),
                    reason: None,
                },
                hwcockpit_ipc::ModuleTemperature {
                    slot: 2,
                    reason: Some("no_sensor".to_owned()),
                    ..hwcockpit_ipc::ModuleTemperature::default()
                },
            ],
        };
        let mut service = only_service();
        service.facts.module_temperatures = Some(temperatures.clone());
        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("system.info", json!({})),
        );

        let info: SystemInfo =
            serde_json::from_value(answer.result.expect("a result")).expect("system info");
        assert_eq!(info.module_temperatures, Some(temperatures));
    }

    /// `system.info` hands the graphics on in the order the start put them
    /// in - the processor's first, then the NVIDIA cards, then the AMD cards
    /// (`facts_about` in `crates/hwcockpitd/src/startup.rs`) - and adds,
    /// drops and reorders nothing (ADR-0178 pins it before the cut).
    #[test]
    fn system_info_hands_the_graphics_on_in_their_order() {
        let adapter = |vendor: &str, prefix: &str| GraphicsInfo {
            vendor: vendor.to_owned(),
            name: format!("{vendor} adapter"),
            integrated: vendor == "intel",
            pci: None,
            prefix: prefix.to_owned(),
            sensors: hwcockpit_ipc::GraphicsSensors {
                total: None,
                engines: Vec::new(),
                shared_used: None,
                shared_total: None,
                dedicated_used: None,
                dedicated_total: None,
                power: None,
                clock: None,
                temperature: None,
                voltage: None,
                fan_speed: None,
            },
            power_module: None,
            library: None,
            throttle_celsius: None,
            highest_celsius: None,
        };
        let graphics = vec![
            adapter("intel", "gpu/intel/0"),
            adapter("nvidia", "gpu/nvidia/0"),
            adapter("amd", "gpu/amd/0"),
            adapter("amd", "gpu/amd/1"),
        ];
        let mut service = only_service();
        service.facts.graphics = graphics.clone();
        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("system.info", json!({})),
        );

        let info: SystemInfo =
            serde_json::from_value(answer.result.expect("a result")).expect("system info");
        assert_eq!(info.graphics, graphics);
    }

    /// `system.info` over every graphics class at once, as the start
    /// describes them: the processor's adapters, then the NVIDIA card, then
    /// the AMD card, each with its vendor, its library and whether it is in
    /// the processor. Each class's fields are pinned in its own module
    /// (`gpu.rs`, `nvidia.rs`, `amd.rs`).
    #[test]
    fn system_info_lists_every_graphics_class_as_the_start_described_it() {
        use crate::testing::{
            FakeAdl, FakeCard, FakeIntel, Graphics, amd_cards, intel_graphics, nvidia_cards,
            nvidia_instance,
        };
        let anchors = crate::slots::Anchors::default;
        let graphics = Graphics {
            intel: intel_graphics(vec![FakeIntel::arc()], &anchors()),
            nvidia: nvidia_cards(
                vec![FakeCard::new()],
                vec![nvidia_instance(8)],
                Vec::new(),
                &anchors(),
            ),
            amd: amd_cards(&FakeAdl::overdrive_n(), &anchors()),
        };
        let mut service = only_service();
        service.facts.graphics = graphics.facts().graphics;
        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("system.info", json!({})),
        );

        let result = answer.result.expect("a result");
        let listed: Vec<Value> = result["graphics"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|adapter| {
                json!([
                    adapter["vendor"],
                    adapter["prefix"],
                    adapter["library"],
                    adapter["integrated"]
                ])
            })
            .collect();
        assert_eq!(
            listed,
            [
                json!(["intel", "gpu/intel/0", "ControlLib.dll", true]),
                json!(["nvidia", "gpu/nvidia/0", "nvapi64.dll", false]),
                json!(["amd", "gpu/amd/0", "atiadlxx.dll", false]),
            ]
        );
        assert_eq!(
            result["graphics"],
            serde_json::to_value(&service.facts.graphics).expect("serialises"),
            "and every field as the backends described it"
        );
    }

    /// What `system.info` says of an AMD card, field by field, as the wire
    /// carries it (ADR-0118): the made-up card, matched to none of Windows'
    /// adapters - so no load, no engines, no PCI numbers.
    #[test]
    fn system_info_describes_an_amd_card_field_by_field() {
        let cards = crate::testing::amd_cards(
            &crate::testing::FakeAdl::overdrive_n(),
            &crate::slots::Anchors::default(),
        );
        let mut service = only_service();
        service.facts.graphics = crate::testing::graphics_facts(cards.as_ref()).graphics;
        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("system.info", json!({})),
        );

        let result = answer.result.expect("a result");
        assert_eq!(
            result["graphics"],
            json!([{
                "vendor": "amd",
                "name": "AMD Radeon RX 6800",
                "integrated": false,
                "prefix": "gpu/amd/0",
                "sensors": {
                    "engines": [],
                    "dedicated_used": "gpu/amd/0/data/dedicated-used",
                    "dedicated_total": "gpu/amd/0/data/dedicated-total",
                    "power": "gpu/amd/0/power/total",
                    "clock": "gpu/amd/0/clock/core",
                    "temperature": "gpu/amd/0/temp/edge",
                    "voltage": "gpu/amd/0/volt/core",
                    "fan_speed": "gpu/amd/0/fan/0"
                },
                "library": "atiadlxx.dll"
            }])
        );
    }

    /// Two windows, one configuration. The second one is told rather than
    /// quietly overwriting the first (`ipc.md`, section 6).
    #[test]
    fn a_change_built_on_an_older_revision_is_refused_with_the_current_one() {
        let (service, _scratch) = service();
        let config = service.settings.current();
        let mut editor = session(vec![Right::Read, Right::Operate]);
        let put = request(
            "config.put",
            json!({ "base_revision": 0, "config": config }),
        );

        let (first, _) = dispatch(&service, &mut editor, &put);
        assert!(first.error.is_none(), "{first:?}");
        let (second, _) = dispatch(&service, &mut editor, &put);

        let error = second.error.expect("an error");
        assert_eq!(error.code, code::CONFLICT);
        assert_eq!(error.data.expect("data")["current_revision"], 1);
    }

    #[test]
    fn an_impossible_configuration_is_refused_with_every_issue() {
        let (service, _scratch) = service();
        let mut config = service.settings.current();
        config.profiles[0].assignments.insert(
            "mock/board/control/1".to_owned(),
            hwcockpit_config::Mode::Curve {
                curve: "gone".to_owned(),
            },
        );

        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read, Right::Operate]),
            &request(
                "config.put",
                json!({ "base_revision": 0, "config": config }),
            ),
        );

        let error = answer.error.expect("an error");
        assert_eq!(error.code, code::VALIDATION_FAILED);
        let issues = error.data.expect("data");
        let issues = issues["issues"].as_array().expect("a list of issues");
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert!(
            issues[0]["path"]
                .as_str()
                .is_some_and(|path| path.contains("assignments")),
            "{issues:?}"
        );
        assert_eq!(service.settings.revision(), 0, "nothing was stored");
    }

    /// Asking whether something would be accepted is a question, not a
    /// failure - so it comes back as an answer even when the answer is no.
    #[test]
    fn validating_a_broken_configuration_answers_rather_than_fails() {
        let (service, _scratch) = service();
        let mut config = service.settings.current();
        config.general.cycle_ms = 5;

        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("config.validate", json!({ "config": config })),
        );

        assert!(answer.error.is_none(), "{answer:?}");
        let verdict: ConfigVerdict =
            serde_json::from_value(answer.result.expect("a result")).expect("a verdict");
        assert!(!verdict.ok);
        assert_eq!(verdict.issues.len(), 1, "{:?}", verdict.issues);
        assert_eq!(verdict.issues[0].path, "general.cycle_ms");
    }

    /// The tachometer the hardware names for a control reaches the window as
    /// a candidate (F-003) - and its absence as an absence, not as a guess.
    #[test]
    fn the_layout_names_the_candidate_tachometer_of_a_control() {
        let service = only_service();
        service.board.set_layout(Inventory {
            sensors: vec![sensor("mock/board/fan/1", SensorKind::Speed)],
            controls: vec![
                ControlDescriptor {
                    id: ControlId::new("mock/board/control/1").expect("identifier"),
                    name: "Case fan".to_owned(),
                    min_duty: Duty::new(20.0),
                    supports_zero: true,
                    stopping_needs_release: false,
                    automatic_of_its_own: false,
                    no_firmware_automatic: false,
                    calibrate_first: false,
                    consent_first: false,
                    prove_first: false,
                    consented: false,
                    writable: true,
                    tachometer: Some(SensorId::new("mock/board/fan/1").expect("identifier")),
                },
                ControlDescriptor {
                    id: ControlId::new("mock/board/control/2").expect("identifier"),
                    name: "Pump".to_owned(),
                    min_duty: Duty::new(20.0),
                    supports_zero: false,
                    stopping_needs_release: false,
                    automatic_of_its_own: false,
                    no_firmware_automatic: false,
                    calibrate_first: false,
                    consent_first: false,
                    prove_first: false,
                    consented: false,
                    writable: true,
                    tachometer: None,
                },
            ],
        });

        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("sensors.list", json!({})),
        );
        let layout = answer.result.expect("a layout");
        assert_eq!(layout["controls"][0]["tachometer"], "mock/board/fan/1");
        assert!(layout["controls"][1].get("tachometer").is_none());
    }

    fn operator() -> Session {
        session(vec![Right::Read, Right::Operate])
    }

    /// A right this build does not know - one a newer client might claim to
    /// hold - grants nothing (ADR-0086): rights are what the service gave,
    /// and it gives only the three it knows.
    #[test]
    fn an_unknown_right_grants_nothing() {
        let session = session(vec![Right::Unknown]);
        for right in [Right::Read, Right::Operate, Right::Manage] {
            assert!(!session.may(right), "{right:?}");
        }
    }

    /// Every method of the protocol, and a few it does not know - taken
    /// from the protocol's own list, so that a method added later is in it
    /// (ADR-0213; until 2026-10-26 the list was written out here, and two
    /// methods had been added since).
    ///
    /// Without `diagnostics.report`: it builds a real hardware report, and no
    /// test here touches hardware (AGENTS.md).
    fn a_method() -> impl proptest::strategy::Strategy<Value = String> {
        use proptest::prelude::*;
        let known: Vec<&'static str> = hwcockpit_ipc::methods::ALL
            .iter()
            .map(|(name, _, _)| *name)
            .filter(|name| *name != "diagnostics.report")
            .collect();
        prop_oneof![
            proptest::sample::select(known).prop_map(str::to_owned),
            "[a-z._]{0,24}",
        ]
    }

    /// Any JSON, with the keys the handlers look for among the random ones,
    /// so that a good part of it reaches past the first check.
    fn any_params() -> impl proptest::strategy::Strategy<Value = Value> {
        use proptest::prelude::*;
        let key = prop_oneof![
            proptest::sample::select(vec![
                "control",
                "tachometer",
                "curve",
                "mode",
                "percent",
                "profile",
                "config",
                "base_revision",
                "revision",
                "level",
                "lines",
                "minutes",
                "name",
                "controls",
                "sensors",
            ])
            .prop_map(str::to_owned),
            "[a-z_]{1,10}",
        ];
        let leaf = prop_oneof![
            Just(Value::Null),
            any::<bool>().prop_map(Value::from),
            any::<i64>().prop_map(Value::from),
            any::<f64>().prop_filter_map("finite", |number| {
                serde_json::Number::from_f64(number).map(Value::Number)
            }),
            "[a-z0-9/_.-]{0,16}".prop_map(Value::from),
            Just(Value::from("mock/board/control/1")),
            Just(Value::from("mock/board/fan/1")),
        ];
        leaf.prop_recursive(3, 32, 5, move |inner| {
            prop_oneof![
                proptest::collection::vec(inner.clone(), 0..5).prop_map(Value::Array),
                proptest::collection::vec((key.clone(), inner), 0..5)
                    .prop_map(|pairs| Value::Object(pairs.into_iter().collect())),
            ]
        })
    }

    /// Parameters of the size a frame may carry (ADR-0213): one key the
    /// handlers look for, holding a long string, a long array or a nesting
    /// as deep as the parser lets through.
    fn large_params() -> impl proptest::strategy::Strategy<Value = Value> {
        use proptest::prelude::*;
        let key = proptest::sample::select(vec![
            "control", "curve", "profile", "config", "name", "controls", "sensors", "level",
        ]);
        prop_oneof![
            (key.clone(), 0_usize..=3_500_000)
                .prop_map(|(key, length)| json!({ key: "a".repeat(length) })),
            (key.clone(), 0_usize..=200_000)
                .prop_map(|(key, length)| json!({ key: vec![Value::from(1); length] })),
            (key, 1_usize..=120).prop_map(|(key, depth)| {
                let mut nested = Value::Null;
                for _ in 0..depth {
                    nested = json!([nested]);
                }
                json!({ key: nested })
            }),
        ]
    }

    /// How long the dispatcher may take over one request (ADR-0213): the
    /// control loop's cycle is a second, and the watchdog waits five.
    const ANSWERED_WITHIN: Duration = Duration::from_secs(2);

    /// How many requests the property test sends: 256 at every run, as many
    /// as `HWCOCKPIT_DISPATCH_CASES` says in the heavy run (`heavy.yml`).
    fn dispatch_cases() -> u32 {
        std::env::var("HWCOCKPIT_DISPATCH_CASES")
            .ok()
            .and_then(|cases| cases.parse().ok())
            .unwrap_or(256)
    }

    proptest::proptest! {
        #![proptest_config(proptest::test_runner::Config {
            cases: dispatch_cases(),
            ..proptest::test_runner::Config::default()
        })]

        /// No request makes the dispatcher panic or take long, whatever its
        /// method and its parameters, up to the size a frame may have
        /// (ADR-0085, ADR-0213). A panic is contained to its
        /// connection now, but it is still a bug: rule 5 says there are none.
        /// A request that takes long holds its connection - and, where its
        /// handler holds the machine, the control loop.
        ///
        /// A large request goes the way it comes over the pipe: as text no
        /// longer than a frame, its envelope read as the transport reads it,
        /// and its parameters left in the message for the handler to read
        /// (decided on 2026-11-14).
        #[test]
        fn no_request_makes_the_dispatcher_panic(
            method in a_method(),
            params in proptest::prop_oneof![9 => any_params(), 1 => large_params()],
        ) {
            let (service, _scratch) = service();
            let mut session = session(vec![Right::Read, Right::Operate, Right::Manage]);
            let text = serde_json::to_vec(&request(&method, params)).expect("serialises");
            proptest::prop_assume!(text.len() <= hwcockpit_ipc::MAX_FRAME_BYTES);
            let parsed: Request = match serde_json::from_slice(&text) {
                Ok(parsed) => parsed,
                // Deeper than the parser takes: the transport answers it
                // before the dispatcher sees it.
                Err(_) => return Ok(()),
            };
            let call = Call {
                params: Params::Message(&text),
                ..Call::of(&parsed)
            };

            let began = Instant::now();
            let _ = dispatched(&service, &mut session, &call);
            let took = began.elapsed();

            proptest::prop_assert!(
                took < ANSWERED_WITHIN,
                "{method} with {} bytes took {took:?}",
                text.len()
            );
        }
    }

    /// Without an emergency rule nothing is taken over (ADR-0020): not a
    /// calibration, and not an identification - both drive a fan.
    #[test]
    fn without_an_emergency_rule_no_fan_is_driven() {
        let (mut service, _scratch) = service();
        service.facts.emergency = None;

        let (calibration, _) = dispatch(
            &service,
            &mut operator(),
            &calibrate_request(json!({
                "control": "mock/board/control/1",
                "tachometer": "mock/board/fan/1"
            })),
        );
        let error = calibration.error.expect("refused");
        assert_eq!(error.code, code::UNSUPPORTED);
        assert_eq!(
            error.data.as_ref().and_then(|data| data.get("reason")),
            Some(&json!("emergency_unarmed"))
        );

        let (identification, _) = dispatch(
            &service,
            &mut operator(),
            &request(
                "identify.start",
                json!({ "control": "mock/board/control/1" }),
            ),
        );
        let error = identification.error.expect("refused");
        assert_eq!(
            error.data.as_ref().and_then(|data| data.get("reason")),
            Some(&json!("emergency_unarmed"))
        );
        assert!(!service.calibrations.busy());
    }

    /// `system.info` tells the processor and the rule, for the processor
    /// page (ADR-0020).
    #[test]
    fn system_info_tells_the_processor_and_the_rule() {
        let (mut service, _scratch) = service();
        service.facts.processor = Some(ProcessorInfo {
            vendor: "intel".to_owned(),
            brand: "Intel(R) Core(TM) Ultra 7 155H".to_owned(),
            family: 6,
            model: 0xAA,
            sensor: "cpu/0/temp/package".to_owned(),
            reading: "package".to_owned(),
            tj_max_celsius: Some(110.0),
            tcc_offset_kelvin: Some(18.0),
            throttle_celsius: Some(92.0),
            module: hwcockpit_ipc::ModuleInfo {
                name: "IntelMSR".to_owned(),
                release: "0.2.11".to_owned(),
                file: None,
                sha256: None,
            },
            power: None,
            cores: Vec::new(),
            chiplets: Vec::new(),
            voltages: Vec::new(),
            clocks: Vec::new(),
            loads: Vec::new(),
            core_classes: Vec::new(),
            power_limits: None,
            power_info: None,
            turbo_mhz: Vec::new(),
            limited_package: None,
            limited_cores: None,
            limited_memory: None,
            powers: Vec::new(),
            voltages_requested: false,
            regulator_core: None,
            regulator_soc: None,
            smu: None,
            telemetry: None,
            npu: None,
            particulars: None,
        });

        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &request("system.info", json!({})),
        );
        let info: SystemInfo = serde_json::from_value(answer.result.expect("info")).expect("info");

        assert_eq!(
            info.processor
                .and_then(|processor| processor.throttle_celsius),
            Some(92.0)
        );
        let rule = info.emergency.expect("armed");
        assert_eq!(rule.basis, "simulator");
        // The scaffolding rule holds for no time at all, and the wire carries
        // seconds now rather than a count of passes: what this asserts
        // is that the field arrives, whatever it says.
        assert!(rule.hold_s.abs() < f32::EPSILON, "{}", rule.hold_s);
    }

    /// The status says what the emergency rule is doing (ADR-0059), and
    /// whether its holding is an emergency: only where it holds at least
    /// one output at 100 % (ADR-0139).
    #[test]
    fn the_status_says_what_the_emergency_rule_is_doing() {
        let service = only_service();
        let ask = |service: &Service| {
            let (answer, _) = dispatch(
                service,
                &mut operator(),
                &request("system.status", json!({})),
            );
            serde_json::from_value::<SystemStatus>(answer.result.expect("a status"))
                .expect("status")
        };

        // The rule holds four outputs at full: an emergency, as before.
        service
            .board
            .set_emergency(EmergencyState::Active, Vec::new(), (4, false));
        let status = ask(&service);
        assert!(status.emergency);
        assert_eq!(status.emergency_state, "active");
        assert_eq!(status.emergency_controls, Some(4));
        assert!(!status.holds_and_moves_nothing());

        // The rule holds and has nothing to move: its state says so, and
        // there is no emergency - which is the pair a page reads "the
        // processor is at the emergency threshold" from.
        service
            .board
            .set_emergency(EmergencyState::Active, Vec::new(), (0, false));
        let status = ask(&service);
        assert!(!status.emergency);
        assert_eq!(status.emergency_state, "active");
        assert_eq!(status.emergency_controls, Some(0));
        assert!(status.holds_and_moves_nothing());

        // The case ADR-0059 was built for: the rule is configured, its source
        // has gone quiet, and the curves carry on. `emergency` alone says
        // `false` here and says it for the wrong reason - exactly as it would
        // if everything were fine.
        service
            .board
            .set_emergency(EmergencyState::SourceLost, Vec::new(), (0, false));
        let status = ask(&service);
        assert!(!status.emergency);
        assert_eq!(status.emergency_state, "source_lost");
        assert_eq!(status.emergency_controls, Some(0), "said, also as nought");

        service
            .board
            .set_emergency(EmergencyState::Armed, Vec::new(), (0, false));
        let status = ask(&service);
        assert_eq!(status.emergency_state, "armed");
        assert_eq!(status.emergency_controls, Some(0));

        // A count without the rule holding is not an emergency: only the two
        // together are, whatever a caller hands over.
        service
            .board
            .set_emergency(EmergencyState::Armed, Vec::new(), (2, false));
        let status = ask(&service);
        assert!(!status.emergency);
        assert_eq!(status.emergency_controls, Some(0));

        // A card's own rule holds three outputs at full (ADR-0253): an
        // emergency, counted as the processor's is, the card named, and the
        // processor's rule still only armed.
        let card = "gpu/nvidia/0/temp/core".to_owned();
        service
            .board
            .set_emergency(EmergencyState::Armed, vec![card.clone()], (3, false));
        let status = ask(&service);
        assert!(status.emergency);
        assert_eq!(status.emergency_controls, Some(3));
        assert_eq!(status.emergency_devices, vec![card.clone()]);
        assert_eq!(status.emergency_state, "armed");
        assert!(!status.holds_and_moves_nothing());

        // Holding with nothing to move: named, and no emergency.
        service
            .board
            .set_emergency(EmergencyState::Armed, vec![card.clone()], (0, false));
        let status = ask(&service);
        assert!(!status.emergency);
        assert_eq!(status.emergency_devices, vec![card.clone()]);

        // Standing through a gap in its reading after it moved outputs
        // (decided on 2026-11-21): still the emergency, named, with nothing
        // moved for it in this cycle - `emergency` beside a count of nought.
        service
            .board
            .set_emergency(EmergencyState::Armed, vec![card.clone()], (0, true));
        let status = ask(&service);
        assert!(status.emergency, "the emergency stands through the gap");
        assert_eq!(
            status.emergency_controls,
            Some(0),
            "nothing moved this cycle"
        );
        assert_eq!(status.emergency_devices, vec![card]);
        assert!(!status.holds_and_moves_nothing());
    }

    /// Without the watchdog or the suspend notification a calibration is
    /// refused like the loop's takeover, and `system.info` names the reason
    /// (ADR-0082).
    #[test]
    fn without_a_safeguard_nothing_is_calibrated() {
        let (mut service, _scratch) = service();
        service.facts.unguarded();

        let (calibration, _) = dispatch(
            &service,
            &mut operator(),
            &calibrate_request(json!({
                "control": "mock/board/control/1",
                "tachometer": "mock/board/fan/1"
            })),
        );
        let error = calibration.error.expect("refused");
        assert_eq!(error.code, code::UNSUPPORTED);
        assert_eq!(
            error.data.as_ref().and_then(|data| data.get("reason")),
            Some(&json!("unguarded"))
        );
        assert!(!service.calibrations.busy());

        let (info, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("system.info", json!({})),
        );
        let warnings = info.result.expect("the facts")["warnings"].clone();
        assert_eq!(warnings, json!(["unguarded"]));
    }

    /// A pump is never calibrated, whichever way the request comes
    /// (ADR-0019) - and nothing is put on the bench for it.
    #[test]
    fn a_pump_is_never_calibrated() {
        let (service, _scratch) = service();
        service
            .settings
            .writable()
            .expect("a fresh configuration is writable")
            .amend("test", |config| {
                config
                    .controls
                    .entry("mock/board/control/1".to_owned())
                    .or_default()
                    .role = Some(hwcockpit_config::FanRole::Pump);
            })
            .expect("stored");

        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &calibrate_request(json!({
                "control": "mock/board/control/1",
                "tachometer": "mock/board/fan/1"
            })),
        );

        let error = answer.error.expect("an error");
        assert_eq!(error.code, code::UNSUPPORTED);
        assert_eq!(
            error.data.as_ref().and_then(|data| data.get("reason")),
            Some(&json!("pump"))
        );
        assert!(!service.calibrations.busy());
    }

    /// The pump nobody named is protected too - by not calibrating a
    /// header nobody has said anything about (ADR-0066).
    ///
    /// The role protects the pump somebody named. This protects the one nobody
    /// did, which is the case it is about: a mainboard connector
    /// reports that it can output nought, and that is a fact about the chip and
    /// not about the AIO pump on the other end of the cable. Calibration is the
    /// one path that drives an output down until it stops without anybody
    /// wanting it to - a curve point at 0 % was typed by a person.
    #[test]
    fn a_header_nobody_has_ruled_out_a_pump_for_is_not_calibrated() {
        let (service, _scratch) = service();

        let asked = calibrate_request(json!({
            "control": "mock/board/control/1",
            "tachometer": "mock/board/fan/1"
        }));
        let (refused, _) = dispatch(&service, &mut operator(), &asked);
        let error = refused.error.expect("an error");
        assert_eq!(error.code, code::UNSUPPORTED);
        assert_eq!(
            error.data.as_ref().and_then(|data| data.get("reason")),
            Some(&json!("pump_not_ruled_out")),
            "a reason of its own: the way out is not the one `pump` asks for"
        );
        assert!(!service.calibrations.busy(), "nothing was put on the bench");

        // And once somebody has answered, it runs.
        rule_out_pump(&service, "mock/board/control/1");
        let (taken, _) = dispatch(&service, &mut operator(), &asked);
        assert!(taken.error.is_none(), "{taken:?}");
        assert!(service.calibrations.busy());
    }

    fn proof_request(control: &str) -> Request {
        request(
            "proof.start",
            json!({ "control": control, "tachometer": "mock/board/fan/1" }),
        )
    }

    /// The service of [`service`] with the simulated board's chip among its
    /// facts, of an unproven family, and the output with its board.
    fn proving_service() -> (Service, Scratch) {
        let (mut service, scratch) = service();
        service.facts.chips = vec![ChipInfo {
            model: "Simulated chip".to_owned(),
            prefix: "mock/board".to_owned(),
            writable: true,
            trust: "read-verified".to_owned(),
            writing: Some("unproven".to_owned()),
            consent: None,
        }];
        let mut readings = Readings::new();
        readings.set(
            SensorId::new("mock/board/fan/1").expect("identifier"),
            SensorValue::valid(900.0),
        );
        service.board.set_cycle(
            1_700_000_001_000,
            readings,
            vec![(None, "hardware".to_owned())],
            vec![None],
            true,
            (None, Vec::new()),
        );
        (service, scratch)
    }

    /// A proof run is taken, says where it drives the output - up, since
    /// nothing says where the board has it - and the bench is then busy. The
    /// chip's first, by a session that may manage (ADR-0262).
    #[test]
    fn a_proof_run_is_taken_and_says_where_it_drives() {
        let (service, _scratch) = proving_service();
        let (answer, _) = dispatch(
            &service,
            &mut manager(),
            &proof_request("mock/board/control/1"),
        );
        let started: hwcockpit_ipc::ProofStarted =
            serde_json::from_value(answer.result.expect("a result")).expect("started");
        assert_eq!(started.tachometer, "mock/board/fan/1");
        assert!((started.duty - 100.0).abs() < 0.01);
        assert!(service.calibrations.busy());
    }

    /// Behind an EC window nothing writes before somebody agreed (ADR-0173): a
    /// calibration, an identification and a proof run are refused with
    /// `no_consent`; `controls.consent` agrees, keeps it, and asks for the
    /// outputs to be listed again. The consent and the chip's first proof run
    /// by a session that may manage (ADR-0262).
    #[test]
    fn a_chip_behind_an_ec_window_is_written_once_somebody_agreed() {
        let (mut service, _scratch) = proving_service();
        service.facts.chips[0].consent = Some("awaiting".to_owned());
        let reason = |answer: Response| {
            answer
                .error
                .and_then(|error| error.data)
                .map(|data| data["reason"].clone())
        };

        let (answer, _) = dispatch(
            &service,
            &mut manager(),
            &proof_request("mock/board/control/1"),
        );
        assert_eq!(reason(answer), Some(json!("no_consent")));
        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &identify_request("mock/board/control/1"),
        );
        assert_eq!(reason(answer), Some(json!("no_consent")));

        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("controls.consent", json!({ "chip": "mock/board" })),
        );
        assert_eq!(answer.error.expect("an error").code, code::UNAUTHORIZED);

        let (answer, _) = dispatch(
            &service,
            &mut manager(),
            &request("controls.consent", json!({ "chip": "mock/board" })),
        );
        let given: hwcockpit_ipc::ConsentGiven =
            serde_json::from_value(answer.result.expect("a result")).expect("given");
        assert_eq!(given.chip, "mock/board");
        assert!(service.rescan.take(), "listed again");

        let (answer, _) = dispatch(
            &service,
            &mut manager(),
            &proof_request("mock/board/control/1"),
        );
        assert!(answer.error.is_none(), "{answer:?}");
    }

    /// Whether `answer` is the refusal for want of the right to manage.
    fn wants_manage(answer: &Response) -> bool {
        answer.error.as_ref().is_some_and(|error| {
            error.code == code::UNAUTHORIZED
                && error.data.as_ref().map(|data| data["required"].clone()) == Some(json!("manage"))
        })
    }

    /// ADR-0262: a new consent takes the right to manage - a session that
    /// may only operate is refused, nothing is kept and nothing listed
    /// again -, and a consent given before stays given: asked
    /// again with `operate`, it is answered as given, and nothing is kept
    /// anew or listed again.
    #[test]
    fn a_new_consent_takes_the_right_to_manage_and_one_given_before_stays() {
        let (mut service, _scratch) = proving_service();
        service.facts.chips[0].consent = Some("awaiting".to_owned());
        let board = crate::proven::Board::of(service.facts.board.as_ref());
        let consent = request("controls.consent", json!({ "chip": "mock/board" }));

        let (answer, _) = dispatch(&service, &mut operator(), &consent);
        assert!(wants_manage(&answer), "{answer:?}");
        assert!(!service.facts.proven.consented("mock/board", &board));
        assert!(!service.rescan.take(), "nothing listed again");

        let (answer, _) = dispatch(&service, &mut manager(), &consent);
        assert!(answer.error.is_none(), "{answer:?}");
        assert!(service.facts.proven.consented("mock/board", &board));
        assert!(service.rescan.take(), "listed again");
        let changes = service.facts.proven.changes();

        let (answer, _) = dispatch(&service, &mut operator(), &consent);
        let given: hwcockpit_ipc::ConsentGiven =
            serde_json::from_value(answer.result.expect("answered as given")).expect("given");
        assert_eq!(given.chip, "mock/board");
        assert_eq!(service.facts.proven.changes(), changes, "nothing kept anew");
        assert!(!service.rescan.take(), "nothing listed again");
    }

    /// ADR-0252: a consent to one output the plan holds back for
    /// it takes the right to manage, as every consent to a chip since
    /// ADR-0262 - a session that may only operate is refused, nothing is
    /// kept and nothing listed again; one that may manage keeps it for that
    /// output on this board and has the outputs listed again; asked again
    /// with `operate`, it is answered as given. An output the
    /// plan does not hold back for it, one of another chip, and a chip that
    /// is not there are refused as `not_found`, nothing kept.
    #[test]
    fn a_consent_to_an_output_takes_the_right_to_manage() {
        const PUMP: &str = "mock/board/control/1";
        let (service, _scratch) = proving_service();
        let board = crate::proven::Board::of(service.facts.board.as_ref());
        let consent = |chip: &str, control: &str| {
            request(
                "controls.consent",
                json!({ "chip": chip, "control": control }),
            )
        };
        let not_found = |answer: &Response| {
            answer
                .error
                .as_ref()
                .is_some_and(|error| error.code == code::NOT_FOUND)
        };

        // Not held back for it: nothing to agree to, whoever asks.
        let (answer, _) = dispatch(&service, &mut manager(), &consent("mock/board", PUMP));
        assert!(not_found(&answer), "{answer:?}");
        assert!(!service.facts.proven.output_consented(PUMP, &board));

        service.board.set_uncheckable(vec![PUMP.to_owned()]);
        for (chip, control) in [("mock/board", "mock/other/control/1"), ("mock/other", PUMP)] {
            let (answer, _) = dispatch(&service, &mut manager(), &consent(chip, control));
            assert!(not_found(&answer), "{chip} {control}: {answer:?}");
        }
        assert_eq!(service.facts.proven.changes(), 0, "nothing kept");

        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &consent("mock/board", PUMP),
        );
        assert_eq!(answer.error.expect("an error").code, code::UNAUTHORIZED);
        let (answer, _) = dispatch(&service, &mut operator(), &consent("mock/board", PUMP));
        assert!(wants_manage(&answer), "{answer:?}");
        assert!(!service.facts.proven.output_consented(PUMP, &board));
        assert!(!service.rescan.take(), "nothing listed again");

        let (answer, _) = dispatch(&service, &mut manager(), &consent("mock/board", PUMP));
        let given: hwcockpit_ipc::ConsentGiven =
            serde_json::from_value(answer.result.expect("a result")).expect("given");
        assert_eq!(given.chip, "mock/board");
        assert_eq!(given.control.as_deref(), Some(PUMP));
        assert!(service.facts.proven.output_consented(PUMP, &board));
        assert!(
            !service.facts.proven.consented("mock/board", &board),
            "the output's, not the chip's"
        );
        assert!(service.rescan.take(), "listed again");

        // The plan takes it over; asked again, it is given.
        service.board.set_uncheckable(Vec::new());
        let changes = service.facts.proven.changes();
        let (answer, _) = dispatch(&service, &mut operator(), &consent("mock/board", PUMP));
        let given: hwcockpit_ipc::ConsentGiven =
            serde_json::from_value(answer.result.expect("answered as given")).expect("given");
        assert_eq!(given.control.as_deref(), Some(PUMP));
        assert_eq!(service.facts.proven.changes(), changes, "nothing kept anew");
        assert!(!service.rescan.take(), "nothing listed again");
    }

    /// Decided on 2026-11-20: an output that waits for a consent of its own
    /// (ADR-0252) is neither calibrated nor identified - both refused as
    /// `unsupported` with the reason `uncheckable`, nothing put on the bench
    /// -, while a proof run on it stays allowed, being the way out. Once the
    /// plan no longer holds it back, the identification is taken. It used to
    /// ask the chip's consent alone.
    #[test]
    fn an_output_waiting_for_its_consent_is_neither_calibrated_nor_identified() {
        const OUTPUT: &str = "mock/board/control/1";
        let (service, _scratch) = proving_service();
        rule_out_pump(&service, OUTPUT);
        service.board.set_uncheckable(vec![OUTPUT.to_owned()]);
        let reason = |answer: Response| {
            let error = answer.error.expect("refused");
            assert_eq!(error.code, code::UNSUPPORTED);
            error.data.map(|data| data["reason"].clone())
        };

        let calibration = calibrate_request(json!({
            "control": OUTPUT,
            "tachometer": "mock/board/fan/1"
        }));
        let (answer, _) = dispatch(&service, &mut operator(), &calibration);
        assert_eq!(reason(answer), Some(json!("uncheckable")));
        let (answer, _) = dispatch(&service, &mut operator(), &identify_request(OUTPUT));
        assert_eq!(reason(answer), Some(json!("uncheckable")));
        assert!(!service.calibrations.busy(), "nothing put on the bench");

        service.board.set_uncheckable(Vec::new());
        let (answer, _) = dispatch(&service, &mut operator(), &identify_request(OUTPUT));
        assert!(answer.error.is_none(), "taken once agreed: {answer:?}");

        let (service, _scratch) = proving_service();
        service.board.set_uncheckable(vec![OUTPUT.to_owned()]);
        let (answer, _) = dispatch(&service, &mut manager(), &proof_request(OUTPUT));
        assert!(answer.error.is_none(), "the way out: {answer:?}");
        assert!(service.calibrations.busy());
    }

    /// The status says which outputs wait for a consent of their own
    /// (ADR-0252), as the loop publishes them, and says nothing of the field
    /// while none does.
    #[test]
    fn the_status_says_which_outputs_wait_for_a_consent_of_their_own() {
        let (service, _scratch) = proving_service();
        let status = |service: &Service| {
            let (answer, _) = dispatch(
                service,
                &mut operator(),
                &request("system.status", json!({})),
            );
            answer.result.expect("a status")
        };
        assert_eq!(status(&service).get("uncheckable"), None);
        service
            .board
            .set_uncheckable(vec!["mock/board/control/1".to_owned()]);
        assert_eq!(
            status(&service)["uncheckable"],
            json!(["mock/board/control/1"])
        );
    }

    /// ADR-0262: an import by a session without the right to
    /// manage keeps the consents in force. They are not fields of the
    /// configuration at all but kept beside the proofs in
    /// `state\proven.json` (`Proven::consent`), which nothing an import does
    /// reaches.
    #[test]
    fn an_import_without_manage_keeps_the_consents() {
        let (mut service, _scratch) = proving_service();
        service.facts.chips[0].consent = Some("awaiting".to_owned());
        let board = crate::proven::Board::of(service.facts.board.as_ref());
        let (answer, _) = dispatch(
            &service,
            &mut manager(),
            &request("controls.consent", json!({ "chip": "mock/board" })),
        );
        assert!(answer.error.is_none(), "{answer:?}");
        let changes = service.facts.proven.changes();

        let current = service.settings.current();
        let document = serde_json::to_value(&current).expect("a document");
        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &request(
                "config.import",
                json!({ "base_revision": current.revision, "config": document }),
            ),
        );
        assert!(answer.error.is_none(), "{answer:?}");
        assert!(service.facts.proven.consented("mock/board", &board));
        assert_eq!(service.facts.proven.changes(), changes, "nothing touched");
    }

    /// ADR-0262: the first proof run of a chip of an unproven family on this
    /// board takes the right to manage - refused for a session that may only
    /// operate, nothing put on the bench - and a session that may manage
    /// starts it. A run of a chip proven on this board already, or of a
    /// chip of a family proven already, stays with `operate`.
    #[test]
    fn a_chip_s_first_proof_run_takes_the_right_to_manage() {
        let (service, _scratch) = proving_service();
        let asked = proof_request("mock/board/control/1");
        let (answer, _) = dispatch(&service, &mut operator(), &asked);
        assert!(wants_manage(&answer), "{answer:?}");
        assert!(!service.calibrations.busy(), "nothing on the bench");

        let (answer, _) = dispatch(&service, &mut manager(), &asked);
        assert!(answer.error.is_none(), "{answer:?}");

        // Proven on this board: proved again with `operate`.
        let (service, _scratch) = proving_service();
        let board = crate::proven::Board::of(service.facts.board.as_ref());
        service
            .facts
            .proven
            .add(crate::proven::Entry {
                prefix: "mock/board".to_owned(),
                model: "Simulated chip".to_owned(),
                maker: board.maker,
                product: board.product,
                output: "mock/board/control/1".to_owned(),
                date: "2026-11-16".to_owned(),
            })
            .expect("kept");
        let (answer, _) = dispatch(&service, &mut operator(), &asked);
        assert!(answer.error.is_none(), "{answer:?}");

        // A family proven already: with `operate` as well.
        let (mut service, _scratch) = proving_service();
        service.facts.chips[0].writing = Some("proven".to_owned());
        let (answer, _) = dispatch(&service, &mut operator(), &asked);
        assert!(answer.error.is_none(), "{answer:?}");
    }

    /// ADR-0262: cancelling a proof run stays with `operate`,
    /// whoever started it - a run started by a session that may manage is
    /// stopped by one that may only operate.
    #[test]
    fn a_proof_run_is_cancelled_with_the_right_to_operate() {
        let (service, _scratch) = proving_service();
        let (answer, _) = dispatch(
            &service,
            &mut manager(),
            &proof_request("mock/board/control/1"),
        );
        assert!(answer.error.is_none(), "{answer:?}");
        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &request("proof.cancel", json!({})),
        );
        let cancelled: hwcockpit_ipc::ProofCancelled =
            serde_json::from_value(answer.result.expect("a result")).expect("cancelled");
        assert!(cancelled.cancelled);
    }

    /// A USB device's output (ADR-0182): an identification is
    /// refused with `unproven` until the device's proof run has passed, and
    /// the proof run itself is not - its witness is the device.
    #[test]
    fn a_usb_device_s_output_is_proved_before_anything_else_writes_to_it() {
        let (mut service, _scratch) = proving_service();
        // The made-up board's outputs stand in for a written USB device's.
        service.facts.chips.clear();
        service
            .facts
            .usb
            .set_written(vec![crate::usb::WrittenDevice {
                prefix: "mock/board".to_owned(),
                identity: "1E71:170E:0000000000000001".to_owned(),
                title: "NZXT Kraken X".to_owned(),
                firmware: Some("6.2.0".to_owned()),
                other_firmware: false,
            }]);
        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &identify_request("mock/board/control/1"),
        );
        let reason = answer
            .error
            .and_then(|error| error.data)
            .map(|data| data["reason"].clone());
        assert_eq!(reason, Some(json!("unproven")));

        // The device's first run takes the right to manage (ADR-0262).
        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &proof_request("mock/board/control/1"),
        );
        assert!(wants_manage(&answer), "{answer:?}");
        let (answer, _) = dispatch(
            &service,
            &mut manager(),
            &proof_request("mock/board/control/1"),
        );
        assert!(answer.error.is_none(), "{answer:?}");

        service
            .facts
            .proven
            .add_device(crate::proven::DeviceProof {
                identity: "1E71:170E:0000000000000001".to_owned(),
                model: "NZXT Kraken X".to_owned(),
                output: "mock/board/control/1".to_owned(),
                date: "2026-10-20".to_owned(),
            })
            .expect("kept");
        assert!(
            !service
                .facts
                .usb
                .unproven("mock/board/control/1", &service.facts.proven)
        );
        // Proven here, it is proved again with `operate`: no
        // longer refused for the right, only for the run still on the bench.
        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &proof_request("mock/board/control/1"),
        );
        assert_eq!(answer.error.expect("refused").code, code::BUSY);
    }

    /// An NVIDIA cooler of the newer interface (ADR-0188): `writable: false`
    /// until a proof has passed on its card's model (ADR-0177), so an
    /// identification is refused with `not_writable` - and the proof run is
    /// taken, measured by the cooler's own fan, driven to 80 % from the 43 %
    /// its card holds it at; the layout marks it until the proof passes.
    #[test]
    fn an_nvidia_cooler_waits_for_its_model_s_proof_and_the_proof_run_is_taken() {
        let (mut service, _scratch) = service();
        let control = "gpu/nvidia/0/cooler/0";
        service.board.set_layout(Inventory {
            sensors: vec![sensor("gpu/nvidia/0/fan/0", SensorKind::Speed)],
            controls: vec![ControlDescriptor {
                id: ControlId::new(control).expect("identifier"),
                name: "GPU Fan 1".to_owned(),
                min_duty: Duty::new(41.0),
                supports_zero: false,
                stopping_needs_release: true,
                automatic_of_its_own: true,
                no_firmware_automatic: false,
                calibrate_first: false,
                consent_first: false,
                prove_first: false,
                consented: false,
                writable: false,
                tachometer: Some(SensorId::new("gpu/nvidia/0/fan/0").expect("identifier")),
            }],
        });
        let mut readings = Readings::new();
        readings.set(
            SensorId::new("gpu/nvidia/0/fan/0").expect("identifier"),
            SensorValue::valid(1990.0),
        );
        service.board.set_cycle(
            1_700_000_001_000,
            readings,
            vec![(None, "hardware".to_owned())],
            vec![None],
            true,
            (None, Vec::new()),
        );
        let identity = "nvidia:1F8210DE:3FCA1458";
        service.facts.cards = crate::nvidia::Models::of_these(vec![crate::nvidia::Provable {
            control: control.to_owned(),
            prefix: "gpu/nvidia/0".to_owned(),
            name: "NVIDIA GeForce GTX 1650".to_owned(),
            identity: identity.to_owned(),
            lowest: 41,
            highest: 100,
            level: Some(43),
        }]);

        let (answer, _) = dispatch(&service, &mut operator(), &identify_request(control));
        let reason = answer
            .error
            .and_then(|error| error.data)
            .map(|data| data["reason"].clone());
        assert_eq!(reason, Some(json!("not_writable")));

        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("sensors.list", json!({})),
        );
        let layout = answer.result.expect("a layout");
        assert_eq!(layout["controls"][0]["writing"], "unproven", "marked");

        // The model's first run takes the right to manage (ADR-0262).
        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &request("proof.start", json!({ "control": control })),
        );
        assert!(wants_manage(&answer), "{answer:?}");
        let (answer, _) = dispatch(
            &service,
            &mut manager(),
            &request("proof.start", json!({ "control": control })),
        );
        let started: hwcockpit_ipc::ProofStarted =
            serde_json::from_value(answer.result.expect("a result")).expect("started");
        assert_eq!(started.tachometer, "gpu/nvidia/0/fan/0");
        assert!((started.duty - 80.0).abs() < 0.01, "{started:?}");
        assert!(service.calibrations.busy());

        service
            .facts
            .proven
            .add_device(crate::proven::DeviceProof {
                identity: identity.to_owned(),
                model: "NVIDIA GeForce GTX 1650".to_owned(),
                output: control.to_owned(),
                date: "2026-10-21".to_owned(),
            })
            .expect("kept");
        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("sensors.list", json!({})),
        );
        let layout = answer.result.expect("a layout");
        assert!(layout["controls"][0].get("writing").is_none(), "{layout}");
    }

    /// A card's cooler, its model proven and so writable, is still neither
    /// identified nor calibrated: the card regulates it itself and cannot
    /// stop it (`a_card_s` in `ipc/handlers/calibration.rs`).
    #[test]
    fn a_proven_card_s_cooler_is_neither_identified_nor_calibrated() {
        let (mut service, _scratch) = service();
        let control = "gpu/nvidia/0/cooler/0";
        service.board.set_layout(Inventory {
            sensors: vec![sensor("gpu/nvidia/0/fan/0", SensorKind::Speed)],
            controls: vec![ControlDescriptor {
                id: ControlId::new(control).expect("identifier"),
                name: "GPU Fan 1".to_owned(),
                min_duty: Duty::new(41.0),
                supports_zero: false,
                stopping_needs_release: true,
                automatic_of_its_own: true,
                no_firmware_automatic: false,
                calibrate_first: false,
                consent_first: false,
                prove_first: false,
                consented: false,
                writable: true,
                tachometer: Some(SensorId::new("gpu/nvidia/0/fan/0").expect("identifier")),
            }],
        });
        service.facts.cards = crate::nvidia::Models::of_these(vec![crate::nvidia::Provable {
            control: control.to_owned(),
            prefix: "gpu/nvidia/0".to_owned(),
            name: "NVIDIA GeForce GTX 1650".to_owned(),
            identity: "nvidia:1F8210DE:3FCA1458".to_owned(),
            lowest: 41,
            highest: 100,
            level: Some(43),
        }]);
        let reason_of = |answer: Response| {
            answer
                .error
                .and_then(|error| error.data)
                .map(|data| data["reason"].clone())
        };

        let (answer, _) = dispatch(&service, &mut operator(), &identify_request(control));
        assert_eq!(reason_of(answer), Some(json!("card")));

        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &request(
                "calibration.start",
                json!({ "control": control, "tachometer": "gpu/nvidia/0/fan/0" }),
            ),
        );
        assert_eq!(reason_of(answer), Some(json!("card")));
    }

    /// An output the profile drives is not proved: the run watches the
    /// board take it back, and the curve would take it first.
    #[test]
    fn an_output_the_profile_drives_is_not_proved() {
        let (mut service, _scratch) = proving_service();
        service.board = board();
        let (answer, _) = dispatch(
            &service,
            &mut manager(),
            &proof_request("mock/board/control/1"),
        );
        let error = answer.error.expect("an error");
        assert_eq!(error.code, code::UNSUPPORTED);
        assert_eq!(error.data.expect("data")["reason"], "driven");
        assert!(!service.calibrations.busy());
    }

    /// No chip, nothing to prove; and reading alone is not enough.
    #[test]
    fn a_proof_run_needs_a_chip_and_the_right_to_operate() {
        let (service, _scratch) = service();
        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &proof_request("mock/board/control/1"),
        );
        let error = answer.error.expect("an error");
        assert_eq!(error.code, code::UNSUPPORTED);
        assert_eq!(error.data.expect("data")["reason"], "no_chip");

        let (proving, _scratch) = proving_service();
        let (answer, _) = dispatch(
            &proving,
            &mut session(vec![Right::Read]),
            &proof_request("mock/board/control/1"),
        );
        assert_eq!(answer.error.expect("an error").code, code::UNAUTHORIZED);
        assert!(!proving.calibrations.busy());
    }

    /// With everything handed to the firmware on request, no measurement is
    /// started - refused with `released` at once, not after watching the fan
    /// (the test machine's proof run of 2026-10-19). And no longer, once
    /// regulation resumes.
    #[test]
    fn nothing_is_measured_while_everything_is_with_the_bios() {
        let (service, _scratch) = service();
        rule_out_pump(&service, "mock/board/control/1");
        service.released.set(true);
        for request in [
            identify_request("mock/board/control/1"),
            request(
                "calibration.start",
                json!({ "control": "mock/board/control/1" }),
            ),
        ] {
            let (answer, _) = dispatch(&service, &mut operator(), &request);
            let error = answer.error.expect("refused");
            assert_eq!(error.code, code::UNSUPPORTED, "{}", request.method);
            assert_eq!(
                error.data.expect("data")["reason"],
                "released",
                "{}",
                request.method
            );
        }
        let (proving, _scratch) = proving_service();
        proving.released.set(true);
        let (answer, _) = dispatch(
            &proving,
            &mut manager(),
            &proof_request("mock/board/control/1"),
        );
        assert_eq!(
            answer.error.expect("refused").data.expect("data")["reason"],
            "released"
        );
        assert!(!service.calibrations.busy() && !proving.calibrations.busy());

        service.released.set(false);
        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &identify_request("mock/board/control/1"),
        );
        assert!(answer.error.is_none(), "{answer:?}");
    }

    fn identify_request(control: &str) -> Request {
        request("identify.start", json!({ "control": control }))
    }

    /// An identification is taken, says what it will do and watch, and the
    /// bench is then busy for a calibration as well.
    #[test]
    fn an_identification_is_taken_and_says_what_it_will_do() {
        let (service, _scratch) = service();
        // Identifying asks nothing about pumps - ADR-0019 leaves it allowed,
        // and it never drives an output to a standstill. The header is ruled
        // out here only for the calibration at the end, which is the one that
        // has to get far enough to be told the bench is busy (ADR-0066).
        rule_out_pump(&service, "mock/board/control/1");
        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &identify_request("mock/board/control/1"),
        );

        let started: IdentifyStarted =
            serde_json::from_value(answer.result.expect("a result")).expect("started");
        assert_eq!(started.control, "mock/board/control/1");
        assert!((started.high - 100.0).abs() < 0.01);
        assert!((started.low - 60.0).abs() < 0.01);
        assert_eq!(started.watching, vec!["mock/board/fan/1".to_owned()]);

        let (busy, _) = dispatch(
            &service,
            &mut operator(),
            &calibrate_request(json!({
                "control": "mock/board/control/1",
                "tachometer": "mock/board/fan/1"
            })),
        );
        assert_eq!(busy.error.expect("an error").code, code::BUSY);
    }

    /// Driving a fan to see which sensor follows takes the right to operate,
    /// like a calibration (ADR-0006).
    #[test]
    fn a_client_that_may_only_read_cannot_identify() {
        let service = only_service();
        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &identify_request("mock/board/control/1"),
        );
        assert_eq!(answer.error.expect("an error").code, code::UNAUTHORIZED);
        assert!(!service.calibrations.busy());
    }

    #[test]
    fn an_identification_needs_a_control_that_exists() {
        let service = only_service();
        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &identify_request("mock/board/control/9"),
        );
        assert_eq!(answer.error.expect("an error").code, code::NOT_FOUND);
    }

    /// The low duty keeps its distance from what the fan needs to turn.
    #[test]
    fn the_low_duty_stays_above_a_calibrated_start() {
        let (service, _scratch) = service();
        service
            .settings
            .writable()
            .expect("a fresh configuration is writable")
            .amend("test", |config| {
                let entry = config
                    .controls
                    .entry("mock/board/control/1".to_owned())
                    .or_default();
                entry.calibration = Some(hwcockpit_config::Calibration {
                    start: 55.0,
                    stop: 40.0,
                    rpm_min: 500,
                    rpm_max: 1800,
                    table: vec![(40.0, 500), (100.0, 1800)],
                });
            })
            .expect("stored");

        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &identify_request("mock/board/control/1"),
        );
        let started: IdentifyStarted =
            serde_json::from_value(answer.result.expect("a result")).expect("started");
        assert!((started.low - 65.0).abs() < 0.01, "{started:?}");
    }

    /// Each cancel stops its own kind.
    #[test]
    fn identify_cancel_stops_an_identification_and_not_a_calibration() {
        let service = only_service();
        dispatch(
            &service,
            &mut operator(),
            &calibrate_request(json!({
                "control": "mock/board/control/1",
                "tachometer": "mock/board/fan/1"
            })),
        );
        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &request("identify.cancel", json!({})),
        );
        let cancelled: IdentifyCancelled =
            serde_json::from_value(answer.result.expect("a result")).expect("an answer");
        assert!(!cancelled.cancelled);
    }

    /// Both identify methods are writes, and the audit says so.
    #[test]
    fn identifying_is_audited() {
        let service = only_service();
        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &identify_request("mock/board/control/1"),
        );
        assert_eq!(
            audit_entry(
                &Call::of(&identify_request("mock/board/control/1")),
                &answer
            ),
            Some(("identify.start", "ok"))
        );
    }

    fn calibrate_request(params: Value) -> Request {
        request("calibration.start", params)
    }

    /// A calibration writes to a fan forty times in a row. Watching is not
    /// enough to ask for that (ADR-0006).
    #[test]
    fn a_client_that_may_only_read_cannot_calibrate() {
        let service = only_service();
        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &calibrate_request(json!({
                "control": "mock/board/control/1",
                "tachometer": "mock/board/fan/1"
            })),
        );

        let error = answer.error.expect("an error");
        assert_eq!(error.code, code::UNAUTHORIZED);
        assert!(!service.calibrations.busy(), "nothing was asked for");
    }

    #[test]
    fn a_calibration_is_taken_and_says_what_it_will_measure() {
        let (service, _scratch) = service();
        rule_out_pump(&service, "mock/board/control/1");
        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &calibrate_request(json!({
                "control": "mock/board/control/1",
                "tachometer": "mock/board/fan/1"
            })),
        );

        assert!(answer.error.is_none(), "{answer:?}");
        let started: CalibrationStarted =
            serde_json::from_value(answer.result.expect("a result")).expect("an answer");
        assert_eq!(started.control, "mock/board/control/1");
        assert_eq!(started.tachometer, "mock/board/fan/1");
        assert!(service.calibrations.busy());
    }

    /// One fan ramping at a time, and the second asker is told which one.
    #[test]
    fn a_second_calibration_is_busy_and_names_the_first() {
        let (service, _scratch) = service();
        rule_out_pump(&service, "mock/board/control/1");
        let asked = calibrate_request(json!({
            "control": "mock/board/control/1",
            "tachometer": "mock/board/fan/1"
        }));
        let (first, _) = dispatch(&service, &mut operator(), &asked);
        assert!(first.error.is_none(), "{first:?}");

        let (second, _) = dispatch(&service, &mut operator(), &asked);
        let error = second.error.expect("an error");
        assert_eq!(error.code, code::BUSY);
        assert_eq!(
            error.data.expect("data")["calibrating"],
            "mock/board/control/1"
        );
    }

    /// Without a sensor named, the one the control is paired with (F-003).
    #[test]
    fn the_paired_sensor_is_used_when_none_is_named() {
        let (service, _scratch) = service();
        service
            .settings
            .writable()
            .expect("a fresh configuration is writable")
            .amend("test", |config| {
                config
                    .controls
                    .entry("mock/board/control/1".to_owned())
                    .or_default()
                    .paired_sensor = Some("mock/board/fan/1".to_owned());
            })
            .expect("the pairing should be storable");
        rule_out_pump(&service, "mock/board/control/1");

        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &calibrate_request(json!({ "control": "mock/board/control/1" })),
        );

        assert!(answer.error.is_none(), "{answer:?}");
        let started: CalibrationStarted =
            serde_json::from_value(answer.result.expect("a result")).expect("an answer");
        assert_eq!(started.tachometer, "mock/board/fan/1");
    }

    /// Neither named nor paired: refused rather than guessed. A fan measured
    /// by another fan's tachometer would be calibrated against the wrong
    /// speed, and nothing afterwards would say so.
    #[test]
    fn without_a_tachometer_there_is_nothing_to_measure_by() {
        let (service, _scratch) = service();
        rule_out_pump(&service, "mock/board/control/1");
        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &calibrate_request(json!({ "control": "mock/board/control/1" })),
        );

        let error = answer.error.expect("an error");
        assert_eq!(error.code, code::INVALID_PARAMS);
        assert_eq!(error.data.expect("data")["missing"], "tachometer");
        assert!(!service.calibrations.busy());
    }

    #[test]
    fn a_calibration_needs_a_control_and_a_speed_sensor_that_exist() {
        let (service, _scratch) = service();
        // So that what is refused here is the naming and not the header
        // (ADR-0066) - a control nobody has said anything about never gets far
        // enough to have its sensor looked at.
        rule_out_pump(&service, "mock/board/control/1");
        for (params, wrong) in [
            (
                json!({ "control": "mock/board/control/9", "tachometer": "mock/board/fan/1" }),
                "control",
            ),
            (
                json!({ "control": "mock/board/control/1", "tachometer": "mock/board/fan/9" }),
                "tachometer",
            ),
            // A temperature is not a speed, however much it changes with one.
            (
                json!({ "control": "mock/board/control/1", "tachometer": "mock/board/temp/1" }),
                "tachometer",
            ),
        ] {
            let (answer, _) = dispatch(&service, &mut operator(), &calibrate_request(params));
            let error = answer.error.expect("an error");
            assert_eq!(error.code, code::NOT_FOUND);
            assert!(error.data.expect("data").get(wrong).is_some(), "{wrong}");
        }
        assert!(!service.calibrations.busy());
    }

    /// Unknown chips are only ever read (AGENTS.md, rule 2).
    #[test]
    fn a_control_this_build_may_not_write_is_not_calibrated() {
        let service = only_service();
        service.board.set_layout(Inventory {
            sensors: vec![sensor("lpc/unknown/fan/1", SensorKind::Speed)],
            controls: vec![ControlDescriptor {
                id: ControlId::new("lpc/unknown/control/1").expect("identifier"),
                name: "Fan".to_owned(),
                min_duty: Duty::new(20.0),
                supports_zero: false,
                stopping_needs_release: false,
                automatic_of_its_own: false,
                no_firmware_automatic: false,
                calibrate_first: false,
                consent_first: false,
                prove_first: false,
                consented: false,
                writable: false,
                tachometer: None,
            }],
        });

        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &calibrate_request(json!({
                "control": "lpc/unknown/control/1",
                "tachometer": "lpc/unknown/fan/1"
            })),
        );

        let error = answer.error.expect("an error");
        assert_eq!(error.code, code::UNSUPPORTED);
        assert!(!service.calibrations.busy());
    }

    /// Any window with the right to operate may stop a fan that is ramping,
    /// not only the one that started it.
    #[test]
    fn another_session_may_cancel_a_calibration() {
        let (service, _scratch) = service();
        rule_out_pump(&service, "mock/board/control/1");
        let (started, _) = dispatch(
            &service,
            &mut operator(),
            &calibrate_request(json!({
                "control": "mock/board/control/1",
                "tachometer": "mock/board/fan/1"
            })),
        );
        assert!(started.error.is_none(), "{started:?}");

        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &request("calibration.cancel", json!({})),
        );
        let cancelled: CalibrationCancelled =
            serde_json::from_value(answer.result.expect("a result")).expect("an answer");
        assert!(cancelled.cancelled);
    }

    #[test]
    fn cancelling_when_nothing_runs_says_so() {
        let (answer, _) = dispatch(
            &only_service(),
            &mut operator(),
            &request("calibration.cancel", json!({})),
        );
        let cancelled: CalibrationCancelled =
            serde_json::from_value(answer.result.expect("a result")).expect("an answer");
        assert!(!cancelled.cancelled);
    }

    /// Any request keeps a lease alive, not only `session.ping`: a window
    /// busy asking for things is plainly still there.
    #[test]
    fn whatever_a_session_asks_renews_its_lease() {
        let (service, _scratch) = service();
        rule_out_pump(&service, "mock/board/control/1");
        let mut owner = operator();
        dispatch(
            &service,
            &mut owner,
            &calibrate_request(json!({
                "control": "mock/board/control/1",
                "tachometer": "mock/board/fan/1"
            })),
        );
        let start = Instant::now();
        assert!(matches!(
            service.calibrations.next(start),
            calibrating::Next::Start(_)
        ));

        // Nine seconds from now the lease would have a second left. A
        // request now moves it to ten seconds from now.
        std::thread::sleep(Duration::from_millis(20));
        dispatch(&service, &mut owner, &request("system.status", json!({})));
        let almost = start + calibrating::LEASE + Duration::from_millis(10);
        assert_eq!(
            service.calibrations.next(almost),
            calibrating::Next::Continue
        );
    }

    /// A configuration with two profiles, the first one in force.
    fn with_two_profiles(service: &Service) {
        let mut config = service.settings.current();
        config.profiles.push(hwcockpit_config::Profile {
            id: "leise".to_owned(),
            name: "Leise".to_owned(),
            assignments: std::collections::BTreeMap::new(),
        });
        service
            .settings
            .writable()
            .expect("a fresh configuration is writable")
            .put(0, config, "test", true)
            .expect("two profiles should be storable");
    }

    #[test]
    fn a_profile_is_activated_and_the_status_says_so() {
        let (service, _scratch) = service();
        with_two_profiles(&service);
        let mut window = operator();

        let (answer, _) = dispatch(
            &service,
            &mut window,
            &request("profiles.activate", json!({ "profile": "leise" })),
        );

        let activated: ProfileActivated =
            serde_json::from_value(answer.result.expect("a result")).expect("an answer");
        assert_eq!(activated.profile, "leise");
        assert_eq!(activated.revision, 2);
        assert_eq!(service.settings.active_profile().as_deref(), Some("leise"));

        let (status, _) = dispatch(&service, &mut window, &request("system.status", json!({})));
        assert_eq!(status.result.expect("a status")["active_profile"], "leise");

        // Told like everybody else: its answer holds a revision, not the
        // configuration, and every view of the profile learns of it this way.
        assert_eq!(window.known_revision, 0);
    }

    /// Switching to the profile already in force writes nothing - no new
    /// revision, no backup, no notification about nothing.
    #[test]
    fn activating_the_profile_in_force_changes_nothing() {
        let (service, _scratch) = service();
        with_two_profiles(&service);

        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &request("profiles.activate", json!({ "profile": "standard" })),
        );

        let activated: ProfileActivated =
            serde_json::from_value(answer.result.expect("a result")).expect("an answer");
        assert_eq!(activated.revision, 1);
        assert_eq!(service.settings.revision(), 1);
    }

    /// A curve of the profile in force, for the configurations below.
    fn with_a_curve(service: &Service) {
        let mut config = service.settings.current();
        config.curves.push(hwcockpit_config::CurveDef::Flat {
            id: "still".to_owned(),
            name: "Still".to_owned(),
            profile: "standard".to_owned(),
            percent: 30.0,
            output: hwcockpit_config::Output::Percent,
        });
        service
            .settings
            .writable()
            .expect("a fresh configuration is writable")
            .put(service.settings.revision(), config, "test", true)
            .expect("a curve should be storable");
    }

    /// The configuration in force with `control` following `curve` in
    /// `profile`, as a `config.put` on top of it.
    fn assigning(service: &Service, profile: &str, control: &str, curve: &str) -> Request {
        let mut config = service.settings.current();
        if let Some(kept) = config.profiles.iter_mut().find(|kept| kept.id == profile) {
            kept.assignments.insert(
                control.to_owned(),
                hwcockpit_config::Mode::Curve {
                    curve: curve.to_owned(),
                },
            );
        }
        request(
            "config.put",
            json!({ "base_revision": service.settings.revision(), "config": config }),
        )
    }

    /// `controls.assign` is gone (decided on 2026-10-24): since ADR-0193 an
    /// output is given its curve in the configuration, and no program of
    /// HardwareCockpit sent it any more. A client that still does is answered as
    /// for any method this service does not have - with its name, without
    /// closing the connection, without a word in the audit and without a
    /// change to the configuration.
    #[test]
    fn the_method_that_assigned_an_output_is_one_this_service_does_not_have() {
        let (service, _scratch) = service();
        with_two_profiles(&service);
        with_a_curve(&service);
        let before = service.settings.revision();
        let asked = request(
            "controls.assign",
            json!({
                "control": "mock/board/control/1",
                "mode": { "mode": "curve", "curve": "still" }
            }),
        );

        let (answer, after) = dispatch(&service, &mut operator(), &asked);

        assert_eq!(after, After::Continue, "one missing method is not fatal");
        assert!(
            audit_entry(&Call::of(&asked), &answer).is_none(),
            "nothing was changed"
        );
        let error = answer.error.expect("an error");
        assert_eq!(error.code, code::METHOD_NOT_FOUND, "{error:?}");
        assert_eq!(error.data.expect("data")["method"], "controls.assign");
        assert_eq!(service.settings.revision(), before, "nothing was stored");
        assert!(
            service
                .settings
                .current()
                .profiles
                .iter()
                .all(|kept| kept.assignments.is_empty()),
            "and nothing was assigned"
        );
    }

    /// An output is given its curve through the configuration, in the profile
    /// in force or in one that is not running - which is prepared without
    /// switching the computer over (ADR-0037; ADR-0193).
    #[test]
    fn an_output_is_given_its_curve_in_any_profile_through_the_configuration() {
        let (service, _scratch) = service();
        with_two_profiles(&service);
        with_a_curve(&service);
        let mut config = service.settings.current();
        config.curves.push(hwcockpit_config::CurveDef::Flat {
            id: "ruhig".to_owned(),
            name: "Ruhig".to_owned(),
            profile: "leise".to_owned(),
            percent: 20.0,
            output: hwcockpit_config::Output::Percent,
        });
        for (profile, curve) in [("standard", "still"), ("leise", "ruhig")] {
            if let Some(kept) = config.profiles.iter_mut().find(|kept| kept.id == profile) {
                kept.assignments.insert(
                    "mock/board/control/1".to_owned(),
                    hwcockpit_config::Mode::Curve {
                        curve: curve.to_owned(),
                    },
                );
            }
        }

        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &request(
                "config.put",
                json!({ "base_revision": service.settings.revision(), "config": config }),
            ),
        );

        assert!(answer.error.is_none(), "{answer:?}");
        let stored = service.settings.current();
        assert_eq!(
            stored.active_profile.as_deref(),
            Some("standard"),
            "and the running profile is untouched"
        );
        for (profile, curve) in [("standard", "still"), ("leise", "ruhig")] {
            let kept = stored
                .profiles
                .iter()
                .find(|kept| kept.id == profile)
                .expect("the profile");
            assert_eq!(
                kept.assignments.get("mock/board/control/1"),
                Some(&hwcockpit_config::Mode::Curve {
                    curve: curve.to_owned()
                }),
                "{profile}"
            );
        }
    }

    /// A curve that does not exist is not assigned: the check refuses the
    /// whole document and names the reference (ADR-0193).
    #[test]
    fn a_curve_that_does_not_exist_cannot_be_assigned() {
        let (service, _scratch) = service();
        with_two_profiles(&service);
        let before = service.settings.revision();

        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &assigning(
                &service,
                "standard",
                "mock/board/control/1",
                "gibt-es-nicht",
            ),
        );

        let error = answer.error.expect("an error");
        assert_eq!(error.message.as_str(), "validation_failed");
        let issues = &error.data.expect("data")["issues"];
        assert_eq!(issues[0]["code"], "unknown_reference", "{issues}");
        assert_eq!(service.settings.revision(), before, "nothing was stored");
    }

    /// A profile's outputs follow its own curves only (ADR-0193): a curve of
    /// the profile in force is refused for another, and the finding names
    /// the profile the curve belongs to - by its name, "Standard", not its
    /// identifier (decided on 2026-11-21).
    #[test]
    fn a_curve_of_another_profile_cannot_be_assigned() {
        let (service, _scratch) = service();
        with_two_profiles(&service);
        with_a_curve(&service);
        let before = service.settings.revision();

        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &assigning(&service, "leise", "mock/board/control/1", "still"),
        );

        let error = answer.error.expect("an error");
        assert_eq!(error.message.as_str(), "validation_failed");
        let issues = &error.data.expect("data")["issues"];
        assert_eq!(issues[0]["code"], "other_profile", "{issues}");
        assert_eq!(issues[0]["params"]["profile"], "Standard", "{issues}");
        assert_eq!(service.settings.revision(), before, "nothing was stored");
    }

    /// "Everything to the firmware", and the way back (ADR-0037).
    ///
    /// The protocol only sets the wish; the loop carries it out at the top
    /// of its next pass, because the hardware is not touched here. So what
    /// this can show is the wish and the right it takes - that the fans
    /// actually go back is `machine.rs`.
    #[test]
    fn everything_can_be_handed_to_the_firmware_and_taken_back() {
        let (service, _scratch) = service();
        let mut window = operator();
        assert!(!service.released.wanted(), "nothing is released at a start");

        let (answer, _) = dispatch(
            &service,
            &mut window,
            &request("controls.release_all", json!({})),
        );
        assert_eq!(answer.result.expect("a result")["released"], true);
        assert!(service.released.wanted());

        // Twice is once: the loop reads a state, not a queue of wishes.
        dispatch(
            &service,
            &mut window,
            &request("controls.release_all", json!({})),
        );
        assert!(service.released.wanted());

        let (back, _) = dispatch(
            &service,
            &mut window,
            &request("controls.resume", json!({})),
        );
        assert_eq!(back.result.expect("a result")["released"], false);
        assert!(!service.released.wanted());
    }

    /// ADR-0223: every output at full without a saved state takes the
    /// right to manage, is refused in a run that can save the
    /// original state, and in one that cannot is left for the loop.
    #[test]
    fn full_speed_without_a_saved_state_takes_the_right_to_manage_and_an_unreadable_file() {
        let (mut service, _scratch) = service();
        let full = || request("controls.full", json!({}));

        let (refused, _) = dispatch(&service, &mut operator(), &full());
        assert_eq!(
            refused.error.expect("an error").message.as_str(),
            "unauthorized"
        );
        let manager = || session(vec![Right::Read, Right::Operate, Right::Manage]);
        let (readable, _) = dispatch(&service, &mut manager(), &full());
        let refusal = readable.error.expect("an error");
        assert_eq!(refusal.message.as_str(), "unsupported");
        assert_eq!(refusal.data.expect("a reason")["reason"], "not_unreadable");
        assert!(!service.board.take_all_full(), "nothing left for the loop");

        service.facts.readable = false;
        let (asked, _) = dispatch(&service, &mut manager(), &full());
        assert_eq!(asked.result.expect("a result")["asked"], true);
        assert!(service.board.take_all_full(), "left for the loop");
    }

    /// An output given up on after its writes kept failing is taken back the
    /// way one another program wrote to is (ADR-0223).
    #[test]
    fn an_output_given_up_on_is_taken_back_by_reclaim() {
        let (service, _scratch) = service();
        let control = "mock/board/control/1";
        service
            .board
            .set_undriveable(vec![control.to_owned()], false);
        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &request("controls.reclaim", json!({ "controls": [control] })),
        );
        assert_eq!(
            answer.result.expect("a result")["reclaimed"],
            json!([control])
        );
        assert_eq!(
            service.reclaim.take(),
            [ControlId::new(control).expect("id")]
        );
    }

    #[test]
    fn handing_everything_back_takes_the_right_to_operate() {
        let (service, _scratch) = service();

        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("controls.release_all", json!({})),
        );

        assert_eq!(
            answer.error.expect("an error").message.as_str(),
            "unauthorized"
        );
        assert!(!service.released.wanted(), "and nothing was decided");
    }

    #[test]
    fn a_profile_that_does_not_exist_is_not_found() {
        let (service, _scratch) = service();
        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &request("profiles.activate", json!({ "profile": "laut" })),
        );

        let error = answer.error.expect("an error");
        assert_eq!(error.code, code::NOT_FOUND);
        assert_eq!(error.data.expect("data")["profile"], "laut");
        assert_eq!(service.settings.revision(), 0, "nothing was stored");
    }

    /// Who changed what, and who tried to (`security-model.md`, 3.3).
    ///
    /// The decision is tested rather than the line in the log: `tracing`
    /// caches per statement whether anybody listens, and a test that listens
    /// on one thread while others reach the same statement unheard cannot
    /// rely on hearing it (`with_default` and tests in parallel).
    #[test]
    fn every_write_request_is_audited_with_what_and_how_it_ended() {
        let (service, _scratch) = service();
        with_two_profiles(&service);

        let switch = request("profiles.activate", json!({ "profile": "leise" }));
        let (answer, _) = dispatch(&service, &mut operator(), &switch);
        assert_eq!(
            audit_entry(&Call::of(&switch), &answer),
            Some(("profiles.activate", "ok"))
        );

        let refused = request("profiles.activate", json!({ "profile": "standard" }));
        let (answer, _) = dispatch(&service, &mut session(vec![Right::Read]), &refused);
        assert_eq!(
            audit_entry(&Call::of(&refused), &answer),
            Some(("profiles.activate", "unauthorized")),
            "a refusal is audited too"
        );

        let read = request("config.get", json!({}));
        let (answer, _) = dispatch(&service, &mut operator(), &read);
        assert_eq!(
            audit_entry(&Call::of(&read), &answer),
            None,
            "reading is not audited"
        );

        for method in ["config.put", "calibration.start", "calibration.cancel"] {
            let asked = request(method, json!({}));
            let (answer, _) = dispatch(&service, &mut operator(), &asked);
            assert!(
                audit_entry(&Call::of(&asked), &answer).is_some(),
                "{method}"
            );
        }
    }

    /// ADR-0210: `system.info` says the plan and the mode Windows runs under,
    /// and where they changed.
    #[test]
    fn the_power_plan_and_its_changes_are_in_the_description() {
        use hwcockpit_platform::power_plan::{Mode, Plan};

        let service = only_service();
        let balanced = Plan {
            id: "381B4222-F694-41F0-9685-FF5BB260DF2E".to_owned(),
            name: Some("Ausbalanciert".to_owned()),
        };
        let now = now_ms();
        service
            .facts
            .power_plan
            .heard(Some(balanced), Some(Mode::Balanced), now);
        service
            .facts
            .power_plan
            .heard(None, Some(Mode::MaxPerformance), now);

        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("system.info", json!({})),
        );
        let info: SystemInfo =
            serde_json::from_value(answer.result.expect("a result")).expect("the description");
        let plan = info.power_plan.expect("the power plan");
        assert_eq!(plan.plan.as_deref(), Some("Ausbalanciert"));
        assert_eq!(plan.mode.as_deref(), Some("max_performance"));
        assert_eq!(plan.changes.len(), 1);
    }

    /// ADR-0204: every method of the protocol's catalogue is one the service
    /// answers, asks for the right its type names, and is audited exactly
    /// where its type says it writes. A session with no right at all is
    /// refused each one with the right it lacks; the greeting needs none.
    #[test]
    fn every_method_asks_for_the_right_its_type_names() {
        let (service, _scratch) = service();
        for &(method, right, writes) in hwcockpit_ipc::methods::ALL {
            assert_eq!(WRITING.contains(&method), writes, "{method}");
            let Some(right) = right else {
                assert_eq!(method, "session.hello");
                continue;
            };
            let asked = request(method, json!({}));
            let (answer, _) = dispatch(&service, &mut session(Vec::new()), &asked);
            // And the handler on its own, past the table's check in
            // `turned_away`: it asks for the same right first, and
            // answers the same - so the table refusing a request before its
            // parameters are read gives the answer the handler gave.
            let (handled, _) = route(
                &service,
                &mut session(Vec::new()),
                &Call::of(&asked),
                asked.id.clone(),
            );
            assert_eq!(handled, answer, "{method}");
            let error = answer
                .error
                .unwrap_or_else(|| panic!("{method} answered a session without rights"));
            assert_eq!(error.message, "unauthorized", "{method}: {error:?}");
            assert_eq!(
                error.data.as_ref().and_then(|data| data.get("required")),
                Some(&serde_json::to_value(right).expect("right")),
                "{method}: {error:?}"
            );
        }
        // And no writing method is missing from the catalogue.
        for method in WRITING {
            assert!(
                hwcockpit_ipc::methods::ALL
                    .iter()
                    .any(|(name, _, _)| *name == method),
                "{method}"
            );
        }
    }

    /// The answers a method gives without parameters read as its type says.
    #[test]
    fn the_answers_read_as_their_methods_type() {
        use hwcockpit_ipc::methods as m;
        use hwcockpit_ipc::methods::Method;

        fn reads<M: Method>(service: &Service) {
            let (answer, _) = dispatch(
                service,
                &mut session(vec![Right::Read, Right::Operate, Right::Manage]),
                &request(M::NAME, json!({})),
            );
            let result = answer
                .result
                .unwrap_or_else(|| panic!("{}: {:?}", M::NAME, answer.error));
            if let Err(problem) = serde_json::from_value::<M::Result>(result) {
                panic!("{}: {problem}", M::NAME);
            }
        }

        let (service, _scratch) = service();
        reads::<m::SessionPing>(&service);
        reads::<m::SystemInfoGet>(&service);
        reads::<m::SystemStatusGet>(&service);
        reads::<m::LogTailGet>(&service);
        reads::<m::StorageList>(&service);
        reads::<m::NetworkListGet>(&service);
        reads::<m::SensorsList>(&service);
        reads::<m::SensorsSubscribe>(&service);
        reads::<m::SensorsUnsubscribe>(&service);
        reads::<m::SensorsRescan>(&service);
        reads::<m::ConfigGet>(&service);
        reads::<m::ConfigBackups>(&service);
        reads::<m::ControlsReleaseAll>(&service);
        reads::<m::ControlsResume>(&service);
        reads::<m::CalibrationCancel>(&service);
        reads::<m::IdentifyCancel>(&service);
        reads::<m::ProofCancel>(&service);
    }

    /// ADR-0202: a reader sending a write it may not make, again and again,
    /// is one audit line for the first and a number for the rest of the
    /// minute - per account and method, across its connections. What it may
    /// do is audited every time.
    #[test]
    fn refusals_are_written_once_a_minute_and_counted() {
        let (service, _scratch) = service();
        with_two_profiles(&service);
        let refused = request("profiles.activate", json!({ "profile": "leise" }));
        let mut first = session(vec![Right::Read]);
        let mut second = session(vec![Right::Read]);
        let user = first.user.clone();
        for _ in 0..3 {
            dispatch(&service, &mut first, &refused);
            dispatch(&service, &mut second, &refused);
        }
        dispatch(&service, &mut operator(), &refused);

        let over = service
            .refusals
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .over(Instant::now() + crate::logging::THROTTLE_WINDOW);
        assert_eq!(
            over,
            vec![(
                Refusal::Request {
                    user,
                    method: "profiles.activate".to_owned()
                },
                5
            )],
            "the first of six written, five counted; the operator's write is no refusal"
        );
    }

    /// What the refusals' timer said while `run` ran, from `info` up and
    /// with the audit.
    fn said_by(run: impl FnOnce()) -> Vec<hwcockpit_ipc::LogEntry> {
        use tracing_subscriber::Registry;
        use tracing_subscriber::layer::SubscriberExt;

        let buffer = Buffer::default();
        buffer.keep_from(hwcockpit_config::LogLevel::Info);
        tracing::subscriber::with_default(Registry::default().with(buffer.clone()), run);
        buffer.tail(tracing::Level::INFO, 100, true)
    }

    /// Three refusals in a moment, the first written and two held back: what
    /// the timer has to say once nobody else asks.
    fn three_refused(refusals: &Refusals, at: Instant) {
        let refusal = Refusal::Request {
            user: "PC\\reader".to_owned(),
            method: "profiles.activate".to_owned(),
        };
        assert_eq!(refusals.note(refusal.clone(), at), Some(0));
        assert_eq!(refusals.note(refusal.clone(), at), None);
        assert_eq!(refusals.note(refusal, at), None);
    }

    /// ADR-0202: the count of a minute is said after it, with no client
    /// left to ask - by the timer, before any stop.
    #[test]
    fn a_count_is_said_after_its_minute_without_a_client() {
        let refusals = Refusals::default();
        let start = Instant::now();
        three_refused(&refusals, start);

        let looks = std::cell::Cell::new(0_u32);
        let mut said_before_the_stop = false;
        let lines = said_by(|| {
            refusals.say_until_stopped(
                |interval| {
                    assert_eq!(interval, REFUSALS_LOOKED_AT);
                    looks.set(looks.get() + 1);
                    if looks.get() > 8 {
                        // The stop. Taking out everything still held back
                        // leaves the stop nothing to say: what is counted
                        // below was said by the timer.
                        said_before_the_stop = refusals
                            .0
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .over(start + crate::logging::THROTTLE_WINDOW * 10)
                            .is_empty();
                        return true;
                    }
                    false
                },
                || start + REFUSALS_LOOKED_AT * looks.get(),
            );
        });

        assert!(said_before_the_stop, "nothing was left for the stop");
        let counted: Vec<_> = lines
            .iter()
            .filter(|line| line.message == "write requests refused again in the last minute")
            .collect();
        assert_eq!(counted.len(), 1, "{lines:?}");
        assert!(counted[0].fields.contains("held_back=2"), "{lines:?}");
        assert_eq!(counted[0].target, AUDIT);
    }

    /// A stop inside the minute does not take the count with it.
    #[test]
    fn a_stop_says_the_count_of_a_minute_not_yet_over() {
        let refusals = Refusals::default();
        let start = Instant::now();
        three_refused(&refusals, start);

        let lines = said_by(|| refusals.say_until_stopped(|_| true, || start));

        assert!(
            lines.iter().any(|line| {
                line.message == "write requests refused again in the last minute"
                    && line.fields.contains("held_back=2")
            }),
            "{lines:?}"
        );
    }

    /// An emergency of a moment, as the board keeps it after it let go
    /// (ADR-0105) - with an output held at full, without which the rule
    /// holding is none (ADR-0139).
    fn an_alarm_on(service: &Service) -> u64 {
        let watch = crate::alarms::Watch {
            emergency: EmergencyState::Active,
            moved: 1,
            source: None,
            outputs: Vec::new(),
            held: Vec::new(),
            held_after: 0.0,
            unreadable: false,
            devices: Vec::new(),
        };
        service.board.alarms().observe(&watch, 0.0, 1_000);
        let calm = crate::alarms::Watch {
            emergency: EmergencyState::Armed,
            moved: 0,
            ..watch
        };
        service.board.alarms().observe(&calm, 1.0, 2_000);
        service.board.alarms().list()[0].id
    }

    /// Every client sees the same list, and it comes with the status the
    /// window asks for anyway (ADR-0105).
    #[test]
    fn the_status_carries_the_alarms() {
        let service = only_service();
        let id = an_alarm_on(&service);
        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("system.status", json!({})),
        );
        let status: SystemStatus =
            serde_json::from_value(answer.result.expect("a status")).expect("readable");
        assert_eq!(status.alarms.len(), 1);
        assert_eq!(status.alarms[0].id, id);
        assert_eq!(status.alarms[0].code, "emergency");
        assert_eq!(status.alarms[0].state, "cleared_unacknowledged");
        assert_eq!(status.alarms[0].cleared, Some(2_000));
    }

    /// Without an alarm, the status has no field for them, as before there
    /// were any (ADR-0086).
    #[test]
    fn a_status_without_alarms_has_no_alarm_field() {
        let (answer, _) = dispatch(
            &only_service(),
            &mut session(vec![Right::Read]),
            &request("system.status", json!({})),
        );
        let result = answer.result.expect("a status");
        assert!(result.get("alarms").is_none(), "{result}");
    }

    /// The status says how much memory the service's process holds
    /// (ADR-0137): the service is the one witness that may read it, and the
    /// status is what a window asks again and again.
    #[test]
    #[cfg(windows)]
    fn the_status_carries_the_memory_the_service_holds() {
        let (answer, _) = dispatch(
            &only_service(),
            &mut session(vec![Right::Read]),
            &request("system.status", json!({})),
        );
        let result = answer.result.expect("a status");
        let status: SystemStatus = serde_json::from_value(result.clone()).expect("readable");
        let held = status
            .process_memory_bytes
            .expect("Windows 10 22H2 or 11 22H2 with the update of September 2023");
        // This test's own process, since that is what answers here: more
        // than a few pages, and nowhere near what a test run could hold.
        assert!(held > 100 * 1024, "{held} bytes");
        assert!(held < 4 * 1024 * 1024 * 1024, "{held} bytes");
        // A plain number on the wire, as `uptime_s` and `cycles` are.
        assert_eq!(result["process_memory_bytes"].as_u64(), Some(held));

        // Asked at the moment of the status and not kept from an earlier
        // one: sixty-four megabytes this process touches show in the next.
        let mut block = vec![0u8; 64 * 1024 * 1024];
        for page in block.chunks_mut(4096) {
            page[0] = 1;
        }
        let (answer, _) = dispatch(
            &only_service(),
            &mut session(vec![Right::Read]),
            &request("system.status", json!({})),
        );
        let later: SystemStatus =
            serde_json::from_value(answer.result.expect("a status")).expect("readable");
        let with = later.process_memory_bytes.expect("as before");
        assert!(
            with >= held + 48 * 1024 * 1024,
            "{held} bytes before, {with} with 64 MiB touched"
        );
        assert_eq!(
            block
                .iter()
                .step_by(4096)
                .filter(|&&byte| byte == 1)
                .count(),
            16 * 1024
        );
    }

    /// Acknowledging needs `operate` (ADR-0105), and it is audited.
    #[test]
    fn acknowledging_an_alarm_needs_operate_and_is_audited() {
        let service = only_service();
        let id = an_alarm_on(&service);
        let asked = request("alarms.acknowledge", json!({ "alarms": [id] }));

        let (refused, _) = dispatch(&service, &mut session(vec![Right::Read]), &asked);
        assert_eq!(
            refused.error.as_ref().expect("refused").code,
            code::UNAUTHORIZED
        );
        assert_eq!(
            audit_entry(&Call::of(&asked), &refused),
            Some(("alarms.acknowledge", "unauthorized"))
        );
        assert_eq!(
            service.board.alarms().list().len(),
            1,
            "still unacknowledged"
        );

        let (answer, _) = dispatch(&service, &mut operator(), &asked);
        assert_eq!(
            audit_entry(&Call::of(&asked), &answer),
            Some(("alarms.acknowledge", "ok"))
        );
        let done: hwcockpit_ipc::AlarmsAcknowledged =
            serde_json::from_value(answer.result.expect("an answer")).expect("readable");
        assert_eq!(done.acknowledged, vec![id]);
        assert!(
            service.board.alarms().list().is_empty(),
            "cleared and acknowledged is gone"
        );

        // A second window asking the same has got what it wanted.
        let (again, _) = dispatch(&service, &mut operator(), &asked);
        let done: hwcockpit_ipc::AlarmsAcknowledged =
            serde_json::from_value(again.result.expect("an answer")).expect("readable");
        assert_eq!(done.acknowledged, [] as [u64; 0]);
    }

    #[test]
    fn acknowledging_all_needs_no_list() {
        let service = only_service();
        let id = an_alarm_on(&service);
        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &request("alarms.acknowledge", json!({ "all": true })),
        );
        let done: hwcockpit_ipc::AlarmsAcknowledged =
            serde_json::from_value(answer.result.expect("an answer")).expect("readable");
        assert_eq!(done.acknowledged, vec![id]);

        let (wrong, _) = dispatch(
            &service,
            &mut operator(),
            &request("alarms.acknowledge", json!({ "alarms": "all" })),
        );
        assert_eq!(wrong.error.expect("refused").code, code::INVALID_PARAMS);
    }

    /// Switching a profile changes what every fan does. Watching is not
    /// enough for that (ADR-0006).
    #[test]
    fn a_client_that_may_only_read_cannot_switch_profiles() {
        let (service, _scratch) = service();
        with_two_profiles(&service);
        let (answer, _) = dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("profiles.activate", json!({ "profile": "leise" })),
        );

        assert_eq!(answer.error.expect("an error").code, code::UNAUTHORIZED);
        assert_eq!(
            service.settings.active_profile().as_deref(),
            Some("standard")
        );
    }
}
