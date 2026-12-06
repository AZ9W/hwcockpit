// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An ASUS notebook's fans, read through the firmware's status query, as a
//! source of sensors (ADR-0185).
//!
//! # Which machines
//!
//! The firmware's maker, product and version decide, through
//! `hwcockpit_hw::acpi::asus::gate`: a model whose firmware tables were read
//! (`hwcockpit_hw::acpi::asus::MODELS`) is read from the start, without a
//! switch; another ASUS model only while the setting
//! `general.asus_firmware_fans` is on; any other machine never - there is no
//! source at all, and WMI is not touched. What each is asked is
//! `hwcockpit_hw::acpi::asus::asked`: a listed model its row's fans, an
//! unlisted one with the switch on the closed set of three fans of the ADR,
//! never a number from the configuration or the protocol.
//!
//! On an ASUS machine the interface is opened at the source's first
//! enumeration whatever the switch says - the class described, its
//! instances' names listed, no method of it called - so that `system.info`
//! says whether there is anything to switch on (`no_interface` otherwise).
//!
//! # The thread that asks
//!
//! The WMI client (`hwcockpit_hw::acpi::asus::Atk`) lives on the thread that
//! initialised COM for it and cannot be moved, and a source is moved onto
//! its sampler's thread. So the client lives on a thread of this source's
//! own ([`Thread`]), created at the first enumeration on the sampler's
//! thread, and the sampler's pass hands it the fans to ask and waits for the
//! answers. That thread is the only one of the service that calls the
//! status query; it ends, and lets go of COM there, when the source is
//! dropped.
//!
//! # Pace and failures
//!
//! - **Once a second at most** ([`ASK_EVERY`]): in a pass less than a
//!   second after the last ask, the last answers are offered again. At the
//!   default cycle of 1 s that is every pass. The ADR's bound is once a
//!   second per ID and never faster than the service's pass; the notebook's
//!   probe asked at exactly that pace for 540 calls without a failure, and a
//!   call took about 6 ms (`docs/03-hardware/asus-notebook-fans.md`),
//!   so two fans cost about 12 ms a second. Slower would save nothing worth
//!   having; faster the ADR does not allow.
//! - **Each call waits at most [`TIMEOUT`]**, the probe's two seconds - more
//!   than ten times the slowest call the probe saw (151 ms). A call that
//!   timed out is left to finish: until it has answered, the client sends
//!   nothing behind it (`AtkError::Busy`), and those fans read as missing.
//! - **After [`FAILED_PASSES_BEFORE_STOP`] passes in a row in which no fan
//!   answered**, the source stops asking until the service restarts - or, on
//!   a model not listed, until its switch is turned off and on again - and
//!   `system.info` says `stopped` with the reason. A pass that fails is a
//!   missing reading, never the last value.
//! - **An answer the decoding does not take** - bit 16 clear, the
//!   firmware's "unsupported", a bit no branch read sets, a speed above
//!   bounds - is a missing reading, and is no failure: the firmware
//!   answered.
//!
//! # Read only, and never the emergency rule's source
//!
//! This implements `SensorSource` and not `Backend`: nothing here drives a
//! fan, and no fan is offered as an output. The emergency rule's source is
//! the processor's own (ADR-0020); `waited_for` stays at its default. The
//! speeds are curve and alarm sources, nothing more.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use hwcockpit_engine::backend::{
    BackendError, Inventory, Readings, SensorDescriptor, SensorSource,
};
use hwcockpit_engine::model::{SensorId, SensorKind, SensorValue};
use hwcockpit_hw::acpi::asus::{self, AtkError, Device, Gate};
use hwcockpit_ipc::NotebookFans;
use tracing::{info, warn};

use crate::settings::Settings;

/// Prefix of this source's identifiers.
pub(crate) const PREFIX: &str = "acpi/asus";

/// How often the fans are asked, at most (ADR-0185, "What keeps a read a
/// read").
pub(crate) const ASK_EVERY: Duration = Duration::from_secs(1);

/// How much earlier than [`ASK_EVERY`] a pass may ask: the sampler's passes
/// are an interval apart give or take its timer, and a pass a few
/// milliseconds early must not leave the fans a whole second older.
const EARLY: Duration = Duration::from_millis(50);

/// How long one call is waited for - the probe's two seconds.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(2);

/// How long opening the interface is waited for: connecting to WMI is bound
/// by its own two minutes (`WBEM_FLAG_CONNECT_USE_MAX_WAIT`), and listing
/// the instances by [`TIMEOUT`] per instance.
const OPEN_WITHIN: Duration = Duration::from_secs(150);

/// How long beyond its calls' own timeouts the thread that asks is waited
/// for.
const MARGIN: Duration = Duration::from_millis(500);

/// Passes in a row in which no fan answered, after which the source stops
/// asking - the probe's three.
pub(crate) const FAILED_PASSES_BEFORE_STOP: u32 = 3;

/// The identifier of a fan: `acpi/asus/fan/cpu`.
pub(crate) fn sensor_id(device: Device) -> String {
    format!("{PREFIX}/fan/{}", device.key())
}

// --- What a call came to ----------------------------------------------------

/// What one status query came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The raw 32-bit status.
    Answered(u32),
    /// No answer within [`TIMEOUT`]; the evaluation goes on.
    TimedOut,
    /// Not sent: an earlier call has not answered yet.
    Busy,
    /// Refused or failed, with the reason.
    Failed(String),
}

impl Outcome {
    /// From the client's answer.
    fn of(result: Result<u32, AtkError>) -> Self {
        match result {
            Ok(raw) => Self::Answered(raw),
            Err(AtkError::TimedOut { .. }) => Self::TimedOut,
            Err(AtkError::Busy) => Self::Busy,
            Err(other) => Self::Failed(other.to_string()),
        }
    }

    /// Whether it is one of the two ways of not answering in time.
    const fn unanswered(&self) -> bool {
        matches!(self, Self::TimedOut | Self::Busy)
    }
}

/// One call: what was asked, what it came to, how long it took.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Answer {
    pub(crate) device: Device,
    pub(crate) outcome: Outcome,
    pub(crate) took: Duration,
}

/// Why the interface could not be opened, as `system.info` says it.
pub(crate) fn not_opened(error: &AtkError) -> &'static str {
    match error {
        AtkError::NoClass | AtkError::NoStatusQuery => "no_class",
        AtkError::NoAtkInstance { .. } => "no_instance",
        AtkError::AccessDenied => "access_denied",
        _ => "failed",
    }
}

/// The firmware as this source asks it: the thread with the WMI client, or
/// a constructed one in a test.
pub(crate) trait Firmware: Send {
    /// Opens the interface: describes the class and finds the ATK device's
    /// instance, calling no method of it. The instance's name.
    fn open(&mut self) -> Result<String, AtkError>;
    /// Asks each device once, in order.
    fn ask(&mut self, devices: &[Device]) -> Vec<Answer>;
}

/// Opens the firmware's interface for a source.
pub(crate) type Opener = Box<dyn FnMut() -> Box<dyn Firmware> + Send>;

/// The switch, as the configuration in force says it.
pub(crate) type Switch = Box<dyn FnMut() -> bool + Send>;

// --- The thread that asks -----------------------------------------------------

/// What the thread with the client is handed.
type Request = Vec<Device>;

/// The thread with the WMI client (see the module's documentation).
pub(crate) struct Thread {
    requests: mpsc::Sender<Request>,
    answers: mpsc::Receiver<Vec<Answer>>,
    /// A request whose answers have not come yet: nothing is sent behind it.
    waiting: bool,
}

impl Thread {
    /// Starts the thread, which opens the client, and waits for the
    /// opening.
    fn start() -> Result<(Self, String), AtkError> {
        let (requests, asked) = mpsc::channel::<Request>();
        let (answered, answers) = mpsc::channel::<Vec<Answer>>();
        let (opened_tx, opened) = mpsc::channel::<Result<String, AtkError>>();
        let spawned = std::thread::Builder::new()
            .name("hwcockpit-asus-fans".to_owned())
            .spawn(move || {
                let mut atk = match asus::Atk::open(TIMEOUT) {
                    Ok(atk) => atk,
                    Err(error) => {
                        let _ = opened_tx.send(Err(error));
                        return;
                    }
                };
                if opened_tx.send(Ok(atk.instance().to_owned())).is_err() {
                    return;
                }
                // Until the source lets go of its end: then the client is
                // dropped here, on the thread that initialised COM for it.
                for devices in asked {
                    let answers = devices
                        .into_iter()
                        .map(|device| {
                            let began = Instant::now();
                            let outcome = Outcome::of(atk.status(device, TIMEOUT));
                            Answer {
                                device,
                                outcome,
                                took: began.elapsed(),
                            }
                        })
                        .collect();
                    if answered.send(answers).is_err() {
                        break;
                    }
                }
            });
        #[expect(
            clippy::map_err_ignore,
            reason = "`Com` carries an HRESULT, and a thread that would not start has none; the call's name says which step failed"
        )]
        spawned.map_err(|_| AtkError::Com {
            call: "the thread that asks",
            code: 0,
        })?;
        let instance = opened
            .recv_timeout(OPEN_WITHIN)
            .map_err(|error| match error {
                mpsc::RecvTimeoutError::Timeout => AtkError::TimedOut {
                    call: "IWbemLocator::ConnectServer",
                    waited_ms: OPEN_WITHIN.as_millis(),
                },
                mpsc::RecvTimeoutError::Disconnected => AtkError::Com {
                    call: "the thread that asks",
                    code: 0,
                },
            })??;
        Ok((
            Self {
                requests,
                answers,
                waiting: false,
            },
            instance,
        ))
    }
}

/// The real firmware: a [`Thread`] once opened.
#[derive(Default)]
pub(crate) struct Wmi {
    thread: Option<Thread>,
}

impl Firmware for Wmi {
    fn open(&mut self) -> Result<String, AtkError> {
        // Dropping an earlier thread ends it.
        self.thread = None;
        let (thread, instance) = Thread::start()?;
        self.thread = Some(thread);
        Ok(instance)
    }

    fn ask(&mut self, devices: &[Device]) -> Vec<Answer> {
        let every = |outcome: Outcome| -> Vec<Answer> {
            devices
                .iter()
                .map(|device| Answer {
                    device: *device,
                    outcome: outcome.clone(),
                    took: Duration::ZERO,
                })
                .collect()
        };
        let Some(thread) = self.thread.as_mut() else {
            return every(Outcome::Failed("the interface is not open".to_owned()));
        };
        if thread.waiting {
            match thread.answers.try_recv() {
                // Late answers of a pass that gave up on them: old, dropped.
                Ok(_) => thread.waiting = false,
                Err(mpsc::TryRecvError::Empty) => return every(Outcome::Busy),
                Err(mpsc::TryRecvError::Disconnected) => {
                    return every(Outcome::Failed("the thread that asks ended".to_owned()));
                }
            }
        }
        if thread.requests.send(devices.to_vec()).is_err() {
            return every(Outcome::Failed("the thread that asks ended".to_owned()));
        }
        let calls = u32::try_from(devices.len()).unwrap_or(u32::MAX);
        match thread
            .answers
            .recv_timeout(TIMEOUT.saturating_mul(calls).saturating_add(MARGIN))
        {
            Ok(answers) => answers,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                thread.waiting = true;
                every(Outcome::TimedOut)
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                every(Outcome::Failed("the thread that asks ended".to_owned()))
            }
        }
    }
}

// --- What is said -------------------------------------------------------------

/// What the service keeps of its calls, for the diagnostic report: the
/// instance, the answers at start, and how the calls went since.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Record {
    /// The ATK device's instance, `ACPI\PNP0C14\ATK_0`, once opened.
    pub(crate) instance: Option<String>,
    /// Each fan's answer when reading began.
    pub(crate) at_start: Vec<(Device, Outcome)>,
    /// Calls answered since the start.
    pub(crate) answered: u64,
    /// Calls that timed out, were not sent behind one that did, or failed.
    pub(crate) unanswered: u64,
    /// The slowest answered call.
    pub(crate) slowest: Option<Duration>,
    /// The last pass's calls, each with how long it took.
    pub(crate) last: Vec<(Device, Duration)>,
}

#[derive(Debug, Default)]
struct Kept {
    said: Option<NotebookFans>,
    record: Record,
}

/// What `system.info` says of the notebook's fans, and the record of the
/// calls, shared between the source, the protocol and the report.
#[derive(Debug, Clone, Default)]
pub(crate) struct Status {
    inner: Arc<RwLock<Kept>>,
    /// Counts the changes of what is said since the start, so that a
    /// connection can tell its window that `system.info` says something new.
    changes: Arc<AtomicU64>,
}

impl Status {
    /// As `system.info` says it; `None` in a recovery run.
    pub(crate) fn get(&self) -> Option<NotebookFans> {
        self.inner
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .said
            .clone()
    }

    /// The record of the calls.
    pub(crate) fn record(&self) -> Record {
        self.inner
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .record
            .clone()
    }

    /// How many times what is said changed since the start.
    pub(crate) fn changes(&self) -> u64 {
        self.changes.load(Ordering::Acquire)
    }

    /// The fans of a model not listed, read behind the switch, carry "from
    /// tables": their status query was read on no table of their firmware
    /// (ADR-0185's "unmeasured"). A listed model's carry nothing.
    pub(crate) fn sources(&self) -> Vec<hwcockpit_ipc::SourceTrust> {
        self.get()
            .filter(|said| !said.listed && !said.sensors.is_empty())
            .map(|_| hwcockpit_ipc::SourceTrust {
                prefix: format!("{PREFIX}/"),
                trust: "from-tables".to_owned(),
            })
            .into_iter()
            .collect()
    }

    fn set(&self, said: NotebookFans) {
        let mut kept = self.inner.write().unwrap_or_else(PoisonError::into_inner);
        if kept.said.as_ref() != Some(&said) {
            kept.said = Some(said);
            self.changes.fetch_add(1, Ordering::AcqRel);
        }
    }

    fn note(&self, change: impl FnOnce(&mut Record)) {
        change(
            &mut self
                .inner
                .write()
                .unwrap_or_else(PoisonError::into_inner)
                .record,
        );
    }

    /// Notes a pass's calls.
    fn noted(&self, answers: &[Answer]) {
        self.note(|record| {
            record.last.clear();
            for answer in answers {
                if matches!(answer.outcome, Outcome::Answered(_)) {
                    record.answered = record.answered.saturating_add(1);
                    record.slowest = Some(
                        record
                            .slowest
                            .map_or(answer.took, |slowest| slowest.max(answer.took)),
                    );
                } else {
                    record.unanswered = record.unanswered.saturating_add(1);
                }
                record.last.push((answer.device, answer.took));
            }
        });
    }
}

/// The machine as the firmware names it, for what is said.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Named {
    pub(crate) maker: Option<String>,
    pub(crate) product: Option<String>,
    pub(crate) firmware: Option<String>,
}

impl Named {
    fn said(
        &self,
        gate: &Gate,
        state: &str,
        reason: Option<&str>,
        sensors: Vec<String>,
    ) -> NotebookFans {
        let (listed, same_firmware) = match gate {
            Gate::Listed { same_firmware, .. } => (true, Some(*same_firmware)),
            Gate::Unlisted | Gate::Other => (false, None),
        };
        NotebookFans {
            maker: self.maker.clone(),
            model: self.product.clone(),
            listed,
            firmware: self.firmware.clone(),
            same_firmware,
            state: state.to_owned(),
            reason: reason.map(str::to_owned),
            sensors,
        }
    }
}

// --- The start ----------------------------------------------------------------

/// What the start found: what `system.info` says, and the source on an ASUS
/// machine.
pub(crate) struct Opened {
    pub(crate) status: Status,
    pub(crate) source: Option<NotebookFanSource>,
}

/// The firmware's version, read from its SMBIOS table; `None` where it
/// cannot be.
pub(crate) fn firmware_version() -> Option<String> {
    hwcockpit_hw::memory::firmware::read_board_and_firmware()
        .ok()
        .and_then(|(_, version)| version)
}

/// Looks the machine up (ADR-0185). Touches no hardware and no WMI: on an
/// ASUS machine the source is built, and opens the interface at its first
/// enumeration on its own thread; on any other there is no source.
pub(crate) fn open(
    board: Option<&hwcockpit_ipc::BoardInfo>,
    firmware: Option<String>,
    settings: &Settings,
) -> Opened {
    let opener: Opener = Box::new(|| Box::new(Wmi::default()) as Box<dyn Firmware>);
    open_with(board, firmware, following(settings.clone()), opener)
}

fn open_with(
    board: Option<&hwcockpit_ipc::BoardInfo>,
    firmware: Option<String>,
    switch: Switch,
    opener: Opener,
) -> Opened {
    let status = Status::default();
    let named = Named {
        maker: board.and_then(|board| board.maker.clone()),
        product: board.and_then(|board| board.product.clone()),
        firmware,
    };
    let gate = asus::gate(
        named.maker.as_deref(),
        named.product.as_deref(),
        named.firmware.as_deref(),
    );
    match gate {
        Gate::Other => {
            info!("not an ASUS machine - its firmware's fans are never asked (ADR-0185)");
            status.set(named.said(&gate, "unlisted", None, Vec::new()));
            Opened {
                status,
                source: None,
            }
        }
        Gate::Listed {
            model,
            same_firmware,
        } => {
            info!(
                model = model.product,
                read_on = model.firmware_read,
                firmware = named.firmware.as_deref().unwrap_or(""),
                same_firmware,
                "the notebook's fans are read through its firmware - its tables were read (ADR-0185)"
            );
            let source = NotebookFanSource::new(gate, named, switch, opener, status.clone());
            Opened {
                status,
                source: Some(source),
            }
        }
        Gate::Unlisted => {
            info!(
                product = named.product.as_deref().unwrap_or(""),
                "an ASUS model whose firmware nobody here has read - its fans are asked only \
                 while switched on (ADR-0185)"
            );
            let source = NotebookFanSource::new(gate, named, switch, opener, status.clone());
            Opened {
                status,
                source: Some(source),
            }
        }
    }
}

/// The switch of the configuration in force, looked at again only when its
/// revision moved.
fn following(settings: Settings) -> Switch {
    let mut seen: Option<(u64, bool)> = None;
    Box::new(move || {
        let revision = settings.revision();
        match seen {
            Some((at, on)) if at == revision => on,
            _ => {
                let on = settings.current().general.asus_firmware_fans;
                seen = Some((revision, on));
                on
            }
        }
    })
}

// --- The source -----------------------------------------------------------------

/// An ASUS machine's fans, read through its firmware (ADR-0185).
pub(crate) struct NotebookFanSource {
    gate: Gate,
    named: Named,
    switch: Switch,
    opener: Opener,
    firmware: Option<Box<dyn Firmware>>,
    /// The switch as the last enumeration found it.
    enumerated: Option<bool>,
    /// The fans the firmware reports, with their identifiers.
    kept: Vec<(Device, SensorId)>,
    /// Whether the asks at start settled which fans there are.
    settled: bool,
    /// The last answers, offered again in a pass that does not ask.
    last: Vec<(SensorId, SensorValue)>,
    asked_at: Option<Instant>,
    failed_passes: u32,
    /// Why the source stopped asking, where it did.
    stopped: Option<&'static str>,
    status: Status,
}

impl NotebookFanSource {
    fn new(gate: Gate, named: Named, switch: Switch, opener: Opener, status: Status) -> Self {
        let source = Self {
            gate,
            named,
            switch,
            opener,
            firmware: None,
            enumerated: None,
            kept: Vec::new(),
            settled: false,
            last: Vec::new(),
            asked_at: None,
            failed_passes: 0,
            stopped: None,
            status,
        };
        // Until the first enumeration has opened the interface: what the
        // switch alone says.
        let unlisted_off = matches!(gate, Gate::Unlisted);
        source.say(if unlisted_off { "off" } else { "reading" }, None);
        source
    }

    fn say(&self, state: &str, reason: Option<&str>) {
        let sensors = if matches!(state, "reading" | "stopped") {
            self.kept.iter().map(|(_, id)| id.to_string()).collect()
        } else {
            Vec::new()
        };
        self.status
            .set(self.named.said(&self.gate, state, reason, sensors));
    }

    fn inventory(&self) -> Inventory {
        Inventory {
            sensors: self
                .kept
                .iter()
                .map(|(device, id)| SensorDescriptor {
                    id: id.clone(),
                    kind: SensorKind::Speed,
                    name: device.name().to_owned(),
                    wiring: None,
                })
                .collect(),
            controls: Vec::new(),
        }
    }

    /// Counts a pass in which no fan answered, and stops after
    /// [`FAILED_PASSES_BEFORE_STOP`].
    fn failed(&mut self, answers: &[Answer]) {
        self.failed_passes = self.failed_passes.saturating_add(1);
        if self.failed_passes == 1 {
            warn!(
                problem = ?answers.first().map(|answer| &answer.outcome),
                "the firmware did not answer for the notebook's fans"
            );
        }
        if self.failed_passes >= FAILED_PASSES_BEFORE_STOP && self.stopped.is_none() {
            let reason = if answers.iter().any(|answer| answer.outcome.unanswered()) {
                "no_answer"
            } else {
                "failed"
            };
            warn!(
                reason,
                passes = self.failed_passes,
                "the notebook's fans are not asked any more in this run (ADR-0185)"
            );
            self.stopped = Some(reason);
            self.say("stopped", Some(reason));
        }
    }

    /// Asks the fans, notes the calls and hands back their values.
    fn ask(&mut self, devices: &[Device]) -> Option<Vec<Answer>> {
        let firmware = self.firmware.as_mut()?;
        let answers = firmware.ask(devices);
        self.status.noted(&answers);
        self.asked_at = Some(Instant::now());
        Some(answers)
    }
}

/// The value a fan's answer comes to: its speed, or missing.
fn value_of(outcome: &Outcome) -> SensorValue {
    match outcome {
        Outcome::Answered(raw) => asus::fan(*raw)
            .rpm()
            .map_or_else(SensorValue::unavailable, |rpm| {
                SensorValue::valid(f64::from(rpm))
            }),
        Outcome::TimedOut | Outcome::Busy | Outcome::Failed(_) => SensorValue::unavailable(),
    }
}

impl SensorSource for NotebookFanSource {
    fn id(&self) -> &str {
        PREFIX
    }

    fn changed(&mut self) -> bool {
        if self.stopped.is_some() && !matches!(self.gate, Gate::Unlisted) {
            return false;
        }
        let on = (self.switch)();
        let switched = matches!(self.gate, Gate::Unlisted) && self.enumerated != Some(on);
        // Asks at start that did not settle which fans there are are asked
        // again in the next pass, until they do or the source stops.
        let unsettled = self.firmware.is_some()
            && !self.settled
            && self.stopped.is_none()
            && asus::asked(&self.gate, on).any();
        self.enumerated.is_none() || switched || unsettled
    }

    fn enumerate(&mut self) -> Result<Inventory, BackendError> {
        let on = (self.switch)();
        let switched = self.enumerated.is_some_and(|before| before != on);
        self.enumerated = Some(on);
        if switched && matches!(self.gate, Gate::Unlisted) {
            // Turning the switch is a fresh start: what was kept, and a
            // stop, go with it.
            info!(
                on,
                "the switch for reading the fans through the ASUS firmware was turned (ADR-0185)"
            );
            self.kept.clear();
            self.last.clear();
            self.settled = false;
            self.failed_passes = 0;
            self.stopped = None;
        }

        if self.firmware.is_none() {
            let mut firmware = (self.opener)();
            match firmware.open() {
                Ok(instance) => {
                    info!(
                        instance,
                        "the firmware's ATK interface is open - no method called yet (ADR-0185)"
                    );
                    self.status.note(|record| record.instance = Some(instance));
                    self.firmware = Some(firmware);
                }
                Err(error) => {
                    let reason = not_opened(&error);
                    info!(problem = %error, reason, "the firmware's ATK interface is not there");
                    self.say("no_interface", Some(reason));
                    return Ok(Inventory::default());
                }
            }
        }

        let asked = asus::asked(&self.gate, on);
        if asked.fans.is_empty() {
            self.kept.clear();
            self.last.clear();
            self.say("off", None);
            return Ok(Inventory::default());
        }
        if let Some(reason) = self.stopped {
            self.say("stopped", Some(reason));
            return Ok(self.inventory());
        }
        if !self.settled {
            let Some(answers) = self.ask(asked.fans) else {
                return Ok(Inventory::default());
            };
            if answers
                .iter()
                .all(|answer| matches!(answer.outcome, Outcome::Answered(_)))
            {
                self.status.note(|record| {
                    record.at_start = answers
                        .iter()
                        .map(|answer| (answer.device, answer.outcome.clone()))
                        .collect();
                });
                self.kept = answers
                    .iter()
                    .filter_map(|answer| match answer.outcome {
                        Outcome::Answered(raw) => {
                            matches!(asus::fan(raw), asus::Fan::Present { .. })
                                .then(|| SensorId::new(sensor_id(answer.device)).ok())
                                .flatten()
                                .map(|id| (answer.device, id))
                        }
                        _ => None,
                    })
                    .collect();
                self.last = self
                    .kept
                    .iter()
                    .filter_map(|(device, id)| {
                        answers
                            .iter()
                            .find(|answer| answer.device == *device)
                            .map(|answer| (id.clone(), value_of(&answer.outcome)))
                    })
                    .collect();
                self.settled = true;
                self.failed_passes = 0;
                info!(
                    fans = ?self.kept.iter().map(|(device, _)| device.key()).collect::<Vec<_>>(),
                    listed = matches!(self.gate, Gate::Listed { .. }),
                    "the notebook's fans the firmware reports are read from now on (ADR-0185)"
                );
            } else {
                self.failed(&answers);
                if let Some(reason) = self.stopped {
                    self.say("stopped", Some(reason));
                    return Ok(Inventory::default());
                }
            }
        }
        self.say("reading", None);
        Ok(self.inventory())
    }

    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
        if self.kept.is_empty() {
            return Ok(());
        }
        if let Some(reason) = self.stopped {
            return Err(BackendError::Access(format!(
                "the notebook's fans are not asked any more ({reason})"
            )));
        }
        let due = self
            .asked_at
            .is_none_or(|asked| asked.elapsed() + EARLY >= ASK_EVERY);
        if due {
            let devices: Vec<Device> = self.kept.iter().map(|(device, _)| *device).collect();
            let Some(answers) = self.ask(&devices) else {
                return Ok(());
            };
            self.last = self
                .kept
                .iter()
                .map(|(device, id)| {
                    let value = answers
                        .iter()
                        .find(|answer| answer.device == *device)
                        .map_or_else(SensorValue::unavailable, |answer| value_of(&answer.outcome));
                    (id.clone(), value)
                })
                .collect();
            if answers
                .iter()
                .any(|answer| matches!(answer.outcome, Outcome::Answered(_)))
            {
                if self.failed_passes > 0 {
                    info!("the firmware answers again for the notebook's fans");
                }
                self.failed_passes = 0;
            } else {
                self.failed(&answers);
                return Err(BackendError::Access(
                    "the firmware did not answer for the notebook's fans".to_owned(),
                ));
            }
        }
        for (id, value) in &self.last {
            out.set(id.clone(), *value);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Mutex;
    use std::sync::atomic::AtomicBool;

    use hwcockpit_engine::model::SensorStatus;

    /// What the constructed firmware is asked, and what it answers.
    #[derive(Default)]
    struct Script {
        opened: u32,
        open_fails: Option<AtkError>,
        asked: Vec<Vec<Device>>,
        /// Per device: what it answers, the last one standing.
        answers: Vec<(Device, Outcome)>,
    }

    struct Scripted(Arc<Mutex<Script>>);

    impl Firmware for Scripted {
        fn open(&mut self) -> Result<String, AtkError> {
            let mut script = self.0.lock().expect("not poisoned");
            script.opened += 1;
            match script.open_fails.clone() {
                Some(error) => Err(error),
                None => Ok("ACPI\\PNP0C14\\ATK_0".to_owned()),
            }
        }

        fn ask(&mut self, devices: &[Device]) -> Vec<Answer> {
            let mut script = self.0.lock().expect("not poisoned");
            script.asked.push(devices.to_vec());
            devices
                .iter()
                .map(|device| Answer {
                    device: *device,
                    outcome: script
                        .answers
                        .iter()
                        .rev()
                        .find(|(asked, _)| asked == device)
                        .map_or(Outcome::Answered(asus::UNSUPPORTED), |(_, outcome)| {
                            outcome.clone()
                        }),
                    took: Duration::from_millis(6),
                })
                .collect()
        }
    }

    fn board(product: &str) -> hwcockpit_ipc::BoardInfo {
        hwcockpit_ipc::BoardInfo {
            maker: Some("ASUSTeK COMPUTER INC.".to_owned()),
            product: Some(product.to_owned()),
        }
    }

    fn opened(
        product: &str,
        on: &Arc<AtomicBool>,
        script: &Arc<Mutex<Script>>,
    ) -> (Option<NotebookFanSource>, Status) {
        let switch_on = Arc::clone(on);
        let switch: Switch = Box::new(move || switch_on.load(Ordering::SeqCst));
        let shared = Arc::clone(script);
        let scripted: Opener =
            Box::new(move || Box::new(Scripted(Arc::clone(&shared))) as Box<dyn Firmware>);
        let found = open_with(
            Some(&board(product)),
            Some("S5606MA.318".to_owned()),
            switch,
            scripted,
        );
        (found.source, found.status)
    }

    /// The notebook's two fans as the probe read them.
    fn notebook_script() -> Arc<Mutex<Script>> {
        Arc::new(Mutex::new(Script {
            answers: vec![
                (Device::CpuFan, Outcome::Answered(0x0001_0024)),
                (Device::SecondFan, Outcome::Answered(0x0001_0023)),
            ],
            ..Script::default()
        }))
    }

    fn rpm(out: &Readings, id: &str) -> Option<f64> {
        out.get(&SensorId::new(id).expect("an id"))
            .and_then(SensorValue::as_valid)
    }

    /// The notebook is read from the start, without a switch: its row's two
    /// fans, under `acpi/asus/fan/`, as speeds in steps of 100 rpm; never the
    /// middle fan, never the mode, never an output, never the rule's source.
    #[test]
    fn the_notebook_is_read_without_a_switch() {
        let on = Arc::new(AtomicBool::new(false));
        let script = notebook_script();
        let (source, status) = opened("S5606MA", &on, &script);
        let mut source = source.expect("a source");
        assert!(source.changed(), "never enumerated");
        let inventory = source.enumerate().expect("an inventory");
        let ids: Vec<&str> = inventory.sensors.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["acpi/asus/fan/cpu", "acpi/asus/fan/gpu"]);
        assert!(
            inventory
                .sensors
                .iter()
                .all(|sensor| sensor.kind == SensorKind::Speed)
        );
        assert_eq!(inventory.sensors[1].name, "Fan 2");
        assert!(inventory.controls.is_empty(), "never an output");
        assert!(!source.waited_for(), "never the emergency rule's source");

        let said = status.get().expect("said");
        assert!(said.listed);
        assert_eq!(said.state, "reading");
        assert_eq!(said.same_firmware, Some(true));
        assert_eq!(said.model.as_deref(), Some("S5606MA"));
        assert_eq!(said.firmware.as_deref(), Some("S5606MA.318"));
        assert_eq!(said.sensors, ["acpi/asus/fan/cpu", "acpi/asus/fan/gpu"]);
        assert!(
            status.sources().is_empty(),
            "a listed model carries no mark"
        );

        let script = script.lock().expect("not poisoned");
        assert_eq!(script.opened, 1);
        for asked in &script.asked {
            assert!(!asked.contains(&Device::MidFan));
            assert!(!asked.contains(&Device::FanMode));
        }
    }

    /// The first pass offers what the asks at start answered; the next
    /// within a second offers them again without asking; one a second later
    /// asks.
    #[test]
    fn the_fans_are_asked_once_a_second_at_most() {
        let on = Arc::new(AtomicBool::new(false));
        let script = notebook_script();
        let (source, _) = opened("S5606MA", &on, &script);
        let mut source = source.expect("a source");
        source.enumerate().expect("an inventory");
        let mut out = Readings::new();
        source.read(&mut out).expect("a reading");
        assert_eq!(rpm(&out, "acpi/asus/fan/cpu"), Some(3600.0));
        assert_eq!(rpm(&out, "acpi/asus/fan/gpu"), Some(3500.0));
        assert_eq!(script.lock().expect("not poisoned").asked.len(), 1);

        script
            .lock()
            .expect("not poisoned")
            .answers
            .push((Device::SecondFan, Outcome::Answered(0x0001_0021)));
        let mut out = Readings::new();
        source.read(&mut out).expect("a reading");
        assert_eq!(
            rpm(&out, "acpi/asus/fan/gpu"),
            Some(3500.0),
            "offered again"
        );
        assert_eq!(script.lock().expect("not poisoned").asked.len(), 1);

        source.asked_at = Instant::now().checked_sub(ASK_EVERY);
        let mut out = Readings::new();
        source.read(&mut out).expect("a reading");
        assert_eq!(rpm(&out, "acpi/asus/fan/gpu"), Some(3300.0));
        let script = script.lock().expect("not poisoned");
        assert_eq!(script.asked.len(), 2);
        assert_eq!(script.asked[1], [Device::CpuFan, Device::SecondFan]);
    }

    /// A fan the firmware does not report - bit 16 clear, or "unsupported" -
    /// is not offered; an answer the decoding does not take later is a
    /// missing reading, and no failure.
    #[test]
    fn an_absent_fan_is_not_offered_and_an_odd_answer_is_missing() {
        let on = Arc::new(AtomicBool::new(false));
        let script = Arc::new(Mutex::new(Script {
            answers: vec![
                (Device::CpuFan, Outcome::Answered(0x0001_0010)),
                (Device::SecondFan, Outcome::Answered(0)),
            ],
            ..Script::default()
        }));
        let (source, status) = opened("S5606MA", &on, &script);
        let mut source = source.expect("a source");
        let inventory = source.enumerate().expect("an inventory");
        assert_eq!(inventory.sensors.len(), 1);
        assert_eq!(status.get().expect("said").sensors, ["acpi/asus/fan/cpu"]);

        script
            .lock()
            .expect("not poisoned")
            .answers
            .push((Device::CpuFan, Outcome::Answered(0x0003_0010)));
        source.asked_at = Instant::now().checked_sub(ASK_EVERY);
        let mut out = Readings::new();
        source.read(&mut out).expect("answered, so no failure");
        assert_eq!(
            out.get(&SensorId::new("acpi/asus/fan/cpu").expect("an id"))
                .map(|value| value.status),
            Some(SensorStatus::Unavailable)
        );
        assert_eq!(source.failed_passes, 0);
    }

    /// Passes without an answer are missing readings; after three in a row
    /// the source stops asking and says why, and asks nothing more.
    #[test]
    fn repeated_timeouts_stop_the_asking() {
        let on = Arc::new(AtomicBool::new(false));
        let script = notebook_script();
        let (source, status) = opened("S5606MA", &on, &script);
        let mut source = source.expect("a source");
        source.enumerate().expect("an inventory");
        {
            let mut script = script.lock().expect("not poisoned");
            script.answers.push((Device::CpuFan, Outcome::TimedOut));
            script.answers.push((Device::SecondFan, Outcome::Busy));
        }
        for pass in 1..=FAILED_PASSES_BEFORE_STOP {
            source.asked_at = Instant::now().checked_sub(ASK_EVERY);
            let mut out = Readings::new();
            assert!(source.read(&mut out).is_err(), "pass {pass}");
            assert_eq!(rpm(&out, "acpi/asus/fan/cpu"), None);
        }
        let said = status.get().expect("said");
        assert_eq!(said.state, "stopped");
        assert_eq!(said.reason.as_deref(), Some("no_answer"));
        assert_eq!(said.sensors.len(), 2, "still named");

        let asked = script.lock().expect("not poisoned").asked.len();
        source.asked_at = None;
        assert!(source.read(&mut Readings::new()).is_err());
        assert!(!source.changed(), "a listed model stays stopped");
        assert_eq!(script.lock().expect("not poisoned").asked.len(), asked);

        let record = status.record();
        assert_eq!(record.instance.as_deref(), Some("ACPI\\PNP0C14\\ATK_0"));
        assert_eq!(record.answered, 2);
        assert_eq!(record.unanswered, 6);
    }

    /// Refusals that are not timeouts stop with `failed`.
    #[test]
    fn repeated_refusals_stop_with_failed() {
        let on = Arc::new(AtomicBool::new(false));
        let script = Arc::new(Mutex::new(Script {
            answers: vec![
                (Device::CpuFan, Outcome::Failed("refused".to_owned())),
                (Device::SecondFan, Outcome::Failed("refused".to_owned())),
            ],
            ..Script::default()
        }));
        let (source, status) = opened("S5606MA", &on, &script);
        let mut source = source.expect("a source");
        for _ in 0..FAILED_PASSES_BEFORE_STOP {
            assert!(source.changed(), "unsettled asks are asked again");
            assert_eq!(
                source.enumerate().expect("nothing").sensors,
                [] as [SensorDescriptor; 0]
            );
        }
        let said = status.get().expect("said");
        assert_eq!(said.state, "stopped");
        assert_eq!(said.reason.as_deref(), Some("failed"));
        assert!(!source.changed());
    }

    /// Another ASUS model: the interface is opened, nothing asked while the
    /// switch is off; on, the closed set of three fans is asked once and
    /// those reported are read, marked "from tables"; off again, nothing.
    #[test]
    fn an_unlisted_model_is_asked_only_while_switched_on() {
        let on = Arc::new(AtomicBool::new(false));
        let script = Arc::new(Mutex::new(Script {
            answers: vec![
                (Device::CpuFan, Outcome::Answered(0x0001_0020)),
                (Device::SecondFan, Outcome::Answered(asus::UNSUPPORTED)),
                (Device::MidFan, Outcome::Answered(0x0001_0018)),
            ],
            ..Script::default()
        }));
        let (source, status) = opened("UX3405MA", &on, &script);
        let mut source = source.expect("a source");
        assert_eq!(status.get().expect("said").state, "off");

        assert!(source.changed());
        assert_eq!(
            source.enumerate().expect("nothing").sensors,
            [] as [SensorDescriptor; 0]
        );
        source.read(&mut Readings::new()).expect("nothing to read");
        assert!(!source.changed());
        {
            let script = script.lock().expect("not poisoned");
            assert_eq!(script.opened, 1, "the interface is described");
            assert!(script.asked.is_empty(), "nothing asked while off");
        }
        let said = status.get().expect("said");
        assert!(!said.listed);
        assert_eq!(said.state, "off");
        assert_eq!(said.same_firmware, None);
        assert_eq!(status.sources(), [] as [hwcockpit_ipc::SourceTrust; 0]);

        on.store(true, Ordering::SeqCst);
        assert!(source.changed());
        let inventory = source.enumerate().expect("sensors");
        let ids: Vec<&str> = inventory.sensors.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["acpi/asus/fan/cpu", "acpi/asus/fan/mid"]);
        assert_eq!(
            script.lock().expect("not poisoned").asked[0],
            [Device::CpuFan, Device::SecondFan, Device::MidFan]
        );
        assert_eq!(status.get().expect("said").state, "reading");
        let marked = status.sources();
        assert_eq!(marked.len(), 1);
        assert_eq!(marked[0].prefix, "acpi/asus/");
        assert_eq!(marked[0].trust, "from-tables");
        let mut out = Readings::new();
        source.read(&mut out).expect("a reading");
        assert_eq!(rpm(&out, "acpi/asus/fan/mid"), Some(2400.0));

        let changes = status.changes();
        on.store(false, Ordering::SeqCst);
        assert!(source.changed());
        assert_eq!(
            source.enumerate().expect("nothing").sensors,
            [] as [SensorDescriptor; 0]
        );
        assert_eq!(status.get().expect("said").state, "off");
        assert!(status.changes() > changes, "system.changed is said");
        let asked = script.lock().expect("not poisoned").asked.len();
        source.read(&mut Readings::new()).expect("nothing to read");
        assert_eq!(script.lock().expect("not poisoned").asked.len(), asked);
    }

    /// An ASUS machine without the interface offers nothing and says why;
    /// another maker's machine has no source at all.
    #[test]
    fn without_the_interface_nothing_is_offered() {
        let on = Arc::new(AtomicBool::new(true));
        let script = Arc::new(Mutex::new(Script {
            open_fails: Some(AtkError::NoClass),
            ..Script::default()
        }));
        let (source, status) = opened("ROG STRIX B550-F GAMING", &on, &script);
        let mut source = source.expect("a source on an ASUS machine");
        assert_eq!(
            source.enumerate().expect("nothing").sensors,
            [] as [SensorDescriptor; 0]
        );
        let said = status.get().expect("said");
        assert_eq!(said.state, "no_interface");
        assert_eq!(said.reason.as_deref(), Some("no_class"));
        assert_eq!(
            script.lock().expect("not poisoned").asked,
            [] as [Vec<Device>; 0]
        );

        assert_eq!(not_opened(&AtkError::AccessDenied), "access_denied");
        assert_eq!(
            not_opened(&AtkError::NoAtkInstance { found: Vec::new() }),
            "no_instance"
        );

        let opener: Opener =
            Box::new(|| -> Box<dyn Firmware> { panic!("another maker's machine is never opened") });
        let other = open_with(
            Some(&hwcockpit_ipc::BoardInfo {
                maker: Some("Micro-Star International Co., Ltd.".to_owned()),
                product: Some("S5606MA".to_owned()),
            }),
            None,
            Box::new(|| true),
            opener,
        );
        assert!(other.source.is_none());
        let said = other.status.get().expect("said");
        assert_eq!(said.state, "unlisted");
        assert!(!said.listed);
    }

    /// The switch follows the configuration in force.
    #[test]
    fn the_switch_follows_the_configuration() {
        let scratch = crate::testing::Scratch::new();
        let settings = Settings::new(
            crate::settings::Store::at(scratch.path()),
            hwcockpit_config::Config::default(),
        );
        let mut switch = following(settings.clone());
        assert!(!switch());
        settings
            .writable()
            .expect("writable")
            .amend("test", |config| config.general.asus_firmware_fans = true)
            .expect("stored");
        assert!(switch());
    }

    #[test]
    fn the_identifiers_name_what_the_firmware_names() {
        assert_eq!(sensor_id(Device::CpuFan), "acpi/asus/fan/cpu");
        assert_eq!(sensor_id(Device::SecondFan), "acpi/asus/fan/gpu");
        assert_eq!(sensor_id(Device::MidFan), "acpi/asus/fan/mid");
    }
}
