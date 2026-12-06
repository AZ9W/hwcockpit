// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The NVIDIA cards' coolers, as a backend that can be written (ADR-0175).
//!
//! The card is two backends under one prefix, `gpu/nvidia`: its sensors are
//! read by the sampled half, [`super::NvidiaBackend`], on a sampler thread
//! of their own, and its coolers are offered here, on the writable side,
//! behind the hardware lock - but written by the writer's thread
//! ([`CoolerWriter`]), never by the caller's. The sampled half says its
//! controls are written apart (`controls_written_apart`), so the two may
//! share the prefix.
//!
//! # Shut until the model is proven (ADR-0177, ADR-0188)
//!
//! **A cooler is taken over by its proof run, or once a proof has passed on its
//! card's model.** Until then it is offered with `writable: false`, and
//! [`Backend::prepare`] and [`Backend::write`] refuse it to whatever asks - the
//! plan, a calibration, a rehearsal - but the proof run that holds it
//! (`crate::proven::Proven::on_the_bench`): the one writer that may take it
//! over, to drive it, hand it back and watch the speed return (ADR-0188). A
//! proof that passes is kept for the card's model, PCI device and subsystem
//! (`crate::proven`, ADR-0175): from the next enumeration every cooler of every
//! card of that model is offered `writable: true`.
//!
//! What this backend does as well is hand back: a state an earlier run of
//! this boot saved in `state\restore.json` is adopted at the start and
//! handed back to the card's own automatic (AGENTS.md, rule 1). The writer
//! is started for that, for a proof run - while it watches, so that the
//! cooler has been read when the run first writes - and for a takeover: a
//! run with none of the three starts no thread and makes no call into the
//! driver from this side.
//!
//! # Two interfaces (ADR-0188)
//!
//! A card that answers `ClientFanCoolersGetControl` is written through the
//! newer interface, whatever the older one says; a card that does not
//! through `SetCoolerLevels` (`writer.rs`, `Interface`). Its coolers are
//! offered by their position in the control table when the card was opened,
//! each matched to its status by its id, the status's minimum its lower
//! limit, the newer interface's fan of the same id its speed sensor
//! (`crate::nvidia::NvidiaBackend::coolers`).
//!
//! # Nothing waits for the card
//!
//! Every method returns without a call into the driver: a write leaves a
//! wish in the writer's mailbox, a hand-back asks for one, and what the card
//! made of either is read from what the writer tells. A hand-back is done
//! once the card reports the policy it was found with (ADR-0176); until then
//! its state stays saved, so the state file keeps it, and
//! [`Backend::as_found`] answers [`BackendError::Pending`]. The service
//! brings the file in line every pass the machine reads
//! (`Driver::settle` in `crates/hwcockpitd/src/restore.rs`). The one method
//! that waits is [`Backend::restore_until`], for the clean stop and the
//! recovery run - until the deadline it is handed, and no longer.
//!
//! # The saved state, `nvapi-cooler-v1` and `nvapi-fan-control-v1`
//!
//! Fourteen cells of `OriginalState::bytes` for a cooler written through
//! `SetCoolerLevels`, eighteen for one written through the newer interface,
//! the address being the offset ([`Saved::state`]):
//!
//! | Cells | What |
//! |---|---|
//! | `0x00`-`0x03` | the policy the cooler was found with, an `i32`, little endian - for the newer interface its control mode, 0 "auto" |
//! | `0x04` | the level it was found at, in percent - for the newer interface its control entry's |
//! | `0x05` | the cooler's index on its card |
//! | `0x06`-`0x09` | the card's PCI subsystem, little endian |
//! | `0x0A`-`0x0D` | the card's PCI device identifier, little endian |
//! | `0x0E`-`0x11` | `nvapi-fan-control-v1` only: the cooler's id in the control table, little endian |
//!
//! The policy, or the mode, is what a hand-back is checked against; the level
//! is kept for whoever reads the file. The device and the subsystem say which
//! card it was (ADR-0175): the places of `gpu/nvidia/<slot>` are not kept
//! across restarts where two cards of one model cannot be told apart by their
//! buses (ADR-0228), so a state is never handed back by its slot but to every
//! card of its model ([`Backend::adopt`]). The kind says which interface it was
//! saved through: a state is handed back only through the interface it was
//! saved through.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hwcockpit_engine::backend::{
    Backend, BackendError, ControlDescriptor, Inventory, OriginalState, Readings, SensorSource,
};
use hwcockpit_engine::model::{ControlId, Duty, SensorId};
use hwcockpit_hw::gpu::nvapi::{Coolers, PATIENCE};
use tracing::{info, warn};

use super::writer::{Alone, CoolerWriter, Interface, Place, Told};
use super::{PREFIX, identity_of, percent};
use crate::proven::Proven;

/// Names the shape of the state this backend saves for a cooler written
/// through `SetCoolerLevels` (the module's head).
pub(crate) const STATE_KIND: &str = "nvapi-cooler-v1";

/// Names the shape of the state saved for a cooler written through the
/// newer interface (the module's head, ADR-0188).
pub(crate) const CONTROL_STATE_KIND: &str = "nvapi-fan-control-v1";

/// How many cells a saved state has.
const CELLS: usize = 14;

/// How many a state saved through the newer interface has: the cooler's id
/// besides.
const CONTROL_CELLS: usize = 18;

/// "Manual" as a cooler reports its policy.
const MANUAL: i32 = 1;

/// How often [`Backend::restore_until`] looks whether the card has
/// confirmed.
const LOOK_AGAIN: Duration = Duration::from_millis(5);

/// How many cycles of the writer old its reading of a cooler may be for
/// [`Backend::prepare`] to save it as the original.
const FRESH_CYCLES: u32 = 3;

/// One cooler this run offers.
#[derive(Debug, Clone)]
pub(crate) struct Offered {
    /// `gpu/nvidia/<slot>/cooler/<index>`.
    pub(crate) id: ControlId,
    /// The card in NVAPI's order, and the cooler on it.
    pub(crate) place: Place,
    /// The lowest a level could be set to when the backend opened.
    pub(crate) lowest: i32,
    /// The card's speed sensor, where it measures one.
    pub(crate) tachometer: Option<SensorId>,
    /// Whether its card cannot be told apart from another (ADR-0228): offered,
    /// never writable, and taken over by nothing but a proof run, which proves
    /// the card's model and holds no curve.
    pub(crate) unassigned: bool,
}

/// A cooler's saved state, as [`STATE_KIND`] and [`CONTROL_STATE_KIND`] lay
/// it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Saved {
    /// The policy it was found with; sixteen is the GT 1030's own automatic.
    /// Through the newer interface, its control mode: 0 "auto".
    pub(crate) policy: i32,
    /// The level it was found at, in percent.
    pub(crate) level: u8,
    /// Its index on its card.
    pub(crate) cooler: u8,
    /// The card's PCI subsystem.
    pub(crate) subsystem: u32,
    /// The card's PCI device identifier.
    pub(crate) device: u32,
    /// The cooler's id in the control table, for a cooler written through
    /// the newer interface (ADR-0188); `None` for one written through
    /// `SetCoolerLevels`.
    pub(crate) id: Option<u32>,
}

impl Saved {
    /// The state, as the file carries it.
    pub(crate) fn state(self) -> OriginalState {
        let mut values = Vec::with_capacity(CONTROL_CELLS);
        values.extend(self.policy.to_le_bytes());
        values.push(self.level);
        values.push(self.cooler);
        values.extend(self.subsystem.to_le_bytes());
        values.extend(self.device.to_le_bytes());
        if let Some(id) = self.id {
            values.extend(id.to_le_bytes());
        }
        OriginalState {
            kind: if self.id.is_some() {
                CONTROL_STATE_KIND
            } else {
                STATE_KIND
            }
            .to_owned(),
            bytes: (0u32..).zip(values).collect(),
        }
    }

    /// Reads a state back; refuses one of another kind or another shape.
    ///
    /// # Errors
    ///
    /// [`BackendError::Unsupported`] for a kind this backend does not save,
    /// or cells that are not the ones it writes for that kind, in their
    /// order.
    pub(crate) fn of(state: &OriginalState) -> Result<Self, BackendError> {
        let cells = match state.kind.as_str() {
            STATE_KIND => CELLS,
            CONTROL_STATE_KIND => CONTROL_CELLS,
            other => {
                return Err(BackendError::Unsupported(format!(
                    "a state of the kind `{other}` is not one the NVIDIA coolers save"
                )));
            }
        };
        let in_order = state.bytes.len() == cells
            && state
                .bytes
                .iter()
                .zip(0u32..)
                .all(|((address, _), at)| *address == at);
        if !in_order {
            return Err(BackendError::Unsupported(format!(
                "a state of the kind `{}` with cells other than the {cells} it is written with",
                state.kind
            )));
        }
        let value = |at: usize| state.bytes.get(at).map_or(0, |(_, value)| *value);
        let word = |from: usize| {
            [
                value(from),
                value(from + 1),
                value(from + 2),
                value(from + 3),
            ]
        };
        Ok(Self {
            policy: i32::from_le_bytes(word(0)),
            level: value(4),
            cooler: value(5),
            subsystem: u32::from_le_bytes(word(6)),
            device: u32::from_le_bytes(word(10)),
            id: (cells == CONTROL_CELLS).then(|| u32::from_le_bytes(word(14))),
        })
    }
}

/// A cooler whose original state is held, by this run or adopted.
#[derive(Debug, Clone)]
struct Taken {
    /// Where it is handed back: this run's place of the control, or every
    /// card of the saved model for a state adopted from the file.
    places: Vec<Place>,
    /// What was saved, read.
    saved: Saved,
    /// What was saved, as the file carries it.
    state: OriginalState,
    /// The writer's round count when a hand-back was asked, while one is
    /// under way and not confirmed.
    returning: Option<u64>,
}

impl Taken {
    /// Whether a hand-back was asked and the card has confirmed it: a round
    /// that began after the asking has finished (`Told::rounds`), and
    /// nothing of the writer's is on any of its places, nor owed.
    fn confirmed(&self, told: &Told) -> bool {
        let Some(asked) = self.returning else {
            return false;
        };
        told.rounds >= asked.saturating_add(2)
            && self.places.iter().all(|place| {
                told.coolers
                    .get(place)
                    .is_none_or(|cooler| !cooler.ours && !cooler.owed)
            })
    }
}

/// The NVIDIA cards' coolers, on the writable side (the module's head).
pub(crate) struct NvidiaCoolers {
    /// The cards, shared with the sampled half.
    card: Arc<dyn Coolers>,
    /// Each card's PCI device identifier and subsystem, in NVAPI's order, as
    /// they answered when the backend opened; `None` where one did not.
    identities: Vec<Option<(u32, u32)>>,
    /// Which interface each card is written through, in NVAPI's order.
    interfaces: Vec<Interface>,
    /// The coolers this run offers.
    offered: Vec<Offered>,
    /// How often the writer reads, once started.
    cycle: Duration,
    /// The proofs on this machine, and the output a proof run holds: which
    /// coolers may be taken over (the module's head).
    proven: Proven,
    /// Every cooler may be taken over, proven or not: for the tests of the
    /// write path against a card that is not one
    /// ([`NvidiaCoolers::taking_over`]). Never in the service.
    taking_over: bool,
    /// Started when something has to be written - a hand-back - and not
    /// before.
    writer: Option<CoolerWriter>,
    /// The coolers whose original state is held.
    taken: BTreeMap<ControlId, Taken>,
    /// Whether the writer's call that did not come back has been said.
    stuck_said: bool,
}

/// The cards as the backend opened them: which model each is and which
/// interface it is written through, in NVAPI's order.
#[derive(Debug, Clone, Default)]
pub(crate) struct Opened {
    /// Each card's PCI device identifier and subsystem; `None` where it did
    /// not answer.
    pub(crate) identities: Vec<Option<(u32, u32)>>,
    /// Which interface each card is written through.
    pub(crate) interfaces: Vec<Interface>,
}

impl Opened {
    /// What each of `card`'s cards answers now: its model, and whether it
    /// answers the newer interface (`crate::nvidia::interface_of`).
    pub(crate) fn asking(card: &dyn Coolers) -> Self {
        let count = card.card_count();
        Self {
            identities: (0..count).map(|at| card.identifiers(at).ok()).collect(),
            interfaces: (0..count).map(|at| super::interface_of(card, at)).collect(),
        }
    }
}

impl NvidiaCoolers {
    /// The coolers the sampled half found, on the cards it shares, taken
    /// over by a proof run on them or once their model is proven in
    /// `proven`.
    pub(crate) fn new(
        card: Arc<dyn Coolers>,
        opened: Opened,
        offered: Vec<Offered>,
        cycle: Duration,
        proven: Proven,
    ) -> Self {
        Self {
            card,
            identities: opened.identities,
            interfaces: opened.interfaces,
            offered,
            cycle,
            proven,
            taking_over: false,
            writer: None,
            taken: BTreeMap::new(),
            stuck_said: false,
        }
    }

    /// The cards by themselves, offering nothing: what a recovery run
    /// (`--restore-only`) opens to hand back what the state file names.
    /// Asks each card which model it is and which interface it answers, so
    /// it waits for the driver - see [`NvidiaCoolers::alone_within`].
    pub(crate) fn alone(card: Arc<dyn Coolers>, cycle: Duration) -> Self {
        let opened = Opened::asking(card.as_ref());
        Self::new(card, opened, Vec::new(), cycle, Proven::default())
    }

    /// [`NvidiaCoolers::alone`], opened on a thread of its own and waited
    /// for at most `patience`: a recovery run must end, and a driver that
    /// does not answer it would otherwise hold it for good (ADR-0060). The
    /// thread is left where it is when it does not come back.
    ///
    /// `None` where there is no card, or nothing came back in time - said
    /// in the log; whatever the state file names of a card is then refused,
    /// and kept.
    pub(crate) fn alone_within(
        patience: Duration,
        cycle: Duration,
        open: impl FnOnce() -> Option<Arc<dyn Coolers>> + Send + 'static,
    ) -> Option<Self> {
        let (sent, received) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("open gpu/nvidia".to_owned())
            .spawn(move || {
                let opened = open().map(|card| Self::alone(card, cycle));
                let _ = sent.send(opened);
            });
        if let Err(problem) = spawned {
            warn!(problem = %problem, "the NVIDIA cards could not be opened: no thread");
            return None;
        }
        let Ok(opened) = received.recv_timeout(patience) else {
            warn!(
                waited_ms = patience.as_millis(),
                "the NVIDIA driver did not answer in time - its coolers cannot be handed back by this run"
            );
            return None;
        };
        opened
    }

    /// Lets the coolers be taken over, proven or not, for the tests of the
    /// write path against a card that is not one. The service never does
    /// (ADR-0177).
    #[cfg(test)]
    pub(crate) fn taking_over(mut self) -> Self {
        self.taking_over = true;
        self
    }

    /// The same coolers, with the proofs of this registry.
    #[cfg(test)]
    pub(crate) fn remembering(mut self, proven: Proven) -> Self {
        self.proven = proven;
        self
    }

    /// Every cooler of every card, each card at the place NVAPI gives it -
    /// what `NvidiaBackend::open` makes of a card, without the card and
    /// without speed sensors.
    #[cfg(test)]
    pub(crate) fn of_cards(card: Arc<dyn Coolers>, cycle: Duration) -> Self {
        let opened = Opened::asking(card.as_ref());
        let mut offered = Vec::new();
        for (at, interface) in opened.interfaces.iter().enumerate() {
            let coolers: Vec<(usize, i32)> = match interface {
                Interface::Levels => card
                    .fans(at)
                    .unwrap_or_default()
                    .iter()
                    .enumerate()
                    .map(|(index, fan)| (index, fan.lowest))
                    .collect(),
                Interface::Controls(ids) => {
                    let status = card.fan_coolers(at).unwrap_or_default();
                    ids.iter()
                        .enumerate()
                        .filter_map(|(position, id)| {
                            let cooler = status.iter().find(|cooler| cooler.id == *id)?;
                            Some((position, i32::try_from(cooler.lowest).unwrap_or(0)))
                        })
                        .collect()
                }
            };
            for (index, lowest) in coolers {
                if let Ok(id) = ControlId::new(format!("{PREFIX}/{at}/cooler/{index}")) {
                    offered.push(Offered {
                        id,
                        place: Place {
                            card: at,
                            cooler: index,
                        },
                        lowest,
                        tachometer: None,
                        unassigned: false,
                    });
                }
            }
        }
        Self::new(card, opened, offered, cycle, Proven::default())
    }

    /// The writer, started now if it is not running.
    fn writer(&mut self) -> Result<&CoolerWriter, BackendError> {
        if self.writer.is_none() {
            let started =
                CoolerWriter::start(Arc::clone(&self.card), self.cycle, self.interfaces.clone())
                    .map_err(|problem| {
                        BackendError::Access(format!(
                            "the writer of the NVIDIA coolers could not be started: {problem}"
                        ))
                    })?;
            info!("the writer of the NVIDIA coolers is started");
            return Ok(self.writer.insert(started));
        }
        self.writer.as_ref().ok_or_else(|| {
            BackendError::Access("the writer of the NVIDIA coolers is not running".to_owned())
        })
    }

    /// Whether a proof has passed on the model of the card at `card` here
    /// (ADR-0175; ADR-0188) - or a test lets every cooler be taken over.
    fn proven_model(&self, card: usize) -> bool {
        self.taking_over
            || self
                .identities
                .get(card)
                .copied()
                .flatten()
                .is_some_and(|identity| self.proven.holds_device(&identity_of(identity)))
    }

    /// Whether `control`, at `place`, may be taken over now: its model is
    /// proven, or the proof run that holds it asks (the module's head).
    fn may_take(&self, control: &ControlId, place: Place) -> bool {
        let unassigned = self
            .offered
            .iter()
            .any(|offered| offered.id == *control && offered.unassigned);
        (!unassigned && self.proven_model(place.card)) || self.proven.on_the_bench(control.as_str())
    }

    /// The place this run gives a control it offers.
    fn place_of(&self, control: &ControlId) -> Option<Place> {
        self.offered
            .iter()
            .find(|offered| offered.id == *control)
            .map(|offered| offered.place)
    }

    /// The control a place stands for: a held one first, then the one this
    /// run offers there.
    fn control_at(&self, place: Place) -> Option<ControlId> {
        self.taken
            .iter()
            .find(|(_, taken)| taken.places.contains(&place))
            .map(|(control, _)| control.clone())
            .or_else(|| {
                self.offered
                    .iter()
                    .find(|offered| offered.place == place)
                    .map(|offered| offered.id.clone())
            })
    }

    /// Lets go of what the card has confirmed handed back, so that it leaves
    /// the state file at the next save.
    fn let_go_of_the_confirmed(&mut self) {
        let Some(writer) = &self.writer else {
            return;
        };
        if self.taken.is_empty() {
            return;
        }
        let told = writer.told();
        self.taken.retain(|control, taken| {
            let confirmed = taken.confirmed(&told);
            if confirmed {
                info!(
                    control = control.as_str(),
                    policy = taken.saved.policy,
                    "the NVIDIA cooler is back with its card, at the policy it was found with"
                );
            }
            !confirmed
        });
    }

    /// Says once that the writer is inside a call that has not come back,
    /// and once that it came back.
    fn say_whether_stuck(&mut self) {
        let Some(writer) = &self.writer else {
            return;
        };
        let stuck = writer.stuck(PATIENCE);
        if stuck && !self.stuck_said {
            warn!(
                waited_ms = PATIENCE.as_millis(),
                "a call into the NVIDIA driver has not come back - the cards' coolers wait for it, nothing else does"
            );
        } else if !stuck && self.stuck_said {
            info!("the call into the NVIDIA driver has come back");
        }
        self.stuck_said = stuck;
    }
}

/// A duty as the whole percent the writer is asked for.
fn whole_percent(duty: Duty) -> u8 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a duty is clamped to 0..=100 by `Duty::new`, so its rounding fits a u8"
    )]
    let percent = duty.percent().round().clamp(0.0, 100.0) as u8;
    percent
}

/// The index of the cooler a control names, `gpu/nvidia/<slot>/cooler/<i>`;
/// `None` for anything else.
fn cooler_of(control: &ControlId) -> Option<usize> {
    let rest = control.as_str().strip_prefix(PREFIX)?.strip_prefix('/')?;
    let (slot, rest) = rest.split_once('/')?;
    slot.parse::<u32>().ok()?;
    rest.strip_prefix("cooler/")?.parse().ok()
}

impl SensorSource for NvidiaCoolers {
    fn id(&self) -> &str {
        PREFIX
    }

    /// The coolers, as the sampled half offered them until 2026-10-19 - in
    /// the same order, after the mainboard's outputs (`backends_with` in
    /// `crates/hwcockpitd/src/startup.rs`). Asks the driver nothing: the
    /// lowest level is the writer's last reading where it runs, and the one
    /// read when the backend opened otherwise.
    fn enumerate(&mut self) -> Result<Inventory, BackendError> {
        let told = self.writer.as_ref().map(CoolerWriter::told);
        let controls = self
            .offered
            .iter()
            .map(|offered| {
                let lowest = told
                    .as_ref()
                    .and_then(|told| told.coolers.get(&offered.place))
                    .and_then(|cooler| cooler.now)
                    .map_or(offered.lowest, |now| now.lowest);
                ControlDescriptor {
                    id: offered.id.clone(),
                    name: format!("GPU Fan {}", offered.place.cooler + 1),
                    // What the card says it will accept, not what a table
                    // says cards usually accept (F-031).
                    min_duty: Duty::new(percent(lowest)),
                    // Below its lowest the card does not turn slower, it
                    // stops - and whether it may stop is the card's own
                    // arrangement, which somebody opts into.
                    supports_zero: lowest <= 0,
                    stopping_needs_release: true,
                    automatic_of_its_own: true,
                    no_firmware_automatic: false,
                    calibrate_first: false,
                    consent_first: false,
                    prove_first: false,
                    consented: false,
                    // ADR-0177, ADR-0188: not before a proof by the measured
                    // speed has passed on the card's model. And never on a card
                    // that cannot be told apart from another (ADR-0228): a
                    // curve on it might be on the other.
                    writable: !offered.unassigned && self.proven_model(offered.place.card),
                    tachometer: offered.tachometer.clone(),
                }
            })
            .collect();
        Ok(Inventory {
            sensors: Vec::new(),
            controls,
        })
    }

    /// Reads nothing - the sampled half has the readings. Lets go of what
    /// the card has confirmed handed back, and says once when the writer is
    /// inside a call that has not come back.
    ///
    /// And starts the writer while a proof run holds one of these coolers
    /// and watches it: the run's first write saves the cooler as the writer
    /// last read it, and a writer started by that write would not have read
    /// it yet (`prepare`).
    fn read(&mut self, _out: &mut Readings) -> Result<(), BackendError> {
        let on_the_bench = self
            .offered
            .iter()
            .any(|offered| self.proven.on_the_bench(offered.id.as_str()));
        if on_the_bench
            && self.writer.is_none()
            && let Err(problem) = self.writer()
        {
            warn!(problem = %problem, "the writer of the NVIDIA coolers did not start for a proof run");
        }
        self.let_go_of_the_confirmed();
        self.say_whether_stuck();
        Ok(())
    }
}

impl Backend for NvidiaCoolers {
    /// Leaves the level in the writer's mailbox; the card has it a round
    /// later. Refused while the cooler may not be taken over - its model not
    /// proven, and no proof run holding it (ADR-0177, ADR-0188) -, and while
    /// the writer is inside a call that has not come back, has ended, the
    /// cards enumerated again after a reset are others, or the cooler did not
    /// follow, moved another, another program has it or the writer's last
    /// round about it failed.
    ///
    /// Other cards and a failed round are refused as [`BackendError::Access`],
    /// which counts towards giving the output up (ADR-0223): a level that never
    /// reaches the card is not a cooler driven. The writer goes on applying the
    /// wish it last took, so a cooler whose calls answer again is taken again
    /// by the next write.
    fn write(&mut self, control: &ControlId, duty: Duty) -> Result<(), BackendError> {
        let place = self
            .place_of(control)
            .ok_or_else(|| BackendError::Unknown(control.as_str().to_owned()))?;
        if !self.may_take(control, place) {
            return Err(BackendError::Unsupported(format!(
                "{control} - no NVIDIA cooler is written until a proof has passed on its card's model (ADR-0177, ADR-0188)"
            )));
        }
        let Some(taken) = self.taken.get_mut(control) else {
            return Err(BackendError::Unsupported(format!(
                "{control} - its original state is not saved"
            )));
        };
        if taken.places != [place] {
            return Err(BackendError::Busy(format!(
                "{control} - an earlier run's state of it is being handed back"
            )));
        }
        let Some(writer) = &self.writer else {
            return Err(BackendError::Access(format!(
                "{control} - the writer of the NVIDIA coolers is not running"
            )));
        };
        if writer.dead() {
            return Err(BackendError::Access(format!(
                "{control} - the writer of the NVIDIA coolers has ended"
            )));
        }
        if writer.stuck(PATIENCE) {
            return Err(BackendError::Access(format!(
                "{control} - a call into the NVIDIA driver has not come back"
            )));
        }
        if writer.cards_changed() {
            return Err(BackendError::Access(format!(
                "{control} - the NVIDIA cards enumerated again after a driver reset are not the ones the writer started with"
            )));
        }
        if let Some(cooler) = writer.cooler(place) {
            if cooler.alone == Some(Alone::MovedAnother) {
                return Err(BackendError::Access(format!(
                    "{control} - writing the cooler moved another of the card ({})",
                    Alone::MovedAnother.code()
                )));
            }
            if cooler.accepted == Some(false) || cooler.alone == Some(Alone::NotFollowing) {
                return Err(BackendError::Access(format!(
                    "{control} - the cooler did not read back as set ({})",
                    Alone::NotFollowing.code()
                )));
            }
            if cooler.alone == Some(Alone::TakenByAnother) {
                return Err(BackendError::Access(format!(
                    "{control} - another program has the cooler ({})",
                    Alone::TakenByAnother.code()
                )));
            }
            if let Some(problem) = &cooler.failing {
                return Err(BackendError::Access(format!(
                    "{control} - the writer's last call about the cooler failed: {problem}"
                )));
            }
        }
        taken.returning = None;
        writer.want_level(place, whole_percent(duty));
        Ok(())
    }

    /// Asks the writer to hand the cooler back, and returns: the card
    /// confirms a round later, and the state stays saved until it has.
    /// Never fails while the writer lives; a control with nothing held is
    /// not an error.
    ///
    /// So a success here is a hand-back asked for, not one the card has
    /// confirmed: the state still saved says which (`saved_states`). An
    /// output the service gave up on stays `unreached` until the card has
    /// confirmed it (`Machine::confirmed_back` in
    /// `crates/hwcockpitd/src/machine.rs`).
    fn restore(&mut self, control: &ControlId) -> Result<(), BackendError> {
        let Some(taken) = self.taken.get_mut(control) else {
            return Ok(());
        };
        let Some(writer) = &self.writer else {
            return Err(BackendError::Access(format!(
                "{control} - the writer of the NVIDIA coolers is not running"
            )));
        };
        if writer.dead() {
            return Err(BackendError::Access(format!(
                "{control} - the writer of the NVIDIA coolers has ended"
            )));
        }
        if taken.returning.is_none() {
            taken.returning = Some(writer.told().rounds);
        }
        for place in &taken.places {
            writer.want_hand_back(*place);
        }
        Ok(())
    }

    /// Asks for the hand-back and waits for the card to confirm it, until
    /// `deadline` and no longer.
    ///
    /// # Errors
    ///
    /// [`BackendError::Pending`] when the card had not confirmed by then -
    /// a call that did not come back, or a card that stays at "manual"; the
    /// state stays saved, and the file keeps it.
    fn restore_until(
        &mut self,
        control: &ControlId,
        deadline: Instant,
    ) -> Result<(), BackendError> {
        self.restore(control)?;
        loop {
            let Some(taken) = self.taken.get(control) else {
                return Ok(());
            };
            let Some(writer) = &self.writer else {
                return Err(BackendError::Access(format!(
                    "{control} - the writer of the NVIDIA coolers is not running"
                )));
            };
            if taken.confirmed(&writer.told()) {
                self.let_go_of_the_confirmed();
                return Ok(());
            }
            if writer.dead() {
                return Err(BackendError::Access(format!(
                    "{control} - the writer of the NVIDIA coolers has ended"
                )));
            }
            if Instant::now() >= deadline {
                return Err(BackendError::Pending(format!(
                    "{control} - the card has not confirmed the hand-back"
                )));
            }
            std::thread::sleep(LOOK_AGAIN);
        }
    }

    /// The coolers another program wrote to since the last time, by the
    /// writer's account.
    fn displaced(&mut self) -> Vec<ControlId> {
        let Some(writer) = &self.writer else {
            return Vec::new();
        };
        let mut controls = Vec::new();
        for place in writer.displaced() {
            if let Some(control) = self.control_at(place)
                && !controls.contains(&control)
            {
                controls.push(control);
            }
        }
        controls
    }

    /// Saves the policy and level the writer last read the cooler at, while
    /// nothing of its own was on it - through the newer interface its
    /// control entry's mode and level, read with the whole table (ADR-0188) -
    /// before anything is written. Refused while the cooler may not be taken
    /// over (ADR-0177, ADR-0188), with [`BackendError::Busy`] while there is
    /// no reading of it fresh enough, and for a cooler found at "manual":
    /// another program has it.
    fn prepare(&mut self, control: &ControlId) -> Result<(), BackendError> {
        let place = self
            .place_of(control)
            .ok_or_else(|| BackendError::Unknown(control.as_str().to_owned()))?;
        if !self.may_take(control, place) {
            return Err(BackendError::Unsupported(format!(
                "{control} - no NVIDIA cooler is taken over until a proof has passed on its card's model (ADR-0177, ADR-0188)"
            )));
        }
        if let Some(taken) = self.taken.get(control) {
            // Idempotent: what was saved stays the original.
            return if taken.places == [place] {
                Ok(())
            } else {
                Err(BackendError::Busy(format!(
                    "{control} - an earlier run's state of it is being handed back"
                )))
            };
        }
        let (device, subsystem) = self
            .identities
            .get(place.card)
            .copied()
            .flatten()
            .ok_or_else(|| {
                BackendError::Unsupported(format!(
                    "{control} - which model the card is did not answer when it was opened"
                ))
            })?;
        let fresh = self.cycle.saturating_mul(FRESH_CYCLES);
        let writer = self.writer()?;
        if writer.dead() {
            return Err(BackendError::Access(format!(
                "{control} - the writer of the NVIDIA coolers has ended"
            )));
        }
        let cooler = writer.cooler(place).unwrap_or_default();
        if cooler.ours || cooler.owed {
            return Err(BackendError::Busy(format!(
                "{control} - a hand-back of it is not confirmed yet"
            )));
        }
        let Some(found) = cooler.found.filter(|found| found.when.elapsed() <= fresh) else {
            return Err(BackendError::Busy(format!(
                "{control} - the cooler has not been read lately"
            )));
        };
        if found.policy == MANUAL {
            return Err(BackendError::Access(format!(
                "{control} - found at \"manual\": another program has it"
            )));
        }
        let (Ok(level), Ok(index)) = (u8::try_from(found.level), u8::try_from(place.cooler)) else {
            return Err(BackendError::Unsupported(format!(
                "{control} - level {} or cooler {} does not fit the saved state",
                found.level, place.cooler
            )));
        };
        let id = match self.interfaces.get(place.card) {
            Some(Interface::Controls(ids)) => Some(
                *ids.get(place.cooler)
                    .ok_or_else(|| BackendError::Unknown(control.as_str().to_owned()))?,
            ),
            _ => None,
        };
        let saved = Saved {
            policy: found.policy,
            level,
            cooler: index,
            subsystem,
            device,
            id,
        };
        self.taken.insert(
            control.clone(),
            Taken {
                places: vec![place],
                saved,
                state: saved.state(),
                returning: None,
            },
        );
        Ok(())
    }

    /// Nothing: the card has no firmware that sets it while the machine
    /// sleeps and leaves a different automatic behind. A hand-back is
    /// checked against the policy the cooler was found with, and a card
    /// that reports something other than the writer's level after a wake is
    /// told as written by another program (`displaced`) and handed back.
    fn recapture(&mut self) -> Vec<ControlId> {
        Vec::new()
    }

    /// The states held and not yet confirmed handed back.
    fn saved_states(&self) -> Vec<(ControlId, OriginalState)> {
        if self.taken.is_empty() {
            return Vec::new();
        }
        let told = self.writer.as_ref().map(CoolerWriter::told);
        self.taken
            .iter()
            .filter(|(_, taken)| !told.as_ref().is_some_and(|told| taken.confirmed(told)))
            .map(|(control, taken)| (control.clone(), taken.state.clone()))
            .collect()
    }

    /// Takes a state an earlier run of this boot saved, for the card it was
    /// saved for: every card of its model that answers, since the places are
    /// not kept across restarts wherever two cards of one model cannot be told
    /// apart by their buses (ADR-0228). Where several cards are alike, the
    /// cooler is handed back on each - "auto" to a card already with its own
    /// automatic leaves it there (ADR-0176). Nothing is written by adopting;
    /// the writer is started for the hand-back.
    ///
    /// # Errors
    ///
    /// [`BackendError::Unsupported`] for a state this backend does not save,
    /// and where no card of the saved model answers - the state file then
    /// keeps the entry; [`BackendError::Unknown`] for a control that is not
    /// a cooler.
    fn adopt(&mut self, control: &ControlId, state: &OriginalState) -> Result<(), BackendError> {
        let saved = Saved::of(state)?;
        let index =
            cooler_of(control).ok_or_else(|| BackendError::Unknown(control.as_str().to_owned()))?;
        if index != usize::from(saved.cooler) {
            return Err(BackendError::Unsupported(format!(
                "{control} - the state saved for it is of cooler {}",
                saved.cooler
            )));
        }
        // A pause hands back and adopts what the file holds again; what is
        // held stays as it is, a hand-back under way included.
        if self.taken.contains_key(control) {
            return Ok(());
        }
        let wanted = Some((saved.device, saved.subsystem));
        // Through the interface it was saved through, and no other: a mode
        // of the newer interface is not a policy of the older one (the
        // module's head). Through the newer one, by the cooler's id.
        let places: Vec<Place> = self
            .identities
            .iter()
            .enumerate()
            .filter(|(_, identity)| **identity == wanted)
            .filter_map(|(card, _)| {
                let cooler = match (self.interfaces.get(card), saved.id) {
                    (Some(Interface::Controls(ids)), Some(id)) => {
                        ids.iter().position(|known| *known == id)?
                    }
                    (Some(Interface::Levels) | None, None) => index,
                    _ => return None,
                };
                Some(Place { card, cooler })
            })
            .collect();
        if places.is_empty() {
            return Err(BackendError::Unsupported(format!(
                "{control} - no NVIDIA card of its model (device {:08X}, subsystem {:08X}) answers here through the interface it was saved through",
                saved.device, saved.subsystem
            )));
        }
        if places.len() > 1 {
            info!(
                control = control.as_str(),
                cards = places.len(),
                "several NVIDIA cards of the saved model - the cooler is handed back on every one"
            );
        }
        let writer = self.writer()?;
        for place in &places {
            writer.adopt(*place, i32::from(saved.level), saved.policy);
        }
        self.taken.insert(
            control.clone(),
            Taken {
                places,
                saved,
                state: state.clone(),
                returning: None,
            },
        );
        Ok(())
    }

    /// Whether the card reports the policy the cooler was found with again -
    /// [`BackendError::Pending`] while a hand-back of it is not confirmed.
    fn as_found(
        &mut self,
        control: &ControlId,
        state: &OriginalState,
    ) -> Result<bool, BackendError> {
        let saved = Saved::of(state)?;
        let told = self.writer.as_ref().map(CoolerWriter::told);
        if let Some(taken) = self.taken.get(control)
            && !told.as_ref().is_some_and(|told| taken.confirmed(told))
        {
            return Err(BackendError::Pending(format!(
                "{control} - the hand-back is not confirmed yet"
            )));
        }
        let place = self
            .place_of(control)
            .ok_or_else(|| BackendError::Unknown(control.as_str().to_owned()))?;
        let now = told
            .as_ref()
            .and_then(|told| told.coolers.get(&place))
            .and_then(|cooler| cooler.now)
            .ok_or_else(|| {
                BackendError::Access(format!("{control} - the cooler has not been read"))
            })?;
        Ok(now.policy == saved.policy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::Machine;
    use crate::restore::{Driver, Loaded, Start, Store};
    use crate::testing::{CardCall, FakeCard, FakeCards, POLICY_OWN, Scratch, waited_for};
    use hwcockpit_engine::Backends;
    use hwcockpit_hw::HwError;
    use hwcockpit_hw::gpu::nvapi::{
        ControlTable, FAN_CONTROL_AUTO, FAN_CONTROL_MANUAL, Fan, FanCooler, POLICY_AUTO,
    };
    use std::sync::atomic::{AtomicBool, Ordering};

    /// A cycle short enough that a test waiting for a few rounds is quick.
    const CYCLE: Duration = Duration::from_millis(5);

    const BOOT: u64 = 1_700_000_000;

    fn cooler(slot: u32) -> ControlId {
        ControlId::new(format!("gpu/nvidia/{slot}/cooler/0")).unwrap()
    }

    fn store(scratch: &Scratch) -> Store {
        Store::at(scratch.store_path(), BOOT)
    }

    /// The states in the file, by control.
    fn in_the_file(scratch: &Scratch) -> Vec<ControlId> {
        match store(scratch).load().unwrap() {
            Loaded::Saved(states) => states.into_iter().map(|(control, _)| control).collect(),
            Loaded::Nothing => Vec::new(),
            Loaded::Stale { .. } | Loaded::DamagedStale { .. } => panic!("a file of this boot"),
            Loaded::Unvouched => panic!("a store of the test's own folder"),
        }
    }

    fn backends_of(coolers: NvidiaCoolers) -> Backends {
        let mut backends = Backends::new();
        backends.add(Box::new(coolers)).unwrap();
        backends
    }

    /// A backend over the fake card that may take its cooler over.
    fn writable_over(card: Arc<dyn Coolers>) -> Backends {
        let mut backends = backends_of(NvidiaCoolers::of_cards(card, CYCLE).taking_over());
        backends.enumerate();
        backends
    }

    /// Writes until the backend has read the cooler once - the first write
    /// is refused as `Busy`, for want of a fresh reading.
    /// Takes the fake card's cooler over at `percent` and waits until the
    /// card itself reports it at "manual".
    ///
    /// Not only until the write is accepted: the writer's mailbox keeps the
    /// latest wish alone, and a hand-back asked for before the writer's next
    /// round would replace the level before the card ever saw it - nothing
    /// taken over, nothing to hand back, and a test that passed or failed by
    /// how fast that round came (2026-10-19).
    fn take_over(
        driver: &mut Driver,
        backends: &mut Backends,
        (card, control): (&FakeCard, &ControlId),
        percent: f32,
    ) {
        let mut last = None;
        let taken = waited_for(|| {
            let outcome = driver.write(backends, control, Duty::new(percent));
            let done = outcome.is_ok();
            last = outcome.err().map(|error| error.to_string());
            done
        });
        assert!(taken, "{last:?}");
        assert!(
            waited_for(|| card.state().1 == 1),
            "the card reports the cooler at \"manual\": {:?}",
            card.state()
        );
    }

    /// The state a run found the fake card's cooler in.
    fn as_the_fake_was_found(card: &FakeCard) -> OriginalState {
        let (device, subsystem) = card.identifiers(0).unwrap();
        Saved {
            policy: POLICY_OWN,
            level: 30,
            cooler: 0,
            subsystem,
            device,
            id: None,
        }
        .state()
    }

    #[test]
    fn a_saved_state_comes_back_as_it_was_saved() {
        let saved = Saved {
            policy: POLICY_OWN,
            level: 30,
            cooler: 1,
            subsystem: 0x85F4_1043,
            device: 0x1D01_10DE,
            id: None,
        };
        let state = saved.state();
        assert_eq!(state.kind, "nvapi-cooler-v1");
        assert_eq!(
            state.bytes,
            vec![
                (0x00, 16),
                (0x01, 0),
                (0x02, 0),
                (0x03, 0),
                (0x04, 30),
                (0x05, 1),
                (0x06, 0x43),
                (0x07, 0x10),
                (0x08, 0xF4),
                (0x09, 0x85),
                (0x0A, 0xDE),
                (0x0B, 0x10),
                (0x0C, 0x01),
                (0x0D, 0x1D),
            ]
        );
        assert_eq!(Saved::of(&state).unwrap(), saved);

        // A policy below nought survives the bytes, as NVAPI's fields would.
        let odd = Saved {
            policy: -2,
            ..saved
        };
        assert_eq!(Saved::of(&odd.state()).unwrap(), odd);
    }

    #[test]
    fn a_state_of_another_kind_is_refused() {
        let mut state = Saved {
            policy: POLICY_OWN,
            level: 30,
            cooler: 0,
            subsystem: 1,
            device: 2,
            id: None,
        }
        .state();
        state.kind = "superio-nct-v1".to_owned();
        assert!(matches!(
            Saved::of(&state),
            Err(BackendError::Unsupported(_))
        ));
    }

    #[test]
    fn a_malformed_state_is_refused() {
        let whole = Saved {
            policy: POLICY_OWN,
            level: 30,
            cooler: 0,
            subsystem: 1,
            device: 2,
            id: None,
        }
        .state();
        let mut short = whole.clone();
        short.bytes.pop();
        let mut long = whole.clone();
        long.bytes.push((0x0E, 0));
        let mut shuffled = whole.clone();
        shuffled.bytes.swap(0, 1);
        let mut moved = whole;
        moved.bytes[4].0 = 0x40;
        for state in [short, long, shuffled, moved] {
            assert!(
                matches!(Saved::of(&state), Err(BackendError::Unsupported(_))),
                "{state:?}"
            );
        }
    }

    #[test]
    fn a_control_names_its_cooler() {
        assert_eq!(cooler_of(&cooler(3)), Some(0));
        assert_eq!(
            cooler_of(&ControlId::new("gpu/nvidia/0/cooler/2").unwrap()),
            Some(2)
        );
        assert_eq!(
            cooler_of(&ControlId::new("gpu/nvidia/0/fan/0").unwrap()),
            None
        );
        assert_eq!(
            cooler_of(&ControlId::new("lpc/nct6779d/control/0").unwrap()),
            None
        );
    }

    /// What the service offers: every cooler, `writable: false`, and the
    /// plan refuses to drive one (ADR-0177) - the check `assign` makes in
    /// `crates/hwcockpit-engine/src/plan.rs`. And should anything ask anyway,
    /// the backend refuses to take it over, and the card sees no call.
    #[test]
    fn the_service_offers_the_coolers_shut_and_takes_none_over() {
        let card = FakeCard::new();
        let mut coolers = NvidiaCoolers::of_cards(Arc::new(card.clone()), CYCLE);
        let inventory = coolers.enumerate().unwrap();
        assert_eq!(inventory.controls.len(), 1);
        let offered = &inventory.controls[0];
        assert_eq!(offered.id, cooler(0));
        assert!(!offered.writable);
        assert!(offered.automatic_of_its_own);
        assert!((offered.min_duty.percent() - 30.0).abs() < f32::EPSILON);
        assert_eq!(offered.name, "GPU Fan 1");

        let mut config = hwcockpit_config::Config::default();
        config.profiles[0].assignments.insert(
            cooler(0).as_str().to_owned(),
            hwcockpit_config::Mode::Manual { percent: 60.0 },
        );
        let plan = hwcockpit_engine::plan::plan(&config, &inventory);
        assert_eq!(
            plan.assignments,
            [] as [hwcockpit_engine::regulation::Assignment; 0]
        );
        assert_eq!(
            plan.complaints,
            vec![hwcockpit_engine::plan::Complaint::NotWritable {
                control: cooler(0).as_str().to_owned()
            }]
        );

        assert!(matches!(
            coolers.prepare(&cooler(0)),
            Err(BackendError::Unsupported(_))
        ));
        assert!(matches!(
            coolers.write(&cooler(0), Duty::new(60.0)),
            Err(BackendError::Unsupported(_))
        ));
        assert!(coolers.writer.is_none(), "no thread for nothing to do");
        assert_eq!(
            coolers.saved_states(),
            [] as [(ControlId, OriginalState); 0]
        );
        std::thread::sleep(CYCLE * 4);
        assert_eq!(card.calls(), [] as [CardCall; 0]);
    }

    /// A card whose `set_level` notes whether the state file names its
    /// cooler at that moment.
    struct Watching {
        card: FakeCard,
        file: std::path::PathBuf,
        saved_first: Arc<AtomicBool>,
        set: Arc<AtomicBool>,
    }

    impl Coolers for Watching {
        fn card_count(&self) -> usize {
            self.card.card_count()
        }
        fn card_name(&self, card: usize) -> Option<String> {
            self.card.card_name(card)
        }
        fn identifiers(&self, card: usize) -> Result<(u32, u32), HwError> {
            self.card.identifiers(card)
        }
        fn fans(&self, card: usize) -> Result<Vec<Fan>, HwError> {
            self.card.fans(card)
        }
        fn set_level(&self, card: usize, cooler: usize, percent: i32) -> Result<(), HwError> {
            self.note_the_file();
            self.card.set_level(card, cooler, percent)
        }
        fn hand_back(&self, card: usize, cooler: usize, policy: u32) -> Result<(), HwError> {
            self.card.hand_back(card, cooler, policy)
        }
        fn enumerate_again(&self) -> Result<bool, HwError> {
            self.card.enumerate_again()
        }
        fn fan_coolers(&self, card: usize) -> Result<Vec<FanCooler>, HwError> {
            self.card.fan_coolers(card)
        }
        fn fan_control_table(&self, card: usize) -> Result<ControlTable, HwError> {
            self.card.fan_control_table(card)
        }
        fn set_fan_controls(&self, card: usize, table: &ControlTable) -> Result<(), HwError> {
            self.note_the_file();
            self.card.set_fan_controls(card, table)
        }
    }

    impl Watching {
        /// The first write only: whether the state file names the cooler,
        /// of either kind, at that moment.
        fn note_the_file(&self) {
            if !self.set.swap(true, Ordering::SeqCst) {
                let text = std::fs::read_to_string(&self.file).unwrap_or_default();
                self.saved_first.store(
                    text.contains("gpu/nvidia/0/cooler/0")
                        && (text.contains(STATE_KIND) || text.contains(CONTROL_STATE_KIND)),
                    Ordering::SeqCst,
                );
            }
        }
    }

    /// AGENTS.md, rule 1: the state is in the file before the card sees its
    /// first level, and the clean stop hands back with "auto" (32), the card
    /// reports 16 as found, and the entry leaves the file.
    #[test]
    fn the_state_is_saved_before_the_first_level_and_the_stop_hands_back() {
        let scratch = Scratch::new();
        let card = FakeCard::new();
        let saved_first = Arc::new(AtomicBool::new(false));
        let set = Arc::new(AtomicBool::new(false));
        let mut backends = writable_over(Arc::new(Watching {
            card: card.clone(),
            file: scratch.store_path(),
            saved_first: Arc::clone(&saved_first),
            set: Arc::clone(&set),
        }));
        let (mut driver, start) = Driver::start(store(&scratch), &mut backends);
        assert!(matches!(start, Start::Fresh));

        take_over(&mut driver, &mut backends, (&card, &cooler(0)), 60.0);
        assert!(waited_for(|| card.state() == (60, 1)));
        assert!(set.load(Ordering::SeqCst));
        assert!(
            saved_first.load(Ordering::SeqCst),
            "the file named the cooler when its first level arrived"
        );
        let Loaded::Saved(states) = store(&scratch).load().unwrap() else {
            panic!("the file holds the state");
        };
        assert_eq!(states, vec![(cooler(0), as_the_fake_was_found(&card))]);

        let deadline = Instant::now() + Duration::from_secs(2);
        let (failed, leftover) = driver.finish(&mut backends, &[cooler(0)], deadline);
        assert!(failed.is_empty(), "{failed:?}");
        assert!(leftover.is_none());
        assert_eq!(card.calls().last(), Some(&CardCall::HandBack(POLICY_AUTO)));
        assert_eq!(card.state(), (30, POLICY_OWN));
        assert!(!scratch.store_path().exists(), "the entry left the file");
    }

    /// A card whose calls can be cut off - a run that ends without its
    /// hand-back reaching the card, as one that crashed.
    struct Severable {
        card: FakeCard,
        cut: Arc<AtomicBool>,
    }

    impl Severable {
        fn check(&self) -> Result<(), HwError> {
            if self.cut.load(Ordering::SeqCst) {
                Err(HwError::Access("the process has ended".to_owned()))
            } else {
                Ok(())
            }
        }
    }

    impl Coolers for Severable {
        fn card_count(&self) -> usize {
            self.card.card_count()
        }
        fn card_name(&self, card: usize) -> Option<String> {
            self.card.card_name(card)
        }
        fn identifiers(&self, card: usize) -> Result<(u32, u32), HwError> {
            self.check()?;
            self.card.identifiers(card)
        }
        fn fans(&self, card: usize) -> Result<Vec<Fan>, HwError> {
            self.check()?;
            self.card.fans(card)
        }
        fn set_level(&self, card: usize, cooler: usize, percent: i32) -> Result<(), HwError> {
            self.check()?;
            self.card.set_level(card, cooler, percent)
        }
        fn hand_back(&self, card: usize, cooler: usize, policy: u32) -> Result<(), HwError> {
            self.check()?;
            self.card.hand_back(card, cooler, policy)
        }
        fn enumerate_again(&self) -> Result<bool, HwError> {
            self.check()?;
            self.card.enumerate_again()
        }
        fn fan_coolers(&self, card: usize) -> Result<Vec<FanCooler>, HwError> {
            self.check()?;
            self.card.fan_coolers(card)
        }
        fn fan_control_table(&self, card: usize) -> Result<ControlTable, HwError> {
            self.check()?;
            self.card.fan_control_table(card)
        }
        fn set_fan_controls(&self, card: usize, table: &ControlTable) -> Result<(), HwError> {
            self.check()?;
            self.card.set_fan_controls(card, table)
        }
    }

    /// Leaves the fake card's cooler at "manual", 60, and its state in the
    /// file, as a run that crashed would.
    fn crash_with_the_cooler_taken(scratch: &Scratch, card: &FakeCard) {
        let cut = Arc::new(AtomicBool::new(false));
        let mut backends = writable_over(Arc::new(Severable {
            card: card.clone(),
            cut: Arc::clone(&cut),
        }));
        let (mut driver, _) = Driver::start(store(scratch), &mut backends);
        take_over(&mut driver, &mut backends, (card, &cooler(0)), 60.0);
        assert!(waited_for(|| card.state() == (60, 1)));
        cut.store(true, Ordering::SeqCst);
        drop(driver);
        drop(backends);
        std::thread::sleep(CYCLE * 4);
        assert_eq!(card.state(), (60, 1), "left taken over");
        assert_eq!(in_the_file(scratch), vec![cooler(0)]);
    }

    /// A run that crashed with the cooler taken over: the next one adopts
    /// the state from the file - though nothing may be taken over, handing
    /// back may - and hands the cooler back to 16; the card's confirmation
    /// reaches the file on a pass the machine reads.
    #[test]
    fn a_crash_is_adopted_and_handed_back() {
        let scratch = Scratch::new();
        let card = FakeCard::new();
        crash_with_the_cooler_taken(&scratch, &card);

        // The service as it is: the coolers shut.
        let mut backends = backends_of(NvidiaCoolers::of_cards(Arc::new(card.clone()), CYCLE));
        let (driver, start) = Driver::start(store(&scratch), &mut backends);
        let Start::Adopted { controls, refused } = start else {
            panic!("the state of the run before is adopted");
        };
        assert_eq!(controls, vec![cooler(0)]);
        assert!(refused.is_empty(), "{refused:?}");
        let mut machine = Machine::new(backends, driver);
        machine.enumerate();
        assert_eq!(machine.held(), vec![cooler(0)]);
        std::thread::sleep(CYCLE * 4);
        assert_eq!(card.state(), (60, 1), "adopting writes nothing");

        // What the control loop does with a held control its plan does not
        // drive (`take_on` in `control.rs`).
        machine.restore(&cooler(0)).unwrap();
        assert!(waited_for(|| card.state() == (30, POLICY_OWN)));
        assert_eq!(
            card.calls(),
            vec![CardCall::SetLevel(60), CardCall::HandBack(POLICY_AUTO)]
        );
        let mut readings = Readings::new();
        assert!(
            waited_for(|| {
                machine.read(&mut readings);
                !scratch.store_path().exists()
            }),
            "the confirmation reaches the file"
        );
        assert_eq!(machine.held(), [] as [ControlId; 0]);
    }

    /// Two cards of one model whose places swapped since the run that
    /// crashed: the state names its model, not its place, and the cooler is
    /// handed back on both - the one that was taken goes back to 16, the
    /// other is at 16 and stays there.
    #[test]
    fn two_alike_cards_with_swapped_places_are_both_handed_back() {
        let scratch = Scratch::new();
        let first = FakeCard::new();
        let second = FakeCard::new();
        crash_with_the_cooler_taken(&scratch, &first);
        assert_eq!(second.state(), (30, POLICY_OWN));

        // NVAPI enumerates them the other way round now.
        let cards = FakeCards::of(vec![second.clone(), first.clone()]);
        let mut backends = backends_of(NvidiaCoolers::of_cards(Arc::new(cards), CYCLE));
        let (mut driver, start) = Driver::start(store(&scratch), &mut backends);
        assert!(
            matches!(&start, Start::Adopted { controls, refused } if controls.len() == 1 && refused.is_empty()),
            "{start:?}"
        );

        let deadline = Instant::now() + Duration::from_secs(2);
        let (failed, leftover) = driver.finish(&mut backends, &[cooler(0)], deadline);
        assert!(failed.is_empty(), "{failed:?}");
        assert!(leftover.is_none());
        assert_eq!(first.state(), (30, POLICY_OWN));
        assert_eq!(second.state(), (30, POLICY_OWN));
        assert_eq!(second.calls(), vec![CardCall::HandBack(POLICY_AUTO)]);
        assert!(!scratch.store_path().exists());
    }

    /// No card of the saved model answers: the state is refused, the entry
    /// stays in the file however many passes the machine reads, and the
    /// card that is there is not touched.
    #[test]
    fn a_state_no_card_answers_to_is_refused_and_kept() {
        let scratch = Scratch::new();
        let gone = FakeCard::new();
        crash_with_the_cooler_taken(&scratch, &gone);

        let other = FakeCard::of_model((0x1B80_10DE, 0x1234_5678));
        let mut backends = backends_of(NvidiaCoolers::of_cards(Arc::new(other.clone()), CYCLE));
        let (driver, start) = Driver::start(store(&scratch), &mut backends);
        let Start::Adopted { controls, refused } = start else {
            panic!("a file of this boot is read");
        };
        assert_eq!(controls, [] as [ControlId; 0]);
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert!(
            refused[0].1.contains("no NVIDIA card of its model"),
            "{refused:?}"
        );

        let mut machine = Machine::new(backends, driver);
        machine.enumerate();
        let mut readings = Readings::new();
        for _ in 0..5 {
            machine.read(&mut readings);
        }
        assert_eq!(in_the_file(&scratch), vec![cooler(0)], "the entry is kept");
        machine.finish();
        assert_eq!(
            in_the_file(&scratch),
            vec![cooler(0)],
            "not even a clean stop drops it"
        );
        assert_eq!(other.calls(), [] as [CardCall; 0]);
    }

    /// Every way of handing back that keeps the claim - the sleep, a stall,
    /// "everything to the BIOS" - hands the cooler back to 16.
    #[test]
    fn every_pause_hands_the_cooler_back() {
        type Pause = fn(&crate::machine::Shared);
        let ways: [(&str, Pause); 3] = [
            ("going to sleep", |shared| {
                hwcockpit_platform::power::PowerHandler::on_power_event(
                    shared,
                    hwcockpit_platform::power::PowerEvent::Suspending,
                );
            }),
            ("a stall", |shared| shared.lock().stalled()),
            ("a release", |shared| {
                let _ = shared.lock().release_all();
            }),
        ];
        for (way, pause) in ways {
            let scratch = Scratch::new();
            let card = FakeCard::new();
            let mut backends = writable_over(Arc::new(card.clone()));
            let (mut driver, _) = Driver::start(store(&scratch), &mut backends);
            take_over(&mut driver, &mut backends, (&card, &cooler(0)), 60.0);
            assert!(waited_for(|| card.state() == (60, 1)), "{way}");
            let shared = crate::machine::Shared::new(Machine::new(backends, driver));
            shared.lock().enumerate();

            pause(&shared);

            assert!(
                waited_for(|| card.state() == (30, POLICY_OWN)),
                "{way} left the card at {:?}",
                card.state()
            );
            assert_eq!(
                card.calls().last(),
                Some(&CardCall::HandBack(POLICY_AUTO)),
                "{way}"
            );
        }
    }

    /// A write while the card's driver does not answer: it returns at once,
    /// and while the card hangs it is refused once the call has been inside
    /// for longer than the writer's patience - never waited for.
    #[test]
    fn a_write_never_waits_for_a_hung_card() {
        let scratch = Scratch::new();
        let card = FakeCard::new();
        let mut backends = writable_over(Arc::new(card.clone()));
        let (mut driver, _) = Driver::start(store(&scratch), &mut backends);
        take_over(&mut driver, &mut backends, (&card, &cooler(0)), 60.0);
        assert!(waited_for(|| card.state() == (60, 1)));

        card.hold();
        assert!(waited_for(|| card.inside()));
        let asked = Instant::now();
        driver
            .write(&mut backends, &cooler(0), Duty::new(70.0))
            .unwrap();
        assert!(
            asked.elapsed() < Duration::from_millis(50),
            "{:?}",
            asked.elapsed()
        );
        let mut readings = Readings::new();
        let asked = Instant::now();
        assert!(backends.read(&mut readings).is_empty());
        driver.restore(&mut backends, &cooler(0)).unwrap();
        assert!(
            asked.elapsed() < Duration::from_millis(50),
            "{:?}",
            asked.elapsed()
        );

        card.release();
        assert!(waited_for(|| card.state() == (30, POLICY_OWN)));
    }

    /// A proof run's third step asks whether the cooler is back as found:
    /// "pending" until the card has confirmed the hand-back, then the
    /// answer.
    #[test]
    fn as_found_waits_for_the_confirmation() {
        let scratch = Scratch::new();
        let card = FakeCard::new();
        card.stay_manual_after_auto(true);
        let mut backends = writable_over(Arc::new(card.clone()));
        let (mut driver, _) = Driver::start(store(&scratch), &mut backends);
        take_over(&mut driver, &mut backends, (&card, &cooler(0)), 60.0);
        let state = as_the_fake_was_found(&card);

        driver.restore(&mut backends, &cooler(0)).unwrap();
        assert!(waited_for(|| card.state() == (100, 1)), "held at full");
        assert!(matches!(
            backends.as_found(&cooler(0), &state),
            Err(BackendError::Pending(_))
        ));
        assert_eq!(
            in_the_file(&scratch),
            vec![cooler(0)],
            "not confirmed: still saved"
        );

        card.stay_manual_after_auto(false);
        assert!(waited_for(|| matches!(
            backends.as_found(&cooler(0), &state),
            Ok(true)
        )));
        let mut readings = Readings::new();
        backends.read(&mut readings);
        driver.settle(&backends).unwrap();
        assert!(!scratch.store_path().exists());
    }

    /// Another program writes over the writer's level: the control is told
    /// as displaced, for the machine to hand back and leave alone
    /// (ADR-0065).
    #[test]
    fn a_foreign_write_is_told_by_control() {
        let scratch = Scratch::new();
        let card = FakeCard::new();
        let mut backends = writable_over(Arc::new(card.clone()));
        let (mut driver, _) = Driver::start(store(&scratch), &mut backends);
        take_over(&mut driver, &mut backends, (&card, &cooler(0)), 60.0);
        assert!(waited_for(|| card.state() == (60, 1)));

        card.foreign(85, 1);
        let mut displaced = Vec::new();
        assert!(waited_for(|| {
            displaced.extend(backends.displaced());
            !displaced.is_empty()
        }));
        assert_eq!(displaced, vec![cooler(0)]);
    }

    /// A cooler found at "manual" is another program's: its state is not
    /// saved, and nothing is written to it.
    #[test]
    fn a_cooler_found_at_manual_is_not_prepared() {
        let card = FakeCard::new();
        card.foreign(50, 1);
        let mut backends = writable_over(Arc::new(card.clone()));
        let mut last = None;
        assert!(
            waited_for(|| {
                last = Some(backends.prepare(&cooler(0)));
                matches!(last, Some(Err(BackendError::Access(_))))
            }),
            "{last:?}"
        );
        assert_eq!(
            backends.saved_states(),
            [] as [(ControlId, OriginalState); 0]
        );
        assert_eq!(card.calls(), [] as [CardCall; 0]);
    }

    // --- The newer interface (ADR-0188) -------------------------------

    /// Writes until the backend has taken the GTX 1650's cooler over at
    /// `percent` and the card reports it at "manual" - as `take_over`.
    fn take_over_newer(
        driver: &mut Driver,
        backends: &mut Backends,
        (card, control): (&FakeCard, &ControlId),
        percent: f32,
    ) {
        let mut last = None;
        let taken = waited_for(|| {
            let outcome = driver.write(backends, control, Duty::new(percent));
            let done = outcome.is_ok();
            last = outcome.err().map(|error| error.to_string());
            done
        });
        assert!(taken, "{last:?}");
        assert!(
            waited_for(|| card
                .control(1)
                .is_some_and(|(_, mode)| mode == FAN_CONTROL_MANUAL)),
            "{:?}",
            card.control(1)
        );
    }

    /// The state of a cooler written through the newer interface keeps its
    /// mode where the older interface keeps its policy, and its id besides,
    /// under a kind of its own.
    #[test]
    fn a_state_saved_through_the_newer_interface_comes_back_as_it_was_saved() {
        let saved = Saved {
            policy: 0,
            level: 0,
            cooler: 0,
            subsystem: 0x3FCA_1458,
            device: 0x1F82_10DE,
            id: Some(1),
        };
        let state = saved.state();
        assert_eq!(state.kind, "nvapi-fan-control-v1");
        assert_eq!(state.bytes.len(), 18);
        assert_eq!(
            &state.bytes[14..],
            &[(0x0E, 1), (0x0F, 0), (0x10, 0), (0x11, 0)]
        );
        assert_eq!(Saved::of(&state).unwrap(), saved);
        let mut short = state;
        short.bytes.pop();
        assert!(matches!(
            Saved::of(&short),
            Err(BackendError::Unsupported(_))
        ));
    }

    /// AGENTS.md, rule 1, through the newer interface: the found entry -
    /// mode 0 with level 0 - is in the file before the card sees its first
    /// table, and the clean stop hands back with mode 0 and level 0, the
    /// card reports mode 0 as found, and the entry leaves the file.
    #[test]
    fn the_found_entry_is_saved_before_the_first_table_and_the_stop_hands_back() {
        let scratch = Scratch::new();
        let card = FakeCard::gtx_1650();
        let saved_first = Arc::new(AtomicBool::new(false));
        let set = Arc::new(AtomicBool::new(false));
        let mut backends = writable_over(Arc::new(Watching {
            card: card.clone(),
            file: scratch.store_path(),
            saved_first: Arc::clone(&saved_first),
            set: Arc::clone(&set),
        }));
        let (mut driver, _) = Driver::start(store(&scratch), &mut backends);
        take_over_newer(&mut driver, &mut backends, (&card, &cooler(0)), 60.0);
        assert!(waited_for(
            || card.control(1) == Some((60, FAN_CONTROL_MANUAL))
        ));
        assert!(set.load(Ordering::SeqCst));
        assert!(
            saved_first.load(Ordering::SeqCst),
            "the file named the cooler when its first table arrived"
        );
        let Loaded::Saved(states) = store(&scratch).load().unwrap() else {
            panic!("the file holds the state");
        };
        let (device, subsystem) = card.identifiers(0).unwrap();
        let found = Saved {
            policy: 0,
            level: 0,
            cooler: 0,
            subsystem,
            device,
            id: Some(1),
        };
        assert_eq!(states, vec![(cooler(0), found.state())]);

        let deadline = Instant::now() + Duration::from_secs(2);
        let (failed, leftover) = driver.finish(&mut backends, &[cooler(0)], deadline);
        assert!(failed.is_empty(), "{failed:?}");
        assert!(leftover.is_none());
        assert_eq!(card.control(1), Some((0, FAN_CONTROL_AUTO)));
        assert_eq!(
            card.calls().last(),
            Some(&CardCall::SetControl {
                id: 1,
                level: 0,
                mode: FAN_CONTROL_AUTO
            })
        );
        assert!(!scratch.store_path().exists(), "the entry left the file");
    }

    /// ADR-0177, ADR-0188: an unproven model's cooler is shut to everything
    /// but the proof run that holds it - the writer is started while the run
    /// watches, the cooler taken over and handed back, and once the run lets
    /// go of it, shut again. A model proven here is offered writable, every
    /// card of it; another model is not.
    #[test]
    fn an_unproven_model_is_taken_over_by_its_proof_run_alone() {
        let scratch = Scratch::new();
        let card = FakeCard::gtx_1650();
        let proven = Proven::default();
        let mut backends = backends_of(
            NvidiaCoolers::of_cards(Arc::new(card.clone()), CYCLE).remembering(proven.clone()),
        );
        let (inventory, _) = backends.enumerate();
        assert!(!inventory.controls[0].writable);
        let (mut driver, _) = Driver::start(store(&scratch), &mut backends);
        assert!(matches!(
            driver.write(&mut backends, &cooler(0), Duty::new(80.0)),
            Err(crate::restore::DriveError::Backend(
                BackendError::Unsupported(_)
            ))
        ));

        proven.bench(Some(cooler(0).as_str()));
        let mut readings = Readings::new();
        backends.read(&mut readings);
        take_over_newer(&mut driver, &mut backends, (&card, &cooler(0)), 80.0);
        assert!(waited_for(
            || card.control(1) == Some((80, FAN_CONTROL_MANUAL))
        ));
        driver.restore(&mut backends, &cooler(0)).unwrap();
        assert!(waited_for(|| card.control(1) == Some((0, FAN_CONTROL_AUTO))));
        proven.bench(None);
        assert!(matches!(
            driver.write(&mut backends, &cooler(0), Duty::new(80.0)),
            Err(crate::restore::DriveError::Backend(
                BackendError::Unsupported(_)
            ))
        ));
        let (inventory, _) = backends.enumerate();
        assert!(!inventory.controls[0].writable, "a run is not a proof");

        let identity = identity_of(card.identifiers(0).unwrap());
        proven
            .add_device(crate::proven::DeviceProof {
                identity,
                model: "NVIDIA GeForce GTX 1650".to_owned(),
                output: cooler(0).as_str().to_owned(),
                date: "2026-10-21".to_owned(),
            })
            .unwrap();
        let (inventory, _) = backends.enumerate();
        assert!(inventory.controls[0].writable, "the model is proven");

        let other = FakeCard::gtx_1650();
        let mut others = NvidiaCoolers::of_cards(
            Arc::new(FakeCards::of(vec![
                FakeCard::of_model((0x1F82_10DE, 0x1234_5678)),
                other,
            ])),
            CYCLE,
        )
        .remembering(proven);
        let offered = others.enumerate().unwrap();
        assert_eq!(
            offered
                .controls
                .iter()
                .map(|control| control.writable)
                .collect::<Vec<_>>(),
            [false, true],
            "another model shut, the proven model's other card writable ({:?})",
            offered.controls
        );
    }

    /// A crash with a cooler of the newer interface taken over: the next run
    /// adopts its state and hands it back through the newer interface, to
    /// mode 0; a state saved through the older interface is refused for a
    /// card on the newer one, and kept.
    #[test]
    fn a_crash_through_the_newer_interface_is_adopted_and_handed_back() {
        let scratch = Scratch::new();
        let card = FakeCard::gtx_1650();
        let cut = Arc::new(AtomicBool::new(false));
        let mut backends = writable_over(Arc::new(Severable {
            card: card.clone(),
            cut: Arc::clone(&cut),
        }));
        let (mut driver, _) = Driver::start(store(&scratch), &mut backends);
        take_over_newer(&mut driver, &mut backends, (&card, &cooler(0)), 60.0);
        cut.store(true, Ordering::SeqCst);
        drop(driver);
        drop(backends);
        std::thread::sleep(CYCLE * 4);
        assert_eq!(
            card.control(1),
            Some((60, FAN_CONTROL_MANUAL)),
            "left taken over"
        );

        let mut backends = backends_of(NvidiaCoolers::of_cards(Arc::new(card.clone()), CYCLE));
        let (mut driver, start) = Driver::start(store(&scratch), &mut backends);
        assert!(
            matches!(&start, Start::Adopted { controls, refused } if controls.len() == 1 && refused.is_empty()),
            "{start:?}"
        );
        let deadline = Instant::now() + Duration::from_secs(2);
        let (failed, _) = driver.finish(&mut backends, &[cooler(0)], deadline);
        assert!(failed.is_empty(), "{failed:?}");
        assert_eq!(card.control(1), Some((0, FAN_CONTROL_AUTO)));
        assert!(!scratch.store_path().exists());

        // A state of the older interface's kind, for the same model.
        let (device, subsystem) = card.identifiers(0).unwrap();
        let older = Saved {
            policy: POLICY_OWN,
            level: 30,
            cooler: 0,
            subsystem,
            device,
            id: None,
        };
        let mut coolers = NvidiaCoolers::of_cards(Arc::new(card.clone()), CYCLE);
        let refused = coolers.adopt(&cooler(0), &older.state());
        assert!(
            matches!(&refused, Err(BackendError::Unsupported(why)) if why.contains("interface it was saved through")),
            "{refused:?}"
        );
    }

    /// A table that moves another cooler: the write is refused from then on
    /// with its own reason (ADR-0188).
    #[test]
    fn a_cooler_that_moved_another_is_refused_with_its_reason() {
        let scratch = Scratch::new();
        let card = FakeCard::gtx_1650().with_second_cooler();
        card.move_another_on_write(true);
        let mut backends = writable_over(Arc::new(card.clone()));
        let (mut driver, _) = Driver::start(store(&scratch), &mut backends);
        let mut last = None;
        assert!(
            waited_for(|| {
                last = Some(driver.write(&mut backends, &cooler(0), Duty::new(70.0)));
                matches!(
                    &last,
                    Some(Err(crate::restore::DriveError::Backend(BackendError::Access(why))))
                        if why.contains("moved_another_cooler")
                )
            }),
            "{last:?}"
        );
        assert_eq!(card.control(1), Some((0, FAN_CONTROL_AUTO)), "handed back");
    }

    /// Writes until the backend refuses with `Access` for a reason that
    /// contains `why`, and answers that refusal.
    fn refused_for(
        driver: &mut Driver,
        backends: &mut Backends,
        percent: f32,
        why: &str,
    ) -> crate::restore::DriveError {
        let mut last = None;
        let refused = waited_for(|| {
            let outcome = driver.write(backends, &cooler(0), Duty::new(percent));
            let found = matches!(
                &outcome,
                Err(crate::restore::DriveError::Backend(BackendError::Access(said)))
                    if said.contains(why)
            );
            last = Some(outcome);
            found
        });
        match last {
            Some(Err(error)) if refused => error,
            other => panic!("never refused for {why:?}: {other:?}"),
        }
    }

    /// A table the driver refuses every time - here with `NotSupported` - is
    /// not a cooler driven. The write is refused as soon as the writer has told
    /// the failure, round after round, and the refusal counts towards giving
    /// the output up (ADR-0223).
    #[test]
    fn a_cooler_whose_tables_keep_being_refused_is_refused_towards_giving_it_up() {
        let scratch = Scratch::new();
        let card = FakeCard::gtx_1650();
        let mut backends = writable_over(Arc::new(card.clone()));
        let (mut driver, _) = Driver::start(store(&scratch), &mut backends);
        take_over_newer(&mut driver, &mut backends, (&card, &cooler(0)), 60.0);
        assert!(waited_for(
            || card.control(1) == Some((60, FAN_CONTROL_MANUAL))
        ));

        card.refuse_set_control(true);
        let refused = refused_for(&mut driver, &mut backends, 70.0, "last call");
        assert!(
            crate::control::counts_towards_giving_up(&refused),
            "{refused}"
        );
        for _ in 0..5 {
            std::thread::sleep(CYCLE * 2);
            assert!(
                matches!(
                    driver.write(&mut backends, &cooler(0), Duty::new(70.0)),
                    Err(crate::restore::DriveError::Backend(BackendError::Access(_)))
                ),
                "refused round after round"
            );
        }
        assert_eq!(
            card.control(1),
            Some((60, FAN_CONTROL_MANUAL)),
            "nothing reached the card"
        );
    }

    /// A level refused with `InvalidHandle` - the cards enumerated again, the
    /// same ones, and the level refused again - is refused by the backend; once
    /// the driver takes levels again, the writer applies the wish it holds and
    /// the next write is taken.
    #[test]
    fn a_cooler_whose_calls_answer_again_is_written_again() {
        let scratch = Scratch::new();
        let card = FakeCard::new();
        let mut backends = writable_over(Arc::new(card.clone()));
        let (mut driver, _) = Driver::start(store(&scratch), &mut backends);
        take_over(&mut driver, &mut backends, (&card, &cooler(0)), 60.0);
        assert!(waited_for(|| card.state() == (60, 1)));

        card.refuse(true);
        let refused = refused_for(&mut driver, &mut backends, 70.0, "last call");
        assert!(
            crate::control::counts_towards_giving_up(&refused),
            "{refused}"
        );
        assert_eq!(card.state(), (60, 1), "nothing reached the card");

        card.refuse(false);
        let mut last = None;
        assert!(
            waited_for(|| {
                let outcome = driver.write(&mut backends, &cooler(0), Duty::new(80.0));
                let taken = outcome.is_ok();
                last = Some(outcome);
                taken
            }),
            "{last:?}"
        );
        assert!(waited_for(|| card.state() == (80, 1)), "{:?}", card.state());
    }

    /// A driver reset after which other cards answer leaves no handle to write
    /// through. Every write is refused from then on, towards giving the output
    /// up, and nothing reaches the card.
    #[test]
    fn other_cards_after_a_reset_leave_the_cooler_refused() {
        let scratch = Scratch::new();
        let card = FakeCard::new();
        let mut backends = writable_over(Arc::new(card.clone()));
        let (mut driver, _) = Driver::start(store(&scratch), &mut backends);
        take_over(&mut driver, &mut backends, (&card, &cooler(0)), 60.0);
        assert!(waited_for(|| card.state() == (60, 1)));

        card.come_back_as_others(true);
        card.reset();
        let refused = refused_for(&mut driver, &mut backends, 60.0, "not the ones");
        assert!(
            crate::control::counts_towards_giving_up(&refused),
            "{refused}"
        );
        for _ in 0..5 {
            std::thread::sleep(CYCLE * 2);
            assert!(
                matches!(
                    driver.write(&mut backends, &cooler(0), Duty::new(60.0)),
                    Err(crate::restore::DriveError::Backend(BackendError::Access(_)))
                ),
                "still refused"
            );
        }
        assert_eq!(
            card.calls(),
            vec![CardCall::SetLevel(60), CardCall::EnumerateAgain],
            "nothing reached the card after the reset"
        );
    }

    /// Decided on 2026-11-18: a cooler given up on while its driver refuses
    /// every call is `unreached` - its backend answered the hand-back by asking
    /// the writer, and nothing reached the card - not `handed_back`. It stays
    /// so, the hand-back asked again on every pass and no level written, until
    /// the card answers and confirms the hand-back; then it is with its
    /// firmware (ADR-0223; ADR-0176).
    #[test]
    fn a_cooler_given_up_on_is_unreached_until_the_card_confirms_the_hand_back() {
        use crate::machine::Undriveable;

        let scratch = Scratch::new();
        let card = FakeCard::new();
        let mut backends = writable_over(Arc::new(card.clone()));
        let (mut driver, _) = Driver::start(store(&scratch), &mut backends);
        take_over(&mut driver, &mut backends, (&card, &cooler(0)), 60.0);
        assert!(waited_for(|| card.state() == (60, 1)));

        // The writes the loop would count towards giving the cooler up.
        card.refuse(true);
        refused_for(&mut driver, &mut backends, 70.0, "last call");
        let mut machine = Machine::new(backends, driver);
        machine.enumerate();
        let mut readings = Readings::new();

        assert_eq!(
            machine.give_up(&cooler(0)),
            Some(Undriveable::Unreached),
            "the hand-back is asked for, and the card has confirmed nothing"
        );
        // From the writer's first round that takes the hand-back on: one that
        // began before it may still be setting the level it held.
        assert!(waited_for(
            || card.calls().last() == Some(&CardCall::HandBack(POLICY_AUTO))
        ));
        let asked = card.calls().len();
        for _ in 0..5 {
            std::thread::sleep(CYCLE * 2);
            machine.read(&mut readings);
            assert_eq!(
                machine.retry_undriveable(),
                [] as [(ControlId, Undriveable); 0],
                "still unreached"
            );
        }
        assert_eq!(machine.undriveable(), [(cooler(0), Undriveable::Unreached)]);
        assert_eq!(card.state(), (60, 1), "nothing reached the card");
        let since = card.calls().split_off(asked);
        assert!(
            since.contains(&CardCall::HandBack(POLICY_AUTO))
                && !since
                    .iter()
                    .any(|call| matches!(call, CardCall::SetLevel(_))),
            "the hand-back asked again, and no level: {since:?}"
        );
        assert_eq!(in_the_file(&scratch), vec![cooler(0)], "the file keeps it");

        // The driver answers again: the writer's next round hands back, the
        // card confirms, and the next pass finds the cooler with its card.
        card.refuse(false);
        let mut changed = Vec::new();
        assert!(
            waited_for(|| {
                machine.read(&mut readings);
                changed.extend(machine.retry_undriveable());
                machine.undriveable() == [(cooler(0), Undriveable::WithFirmware)]
            }),
            "{:?}",
            machine.undriveable()
        );
        assert_eq!(changed, [(cooler(0), Undriveable::WithFirmware)]);
        assert_eq!(card.state(), (30, POLICY_OWN));
        assert_eq!(machine.held(), [] as [ControlId; 0]);
    }
}
