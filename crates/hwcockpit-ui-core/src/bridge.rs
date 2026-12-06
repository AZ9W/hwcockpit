// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The one IPC client, and what it hands to the window.
//!
//! The window's pages never speak the protocol. This is what ADR-0218
//! holds: the client exists once, and the pages receive values that
//! have already been parsed. A second implementation of the protocol would
//! be a second place for it to drift.
//!
//! # Reconnecting is the normal case, not the exception
//!
//! The service can be stopped, restarted, or simply not running yet when the
//! window opens. So the bridge is a thread that connects, works, and on losing
//! the connection waits a moment and tries again - reporting each change to
//! the window instead of failing.
//!
//! # The window asks through a hatch, not through the pipe
//!
//! Reading is a stream the bridge pushes. Changing something is a question
//! that wants an answer, and the window is not on this thread. So a command
//! puts a [`Job`] on a channel and waits for the reply: one client, one
//! thread, one conversation, and a request from the window takes its turn in
//! it like everything else.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use std::collections::VecDeque;
use std::sync::mpsc::{
    Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError, sync_channel,
};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use hwcockpit_ipc::Notification;
use hwcockpit_ipc::methods::Method;
use hwcockpit_ipc::{
    CalibrationProgress, ClientInfo, ClientKind, ConfigChanged, ConfigResult, Frame, HistoryResult,
    HistorySeries, IdentifyProgress, Layout, Pace, SessionRights, SystemInfo, SystemStatus,
};
use hwcockpit_ipc::{Client, ClientError, Right, RpcError, Transport};
use hwcockpit_platform::pipe::{PipeConnection, connect};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The pipe the service listens on (`docs/02-architecture/ipc.md`).
const PIPE_NAME: &str = hwcockpit_ipc::PIPE_NAME;

/// How long to wait for an answer.
const ANSWER_WITHIN: Duration = Duration::from_secs(5);

/// How long the window's questions wait for their answer, by method.
///
/// Most are a lookup in the service and come back in milliseconds. A
/// diagnostic report reads the hardware and writes a file, and five seconds
/// were less than it may take - the window said "timeout", and the session
/// ended over it.
fn answer_within(method: &str) -> Duration {
    match method {
        "diagnostics.report" => Duration::from_secs(60),
        _ => ANSWER_WITHIN,
    }
}

/// How many of the window's questions may wait for the bridge at once.
///
/// Bounded, so that a window that asks faster than the service answers is told
/// so at once rather than queueing questions whose askers have long given up.
/// Told as `timeout`, which every dialogue of the window already explains -
/// `busy` means "a calibration is running" there.
const QUEUED_AT_MOST: usize = 16;

/// How long to wait before trying the service again.
///
/// Long enough not to hammer a machine where the service is not installed,
/// short enough that starting the service feels like it connects by itself.
/// After a refusal that does not change by itself the wait grows from here
/// (`Retry`).
pub const RETRY_AFTER: Duration = Duration::from_secs(2);

/// The longest wait between two tries, reached after refusals that do not
/// change by themselves ([`Retry`]): a window left from before an update
/// asks the service once a minute rather than every two seconds.
const RETRY_AT_MOST: Duration = Duration::from_secs(60);

/// How many sensors one `sensors.history` request may name.
///
/// The service's own limit (`MAX_HISTORY_IDS` in `hwcockpitd`'s `ipc.rs`), and
/// it drops the rest silently rather than refusing - so asking for more than
/// this in one request loses sensors without saying so. [`Fetching`]
/// splits a longer list into requests of this size.
const HISTORY_PER_REQUEST: usize = 32;

/// How many sensors the history is fetched for altogether.
///
/// One page alone needs more than a single request holds: the processor's
/// shows three measurements for every core, which on a sixteen core machine
/// is forty-eight series plus the package's three (ADR-0049). So this is no
/// longer the size of one request but the sum of several, and it is a budget
/// rather than a protocol limit - every series is an hour of numbers to send
/// once per layout.
///
/// A machine with more sensors than this gets its charts from the emergency
/// rule's sources and the first of the rest, and its live readings from all
/// of them.
///
/// **What it weighs: over two megabytes of JSON** at the default hour and one
/// cycle a second, in the single event a window is handed when it opens
/// (measured in `crates/hwcockpit-ipc/src/protocol.rs`,
/// `an_hour_of_history_is_over_two_megabytes`). Raising this raises that in
/// step, so it is a number to move with a measurement rather than a feeling.
///
/// **Measured again on 2026-10-11, and left where it is** (ADR-0134): a
/// graphics adapter's page draws some sixteen series over the hour where it
/// drew two, and the list that is asked for first grew by that
/// ([`watched`]). On the machine the decision was taken on it is 86 sensors
/// of a layout of 110, so nothing there reaches this bound. Where it would
/// bind is a machine whose `watched` list alone is longer than this - the
/// processor's page asks for four series a core and two more, which is 130
/// from thirty-two cores on, graphics or none - and that was so before.
const HISTORY_IDS: usize = 128;

/// How much longer than its answer a command waits for the bridge to get
/// round to its question.
///
/// The question waits its turn behind whatever the bridge is doing - and the
/// whole stays shorter than any patience a person has.
const TURN_SLACK: Duration = Duration::from_secs(3);

/// How often the status is asked for.
///
/// It is not in the frames - a value that changes every few minutes does not
/// belong in a message that arrives every second.
///
/// It is also what keeps this session's leases alive. The service renews them
/// on any request and ends them after ten seconds without one (`ipc.md`,
/// section 7), so a calibration started from the window runs exactly as long
/// as this question keeps being asked - and stops by itself when the
/// program does, which is the point of a lease.
const STATUS_EVERY: Duration = Duration::from_secs(3);

/// How long a lease lasts without a request (`ipc.md`, section 7).
const LEASE: Duration = Duration::from_secs(10);

// Twice inside the lease, so one slow answer does not end a calibration.
// Checked by the compiler rather than by a comment somebody forgets to read.
const _: () = assert!(2 * STATUS_EVERY.as_secs() < LEASE.as_secs());

/// Whether the window is talking to the service, and as whom.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Connection {
    /// Whether there is a session right now.
    pub connected: bool,
    /// Version of the service, once it has greeted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// The account the service sees.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// What this session may do (ADR-0006).
    pub rights: Vec<Right>,
    /// Why there is no connection, as a language-neutral code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<FailureCode>,
}

/// Everything the window needs when it opens.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Snapshot {
    /// The state of the connection.
    pub connection: Connection,
    /// What the service says about itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub info: Option<SystemInfo>,
    /// What it is doing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<SystemStatus>,
    /// The order every frame arrives in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<Layout>,
}

/// The profiles of the stored configuration, and the one in force (F-042).
///
/// What the tray menu needs to offer a switch without a window: names to show
/// and an identifier to send back. And, since ADR-0159, the choice of the
/// board's values and the names given to sensors, for the warmest value the
/// tooltip names; and the names given to outputs and the tachometers they are
/// paired with, for the command palette's outputs
/// (`shell/command_palette.rs`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Profiles {
    /// Identifier and name of each, in the order of the configuration.
    pub all: Vec<(String, String)>,
    /// The one in force, by identifier.
    pub active: Option<String>,
    /// Which of the board's values stand in the system state, and their names.
    pub chosen: Chosen,
    /// The length of a cycle the configuration names, in milliseconds, for
    /// the status bar's sampling rate.
    pub cycle_ms: u32,
    /// How many minutes of history the service keeps
    /// (`general.history_minutes`, ADR-0056): how far back the charts may
    /// look, and whether the window folds a reading that leaves its hour
    /// into a minute (`charts/history.rs`).
    pub history_minutes: Option<u32>,
    /// The names given to outputs, by identifier, in place of the hardware's
    /// (`ControlConfig.name`; `display_name`): a blank name is no name.
    pub control_names: std::collections::BTreeMap<String, String>,
    /// The tachometer each output is paired with, by identifier (`paired`),
    /// for the speed the palette says beside its duty.
    pub paired: std::collections::BTreeMap<String, String>,
    /// The stored configuration whole, as it was read: for the pages that
    /// read more of it than the above - the curves, the assignments, the
    /// calibrations.
    pub stored: Option<Stored>,
}

/// The stored configuration as the service answered `config.get`, shared
/// rather than copied with every frame that reads it.
#[derive(Debug, Clone)]
pub struct Stored(pub Arc<ConfigResult>);

impl PartialEq for Stored {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

// What the tray compares the profiles for is whether they changed; a
// configuration read twice is the same configuration.
impl Eq for Stored {}

/// The stored choice of the board's values and the names given to sensors
/// (`sensors.overview` and `sensors.names`, ADR-0159).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chosen {
    /// The chosen sensors; `None` where nobody has chosen.
    pub overview: Option<Vec<String>>,
    /// Names given to sensors, by identifier.
    pub names: std::collections::BTreeMap<String, String>,
}

impl Profiles {
    /// The profiles of a stored configuration.
    pub fn of(stored: &ConfigResult) -> Self {
        Self {
            all: stored
                .config
                .profiles
                .iter()
                .map(|profile| (profile.id.clone(), profile.name.clone()))
                .collect(),
            active: stored.config.active_profile.clone(),
            chosen: Chosen {
                overview: stored.config.sensors.overview.clone(),
                names: stored.config.sensors.names.clone(),
            },
            cycle_ms: stored.config.general.cycle_ms,
            history_minutes: Some(stored.config.general.history_minutes),
            control_names: stored
                .config
                .controls
                .iter()
                .filter_map(|(id, control)| {
                    let name = control.name.as_deref()?.trim();
                    (!name.is_empty()).then(|| (id.clone(), name.to_owned()))
                })
                .collect(),
            paired: stored
                .config
                .controls
                .iter()
                .filter_map(|(id, control)| Some((id.clone(), control.paired_sensor.clone()?)))
                .collect(),
            stored: Some(Stored(Arc::new(stored.clone()))),
        }
    }

    /// What an output is called: the name somebody gave it, else the one
    /// the hardware reports.
    pub fn display_name<'a>(&'a self, id: &str, hardware: &'a str) -> &'a str {
        self.control_names.get(id).map_or(hardware, String::as_str)
    }

    /// The name of the profile in force, if one is and it has one.
    pub fn active_name(&self) -> Option<&str> {
        let active = self.active.as_deref()?;
        self.all
            .iter()
            .find(|(id, _)| id == active)
            .map(|(_, name)| name.as_str())
    }
}

/// What went wrong, as the window is told it.
///
/// One list for both ends of the window's question: the refusals the service
/// sends - its names, not its numbers, because two refusals share a number
/// (`not_stored` and `internal_error`, `needs_confirmation` and
/// `validation_failed`) - and what this program says of itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureCode {
    // What the service refuses with (`ipc.md`, section 6).
    /// The request was not JSON.
    ParseError,
    /// Not a request of the protocol.
    InvalidRequest,
    /// A method this service does not have.
    MethodNotFound,
    /// Parameters that do not fit the method.
    InvalidParams,
    /// Something failed inside the service, or in this program.
    InternalError,
    /// Checked and accepted, and the file could not be written.
    NotStored,
    /// A right is missing; `data.required` names it.
    Unauthorized,
    /// Somebody else stored a configuration first.
    Conflict,
    /// A configuration that does not check; `data.issues`.
    ValidationFailed,
    /// Warnings to be accepted before it is stored (ADR-0146).
    NeedsConfirmation,
    /// An identifier the service does not know.
    NotFound,
    /// Not supported by the hardware.
    Unsupported,
    /// A file written by a newer HardwareCockpit.
    UnsupportedVersion,
    /// Something of the kind is under way already.
    Busy,
    /// The service speaks another protocol version.
    ProtocolMismatch,
    /// Consent is missing (F-025).
    ConsentRequired,
    /// The configuration file cannot be read (ADR-0062).
    ConfigSealed,
    /// Another account's program holds the identifier a program asked for
    /// (ADR-0214). Sent to a program, never to the window.
    NameTaken,
    /// A program's second value for a sensor within a second (ADR-0214), or a
    /// third question for the hour or the report within a second from one
    /// connection. Not one the window is meant to hear: the bridge keeps to the
    /// pace for the hour (`Spaced`), and a report goes on a connection of its
    /// own (ADR-0211).
    TooOften,
    /// As many programs as may be are allowed or waiting (ADR-0214).
    LimitReached,
    // What this program says of itself.
    /// No answer in time.
    Timeout,
    /// The service could not be reached.
    Unreachable,
    /// Whoever holds the pipe is not the installed service.
    ServerUntrusted,
    /// An answer that did not fit the protocol.
    ProtocolError,
    /// Somebody said no to the elevation prompt.
    Declined,
    /// The elevated program could not be started.
    ElevatedFailed,
    /// A program this one started ended without its result.
    Failed,
    /// A program or a file this one needs is not there.
    Missing,
    /// The command line is not beside this program.
    CliMissing,
    /// No file was written that could be shown.
    NotExported,
    /// The file could not be shown in the Explorer.
    RevealFailed,
    /// Done, and Windows has to start again for it.
    RebootNeeded,
    /// The driver's setup beside the command line is not the one HardwareCockpit
    /// came with, and was not started (`hwcockpit_ipc::exit_code::SETUP_ALTERED`,
    /// decided on 2026-11-14).
    SetupAltered,
    /// The service ended again at once because another run of the service
    /// holds the hardware, such as one started with `--console`
    /// (`hwcockpit_ipc::exit_code::SERVICE_HELD`; ADR-0248, decided on
    /// 2026-11-15).
    ServiceHeld,
    /// Windows does not know the service.
    ServiceUnknown,
    /// A file could not be read.
    ReadFailed,
    /// A file could not be written.
    WriteFailed,
    /// A file larger than this program reads.
    FileTooLarge,
    /// A file that is not JSON.
    NotJson,
    /// A refusal a newer service sends that this build does not know - said
    /// in this program's log with its name, and shown as an error that
    /// cannot be named.
    Unknown,
}

impl FailureCode {
    /// A refusal of the service by its name; a name this build does not
    /// know is [`FailureCode::Unknown`], and said in the log.
    fn of_service(name: &str) -> Self {
        serde_json::from_value(Value::String(name.to_owned())).unwrap_or_else(|_| {
            tracing::warn!(
                code = name,
                "the service refused with a code this build does not know"
            );
            Self::Unknown
        })
    }
}

impl std::fmt::Display for FailureCode {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = serde_json::to_value(self)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default();
        formatter.write_str(&name)
    }
}

/// Why a request did not produce a result.
///
/// Language-neutral, like everything else that crosses this boundary: the
/// window translates `conflict` and `validation_failed` into sentences, and
/// carries `data` straight from the service - the issues of a rejected
/// configuration, or the revision somebody else got there first with.
#[derive(Debug, Clone, Serialize)]
pub struct Failure {
    /// What went wrong, as a code.
    pub code: FailureCode,
    /// Whatever the service sent with it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl Failure {
    /// The service refused, in the protocol's own terms.
    pub fn refused(error: RpcError) -> Self {
        Self {
            code: FailureCode::of_service(&error.message),
            data: error.data,
        }
    }

    /// Something went wrong on the way, with nothing to add.
    pub fn of(code: FailureCode) -> Self {
        Self { code, data: None }
    }

    /// Something went wrong, with what the window needs to say more.
    pub fn with(code: FailureCode, data: Value) -> Self {
        Self {
            code,
            data: Some(data),
        }
    }

    /// The code a sentence is chosen by: `needs_manage` for a refusal that
    /// names the right to manage as the one missing - the emergency rule's
    /// thresholds, or a change that takes a floor away from an output
    /// (ADR-0225), refused to a window that may only operate -, the code itself
    /// otherwise. Without it, "unauthorized" was said as the right to operate
    /// missing, which such a window has.
    pub fn said(&self) -> String {
        let manage = self.data.as_ref().and_then(|data| data.get("required"))
            == Some(&Value::from("manage"));
        if self.code == FailureCode::Unauthorized && manage {
            "needs_manage".to_owned()
        } else {
            self.code.to_string()
        }
    }

    /// [`Failure::of`], with what went wrong said in this program's log -
    /// the window's code carries no cause, and a `map_err(|_| ...)` left it
    /// nowhere.
    pub fn logged(code: FailureCode, problem: &dyn std::fmt::Display) -> Self {
        tracing::warn!(code = %code, problem = %problem, "a command of the window failed");
        Self::of(code)
    }
}

/// One question from the window, and where the answer goes.
///
/// Opaque on purpose: the queue is passed from the window to the bridge
/// thread and never looked into on the way.
pub struct Job {
    /// The method to call.
    method: String,
    /// Its parameters.
    params: Value,
    /// The one-shot channel the answer is sent back on.
    reply: SyncSender<Result<Value, Failure>>,
    /// When the window stops waiting for it.
    ///
    /// A question the bridge reaches after this has been answered "timeout"
    /// already, and putting it to the service then would do what the window
    /// was told did not happen - a release of every fan, a calibration.
    deadline: Instant,
}

impl std::fmt::Debug for Job {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The method alone: the parameters may carry a configuration.
        formatter
            .debug_struct("Job")
            .field("method", &self.method)
            .finish_non_exhaustive()
    }
}

/// The window's way of asking the service something.
///
/// Held by the window and cloned into every request. Asking blocks the
/// calling thread until the bridge has an answer or the wait runs out, which
/// is why the window asks from a thread of its own (`requests.rs`).
#[derive(Debug, Clone)]
pub struct Desk(SyncSender<Job>);

impl Desk {
    /// Asks the service by a method's type, and waits for what it answers, read
    /// as that method answers (ADR-0226): the name, the parameters and the
    /// answer are the compiler's business.
    pub fn call<M: Method>(&self, params: &M::Params) -> Result<M::Result, Failure> {
        let answer = self.ask(M::NAME, crate::requests::params_of::<M>(params));
        crate::requests::answer_of::<M>(&answer)
    }

    /// Asks the service, and waits for what it says: the wire's form, with
    /// a name and loose parameters. What the window writes goes through
    /// [`Desk::call`] or `Requests::ask`; this carries what they wrote, and
    /// the bundle's questions, which are put by name (`bundle.rs`).
    pub fn ask(&self, method: &str, params: Value) -> Result<Value, Failure> {
        // One slot: this channel carries exactly one answer and is then
        // dropped by both sides.
        let (reply, answer) = sync_channel(1);
        let within = answer_within(method).saturating_add(TURN_SLACK);
        self.0
            .try_send(Job {
                method: method.to_owned(),
                params,
                reply,
                deadline: Instant::now() + within,
            })
            .map_err(|refused| match refused {
                TrySendError::Full(_) => Failure::of(FailureCode::Timeout),
                TrySendError::Disconnected(_) => Failure::of(FailureCode::Unreachable),
            })?;
        answer.recv_timeout(within).map_err(unanswered)?
    }
}

/// What the window is told of a question that came back without an answer.
///
/// `timeout` where the wait ran out; `unreachable` where the answer's channel
/// was closed unanswered - the bridge is gone, or let the question go without
/// asking it, as the send just above calls a closed queue. A closed channel was
/// `timeout` as well until 2026-11-15, and the window then said the service had
/// not answered in time about a question nobody had put to it (decided on
/// 2026-11-15).
fn unanswered(error: RecvTimeoutError) -> Failure {
    match error {
        RecvTimeoutError::Timeout => Failure::of(FailureCode::Timeout),
        RecvTimeoutError::Disconnected => Failure::of(FailureCode::Unreachable),
    }
}

/// A desk and the queue behind it.
pub fn hatch() -> (Desk, Receiver<Job>) {
    let (sender, receiver) = sync_channel(QUEUED_AT_MOST);
    (Desk(sender), receiver)
}

/// What the bridge knows, shared with whoever asks.
#[derive(Debug, Clone, Default)]
pub struct Shared(Arc<Mutex<Snapshot>>);

impl Shared {
    /// Nothing known yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// The current snapshot.
    pub fn snapshot(&self) -> Snapshot {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn update(&self, change: impl FnOnce(&mut Snapshot)) {
        change(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner));
    }
}

/// What the bridge tells the window about.
///
/// A trait rather than the window's model itself, so the whole conversation
/// can be driven by a test that has no window.
pub trait Sink: Send + 'static {
    /// The connection came or went.
    fn connection(&self, connection: &Connection);
    /// What the service said about itself on connecting - before
    /// [`Sink::connection`] reports the connection, so that whatever is read
    /// from the two together is read from the new session's.
    fn info(&self, info: &SystemInfo);
    /// The status, every time it has been asked for (`STATUS_EVERY`).
    fn status(&self, status: &SystemStatus);
    /// The hardware was enumerated, or enumerated again.
    fn layout(&self, layout: &Layout);
    /// One cycle of readings.
    fn frame(&self, frame: &Frame);
    /// What the sensors read before this window was opened.
    fn history(&self, history: &HistoryResult);
    /// Somebody changed the configuration - possibly in another window.
    fn config_changed(&self, changed: &ConfigChanged);
    /// How a calibration is going (F-055) - whoever started it.
    fn calibration(&self, progress: &CalibrationProgress);
    /// How an identification is going (ADR-0016) - whoever started it.
    fn identify(&self, progress: &IdentifyProgress);
    /// How a proof run is going (ADR-0173).
    fn proof(&self, progress: &hwcockpit_ipc::ProofProgress);
    /// A program asks to deliver sensors of its own (ADR-0214) - told to a
    /// session that may allow it.
    fn consent_requested(&self, request: &hwcockpit_ipc::ConsentRequest);
    /// Which profiles there are and which is in force (F-042) - on connecting,
    /// after every change to the configuration, and empty once the
    /// connection is gone.
    fn profiles(&self, profiles: &Profiles);
    /// The first read of the stored configuration was refused or went
    /// unanswered; it is asked again (`FirstRead`). Only the window's
    /// model listens: the curve editor says why it has nothing to show
    /// (`CONFIG_LOAD_FAILED`).
    fn unread(&self, _failure: &Failure) {}
    /// A revision this window stored (`STORES_HERE`) - told before the
    /// configuration of that revision is, so that whoever reads one can
    /// tell this window's store from somebody else's: the curve editor
    /// merges a profile switched in the tray without saying it was changed
    /// elsewhere (ADR-0243). No default: a sink that hands the window's
    /// model on must hand this on as well.
    fn stored_here(&self, revision: u64);
}

/// Opens the pipe. Separated so a test can offer something else.
pub trait Connector: Send + 'static {
    /// The transport this connector makes.
    type Channel: Transport;

    /// Connects, or says why it could not.
    fn connect(&mut self) -> Result<Self::Channel, FailureCode>;

    /// A connector for a connection beside the session's, for a question
    /// that takes long (`ASIDE`, ADR-0211). `None` keeps every question on
    /// the session's connection.
    fn aside(&self) -> Option<Self>
    where
        Self: Sized,
    {
        None
    }
}

/// Connects to the service's named pipe.
///
/// Remembers why its last try did not lead to the service, so that the window's
/// log says a cause once, when it comes, and not at every try after it: the
/// bridge tries again every two seconds, and after a refusal that lasts at
/// growing intervals (`Unreached`, decided on 2026-11-15).
#[derive(Debug, Default)]
pub struct PipeConnector {
    heard: Heard,
}

/// Why a try at the pipe did not lead to the service (decided on
/// 2026-11-15).
///
/// To the window each is a code with no room for a cause, as before -
/// `server_untrusted` for a server that is refused, `unreachable` for the
/// rest -, so a check of who answers that failed looked like a service that
/// is not running, and the cause stood nowhere. The window's log says it
/// now, once for each change ([`Heard`]); what the window shows is what it
/// was ([`Unreached::code`]).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Unreached {
    /// Nobody listens on the name: the service is not running. The ordinary
    /// case, and not said in the log.
    Absent,
    /// The pipe is there and would not be opened: what Windows said, such
    /// as an access list that refuses this account, or every instance
    /// taken.
    Unopened(String),
    /// Who answers on the pipe could not be asked: what Windows said.
    Unasked(String),
    /// Who answers is refused: another process, or one that cannot be compared
    /// with a service that is not running.
    Untrusted(hwcockpit_platform::pipe::ServerTrust),
}

impl Unreached {
    /// What the window is told: what it was told before there was a cause.
    fn code(&self) -> FailureCode {
        match self {
            Self::Absent | Self::Unopened(_) | Self::Unasked(_) => FailureCode::Unreachable,
            Self::Untrusted(_) => FailureCode::ServerUntrusted,
        }
    }
}

impl std::fmt::Display for Unreached {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Absent => formatter.write_str("nobody listens on the pipe"),
            Self::Unopened(problem) => write!(formatter, "the pipe could not be opened: {problem}"),
            Self::Unasked(problem) => {
                write!(
                    formatter,
                    "who answers on the pipe could not be asked: {problem}"
                )
            }
            Self::Untrusted(trust) => {
                write!(
                    formatter,
                    "the server on the pipe is not the service: {trust}"
                )
            }
        }
    }
}

/// What the window's log was last told of the pipe: the cause of the last
/// try that failed, `None` after one that led to the service.
#[derive(Debug, Default)]
struct Heard(Option<Unreached>);

impl Heard {
    /// Notes how a try ended - `None` for one that led to the service - and
    /// returns its cause where the log is to say it: a cause other than the
    /// last, and not [`Unreached::Absent`]. The same cause again is a try
    /// like the one before; a service gone in between, or a session had,
    /// makes it news again.
    fn news(&mut self, ended: Option<Unreached>) -> Option<Unreached> {
        if ended == self.0 {
            return None;
        }
        self.0.clone_from(&ended);
        ended.filter(|cause| *cause != Unreached::Absent)
    }

    /// A try's end, as the window is told it: its code, and its cause to
    /// `say` where it is news.
    fn told<T>(
        &mut self,
        reached: Result<T, Unreached>,
        say: impl FnOnce(&Unreached),
    ) -> Result<T, FailureCode> {
        if let Some(cause) = self.news(reached.as_ref().err().cloned()) {
            say(&cause);
        }
        reached.map_err(|cause| cause.code())
    }
}

/// Opens the pipe, and asks who answers on it.
fn reach() -> Result<Pipe, Unreached> {
    let connection = connect(PIPE_NAME).map_err(|error| {
        if hwcockpit_platform::pipe::nobody_listens(&error) {
            Unreached::Absent
        } else {
            Unreached::Unopened(error.to_string())
        }
    })?;

    // Before a frame is believed: whoever holds this pipe otherwise shows this
    // window invented readings and an invented state, and reads along with
    // every configuration it imports. ADR-0006 and ADR-0012 have promised this
    // check since they were written; neither client did it.
    let trust = hwcockpit_platform::pipe::server_trust(
        &connection,
        hwcockpit_platform::registration::SERVICE_NAME,
    )
    .map_err(|error| Unreached::Unasked(error.to_string()))?;
    if !trust.accepted() {
        return Err(Unreached::Untrusted(trust));
    }

    Ok(Pipe(connection))
}

/// A pipe connection, seen as a byte channel.
pub struct Pipe(PipeConnection);

impl std::fmt::Debug for Pipe {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Pipe")
    }
}

impl Transport for Pipe {
    fn send(&self, bytes: &[u8]) -> Result<(), std::io::Error> {
        self.0
            .write_all(bytes)
            .map_err(|error| std::io::Error::other(error.to_string()))
    }

    fn receive(&mut self, out: &mut Vec<u8>) -> Result<usize, std::io::Error> {
        self.0
            .read_available(out)
            .map_err(|error| std::io::Error::other(error.to_string()))
    }
}

impl Connector for PipeConnector {
    type Channel = Pipe;

    fn connect(&mut self) -> Result<Self::Channel, FailureCode> {
        self.heard.told(reach(), |cause| {
            tracing::warn!(cause = %cause, "the pipe did not lead to the service");
        })
    }

    fn aside(&self) -> Option<Self> {
        Some(Self::default())
    }
}

/// Runs the bridge until the process ends.
///
/// Connects, greets, subscribes, and forwards. On losing the connection it
/// reports that and starts again, because a service that is restarted is an
/// ordinary event and not a reason for the window to go blank for good.
pub fn run<C: Connector, S: Sink>(
    mut connector: C,
    sink: &S,
    shared: &Shared,
    jobs: &Receiver<Job>,
) {
    let mut retry = Retry::default();
    loop {
        let wait = match session(&mut connector, sink, shared, jobs) {
            Ok(()) => {
                retry = Retry::default();
                RETRY_AFTER
            }
            Err(problem) => {
                let connection = Connection {
                    connected: false,
                    problem: Some(problem),
                    ..Connection::default()
                };
                shared.update(|snapshot| snapshot.connection = connection.clone());
                sink.connection(&connection);
                // Nothing to switch between without somebody to switch it.
                sink.profiles(&Profiles::default());
                retry.after(problem)
            }
        };
        // Whatever the window asks while there is no session is answered
        // rather than left to time out: a button that reports "no service" at
        // once is better than one that spins for eight seconds first.
        turn_away(jobs);
        pause(jobs, wait);
    }
}

/// Whether a reason for there being no session stays until something is
/// installed, updated or ended, rather than going by itself. Two do:
///
/// - **`protocol_mismatch`**: the service's answer to a greeting of another
///   protocol version (`hello` in `crates/hwcockpitd/src/ipc/handlers/report.rs`),
///   which only an update of the service or of the window changes - and every
///   try wrote "client connected" and "client disconnected" into its log;
/// - **`server_untrusted`**: the pipe is held by a process that is not the
///   installed service (`PipeConnector::connect`), which goes when that
///   process ends and not sooner.
///
/// Every other end of a session goes by itself, and is tried again soon: a
/// service not started yet or restarting (`unreachable` - one started
/// meanwhile is found at the next try), one too slow to answer (`timeout`),
/// an answer that did not fit (`protocol_error`), a refusal of some later
/// question, which ends a session that was had.
///
/// Public for the window's connection panel, which says how often it is
/// tried again.
pub fn lasting(problem: FailureCode) -> bool {
    matches!(
        problem,
        FailureCode::ProtocolMismatch | FailureCode::ServerUntrusted
    )
}

/// The wait before the next try at the service: [`RETRY_AFTER`], and after a
/// refusal that lasts ([`lasting`]) twice the wait before it, up to
/// [`RETRY_AT_MOST`] - 2, 4, 8, 16, 32, then 60 seconds. Back to the first
/// after any other end, and after a session that was had: such a session ends
/// with its pipe or its answers, never with either refusal, which come before a
/// session is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Retry {
    next: Duration,
}

impl Default for Retry {
    fn default() -> Self {
        Self { next: RETRY_AFTER }
    }
}

impl Retry {
    /// How long to wait after a session that ended over `problem`.
    fn after(&mut self, problem: FailureCode) -> Duration {
        if lasting(problem) {
            let wait = self.next;
            self.next = wait.saturating_mul(2).min(RETRY_AT_MOST);
            wait
        } else {
            *self = Self::default();
            RETRY_AFTER
        }
    }
}

/// Waits `wait` before the next try, and answers what the window asks meanwhile
/// at once, as [`turn_away`] does: with a wait of a minute, a question would
/// otherwise run out of patience first and be told "timeout" in place of "no
/// service".
fn pause(jobs: &Receiver<Job>, wait: Duration) {
    let Some(until) = Instant::now().checked_add(wait) else {
        std::thread::sleep(wait);
        return;
    };
    loop {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        match jobs.recv_timeout(left) {
            Ok(job) => {
                let _ = job.reply.send(Err(Failure::of(FailureCode::Unreachable)));
            }
            Err(RecvTimeoutError::Timeout) => return,
            // Nobody left to ask: the wait itself, and nothing to answer.
            Err(RecvTimeoutError::Disconnected) => {
                std::thread::sleep(left);
                return;
            }
        }
    }
}

/// One session, from connecting to losing the connection.
fn session<C: Connector, S: Sink>(
    connector: &mut C,
    sink: &S,
    shared: &Shared,
    jobs: &Receiver<Job>,
) -> Result<(), FailureCode> {
    let channel = connector.connect()?;
    let mut client = Client::new(channel);

    let greeting = client
        .hello(
            ClientInfo {
                kind: ClientKind::Ui,
                name: "hwcockpit-ui".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
            },
            ANSWER_WITHIN,
        )
        .map_err(code_of)?;

    let connection = Connection {
        connected: true,
        server: Some(greeting.server.clone()),
        user: Some(greeting.user.clone()),
        rights: greeting.rights.clone(),
        problem: None,
    };

    let info: SystemInfo = client
        .call("system.info", json!({}), ANSWER_WITHIN)
        .map_err(code_of)?;
    let layout: Layout = client
        .call("sensors.subscribe", json!({}), ANSWER_WITHIN)
        .map_err(code_of)?;

    shared.update(|snapshot| {
        snapshot.connection = connection.clone();
        snapshot.info = Some(info.clone());
        snapshot.layout = Some(layout.clone());
    });
    sink.info(&info);
    sink.connection(&connection);
    sink.layout(&layout);
    let watched = watched(&info, &layout);
    // The hour behind the charts, fetched a batch at a time between the
    // window's questions and the frames rather than before them (ADR-0156):
    // fetched first, it held every answer and every frame back until it was
    // whole - measured on 2026-10-15, a start that waited past three seconds
    // for its first reading.
    let mut fetching = Fetching::of(&layout, &watched);
    // The service takes the hour no more than twice a second from this
    // connection: the batches and the window's own questions for it keep to
    // that together.
    let mut spaced = Spaced::default();
    let mut first_read = FirstRead::default();
    first_read.read(&mut client, sink)?;

    // Long enough ago that the first pass asks straight away.
    let mut asked_status = Instant::now()
        .checked_sub(STATUS_EVERY)
        .unwrap_or_else(Instant::now);
    let mut known_layout = layout.layout;

    loop {
        // What the window asked for, in the order it asked. Before the status
        // and before the notifications: somebody is waiting for this one.
        let served = serve_the_window(
            &mut client,
            jobs,
            sink,
            shared,
            &|job| put_aside(&*connector, job),
            &mut spaced,
        )?;
        // The window read the configuration itself ("Neu laden"): nothing is
        // left to ask for; otherwise the first read is asked again when due.
        if served.config_read {
            first_read.done();
        }
        first_read.read(&mut client, sink)?;

        // A window that was built after the hour went out asks for it again
        // ([`HOUR_AGAIN`]). One already on its way reaches it as well, so
        // only an hour that is not being fetched is started.
        if served.hour_wanted
            && fetching.is_none()
            && let Some(layout) = shared.snapshot().layout
        {
            fetching = Fetching::of(&layout, &watched);
        }

        if asked_status.elapsed() >= STATUS_EVERY || served.status_wanted {
            asked_status = Instant::now();
            let status: SystemStatus = client
                .call("system.status", json!({}), ANSWER_WITHIN)
                .map_err(code_of)?;
            // What an emergency is, is the service's to decide (ADR-0139),
            // and a service from before 2026-10-12 does not: it says
            // "emergency" whenever the rule holds, also where the rule moves
            // nothing. Read here as this build means it, once, so that the
            // tray and the window - which are both handed this status and
            // nothing else of it - cannot take different sides.
            let status = status.with_the_emergency_decided();
            sink.status(&status);
            shared.update(|snapshot| snapshot.status = Some(status));
        }

        // One batch of the hour per pass, after the window's questions and
        // the status - the two a starting window waits for first - and when
        // the service's pace allows one.
        if let Some(hour) = fetching.as_mut()
            && hour.step(&mut client, sink, &mut spaced.pace)?
        {
            fetching = None;
        }

        let Some(notification) = client
            // Not waited for while the hour is being fetched: the next batch
            // is due as soon as what has arrived is passed on - or as soon as
            // the pace allows it, as is a question of the window's for the
            // hour that waits for it.
            .next_notification(if fetching.is_some() || !spaced.held.is_empty() {
                spaced
                    .pace
                    .wait(Instant::now())
                    .min(Duration::from_millis(250))
            } else {
                Duration::from_millis(250)
            })
            .map_err(code_of)?
        else {
            continue;
        };

        notified(
            &mut client,
            notification,
            sink,
            shared,
            &watched,
            &mut known_layout,
            &mut fetching,
        )?;
    }
}

/// Hands one notification to the window.
///
/// A frame of a layout this window does not know means the hardware was
/// enumerated again, and the order is asked for rather than guessed at.
/// `watched` are the sensors whose history comes first (see [`watched`]).
fn notified<T: Transport, S: Sink>(
    client: &mut Client<T>,
    notification: Notification,
    sink: &S,
    shared: &Shared,
    watched: &[String],
    known_layout: &mut u64,
    fetching: &mut Option<Fetching>,
) -> Result<(), FailureCode> {
    match notification.method.as_str() {
        "sensors.frame" => {
            let Ok(frame) = serde_json::from_value::<Frame>(notification.params) else {
                return Ok(());
            };
            if frame.layout != *known_layout {
                // The hardware was enumerated again. Asking for the order
                // beats guessing which value moved where.
                let fresh: Layout = client
                    .call("sensors.list", json!({}), ANSWER_WITHIN)
                    .map_err(code_of)?;
                *known_layout = fresh.layout;
                shared.update(|snapshot| snapshot.layout = Some(fresh.clone()));
                sink.layout(&fresh);
                // The hour of the new layout, a batch at a time like the first.
                *fetching = Fetching::of(&fresh, watched);
                return Ok(());
            }
            sink.frame(&frame);
        }
        "sensors.layout_changed" => {
            let fresh: Layout = client
                .call("sensors.list", json!({}), ANSWER_WITHIN)
                .map_err(code_of)?;
            *known_layout = fresh.layout;
            shared.update(|snapshot| snapshot.layout = Some(fresh.clone()));
            sink.layout(&fresh);
            // The hour of the new layout, a batch at a time like the first.
            *fetching = Fetching::of(&fresh, watched);
        }
        "config.changed" => {
            let Ok(changed) = serde_json::from_value::<ConfigChanged>(notification.params) else {
                return Ok(());
            };
            sink.config_changed(&changed);
            // Told after the window, which reads the document itself: the
            // menu in the tray has no other way to learn that another
            // profile is in force - including one switched from that menu.
            fetch_profiles(client, sink)?;
            // And what the service says of itself, asked again
            // ([`described_again`]). This is the change somebody else made;
            // the one this window makes is not announced to it, and is
            // followed where its answer comes back (`serve_the_window`).
            described_again(client, sink, shared).map_err(code_of)?;
        }
        // The list of operators changed what this session may do (ADR-0208):
        // the window and the tray are told as at the greeting, through the
        // connection they already follow.
        "session.rights" => {
            let Ok(given) = serde_json::from_value::<SessionRights>(notification.params) else {
                return Ok(());
            };
            let rights = given.rights;
            let mut connection = None;
            shared.update(|snapshot| {
                snapshot.connection.rights = rights;
                connection = Some(snapshot.connection.clone());
            });
            if let Some(connection) = connection {
                sink.connection(&connection);
            }
        }
        // The processor's throttling point moved and the service follows it
        // (ADR-0151): what it says of the processor and of the emergency
        // rule is another than the description this window holds.
        "system.changed" => {
            described_again(client, sink, shared).map_err(code_of)?;
        }
        "calibration.progress" => {
            let Ok(progress) = serde_json::from_value::<CalibrationProgress>(notification.params)
            else {
                return Ok(());
            };
            sink.calibration(&progress);
        }
        "api.consent_requested" => {
            let Ok(request) =
                serde_json::from_value::<hwcockpit_ipc::ConsentRequest>(notification.params)
            else {
                return Ok(());
            };
            sink.consent_requested(&request);
        }
        "identify.progress" => {
            let Ok(progress) = serde_json::from_value::<IdentifyProgress>(notification.params)
            else {
                return Ok(());
            };
            sink.identify(&progress);
        }
        "proof.progress" => {
            let Ok(progress) =
                serde_json::from_value::<hwcockpit_ipc::ProofProgress>(notification.params)
            else {
                return Ok(());
            };
            sink.proof(&progress);
        }
        // Anything else is from a newer service. Ignoring it is right;
        // this window simply has nothing to do with it yet.
        _ => {}
    }
    Ok(())
}

/// Puts whatever the window asked for to the service.
///
/// A refusal is an answer: `conflict` and `validation_failed` go back to the
/// window, which knows what to do with them, and the session carries on. So
/// does a question the service did not answer in time: it used to end the
/// session, and with it the window's connection, its subscription and its hour
/// of history, over one slow answer. Anything that means the connection itself
/// is gone ends the session, after the waiting command has been told -
/// otherwise it would sit there until its own patience ran out.
///
/// A question whose asker has stopped waiting is not put at all: it was
/// answered "timeout", and doing it now would do what the window was told did
/// not happen.
///
/// **A configuration this window stored is followed by asking the service
/// to describe itself again**, before the answer goes back
/// ([`STORES_A_CONFIGURATION`], [`described_again`]). The service announces
/// a change to every session but the one that made it, so nothing else
/// would tell this bridge - and the window reads the description the
/// moment it has its answer.
///
/// A question of [`ASIDE`] is handed to `aside`, which puts it on a
/// connection of its own and gives it back where it cannot (ADR-0211).
///
/// A question for the hour (`sensors.history`) keeps to the service's pace for
/// this connection, together with the batches of [`Fetching`]: one that comes
/// while the pace does not allow one is held in `spaced` and put at the head of
/// a later pass, in the order it came, rather than refused by the service
/// (decided on 2026-11-14).
fn serve_the_window<T: Transport, S: Sink>(
    client: &mut Client<T>,
    jobs: &Receiver<Job>,
    sink: &S,
    shared: &Shared,
    aside: &dyn Fn(Job) -> Result<(), Job>,
    spaced: &mut Spaced,
) -> Result<Served, FailureCode> {
    let mut served = Served::default();
    loop {
        let job = match spaced.due(Instant::now()) {
            Some(job) => job,
            None => match jobs.try_recv() {
                Ok(job) => job,
                // Disconnected means no window is left to ask; the bridge
                // outlives it either way.
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return Ok(served),
            },
        };
        if Instant::now() >= job.deadline {
            let _ = job.reply.send(Err(Failure::of(FailureCode::Timeout)));
            continue;
        }
        let Some(job) = spaced.hold(job, Instant::now()) else {
            continue;
        };
        // The bridge's own question, answered here and never put to the
        // service: a window that has no hour asks for it again.
        if job.method == HOUR_AGAIN {
            served.hour_wanted = true;
            let _ = job.reply.send(Ok(Value::Null));
            continue;
        }
        let job = if ASIDE.contains(&job.method.as_str()) {
            match aside(job) {
                Ok(()) => continue,
                Err(job) => job,
            }
        } else {
            job
        };
        // No longer than the job has left: a job a moment from its deadline got
        // the method's whole patience, the window heard "timeout" and the
        // service went on doing what it was asked.
        let within =
            answer_within(&job.method).min(job.deadline.saturating_duration_since(Instant::now()));
        let answer = client.call::<Value>(&job.method, job.params, within);
        if job.method == HISTORY {
            spaced.pace.asked(Instant::now());
        }
        match answer {
            Ok(value) => {
                if REFRESHES_STATUS.contains(&job.method.as_str()) {
                    served.status_wanted = true;
                }
                // This window's store, said before anything reads what was
                // stored: the read below, or the `config.changed` the service
                // sends after a profile switch, which waits in the client's
                // queue until this pass is over.
                if STORES_HERE.contains(&job.method.as_str())
                    && let Some(revision) = value.get("revision").and_then(Value::as_u64)
                {
                    sink.stored_here(revision);
                }
                // Read by the window ("Neu laden" in the curve editor): what
                // it read is what every page and the tray draw from.
                if job.method == "config.get"
                    && let Ok(stored) = serde_json::from_value::<ConfigResult>(value.clone())
                {
                    sink.profiles(&Profiles::of(&stored));
                    served.config_read = true;
                }
                let again = if STORES_A_CONFIGURATION.contains(&job.method.as_str()) {
                    // And read again, for the pages that draw what was
                    // stored: the service tells this connection nothing of
                    // its own change (`config.changed` goes to the others).
                    described_again(client, sink, shared).and_then(|()| {
                        client
                            .call::<ConfigResult>("config.get", json!({}), ANSWER_WITHIN)
                            .map(|stored| sink.profiles(&Profiles::of(&stored)))
                    })
                } else {
                    Ok(())
                };
                // The configuration is stored whatever became of the second
                // question, and the window is told so.
                let _ = job.reply.send(Ok(value));
                match again {
                    // Not described again: the description the window has
                    // is the one from before, until the next connection.
                    Ok(()) | Err(ClientError::Refused(_) | ClientError::Timeout(_)) => {}
                    Err(other) => return Err(code_of(other)),
                }
            }
            Err(ClientError::Refused(error)) => {
                let _ = job.reply.send(Err(Failure::refused(error)));
            }
            Err(ClientError::Timeout(_)) => {
                let _ = job.reply.send(Err(Failure::of(FailureCode::Timeout)));
            }
            Err(other) => {
                let code = code_of(other);
                let _ = job.reply.send(Err(Failure::of(code)));
                return Err(code);
            }
        }
    }
}

/// The methods of the window that put a configuration in force.
///
/// After each of them the service is asked to describe itself again
/// ([`described_again`]): what it says of the emergency rule depends on the
/// configuration since ADR-0142.
const STORES_A_CONFIGURATION: [&str; 4] = [
    "config.put",
    "config.import",
    "config.reload",
    "config.restore_backup",
];

/// The methods by which the window stores a configuration of its own, each
/// answered with the revision it made ([`Sink::stored_here`], ADR-0243):
/// whatever page or menu asked - the curve editor, the page "Ausgänge",
/// the settings, the setup, the board's choice on the overview, an import,
/// a saved copy put back, and a profile put in force from the tray, the
/// overview, the curves' tabs or the palette. Not `config.reload`: reading
/// the file again brings what somebody wrote into the file.
const STORES_HERE: [&str; 4] = [
    "config.put",
    "config.import",
    "config.restore_backup",
    "profiles.activate",
];

/// Asks the service to describe itself again, and hands the answer on.
///
/// `system.info` used to be asked once per connection, and everything in it
/// held for as long. Since ADR-0142 it describes the emergency rule **as it
/// runs**, and the thresholds it runs with are set in the configuration:
/// asked once, the window would go on showing those from before somebody
/// set them.
fn described_again<T: Transport, S: Sink>(
    client: &mut Client<T>,
    sink: &S,
    shared: &Shared,
) -> Result<(), ClientError> {
    let info: SystemInfo = client.call("system.info", json!({}), ANSWER_WITHIN)?;
    shared.update(|snapshot| snapshot.info = Some(info.clone()));
    sink.info(&info);
    Ok(())
}

/// The questions put on a connection of their own (ADR-0211).
///
/// The report reads the hardware afresh and may take up to a minute. Asked
/// on the session's connection it held every other question, the status
/// and the frames for that long - and the status is what keeps a running
/// calibration's lease alive: after ten seconds the calibration ended.
const ASIDE: [&str; 1] = ["diagnostics.report"];

/// Puts a question on a connection of its own, on a thread of its own, and
/// gives it back where there is no second connector.
///
/// The connection is opened for the question, greets the service as the
/// session's does, and closes with the answer or at the question's limit.
/// What fails on the way is the question's failure: the session's
/// connection is not touched.
fn put_aside<C: Connector>(connector: &C, job: Job) -> Result<(), Job> {
    let Some(other) = connector.aside() else {
        return Err(job);
    };
    // A thread that cannot be started drops the job with it, and the
    // window, whose answer channel is then gone, hears "unreachable" at once
    // (`unanswered`): the report was not asked for.
    let _ = std::thread::Builder::new()
        .name("hwcockpit-ui-aside".to_owned())
        .spawn(move || answer_aside(other, job));
    Ok(())
}

/// Asks one question over a connection opened for it, and answers the
/// window.
fn answer_aside<C: Connector>(mut connector: C, job: Job) {
    let within =
        answer_within(&job.method).min(job.deadline.saturating_duration_since(Instant::now()));
    let failed = |error: ClientError| match error {
        ClientError::Refused(error) => Failure::refused(error),
        other => Failure::of(code_of(other)),
    };
    let answer = connector
        .connect()
        .map_err(Failure::of)
        .and_then(|channel| {
            let mut client = Client::new(channel);
            client
                .hello(
                    ClientInfo {
                        kind: ClientKind::Ui,
                        name: "hwcockpit-ui".to_owned(),
                        version: env!("CARGO_PKG_VERSION").to_owned(),
                    },
                    ANSWER_WITHIN.min(within),
                )
                .map_err(failed)?;
            client
                .call::<Value>(&job.method, job.params, within)
                .map_err(failed)
        });
    let _ = job.reply.send(answer);
}

/// Answers everything waiting with "there is no service".
fn turn_away(jobs: &Receiver<Job>) {
    while let Ok(job) = jobs.try_recv() {
        let _ = job.reply.send(Err(Failure::of(FailureCode::Unreachable)));
    }
}

/// The question for the hour, which the service takes no more than twice a
/// second from a connection ([`hwcockpit_ipc::PACED`]).
const HISTORY: &str = "sensors.history";

/// How the session's connection keeps to the service's pace for the hour
/// (decided on 2026-11-14): when it last asked, and the window's questions for
/// it that wait their turn.
///
/// The service refuses a third question for the hour within a second with
/// `too_often`. The batches of [`Fetching`] are three of them from 65
/// sensors on and four at most ([`HISTORY_IDS`], [`HISTORY_PER_REQUEST`]),
/// and the sensors page asks for those the batches did not name, 32 at a
/// time - so both count here, and neither is sent before the service would
/// take it. A batch not yet due waits for a later pass; a question of the
/// window's is held and asked at the head of one. An hour of three or four
/// batches takes a little over a second since, where it took some 150 ms
/// (measured on 2026-10-16, "Connecting the UI" in `ipc.md`).
#[derive(Debug, Default)]
struct Spaced {
    /// When this connection last had an answer to `sensors.history`.
    pace: Pace,
    /// The window's questions for the hour that came before the pace allowed
    /// them, the oldest first.
    held: VecDeque<Job>,
}

impl Spaced {
    /// The oldest question held, once the pace allows it.
    fn due(&mut self, now: Instant) -> Option<Job> {
        if self.pace.wait(now).is_zero() {
            self.held.pop_front()
        } else {
            None
        }
    }

    /// A question back to be asked now, or `None` where it is a question
    /// for the hour that has to wait: held behind those held already.
    fn hold(&mut self, job: Job, now: Instant) -> Option<Job> {
        if job.method == HISTORY && !self.pace.wait(now).is_zero() {
            self.held.push_back(job);
            None
        } else {
            Some(job)
        }
    }
}

impl Drop for Spaced {
    /// The session ended with questions held: each is told there is no
    /// service, as everything waiting is ([`turn_away`]).
    fn drop(&mut self) {
        for job in self.held.drain(..) {
            let _ = job.reply.send(Err(Failure::of(FailureCode::Unreachable)));
        }
    }
}

/// What the window asked for besides the service's answers, in one pass
/// over its questions.
#[derive(Debug, Default)]
struct Served {
    /// A window asked for the hour again (`HOUR_AGAIN`).
    hour_wanted: bool,
    /// A window handed everything to the BIOS or took it back
    /// ([`REFRESHES_STATUS`]): the status is asked for at once.
    status_wanted: bool,
    /// A window read the stored configuration itself, and it came.
    config_read: bool,
}

/// How long the first read of the configuration waits before it asks again;
/// the wait doubles up to [`ANSWER_WITHIN`] (`RETRY_LONGEST_MS`).
const REREAD_FIRST: Duration = Duration::from_millis(200);

/// The session's first read of the stored configuration, asked again until it
/// is answered, waiting longer each time: quick while the reason is a service
/// asked a moment too early, cheap while the reason is one that keeps
/// refusing.
///
/// A refusal or a question left unanswered is told to the window
/// ([`Sink::unread`]) and the session goes on - frames, status and the
/// window's questions do not hang on the configuration, and the curve editor
/// says why it has none and offers to ask again. A connection that broke ends
/// the session, as everywhere. Only this first read repeats; every later one
/// keeps what is known.
#[derive(Debug)]
struct FirstRead {
    /// When to ask; none once it was answered.
    due: Option<Instant>,
    /// How long the next wait is.
    wait: Duration,
}

impl Default for FirstRead {
    fn default() -> Self {
        Self {
            due: Some(Instant::now()),
            wait: REREAD_FIRST,
        }
    }
}

impl FirstRead {
    /// Asks, where it is due.
    fn read<T: Transport, S: Sink>(
        &mut self,
        client: &mut Client<T>,
        sink: &S,
    ) -> Result<(), FailureCode> {
        if self.due.is_none_or(|due| Instant::now() < due) {
            return Ok(());
        }
        let failure = match client.call::<ConfigResult>("config.get", json!({}), ANSWER_WITHIN) {
            Ok(stored) => {
                sink.profiles(&Profiles::of(&stored));
                self.done();
                return Ok(());
            }
            Err(ClientError::Refused(error)) => Failure::refused(error),
            Err(ClientError::Timeout(_)) => Failure::of(FailureCode::Timeout),
            Err(other) => return Err(code_of(other)),
        };
        sink.unread(&failure);
        self.due = Instant::now().checked_add(self.wait);
        self.wait = (self.wait * 2).min(ANSWER_WITHIN);
        Ok(())
    }

    /// Nothing more to ask for.
    fn done(&mut self) {
        self.due = None;
    }
}

/// The methods after which the status is asked for at once rather than at
/// its next turn: what they did is said by the status (`holding`), and the
/// window does not wait to say what it has just done.
const REFRESHES_STATUS: [&str; 2] = ["controls.release_all", "controls.resume"];

/// The method a window asks the bridge - not the service - for the hour
/// again with. Not a method of the protocol, and never sent on.
pub const HOUR_AGAIN: &str = "host.hour_again";

/// What the sensors read before this window existed, fetched a batch at a
/// time (ADR-0156).
///
/// Once per layout and when a window asks, rather than per chart: the window
/// is closed most of the time, so the hour that matters is the one the
/// service kept, and fetching it again for every line a person looks at would
/// ask for the same numbers over and over.
///
/// **A batch at a time, between the window's questions.** It used to be
/// fetched whole before the loop that answers the window and passes the
/// frames on, and a start then waited for all of it before the first reading:
/// on 2026-10-15 longer than the three seconds of the start screen. Now the
/// loop asks for one batch per pass, after the window's questions, and does
/// not wait for notifications while batches remain.
///
/// # Several requests, one answer
///
/// More sensors are wanted than one request may name, so the list is asked
/// for in batches. The interface is handed one answer all the same: it takes
/// a primed hour as a whole and replaces what it has with it (`primed`), so
/// two answers would mean the second wiping the first.
///
/// The batches after the first are pinned to the window the first one
/// returned. Without that a cycle ticking between two requests would give
/// them timestamp columns of different lengths, and series that do not share
/// one column of time cannot be put in one answer - which is the whole point
/// of storing the timestamps once (`history.rs`). Between two batches more
/// now happens - the window's questions, the frames - and the pinning holds
/// all the same: a later batch is asked for the first one's window, whenever
/// it is asked.
#[derive(Debug)]
struct Fetching {
    /// The sensors, in batches the service answers in one request.
    batches: Vec<Vec<String>>,
    /// The next batch to ask for.
    next: usize,
    /// What the batches so far gave, laid against the first one's moments.
    past: Option<HistoryResult>,
    /// When the fetch began, for the log.
    began: Instant,
}

impl Fetching {
    /// The hour of `layout`, the watched sensors first; nothing where no
    /// sensor has one.
    fn of(layout: &Layout, watched: &[String]) -> Option<Self> {
        let batches: Vec<Vec<String>> = history_ids(layout, watched)
            .chunks(HISTORY_PER_REQUEST)
            .map(|batch| batch.iter().map(|&id| id.to_owned()).collect())
            .collect();
        (!batches.is_empty()).then(|| Self {
            batches,
            next: 0,
            past: None,
            began: Instant::now(),
        })
    }

    /// Asks for one batch where `pace` allows one, and for nothing where it
    /// does not yet ([`Spaced`]); `true` once the hour is whole and handed to
    /// the window.
    fn step<T: Transport, S: Sink>(
        &mut self,
        client: &mut Client<T>,
        sink: &S,
        pace: &mut Pace,
    ) -> Result<bool, FailureCode> {
        let Some(batch) = self.batches.get(self.next) else {
            return Ok(true);
        };
        if !pace.wait(Instant::now()).is_zero() {
            return Ok(false);
        }
        self.next += 1;
        let asked = Instant::now();
        match self.past.as_mut() {
            None => {
                let first =
                    client.call::<HistoryResult>(HISTORY, json!({ "ids": batch }), ANSWER_WITHIN);
                pace.asked(Instant::now());
                let first = first.map_err(code_of)?;
                // An empty window means the service has recorded nothing
                // yet; then there is no window to pin the others to and
                // nothing they could add.
                if first.t.is_empty() {
                    self.next = self.batches.len();
                }
                self.past = Some(first);
            }
            Some(past) => {
                let (Some(&from), Some(&to)) = (past.t.first(), past.t.last()) else {
                    // Not reached: an empty first batch ends the fetch above.
                    self.next = self.batches.len();
                    return Ok(self.finish(sink));
                };
                let more = client.call::<HistoryResult>(
                    HISTORY,
                    json!({ "ids": batch, "from": from, "to": to }),
                    ANSWER_WITHIN,
                );
                pace.asked(Instant::now());
                let more = more.map_err(code_of)?;
                // Laid against the first batch's moments rather than assumed to
                // match them.
                //
                // This dropped a batch whose column of time was not identical, on the
                // grounds that filing readings under the wrong moments is worse than
                // having none. The first half of that is true; the conclusion was
                // not, because the columns hardly ever match. The service records a
                // cycle a second and keeps an hour, so once that hour is full every
                // cycle also drops its oldest sample - and the `from` the later
                // batches are pinned to is then a moment the record no longer holds.
                // One timestamp fewer, and the batch went in the bin.
                //
                // What that cost was not subtle. The sensors are asked for in the
                // layout's order, so the second batch is where the clocks and the
                // loads are; their tiles drew a line for the few minutes since the
                // window opened and nothing for the hour before it, while the voltage
                // and the power sat in the first batch and looked fine.
                if more.t == past.t && more.minutes == past.minutes {
                    past.series.extend(more.series);
                } else {
                    for series in more.series {
                        past.series.push(laid_against(
                            (&past.t, &past.minutes),
                            (&more.t, &more.minutes),
                            series,
                        ));
                    }
                }
            }
        }
        // What one batch holds the loop for: the window's questions and the
        // frames wait this long, once per batch.
        tracing::debug!(
            batch = self.next,
            elapsed_ms = asked.elapsed().as_millis(),
            "a batch of the hour"
        );
        if self.next < self.batches.len() {
            return Ok(false);
        }
        Ok(self.finish(sink))
    }

    /// Hands the whole hour to the window; always `true`.
    fn finish<S: Sink>(&mut self, sink: &S) -> bool {
        if let Some(past) = self.past.take() {
            tracing::info!(
                elapsed_ms = self.began.elapsed().as_millis(),
                batches = self.batches.len(),
                moments = past.t.len(),
                "the hour fetched"
            );
            sink.history(&past);
        }
        true
    }
}

/// The whole hour at once: [`Fetching`] asked until it is done. What the
/// tests of the batches ask; the session goes a batch at a time.
#[cfg(test)]
fn fetch_history<T: Transport, S: Sink>(
    client: &mut Client<T>,
    layout: &Layout,
    watched: &[String],
    sink: &S,
) -> Result<(), FailureCode> {
    let Some(mut hour) = Fetching::of(layout, watched) else {
        return Ok(());
    };
    let mut pace = Pace::new();
    while !hour.step(client, sink, &mut pace)? {
        std::thread::sleep(pace.wait(Instant::now()));
    }
    Ok(())
}

/// One batch's readings, laid against another batch's moments.
///
/// Both columns of time run oldest first and hold whole seconds of the same
/// record, so one pass through each finds every moment they share. A moment
/// the batch has no reading for becomes a gap rather than a nought, which is
/// the same rule the record itself follows.
///
/// The two differ by a sample or two at the ends, never in the middle: the
/// service trims its oldest and appends its newest between two requests.
/// This does not rely on that, though - it matches on the moment itself, so
/// a batch that overlaps only in part still contributes the part it has.
fn laid_against(
    (moments, minutes): (&[u64], &[u64]),
    (theirs, their_minutes): (&[u64], &[u64]),
    series: HistorySeries,
) -> HistorySeries {
    // A moment the batch has no reading for is `NaN`, which is how this
    // record says "nothing was measured" - on the wire it becomes `null`, and
    // the interface draws a gap for it. A minute it has nothing for, likewise
    // (ADR-0056).
    let values = laid(moments, theirs, &series.values, f32::NAN);
    let coarse = laid(minutes, their_minutes, &series.coarse, (None, None, None));
    HistorySeries {
        id: series.id,
        values,
        coarse,
    }
}

/// `values`, one per entry of `theirs`, laid against `moments`: the value of
/// the same moment where there is one, `gap` where there is none.
fn laid<T: Copy>(moments: &[u64], theirs: &[u64], values: &[T], gap: T) -> Vec<T> {
    let mut at = 0usize;
    moments
        .iter()
        .map(|moment| {
            while at < theirs.len() && theirs[at] < *moment {
                at += 1;
            }
            if theirs.get(at) == Some(moment) {
                values.get(at).copied().unwrap_or(gap)
            } else {
                gap
            }
        })
        .collect()
}

/// The sensors the emergency rule watches, everything the processor's page
/// draws over the hour (ADR-0020, ADR-0049), everything the page of each
/// graphics adapter draws over it (ADR-0024, ADR-0134), and what the
/// memory's page draws (ADR-0032).
///
/// Their history is asked for before any other. The processor and the
/// graphics are the last backends to be enumerated, so on a board with many
/// sensors they would otherwise fall behind the cut of [`HISTORY_IDS`] - and
/// their pages and the rule are what a person looks at when the fans are
/// loud.
///
/// The memory's three are named rather than looked up: `system.info` says
/// nothing about the memory, because the service reads one and names it the
/// same way on every machine. A machine whose service has none asks for
/// three identifiers its layout does not hold, and [`history_ids`] drops
/// them - which is why they are named last.
///
/// **This list decides what the service is asked for first.** The record
/// keeps a column for every sensor of the layout (`charts/history.rs`), so a
/// sensor not named here has an hour that begins when the window opened on a
/// machine with more sensors than [`HISTORY_IDS`], and nothing named here is
/// thrown away.
///
/// **What it comes to, measured on 2026-10-11** on the machine ADR-0134 was
/// decided on - sixteen cores, the graphics in the processor with twelve
/// engines, one drive, no board chip: the layout has 110 sensors, and this
/// list named 72 of them before the graphics' page drew more than two
/// readings over the hour and names 86 since (the test
/// `a_sixteen_core_machine_with_graphics_in_it_is_watched_within_the_budget`
/// holds the two counts for a machine of that shape). Both are under
/// [`HISTORY_IDS`], and so is the layout itself, so on that machine every
/// sensor's hour was asked for before and is now: the number did not have to
/// move, and the event the window is handed weighs what it weighed.
fn watched(info: &SystemInfo, layout: &Layout) -> Vec<String> {
    let mut ids: Vec<String> = info
        .emergency
        .iter()
        .flat_map(|rule| rule.sources.iter().cloned())
        .collect();
    // The processor's page shows a span behind every bar - where that
    // measurement has been over the hour - so each of its series needs the
    // hour and not only the current reading. Three measurements per core
    // means this is the longest list here by far: forty-eight series on a
    // sixteen core machine, which is why [`HISTORY_IDS`] is no longer the
    // size of one request.
    let processor = info.processor.iter().flat_map(|processor| {
        std::iter::once(processor.sensor.clone())
            .chain(processor.power.clone())
            .chain(processor.cores.iter().cloned())
            .chain(processor.chiplets.iter().cloned())
            .chain(processor.clocks.iter().cloned())
            .chain(processor.loads.iter().cloned())
            .chain(processor.voltages.iter().cloned())
            // Each core's power on AMD, whose group takes the temperature's
            // place on the processor's page there (ADR-0183).
            .chain(processor.powers.iter().cloned())
            // The NPU's load, which the processor's page draws over the hour
            // (ADR-0215).
            .chain(processor.npu.clone())
    });
    // Everything the adapter's page draws over the hour (ADR-0134): the
    // readings of the row under its head, each with the hour behind its
    // figure, both amounts of memory and every engine, whose bars carry the
    // span of the hour as the cores' do. Until 2026-10-11 it was the first
    // two of these.
    //
    // First the one reading the adapter is built round: a card's temperature,
    // the processor's graphics' load, each where it has it - the rule of
    // 2026-10-17, when an NVIDIA card gained a load (ADR-0161), and
    // `graphics_headline_of` keeps it for the window. Then the power, so that
    // the two the page had before are the last to fall behind a cut. The load
    // and the temperature are named again further down for an adapter that
    // has both; whichever was the first already, the loop below drops the
    // second.
    //
    // The speed of a card's fan since 2026-10-11, after the temperature: it
    // is a field of that row again, and a field draws its hour behind its
    // figure. For the few hours it was a row among the adapter's other
    // sensors nothing of it was asked for here.
    //
    // Not the voltage: the page reads it off as a number and draws nothing
    // of it over the hour. Not the amount of shared memory there is either -
    // it is the scale of a bar, read in the frame the bar is drawn from.
    let graphics = info.graphics.iter().flat_map(|graphics| {
        let sensors = &graphics.sensors;
        let headline = if !graphics.integrated && sensors.temperature.is_some() {
            sensors.temperature.clone()
        } else {
            sensors
                .total
                .clone()
                .or_else(|| sensors.temperature.clone())
        };
        headline
            .into_iter()
            .chain(sensors.total.clone())
            .chain(sensors.power.clone())
            .chain(sensors.clock.clone())
            .chain(sensors.temperature.clone())
            .chain(sensors.fan_speed.clone())
            .chain(sensors.shared_used.clone())
            .chain(sensors.dedicated_used.clone())
            .chain(sensors.engines.iter().cloned())
    });
    // What the memory's page draws over the hour: what programs and the
    // cache hold, and what Windows has promised (ADR-0032). In bytes, not in
    // percent - the page's chart puts them on one axis, and two percentages
    // of different wholes do not share one.
    let memory = [
        "memory/0/data/used",
        "memory/0/data/standby",
        "memory/0/data/commit-used",
    ]
    .into_iter()
    .map(str::to_owned);
    // Every drive's temperature, which its card draws over the hour, and
    // since 2026-10-27 its activity, drawn the same way where Windows counts
    // the drive (ADR-0216). How many drives a machine has is not in
    // `system.info`, so they come from the layout: every backend names them
    // the same way (ADR-0033). In the layout's order, which puts a drive's
    // temperature before its activity - the order the window keeps too.
    let drives = layout
        .sensors
        .iter()
        .filter(|sensor| {
            sensor.id.starts_with("storage/")
                && (sensor.id.ends_with("/temp/composite") || sensor.id.ends_with("/load/activity"))
        })
        .map(|sensor| sensor.id.clone());
    // A wireless interface's signal, which its card draws over the hour
    // under its figure (ADR-0157); from the layout as well, which is where a
    // wireless interface is known. The window watches the same.
    let signals = layout
        .sensors
        .iter()
        .filter(|sensor| sensor.id.starts_with("network/") && sensor.id.ends_with("/signal"))
        .map(|sensor| sensor.id.clone());
    // A battery's charge level and rate, which its page draws over the hour
    // (ADR-0186); from the layout, where a relative battery has no rate. The
    // window watches the same (`watched`).
    let batteries = layout
        .sensors
        .iter()
        .filter(|sensor| {
            sensor.id.starts_with("battery/")
                && (sensor.id.ends_with("/level/charge") || sensor.id.ends_with("/power/rate"))
        })
        .map(|sensor| sensor.id.clone());
    // The board chip's temperatures, fans, voltages and outputs, last: the
    // window judges by their hour which of them cannot be right - an input
    // with no thermistor, a header with no fan - and the outputs say whether
    // a header was driven (ADR-0159; `doubt_of`).
    let board = layout
        .sensors
        .iter()
        .filter(|sensor| {
            sensor.id.starts_with("lpc/")
                && (matches!(sensor.kind.as_str(), "temperature" | "speed" | "voltage")
                    || sensor.id.contains("/pwm/"))
        })
        .map(|sensor| sensor.id.clone());
    for id in processor
        .chain(graphics)
        .chain(memory)
        .chain(drives)
        .chain(signals)
        .chain(batteries)
        .chain(board)
    {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// The sensors a history request names: the `watched` ones the layout has,
/// in `watched`'s order, then the rest in the layout's order,
/// [`HISTORY_IDS`] in all.
///
/// In `watched`'s order since 2026-10-17, when the board chip's sensors were
/// added at its end (ADR-0159): in the layout's order they stand before the
/// processor's, and on a crowded board the processor's hour would fall
/// behind the cut.
fn history_ids<'a>(layout: &'a Layout, watched: &[String]) -> Vec<&'a str> {
    let first = watched
        .iter()
        .filter_map(|id| layout.sensors.iter().find(|sensor| sensor.id == *id));
    let rest = layout
        .sensors
        .iter()
        .filter(|sensor| !watched.contains(&sensor.id));
    first
        .chain(rest)
        .take(HISTORY_IDS)
        .map(|sensor| sensor.id.as_str())
        .collect()
}

/// Asks which profiles there are and which is in force.
fn fetch_profiles<T: Transport, S: Sink>(
    client: &mut Client<T>,
    sink: &S,
) -> Result<(), FailureCode> {
    let stored: ConfigResult = client
        .call("config.get", json!({}), ANSWER_WITHIN)
        .map_err(code_of)?;
    sink.profiles(&Profiles::of(&stored));
    Ok(())
}

/// Turns a failure into the language-neutral code the interface translates.
fn code_of(error: ClientError) -> FailureCode {
    match error {
        ClientError::Timeout(_) => FailureCode::Timeout,
        ClientError::Transport(_) => FailureCode::Unreachable,
        ClientError::Refused(refusal) => FailureCode::of_service(&refusal.message),
        ClientError::Protocol(_) => FailureCode::ProtocolError,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hwcockpit_ipc::{Id, Notification, Response};
    use hwcockpit_ipc::{PROTOCOL_VERSION, encode};
    use std::collections::VecDeque;
    use std::sync::mpsc::{Sender, channel};

    /// Every name the service refuses with is a code of the list, so the
    /// window's test for it is one the type allows. Read from the service's
    /// source: a refusal added there and not here fails this.
    #[test]
    fn every_refusal_of_the_service_is_a_code_of_the_window() {
        fn sources(folder: &std::path::Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(folder)
                .expect("the service's source")
                .flatten()
            {
                let path = entry.path();
                if path.is_dir() {
                    sources(&path, found);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    found.push(std::fs::read_to_string(&path).expect("a source file"));
                }
            }
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../hwcockpitd/src");
        let mut texts = Vec::new();
        sources(&folder, &mut texts);

        let mut names = Vec::new();
        for text in &texts {
            // `RpcError::new(code::BUSY, "busy")`, on one line or on three.
            for chunk in text.split("RpcError::").skip(1) {
                let Some((head, tail)) = chunk.split_once("code::") else {
                    continue;
                };
                let Some((between, rest)) = tail.split_once('"') else {
                    continue;
                };
                // Only the call's own name, not a string further on.
                if head.contains(';') || between.contains(')') {
                    continue;
                }
                let Some((name, _)) = rest.split_once('"') else {
                    continue;
                };
                names.push(name.to_owned());
            }
        }
        names.sort();
        names.dedup();
        assert!(names.len() > 10, "{names:?}");
        for name in &names {
            let code = FailureCode::of_service(name);
            assert_ne!(code, FailureCode::Unknown, "{name}");
            assert_eq!(code.to_string(), *name);
        }
        assert_eq!(
            FailureCode::of_service("a_code_from_later"),
            FailureCode::Unknown
        );
    }

    /// A transport that answers from a script.
    struct Script {
        queued: Mutex<VecDeque<Vec<u8>>>,
    }

    impl Script {
        fn with(messages: Vec<Vec<u8>>) -> Self {
            Self {
                queued: Mutex::new(messages.into()),
            }
        }
    }

    impl Transport for Script {
        fn send(&self, _bytes: &[u8]) -> Result<(), std::io::Error> {
            Ok(())
        }

        fn receive(&mut self, out: &mut Vec<u8>) -> Result<usize, std::io::Error> {
            match self
                .queued
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .pop_front()
            {
                Some(frame) => {
                    out.extend_from_slice(&frame);
                    Ok(frame.len())
                }
                // Nothing left to say, and the service has gone.
                None => Err(std::io::Error::other("closed")),
            }
        }
    }

    /// Hands one prepared transport out and then refuses.
    struct Once(Option<Script>);

    impl Connector for Once {
        type Channel = Script;

        fn connect(&mut self) -> Result<Self::Channel, FailureCode> {
            self.0.take().ok_or(FailureCode::Unreachable)
        }
    }

    /// What the window was told.
    #[derive(Debug)]
    enum Told {
        Connection(Connection),
        Layout(Layout),
        Frame(Frame),
        History(HistoryResult),
        ConfigChanged(ConfigChanged),
        Calibration(CalibrationProgress),
        Identify(IdentifyProgress),
        Profiles(Profiles),
        ConsentRequested(hwcockpit_ipc::ConsentRequest),
        Unread(Failure),
        StoredHere(u64),
    }

    struct Recorder(Sender<Told>);

    impl Sink for Recorder {
        fn connection(&self, connection: &Connection) {
            let _ = self.0.send(Told::Connection(connection.clone()));
        }
        // Not recorded: what these tests read is the order of what the window
        // is sent, and the window is sent neither. `the_tray_hears_the_info_and_every_status`
        // has a sink of its own for them.
        fn info(&self, _info: &SystemInfo) {}
        fn status(&self, _status: &SystemStatus) {}
        fn layout(&self, layout: &Layout) {
            let _ = self.0.send(Told::Layout(layout.clone()));
        }
        fn frame(&self, frame: &Frame) {
            let _ = self.0.send(Told::Frame(frame.clone()));
        }
        fn history(&self, history: &HistoryResult) {
            let _ = self.0.send(Told::History(history.clone()));
        }
        fn config_changed(&self, changed: &ConfigChanged) {
            let _ = self.0.send(Told::ConfigChanged(changed.clone()));
        }
        fn calibration(&self, progress: &CalibrationProgress) {
            let _ = self.0.send(Told::Calibration(progress.clone()));
        }
        fn identify(&self, progress: &IdentifyProgress) {
            let _ = self.0.send(Told::Identify(progress.clone()));
        }

        fn proof(&self, _progress: &hwcockpit_ipc::ProofProgress) {}
        fn consent_requested(&self, request: &hwcockpit_ipc::ConsentRequest) {
            let _ = self.0.send(Told::ConsentRequested(request.clone()));
        }
        fn profiles(&self, profiles: &Profiles) {
            let _ = self.0.send(Told::Profiles(profiles.clone()));
        }
        fn unread(&self, failure: &Failure) {
            let _ = self.0.send(Told::Unread(failure.clone()));
        }
        fn stored_here(&self, revision: u64) {
            let _ = self.0.send(Told::StoredHere(revision));
        }
    }

    /// "asks again until there is one" and "waits longer each time rather
    /// than asking in a loop": the first read of the configuration, refused,
    /// is told to the window and asked again after a wait that doubles up to
    /// the longest a question may take; an answer ends it.
    #[test]
    fn the_first_read_is_asked_again_after_a_wait_that_grows() {
        let refused = || RpcError::with_data(-32001, "unauthorized", json!(null));
        let mut client = Client::new(Script::with(vec![
            framed(&Response::failed(Some(Id::Number(1)), refused())),
            framed(&Response::failed(Some(Id::Number(2)), refused())),
            answer(3, a_config(3)),
        ]));
        let (sender, told) = channel();
        let sink = Recorder(sender);
        let mut first = FirstRead::default();
        let asked = Instant::now();
        first.read(&mut client, &sink).expect("the session goes on");
        assert!(matches!(
            told.try_recv(),
            Ok(Told::Unread(failure)) if failure.code == FailureCode::Unauthorized
        ));
        let due = first.due.expect("asked again");
        assert!(due >= asked + REREAD_FIRST);
        assert_eq!(first.wait, REREAD_FIRST * 2);
        // Not before it is due.
        first.read(&mut client, &sink).expect("nothing asked");
        assert!(told.try_recv().is_err());
        first.due = Some(Instant::now());
        first.read(&mut client, &sink).expect("asked again");
        assert!(matches!(told.try_recv(), Ok(Told::Unread(_))));
        assert_eq!(first.wait, REREAD_FIRST * 4);
        // The wait stops growing at its longest.
        for _ in 0..10 {
            first.wait = (first.wait * 2).min(ANSWER_WITHIN);
        }
        assert_eq!(first.wait, ANSWER_WITHIN);
        first.due = Some(Instant::now());
        first.read(&mut client, &sink).expect("answered");
        assert!(
            matches!(told.try_recv(), Ok(Told::Profiles(profiles)) if profiles.stored.is_some())
        );
        assert_eq!(first.due, None, "nothing more to ask");
    }

    /// The curve editor's "Neu laden" reads the configuration through the
    /// window's desk; what it read reaches every page as the first read
    /// would have.
    #[test]
    fn a_configuration_the_window_read_reaches_every_page() {
        let script = Script::with(vec![
            answer(1, a_greeting()),
            answer(2, an_info()),
            answer(3, a_layout(1)),
            framed(&Response::failed(
                Some(Id::Number(4)),
                RpcError::with_data(-32001, "unauthorized", json!(null)),
            )),
            answer(5, a_config(8)),
        ]);
        let (desk, jobs) = hatch();
        let (reply, answered) = sync_channel(1);
        desk.0
            .send(Job {
                method: "config.get".to_owned(),
                params: json!({}),
                reply,
                deadline: Instant::now() + Duration::from_secs(60),
            })
            .expect("the queue takes it");
        let (sender, told) = channel();
        let _ = session(
            &mut Once(Some(script)),
            &Recorder(sender),
            &Shared::new(),
            &jobs,
        );
        assert!(answered.recv().expect("an answer").is_ok());
        let told: Vec<Told> = told.try_iter().collect();
        assert!(told.iter().any(|one| matches!(one, Told::Unread(_))));
        assert!(told.iter().any(
            |one| matches!(one, Told::Profiles(profiles) if profiles.stored.as_ref().is_some_and(|stored| stored.0.revision == 8))
        ));
    }

    fn a_greeting() -> Value {
        json!({
            "protocol": PROTOCOL_VERSION,
            "server": "0.1.0",
            "user": r"PC\Bediener",
            "rights": ["read", "operate"]
        })
    }

    fn an_info() -> Value {
        json!({
            "service": "0.1.0",
            "protocol": PROTOCOL_VERSION,
            "driver": { "usable": true },
            "chips": [],
            "warnings": []
        })
    }

    /// A queue nobody put anything in.
    ///
    /// The sender is dropped straight away, which is exactly the state of a
    /// bridge whose window has gone: there is nothing to serve and never will
    /// be.
    fn nothing_asked() -> Receiver<Job> {
        channel().1
    }

    fn framed<T: Serialize>(message: &T) -> Vec<u8> {
        encode(&serde_json::to_vec(message).expect("serialise")).expect("encode")
    }

    fn answer(id: i64, result: Value) -> Vec<u8> {
        framed(&Response::ok(Some(Id::Number(id)), result))
    }

    /// A stored configuration with two profiles, the second in force.
    fn a_config(revision: u64) -> Value {
        json!({
            "revision": revision,
            "config": {
                "schema_version": 1,
                "revision": revision,
                "general": { "cycle_ms": 1000, "history_minutes": 60 },
                "curves": [],
                "controls": {},
                "profiles": [
                    { "id": "leise", "name": "Leise", "assignments": {} },
                    { "id": "leistung", "name": "Leistung", "assignments": {} }
                ],
                "active_profile": "leistung"
            }
        })
    }

    fn a_history() -> Value {
        json!({
            "t": [1000, 2000],
            "series": [{ "id": "mock/board/temp/1", "values": [40.0, null] }]
        })
    }

    fn a_layout(number: u64) -> Value {
        json!({
            "layout": number,
            "sensors": [{ "id": "mock/board/temp/1", "kind": "temperature", "name": "Mainboard" }],
            "controls": []
        })
    }

    /// A question the window has stopped waiting for is not put to the service:
    /// it was answered "timeout", and doing it afterwards would release fans or
    /// start a calibration nobody is waiting for. Put, it would meet a service
    /// that has gone and say "unreachable".
    #[test]
    fn a_question_nobody_waits_for_is_not_put() {
        let (desk, jobs) = hatch();
        let (reply, answered) = sync_channel(1);
        desk.0
            .try_send(Job {
                method: "controls.release_all".to_owned(),
                params: json!({ "released": true }),
                reply,
                // Already passed by the time the bridge looks.
                deadline: Instant::now(),
            })
            .expect("the queue takes it");
        let mut client = Client::new(Script::with(Vec::new()));

        assert!(
            serve_the_window(
                &mut client,
                &jobs,
                &Recorder(channel().0),
                &Shared::new(),
                &Err,
                &mut Spaced::default(),
            )
            .is_ok()
        );
        let failure = answered.recv().expect("an answer").expect_err("not put");
        assert_eq!(failure.code, FailureCode::Timeout);
    }

    /// A report has longer than a lookup, and a full queue says so at once.
    #[test]
    fn a_report_may_take_longer_and_a_full_queue_answers_at_once() {
        assert!(answer_within("diagnostics.report") > answer_within("system.status"));

        let (desk, _jobs) = hatch();
        for _ in 0..QUEUED_AT_MOST {
            let (reply, _answered) = sync_channel(1);
            desk.0
                .try_send(Job {
                    method: "system.status".to_owned(),
                    params: json!({}),
                    reply,
                    deadline: Instant::now() + Duration::from_secs(60),
                })
                .expect("room in the queue");
        }
        let started = Instant::now();
        let failure = desk
            .ask("system.status", json!({}))
            .expect_err("no room left");
        assert_eq!(failure.code, FailureCode::Timeout);
        assert!(started.elapsed() < Duration::from_secs(1), "it waited");
    }

    /// A question let go unanswered is told "unreachable" at once, as one
    /// put to a closed queue is: the channel its answer comes back on is
    /// gone, and no answer is late. It was "timeout" (decided on
    /// 2026-11-15). A wait that runs out is still a timeout.
    #[test]
    fn a_question_let_go_unanswered_is_unreachable_and_a_late_one_a_timeout() {
        let (desk, jobs) = hatch();
        let bridge = std::thread::spawn(move || {
            // Taken from the queue, and dropped with its answer's channel.
            drop(
                jobs.recv_timeout(Duration::from_secs(10))
                    .expect("the question"),
            );
        });
        let started = Instant::now();
        let failure = desk
            .ask("system.status", json!({}))
            .expect_err("unanswered");
        bridge.join().expect("the bridge");
        assert_eq!(failure.code, FailureCode::Unreachable);
        assert!(
            started.elapsed() < answer_within("system.status"),
            "it waited for the time to run out"
        );

        let (closed, jobs) = hatch();
        drop(jobs);
        let failure = closed
            .ask("system.status", json!({}))
            .expect_err("nobody to ask");
        assert_eq!(failure.code, FailureCode::Unreachable, "as before");

        assert_eq!(
            unanswered(RecvTimeoutError::Timeout).code,
            FailureCode::Timeout
        );
        assert_eq!(
            unanswered(RecvTimeoutError::Disconnected).code,
            FailureCode::Unreachable
        );
    }

    /// A process that answers on the pipe and is not the service.
    fn another_process() -> Unreached {
        Unreached::Untrusted(hwcockpit_platform::pipe::ServerTrust::Other {
            server: 4242,
            service: 7,
            session: 1,
        })
    }

    /// Why the pipe did not lead to the service is said in the window's log
    /// once for each change, not at every try: the same cause again is said
    /// nothing, a new one is said, and a service that is simply not running
    /// is never said (decided on 2026-11-15). The window is told the code
    /// it was told before, every time.
    #[test]
    fn a_cause_at_the_pipe_is_said_once_for_each_change() {
        let refused = Unreached::Unopened("access denied".to_owned());
        let other = another_process();
        let mut heard = Heard::default();
        let mut said = Vec::new();
        let mut try_once =
            |reached: Result<(), Unreached>| heard.told(reached, |cause| said.push(cause.clone()));

        let ends = [
            try_once(Err(Unreached::Absent)),
            try_once(Err(refused.clone())),
            try_once(Err(refused.clone())),
            try_once(Err(refused.clone())),
            try_once(Err(other.clone())),
            try_once(Err(other.clone())),
            try_once(Err(Unreached::Absent)),
            try_once(Err(other.clone())),
            try_once(Ok(())),
            try_once(Err(other.clone())),
        ];

        assert_eq!(
            said,
            vec![refused, other.clone(), other.clone(), other],
            "a refusal once, a new cause, the same after the service was gone, and after a session"
        );
        assert_eq!(
            ends,
            [
                Err(FailureCode::Unreachable),
                Err(FailureCode::Unreachable),
                Err(FailureCode::Unreachable),
                Err(FailureCode::Unreachable),
                Err(FailureCode::ServerUntrusted),
                Err(FailureCode::ServerUntrusted),
                Err(FailureCode::Unreachable),
                Err(FailureCode::ServerUntrusted),
                Ok(()),
                Err(FailureCode::ServerUntrusted),
            ],
            "what the window shows is what it was"
        );
    }

    /// Each cause is the code the window was told before there was one,
    /// and the log's line names what Windows or the check found.
    #[test]
    fn a_cause_at_the_pipe_is_told_to_the_window_as_before() {
        use hwcockpit_platform::pipe::ServerTrust;

        assert_eq!(Unreached::Absent.code(), FailureCode::Unreachable);
        assert_eq!(
            Unreached::Unopened(String::new()).code(),
            FailureCode::Unreachable
        );
        assert_eq!(
            Unreached::Unasked(String::new()).code(),
            FailureCode::Unreachable
        );
        assert_eq!(
            Unreached::Untrusted(ServerTrust::Unverifiable).code(),
            FailureCode::ServerUntrusted
        );
        assert_eq!(another_process().code(), FailureCode::ServerUntrusted);
        assert_eq!(
            another_process().to_string(),
            "the server on the pipe is not the service: process 4242 in session 1 answers, and the service runs as process 7"
        );
        assert_eq!(
            Unreached::Unopened("system call CreateFile failed: denied".to_owned()).to_string(),
            "the pipe could not be opened: system call CreateFile failed: denied"
        );
    }

    /// What the editor does when somebody presses Übernehmen, and what comes
    /// back when the service says no: the refusal reaches the window whole,
    /// with the revision somebody else got there first with, and the session
    /// carries on rather than ending over it.
    #[test]
    fn a_question_from_the_window_is_put_and_its_refusal_comes_back_whole() {
        let script = Script::with(vec![
            answer(1, a_greeting()),
            answer(2, an_info()),
            answer(3, a_layout(1)),
            answer(4, a_config(3)),
            framed(&Response::failed(
                Some(Id::Number(5)),
                RpcError::with_data(-32002, "conflict", json!({ "current_revision": 17 })),
            )),
        ]);

        // Queued before the session starts rather than from a thread beside
        // it: the answer is matched by request identifier, so which call is
        // the fifth must not depend on timing.
        let (desk, jobs) = hatch();
        let (reply, answered) = sync_channel(1);
        let queued = Job {
            method: "config.put".to_owned(),
            params: json!({ "base_revision": 3, "config": {} }),
            reply,
            deadline: Instant::now() + Duration::from_secs(60),
        };
        // Straight onto the queue behind the desk. A test may reach in where
        // a command may not.
        desk.0.send(queued).expect("the queue takes it");
        let (sender, _told) = channel();

        let _ = session(
            &mut Once(Some(script)),
            &Recorder(sender),
            &Shared::new(),
            &jobs,
        );

        let failure = answered
            .recv()
            .expect("an answer")
            .expect_err("the service refused");
        assert_eq!(failure.code, FailureCode::Conflict);
        assert_eq!(failure.data.expect("data")["current_revision"], 17);
    }

    /// ADR-0142: a configuration this window stores is not announced to it
    /// (the service tells every session but the one that made the change),
    /// and what the service says of the emergency rule depends on it. So the
    /// bridge asks the service to describe itself again, and has the answer
    /// in its snapshot **before** the window has its own: the window reads
    /// the description the moment it is told "stored".
    #[test]
    fn a_configuration_this_window_stored_is_followed_by_a_fresh_description() {
        let described = |warnings: Value| {
            let mut info = an_info();
            info["warnings"] = warnings;
            info
        };
        let script = Script::with(vec![
            answer(1, a_greeting()),
            answer(2, described(json!([]))),
            answer(3, a_layout(1)),
            answer(4, a_config(3)),
            answer(5, json!({ "revision": 4 })),
            answer(6, described(json!(["after_the_change"]))),
        ]);

        let (desk, jobs) = hatch();
        let (reply, answered) = sync_channel(1);
        desk.0
            .send(Job {
                method: "config.put".to_owned(),
                params: json!({ "base_revision": 3, "config": {} }),
                reply,
                deadline: Instant::now() + Duration::from_secs(60),
            })
            .expect("the queue takes it");
        let shared = Shared::new();
        let (sender, _told) = channel();

        let _ = session(&mut Once(Some(script)), &Recorder(sender), &shared, &jobs);

        let stored = answered.recv().expect("an answer").expect("stored");
        assert_eq!(stored["revision"], 4);
        assert_eq!(
            shared.snapshot().info.expect("described").warnings,
            ["after_the_change"],
            "the description from after the change"
        );
    }

    /// What the window was told of what is stored and who stored it, in
    /// order: "here 4" for a revision told as this window's, "read 4" for a
    /// configuration read at that revision.
    fn stores_and_reads(told: &Receiver<Told>) -> Vec<String> {
        told.try_iter()
            .filter_map(|one| match one {
                Told::StoredHere(revision) => Some(format!("here {revision}")),
                Told::Profiles(profiles) => profiles
                    .stored
                    .map(|stored| format!("read {}", stored.0.revision)),
                _ => None,
            })
            .collect()
    }

    /// The job of one question of the window, and where its answer lands.
    fn one_job(method: &str, params: Value) -> (Receiver<Job>, Receiver<Result<Value, Failure>>) {
        let (desk, jobs) = hatch();
        let (reply, answered) = sync_channel(1);
        desk.0
            .send(Job {
                method: method.to_owned(),
                params,
                reply,
                deadline: Instant::now() + Duration::from_secs(60),
            })
            .expect("the queue takes it");
        (jobs, answered)
    }

    /// ADR-0243: a configuration this window stores is told as this
    /// window's before it is read back - the curve editor merges it without
    /// saying it was changed elsewhere; the first read is nobody's.
    #[test]
    fn a_configuration_this_window_stored_is_told_as_its_own_before_it_is_read() {
        let script = Script::with(vec![
            answer(1, a_greeting()),
            answer(2, an_info()),
            answer(3, a_layout(1)),
            answer(4, a_config(3)),
            answer(5, json!({ "revision": 4 })),
            answer(6, an_info()),
            answer(7, a_config(4)),
        ]);
        let (jobs, answered) = one_job("config.put", json!({ "base_revision": 3, "config": {} }));
        let (sender, told) = channel();
        let _ = session(
            &mut Once(Some(script)),
            &Recorder(sender),
            &Shared::new(),
            &jobs,
        );
        assert!(answered.recv().expect("an answer").is_ok());
        assert_eq!(stores_and_reads(&told), ["read 3", "here 4", "read 4"]);
    }

    /// ADR-0243: a profile this window puts in force - from the tray, the
    /// overview, the curves' tabs or the palette - is told as this window's
    /// before the `config.changed` the service sends after it brings the
    /// configuration of that revision.
    #[test]
    fn a_profile_this_window_put_in_force_is_told_as_its_own_before_it_is_read() {
        let script = Script::with(vec![
            answer(1, a_greeting()),
            answer(2, an_info()),
            answer(3, a_layout(1)),
            answer(4, a_config(3)),
            answer(5, json!({ "profile": "leise", "revision": 4 })),
            answer(
                6,
                json!({ "regulating": true, "emergency": false, "uptime_s": 5, "cycles": 5 }),
            ),
            answer(7, a_history()),
            framed(&Notification::new(
                "config.changed",
                json!({ "revision": 4 }),
            )),
            answer(8, a_config(4)),
            answer(9, an_info()),
        ]);
        let (jobs, answered) = one_job("profiles.activate", json!({ "profile": "leise" }));
        let (sender, told) = channel();
        let _ = session(
            &mut Once(Some(script)),
            &Recorder(sender),
            &Shared::new(),
            &jobs,
        );
        assert!(answered.recv().expect("an answer").is_ok());
        assert_eq!(stores_and_reads(&told), ["read 3", "here 4", "read 4"]);
    }

    /// ADR-0151: the service says the processor's throttling point moved,
    /// and the bridge asks for the description again - the one the next
    /// snapshot carries and the window is sent.
    #[test]
    fn a_throttling_point_that_moved_is_followed_by_a_fresh_description() {
        let described = |warnings: Value| {
            let mut info = an_info();
            info["warnings"] = warnings;
            info
        };
        let script = Script::with(vec![
            answer(1, a_greeting()),
            answer(2, described(json!([]))),
            answer(3, a_layout(1)),
            answer(4, a_config(3)),
            answer(
                5,
                json!({ "regulating": true, "emergency": false, "uptime_s": 5, "cycles": 5 }),
            ),
            answer(6, a_history()),
            framed(&Notification::new("system.changed", json!({}))),
            answer(7, described(json!(["after_the_move"]))),
        ]);
        let shared = Shared::new();
        let (sender, _told) = channel();

        let _ = session(
            &mut Once(Some(script)),
            &Recorder(sender),
            &shared,
            &nothing_asked(),
        );

        assert_eq!(
            shared.snapshot().info.expect("described").warnings,
            ["after_the_move"],
            "the description from after the move"
        );
    }

    /// A question that stores nothing asks for nothing more: the script has
    /// no second description to give, and the session does not ask for one.
    #[test]
    fn a_question_that_stores_nothing_is_not_followed_by_a_description() {
        let script = Script::with(vec![
            answer(1, a_greeting()),
            answer(2, an_info()),
            answer(3, a_layout(1)),
            answer(4, a_config(3)),
            answer(5, json!({ "revision": 3, "config": {} })),
            // What the session asks next by itself is the status - not a
            // description, which would take this answer and fail on it.
            answer(
                6,
                json!({ "regulating": true, "emergency": false, "uptime_s": 5, "cycles": 5 }),
            ),
            answer(7, a_history()),
        ]);

        let (desk, jobs) = hatch();
        let (reply, answered) = sync_channel(1);
        desk.0
            .send(Job {
                method: "config.get".to_owned(),
                params: json!({}),
                reply,
                deadline: Instant::now() + Duration::from_secs(60),
            })
            .expect("the queue takes it");
        let shared = Shared::new();
        let (sender, _told) = channel();

        let _ = session(&mut Once(Some(script)), &Recorder(sender), &shared, &jobs);

        assert!(answered.recv().expect("an answer").is_ok());
        assert!(
            shared.snapshot().status.is_some(),
            "the sixth answer was read as the status it is"
        );
    }

    /// Somebody else saved something - the command line, or a second window.
    /// The window is told, so an editor holding the old revision can say so
    /// rather than finding out when somebody presses save.
    #[test]
    fn a_change_somebody_else_made_reaches_the_window() {
        let script = Script::with(vec![
            answer(1, a_greeting()),
            answer(2, an_info()),
            answer(3, a_layout(1)),
            answer(4, a_config(3)),
            answer(
                5,
                json!({ "regulating": true, "emergency": false, "uptime_s": 5, "cycles": 5 }),
            ),
            answer(6, a_history()),
            framed(&Notification::new(
                "config.changed",
                json!({ "revision": 18, "by": "PC\\ada" }),
            )),
        ]);

        let (sender, told) = channel();
        let _ = session(
            &mut Once(Some(script)),
            &Recorder(sender),
            &Shared::new(),
            &nothing_asked(),
        );

        let said: Vec<Told> = told.try_iter().collect();
        assert!(
            said.iter().any(|one| matches!(one,
                Told::ConfigChanged(changed) if changed.revision == 18
                    && changed.by.as_deref() == Some("PC\\ada"))),
            "{said:?}"
        );
    }

    /// "asks once for somebody else's change that arrives in order" and "asks
    /// after a reading the window was told to make, although the thresholds
    /// are the same": the change somebody else stored is read, and the
    /// service asked once to describe itself again; the description from
    /// after the change is the one the window has.
    #[test]
    fn a_change_somebody_else_made_is_followed_by_a_fresh_description() {
        let described = |warnings: Value| {
            let mut info = an_info();
            info["warnings"] = warnings;
            info
        };
        let script = Script::with(vec![
            answer(1, a_greeting()),
            answer(2, described(json!([]))),
            answer(3, a_layout(1)),
            answer(4, a_config(3)),
            answer(
                5,
                json!({ "regulating": true, "emergency": false, "uptime_s": 5, "cycles": 5 }),
            ),
            answer(6, a_history()),
            framed(&Notification::new(
                "config.changed",
                json!({ "revision": 18, "by": "PC\\ada" }),
            )),
            answer(7, a_config(18)),
            answer(8, described(json!(["after_the_change"]))),
        ]);
        let shared = Shared::new();
        let (sender, told) = channel();
        let _ = session(
            &mut Once(Some(script)),
            &Recorder(sender),
            &shared,
            &nothing_asked(),
        );
        assert_eq!(
            shared.snapshot().info.expect("described").warnings,
            ["after_the_change"]
        );
        let read: Vec<u64> = told
            .try_iter()
            .filter_map(|one| match one {
                Told::Profiles(profiles) => profiles.stored.map(|stored| stored.0.revision),
                _ => None,
            })
            .collect();
        assert_eq!(read, [3, 18]);
    }

    /// The window keeps what it knows when the service cannot be asked: a
    /// store goes through, the service then refuses to describe itself
    /// again - the window keeps the description and the configuration it
    /// had, is still connected, and is told the store went through.
    #[test]
    fn a_description_that_cannot_be_had_after_a_store_keeps_what_was_known() {
        let script = Script::with(vec![
            answer(1, a_greeting()),
            answer(2, an_info()),
            answer(3, a_layout(1)),
            answer(4, a_config(3)),
            answer(5, json!({ "revision": 4 })),
            framed(&Response::failed(
                Some(Id::Number(6)),
                RpcError::with_data(-32001, "unauthorized", json!(null)),
            )),
        ]);
        let (desk, jobs) = hatch();
        let (reply, answered) = sync_channel(1);
        desk.0
            .send(Job {
                method: "config.put".to_owned(),
                params: json!({ "base_revision": 3, "config": {} }),
                reply,
                deadline: Instant::now() + Duration::from_secs(60),
            })
            .expect("the queue takes it");
        let shared = Shared::new();
        let (sender, told) = channel();
        let _ = session(&mut Once(Some(script)), &Recorder(sender), &shared, &jobs);
        let stored = answered.recv().expect("an answer").expect("stored");
        assert_eq!(stored["revision"], 4);
        assert_eq!(
            shared.snapshot().info.expect("described").warnings,
            Vec::<String>::new()
        );
        let told: Vec<Told> = told.try_iter().collect();
        let read: Vec<u64> = told
            .iter()
            .filter_map(|one| match one {
                Told::Profiles(profiles) => {
                    profiles.stored.as_ref().map(|stored| stored.0.revision)
                }
                _ => None,
            })
            .collect();
        assert_eq!(read, [3], "the copy read before stands: {told:?}");
        assert!(
            told.iter()
                .any(|one| matches!(one, Told::Connection(connection) if connection.connected)),
            "{told:?}"
        );
    }

    /// "asks every few seconds rather than once per cycle": the status is
    /// asked every three seconds (`STATUS_EVERY`), three of the default
    /// cycle's, and within a lease twice over; the frames bring the readings
    /// each cycle without it.
    #[test]
    fn the_status_is_asked_every_few_seconds_and_not_each_cycle() {
        assert_eq!(STATUS_EVERY, Duration::from_secs(3));
        assert_eq!(
            STATUS_EVERY.as_millis(),
            3 * u128::from(hwcockpit_config::DEFAULT_CYCLE_MS)
        );
        assert!(2 * STATUS_EVERY < LEASE);
    }

    /// "what it says about the profiles": "names none when the document
    /// points at a profile it does not have".
    #[test]
    fn no_profile_is_named_where_the_one_in_force_is_not_stored() {
        let stored: ConfigResult = serde_json::from_value(json!({
            "revision": 1,
            "config": {
                "schema_version": 1, "revision": 1,
                "general": { "cycle_ms": 1000, "history_minutes": 60 },
                "curves": [], "controls": {},
                "profiles": [{ "id": "quiet", "name": "Leise", "assignments": {} }],
                "active_profile": "loud"
            }
        }))
        .expect("a configuration");
        assert_eq!(Profiles::of(&stored).active_name(), None);
    }

    /// "what it says about the outputs": a stored configuration naming the
    /// front output with spaces round its name, the second with a name of
    /// spaces only, the third with nothing.
    fn the_outputs() -> Profiles {
        let stored: ConfigResult = serde_json::from_value(json!({
            "revision": 1,
            "config": {
                "schema_version": 1, "revision": 1,
                "general": { "cycle_ms": 1000, "history_minutes": 60 },
                "curves": [], "profiles": [],
                "controls": {
                    "pwm/0": {
                        "name": "  Front  ", "paired_sensor": "fan/0", "role": "case",
                        "calibration": {
                            "start": 30, "stop": 20, "rpm_min": 500, "rpm_max": 1500,
                            "table": [[20, 500], [60, 1000], [100, 1500]]
                        }
                    },
                    "pwm/1": { "name": "   ", "role": "pump" },
                    "pwm/2": {}
                }
            }
        }))
        .expect("a configuration");
        Profiles::of(&stored)
    }

    /// "sorts it into the four tables the lists read": the pairs and the
    /// names here, the roles and the calibrations in the configuration
    /// kept whole, where the pages read them.
    #[test]
    fn the_outputs_are_sorted_into_the_tables_the_lists_read() {
        let profiles = the_outputs();
        assert_eq!(
            profiles.paired,
            std::collections::BTreeMap::from([("pwm/0".to_owned(), "fan/0".to_owned())])
        );
        let stored = profiles.stored.expect("kept whole");
        let controls = &stored.0.config.controls;
        let roles: Vec<(&str, hwcockpit_config::FanRole)> = controls
            .iter()
            .filter_map(|(id, control)| Some((id.as_str(), control.role?)))
            .collect();
        assert_eq!(
            roles,
            [
                ("pwm/0", hwcockpit_config::FanRole::Case),
                ("pwm/1", hwcockpit_config::FanRole::Pump)
            ]
        );
        let measured: Vec<&str> = controls
            .iter()
            .filter(|(_, control)| control.calibration.is_some())
            .map(|(id, _)| id.as_str())
            .collect();
        assert_eq!(measured, ["pwm/0"]);
    }

    /// "takes a name as typed, minus the spaces around it".
    #[test]
    fn a_name_is_taken_as_typed_minus_the_spaces_round_it() {
        assert_eq!(
            the_outputs().control_names.get("pwm/0").map(String::as_str),
            Some("Front")
        );
    }

    /// "treats a blank name as no name at all": the hardware's name stays.
    #[test]
    fn a_blank_name_is_no_name() {
        let profiles = the_outputs();
        assert!(!profiles.control_names.contains_key("pwm/1"));
        assert_eq!(profiles.display_name("pwm/1", "CPU Fan"), "CPU Fan");
    }

    /// "calls an output what somebody called it, else what the hardware
    /// does".
    #[test]
    fn an_output_is_called_what_somebody_called_it_else_the_hardware_s_name() {
        let profiles = the_outputs();
        assert_eq!(profiles.display_name("pwm/0", "SYS Fan 1"), "Front");
        assert_eq!(profiles.display_name("pwm/2", "SYS Fan 3"), "SYS Fan 3");
    }

    /// ADR-0208: rights the service finds again reach the window as the
    /// greeting's did, through the connection it follows.
    #[test]
    fn rights_found_again_reach_the_window() {
        let script = Script::with(vec![
            answer(1, a_greeting()),
            answer(2, an_info()),
            answer(3, a_layout(1)),
            answer(4, a_config(3)),
            answer(
                5,
                json!({ "regulating": true, "emergency": false, "uptime_s": 5, "cycles": 5 }),
            ),
            answer(6, a_history()),
            framed(&Notification::new(
                "session.rights",
                json!({ "rights": ["read"] }),
            )),
        ]);

        let (sender, told) = channel();
        let shared = Shared::new();
        let _ = session(
            &mut Once(Some(script)),
            &Recorder(sender),
            &shared,
            &nothing_asked(),
        );

        let said: Vec<Told> = told.try_iter().collect();
        assert!(
            said.iter().any(|one| matches!(one,
                Told::Connection(connection) if connection.rights == [Right::Read])),
            "{said:?}"
        );
    }

    /// A calibration reaches the window whoever started it - the command
    /// line, another window, or this one - and its result arrives whole.
    #[test]
    fn how_a_calibration_is_going_reaches_the_window() {
        let script = Script::with(vec![
            answer(1, a_greeting()),
            answer(2, an_info()),
            answer(3, a_layout(1)),
            answer(4, a_config(3)),
            answer(
                5,
                json!({ "regulating": true, "emergency": false, "uptime_s": 5, "cycles": 5 }),
            ),
            answer(6, a_history()),
            framed(&Notification::new(
                "calibration.progress",
                json!({
                    "control": "mock/board/control/1",
                    "state": "running",
                    "duty": 95.0,
                    "rpm": 1725.0
                }),
            )),
            framed(&Notification::new(
                "calibration.progress",
                json!({
                    "control": "mock/board/control/1",
                    "state": "done",
                    "result": {
                        "start": 35.0, "stop": 15.0, "rpm_min": 600, "rpm_max": 1800,
                        "table": [[20.0, 600], [100.0, 1800]]
                    }
                }),
            )),
        ]);

        let (sender, told) = channel();
        let _ = session(
            &mut Once(Some(script)),
            &Recorder(sender),
            &Shared::new(),
            &nothing_asked(),
        );

        let progress: Vec<CalibrationProgress> = told
            .try_iter()
            .filter_map(|one| match one {
                Told::Calibration(progress) => Some(progress),
                _ => None,
            })
            .collect();
        assert_eq!(progress.len(), 2, "{progress:?}");
        assert_eq!(progress[0].duty, Some(95.0));
        let result = progress[1].result.as_ref().expect("a result");
        assert_eq!(result.rpm_max, 1800);
        assert_eq!(result.table.len(), 2);
    }

    /// How an identification is going reaches the window as it happens, and
    /// its end with the sensors that followed.
    #[test]
    fn the_progress_of_an_identification_reaches_the_window() {
        let script = Script::with(vec![
            answer(1, a_greeting()),
            answer(2, an_info()),
            answer(3, a_layout(1)),
            answer(4, a_config(3)),
            answer(
                5,
                json!({ "regulating": true, "emergency": false, "uptime_s": 5, "cycles": 5 }),
            ),
            answer(6, a_history()),
            framed(&Notification::new(
                "identify.progress",
                json!({ "control": "mock/board/control/1", "state": "running", "duty": 100.0 }),
            )),
            framed(&Notification::new(
                "identify.progress",
                json!({
                    "control": "mock/board/control/1",
                    "state": "done",
                    "followers": [
                        { "sensor": "mock/board/fan/1", "rpm_high": 1800.0, "rpm_low": 1200.0 }
                    ]
                }),
            )),
        ]);

        let (sender, told) = channel();
        let _ = session(
            &mut Once(Some(script)),
            &Recorder(sender),
            &Shared::new(),
            &nothing_asked(),
        );

        let progress: Vec<IdentifyProgress> = told
            .try_iter()
            .filter_map(|one| match one {
                Told::Identify(progress) => Some(progress),
                _ => None,
            })
            .collect();
        assert_eq!(progress.len(), 2, "{progress:?}");
        assert_eq!(progress[0].duty, Some(100.0));
        let followers = progress[1].followers.as_ref().expect("followers");
        assert_eq!(followers[0].sensor, "mock/board/fan/1");
    }

    /// ADR-0214: a program that asks reaches the window as the service
    /// said it, so that whoever sits there can be asked.
    #[test]
    fn a_program_that_asks_reaches_the_window() {
        let script = Script::with(vec![
            answer(1, a_greeting()),
            answer(2, an_info()),
            answer(3, a_layout(1)),
            answer(4, a_config(3)),
            answer(
                5,
                json!({ "regulating": true, "emergency": false, "uptime_s": 5, "cycles": 5 }),
            ),
            answer(6, a_history()),
            framed(&Notification::new(
                "api.consent_requested",
                json!({ "id": "wasser-bruecke", "name": "Wasser-Brücke",
                        "account": "S-1-5-21-1-2-3-1001", "account_name": "PC\\wasser",
                        "validity_s": 30,
                        "sensors": [{ "id": "wasser-ein", "name": "Wasser ein",
                                      "kind": "temperature" }] }),
            )),
        ]);

        let (sender, told) = channel();
        let _ = session(
            &mut Once(Some(script)),
            &Recorder(sender),
            &Shared::new(),
            &nothing_asked(),
        );

        let asked: Vec<hwcockpit_ipc::ConsentRequest> = told
            .try_iter()
            .filter_map(|one| match one {
                Told::ConsentRequested(request) => Some(request),
                _ => None,
            })
            .collect();
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0].id, "wasser-bruecke");
        assert_eq!(asked[0].account_name, "PC\\wasser");
    }

    /// The tray offers a profile switch without a window, so the bridge has
    /// to know the profiles: on connecting, and again after every change -
    /// including a switch made from that very menu.
    #[test]
    fn the_profiles_reach_the_tray_and_follow_every_change() {
        let script = Script::with(vec![
            answer(1, a_greeting()),
            answer(2, an_info()),
            answer(3, a_layout(1)),
            answer(4, a_config(3)),
            answer(
                5,
                json!({ "regulating": true, "emergency": false, "uptime_s": 5, "cycles": 5 }),
            ),
            answer(6, a_history()),
            framed(&Notification::new(
                "config.changed",
                json!({ "revision": 4, "by": "PC\\Bediener" }),
            )),
            answer(7, {
                let mut changed = a_config(4);
                changed["config"]["active_profile"] = json!("leise");
                changed
            }),
        ]);

        let (sender, told) = channel();
        let _ = session(
            &mut Once(Some(script)),
            &Recorder(sender),
            &Shared::new(),
            &nothing_asked(),
        );

        let profiles: Vec<Profiles> = told
            .try_iter()
            .filter_map(|one| match one {
                Told::Profiles(profiles) => Some(profiles),
                _ => None,
            })
            .collect();
        assert_eq!(profiles.len(), 2, "{profiles:?}");
        assert_eq!(
            profiles[0].all,
            vec![
                ("leise".to_owned(), "Leise".to_owned()),
                ("leistung".to_owned(), "Leistung".to_owned())
            ]
        );
        assert_eq!(profiles[0].active_name(), Some("Leistung"));
        assert_eq!(profiles[1].active.as_deref(), Some("leise"));
    }

    /// Without a connection the menu has nothing to switch between.
    #[test]
    fn a_lost_connection_leaves_no_profiles_behind() {
        let (sender, told) = channel();
        let (_desk, jobs) = hatch();
        // One session that fails at once, then the thread is left behind:
        // `run` never returns, so it gets a detached thread and a moment.
        std::thread::spawn(move || {
            run(Once(None), &Recorder(sender), &Shared::new(), &jobs);
        });
        let first = told
            .recv_timeout(Duration::from_secs(5))
            .expect("the connection is reported");
        assert!(matches!(first, Told::Connection(connection) if !connection.connected));
        let second = told
            .recv_timeout(Duration::from_secs(5))
            .expect("the profiles are reported");
        assert!(matches!(second, Told::Profiles(profiles) if profiles == Profiles::default()));
    }

    /// After a refusal that lasts - another protocol version, a stranger on the
    /// pipe - the wait doubles from two seconds up to a minute; any other end
    /// of a session, a service that is not there among them, waits two seconds
    /// and starts the doubling again.
    #[test]
    fn the_bridge_waits_longer_only_after_a_refusal_that_lasts() {
        let mut retry = Retry::default();
        let waits: Vec<u64> = (0..7)
            .map(|_| retry.after(FailureCode::ProtocolMismatch).as_secs())
            .collect();
        assert_eq!(waits, [2, 4, 8, 16, 32, 60, 60]);
        assert_eq!(retry.after(FailureCode::Unreachable), RETRY_AFTER);
        assert_eq!(retry.after(FailureCode::ServerUntrusted), RETRY_AFTER);
        assert_eq!(
            retry.after(FailureCode::ServerUntrusted),
            Duration::from_secs(4)
        );
        for passing in [
            FailureCode::Unreachable,
            FailureCode::Timeout,
            FailureCode::ProtocolError,
            FailureCode::InternalError,
            FailureCode::Unknown,
        ] {
            let mut retry = Retry::default();
            for _ in 0..3 {
                assert_eq!(retry.after(passing), RETRY_AFTER, "{passing}");
            }
            let _ = retry.after(FailureCode::ProtocolMismatch);
            let _ = retry.after(FailureCode::ProtocolMismatch);
            assert_eq!(retry.after(passing), RETRY_AFTER, "{passing}");
            assert_eq!(retry.after(FailureCode::ProtocolMismatch), RETRY_AFTER);
        }
    }

    /// A question the window puts while the bridge waits for its next try is
    /// answered "no service" at once, however long the wait - not left to run
    /// out of patience and be told "timeout".
    #[test]
    fn a_question_put_while_the_bridge_waits_is_answered_at_once() {
        let (desk, jobs) = hatch();
        // `pause` outlives the test, a detached thread asleep until the
        // process ends once the desk is gone.
        std::thread::spawn(move || pause(&jobs, Duration::from_secs(60)));
        let asked = Instant::now();
        let answer = desk
            .ask("system.status", json!({}))
            .map_err(|failure| failure.code);
        assert_eq!(answer, Err(FailureCode::Unreachable));
        assert!(asked.elapsed() < ANSWER_WITHIN, "{:?}", asked.elapsed());
    }

    #[test]
    fn a_session_greets_subscribes_and_forwards() {
        // The whole conversation the window depends on, without a window.
        let script = Script::with(vec![
            answer(
                1,
                json!({
                    "protocol": PROTOCOL_VERSION,
                    "server": "0.1.0",
                    "user": "PC\\Bediener",
                    "rights": ["read", "operate"]
                }),
            ),
            answer(
                2,
                json!({
                    "service": "0.1.0",
                    "protocol": PROTOCOL_VERSION,
                    "driver": { "usable": true },
                    "chips": [],
                    "warnings": []
                }),
            ),
            answer(3, a_layout(1)),
            answer(4, a_config(3)),
            answer(
                5,
                json!({ "regulating": true, "emergency": false, "uptime_s": 5, "cycles": 5 }),
            ),
            answer(6, a_history()),
            framed(&Notification::new(
                "sensors.frame",
                json!({ "seq": 6, "t": 0, "layout": 1, "s": [47.5], "c": [] }),
            )),
        ]);

        let (sender, told) = channel();
        let shared = Shared::new();
        let result = session(
            &mut Once(Some(script)),
            &Recorder(sender),
            &shared,
            &nothing_asked(),
        );

        assert!(
            result.is_err(),
            "the script runs out, which ends the session"
        );

        let said: Vec<Told> = told.try_iter().collect();
        assert!(
            matches!(&said[0], Told::Connection(connection) if connection.connected
                && connection.user.as_deref() == Some("PC\\Bediener")
                && connection.rights == [Right::Read, Right::Operate]),
            "{:?}",
            said[0]
        );
        assert!(matches!(&said[1], Told::Layout(layout) if layout.layout == 1));
        assert!(matches!(&said[2], Told::Profiles(profiles) if profiles.all.len() == 2));
        // The hour the window missed, after the status and before the first
        // live reading of the one it is present for (ADR-0156).
        assert!(
            matches!(&said[3], Told::History(past) if past.t == [1000, 2000]
                && past.series[0].values[1].is_nan()),
            "{:?}",
            said[3]
        );
        assert!(
            matches!(&said[4], Told::Frame(frame) if frame.seq == 6 && frame.s == [Some(47.5)]),
            "{:?}",
            said[4]
        );

        let snapshot = shared.snapshot();
        assert!(snapshot.connection.connected);
        assert_eq!(snapshot.status.expect("a status").cycles, 5);
    }

    /// What the tray reads its state from, apart from the window's events.
    struct Facts(Sender<String>);

    impl Sink for Facts {
        fn connection(&self, connection: &Connection) {
            let _ = self.0.send(format!("connection {}", connection.connected));
        }
        fn info(&self, info: &SystemInfo) {
            let _ = self.0.send(format!("info {}", info.warnings.join(",")));
        }
        fn status(&self, status: &SystemStatus) {
            let _ = self.0.send(format!("status {}", status.emergency));
        }
        fn layout(&self, _layout: &Layout) {}
        fn frame(&self, _frame: &Frame) {}
        fn history(&self, _history: &HistoryResult) {}
        fn config_changed(&self, _changed: &ConfigChanged) {}
        fn calibration(&self, _progress: &CalibrationProgress) {}
        fn identify(&self, _progress: &IdentifyProgress) {}

        fn proof(&self, _progress: &hwcockpit_ipc::ProofProgress) {}
        fn consent_requested(&self, _request: &hwcockpit_ipc::ConsentRequest) {}
        fn profiles(&self, _profiles: &Profiles) {}
        fn stored_here(&self, _revision: u64) {}
    }

    /// The tray's state needs the warnings of `system.info` and the
    /// emergency of `system.status` (ADR-0106, `standing.rs`) - the info
    /// before the connection is reported, so that the state the connection
    /// brings is read from this session's warnings and not the last one's.
    #[test]
    fn the_tray_hears_the_info_and_every_status() {
        let script = Script::with(vec![
            answer(1, a_greeting()),
            answer(
                2,
                json!({
                    "service": "0.1.0",
                    "protocol": PROTOCOL_VERSION,
                    "driver": { "usable": true },
                    "chips": [],
                    "warnings": ["no_mainboard_chip"]
                }),
            ),
            answer(3, a_layout(1)),
            answer(4, a_config(3)),
            answer(
                5,
                json!({ "regulating": true, "emergency": true, "uptime_s": 5, "cycles": 5 }),
            ),
            answer(6, a_history()),
        ]);

        let (sender, told) = channel();
        let _ = session(
            &mut Once(Some(script)),
            &Facts(sender),
            &Shared::new(),
            &nothing_asked(),
        );

        let said: Vec<String> = told.try_iter().collect();
        assert_eq!(
            said,
            ["info no_mainboard_chip", "connection true", "status true"]
        );
    }

    /// ADR-0139, with a service from before it: its status says "emergency"
    /// whenever the rule holds, also where it regulates nothing and the rule
    /// moves nothing. Neither the tray nor the window is handed that as an
    /// emergency - the status is read as this build means it before either
    /// sees it, the alarm the older service raised for it included.
    #[test]
    fn an_older_service_s_emergency_that_moves_nothing_reaches_nobody_as_one() {
        let script = Script::with(vec![
            answer(1, a_greeting()),
            answer(
                2,
                json!({
                    "service": "0.1.0",
                    "protocol": PROTOCOL_VERSION,
                    "driver": { "usable": true },
                    "chips": [],
                    "warnings": ["no_mainboard_chip"]
                }),
            ),
            answer(3, a_layout(1)),
            answer(4, a_config(3)),
            answer(
                5,
                json!({
                    "regulating": false, "holding": "no_control",
                    "emergency": true, "emergency_state": "active",
                    "uptime_s": 5, "cycles": 5,
                    "alarms": [{ "id": 1, "code": "emergency", "priority": "high",
                                 "state": "active_unacknowledged", "since": 1000 }]
                }),
            ),
            answer(6, a_history()),
        ]);

        let (sender, told) = channel();
        let shared = Shared::new();
        let _ = session(
            &mut Once(Some(script)),
            &Facts(sender),
            &shared,
            &nothing_asked(),
        );

        let said: Vec<String> = told.try_iter().collect();
        assert_eq!(
            said,
            ["info no_mainboard_chip", "connection true", "status false"]
        );
        let status = shared.snapshot().status.expect("a status");
        assert!(!status.emergency, "the window is handed the same");
        assert_eq!(status.alarms, [] as [hwcockpit_ipc::Alarm; 0]);
        assert_eq!(
            status.emergency_state, "active",
            "the rule's state as it came"
        );
        assert!(status.holds_and_moves_nothing());
    }

    #[test]
    fn a_frame_of_another_layout_makes_the_window_ask_again() {
        // Showing those values against the order it has would put the wrong
        // number under the wrong name - which after a wake is exactly what
        // would happen.
        let script = Script::with(vec![
            answer(
                1,
                json!({ "protocol": PROTOCOL_VERSION, "server": "0.1.0", "user": "PC\\Bediener", "rights": [] }),
            ),
            answer(
                2,
                json!({ "service": "0.1.0", "protocol": PROTOCOL_VERSION,
                        "driver": { "usable": false }, "chips": [], "warnings": [] }),
            ),
            answer(3, a_layout(1)),
            answer(4, a_config(3)),
            answer(
                5,
                json!({ "regulating": false, "emergency": false, "uptime_s": 1, "cycles": 1 }),
            ),
            answer(6, a_history()),
            framed(&Notification::new(
                "sensors.frame",
                json!({ "seq": 9, "t": 0, "layout": 2, "s": [1.0, 2.0], "c": [] }),
            )),
            answer(7, a_layout(2)),
            answer(8, a_history()),
        ]);

        let (sender, told) = channel();
        let _ = session(
            &mut Once(Some(script)),
            &Recorder(sender),
            &Shared::new(),
            &nothing_asked(),
        );

        let said: Vec<Told> = told.try_iter().collect();
        let layouts: Vec<u64> = said
            .iter()
            .filter_map(|told| match told {
                Told::Layout(layout) => Some(layout.layout),
                _ => None,
            })
            .collect();
        assert_eq!(
            layouts,
            vec![1, 2],
            "the new order should have been asked for"
        );
        assert!(
            !said.iter().any(|told| matches!(told, Told::Frame(_))),
            "the frame of the unknown layout must not be shown"
        );
    }

    #[test]
    fn a_service_that_is_not_there_is_reported_rather_than_fatal() {
        let mut connector = Once(None);
        let problem = session(
            &mut connector,
            &Recorder(channel().0),
            &Shared::new(),
            &nothing_asked(),
        )
        .expect_err("nothing to connect to");
        assert_eq!(problem, FailureCode::Unreachable);
    }

    /// A board with more sensors than one request may name, and the
    /// processor's temperature enumerated last, as on real hardware.
    /// A watched list without the board chip's sensors, which come last and
    /// are all of them (ADR-0159): the crowded layout's hundred and forty
    /// would bury what the tests below are about. That they are there and
    /// last is `the_board_s_values_are_watched_last`.
    fn beyond_the_board(watched: Vec<String>) -> Vec<String> {
        watched
            .into_iter()
            .filter(|id| !id.starts_with("lpc/"))
            .collect()
    }

    /// The board chip's temperatures, fans, voltages and outputs are watched,
    /// after everything else, and nothing else of it (ADR-0159).
    #[test]
    fn the_board_s_values_are_watched_last() {
        let layout: Layout =
            serde_json::from_value(json!({ "layout": 1, "controls": [], "sensors": [
            { "id": "lpc/nct6779d/temp/0", "kind": "temperature", "name": "SYSTIN" },
            { "id": "lpc/nct6779d/fan/2", "kind": "speed", "name": "Fan 3" },
            { "id": "lpc/nct6779d/volt/12", "kind": "voltage", "name": "VIN2" },
            { "id": "lpc/nct6779d/pwm/2", "kind": "load", "name": "Fan 3 output" },
            { "id": "lpc/nct6779d/other/0", "kind": "count", "name": "Intrusion" },
            { "id": "storage/0/temp/composite", "kind": "temperature", "name": "" }
        ] }))
            .expect("layout");
        let info: SystemInfo = serde_json::from_value(an_info()).expect("info");
        let ids = watched(&info, &layout);
        let board: Vec<&str> = ids
            .iter()
            .map(String::as_str)
            .skip_while(|id| !id.starts_with("lpc/"))
            .collect();
        assert_eq!(
            board,
            [
                "lpc/nct6779d/temp/0",
                "lpc/nct6779d/fan/2",
                "lpc/nct6779d/volt/12",
                "lpc/nct6779d/pwm/2"
            ]
        );
    }

    /// A battery's charge level and rate are watched - its page draws both over
    /// the hour (ADR-0186) - after the wireless signal and before the board,
    /// and nothing else of it; a relative battery offers no rate, so none is
    /// named for it.
    #[test]
    fn a_battery_s_level_and_rate_are_watched() {
        let layout: Layout =
            serde_json::from_value(json!({ "layout": 1, "controls": [], "sensors": [
            { "id": "lpc/nct6779d/temp/0", "kind": "temperature", "name": "SYSTIN" },
            { "id": "battery/0/level/charge", "kind": "level", "name": "Charge Level" },
            { "id": "battery/0/energy/remaining", "kind": "energy", "name": "Remaining Energy" },
            { "id": "battery/0/power/rate", "kind": "power", "name": "Charge Rate" },
            { "id": "battery/0/volt/terminal", "kind": "voltage", "name": "Voltage" },
            { "id": "battery/1/level/charge", "kind": "level", "name": "Charge Level" },
            { "id": "network/1/signal", "kind": "signal", "name": "" }
        ] }))
            .expect("layout");
        let info: SystemInfo = serde_json::from_value(an_info()).expect("info");
        let ids = watched(&info, &layout);
        let after: Vec<&str> = ids
            .iter()
            .map(String::as_str)
            .skip_while(|id| *id != "network/1/signal")
            .collect();
        assert_eq!(
            after,
            [
                "network/1/signal",
                "battery/0/level/charge",
                "battery/0/power/rate",
                "battery/1/level/charge",
                "lpc/nct6779d/temp/0"
            ]
        );
    }

    /// ADR-0216: a drive's activity is watched with its temperature, in the
    /// layout's order, and neither of its rates is - the card draws the
    /// activity over the hour and the rates as figures. The window names the
    /// same.
    #[test]
    fn a_drive_s_activity_is_watched_after_its_temperature() {
        let layout: Layout =
            serde_json::from_value(json!({ "layout": 1, "controls": [], "sensors": [
            { "id": "storage/0/temp/composite", "kind": "temperature", "name": "" },
            { "id": "storage/0/load/life", "kind": "load", "name": "" },
            { "id": "storage/0/load/activity", "kind": "load", "name": "" },
            { "id": "storage/0/throughput/read", "kind": "throughput", "name": "" },
            { "id": "storage/0/throughput/write", "kind": "throughput", "name": "" },
            { "id": "storage/1/load/activity", "kind": "load", "name": "" }
        ] }))
            .expect("layout");
        let info: SystemInfo = serde_json::from_value(an_info()).expect("info");
        let drives: Vec<String> = watched(&info, &layout)
            .into_iter()
            .filter(|id| id.starts_with("storage/"))
            .collect();
        assert_eq!(
            drives,
            [
                "storage/0/temp/composite",
                "storage/0/load/activity",
                "storage/1/load/activity"
            ]
        );
    }

    fn a_crowded_layout() -> Layout {
        let mut sensors: Vec<Value> = (0..140)
            .map(|n| json!({ "id": format!("lpc/nct6798d/temp/{n}"), "kind": "temperature", "name": "" }))
            .collect();
        sensors.push(json!({ "id": "cpu/0/temp/package", "kind": "temperature", "name": "" }));
        sensors
            .push(json!({ "id": "storage/0/temp/composite", "kind": "temperature", "name": "" }));
        sensors.push(json!({ "id": "network/1/signal", "kind": "signal", "name": "" }));
        serde_json::from_value(json!({ "layout": 1, "sensors": sensors, "controls": [] }))
            .expect("layout")
    }

    /// The processor's history is asked for even behind a hundred and
    /// forty others, and first - its page and the emergency rule chart it.
    #[test]
    fn the_rules_source_is_asked_for_first_however_many_sensors_there_are() {
        let info: SystemInfo = serde_json::from_value(json!({
            "service": "0.1.0",
            "protocol": PROTOCOL_VERSION,
            "driver": { "usable": true },
            "chips": [],
            "warnings": [],
            "processor": {
                "vendor": "intel",
                "brand": "Intel(R) Core(TM) Ultra 7 155H",
                "family": 6,
                "model": 170,
                "sensor": "cpu/0/temp/package",
                "reading": "package",
                "module": { "name": "IntelMSR", "release": "0.2.11" }
            },
            "emergency": {
                "sources": ["cpu/0/temp/package"],
                "enter_celsius": 92.0,
                "exit_celsius": 82.0,
                "hold_s": 3.0,
                "basis": "throttle"
            }
        }))
        .expect("info");

        let mut info = info;
        info.graphics.push(hwcockpit_ipc::GraphicsInfo {
            vendor: "intel".to_owned(),
            name: "Intel(R) Arc(TM) Graphics".to_owned(),
            integrated: true,
            pci: None,
            prefix: "gpu/intel/0".to_owned(),
            sensors: hwcockpit_ipc::GraphicsSensors {
                total: Some("gpu/intel/0/load/total".to_owned()),
                engines: Vec::new(),
                shared_used: Some("gpu/intel/0/data/shared-used".to_owned()),
                shared_total: None,
                dedicated_used: None,
                dedicated_total: None,
                power: Some("gpu/intel/0/power/gt".to_owned()),
                fan_speed: None,
                clock: None,
                temperature: None,
                voltage: None,
            },
            power_module: None,
            library: None,
            throttle_celsius: None,
            highest_celsius: None,
        });
        let layout = a_crowded_layout();
        assert_eq!(
            beyond_the_board(watched(&info, &layout)),
            vec![
                "cpu/0/temp/package".to_owned(),
                "gpu/intel/0/load/total".to_owned(),
                "gpu/intel/0/power/gt".to_owned(),
                // The memory the adapter holds is drawn over the hour as
                // well since ADR-0134.
                "gpu/intel/0/data/shared-used".to_owned(),
                "memory/0/data/used".to_owned(),
                "memory/0/data/standby".to_owned(),
                "memory/0/data/commit-used".to_owned(),
                "storage/0/temp/composite".to_owned(),
                "network/1/signal".to_owned(),
            ]
        );
        info.graphics.clear();
        let watched = watched(&info, &layout);
        assert_eq!(
            beyond_the_board(watched.clone()),
            vec![
                "cpu/0/temp/package".to_owned(),
                "memory/0/data/used".to_owned(),
                "memory/0/data/standby".to_owned(),
                "memory/0/data/commit-used".to_owned(),
                "storage/0/temp/composite".to_owned(),
                "network/1/signal".to_owned(),
            ]
        );

        let ids = history_ids(&layout, &watched);
        assert_eq!(ids.len(), HISTORY_IDS);
        assert_eq!(ids[0], "cpu/0/temp/package");
        assert_eq!(
            ids[1], "storage/0/temp/composite",
            "the drive is watched too"
        );
        assert_eq!(ids[2], "network/1/signal", "and the wireless signal");
        assert_eq!(ids[3], "lpc/nct6798d/temp/0");
        assert_eq!(
            ids.iter().filter(|id| **id == "cpu/0/temp/package").count(),
            1,
            "named once"
        );
    }

    /// A graphics adapter with these sensors, as `system.info` describes one.
    fn an_adapter(
        prefix: &str,
        sensors: hwcockpit_ipc::GraphicsSensors,
    ) -> hwcockpit_ipc::GraphicsInfo {
        hwcockpit_ipc::GraphicsInfo {
            vendor: "intel".to_owned(),
            name: "Intel(R) Arc(TM) Graphics".to_owned(),
            integrated: true,
            pci: None,
            prefix: prefix.to_owned(),
            sensors,
            power_module: None,
            library: None,
            throttle_celsius: None,
            highest_celsius: None,
        }
    }

    /// An adapter's page draws more over the hour than the two readings it
    /// drew until 2026-10-11 (ADR-0134): the readings of the row under its
    /// head, both amounts of memory and every engine.
    ///
    /// The speed of a card's fan is one of the readings of that row, so its
    /// hour is asked for as well.
    #[test]
    fn everything_an_adapters_page_draws_over_the_hour_is_watched() {
        let mut info: SystemInfo = serde_json::from_value(an_info()).expect("info");
        info.graphics.push(an_adapter(
            "gpu/intel/0",
            hwcockpit_ipc::GraphicsSensors {
                total: Some("gpu/intel/0/load/total".to_owned()),
                engines: vec![
                    "gpu/intel/0/load/3d".to_owned(),
                    "gpu/intel/0/load/video-decode".to_owned(),
                ],
                shared_used: Some("gpu/intel/0/data/shared-used".to_owned()),
                shared_total: Some("gpu/intel/0/data/shared-total".to_owned()),
                dedicated_used: Some("gpu/intel/0/data/dedicated-used".to_owned()),
                dedicated_total: None,
                power: Some("gpu/intel/0/power/gt".to_owned()),
                fan_speed: None,
                clock: Some("gpu/intel/0/clock/core".to_owned()),
                temperature: Some("gpu/intel/0/temp/core".to_owned()),
                voltage: Some("gpu/intel/0/volt/core".to_owned()),
            },
        ));
        // A card on the bus: degrees and a fan, and no engines to total.
        info.graphics.push(an_adapter(
            "gpu/nvidia/0",
            hwcockpit_ipc::GraphicsSensors {
                total: None,
                engines: Vec::new(),
                shared_used: None,
                shared_total: None,
                dedicated_used: None,
                dedicated_total: None,
                power: None,
                fan_speed: Some("gpu/nvidia/0/fan/0".to_owned()),
                clock: None,
                temperature: Some("gpu/nvidia/0/temp/core".to_owned()),
                voltage: None,
            },
        ));
        let empty: Layout =
            serde_json::from_value(json!({ "layout": 1, "sensors": [], "controls": [] }))
                .expect("layout");

        let watched = watched(&info, &empty);
        let graphics: Vec<&str> = watched
            .iter()
            .map(String::as_str)
            .filter(|id| id.starts_with("gpu/"))
            .collect();
        assert_eq!(
            graphics,
            vec![
                // What the adapter is built round, and its power: the two
                // the page had before, first.
                "gpu/intel/0/load/total",
                "gpu/intel/0/power/gt",
                "gpu/intel/0/clock/core",
                "gpu/intel/0/temp/core",
                "gpu/intel/0/data/shared-used",
                "gpu/intel/0/data/dedicated-used",
                "gpu/intel/0/load/3d",
                "gpu/intel/0/load/video-decode",
                // The card is built round its temperature, which is named
                // once although it is both its headline and its temperature.
                "gpu/nvidia/0/temp/core",
                // And the speed of its fan, the second field of its row.
                "gpu/nvidia/0/fan/0",
            ],
            "neither the scale of the shared memory nor the voltage"
        );
    }

    /// One identifier per core, of one measurement of a sixteen core machine.
    fn per_core(kind: &str) -> Vec<String> {
        (0..16)
            .map(|core| format!("cpu/0/{kind}/core-{core}"))
            .collect()
    }

    /// The twelve engines of the graphics in that machine's processor, in
    /// the driver's order: seven it names and five it does not.
    fn twelve_engines() -> Vec<String> {
        [
            "3d",
            "video-decode",
            "copy",
            "video-processing",
            "video-decode-2",
            "compute",
            "gsc",
            "node-7",
            "node-8",
            "node-9",
            "node-10",
            "node-11",
        ]
        .iter()
        .map(|slug| format!("gpu/intel/0/load/{slug}"))
        .collect()
    }

    /// What `system.info` says on the machine ADR-0134 was decided on:
    /// sixteen cores with four measurements each, and the graphics in the
    /// processor - which reports neither a temperature nor memory of its
    /// own.
    fn a_sixteen_core_machine() -> SystemInfo {
        let mut info: SystemInfo = serde_json::from_value(json!({
            "service": "0.1.0",
            "protocol": PROTOCOL_VERSION,
            "driver": { "usable": true },
            "chips": [],
            "warnings": [],
            "processor": {
                "vendor": "intel",
                "brand": "Intel(R) Core(TM) Ultra 7 155H",
                "family": 6,
                "model": 170,
                "sensor": "cpu/0/temp/package",
                "reading": "package",
                "module": { "name": "IntelMSR", "release": "0.2.11" },
                "power": "cpu/0/power/package",
                "cores": per_core("temp"),
                "clocks": per_core("clock"),
                "loads": per_core("load"),
                "voltages": per_core("volt")
            },
            "emergency": {
                "sources": ["cpu/0/temp/package"],
                "enter_celsius": 92.0,
                "exit_celsius": 82.0,
                "hold_s": 3.0,
                "basis": "throttle"
            }
        }))
        .expect("info");
        info.graphics.push(an_adapter(
            "gpu/intel/0",
            hwcockpit_ipc::GraphicsSensors {
                total: Some("gpu/intel/0/load/total".to_owned()),
                engines: twelve_engines(),
                shared_used: Some("gpu/intel/0/data/shared-used".to_owned()),
                shared_total: Some("gpu/intel/0/data/shared-total".to_owned()),
                dedicated_used: None,
                dedicated_total: None,
                power: Some("gpu/intel/0/power/gt".to_owned()),
                fan_speed: None,
                clock: Some("gpu/intel/0/clock/core".to_owned()),
                temperature: None,
                voltage: None,
            },
        ));
        info
    }

    /// That machine's layout, in the order the service enumerates it: the
    /// processor, the graphics, the memory, the one drive, two network
    /// interfaces - and no board chip.
    fn its_layout() -> Layout {
        let mut ids: Vec<String> = vec![
            "cpu/0/temp/package".to_owned(),
            "cpu/0/power/package".to_owned(),
        ];
        for kind in ["temp", "volt", "clock", "load"] {
            ids.extend(per_core(kind));
        }
        ids.push("gpu/intel/0/load/total".to_owned());
        ids.extend(twelve_engines());
        let rest: [(&str, &[&str]); 5] = [
            (
                "gpu/intel/0",
                &[
                    "data/shared-used",
                    "data/shared-total",
                    "power/gt",
                    "clock/core",
                ],
            ),
            (
                "memory/0",
                &[
                    "data/used",
                    "data/total",
                    "load/used",
                    "data/commit-used",
                    "data/commit-total",
                    "load/commit",
                    "data/standby",
                ],
            ),
            (
                "storage/0",
                &[
                    "temp/composite",
                    "load/life",
                    "load/spare",
                    "data/written",
                    "data/read",
                    "duration/power-on",
                    "count/power-cycles",
                    "count/errors",
                ],
            ),
            (
                "network/0",
                &[
                    "throughput/in",
                    "throughput/out",
                    "data/in",
                    "data/out",
                    "load/in",
                    "load/out",
                ],
            ),
            (
                "network/1",
                &[
                    "throughput/in",
                    "throughput/out",
                    "data/in",
                    "data/out",
                    "load/in",
                    "load/out",
                ],
            ),
        ];
        for (prefix, ends) in rest {
            ids.extend(ends.iter().map(|end| format!("{prefix}/{end}")));
        }
        serde_json::from_value(json!({
            "layout": 1,
            "sensors": ids
                .iter()
                .map(|id| json!({ "id": id, "kind": "temperature", "name": "" }))
                .collect::<Vec<_>>(),
            "controls": [],
        }))
        .expect("layout")
    }

    /// The machine ADR-0134 was decided on, in the shape `hwcockpit sensors`
    /// showed it on 2026-10-11: sixteen cores with four measurements each,
    /// the graphics in the processor with twelve engines, one drive, two
    /// network interfaces and no board chip - 110 sensors.
    ///
    /// The decision left open whether [`HISTORY_IDS`] has to move for the
    /// hour of the graphics' clock, memory and engines, "to be measured, not
    /// assumed". This is the measurement, held: the list was 72 sensors and
    /// is 86, the layout is 110, and the budget is 128 - so on that machine
    /// every sensor's hour is asked for, as it was before.
    #[test]
    fn a_sixteen_core_machine_with_graphics_in_it_is_watched_within_the_budget() {
        let info = a_sixteen_core_machine();
        let layout = its_layout();
        assert_eq!(layout.sensors.len(), 110, "the layout as it was counted");

        let now = watched(&info, &layout);
        assert_eq!(now.len(), 86, "{now:?}");
        let of_the_graphics = now.iter().filter(|id| id.starts_with("gpu/")).count();
        assert_eq!(
            of_the_graphics, 16,
            "the total, the power, the clock, the shared memory and twelve engines"
        );
        // Two of those sixteen were watched before ADR-0134: 72 then.
        assert_eq!(now.len() - (of_the_graphics - 2), 72);
        assert!(now.len() <= HISTORY_IDS, "{} watched", now.len());

        // And nothing of the layout falls behind the cut, watched or not.
        let asked = history_ids(&layout, &now);
        assert_eq!(asked.len(), 110);
        assert!(
            now.iter().all(|id| asked.contains(&id.as_str())),
            "every watched sensor is asked for"
        );
    }

    /// Each core's power on AMD is watched (ADR-0183): its group takes the
    /// temperature's place on the processor's page there, and its bars carry
    /// the hour as every group's do. After the voltages.
    #[test]
    fn an_amd_processors_power_per_core_is_watched() {
        let info: SystemInfo = serde_json::from_value(json!({
            "service": "0.1.0",
            "protocol": PROTOCOL_VERSION,
            "driver": { "usable": true },
            "chips": [],
            "warnings": [],
            "processor": {
                "vendor": "amd",
                "brand": "AMD Ryzen 5 3600 6-Core Processor",
                "family": 23,
                "model": 113,
                "sensor": "cpu/0/temp/tctl",
                "reading": "tctl",
                "module": { "name": "AMDFamily17", "release": "0.2.11" },
                "cores": [],
                "voltages": ["cpu/0/volt/core-0", "cpu/0/volt/core-1"],
                "powers": ["cpu/0/power/core-0", "cpu/0/power/core-1"],
                "voltages_requested": true
            }
        }))
        .expect("info");
        let layout: Layout = serde_json::from_value(json!({
            "layout": 1,
            "sensors": [],
            "controls": [],
        }))
        .expect("layout");

        // The processor's part; the memory's three follow it, named always.
        let now = watched(&info, &layout);
        assert_eq!(
            now[..5],
            [
                "cpu/0/temp/tctl",
                "cpu/0/volt/core-0",
                "cpu/0/volt/core-1",
                "cpu/0/power/core-0",
                "cpu/0/power/core-1",
            ],
        );
    }

    /// More sensors than one request may name arrive as one primed hour.
    ///
    /// The interface replaces what it has with a primed hour rather than
    /// joining it (`primed`), so the batches have to be put together here. A
    /// batch on a column of time of its own is dropped rather than filed
    /// under the wrong moments.
    #[test]
    fn the_batches_of_a_long_history_arrive_as_one() {
        let layout: Layout = serde_json::from_value(json!({
            "layout": 1,
            "sensors": (0..40)
                .map(|n| json!({ "id": format!("lpc/nct6798d/temp/{n}"), "kind": "temperature", "name": "" }))
                .collect::<Vec<_>>(),
            "controls": [],
        }))
        .expect("layout");

        // Forty sensors is two requests: thirty-two and eight.
        let script = Script::with(vec![
            answer(
                1,
                json!({ "t": [1000, 2000],
                        "series": [{ "id": "lpc/nct6798d/temp/0", "values": [40.0, 41.0] }] }),
            ),
            answer(
                2,
                json!({ "t": [1000, 2000],
                        "series": [{ "id": "lpc/nct6798d/temp/32", "values": [50.0, 51.0] }] }),
            ),
        ]);
        let mut client = Client::new(script);
        let (sender, told) = channel();
        fetch_history(&mut client, &layout, &[], &Recorder(sender)).expect("fetched");

        let said: Vec<Told> = told.try_iter().collect();
        assert_eq!(said.len(), 1, "one primed hour, not one per batch");
        let Some(Told::History(past)) = said.first() else {
            panic!("a history, {said:?}");
        };
        assert_eq!(past.t, vec![1000, 2000]);
        let ids: Vec<&str> = past.series.iter().map(|one| one.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["lpc/nct6798d/temp/0", "lpc/nct6798d/temp/32"],
            "both batches, in the order they were asked for"
        );
    }

    /// The hour is asked for one batch per step, and handed on once, whole,
    /// at the last (ADR-0156): between two steps the session answers the
    /// window and passes the frames on.
    #[test]
    fn the_hour_is_fetched_one_batch_per_step_and_handed_on_at_the_last() {
        let layout: Layout = serde_json::from_value(json!({
            "layout": 1,
            "sensors": (0..40)
                .map(|n| json!({ "id": format!("lpc/nct6798d/temp/{n}"), "kind": "temperature", "name": "" }))
                .collect::<Vec<_>>(),
            "controls": [],
        }))
        .expect("layout");
        let script = Script::with(vec![
            answer(
                1,
                json!({ "t": [1000, 2000],
                        "series": [{ "id": "lpc/nct6798d/temp/0", "values": [40.0, 41.0] }] }),
            ),
            answer(
                2,
                json!({ "t": [1000, 2000],
                        "series": [{ "id": "lpc/nct6798d/temp/32", "values": [50.0, 51.0] }] }),
            ),
        ]);
        let mut client = Client::new(script);
        let (sender, told) = channel();
        let sink = Recorder(sender);
        let mut hour = Fetching::of(&layout, &[]).expect("forty sensors have an hour");
        let mut pace = Pace::new();

        assert!(
            !hour
                .step(&mut client, &sink, &mut pace)
                .expect("first batch"),
            "one batch left"
        );
        assert_eq!(
            told.try_iter().count(),
            0,
            "nothing handed on after the first"
        );
        assert!(
            hour.step(&mut client, &sink, &mut pace)
                .expect("second batch"),
            "done"
        );
        let said: Vec<Told> = told.try_iter().collect();
        assert!(
            matches!(said.as_slice(), [Told::History(past)] if past.series.len() == 2),
            "{said:?}"
        );
    }

    /// The moment a second ago and more, twice: a pace that allows the next
    /// question at once.
    fn a_second_ago(pace: &mut Pace) {
        let ago = Instant::now()
            .checked_sub(Pace::WITHIN * 2)
            .expect("the clock reaches back that far");
        pace.asked(ago);
        pace.asked(ago);
    }

    /// Decided on 2026-11-14: the service takes the hour no more than twice a
    /// second from a connection, so a third batch within the second is not
    /// asked for - the step asks for nothing and the session goes on with the
    /// frames - and is asked for once the pace allows it.
    #[test]
    fn the_batches_of_the_hour_keep_to_the_service_s_pace() {
        let layout: Layout = serde_json::from_value(json!({
            "layout": 1,
            "sensors": (0..80)
                .map(|n| json!({ "id": format!("lpc/nct6798d/temp/{n}"), "kind": "temperature", "name": "" }))
                .collect::<Vec<_>>(),
            "controls": [],
        }))
        .expect("layout");
        let batch = |id: i64, sensor: u32| {
            answer(
                id,
                json!({ "t": [1000, 2000],
                        "series": [{ "id": format!("lpc/nct6798d/temp/{sensor}"), "values": [40.0, 41.0] }] }),
            )
        };
        // Eighty sensors is three requests, and a service that answers
        // three times and then has gone: a fourth question fails the step.
        let mut client = Client::new(Script::with(vec![batch(1, 0), batch(2, 32), batch(3, 64)]));
        let (sender, told) = channel();
        let sink = Recorder(sender);
        let mut hour = Fetching::of(&layout, &[]).expect("eighty sensors have an hour");
        let mut pace = Pace::new();

        assert!(!hour.step(&mut client, &sink, &mut pace).expect("first"));
        assert!(!hour.step(&mut client, &sink, &mut pace).expect("second"));
        assert!(
            !hour
                .step(&mut client, &sink, &mut pace)
                .expect("not asked, so not failed"),
            "the third waits"
        );
        assert_eq!(hour.next, 2, "the third batch is still to be asked for");
        assert_eq!(told.try_iter().count(), 0);

        a_second_ago(&mut pace);
        assert!(
            hour.step(&mut client, &sink, &mut pace).expect("third"),
            "done"
        );
        let said: Vec<Told> = told.try_iter().collect();
        assert!(
            matches!(said.as_slice(), [Told::History(past)] if past.series.len() == 3),
            "{said:?}"
        );
    }

    /// And a question of the window's for the hour that comes while the pace
    /// does not allow one is held - neither sent nor refused - and asked at
    /// the head of a later pass; one still held when the session ends is
    /// told there is no service.
    #[test]
    fn a_window_s_question_for_the_hour_waits_for_the_pace() {
        let (desk, jobs) = hatch();
        let ask = || {
            let (reply, answered) = sync_channel(1);
            desk.0
                .try_send(Job {
                    method: HISTORY.to_owned(),
                    params: json!({ "ids": ["lpc/nct6798d/temp/0"] }),
                    reply,
                    deadline: Instant::now() + Duration::from_secs(5),
                })
                .expect("the queue takes it");
            answered
        };
        let mut spaced = Spaced::default();
        spaced.pace.asked(Instant::now());
        spaced.pace.asked(Instant::now());

        let answered = ask();
        // A service that would answer nothing: the question must not reach it.
        serve_the_window(
            &mut Client::new(Script::with(Vec::new())),
            &jobs,
            &Recorder(channel().0),
            &Shared::new(),
            &Err,
            &mut spaced,
        )
        .expect("the session goes on");
        assert_eq!(spaced.held.len(), 1, "held");
        assert!(answered.try_recv().is_err(), "and not answered yet");

        a_second_ago(&mut spaced.pace);
        let result =
            json!({ "t": [1000], "series": [{ "id": "lpc/nct6798d/temp/0", "values": [40.0] }] });
        serve_the_window(
            &mut Client::new(Script::with(vec![answer(1, result.clone())])),
            &jobs,
            &Recorder(channel().0),
            &Shared::new(),
            &Err,
            &mut spaced,
        )
        .expect("served");
        assert!(spaced.held.is_empty());
        assert_eq!(answered.try_recv().expect("an answer").expect("ok"), result);

        // The pace taken again by that question and one more.
        spaced.pace.asked(Instant::now());
        let unanswered = ask();
        serve_the_window(
            &mut Client::new(Script::with(Vec::new())),
            &jobs,
            &Recorder(channel().0),
            &Shared::new(),
            &Err,
            &mut spaced,
        )
        .expect("the session goes on");
        drop(spaced);
        assert_eq!(
            unanswered
                .try_recv()
                .expect("an answer")
                .map_err(|failure| failure.code),
            Err(FailureCode::Unreachable)
        );
    }

    /// A window asking for the hour again is answered by the bridge and not
    /// put to the service, and the session is told it was asked.
    #[test]
    fn a_window_asking_for_the_hour_again_is_answered_here() {
        let (desk, jobs) = hatch();
        let (reply, answered) = sync_channel(1);
        desk.0
            .try_send(Job {
                method: HOUR_AGAIN.to_owned(),
                params: json!({}),
                reply,
                deadline: Instant::now() + Duration::from_secs(5),
            })
            .expect("the queue takes it");
        // A service that would answer nothing: the question must not reach it.
        let mut client = Client::new(Script::with(Vec::new()));

        let served = serve_the_window(
            &mut client,
            &jobs,
            &Recorder(channel().0),
            &Shared::new(),
            &Err,
            &mut Spaced::default(),
        )
        .expect("served");
        assert!(served.hour_wanted);
        assert_eq!(
            answered.recv().expect("an answer").expect("ok"),
            Value::Null
        );
    }

    /// "has no hour to send while the service is away": with no session, the
    /// window's question for the hour is turned away as everything else is -
    /// the hour is the service's record.
    #[test]
    fn there_is_no_hour_to_send_while_the_service_is_away() {
        let (desk, jobs) = hatch();
        let (reply, answered) = sync_channel(1);
        desk.0
            .try_send(Job {
                method: HOUR_AGAIN.to_owned(),
                params: json!({}),
                reply,
                deadline: Instant::now() + Duration::from_secs(5),
            })
            .expect("the queue takes it");
        turn_away(&jobs);
        assert_eq!(
            answered
                .recv()
                .expect("an answer")
                .map_err(|failure| failure.code),
            Err(FailureCode::Unreachable)
        );
    }

    /// A connection beside the session's, which answers from its script once
    /// the test lets it and says when it is closed.
    struct Held {
        script: Script,
        gate: Receiver<()>,
        opened: bool,
        closed: Sender<()>,
    }

    impl Transport for Held {
        fn send(&self, bytes: &[u8]) -> Result<(), std::io::Error> {
            self.script.send(bytes)
        }

        fn receive(&mut self, out: &mut Vec<u8>) -> Result<usize, std::io::Error> {
            if !self.opened {
                self.opened = self.gate.recv().is_ok();
            }
            self.script.receive(out)
        }
    }

    impl Drop for Held {
        fn drop(&mut self) {
            let _ = self.closed.send(());
        }
    }

    /// Hands out one connection beside the session's, or none.
    struct Beside(Arc<Mutex<Option<Held>>>);

    impl Connector for Beside {
        type Channel = Held;

        fn connect(&mut self) -> Result<Self::Channel, FailureCode> {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
                .ok_or(FailureCode::Unreachable)
        }

        fn aside(&self) -> Option<Self> {
            Some(Self(Arc::clone(&self.0)))
        }
    }

    /// The window's question, as the desk puts it, and where its answer
    /// arrives.
    fn asked(desk: &Desk, method: &str) -> Receiver<Result<Value, Failure>> {
        let (reply, answered) = sync_channel(1);
        desk.0
            .try_send(Job {
                method: method.to_owned(),
                params: json!({}),
                reply,
                deadline: Instant::now() + Duration::from_secs(60),
            })
            .expect("the queue takes it");
        answered
    }

    /// ADR-0211: the report goes over a connection of its own. A question
    /// asked after it is answered while the report is still being built -
    /// the status that keeps a calibration's lease alive among them - and
    /// the report's connection is closed with its answer.
    #[test]
    fn a_report_goes_beside_and_holds_nothing_back() {
        let (gate, opens) = channel();
        let (closed, is_closed) = channel();
        let connector = Beside(Arc::new(Mutex::new(Some(Held {
            script: Script::with(vec![
                answer(1, a_greeting()),
                answer(2, json!({ "text": "the report" })),
            ]),
            gate: opens,
            opened: false,
            closed,
        }))));
        let (desk, jobs) = hatch();
        let report = asked(&desk, "diagnostics.report");
        let status = asked(&desk, "system.status");
        // The session's connection answers the status and nothing else.
        let mut client = Client::new(Script::with(vec![answer(1, json!({ "asked": "status" }))]));

        serve_the_window(
            &mut client,
            &jobs,
            &Recorder(channel().0),
            &Shared::new(),
            &|job| put_aside(&connector, job),
            &mut Spaced::default(),
        )
        .expect("served");

        assert_eq!(
            status.recv().expect("an answer").expect("ok"),
            json!({ "asked": "status" })
        );
        assert!(
            report.try_recv().is_err(),
            "the report is still being built"
        );
        gate.send(()).expect("the report's connection waits");
        assert_eq!(
            report
                .recv_timeout(Duration::from_secs(5))
                .expect("an answer")
                .expect("ok"),
            json!({ "text": "the report" })
        );
        is_closed
            .recv_timeout(Duration::from_secs(5))
            .expect("closed with its answer");
    }

    /// A report the service refuses comes back whole, and its connection is
    /// closed after the refusal as after an answer.
    #[test]
    fn a_report_refused_beside_comes_back_and_its_connection_closes() {
        let (gate, opens) = channel();
        let (closed, is_closed) = channel();
        let connector = Beside(Arc::new(Mutex::new(Some(Held {
            script: Script::with(vec![
                answer(1, a_greeting()),
                framed(&Response::failed(
                    Some(Id::Number(2)),
                    RpcError::new(hwcockpit_ipc::error_code::BUSY, "busy"),
                )),
            ]),
            gate: opens,
            opened: false,
            closed,
        }))));
        let (desk, jobs) = hatch();
        let report = asked(&desk, "diagnostics.report");
        gate.send(()).expect("the report's connection waits");

        serve_the_window(
            &mut Client::new(Script::with(Vec::new())),
            &jobs,
            &Recorder(channel().0),
            &Shared::new(),
            &|job| put_aside(&connector, job),
            &mut Spaced::default(),
        )
        .expect("served");

        let failure = report
            .recv_timeout(Duration::from_secs(5))
            .expect("an answer")
            .expect_err("refused");
        assert_eq!(failure.code, FailureCode::Busy);
        is_closed
            .recv_timeout(Duration::from_secs(5))
            .expect("closed after the refusal");
    }

    /// A second connection that cannot be opened is the report's failure
    /// alone: the session goes on, and its next question is answered.
    #[test]
    fn a_report_that_finds_no_place_fails_alone() {
        let connector = Beside(Arc::new(Mutex::new(None)));
        let (desk, jobs) = hatch();
        let report = asked(&desk, "diagnostics.report");
        let status = asked(&desk, "system.status");
        let mut client = Client::new(Script::with(vec![answer(1, json!({ "asked": "status" }))]));

        serve_the_window(
            &mut client,
            &jobs,
            &Recorder(channel().0),
            &Shared::new(),
            &|job| put_aside(&connector, job),
            &mut Spaced::default(),
        )
        .expect("the session goes on");

        let failure = report
            .recv_timeout(Duration::from_secs(5))
            .expect("an answer")
            .expect_err("no place");
        assert_eq!(failure.code, FailureCode::Unreachable);
        assert!(status.recv().expect("an answer").is_ok());
    }

    /// Without a second connector the report goes over the session's
    /// connection, as before.
    #[test]
    fn without_a_second_connector_the_report_stays_on_the_session() {
        let (desk, jobs) = hatch();
        let report = asked(&desk, "diagnostics.report");
        let mut client = Client::new(Script::with(vec![answer(1, json!({ "text": "here" }))]));

        serve_the_window(
            &mut client,
            &jobs,
            &Recorder(channel().0),
            &Shared::new(),
            &|job| put_aside(&Once(None), job),
            &mut Spaced::default(),
        )
        .expect("served");

        assert_eq!(
            report.recv().expect("an answer").expect("ok"),
            json!({ "text": "here" })
        );
    }

    /// A batch the record moved under is laid against the first, not lost.
    ///
    /// The case that reached a user. The service keeps an hour at a cycle a
    /// second, so once the hour is full every cycle drops its oldest sample -
    /// and the `from` the later batches are pinned to is then a moment the
    /// record no longer holds. The columns differ by one at the front, every
    /// time. Dropping the batch over that cost the clocks and the loads their
    /// primed hour, because the layout's order puts them in the second one.
    #[test]
    fn a_batch_the_record_moved_under_is_laid_against_the_first() {
        let layout: Layout = serde_json::from_value(json!({
            "layout": 1,
            "sensors": (0..40)
                .map(|n| json!({ "id": format!("lpc/nct6798d/temp/{n}"), "kind": "temperature", "name": "" }))
                .collect::<Vec<_>>(),
            "controls": [],
        }))
        .expect("layout");

        let script = Script::with(vec![
            answer(
                1,
                json!({ "t": [1000, 2000, 3000],
                        "series": [{ "id": "lpc/nct6798d/temp/0", "values": [40.0, 41.0, 42.0] }] }),
            ),
            // A cycle ticked: the oldest moment is gone and a newer one has
            // arrived, so the two moments in the middle are all they share.
            answer(
                2,
                json!({ "t": [2000, 3000, 4000],
                        "series": [{ "id": "lpc/nct6798d/temp/32", "values": [50.0, 51.0, 52.0] }] }),
            ),
        ]);
        let mut client = Client::new(script);
        let (sender, told) = channel();
        fetch_history(&mut client, &layout, &[], &Recorder(sender)).expect("fetched");

        let said: Vec<Told> = told.try_iter().collect();
        let Some(Told::History(past)) = said.first() else {
            panic!("a history, {said:?}");
        };
        assert_eq!(past.t, vec![1000, 2000, 3000], "the first batch sets them");
        assert_eq!(past.series.len(), 2, "both batches are there");

        let late = &past.series[1];
        assert_eq!(late.id, "lpc/nct6798d/temp/32");
        // 1000 it never had; 2000 and 3000 it did, and they land under the
        // moments they were measured at rather than at the front.
        assert!(late.values[0].is_nan(), "{:?}", late.values);
        assert_eq!(late.values[1], 50.0);
        assert_eq!(late.values[2], 51.0);
    }

    /// Moments with no reading at all become gaps, not noughts.
    #[test]
    fn a_batch_that_shares_no_moment_is_all_gap() {
        let moments = [1000, 2000];
        let laid = laid_against(
            (&moments, &[]),
            (&[7000, 8000], &[]),
            HistorySeries {
                id: "x".to_owned(),
                values: vec![1.0, 2.0],
                coarse: Vec::new(),
            },
        );
        assert!(laid.values.iter().all(|value| value.is_nan()), "{laid:?}");
        assert_eq!(
            laid.values.len(),
            2,
            "as long as the moments it was laid on"
        );
    }

    /// A batch that gained a cycle keeps only the moments both of them hold.
    ///
    /// This asserted the opposite for a day: that such a batch is dropped, on
    /// the grounds that filing readings under the wrong seconds is worse than
    /// having none. Both halves of that stand - what was wrong was believing
    /// the case rare. The columns differ almost every time, and the test
    /// froze the fault in place instead of catching it.
    #[test]
    fn a_batch_that_gained_a_cycle_keeps_what_both_hold() {
        let layout: Layout = serde_json::from_value(json!({
            "layout": 1,
            "sensors": (0..40)
                .map(|n| json!({ "id": format!("lpc/nct6798d/temp/{n}"), "kind": "temperature", "name": "" }))
                .collect::<Vec<_>>(),
            "controls": [],
        }))
        .expect("layout");

        let script = Script::with(vec![
            answer(
                1,
                json!({ "t": [1000, 2000],
                        "series": [{ "id": "lpc/nct6798d/temp/0", "values": [40.0, 41.0] }] }),
            ),
            // A cycle ticked: three moments where the first answer had two.
            answer(
                2,
                json!({ "t": [1000, 2000, 3000],
                        "series": [{ "id": "lpc/nct6798d/temp/32", "values": [50.0, 51.0, 52.0] }] }),
            ),
        ]);
        let mut client = Client::new(script);
        let (sender, told) = channel();
        fetch_history(&mut client, &layout, &[], &Recorder(sender)).expect("fetched");

        let said: Vec<Told> = told.try_iter().collect();
        let Some(Told::History(past)) = said.first() else {
            panic!("a history, {said:?}");
        };
        assert_eq!(past.t, vec![1000, 2000]);
        assert_eq!(past.series.len(), 2, "both batches are there");
        assert_eq!(past.series[0].id, "lpc/nct6798d/temp/0");

        // The third moment has no place to go and is left behind; the two
        // that do keep the readings they were measured at.
        let late = &past.series[1];
        assert_eq!(late.id, "lpc/nct6798d/temp/32");
        assert_eq!(late.values, vec![50.0, 51.0]);
    }

    /// Without a rule the layout's own order stands, and a watched sensor
    /// the layout lacks is not asked for.
    #[test]
    fn without_a_rule_the_layouts_order_stands() {
        let layout = a_crowded_layout();
        let ids = history_ids(&layout, &[]);
        assert_eq!(ids.len(), HISTORY_IDS);
        assert_eq!(ids[0], "lpc/nct6798d/temp/0");
        assert!(!ids.contains(&"cpu/0/temp/package"));

        let gone = history_ids(&layout, &["mock/board/temp/1".to_owned()]);
        assert_eq!(gone, ids);

        // Without a processor and without graphics, the memory, the drives
        // and the wireless signals of the layout are all that is named - and
        // a layout without them asks for none of them.
        let info = serde_json::from_value(an_info()).expect("info");
        let bare = beyond_the_board(watched(&info, &layout));
        assert_eq!(bare.len(), 5, "{bare:?}");
        assert!(
            bare.iter().all(|id| id.starts_with("memory/0/")
                || id == "storage/0/temp/composite"
                || id == "network/1/signal"),
            "{bare:?}"
        );
        let empty: Layout =
            serde_json::from_value(json!({ "layout": 1, "sensors": [], "controls": [] }))
                .expect("layout");
        assert!(
            watched(&info, &empty)
                .iter()
                .all(|id| id.starts_with("memory/0/"))
        );
    }
}
