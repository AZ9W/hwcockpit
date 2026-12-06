// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The outputs of the USB devices ADR-0182 writes: the Arctic fan
//! controller, the MSI CoreLiquid coolers, the NZXT Kraken X42 to X72.
//!
//! The devices' readings come from their source on a sampler thread
//! ([`super::UsbBackend`]); their outputs are offered here, on the writable
//! side behind the hardware lock, under the same prefix `hid`. The protocol -
//! which bytes are a duty, which are the original state, what plays it back -
//! is `hwcockpit_hw::controller::writing`'s; what is here is when to write,
//! what is saved, and the gate.
//!
//! # Written by a thread per device (ADR-0236)
//!
//! No call into a device is made here, under the hardware lock or on the
//! loop's thread: each attached device gets a writer of its own the first
//! time something of it is taken over or handed back ([`writer`]), which
//! owns its HID link. A write to an MSI cooler takes about two and a half
//! seconds at worst - its configuration read, then sent - and two of them in
//! one pass were enough to pass the watchdog's patience and the suspend's
//! budget.
//!
//! - **A write** leaves the duty in the writer's mailbox and returns; what
//!   the device made of it is told a pass later - the next [`Backend::write`]
//!   of the output returns the error the last one met. ADR-0223 counts
//!   those as it counts any refused write.
//! - **Taking over** waits: the original state is asked of the writer and
//!   waited for (`Timing::first_wait` and `Timing::answer_margin`), because
//!   rule 1 wants it saved before the first write. Once per takeover, and
//!   after a wake ([`Backend::recapture`]).
//! - **A hand-back** is asked of the writer and waited for until a deadline:
//!   the one a caller hands [`Backend::restore_until`] or
//!   [`Backend::restore_many`], `Timing::hand_back_wait` for
//!   [`Backend::restore`]. [`Backend::restore_many`] asks every device at
//!   once and waits for them together, so two slow devices cost one deadline.
//!   Complete is what it was: the original sent - an Arctic channel's at
//!   half at least ("How each family hands back") - and the send returned
//!   without an error - for the Kraken X, the writer has stopped sending.
//!   Past the deadline the answer is [`BackendError::Pending`]: the saved
//!   state stays, so `state\restore.json` keeps it, and the writer goes on;
//!   a later pass lets go of it once the writer confirms
//!   (`UsbOutputs::let_go_of_the_confirmed`).
//! - **A writer inside a call** for longer than `Timing::patience` refuses
//!   its device's writes, which makes them outputs that can no longer be
//!   driven (ADR-0223, A), and nothing else waits for it.
//! - **Somebody else's write** is looked for by the writer, which owns the
//!   link; [`Backend::displaced`] hands out what it found.
//! - **The proof run's check** ([`Backend::as_found`]) answers
//!   [`BackendError::Pending`] until the writer has looked.
//!
//! # The gate (ADR-0182; ADR-0173)
//!
//! Every output is offered writable, and with `prove_first` until a proof
//! run has passed on its device on this machine (`crate::proven`): the plan
//! leaves it with its device, and the emergency rule, which drives only what
//! the plan assigns, does not take it either. What writes to it meanwhile is
//! the proof run (`proof.start`), which drives one output with a fan and a
//! speed sensor, hands it back and watches the device take it again. The
//! window marks the outputs "Gerät ungeprüft" until then
//! (`crate::ipc::handlers::sensors::marked`), and a calibration or an
//! identification is refused on them (`unproven`). Once the proof has passed
//! every output of the device is regulated: the proof's own check - the
//! speed follows the duty, or the run fails - stands for ADR-0173's S2 here.
//!
//! # The Kraken X's firmware (ADR-0288)
//!
//! The template supports one firmware version of the Kraken X42 to X72,
//! 6.2.0, and calls every other untested (`KrakenV2.cs`, lines 43 and 111).
//! A cooler is asked for its version once, when it is listed
//! (`UsbOutputs::ask_firmware`): by a writer started for the question, which
//! owns the link as every call into a device does (ADR-0236), waited for
//! until `Timing::firmware_wait` and [`FIRMWARE_MARGIN`] have passed, and
//! ended again. Only a cooler that answered exactly that version is offered
//! `writable`; one that answered another, or none, is offered
//! `writable: false`, the window says why
//! (`crate::ipc::handlers::sensors::marked`, the code `firmware`), and a
//! takeover of it is refused here as well. A proof kept for the device does
//! not change that. A cooler asked once is not asked again while it stays
//! under the same path: one that did not answer stays read only until it is
//! plugged in again or the service starts again.
//!
//! # A pump
//!
//! An output that is a pump by the device's word (the Kraken's, the S360's),
//! and every channel of an MSI model whose pump the template does not
//! name, is offered with its floor as its lowest duty and without a stop,
//! and is never sent less (`writing::PUMP_FLOOR`; ADR-0019, ADR-0079). In an
//! emergency the regulation drives it to 100 % like every output it holds:
//! none of these has an automatic of its own the rule could hand it to
//! (`automatic_of_its_own: false`, ADR-0182).
//!
//! # The saved state
//!
//! One per output, its kind the family's (`hid-arctic-v1`,
//! `hid-msi-cooler-v1`, `hid-kraken-x-v1`), its cells:
//!
//! | Cells | What |
//! |---|---|
//! | `0x00`-`0x01` | the USB vendor identifier, little endian |
//! | `0x02`-`0x03` | the USB product identifier, little endian |
//! | `0x04`-`0x0B` | the fingerprint of the serial number, little endian (`Identity`) |
//! | `0x0C` | the channel, as the protocol counts it |
//! | `0x0D`- | what the output held: the Arctic's duty, an MSI fan's sixteen bytes, nothing for the Kraken |
//!
//! A state is handed back to the device of that identity, wherever it is
//! numbered now: the places `hid/<slug>/<n>` are not kept across a restart
//! with two alike.
//!
//! # How each family hands back (ADR-0182, "How each writer hands back")
//!
//! - **The Arctic** - the ten duties of its report are its whole state: the
//!   output's duty, saved before the first write, is sent again - at half at
//!   least (`writing::ARCTIC_HAND_BACK_FLOOR`, ADR-0254), since nothing
//!   regulates the channel afterwards and the duty found may be nought. The
//!   saved state keeps the duty as found; the proof run's check
//!   ([`Backend::as_found`]) and the look after a wake ([`Backend::recapture`])
//!   take the floored duty for what the hand-back left
//!   (`writing::Held::handed_back`). One exception to rule 1, for an output
//!   without an automatic of its own; every hand-back's command is built by
//!   `writing::commands`, so the stop, `--restore-only`, the watchdog's, the
//!   one after somebody else's write, the one before a sleep, the proof
//!   run's and the writer's after a panic all send it.
//! - **An MSI cooler** - its configuration is read before the first write and
//!   the fan's sixteen bytes are sent again; the template's "Bios" is not.
//! - **The Kraken X** - nothing is sent any more, and the cooler falls back
//!   to its own control after five seconds - on the word of the template's
//!   comment alone (`KrakenV2.cs`, line 160) until a device shows it. While
//!   an output holds a duty, the duty is sent again every [`RESEND`].
//!
//! # Devices that come and go
//!
//! Listed when the writable side is enumerated: at the start, a rescan and a
//! wake. A device plugged in between is read by its source at once and
//! offered here from the next of those; one that goes keeps its saved states
//! until it is back or the run ends - a hand-back that cannot reach it fails,
//! and the state file keeps the state (`crate::restore`).

mod writer;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use hwcockpit_engine::backend::{
    Backend, BackendError, ControlDescriptor, Inventory, OriginalState, Readings, SensorSource,
};
use hwcockpit_engine::model::{ControlId, Duty, SensorId};
use hwcockpit_hw::HwError;
use hwcockpit_hw::controller::nzxt::KrakenXFirmware;
use hwcockpit_hw::controller::writing::{self, Held, Identity, Output, Wanted, Written};
use hwcockpit_hw::controller::{self, Family};
use hwcockpit_hw::hid::DeviceInfo;
use tracing::{info, warn};

use super::{Bus, Found, Machine, WrittenDevice};
use crate::proven::Proven;
use writer::{DeviceWriter, Look, Ticket, failed};

/// Prefix of these outputs' identifiers, shared with their source.
const PREFIX: &str = "hid";

/// How often a Kraken X duty is sent again while an output holds it:
/// HardwareCockpit's choice, well inside the five seconds after which the cooler
/// falls back (`KrakenV2.cs`, line 160).
pub(crate) const RESEND: Duration = Duration::from_secs(2);

/// How much longer than the question itself the listing waits for a Kraken
/// X's writer to answer with the firmware version (ADR-0288): the question's
/// own send, which takes at most a second (`hidapi` 2.6.7,
/// `src/windows_native/mod.rs`, `write`).
const FIRMWARE_MARGIN: Duration = Duration::from_secs(1);

/// The cells before what an output held.
const HEADER: usize = 13;

/// How long things take, apart so that a test need not wait for them.
#[derive(Debug, Clone, Copy)]
struct Timing {
    /// The Kraken X's resend: [`RESEND`].
    resend: Duration,
    /// How long the Arctic's report may lag behind a command before a report
    /// that disagrees with it counts as somebody else's write: a little over
    /// two of its pushes, "every ~1 second" (`README.MD`).
    settled: Duration,
    /// How long a first read waits for the Arctic's push.
    first_wait: Duration,
    /// How long the check after a hand-back waits for the Arctic's next push.
    check_wait: Duration,
    /// How often an MSI cooler's configuration is read again, to see whether
    /// somebody else wrote it.
    look_every: Duration,
    /// The shortest time between two writes of an MSI cooler's configuration
    /// for a duty that falls: HardwareCockpit's choice, because whether the cooler
    /// keeps what it is sent in its flash the template does not say. A duty
    /// that rises, 100 % and a hand-back go at once.
    msi_spacing: Duration,
    /// How often a writer looks at its device while nothing wakes it: once a
    /// second, as the loop's passes looked before the writers had threads of
    /// their own (ADR-0236).
    tick: Duration,
    /// How long a Kraken X's answer to the firmware question is waited for,
    /// over the at most ten reports it is looked for in (ADR-0288): HardwareCockpit's
    /// choice, a little over a pushed report's wait - how often the cooler
    /// pushes its status the template does not say.
    firmware_wait: Duration,
    /// How much longer than the read itself a takeover waits for the
    /// writer's answer: the writer may be inside another call when it is
    /// asked - a write to an MSI cooler, its configuration read and sent,
    /// takes about two and a half seconds at worst (ADR-0236).
    answer_margin: Duration,
    /// How long [`Backend::restore`] waits for the writer to confirm a
    /// hand-back: an MSI cooler's - its configuration read, then sent - takes
    /// about two and a half seconds at worst, as long as a hand-back took
    /// when it was made in the caller's turn, so no caller waits longer than
    /// it did then.
    hand_back_wait: Duration,
    /// How long one call into a device may take before its writer counts as
    /// stuck: twice the longest any call is told to wait (the check's) - a
    /// write takes at most a second (`hidapi` 2.6.7,
    /// `src/windows_native/mod.rs`, `write`).
    patience: Duration,
}

const TIMING: Timing = Timing {
    resend: RESEND,
    settled: Duration::from_millis(2500),
    first_wait: Duration::from_millis(1500),
    check_wait: Duration::from_millis(2500),
    look_every: Duration::from_secs(10),
    msi_spacing: Duration::from_secs(3),
    tick: Duration::from_secs(1),
    firmware_wait: Duration::from_millis(1500),
    answer_margin: Duration::from_millis(2500),
    hand_back_wait: Duration::from_millis(2500),
    patience: Duration::from_secs(5),
};

/// How often a wait for several writers looks whether they have answered.
const LOOK_AGAIN: Duration = Duration::from_millis(5);

/// What a Kraken X42 to X72 said when it was asked for its firmware version
/// (ADR-0288).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Asked {
    /// Not asked: every other family, a cooler that could not be opened,
    /// and one whose question did not get through.
    #[default]
    Not,
    /// Asked, and none of its reports was the answer.
    Silent,
    /// Asked, and this is what it answered.
    Version(KrakenXFirmware),
}

impl Asked {
    /// The version it answered, where it answered one.
    fn version(self) -> Option<KrakenXFirmware> {
        match self {
            Self::Version(version) => Some(version),
            Self::Not | Self::Silent => None,
        }
    }
}

/// One device of a written family, as the last listing found it.
struct Attached {
    /// `hid/<slug>/<n>`.
    prefix: String,
    /// Maker and model, `NZXT Kraken X`.
    title: String,
    written: Written,
    identity: Identity,
    info: DeviceInfo,
    /// Started at the first takeover or hand-back; ended when the device
    /// goes, or is found under another path.
    writer: Option<DeviceWriter>,
    /// Whether the writer was said to be inside a call that has not come
    /// back.
    stuck_said: bool,
    /// What a Kraken X answered the firmware question with (ADR-0288).
    firmware: Asked,
}

impl Attached {
    /// Whether its firmware keeps it from being written (ADR-0288): a Kraken
    /// X42 to X72 that did not answer exactly the version the template
    /// supports. Every other family is not asked and not kept.
    fn other_firmware(&self) -> bool {
        self.written == Written::KrakenX
            && !self
                .firmware
                .version()
                .is_some_and(KrakenXFirmware::written)
    }
}

/// An output whose original state is held.
#[derive(Debug, Clone)]
struct Taken {
    identity: Identity,
    written: Written,
    output: Output,
    /// What it held before the first write.
    held: Held,
    /// The duty this run last asked of the writer; `None` while nothing of
    /// this run's is on it - adopted from the file, handed back, or found
    /// holding somebody else's duty.
    wanted: Option<u8>,
    /// The duty this run last asked for, kept through a hand-back: a device
    /// that still holds it after a wake had a hand-back that did not get
    /// through, and its saved state stands (ADR-0067).
    last: Option<u8>,
    /// A hand-back asked of the writer and not yet confirmed, by its ticket.
    returning: Option<Ticket>,
}

/// The outputs of the USB devices ADR-0182 writes (the module's head).
pub(crate) struct UsbOutputs {
    bus: Box<dyn Bus>,
    found: Found,
    proven: Proven,
    attached: Vec<Attached>,
    listed: bool,
    taken: BTreeMap<ControlId, Taken>,
    displaced: Vec<ControlId>,
    /// Checks after a hand-back asked of a writer and not yet answered
    /// ([`Backend::as_found`]): the device asked, and the ticket.
    checks: BTreeMap<ControlId, (Identity, Ticket)>,
    /// The last ticket handed out.
    tickets: Ticket,
    timing: Timing,
}

impl std::fmt::Debug for UsbOutputs {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("UsbOutputs")
            .field("devices", &self.attached.len())
            .field("taken", &self.taken.len())
            .finish_non_exhaustive()
    }
}

/// A duty as the whole percent a command carries.
fn whole(duty: Duty) -> u8 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a duty is clamped to 0..=100 by `Duty::new`, so its rounding fits a u8"
    )]
    let percent = duty.percent().round().clamp(0.0, 100.0) as u8;
    percent
}

/// The saved state of an output, as the file carries it (the module's head).
fn state_of(taken: &Taken) -> OriginalState {
    let mut cells = Vec::with_capacity(HEADER + 16);
    cells.extend(taken.identity.vendor_id.to_le_bytes());
    cells.extend(taken.identity.product_id.to_le_bytes());
    cells.extend(taken.identity.serial.to_le_bytes());
    cells.push(taken.output.channel.code());
    cells.extend(taken.held.bytes());
    OriginalState {
        kind: taken.written.kind().to_owned(),
        bytes: (0u32..).zip(cells).collect(),
    }
}

/// A saved state read back: the device, its family, the output and what it
/// held.
///
/// # Errors
///
/// [`BackendError::Unsupported`] for a kind these outputs do not save, cells
/// that are not in order, a model HardwareCockpit does not write, or what was held
/// in a shape not its family's.
fn saved_of(state: &OriginalState) -> Result<(Identity, Written, Output, Held), BackendError> {
    let refused = |why: &str| {
        BackendError::Unsupported(format!("a state of the kind `{}` that {why}", state.kind))
    };
    let in_order = state
        .bytes
        .iter()
        .zip(0u32..)
        .all(|((address, _), at)| *address == at);
    if !in_order || state.bytes.len() < HEADER {
        return Err(refused("is not laid out as the USB outputs save it"));
    }
    let cells: Vec<u8> = state.bytes.iter().map(|(_, value)| *value).collect();
    // The header: vendor and product, little endian, the serial in eight
    // bytes, the channel; what the output held after it.
    let Some((&[v0, v1, p0, p1, s0, s1, s2, s3, s4, s5, s6, s7, channel], held)) =
        cells.split_first_chunk::<HEADER>()
    else {
        return Err(refused("is not laid out as the USB outputs save it"));
    };
    let identity = Identity {
        vendor_id: u16::from_le_bytes([v0, v1]),
        product_id: u16::from_le_bytes([p0, p1]),
        serial: u64::from_le_bytes([s0, s1, s2, s3, s4, s5, s6, s7]),
    };
    let written = controller::model(identity.vendor_id, identity.product_id)
        .and_then(|model| model.family)
        .and_then(Family::written)
        .ok_or_else(|| refused("names a device HardwareCockpit does not write"))?;
    if written.kind() != state.kind {
        return Err(refused("names a device of another family"));
    }
    let output = written
        .output_on(channel)
        .ok_or_else(|| refused("names a channel the device does not have"))?;
    let held =
        Held::from_bytes(written, held).ok_or_else(|| refused("holds bytes of another shape"))?;
    Ok((identity, written, output, held))
}

impl UsbOutputs {
    /// The outputs over the machine's HID bus, publishing what they find in
    /// `found` and asking `proven` which devices have passed their proof.
    pub(crate) fn open(found: Found, proven: Proven) -> Self {
        Self::over(Box::new(Machine::default()), found, proven)
    }

    /// The outputs by themselves, for a recovery run (`--restore-only`):
    /// nothing is offered that anybody would see, and what the state file
    /// names is handed back.
    pub(crate) fn alone() -> Self {
        Self::open(Found::default(), Proven::default())
    }

    /// The outputs over any bus.
    pub(crate) fn over(bus: Box<dyn Bus>, found: Found, proven: Proven) -> Self {
        Self {
            bus,
            found,
            proven,
            attached: Vec::new(),
            listed: false,
            taken: BTreeMap::new(),
            displaced: Vec::new(),
            checks: BTreeMap::new(),
            tickets: 0,
            timing: TIMING,
        }
    }

    /// Lists the devices of the written families again, keeping the writers
    /// of the ones still there under the same path.
    fn list(&mut self) {
        self.listed = true;
        let interfaces = match self.bus.interfaces() {
            Ok(interfaces) => interfaces,
            Err(problem) => {
                warn!(%problem, "the USB devices cannot be listed - their outputs are not offered");
                self.attached.clear();
                self.found.set_written(Vec::new());
                return;
            }
        };
        let mut next = Vec::new();
        for found in controller::found(&interfaces) {
            let Some(written) = found.model.family.and_then(Family::written) else {
                continue;
            };
            let identity = Identity::of(&found.device);
            if let Some(at) = self
                .attached
                .iter()
                .position(|known| known.identity == identity)
            {
                let mut kept = self.attached.swap_remove(at);
                kept.prefix = found.prefix();
                if kept.info.path != found.device.path {
                    // A device under another path is another handle: its
                    // writer ends, and one is started for it afresh.
                    kept.writer = None;
                    kept.stuck_said = false;
                    kept.firmware = Asked::Not;
                }
                kept.info = found.device.clone();
                next.push(kept);
                continue;
            }
            next.push(Attached {
                prefix: found.prefix(),
                title: found.model.title(),
                written,
                identity,
                info: found.device.clone(),
                writer: None,
                stuck_said: false,
                firmware: Asked::Not,
            });
        }
        next.sort_by(|left, right| left.prefix.cmp(&right.prefix));
        self.attached = next;
        for at in 0..self.attached.len() {
            self.ask_firmware(at);
        }
        self.found.set_written(
            self.attached
                .iter()
                .map(|device| WrittenDevice {
                    prefix: device.prefix.clone(),
                    identity: device.identity.word(),
                    title: device.title.clone(),
                    firmware: device.firmware.version().map(|version| version.to_string()),
                    other_firmware: device.other_firmware(),
                })
                .collect(),
        );
    }

    /// Asks a Kraken X42 to X72 that has not been asked yet for its firmware
    /// version (ADR-0288; the module's head). Nothing happens for any other
    /// family, for a cooler asked before, and for one whose writer runs -
    /// something of it is held, so it was asked.
    ///
    /// A cooler that cannot be opened stays unasked and is tried at the next
    /// listing; one that was asked and gave no answer in time is not asked
    /// again.
    fn ask_firmware(&mut self, at: usize) {
        let Some(device) = self.attached.get(at) else {
            return;
        };
        if device.written != Written::KrakenX
            || device.firmware != Asked::Not
            || device.writer.is_some()
        {
            return;
        }
        let prefix = device.prefix.clone();
        let ticket = self.ticket();
        let deadline = Instant::now() + self.timing.firmware_wait + FIRMWARE_MARGIN;
        let answered = match self.writer(at) {
            Ok(writer) => {
                writer.look(ticket, Look::Firmware);
                // The look's own answer says only that the thread is done;
                // the version is told apart. A question that did not get
                // through in time counts as asked and not answered.
                let _ = writer.wait_looked(ticket, deadline);
                match writer.firmware() {
                    Asked::Not => Asked::Silent,
                    answered => answered,
                }
            }
            Err(problem) => {
                warn!(
                    prefix = %prefix,
                    %problem,
                    "a Kraken X cannot be opened to ask for its firmware - its outputs are not written (ADR-0288)"
                );
                return;
            }
        };
        let Some(device) = self.attached.get_mut(at) else {
            return;
        };
        // The writer was started for the question alone: it ends, and the
        // first takeover starts one as for every device.
        device.writer = None;
        device.firmware = answered;
        match answered.version() {
            Some(version) if version.written() => info!(
                prefix = %prefix,
                %version,
                "a Kraken X answers the firmware version the template supports"
            ),
            Some(version) => warn!(
                prefix = %prefix,
                %version,
                supported = %KrakenXFirmware::SUPPORTED,
                "a Kraken X answers another firmware version than the template supports - its outputs are read and not written (ADR-0288)"
            ),
            None => warn!(
                prefix = %prefix,
                "a Kraken X did not say its firmware version - its outputs are read and not written (ADR-0288)"
            ),
        }
    }

    /// The device and output a control names.
    fn locate(&self, control: &ControlId) -> Result<(usize, Output), BackendError> {
        self.attached
            .iter()
            .enumerate()
            .find_map(|(at, device)| {
                let key = control
                    .as_str()
                    .strip_prefix(device.prefix.as_str())?
                    .strip_prefix('/')?;
                Some((at, device.written.output(key)?))
            })
            .ok_or_else(|| BackendError::Unknown(control.as_str().to_owned()))
    }

    /// The attached device of an identity.
    fn device_of(&self, identity: Identity) -> Option<usize> {
        self.attached
            .iter()
            .position(|device| device.identity == identity)
    }

    /// The next ticket.
    fn ticket(&mut self) -> Ticket {
        self.tickets = self.tickets.wrapping_add(1);
        self.tickets
    }

    /// The device's writer, started now if it is not; handed a link opened
    /// afresh where it asks for one.
    fn writer(&mut self, at: usize) -> Result<&DeviceWriter, HwError> {
        let device = self
            .attached
            .get_mut(at)
            .ok_or_else(|| HwError::NotFound("the device is not attached".to_owned()))?;
        if let Some(writer) = &device.writer {
            // One that does not open now is opened at the next call; the
            // writer answers meanwhile that it is not open.
            if writer.wants_link()
                && let Ok(link) = self.bus.open(&device.info)
            {
                writer.relink(link);
            }
        } else {
            let link = self.bus.open(&device.info)?;
            let started = DeviceWriter::start(&device.prefix, device.written, link, self.timing)
                .map_err(|problem| {
                    HwError::Access(format!("its writer did not start: {problem}"))
                })?;
            device.writer = Some(started);
        }
        device
            .writer
            .as_ref()
            .ok_or_else(|| HwError::Access("its writer is not running".to_owned()))
    }

    /// The writer of a device, if it runs; nothing is started.
    fn running(&self, at: usize) -> Option<&DeviceWriter> {
        self.attached
            .get(at)
            .and_then(|device| device.writer.as_ref())
    }

    /// The controls held on a device.
    fn held_on(&self, identity: Identity) -> Vec<(ControlId, Taken)> {
        self.taken
            .iter()
            .filter(|(_, taken)| taken.identity == identity)
            .map(|(control, taken)| (control.clone(), taken.clone()))
            .collect()
    }

    /// Asks the writer to hand an output back. `None` where nothing is
    /// held, or the writer had confirmed it already; otherwise the device
    /// and the ticket the answer comes under.
    fn ask_hand_back(
        &mut self,
        control: &ControlId,
    ) -> Result<Option<(usize, Ticket)>, BackendError> {
        let Some(taken) = self.taken.get(control).cloned() else {
            return Ok(None);
        };
        let at = self.device_of(taken.identity).ok_or_else(|| {
            BackendError::Access(format!(
                "{control} - the device is not attached; its saved state is kept"
            ))
        })?;
        // A hand-back asked for before and answered since is settled by
        // that answer, not asked for again - unless it was a refusal.
        if let Some(ticket) = taken.returning
            && let Some(answer) = self.running(at).and_then(|writer| writer.handed(ticket))
            && self.settle_hand_back(control, answer).is_ok()
        {
            return Ok(None);
        }
        let ticket = match self.taken.get(control).and_then(|taken| taken.returning) {
            Some(ticket) => ticket,
            None => self.ticket(),
        };
        let writer = self.writer(at).map_err(|error| failed(control, &error))?;
        if writer.dead() {
            return Err(BackendError::Access(format!(
                "{control} - the writer of its device has ended"
            )));
        }
        writer.hand_back(control, taken.output, taken.held, ticket);
        if let Some(kept) = self.taken.get_mut(control) {
            kept.returning = Some(ticket);
            kept.wanted = None;
        }
        Ok(Some((at, ticket)))
    }

    /// What a writer answered to a hand-back, taken in: confirmed, the
    /// output is let go of; refused, it stays held and may be asked again.
    fn settle_hand_back(
        &mut self,
        control: &ControlId,
        answer: Result<(), BackendError>,
    ) -> Result<(), BackendError> {
        match answer {
            Ok(()) => {
                self.taken.remove(control);
                Ok(())
            }
            Err(problem) => {
                if let Some(kept) = self.taken.get_mut(control) {
                    kept.returning = None;
                }
                Err(problem)
            }
        }
    }

    /// Lets go of every output whose hand-back a writer confirmed after its
    /// caller stopped waiting; the state file follows on the same pass
    /// (`Driver::settle` in `crates/hwcockpitd/src/restore.rs`).
    fn let_go_of_the_confirmed(&mut self) {
        let returning: Vec<(ControlId, Identity, Ticket)> = self
            .taken
            .iter()
            .filter_map(|(control, taken)| {
                Some((control.clone(), taken.identity, taken.returning?))
            })
            .collect();
        for (control, identity, ticket) in returning {
            let answer = self
                .device_of(identity)
                .and_then(|at| self.running(at))
                .and_then(|writer| writer.handed(ticket));
            match answer.map(|answer| self.settle_hand_back(&control, answer)) {
                Some(Ok(())) => info!(
                    control = control.as_str(),
                    "a USB output's hand-back is confirmed after all"
                ),
                Some(Err(problem)) => warn!(
                    control = control.as_str(),
                    %problem,
                    "a USB output's hand-back failed after its caller stopped waiting"
                ),
                None => {}
            }
        }
    }

    /// Waits until every writer has nothing in hand. For the tests, which
    /// look at the made-up devices after a write.
    #[cfg(test)]
    fn quiet(&self) -> bool {
        self.attached
            .iter()
            .filter_map(|device| device.writer.as_ref())
            .all(|writer| writer.quiet(Duration::from_secs(5)))
    }

    /// Ends every writer and waits for it: a run that "crashed" in a test,
    /// whose threads must not go on reading the made-up devices beside the
    /// next run's.
    #[cfg(test)]
    fn end(&self) -> bool {
        self.attached
            .iter()
            .filter_map(|device| device.writer.as_ref())
            .all(|writer| writer.stop(Duration::from_secs(5)))
    }
}

impl SensorSource for UsbOutputs {
    fn id(&self) -> &str {
        PREFIX
    }

    /// The outputs of every device of a written family that is attached,
    /// each with `prove_first` until its device has passed its proof run
    /// here, and a Kraken X's `writable` only at the firmware version the
    /// template supports (ADR-0288). Lists the devices again, and touches
    /// none of them but a Kraken X not asked for its version yet.
    fn enumerate(&mut self) -> Result<Inventory, BackendError> {
        self.list();
        let controls = self
            .attached
            .iter()
            .flat_map(|device| {
                let proven = self.proven.holds_device(&device.identity.word());
                let writable = !device.other_firmware();
                device.written.outputs().iter().filter_map(move |output| {
                    Some(ControlDescriptor {
                        id: ControlId::new(format!("{}/{}", device.prefix, output.key)).ok()?,
                        name: format!("{} {}", device.title, output.name),
                        // A pump is offered with its floor and no stop
                        // (ADR-0019, ADR-0079); the plan lifts a minimum
                        // below it.
                        min_duty: Duty::new(f32::from(output.floor())),
                        supports_zero: !output.pump,
                        stopping_needs_release: false,
                        // At 100 % in an emergency, as ADR-0182 decided for
                        // a cooler's pump: no automatic the rule could hand
                        // these to.
                        automatic_of_its_own: false,
                        // Its hand-back sends the duty it was found at - an
                        // Arctic channel's at half at least (ADR-0254) -,
                        // which knows nothing of the temperature: nothing
                        // regulates it there (ADR-0223).
                        no_firmware_automatic: true,
                        calibrate_first: false,
                        consent_first: false,
                        prove_first: !proven,
                        consented: false,
                        writable,
                        tachometer: SensorId::new(format!(
                            "{}/{}",
                            device.prefix, output.tachometer
                        ))
                        .ok(),
                    })
                })
            })
            .collect();
        Ok(Inventory {
            sensors: Vec::new(),
            controls,
        })
    }

    /// Reads nothing - the readings are the source's, and the devices are
    /// the writers'. Collects what the writers found - somebody else's
    /// write, a hand-back confirmed late -, hands a writer that lost its
    /// link a new one, and says once when a writer is inside a call that
    /// has not come back.
    fn read(&mut self, _out: &mut Readings) -> Result<(), BackendError> {
        for device in &mut self.attached {
            let Some(writer) = &device.writer else {
                continue;
            };
            if writer.wants_link()
                && let Ok(link) = self.bus.open(&device.info)
            {
                writer.relink(link);
            }
            for control in writer.displaced() {
                if let Some(taken) = self.taken.get_mut(&control) {
                    taken.wanted = None;
                }
                if !self.displaced.contains(&control) {
                    self.displaced.push(control);
                }
            }
            let stuck = writer.stuck(self.timing.patience);
            if stuck && !device.stuck_said {
                warn!(
                    prefix = %device.prefix,
                    waited_ms = self.timing.patience.as_millis(),
                    "a call into a USB device has not come back - its outputs wait for it, nothing else does"
                );
            } else if !stuck && device.stuck_said {
                info!(prefix = %device.prefix, "the call into the USB device has come back");
            }
            device.stuck_said = stuck;
        }
        self.let_go_of_the_confirmed();
        Ok(())
    }
}

impl Backend for UsbOutputs {
    /// Leaves the duty - a pump's never below its floor - in the writer's
    /// mailbox where it changed, and returns what the last write of the
    /// output met. Refused while the writer has ended or is inside a call
    /// that has not come back.
    fn write(&mut self, control: &ControlId, duty: Duty) -> Result<(), BackendError> {
        let Some(taken) = self.taken.get(control).cloned() else {
            return Err(BackendError::Unsupported(format!(
                "{control} - nothing may be written before its original state is saved"
            )));
        };
        let at = self.device_of(taken.identity).ok_or_else(|| {
            BackendError::Access(format!("{control} - the device is not attached"))
        })?;
        let percent = whole(duty).clamp(taken.output.floor(), 100);
        let patience = self.timing.patience;
        let writer = self.writer(at).map_err(|error| failed(control, &error))?;
        if writer.dead() {
            return Err(BackendError::Access(format!(
                "{control} - the writer of its device has ended"
            )));
        }
        if writer.stuck(patience) {
            return Err(BackendError::Access(format!(
                "{control} - a call into its device has not come back"
            )));
        }
        let error = writer.take_error(control);
        if taken.wanted != Some(percent) || error.is_some() || taken.returning.is_some() {
            writer.want(control, taken.output, taken.held, percent);
        }
        if let Some(kept) = self.taken.get_mut(control) {
            kept.wanted = Some(percent);
            kept.last = Some(percent);
            kept.returning = None;
        }
        error.map_or(Ok(()), Err)
    }

    /// Asks the writer for the hand-back and waits for it up to
    /// `Timing::hand_back_wait`; a control with nothing held is not an
    /// error.
    ///
    /// # Errors
    ///
    /// [`BackendError::Pending`] when the writer had not confirmed by then;
    /// the state stays saved, and the writer goes on.
    fn restore(&mut self, control: &ControlId) -> Result<(), BackendError> {
        self.restore_many(std::slice::from_ref(control), None)
            .pop()
            .unwrap_or(Ok(()))
    }

    /// As [`Backend::restore`], waiting until `deadline`.
    fn restore_until(
        &mut self,
        control: &ControlId,
        deadline: Instant,
    ) -> Result<(), BackendError> {
        self.restore_many(std::slice::from_ref(control), Some(deadline))
            .pop()
            .unwrap_or(Ok(()))
    }

    /// Asks every device's writer at once and waits for them together,
    /// until `deadline` or, without one, `Timing::hand_back_wait`: two slow
    /// devices cost one deadline, not two (ADR-0236, ADR-0199). What is not
    /// confirmed by then is [`BackendError::Pending`].
    fn restore_many(
        &mut self,
        controls: &[ControlId],
        deadline: Option<Instant>,
    ) -> Vec<Result<(), BackendError>> {
        let deadline = deadline.unwrap_or_else(|| Instant::now() + self.timing.hand_back_wait);
        let mut answers: Vec<Option<Result<(), BackendError>>> = Vec::new();
        let mut waiting: Vec<(usize, ControlId, usize, Ticket)> = Vec::new();
        for (place, control) in controls.iter().enumerate() {
            match self.ask_hand_back(control) {
                Ok(Some((at, ticket))) => {
                    answers.push(None);
                    waiting.push((place, control.clone(), at, ticket));
                }
                Ok(None) => answers.push(Some(Ok(()))),
                Err(problem) => answers.push(Some(Err(problem))),
            }
        }
        while !waiting.is_empty() {
            let mut still = Vec::new();
            for (place, control, at, ticket) in waiting {
                match self.running(at).and_then(|writer| writer.handed(ticket)) {
                    Some(answer) => {
                        let settled = self.settle_hand_back(&control, answer);
                        if let Some(slot) = answers.get_mut(place) {
                            *slot = Some(settled);
                        }
                    }
                    None => still.push((place, control, at, ticket)),
                }
            }
            waiting = still;
            // A writer inside a call that has not come back is not waited
            // for: its hand-back stays asked, and the answer is pending.
            let patience = self.timing.patience;
            let all_stuck = waiting.iter().all(|(_, _, at, _)| {
                self.running(*at)
                    .is_none_or(|writer| writer.stuck(patience) || writer.dead())
            });
            if waiting.is_empty() || all_stuck || Instant::now() >= deadline {
                break;
            }
            for (_, _, at, _) in &waiting {
                if let Some(device) = self.attached.get(*at)
                    && let Some(writer) = &device.writer
                    && writer.wants_link()
                    && let Ok(link) = self.bus.open(&device.info)
                {
                    writer.relink(link);
                }
            }
            if let Some(writer) = waiting.first().and_then(|(_, _, at, _)| self.running(*at)) {
                writer.wait_a_little(LOOK_AGAIN);
            }
        }
        for (place, control, _, _) in waiting {
            if let Some(slot) = answers.get_mut(place) {
                *slot = Some(Err(BackendError::Pending(format!(
                    "{control} - its device has not confirmed the hand-back; its writer goes on with it"
                ))));
            }
        }
        answers
            .into_iter()
            .map(|answer| answer.unwrap_or(Ok(())))
            .collect()
    }

    fn displaced(&mut self) -> Vec<ControlId> {
        std::mem::take(&mut self.displaced)
    }

    /// Asks the writer what the device holds and keeps the output's part of
    /// it, before anything is sent (AGENTS.md, rule 1) - waiting for the
    /// answer, once per takeover. Idempotent. Not behind the gate: the proof
    /// run that opens it writes through here.
    fn prepare(&mut self, control: &ControlId) -> Result<(), BackendError> {
        if self.taken.contains_key(control) {
            return Ok(());
        }
        if !self.listed {
            self.list();
        }
        let (at, output) = self.locate(control)?;
        let Some((identity, written, other_firmware)) = self
            .attached
            .get(at)
            .map(|device| (device.identity, device.written, device.other_firmware()))
        else {
            return Err(BackendError::Unknown(control.as_str().to_owned()));
        };
        if other_firmware {
            // Offered `writable: false`, so nothing should come this far;
            // refused here too, because this is where a write begins.
            return Err(BackendError::Unsupported(format!(
                "{control} - its cooler did not answer the firmware version {} the write is known for, so nothing is written (ADR-0288)",
                KrakenXFirmware::SUPPORTED
            )));
        }
        // The Arctic's other channels as they stand, unless something is held
        // on it already - then HardwareCockpit's own duties are the ones it knows.
        let nothing_held = self.held_on(identity).is_empty();
        let ticket = self.ticket();
        let deadline = Instant::now() + self.timing.first_wait + self.timing.answer_margin;
        let writer = self.writer(at).map_err(|error| failed(control, &error))?;
        writer.look(
            ticket,
            Look::Original {
                output,
                nothing_held,
            },
        );
        let now = writer
            .wait_looked(ticket, deadline)
            .ok_or_else(|| {
                BackendError::Access(format!(
                    "{control} - the device did not say in time what it holds, so nothing is written"
                ))
            })?
            .map_err(|problem| BackendError::Access(format!("{control}: {problem}")))?
            .ok_or_else(|| {
                BackendError::Access(format!(
                    "{control} - the device did not say what it holds, so nothing is written"
                ))
            })?;
        let held = now.held(&output).ok_or_else(|| {
            BackendError::Unsupported(format!("{control} - not an output of its device"))
        })?;
        info!(
            control = control.as_str(),
            "a USB output is taken over - what it holds is saved first"
        );
        self.taken.insert(
            control.clone(),
            Taken {
                identity,
                written,
                output,
                held,
                wanted: None,
                last: None,
                returning: None,
            },
        );
        Ok(())
    }

    /// After a wake: the devices are opened afresh, and an output handed back
    /// before the sleep whose device now holds something else - neither what
    /// it held, nor what the hand-back sent for it (an Arctic channel found
    /// below half at half, ADR-0254), nor this run's last duty - has that
    /// saved as its original (ADR-0067). The Arctic loses its duties when its power goes while the
    /// machine sleeps; the Kraken X has nothing to save. Every device is
    /// asked at once, and waited for together.
    fn recapture(&mut self) -> Vec<ControlId> {
        for device in &mut self.attached {
            let Some(writer) = &device.writer else {
                continue;
            };
            match self.bus.open(&device.info) {
                Ok(link) => writer.relink(link),
                Err(problem) => warn!(
                    prefix = %device.prefix,
                    %problem,
                    "a written USB device could not be opened again after the wake"
                ),
            }
        }
        let returned: Vec<(ControlId, Taken)> = self
            .taken
            .iter()
            .filter(|(_, taken)| taken.wanted.is_none() && taken.written != Written::KrakenX)
            .map(|(control, taken)| (control.clone(), taken.clone()))
            .collect();
        let deadline = Instant::now() + self.timing.first_wait + self.timing.answer_margin;
        let mut asked = Vec::new();
        for (control, taken) in returned {
            let Some(at) = self.device_of(taken.identity) else {
                continue;
            };
            let ticket = self.ticket();
            match self.writer(at) {
                Ok(writer) => {
                    writer.look(ticket, Look::Afresh);
                    asked.push((control, taken, at, ticket));
                }
                Err(problem) => warn!(
                    control = control.as_str(),
                    %problem,
                    "could not look at the USB output again after the wake - the saved state stands"
                ),
            }
        }
        let mut afresh = Vec::new();
        for (control, taken, at, ticket) in asked {
            let answer = self
                .running(at)
                .and_then(|writer| writer.wait_looked(ticket, deadline));
            let Some(Ok(Some(now))) = answer else {
                warn!(
                    control = control.as_str(),
                    "could not look at the USB output again after the wake - the saved state stands"
                );
                continue;
            };
            let current = now.held(&taken.output);
            let ours = taken.last.and_then(|duty| {
                writing::after(&now, &[(taken.output, Wanted::Duty(duty))]).held(&taken.output)
            });
            // What the hand-back before the sleep left is nothing the device
            // set: an Arctic channel found below half holds half after it
            // (ADR-0254), and the saved state keeps the duty as found.
            let handed_back = Some(taken.held.handed_back());
            if current == Some(taken.held)
                || current == handed_back
                || (current.is_some() && current == ours)
            {
                continue;
            }
            let Some(fresh) = current else { continue };
            info!(
                control = control.as_str(),
                "the device has set this output since the sleep - its original state is saved afresh"
            );
            if let Some(kept) = self.taken.get_mut(&control) {
                kept.held = fresh;
                kept.last = None;
            }
            afresh.push(control);
        }
        afresh
    }

    fn saved_states(&self) -> Vec<(ControlId, OriginalState)> {
        self.taken
            .iter()
            .map(|(control, taken)| (control.clone(), state_of(taken)))
            .collect()
    }

    /// Takes a state an earlier run of this boot saved, for the device of
    /// its identity. Nothing is sent by adopting.
    ///
    /// # Errors
    ///
    /// [`BackendError::Unsupported`] for a state these outputs do not save,
    /// one saved for another output than the control names, and where no
    /// device of its identity is attached - the state file then keeps it.
    fn adopt(&mut self, control: &ControlId, state: &OriginalState) -> Result<(), BackendError> {
        let (identity, written, output, held) = saved_of(state)?;
        if !control.as_str().ends_with(&format!("/{}", output.key)) {
            return Err(BackendError::Unsupported(format!(
                "{control} - the state saved for it is of {}",
                output.key
            )));
        }
        // A pause hands back and adopts what the file holds again.
        if self.taken.contains_key(control) {
            return Ok(());
        }
        if !self.listed {
            self.list();
        }
        if self.device_of(identity).is_none() {
            return Err(BackendError::Unsupported(format!(
                "{control} - no device of its identity ({}) is attached",
                identity.word()
            )));
        }
        self.taken.insert(
            control.clone(),
            Taken {
                identity,
                written,
                output,
                held,
                wanted: None,
                last: None,
                returning: None,
            },
        );
        Ok(())
    }

    /// Whether the device holds again what the output held - the third part
    /// of a proof run (ADR-0173) -, as the hand-back sent it: an Arctic
    /// channel found below half at half (ADR-0254,
    /// `writing::Held::handed_back`). The writer is asked to look - the
    /// Arctic for a report pushed after the question, an MSI cooler for its
    /// configuration - and until it has, the answer is
    /// [`BackendError::Pending`], which the proof run asks again on
    /// (`crates/hwcockpitd/src/calibrating.rs`). The Kraken X is handed back
    /// when nothing is sent to it, which is all that can be said of it -
    /// whether it then runs by itself, the fourth part shows by its speed.
    fn as_found(
        &mut self,
        control: &ControlId,
        state: &OriginalState,
    ) -> Result<bool, BackendError> {
        let (identity, written, output, held) = saved_of(state)?;
        if let Some(taken) = self.taken.get(control) {
            if taken.wanted.is_some() {
                return Ok(false);
            }
            if taken.returning.is_some() {
                return Err(BackendError::Pending(format!(
                    "{control} - its hand-back is not confirmed yet"
                )));
            }
        }
        if written == Written::KrakenX {
            return Ok(true);
        }
        let at = self.device_of(identity).ok_or_else(|| {
            BackendError::Access(format!("{control} - the device is not attached"))
        })?;
        if let Some((asked, ticket)) = self.checks.get(control).copied()
            && asked == identity
        {
            let Some(answer) = self.running(at).and_then(|writer| writer.looked(ticket)) else {
                return Err(BackendError::Pending(format!(
                    "{control} - its device is being looked at"
                )));
            };
            self.checks.remove(control);
            let now = answer
                .map_err(|problem| BackendError::Access(format!("{control}: {problem}")))?
                .ok_or_else(|| {
                    BackendError::Access(format!(
                        "{control} - the device did not say what it holds"
                    ))
                })?;
            // Against what the hand-back sent, not what was found: a channel
            // found below half and handed back at half has passed.
            return Ok(now.held(&output) == Some(held.handed_back()));
        }
        let ticket = self.ticket();
        let writer = self.writer(at).map_err(|error| failed(control, &error))?;
        writer.look(ticket, Look::Check);
        self.checks.insert(control.clone(), (identity, ticket));
        Err(BackendError::Pending(format!(
            "{control} - its device is being looked at"
        )))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use hwcockpit_hw::controller::Link;
    use hwcockpit_hw::hid::{Command, Query};

    use super::*;

    /// What a made-up device of a written family holds and was sent - the
    /// fixture rule 1's tests run against, built from the template's lines.
    #[derive(Debug, Default)]
    struct State {
        /// The Arctic's duties.
        duties: [u8; 10],
        /// The MSI cooler's configuration answers, duty half and temperature
        /// half.
        configuration: Option<(Vec<u8>, Vec<u8>)>,
        /// Reports waiting to be read.
        queued: std::collections::VecDeque<Vec<u8>>,
        /// Whether the Arctic pushes a report whenever one is waited for.
        pushing: bool,
        /// Whether it takes what it is sent; a device that does not follow
        /// keeps what it had.
        deaf: bool,
        /// How long every command takes to go: a slow device, as an MSI
        /// cooler is at its worst.
        slow: Duration,
        /// Whether a command is refused.
        refusing: bool,
        /// Every command, as sent.
        sent: Vec<Vec<u8>>,
        /// What a Kraken X answers the firmware question with; `None` for
        /// one that does not answer.
        firmware: Option<[u8; 3]>,
        /// Every question, as asked.
        asked: Vec<Vec<u8>>,
    }

    #[derive(Clone)]
    struct Made {
        family: Written,
        state: Arc<Mutex<State>>,
    }

    impl Made {
        fn arctic() -> Self {
            Self {
                family: Written::Arctic,
                state: Arc::new(Mutex::new(State {
                    duties: [30, 35, 40, 45, 50, 55, 60, 65, 70, 75],
                    pushing: true,
                    ..State::default()
                })),
            }
        }

        fn msi(s360: bool) -> Self {
            let mut duty = vec![0u8; 64];
            duty[..2].copy_from_slice(&[0xD0, 0x32]);
            let mut temperature = vec![0u8; 64];
            temperature[..2].copy_from_slice(&[0xD0, 0x33]);
            for (fan, number) in (0..5).zip(0u8..) {
                let at = 2 + 8 * fan;
                duty[at] = 1;
                temperature[at] = 1;
                for point in 1u8..8 {
                    duty[at + usize::from(point)] = 30 + number + point;
                    temperature[at + usize::from(point)] = 20 + 10 * point;
                }
            }
            Self {
                family: Written::CoreLiquid { s360 },
                state: Arc::new(Mutex::new(State {
                    configuration: Some((duty, temperature)),
                    ..State::default()
                })),
            }
        }

        /// A Kraken X of the firmware the template supports.
        fn kraken() -> Self {
            Self::kraken_of(Some([6, 2, 0]))
        }

        /// A Kraken X that answers the firmware question with this version,
        /// or not at all.
        fn kraken_of(firmware: Option<[u8; 3]>) -> Self {
            Self {
                family: Written::KrakenX,
                state: Arc::new(Mutex::new(State {
                    firmware,
                    ..State::default()
                })),
            }
        }

        /// Every question it was asked.
        fn asked(&self) -> Vec<Vec<u8>> {
            self.lock().asked.clone()
        }

        fn lock(&self) -> std::sync::MutexGuard<'_, State> {
            self.state.lock().expect("the made-up device")
        }

        /// What it holds, in bytes a test compares.
        fn holds(&self) -> Vec<u8> {
            let state = self.lock();
            match self.family {
                Written::Arctic => state.duties.to_vec(),
                Written::CoreLiquid { .. } => state
                    .configuration
                    .as_ref()
                    .map(|(duty, temperature)| {
                        duty[2..42]
                            .iter()
                            .chain(&temperature[2..42])
                            .copied()
                            .collect()
                    })
                    .unwrap_or_default(),
                Written::KrakenX => Vec::new(),
            }
        }

        fn sent(&self) -> Vec<Vec<u8>> {
            self.lock().sent.clone()
        }

        fn report(duties: [u8; 10]) -> Vec<u8> {
            let mut report = vec![0u8; 32];
            report[0] = 0x01;
            report[1..11].copy_from_slice(&duties);
            report
        }
    }

    impl Link for Made {
        fn receive(&self, buffer: &mut [u8], timeout: Duration) -> Result<usize, HwError> {
            let mut state = self.lock();
            let report = match state.queued.pop_front() {
                Some(report) => report,
                None if self.family == Written::Arctic && state.pushing && !timeout.is_zero() => {
                    Self::report(state.duties)
                }
                None => return Ok(0),
            };
            buffer[..report.len()].copy_from_slice(&report);
            Ok(report.len())
        }

        fn ask(&self, query: &Query) -> Result<(), HwError> {
            let mut state = self.lock();
            state.asked.push(query.bytes().to_vec());
            if self.family == Written::KrakenX && query.bytes() == [0x10, 0x01] {
                // `KrakenV2.cs`, lines 59-60: 0x11 0x01, the version at
                // 0x11 to 0x13 - behind a status report, as the cooler
                // pushes them.
                let mut status = vec![0u8; 64];
                status[0] = 0x04;
                status[1] = 30;
                state.queued.push_back(status);
                if let Some(version) = state.firmware {
                    let mut answer = vec![0u8; 64];
                    answer[..2].copy_from_slice(&[0x11, 0x01]);
                    answer[0x11..0x14].copy_from_slice(&version);
                    state.queued.push_back(answer);
                }
                return Ok(());
            }
            let answer = state
                .configuration
                .as_ref()
                .and_then(|(duty, temperature)| match query.bytes().get(1) {
                    Some(0x32) => Some(duty.clone()),
                    Some(0x33) => Some(temperature.clone()),
                    _ => None,
                });
            state.queued.extend(answer);
            Ok(())
        }

        fn ask_by_feature(&self, _query: &Query) -> Result<(), HwError> {
            Ok(())
        }

        fn feature(&self, _buffer: &mut [u8]) -> Result<usize, HwError> {
            Ok(0)
        }

        fn send(&self, command: &Command) -> Result<(), HwError> {
            let slow = self.lock().slow;
            std::thread::sleep(slow);
            let mut state = self.lock();
            if state.refusing {
                return Err(HwError::Denied("the device refused the report".to_owned()));
            }
            let bytes = command.bytes().to_vec();
            state.sent.push(bytes.clone());
            if state.deaf {
                return Ok(());
            }
            match (self.family, bytes.as_slice()) {
                (Written::Arctic, [0x01, rest @ ..]) => {
                    state.duties.copy_from_slice(&rest[..10]);
                }
                (Written::CoreLiquid { .. }, [0xD0, second, ..]) => {
                    if let Some((duty, temperature)) = state.configuration.as_mut() {
                        let half = if *second == 0x40 { duty } else { temperature };
                        half[2..42].copy_from_slice(&bytes[2..42]);
                    }
                }
                (Written::KrakenX, [0x02, 0x4D, ..]) => {}
                _ => panic!("a command the template does not show: {bytes:02X?}"),
            }
            Ok(())
        }
    }

    /// A made-up bus with the devices given.
    struct Wired {
        devices: Vec<(DeviceInfo, Made)>,
    }

    impl Bus for Wired {
        fn interfaces(&mut self) -> Result<Vec<DeviceInfo>, HwError> {
            Ok(self.devices.iter().map(|(info, _)| info.clone()).collect())
        }

        fn open(&self, device: &DeviceInfo) -> Result<Box<dyn Link + Send>, HwError> {
            self.devices
                .iter()
                .find(|(info, _)| info.path == device.path)
                .map(|(_, made)| Box::new(made.clone()) as Box<dyn Link + Send>)
                .ok_or_else(|| HwError::NotFound("unplugged".to_owned()))
        }
    }

    fn info(vendor_id: u16, product_id: u16, serial: &str) -> DeviceInfo {
        DeviceInfo {
            vendor_id,
            product_id,
            product: None,
            serial: Some(serial.to_owned()),
            path: format!("{vendor_id:04X}:{product_id:04X}:{serial}"),
            interface: 0,
            usage_page: 0xFF00,
            usage: 1,
        }
    }

    fn arctic_info() -> DeviceInfo {
        info(0x3904, 0xF001, "A")
    }

    fn s360_info() -> DeviceInfo {
        info(0x0DB0, 0x6A05, "M")
    }

    fn kraken_info() -> DeviceInfo {
        info(0x1E71, 0x170E, "K")
    }

    /// What the tests wait for, short: nothing to wait for but the threads.
    const QUICK: Timing = Timing {
        resend: Duration::from_millis(30),
        settled: Duration::ZERO,
        first_wait: Duration::from_millis(1),
        check_wait: Duration::from_millis(1),
        look_every: Duration::ZERO,
        msi_spacing: Duration::from_millis(30),
        tick: Duration::from_millis(5),
        firmware_wait: Duration::from_millis(200),
        answer_margin: Duration::from_secs(2),
        hand_back_wait: Duration::from_secs(2),
        patience: Duration::from_secs(5),
    };

    /// The outputs over made-up devices, with nothing to wait for.
    fn over_all(devices: Vec<(DeviceInfo, Made)>, proven: Proven) -> UsbOutputs {
        let mut outputs = UsbOutputs::over(Box::new(Wired { devices }), Found::default(), proven);
        outputs.timing = QUICK;
        outputs
    }

    /// The outputs over one made-up device, with nothing to wait for.
    fn over(device: DeviceInfo, made: &Made, proven: Proven) -> UsbOutputs {
        over_all(vec![(device, made.clone())], proven)
    }

    fn id(text: &str) -> ControlId {
        ControlId::new(text).expect("an identifier")
    }

    /// Waits until the writers have sent what they were asked.
    fn settled(outputs: &UsbOutputs) {
        assert!(outputs.quiet(), "the writers did not come to rest");
    }

    /// Waits up to two seconds for something to hold.
    fn eventually(mut holds: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if holds() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        holds()
    }

    /// Asks [`Backend::as_found`] until it answers.
    fn checked(outputs: &mut UsbOutputs, control: &ControlId, saved: &OriginalState) -> bool {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match outputs.as_found(control, saved) {
                Err(BackendError::Pending(_)) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                answer => return answer.expect("asked"),
            }
        }
    }

    /// Prepares, writes, waits for the writer, hands back.
    fn take_write_hand_back(outputs: &mut UsbOutputs, control: &ControlId, percent: f32) {
        outputs.enumerate().expect("enumerates");
        outputs.prepare(control).expect("saved first");
        outputs.write(control, Duty::new(percent)).expect("written");
        settled(outputs);
        outputs.restore(control).expect("handed back");
    }

    /// What the one state the outputs hold says the output held.
    fn held_in(outputs: &UsbOutputs) -> Held {
        let states = outputs.saved_states();
        assert_eq!(states.len(), 1, "one state");
        saved_of(&states[0].1).expect("a state of its own").3
    }

    /// Rule 1 for the Arctic, through its writer: the channel's duty, found
    /// above half, is back exactly, and the other nine never moved - not the
    /// template's 30 %.
    #[test]
    fn the_arctic_hands_back_the_duty_it_had() {
        let made = Made::arctic();
        let mut outputs = over(arctic_info(), &made, Proven::default());
        let before = made.holds();
        let control = id("hid/arctic-fan-controller/0/control/6");
        take_write_hand_back(&mut outputs, &control, 90.0);
        assert_eq!(made.holds(), before);
        let sent = made.sent();
        assert_eq!(sent.len(), 2);
        assert_eq!(&sent[0][1..11], &[30, 35, 40, 45, 50, 55, 90, 65, 70, 75]);
        assert_eq!(&sent[1][1..11], &[30, 35, 40, 45, 50, 55, 60, 65, 70, 75]);
        assert!(
            outputs.saved_states().is_empty(),
            "nothing left to hand back"
        );
    }

    /// Rule 1 for the Arctic with ADR-0254's floor, through its writer: a
    /// channel found at nought is handed back at half, the saved state
    /// holds the nought it was found at until then, and the other channels -
    /// below half or not - never moved.
    #[test]
    fn an_arctic_channel_found_below_half_is_handed_back_at_half() {
        let made = Made::arctic();
        made.lock().duties[3] = 0;
        let mut outputs = over(arctic_info(), &made, Proven::default());
        let control = id("hid/arctic-fan-controller/0/control/3");
        outputs.enumerate().expect("enumerates");
        outputs.prepare(&control).expect("saved first");
        assert_eq!(held_in(&outputs), Held::Arctic(0), "saved as found");
        outputs.write(&control, Duty::new(90.0)).expect("written");
        settled(&outputs);
        assert_eq!(held_in(&outputs), Held::Arctic(0), "still while driven");
        outputs.restore(&control).expect("handed back");
        assert_eq!(made.holds(), vec![30, 35, 40, 50, 50, 55, 60, 65, 70, 75]);
        let sent = made.sent();
        assert_eq!(sent.len(), 2);
        assert_eq!(&sent[0][1..11], &[30, 35, 40, 90, 50, 55, 60, 65, 70, 75]);
        assert_eq!(&sent[1][1..11], &[30, 35, 40, 50, 50, 55, 60, 65, 70, 75]);
        assert!(
            outputs.saved_states().is_empty(),
            "nothing left to hand back"
        );
    }

    /// Rule 1 for an MSI cooler, through its writer: the fan's
    /// configuration is back byte for byte - not the mode "Bios", and its
    /// duties below half not raised: ADR-0254's floor is the Arctic's alone.
    #[test]
    fn an_msi_cooler_hands_back_the_configuration_it_had() {
        let made = Made::msi(true);
        let mut outputs = over(s360_info(), &made, Proven::default());
        let before = made.holds();
        let control = id("hid/coreliquid-s360/0/control/0");
        outputs.enumerate().expect("enumerates");
        outputs.prepare(&control).expect("saved first");
        outputs.write(&control, Duty::new(45.0)).expect("written");
        settled(&outputs);
        assert_ne!(made.holds(), before, "the write changed the configuration");
        outputs.restore(&control).expect("handed back");
        assert_eq!(made.holds(), before);
        assert!(
            made.sent()
                .iter()
                .all(|command| matches!(command[1], 0x40 | 0x41))
        );
    }

    /// Rule 1 for the Kraken X: after the hand-back nothing is sent to it any
    /// more, however long its writer runs - the cooler falls back by itself
    /// (`KrakenV2.cs`, line 160).
    #[test]
    fn a_kraken_x_handed_back_is_sent_nothing_more() {
        let made = Made::kraken();
        let mut outputs = over(kraken_info(), &made, Proven::default());
        // No resend between the write and the hand-back.
        outputs.timing.resend = Duration::from_secs(60);
        let control = id("hid/kraken-x/0/control/0");
        take_write_hand_back(&mut outputs, &control, 40.0);
        assert_eq!(made.sent(), vec![vec![0x02, 0x4D, 0x00, 0x00, 40]]);
        std::thread::sleep(Duration::from_millis(40));
        let mut readings = Readings::new();
        for _ in 0..3 {
            outputs.read(&mut readings).expect("reads");
        }
        assert_eq!(made.sent().len(), 1, "no send after the hand-back");
        assert_eq!(
            outputs.saved_states(),
            [] as [(ControlId, OriginalState); 0]
        );
    }

    /// The Kraken X's duty is sent again before it lapses, while it is held -
    /// by its writer, on the writer's own clock, whether or not the loop
    /// writes it; the same duty written again is not a second wish.
    #[test]
    fn a_kraken_x_duty_is_sent_again_before_it_lapses() {
        let made = Made::kraken();
        let mut outputs = over(kraken_info(), &made, Proven::default());
        outputs.timing.resend = Duration::from_millis(150);
        let pump = id("hid/kraken-x/0/control/pump");
        outputs.enumerate().expect("enumerates");
        outputs.prepare(&pump).expect("saved");
        outputs.write(&pump, Duty::new(80.0)).expect("written");
        outputs.write(&pump, Duty::new(80.0)).expect("written");
        settled(&outputs);
        assert_eq!(made.sent().len(), 1);
        assert!(
            eventually(|| made.sent().len() >= 3),
            "sent again by the writer, twice, with no write of the loop's"
        );
        assert_eq!(made.sent()[1], vec![0x02, 0x4D, 0x40, 0x00, 80]);
    }

    /// The pump's floor: a duty below it is sent as the floor, and the pump
    /// is offered without a stop and with its floor as its lowest duty.
    #[test]
    fn a_pump_is_never_sent_less_than_its_floor() {
        let made = Made::kraken();
        let mut outputs = over(kraken_info(), &made, Proven::default());
        outputs.timing.resend = Duration::from_secs(60);
        let inventory = outputs.enumerate().expect("enumerates");
        let pump = inventory
            .controls
            .iter()
            .find(|control| control.id.as_str() == "hid/kraken-x/0/control/pump")
            .expect("the pump");
        assert!(!pump.supports_zero);
        assert!((pump.min_duty.percent() - 60.0).abs() < f32::EPSILON);
        assert!(!pump.automatic_of_its_own, "to 100 % in an emergency");
        let fans = inventory
            .controls
            .iter()
            .find(|control| control.id.as_str() == "hid/kraken-x/0/control/0")
            .expect("the fans");
        assert!(fans.supports_zero);

        let pump = pump.id.clone();
        outputs.prepare(&pump).expect("saved");
        outputs.write(&pump, Duty::new(0.0)).expect("written");
        settled(&outputs);
        assert_eq!(made.sent()[0][4], 60);
        // The emergency rule's duty goes through as it is.
        outputs.write(&pump, Duty::FULL).expect("written");
        settled(&outputs);
        assert_eq!(made.sent()[1][4], 100);

        let made = Made::msi(true);
        let mut outputs = over(s360_info(), &made, Proven::default());
        let pump = id("hid/coreliquid-s360/0/control/4");
        outputs.enumerate().expect("enumerates");
        outputs.prepare(&pump).expect("saved");
        outputs.write(&pump, Duty::new(10.0)).expect("written");
        settled(&outputs);
        let duties = &made.sent()[0];
        // The fifth fan's duty half starts at 2 + 4 * 8: the mode "Custom",
        // then the floor at its first two points.
        assert_eq!(&duties[34..37], &[3, 60, 60]);
    }

    /// The gate: every output stays with its device until its proof run has
    /// passed here; then the plan may regulate them all.
    #[test]
    fn the_outputs_wait_for_their_device_s_proof() {
        let made = Made::kraken();
        let proven = Proven::default();
        let found = Found::default();
        let mut outputs = UsbOutputs::over(
            Box::new(Wired {
                devices: vec![(kraken_info(), made)],
            }),
            found.clone(),
            proven.clone(),
        );
        let inventory = outputs.enumerate().expect("enumerates");
        assert_eq!(inventory.controls.len(), 2);
        assert!(inventory.controls.iter().all(|control| control.writable));
        assert!(inventory.controls.iter().all(|control| control.prove_first));
        // Nothing regulates them once handed back (ADR-0223): said by
        // the descriptor, which the lost source's full speed goes by.
        assert!(
            inventory
                .controls
                .iter()
                .all(|control| control.no_firmware_automatic && !control.automatic_of_its_own)
        );
        assert_eq!(
            inventory.controls[1]
                .tachometer
                .as_ref()
                .map(SensorId::as_str),
            Some("hid/kraken-x/0/fan/0")
        );
        assert_eq!(inventory.controls[0].name, "NZXT Kraken X Pump");
        let device = found
            .written_of("hid/kraken-x/0/control/0")
            .expect("published");
        assert!(found.unproven("hid/kraken-x/0/control/0", &proven));

        proven
            .add_device(crate::proven::DeviceProof {
                identity: device.identity.clone(),
                model: device.title.clone(),
                output: "hid/kraken-x/0/control/0".to_owned(),
                date: "2026-10-20".to_owned(),
            })
            .expect("kept");
        let inventory = outputs.enumerate().expect("enumerates");
        assert!(
            inventory
                .controls
                .iter()
                .all(|control| !control.prove_first)
        );
        assert!(!found.unproven("hid/kraken-x/0/control/0", &proven));
    }

    /// ADR-0288: a Kraken X is asked for its firmware version once, when it
    /// is listed, with the template's two bytes and nothing else - and at the
    /// version the template supports its outputs are offered as before.
    #[test]
    fn a_kraken_x_is_asked_for_its_firmware_once_when_it_is_listed() {
        let made = Made::kraken();
        let found = Found::default();
        let mut outputs = UsbOutputs::over(
            Box::new(Wired {
                devices: vec![(kraken_info(), made.clone())],
            }),
            found.clone(),
            Proven::default(),
        );
        outputs.timing = QUICK;
        let inventory = outputs.enumerate().expect("enumerates");
        assert_eq!(made.asked(), vec![vec![0x10, 0x01]]);
        assert!(made.sent().is_empty(), "a question, and no command");
        assert!(inventory.controls.iter().all(|control| control.writable));
        let device = found.written().into_iter().next().expect("published");
        assert_eq!(device.firmware.as_deref(), Some("6.2.0"));
        assert!(!device.other_firmware);
        assert_eq!(
            found.firmware_of("hid/kraken-x/0").as_deref(),
            Some("6.2.0")
        );

        // Listed again under the same path: not asked again.
        outputs.enumerate().expect("enumerates");
        assert_eq!(made.asked().len(), 1);
    }

    /// ADR-0288: a Kraken X that answers another version than 6.2.0, or
    /// none, is offered `writable: false`, and a takeover of it is refused
    /// before anything is sent - though a proof of the device is kept.
    #[test]
    fn a_kraken_x_of_another_firmware_is_read_and_never_written() {
        for (firmware, said) in [
            (Some([6, 2, 1]), Some("6.2.1")),
            (Some([4, 0, 2]), Some("4.0.2")),
            (None, None),
        ] {
            let made = Made::kraken_of(firmware);
            let found = Found::default();
            let proven = Proven::default();
            proven
                .add_device(crate::proven::DeviceProof {
                    identity: Identity::of(&kraken_info()).word(),
                    model: "NZXT Kraken X".to_owned(),
                    output: "hid/kraken-x/0/control/0".to_owned(),
                    date: "2026-10-20".to_owned(),
                })
                .expect("kept");
            let mut outputs = UsbOutputs::over(
                Box::new(Wired {
                    devices: vec![(kraken_info(), made.clone())],
                }),
                found.clone(),
                proven,
            );
            outputs.timing = QUICK;
            let inventory = outputs.enumerate().expect("enumerates");
            assert_eq!(inventory.controls.len(), 2, "still offered, to be read");
            assert!(
                inventory.controls.iter().all(|control| !control.writable),
                "{said:?}: not written"
            );
            let device = found.written().into_iter().next().expect("published");
            assert_eq!(device.firmware.as_deref(), said);
            assert!(device.other_firmware);

            for key in ["hid/kraken-x/0/control/0", "hid/kraken-x/0/control/pump"] {
                let refused = outputs.prepare(&id(key));
                assert!(
                    matches!(refused, Err(BackendError::Unsupported(_))),
                    "{said:?}: {refused:?}"
                );
            }
            assert!(made.sent().is_empty(), "nothing was sent");
            assert_eq!(made.asked().len(), 1, "asked once");
        }
    }

    /// ADR-0288: a Kraken X that could not be opened when it was listed is
    /// not written, and is asked at the next listing that can open it.
    #[test]
    fn a_kraken_x_that_could_not_be_opened_is_asked_at_the_next_listing() {
        /// A bus whose device opens only once it is let.
        struct Shut {
            device: (DeviceInfo, Made),
            open: Arc<std::sync::atomic::AtomicBool>,
        }

        impl Bus for Shut {
            fn interfaces(&mut self) -> Result<Vec<DeviceInfo>, HwError> {
                Ok(vec![self.device.0.clone()])
            }

            fn open(&self, _device: &DeviceInfo) -> Result<Box<dyn Link + Send>, HwError> {
                if self.open.load(std::sync::atomic::Ordering::Acquire) {
                    Ok(Box::new(self.device.1.clone()))
                } else {
                    Err(HwError::Busy("another program holds it".to_owned()))
                }
            }
        }

        let made = Made::kraken();
        let open = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut outputs = UsbOutputs::over(
            Box::new(Shut {
                device: (kraken_info(), made.clone()),
                open: Arc::clone(&open),
            }),
            Found::default(),
            Proven::default(),
        );
        outputs.timing = QUICK;
        let inventory = outputs.enumerate().expect("enumerates");
        assert!(inventory.controls.iter().all(|control| !control.writable));
        assert_eq!(made.asked(), [] as [Vec<u8>; 0]);

        open.store(true, std::sync::atomic::Ordering::Release);
        let inventory = outputs.enumerate().expect("enumerates");
        assert!(inventory.controls.iter().all(|control| control.writable));
        assert_eq!(made.asked(), vec![vec![0x10, 0x01]]);
    }

    /// ADR-0288 asks the Kraken X alone: no other written family is sent a
    /// question when it is listed.
    #[test]
    fn no_other_family_is_asked_when_it_is_listed() {
        let arctic = Made::arctic();
        let cooler = Made::msi(true);
        let mut outputs = over_all(
            vec![
                (arctic_info(), arctic.clone()),
                (s360_info(), cooler.clone()),
            ],
            Proven::default(),
        );
        let inventory = outputs.enumerate().expect("enumerates");
        assert!(inventory.controls.iter().all(|control| control.writable));
        assert_eq!(arctic.asked(), [] as [Vec<u8>; 0]);
        assert_eq!(cooler.asked(), [] as [Vec<u8>; 0]);
        assert_eq!(arctic.sent(), [] as [Vec<u8>; 0]);
        assert_eq!(cooler.sent(), [] as [Vec<u8>; 0]);
    }

    /// ADR-0250, for every written family: a curve that goes blind on one
    /// of their outputs plans full, not the duty the output was found at -
    /// and a fixed duty stored for it still wins.
    #[test]
    fn a_blind_curve_runs_every_family_s_outputs_at_full() {
        use hwcockpit_engine::model::Percent;
        use hwcockpit_engine::regulation::OnError;

        let mut outputs = over_all(
            vec![
                (arctic_info(), Made::arctic()),
                (s360_info(), Made::msi(true)),
                (kraken_info(), Made::kraken()),
            ],
            Proven::default(),
        );
        let mut inventory = outputs.enumerate().expect("enumerates");
        // As though each device had passed its proof run here.
        for control in &mut inventory.controls {
            control.prove_first = false;
        }
        let families = [
            "hid/arctic-fan-controller/",
            "hid/coreliquid-s360/",
            "hid/kraken-x/",
        ];
        for family in families {
            assert!(
                inventory
                    .controls
                    .iter()
                    .any(|control| control.id.as_str().starts_with(family)),
                "{family}"
            );
        }
        let mut config = hwcockpit_config::Config::default();
        config.curves.push(hwcockpit_config::CurveDef::Graph {
            id: "gpu".to_owned(),
            name: "GPU".to_owned(),
            profile: "standard".to_owned(),
            sensor: "gpu/nvidia/0/temp/0".to_owned(),
            points: vec![
                hwcockpit_config::Point {
                    celsius: 30.0,
                    percent: 20.0,
                },
                hwcockpit_config::Point {
                    celsius: 80.0,
                    percent: 100.0,
                },
            ],
            hysteresis: hwcockpit_config::Hysteresis::default(),
            output: hwcockpit_config::Output::Percent,
        });
        for control in &inventory.controls {
            config.profiles[0].assignments.insert(
                control.id.as_str().to_owned(),
                hwcockpit_config::Mode::Curve {
                    curve: "gpu".to_owned(),
                },
            );
        }
        let kept = "hid/arctic-fan-controller/0/control/3";
        config.controls.entry(kept.to_owned()).or_default().on_error =
            Some(hwcockpit_config::OnError::Fixed(70.0));

        let plan = hwcockpit_engine::plan(&config, &inventory);
        assert_eq!(plan.assignments.len(), inventory.controls.len());
        for assignment in &plan.assignments {
            let expected = if assignment.control.as_str() == kept {
                OnError::Fixed(Percent::new(70.0))
            } else {
                OnError::Fixed(Percent::FULL)
            };
            assert_eq!(
                assignment.parameters.on_error,
                expected,
                "{}",
                assignment.control.as_str()
            );
        }
    }

    /// A state saved by a run that ended badly is handed back by the next -
    /// to the device of its identity, wherever it is numbered now.
    #[test]
    fn a_saved_state_is_handed_back_after_a_crash() {
        let made = Made::arctic();
        let before = made.holds();
        let control = id("hid/arctic-fan-controller/0/control/7");
        let states = {
            let mut crashed = over(arctic_info(), &made, Proven::default());
            crashed.enumerate().expect("enumerates");
            crashed.prepare(&control).expect("saved");
            crashed.write(&control, Duty::new(100.0)).expect("written");
            settled(&crashed);
            assert!(crashed.end(), "the crashed run's writer ended");
            crashed.saved_states()
        };
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].1.kind, "hid-arctic-v1");
        assert_eq!(states[0].1.bytes.len(), HEADER + 1);
        assert_ne!(made.holds(), before, "left driven");

        let mut next = over(arctic_info(), &made, Proven::default());
        next.adopt(&states[0].0, &states[0].1).expect("adopted");
        next.restore_until(&control, Instant::now() + Duration::from_secs(1))
            .expect("handed back");
        assert_eq!(made.holds(), before);

        // Not a device that is not there, and not another family's state.
        let mut elsewhere = over(kraken_info(), &Made::kraken(), Proven::default());
        assert!(matches!(
            elsewhere.adopt(&states[0].0, &states[0].1),
            Err(BackendError::Unsupported(_))
        ));
        let mut wrong = states[0].1.clone();
        wrong.kind = "hid-kraken-x-v1".to_owned();
        assert!(matches!(
            next.adopt(&states[0].0, &wrong),
            Err(BackendError::Unsupported(_))
        ));
    }

    /// `--restore-only`: what the file names is handed back by the outputs
    /// by themselves, and the file is gone (AGENTS.md, rule 1).
    #[test]
    fn a_recovery_run_hands_back_what_the_file_names() {
        let scratch = crate::testing::Scratch::new();
        let boot = 1_700_000_000;
        let made = Made::msi(true);
        let before = made.holds();
        let control = id("hid/coreliquid-s360/0/control/4");
        {
            let mut crashed = over(s360_info(), &made, Proven::default());
            crashed.enumerate().expect("enumerates");
            crashed.prepare(&control).expect("saved");
            crashed.write(&control, Duty::new(90.0)).expect("written");
            settled(&crashed);
            assert!(crashed.end(), "the crashed run's writer ended");
            crate::restore::Store::at(scratch.store_path(), boot)
                .save(&crashed.saved_states())
                .expect("saved to the file");
        }
        assert_ne!(made.holds(), before, "left driven");

        let mut backends = hwcockpit_engine::Backends::new();
        backends
            .add(Box::new(over(s360_info(), &made, Proven::default())))
            .expect("the only backend");
        let outcome = crate::recovery::hand_everything_back(
            crate::restore::Store::at(scratch.store_path(), boot),
            &mut backends,
        );
        assert_eq!(
            outcome,
            crate::recovery::Recovered::HandedBack { controls: 1 }
        );
        assert_eq!(made.holds(), before);
        assert!(!scratch.store_path().exists());
    }

    /// `--restore-only` with ADR-0254's floor: an Arctic channel the file
    /// says was found at nought goes back at half - the hand-back from the
    /// file's bytes is the same command as every other.
    #[test]
    fn a_recovery_run_hands_an_arctic_channel_found_below_half_back_at_half() {
        let scratch = crate::testing::Scratch::new();
        let boot = 1_700_000_000;
        let made = Made::arctic();
        made.lock().duties[1] = 0;
        let control = id("hid/arctic-fan-controller/0/control/1");
        {
            let mut crashed = over(arctic_info(), &made, Proven::default());
            crashed.enumerate().expect("enumerates");
            crashed.prepare(&control).expect("saved");
            crashed.write(&control, Duty::new(90.0)).expect("written");
            settled(&crashed);
            assert!(crashed.end(), "the crashed run's writer ended");
            assert_eq!(held_in(&crashed), Held::Arctic(0));
            crate::restore::Store::at(scratch.store_path(), boot)
                .save(&crashed.saved_states())
                .expect("saved to the file");
        }
        assert_eq!(made.holds()[1], 90, "left driven");

        let mut backends = hwcockpit_engine::Backends::new();
        backends
            .add(Box::new(over(arctic_info(), &made, Proven::default())))
            .expect("the only backend");
        let outcome = crate::recovery::hand_everything_back(
            crate::restore::Store::at(scratch.store_path(), boot),
            &mut backends,
        );
        assert_eq!(
            outcome,
            crate::recovery::Recovered::HandedBack { controls: 1 }
        );
        assert_eq!(made.holds(), vec![30, 50, 40, 45, 50, 55, 60, 65, 70, 75]);
        assert!(!scratch.store_path().exists());
    }

    /// The suspend's way: handed back - the channel found at 30 % at half
    /// (ADR-0254) -, adopted again from what the file says, and after the
    /// wake a device that holds what the hand-back left has changed nothing
    /// and keeps the 30 % as its original, while one that lost its duties
    /// has what it holds now saved as its original (ADR-0067) - and is
    /// handed back at half, not at the nought it held after the wake.
    #[test]
    fn a_device_reset_while_the_machine_slept_is_saved_afresh() {
        let made = Made::arctic();
        let mut outputs = over(arctic_info(), &made, Proven::default());
        let control = id("hid/arctic-fan-controller/0/control/0");
        outputs.enumerate().expect("enumerates");
        outputs.prepare(&control).expect("saved");
        outputs.write(&control, Duty::new(80.0)).expect("written");
        settled(&outputs);
        let states = outputs.saved_states();
        outputs
            .restore(&control)
            .expect("handed back before the sleep");
        assert_eq!(made.holds()[0], 50, "found at 30 %, handed back at half");
        outputs
            .adopt(&states[0].0, &states[0].1)
            .expect("still claimed");
        assert!(outputs.recapture().is_empty(), "nothing changed");
        assert_eq!(held_in(&outputs), Held::Arctic(30), "the duty as found");

        // The controller lost its power while the machine slept.
        made.lock().duties = [0; 10];
        assert_eq!(outputs.recapture(), vec![control.clone()]);
        assert_eq!(held_in(&outputs), Held::Arctic(0), "saved afresh");
        outputs.write(&control, Duty::new(80.0)).expect("written");
        settled(&outputs);
        outputs.restore(&control).expect("handed back");
        assert_eq!(
            made.holds(),
            vec![50, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            "what it held after the wake, at half at least"
        );
    }

    /// Somebody else's duty on an output HardwareCockpit holds is found by the
    /// device's writer and reaches `displaced`, once; the service then hands
    /// it back (ADR-0065).
    #[test]
    fn another_program_s_duty_is_noticed() {
        let made = Made::arctic();
        let mut outputs = over(arctic_info(), &made, Proven::default());
        let control = id("hid/arctic-fan-controller/0/control/1");
        outputs.enumerate().expect("enumerates");
        outputs.prepare(&control).expect("saved");
        outputs.write(&control, Duty::new(70.0)).expect("written");
        settled(&outputs);
        {
            let mut state = made.lock();
            state.duties[1] = 20;
            let report = Made::report(state.duties);
            state.queued.push_back(report);
        }
        let mut found = Vec::new();
        assert!(
            eventually(|| {
                outputs.read(&mut Readings::new()).expect("reads");
                found.extend(outputs.displaced());
                !found.is_empty()
            }),
            "found by the writer"
        );
        assert_eq!(found, vec![control.clone()]);
        std::thread::sleep(Duration::from_millis(20));
        outputs.read(&mut Readings::new()).expect("reads");
        assert!(outputs.displaced().is_empty(), "said once");
    }

    /// The proof run's third part: the hand-back is checked on the device by
    /// its writer - pending until it has looked -, and a device that did not
    /// take it is seen not to.
    #[test]
    fn the_hand_back_is_checked_on_the_device() {
        let made = Made::arctic();
        let mut outputs = over(arctic_info(), &made, Proven::default());
        let control = id("hid/arctic-fan-controller/0/control/2");
        outputs.enumerate().expect("enumerates");
        outputs.prepare(&control).expect("saved");
        let saved = outputs.saved_states()[0].1.clone();
        outputs.write(&control, Duty::new(100.0)).expect("written");
        assert!(!checked(&mut outputs, &control, &saved), "still driven");
        settled(&outputs);
        outputs.restore(&control).expect("handed back");
        assert!(matches!(
            outputs.as_found(&control, &saved),
            Err(BackendError::Pending(_))
        ));
        assert!(checked(&mut outputs, &control, &saved));

        // One that ignores what it is sent.
        let made = Made::arctic();
        let mut outputs = over(arctic_info(), &made, Proven::default());
        outputs.enumerate().expect("enumerates");
        outputs.prepare(&control).expect("saved");
        let saved = outputs.saved_states()[0].1.clone();
        outputs.write(&control, Duty::new(100.0)).expect("written");
        settled(&outputs);
        made.lock().duties[2] = 100;
        made.lock().deaf = true;
        outputs.restore(&control).expect("sent");
        assert!(!checked(&mut outputs, &control, &saved));

        // The Kraken X: handed back when nothing is sent.
        let made = Made::kraken();
        let mut outputs = over(kraken_info(), &made, Proven::default());
        let fans = id("hid/kraken-x/0/control/0");
        outputs.enumerate().expect("enumerates");
        outputs.prepare(&fans).expect("saved");
        let saved = outputs.saved_states()[0].1.clone();
        outputs.write(&fans, Duty::new(100.0)).expect("written");
        assert!(!checked(&mut outputs, &fans, &saved));
        outputs.restore(&fans).expect("handed back");
        assert!(checked(&mut outputs, &fans, &saved));
    }

    /// The proof run's third part with ADR-0254's floor: a channel found at
    /// nought and handed back at half has passed - the check is against what
    /// the hand-back sent, not what was found -, and one that still holds
    /// the nought it was found at did not take the hand-back.
    #[test]
    fn the_check_passes_a_channel_found_at_nought_and_handed_back_at_half() {
        let control = id("hid/arctic-fan-controller/0/control/2");
        let made = Made::arctic();
        made.lock().duties[2] = 0;
        let mut outputs = over(arctic_info(), &made, Proven::default());
        outputs.enumerate().expect("enumerates");
        outputs.prepare(&control).expect("saved");
        let saved = outputs.saved_states()[0].1.clone();
        outputs.write(&control, Duty::new(100.0)).expect("written");
        settled(&outputs);
        outputs.restore(&control).expect("handed back");
        assert_eq!(made.holds()[2], 50);
        assert!(checked(&mut outputs, &control, &saved), "half was sent");

        // One that is back at the nought it was found at, the hand-back
        // ignored.
        let made = Made::arctic();
        made.lock().duties[2] = 0;
        let mut outputs = over(arctic_info(), &made, Proven::default());
        outputs.enumerate().expect("enumerates");
        outputs.prepare(&control).expect("saved");
        let saved = outputs.saved_states()[0].1.clone();
        outputs.write(&control, Duty::new(100.0)).expect("written");
        settled(&outputs);
        made.lock().duties[2] = 0;
        made.lock().deaf = true;
        outputs.restore(&control).expect("sent");
        assert!(
            !checked(&mut outputs, &control, &saved),
            "nought is not what was sent"
        );
    }

    /// Nothing is written before the original state is saved, and a device
    /// that is gone keeps its state for later.
    #[test]
    fn no_write_without_a_saved_state_and_none_lost_with_a_device() {
        let made = Made::arctic();
        let mut outputs = over(arctic_info(), &made, Proven::default());
        let control = id("hid/arctic-fan-controller/0/control/0");
        outputs.enumerate().expect("enumerates");
        assert!(matches!(
            outputs.write(&control, Duty::new(50.0)),
            Err(BackendError::Unsupported(_))
        ));
        settled(&outputs);
        assert_eq!(made.sent(), [] as [Vec<u8>; 0]);
        outputs.prepare(&control).expect("saved");
        outputs.write(&control, Duty::new(50.0)).expect("written");

        // Unplugged: listed again, the device is gone.
        outputs.bus = Box::new(Wired {
            devices: Vec::new(),
        });
        outputs.enumerate().expect("enumerates");
        assert!(matches!(
            outputs.restore(&control),
            Err(BackendError::Access(_))
        ));
        assert_eq!(outputs.saved_states().len(), 1, "kept for the file");
    }

    /// An MSI cooler's configuration is not sent for every small fall of the
    /// duty: the fall waits out the spacing in the writer's mailbox, a rise
    /// in its place goes at once, and a fall left there goes once it may,
    /// with no further write of the loop's.
    #[test]
    fn an_msi_cooler_is_not_written_for_every_small_fall() {
        let made = Made::msi(false);
        let mut outputs = over(info(0x0DB0, 0x6A11, "X"), &made, Proven::default());
        outputs.timing.msi_spacing = Duration::from_millis(400);
        let control = id("hid/coreliquid-x360/0/control/2");
        outputs.enumerate().expect("enumerates");
        outputs.prepare(&control).expect("saved");
        outputs.write(&control, Duty::new(80.0)).expect("written");
        settled(&outputs);
        assert_eq!(made.sent().len(), 2, "one configuration, two halves");
        outputs.write(&control, Duty::new(75.0)).expect("held off");
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(made.sent().len(), 2, "the fall waits");
        outputs.write(&control, Duty::new(90.0)).expect("a rise");
        assert!(
            eventually(|| made.sent().len() == 4),
            "the rise goes at once"
        );
        outputs.write(&control, Duty::new(75.0)).expect("later");
        assert_eq!(made.sent().len(), 4);
        assert!(
            eventually(|| made.sent().len() == 6),
            "the fall goes once the spacing has passed"
        );
    }

    /// ADR-0236: a write that takes longer than a pass - an MSI cooler at its
    /// worst - does not hold the caller, and so not the hardware lock it is
    /// called under; the device has the duty a moment later.
    #[test]
    fn a_slow_write_does_not_hold_the_caller() {
        let made = Made::arctic();
        let mut outputs = over(arctic_info(), &made, Proven::default());
        let control = id("hid/arctic-fan-controller/0/control/4");
        outputs.enumerate().expect("enumerates");
        outputs.prepare(&control).expect("saved");
        made.lock().slow = Duration::from_millis(600);
        let started = Instant::now();
        outputs
            .write(&control, Duty::new(90.0))
            .expect("left for the writer");
        assert!(
            started.elapsed() < Duration::from_millis(200),
            "the write waited {:?}",
            started.elapsed()
        );
        assert!(made.sent().is_empty(), "not sent yet");
        settled(&outputs);
        assert_eq!(made.holds()[4], 90);
    }

    /// ADR-0236: a hand-back confirmed inside its deadline is done; one past
    /// it is pending, with the saved state kept, and is let go of on the
    /// pass after the writer confirmed it.
    #[test]
    fn a_hand_back_past_its_deadline_is_pending_and_the_state_kept() {
        let made = Made::arctic();
        let mut outputs = over(arctic_info(), &made, Proven::default());
        let control = id("hid/arctic-fan-controller/0/control/5");
        outputs.enumerate().expect("enumerates");
        outputs.prepare(&control).expect("saved");
        outputs.write(&control, Duty::new(90.0)).expect("written");
        settled(&outputs);
        made.lock().slow = Duration::from_millis(300);

        let until = Instant::now() + Duration::from_millis(50);
        assert!(matches!(
            outputs.restore_until(&control, until),
            Err(BackendError::Pending(_))
        ));
        assert!(
            Instant::now() < until + Duration::from_millis(100),
            "no longer than the deadline"
        );
        assert_eq!(outputs.saved_states().len(), 1, "kept for the file");
        assert!(
            eventually(|| {
                outputs.read(&mut Readings::new()).expect("reads");
                outputs.saved_states().is_empty()
            }),
            "let go of once the writer confirmed"
        );
        assert_eq!(made.holds()[5], 55, "what it held");

        // Inside the deadline: done when the call returns.
        outputs.prepare(&control).expect("saved");
        outputs.write(&control, Duty::new(90.0)).expect("written");
        settled(&outputs);
        outputs
            .restore_until(&control, Instant::now() + Duration::from_secs(2))
            .expect("confirmed");
        assert!(
            outputs.saved_states().is_empty(),
            "nothing left to hand back"
        );
        assert_eq!(made.holds()[5], 55);
    }

    /// ADR-0236: several devices are handed back at once - the suspend's,
    /// the stop's and the panic's way -, so two slow devices cost one
    /// deadline and not two.
    #[test]
    fn two_slow_devices_are_handed_back_inside_one_deadline() {
        let arctic = Made::arctic();
        let cooler = Made::msi(true);
        let mut outputs = over_all(
            vec![
                (arctic_info(), arctic.clone()),
                (s360_info(), cooler.clone()),
            ],
            Proven::default(),
        );
        let fan = id("hid/arctic-fan-controller/0/control/6");
        let pump = id("hid/coreliquid-s360/0/control/4");
        let before = (arctic.holds(), cooler.holds());
        outputs.enumerate().expect("enumerates");
        for control in [&fan, &pump] {
            outputs.prepare(control).expect("saved");
            outputs.write(control, Duty::new(95.0)).expect("written");
        }
        settled(&outputs);
        arctic.lock().slow = Duration::from_millis(500);
        cooler.lock().slow = Duration::from_millis(150);

        // Half a second for the controller, three tenths for the cooler's two
        // halves; one after the other they would not fit.
        let started = Instant::now();
        let answers = outputs.restore_many(
            &[fan.clone(), pump.clone()],
            Some(started + Duration::from_millis(700)),
        );
        assert!(answers.iter().all(Result::is_ok), "{answers:?}");
        assert!(started.elapsed() < Duration::from_millis(700));
        assert_eq!((arctic.holds(), cooler.holds()), before);
    }

    /// ADR-0236: a write the device refused is told on the output's next
    /// write, which asks for the duty again.
    #[test]
    fn a_refused_write_is_told_on_the_next_call() {
        let made = Made::arctic();
        let mut outputs = over(arctic_info(), &made, Proven::default());
        let control = id("hid/arctic-fan-controller/0/control/8");
        outputs.enumerate().expect("enumerates");
        outputs.prepare(&control).expect("saved");
        made.lock().refusing = true;
        outputs
            .write(&control, Duty::new(90.0))
            .expect("left for the writer");
        settled(&outputs);
        assert!(matches!(
            outputs.write(&control, Duty::new(90.0)),
            Err(BackendError::Access(_))
        ));
        made.lock().refusing = false;
        // The duty was asked for again with the error, and goes now.
        assert!(eventually(|| made.holds()[8] == 90));
        settled(&outputs);
        outputs
            .write(&control, Duty::new(90.0))
            .expect("nothing refused since");
    }

    /// ADR-0236: a writer inside a call that does not come back refuses its
    /// device's writes - outputs that can no longer be driven (ADR-0223, A) -
    /// and its hand-back is pending at once rather than waited for.
    #[test]
    fn a_writer_that_does_not_come_back_refuses_its_device_s_writes() {
        let made = Made::arctic();
        let mut outputs = over(arctic_info(), &made, Proven::default());
        outputs.timing.patience = Duration::from_millis(50);
        let control = id("hid/arctic-fan-controller/0/control/9");
        outputs.enumerate().expect("enumerates");
        outputs.prepare(&control).expect("saved");
        made.lock().slow = Duration::from_millis(1500);
        outputs
            .write(&control, Duty::new(90.0))
            .expect("left for the writer");
        std::thread::sleep(Duration::from_millis(150));
        assert!(matches!(
            outputs.write(&control, Duty::new(95.0)),
            Err(BackendError::Access(_))
        ));
        let started = Instant::now();
        assert!(matches!(
            outputs.restore_until(&control, Instant::now() + Duration::from_secs(1)),
            Err(BackendError::Pending(_))
        ));
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "not waited for"
        );
        assert_eq!(outputs.saved_states().len(), 1, "kept for the file");
    }
}
